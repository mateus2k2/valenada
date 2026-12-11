//! `/api/v2/valetudo`: instance info, log access and interface configuration.

use super::http::{json, send_status, text, JsonBody};
use super::sse::SseHub;
use super::AppState;
use crate::core::capabilities::CapabilityType;
use crate::{log_warn, logger, tools};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get, put};
use axum::Router;
use serde_json::{json as j, Value as Json};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::broadcast::error::RecvError;

const MAGIC_PRIVACY_STRING: &str = "<redacted>";
const MQTT_CONFIG_PRIVATE_PATHS: [&[&str]; 4] = [
    &["connection", "authentication", "credentials", "username"],
    &["connection", "authentication", "credentials", "password"],
    &[
        "connection",
        "authentication",
        "clientCertificate",
        "certificate",
    ],
    &["connection", "authentication", "clientCertificate", "key"],
];

fn get_path<'a>(v: &'a Json, path: &[&str]) -> Option<&'a Json> {
    path.iter().try_fold(v, |cur, p| cur.get(p))
}

fn set_path(v: &mut Json, path: &[&str], value: Json) {
    let mut cur = v;
    for p in &path[..path.len() - 1] {
        match cur.get_mut(p) {
            Some(next) => cur = next,
            None => return,
        }
    }
    if let Some(obj) = cur.as_object_mut() {
        obj.insert(path[path.len() - 1].to_string(), value);
    }
}

/// JavaScript truthiness, for the values a config can hold.
fn truthy(v: &Json) -> bool {
    match v {
        Json::Null => false,
        Json::Bool(b) => *b,
        Json::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Json::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// Picks the known MQTT settings out of a request body, in the stored order.
/// Missing sections are an error (the original throws on them).
pub fn map_mqtt_config(obj: &Json) -> Option<Json> {
    let g = |path: &[&str]| get_path(obj, path).cloned().unwrap_or(Json::Null);
    // Each parent must exist, or reading a member of it would have thrown.
    for parent in [
        &["connection", "tls"][..],
        &["connection", "authentication", "credentials"],
        &["connection", "authentication", "clientCertificate"],
        &["identity"],
        &["customizations"],
    ] {
        if !get_path(obj, parent).is_some_and(Json::is_object) {
            return None;
        }
    }
    let mut capabilities: Vec<Json> = Vec::new();
    if let Some(Json::Array(a)) = obj.get("optionalExposedCapabilities") {
        for c in a {
            if !capabilities.contains(c) {
                capabilities.push(c.clone());
            }
        }
    }
    Some(j!({
        "enabled": g(&["enabled"]),
        "connection": {
            "host": g(&["connection", "host"]),
            "port": g(&["connection", "port"]),
            "tls": {
                "enabled": g(&["connection", "tls", "enabled"]),
                "ca": g(&["connection", "tls", "ca"]),
                "ignoreCertificateErrors": g(&["connection", "tls", "ignoreCertificateErrors"])
            },
            "authentication": {
                "credentials": {
                    "enabled": g(&["connection", "authentication", "credentials", "enabled"]),
                    "username": g(&["connection", "authentication", "credentials", "username"]),
                    "password": g(&["connection", "authentication", "credentials", "password"])
                },
                "clientCertificate": {
                    "enabled": g(&["connection", "authentication", "clientCertificate", "enabled"]),
                    "certificate": g(&["connection", "authentication", "clientCertificate", "certificate"]),
                    "key": g(&["connection", "authentication", "clientCertificate", "key"])
                }
            }
        },
        "identity": { "identifier": g(&["identity", "identifier"]) },
        "customizations": { "topicPrefix": g(&["customizations", "topicPrefix"]) },
        "optionalExposedCapabilities": capabilities
    }))
}

/// At most `max` requests per window, counted globally.
pub(super) struct RateLimit {
    window: Duration,
    max: u32,
    state: Mutex<(Instant, u32)>,
}

impl RateLimit {
    pub(super) fn new(window: Duration, max: u32) -> Self {
        Self {
            window,
            max,
            state: Mutex::new((Instant::now(), 0)),
        }
    }

    pub(super) fn allow(&self) -> bool {
        let mut s = self.state.lock().unwrap();
        if s.0.elapsed() >= self.window {
            *s = (Instant::now(), 0);
        }
        s.1 += 1;
        s.1 <= self.max
    }
}

async fn put_action(State(app): State<AppState>, JsonBody(body): JsonBody) -> Response {
    let result: Result<(), &str> = match body.get("action").and_then(Json::as_str) {
        Some("dismissWelcomeDialog") => {
            let mut oobe = app.config.get("oobe");
            if oobe.get("welcomeDialogDismissed") != Some(&Json::Bool(true)) {
                set_path(&mut oobe, &["welcomeDialogDismissed"], Json::Bool(true));
                app.config.set("oobe", oobe);
            }
            Ok(())
        }
        Some("restoreDefaultConfiguration") => {
            if app.config.get("embedded") == Json::Bool(true) {
                app.config.reset();
                Ok(())
            } else {
                Err("Refusing to restore config to defaults as we're not embedded.")
            }
        }
        _ => Err("Invalid action"),
    };
    match result {
        Ok(()) => send_status(StatusCode::OK),
        Err(message) => {
            log_warn!("ValetudoRouter: Error while handling route \"/action\" {{ body: {body}, message: '{message}' }}");
            super::http::json_status(StatusCode::INTERNAL_SERVER_ERROR, message)
        }
    }
}

async fn put_basic_auth(State(app): State<AppState>, JsonBody(body): JsonBody) -> Response {
    let (Some(enabled), Some(username), Some(password)) = (
        body.get("enabled").and_then(Json::as_bool),
        body.get("username").and_then(Json::as_str),
        body.get("password").and_then(Json::as_str),
    ) else {
        return send_status(StatusCode::BAD_REQUEST);
    };
    let mut webserver = app.config.get("webserver");
    let was_enabled = get_path(&webserver, &["basicAuth", "enabled"]) == Some(&Json::Bool(true));
    // Enabling auth needs a password; an empty one otherwise keeps things as sent.
    if password.is_empty() && !was_enabled && enabled {
        return send_status(StatusCode::BAD_REQUEST);
    }
    set_path(
        &mut webserver,
        &["basicAuth"],
        j!({ "enabled": enabled, "username": username, "password": password }),
    );
    app.config.set("webserver", webserver);
    send_status(StatusCode::OK)
}

async fn put_mqtt(State(app): State<AppState>, JsonBody(body): JsonBody) -> Response {
    let Some(mut mqtt) = map_mqtt_config(&body) else {
        return send_status(StatusCode::INTERNAL_SERVER_ERROR);
    };
    let old = app.config.get("mqtt");
    for path in MQTT_CONFIG_PRIVATE_PATHS {
        if get_path(&mqtt, path).and_then(Json::as_str) == Some(MAGIC_PRIVACY_STRING) {
            set_path(
                &mut mqtt,
                path,
                get_path(&old, path).cloned().unwrap_or(Json::Null),
            );
        }
    }
    app.config.set("mqtt", mqtt);
    send_status(StatusCode::OK)
}

pub fn router(app: AppState) -> (Router, Arc<SseHub>) {
    let log_hub = SseHub::new("Log");
    let hub = log_hub.clone();
    let mut lines = logger::subscribe();
    tokio::spawn(async move {
        loop {
            match lines.recv().await {
                Ok(line) => line.split('\n').for_each(|l| hub.event("LogMessage", l)),
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => break,
            }
        }
    });

    let limiter = Arc::new(RateLimit {
        window: Duration::from_secs(30),
        max: 30,
        state: Mutex::new((Instant::now(), 0)),
    });
    let sse_hub = log_hub.clone();

    let router = Router::new()
        .route(
            "/",
            get(|State(app): State<AppState>| async move {
                json(&j!({
                    "embedded": app.config.get("embedded"),
                    "systemId": tools::human_readable_system_id(),
                    "welcomeDialogDismissed": app.config.get_path(&["oobe", "welcomeDialogDismissed"])
                }))
            }),
        )
        .route("/action", put(put_action))
        .route(
            "/version",
            get(|| async { json(&j!({ "release": tools::valetudo_version(), "commit": tools::commit_id() })) }),
        )
        .route(
            "/log/content",
            get(move || async move {
                if !limiter.allow() {
                    return text(StatusCode::TOO_MANY_REQUESTS, "Too many requests, please try again later.".into());
                }
                match tokio::fs::read(logger::log_file_path()).await {
                    Ok(bytes) => text(StatusCode::OK, String::from_utf8_lossy(&bytes).into_owned()),
                    Err(_) => text(StatusCode::OK, "\n".into()),
                }
            }),
        )
        .route("/log/content/sse", get(move || async move { sse_hub.connect() }))
        .route(
            "/log/level",
            get(|| async { json(&j!({ "current": logger::level().name(), "presets": logger::Level::NAMES })) }).put(
                |JsonBody(body): JsonBody| async move {
                    match body.get("level").and_then(Json::as_str) {
                        Some(level) => match logger::set_level(level) {
                            Ok(()) => send_status(StatusCode::OK),
                            Err(_) => send_status(StatusCode::INTERNAL_SERVER_ERROR),
                        },
                        None => send_status(StatusCode::BAD_REQUEST),
                    }
                },
            ),
        )
        .route(
            "/config/interfaces/mqtt",
            get(|State(app): State<AppState>| async move {
                let mut mqtt = app.config.get("mqtt");
                for path in MQTT_CONFIG_PRIVATE_PATHS {
                    if get_path(&mqtt, path).is_some_and(truthy) {
                        set_path(&mut mqtt, path, MAGIC_PRIVACY_STRING.into());
                    }
                }
                json(&mqtt)
            })
            .put(put_mqtt),
        )
        .route(
            "/config/interfaces/http/auth/basic",
            get(|State(app): State<AppState>| async move {
                let mut auth = app.config.get_path(&["webserver", "basicAuth"]);
                set_path(&mut auth, &["password"], "".into());
                json(&auth)
            })
            .put(put_basic_auth),
        )
        .route(
            "/config/customizations",
            get(|State(app): State<AppState>| async move {
                json(&app.config.get_path(&["valetudo", "customizations"]))
            })
            .put(|State(app): State<AppState>, JsonBody(body): JsonBody| async move {
                let Some(name) = body.get("friendlyName").and_then(Json::as_str) else {
                    return send_status(StatusCode::BAD_REQUEST);
                };
                let mut valetudo = app.config.get("valetudo");
                set_path(&mut valetudo, &["customizations", "friendlyName"], name.into());
                app.config.set("valetudo", valetudo);
                send_status(StatusCode::OK)
            }),
        )
        .route(
            "/config/duststreaming",
            get(|State(app): State<AppState>| async move { json(&app.config.get("duststreaming")) }).put(
                |State(app): State<AppState>, JsonBody(body): JsonBody| async move {
                    let Some(enabled) = body.get("enabled").and_then(Json::as_bool) else {
                        return send_status(StatusCode::BAD_REQUEST);
                    };
                    let mut conf = app.config.get("duststreaming");
                    set_path(&mut conf, &["enabled"], enabled.into());
                    app.config.set("duststreaming", conf);
                    if !enabled {
                        use crate::core::capabilities::duststreaming::DuststreamingCapability;
                        let capability = app
                            .robot
                            .core()
                            .capability::<dyn DuststreamingCapability>(CapabilityType::Duststreaming);
                        if let Some(capability) = capability {
                            // An error here is unhandled in the original: its
                            // web server logs it and answers with a bare 500.
                            if let Err(e) = capability.self_destruct().await {
                                crate::log_error!("Unhandled WebServer Error {}", e.message());
                                return send_status(StatusCode::INTERNAL_SERVER_ERROR);
                            }
                        }
                    }
                    send_status(StatusCode::OK)
                },
            ),
        )
        .with_state(app);
    (router, log_hub)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mqtt_config_is_mapped_and_deduplicated() {
        let body = j!({
            "enabled": true, "extra": 1,
            "connection": {"host": "h", "port": 1883,
                "tls": {"enabled": false, "ca": "", "ignoreCertificateErrors": false},
                "authentication": {"credentials": {"enabled": false, "username": "u", "password": "p"},
                    "clientCertificate": {"enabled": false, "certificate": "", "key": ""}}},
            "identity": {"identifier": "robot"},
            "customizations": {"topicPrefix": ""},
            "optionalExposedCapabilities": ["A", "A", "B"]
        });
        let mapped = map_mqtt_config(&body).unwrap();
        assert!(mapped.get("extra").is_none());
        assert_eq!(mapped["optionalExposedCapabilities"], j!(["A", "B"]));
        assert_eq!(
            mapped["connection"]["authentication"]["credentials"]["username"],
            j!("u")
        );
        assert!(map_mqtt_config(&j!({"enabled": true})).is_none());
    }

    #[test]
    fn rate_limit_resets_after_the_window() {
        let l = RateLimit {
            window: Duration::from_millis(20),
            max: 2,
            state: Mutex::new((Instant::now(), 0)),
        };
        assert!(l.allow() && l.allow());
        assert!(!l.allow());
        std::thread::sleep(Duration::from_millis(25));
        assert!(l.allow());
    }
}
