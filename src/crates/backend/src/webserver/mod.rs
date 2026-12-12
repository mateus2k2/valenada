//! The HTTP server: API routers, auth, static frontend files.

pub mod events_router;
pub mod http;
pub mod killswitch_router;
pub mod mqtt_router;
pub mod network_advertisement_router;
pub mod ntp_client_router;
pub mod robot_router;
pub mod ssdp_router;
pub mod sse;
pub mod swagger;
pub mod system_router;
pub mod timer_router;
pub mod updater_router;
pub mod valetudo_router;
pub mod validation;

use crate::config::Configuration;
use crate::core::ValetudoRobot;
use crate::events::ValetudoEventStore;
use crate::{log_debug, log_info, log_warn, tools};
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::Router;
use base64::Engine;
use serde_json::Value as Json;
use std::net::{IpAddr, SocketAddr};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Notify;

/// What the routers share.
#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Configuration>,
    pub robot: Arc<dyn ValetudoRobot>,
    pub event_store: Arc<ValetudoEventStore>,
    /// NTP client, scheduler, updater and the other services around the robot.
    pub services: crate::services::Services,
}

pub(crate) const NOT_FOUND_PAGE: &str =
    "<!DOCTYPE html>\n<html><head><title>404 Not Found</title></head>\
<body><h1>Not Found</h1><p>The requested URL was not found on this server.</p></body></html>\n";

async fn common_headers(req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert(
        "content-security-policy",
        HeaderValue::from_static("worker-src 'self';"),
    );
    h.insert(
        "x-valetudo-version",
        HeaderValue::from_static(tools::valetudo_version()),
    );
    h.insert(
        "x-valetudo-commit-id",
        HeaderValue::from_static(tools::commit_id()),
    );
    h.insert(header::SERVER, HeaderValue::from_static("Gatling/0.17"));
    h.insert("x-castrop", HeaderValue::from_static("Rauxel"));
    res
}

/// Whether `ip` is a loopback, private or link-local address.
pub fn is_local_address(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => is_local_address(IpAddr::V4(v4)),
            None => {
                let first = v6.segments()[0];
                // Unique local fc00::/7 and link-local fe80::/10.
                v6.is_loopback() || (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
            }
        },
    }
}

async fn external_access_check(
    State(app): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    req: Request,
    next: Next,
) -> Response {
    // Read at startup in the original; a change needs a restart there too.
    if app.config.get_path(&["webserver", "blockExternalAccess"]) == Json::Bool(true)
        && !is_local_address(addr.ip())
    {
        log_warn!(
            "Blocked external request to {} from {}",
            req.uri(),
            addr.ip()
        );
        return http::text(
            StatusCode::IM_A_TEAPOT,
            "External access to Valetudo is blocked.".into(),
        );
    }
    next.run(req).await
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut diff = a.len() ^ b.len();
    for i in 0..a.len().max(b.len()) {
        diff |= (a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0)) as usize;
    }
    diff == 0
}

async fn basic_auth(State(app): State<AppState>, req: Request, next: Next) -> Response {
    let conf = app.config.get_path(&["webserver", "basicAuth"]);
    if conf.get("enabled") != Some(&Json::Bool(true)) {
        return next.run(req).await;
    }
    let credentials = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Basic "))
        .and_then(|b64| {
            base64::engine::general_purpose::STANDARD
                .decode(b64.trim())
                .ok()
        })
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .and_then(|s| {
            s.split_once(':')
                .map(|(u, p)| (u.to_string(), p.to_string()))
        });
    let s = |k: &str| {
        conf.get(k)
            .and_then(Json::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let message = match credentials {
        Some((user, pass)) => {
            // Both comparisons run, so timing does not tell which one failed.
            let user_ok = constant_time_eq(&user, &s("username"));
            let pass_ok = constant_time_eq(&pass, &s("password"));
            if user_ok && pass_ok {
                return next.run(req).await;
            }
            "Invalid credentials"
        }
        None => "No credentials provided",
    };
    let mut res = http::html(StatusCode::UNAUTHORIZED, message.into());
    res.headers_mut()
        .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Basic"));
    res
}

fn content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
    {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json; charset=utf-8",
        "wasm" => "application/wasm",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "webmanifest" => "application/manifest+json",
        "txt" => "text/plain; charset=utf-8",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

/// Resolves a request path inside `root`, refusing anything that would leave it.
fn resolve_static(root: &Path, uri_path: &str) -> Option<PathBuf> {
    let mut out = root.to_path_buf();
    for c in Path::new(uri_path.trim_start_matches('/')).components() {
        match c {
            Component::Normal(p) => out.push(p),
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(out)
}

/// The precompressed variants the client accepts, most-preferred first, as
/// (filename suffix, `Content-Encoding` value). Empty if it accepts neither, in
/// which case the identity file is served. Serving a file we compressed at build
/// time costs the robot's weak CPU nothing — far cheaper than the on-the-fly
/// `CompressionLayer`, which skips any response that already carries an encoding.
fn accepted_encodings(req: &Request) -> &'static [(&'static str, &'static str)] {
    let ae = req
        .headers()
        .get(header::ACCEPT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let accepts = |enc: &str| {
        ae.split(',').any(|part| {
            let token = part.trim().split(';').next().unwrap_or("").trim();
            token.eq_ignore_ascii_case(enc)
        })
    };
    match (accepts("br"), accepts("gzip")) {
        (true, true) => &[(".br", "br"), (".gz", "gzip")],
        (true, false) => &[(".br", "br")],
        (false, true) => &[(".gz", "gzip")],
        (false, false) => &[],
    }
}

/// Builds a static-file response with content-based revalidation: a strong
/// `ETag` plus `Cache-Control: no-cache`, so a reload is a cheap `304` instead
/// of re-downloading the (large) asset — correct even though the frontend's
/// file names carry no content hash. `encoding` is set when `content` is the
/// precompressed form of the resource at `path` (the `ETag` then hashes the
/// compressed bytes, which is a valid per-representation tag).
fn static_response(
    content: Vec<u8>,
    path: &Path,
    encoding: Option<&'static str>,
    if_none_match: Option<&HeaderValue>,
) -> Response {
    let tag = format!("\"{:08x}-{}\"", crc32fast::hash(&content), content.len());
    // The compression layer may re-tag the body as weak (`W/"…"`); match either.
    let matches = if_none_match
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(',').any(|t| t.trim().trim_start_matches("W/") == tag));

    let etag = HeaderValue::from_str(&tag).ok();
    let no_cache = HeaderValue::from_static("no-cache");
    let vary = HeaderValue::from_static("accept-encoding");
    if matches {
        let mut res = Response::new(axum::body::Body::empty());
        *res.status_mut() = StatusCode::NOT_MODIFIED;
        let h = res.headers_mut();
        if let Some(etag) = etag {
            h.insert(header::ETAG, etag);
        }
        h.insert(header::CACHE_CONTROL, no_cache);
        if encoding.is_some() {
            h.insert(header::VARY, vary);
        }
        return res;
    }
    let mut res = Response::new(content.into());
    let h = res.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(content_type(path)),
    );
    if let Some(enc) = encoding {
        h.insert(header::CONTENT_ENCODING, HeaderValue::from_static(enc));
        h.insert(header::VARY, vary);
    }
    if let Some(etag) = etag {
        h.insert(header::ETAG, etag);
    }
    h.insert(header::CACHE_CONTROL, no_cache);
    res
}

/// Serves the frontend from `VALETUDO_FRONTEND_PATH`; anything else is a 404.
/// Prefers a build-time precompressed sibling (`<file>.br`, `<file>.gz`) the
/// client accepts, falling back to the identity file.
async fn static_or_not_found(req: Request) -> Response {
    if req.method() == axum::http::Method::GET || req.method() == axum::http::Method::HEAD {
        let inm = req.headers().get(header::IF_NONE_MATCH).cloned();
        let accept = accepted_encodings(&req);
        if let Ok(root) = std::env::var(tools::env::FRONTEND_PATH) {
            if let Some(mut path) = resolve_static(Path::new(&root), req.uri().path()) {
                if path.is_dir() {
                    path.push("index.html");
                }
                for &(suffix, enc) in accept {
                    let mut os = path.clone().into_os_string();
                    os.push(suffix);
                    if let Ok(bytes) = tokio::fs::read(PathBuf::from(os)).await {
                        return static_response(bytes, &path, Some(enc), inm.as_ref());
                    }
                }
                if let Ok(bytes) = tokio::fs::read(&path).await {
                    return static_response(bytes, &path, None, inm.as_ref());
                }
            }
        } else if let Some(res) = embedded_frontend(req.uri().path(), accept, inm.as_ref()) {
            return res;
        }
    }
    http::html(StatusCode::NOT_FOUND, NOT_FOUND_PAGE.into())
}

#[cfg(feature = "embedded-frontend")]
static FRONTEND: include_dir::Dir<'static> =
    include_dir::include_dir!("$CARGO_MANIFEST_DIR/../frontend/dist");

/// A file of the frontend compiled into the binary; `/` is `index.html`.
/// Prefers a build-time precompressed sibling the client accepts.
#[cfg(feature = "embedded-frontend")]
fn embedded_frontend(
    uri_path: &str,
    accept: &[(&'static str, &'static str)],
    if_none_match: Option<&HeaderValue>,
) -> Option<Response> {
    let relative = uri_path.trim_start_matches('/');
    let relative = if relative.is_empty() {
        "index.html"
    } else {
        relative
    };
    for &(suffix, enc) in accept {
        let name = format!("{relative}{suffix}");
        if let Some(file) = FRONTEND.get_file(name.as_str()) {
            return Some(static_response(
                file.contents().to_vec(),
                Path::new(relative),
                Some(enc),
                if_none_match,
            ));
        }
    }
    let file = FRONTEND.get_file(relative)?;
    Some(static_response(
        file.contents().to_vec(),
        Path::new(relative),
        None,
        if_none_match,
    ))
}

#[cfg(not(feature = "embedded-frontend"))]
fn embedded_frontend(
    _uri_path: &str,
    _accept: &[(&'static str, &'static str)],
    _if_none_match: Option<&HeaderValue>,
) -> Option<Response> {
    None
}

/// A known path asked with a method it has no route for. To Express that is
/// no route at all: a GET gets the 404 page, anything else "Cannot PUT /path".
async fn no_such_route(req: Request) -> Response {
    if req.method() == axum::http::Method::GET || req.method() == axum::http::Method::HEAD {
        return http::html(StatusCode::NOT_FOUND, NOT_FOUND_PAGE.into());
    }
    let path = req
        .extensions()
        .get::<axum::extract::OriginalUri>()
        .map_or_else(|| req.uri().path().to_string(), |u| u.path().to_string());
    let escaped = path
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;");
    http::html(
        StatusCode::NOT_FOUND,
        format!(
            "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<title>Error</title>\n</head>\n<body>\n<pre>Cannot {} {escaped}</pre>\n</body>\n</html>\n",
            req.method()
        ),
    )
}

/// Drops one trailing slash from the request path (never from `/` itself).
fn without_trailing_slash(uri: &axum::http::Uri) -> Option<axum::http::Uri> {
    let path = uri.path();
    if path.len() < 2 || !path.ends_with('/') {
        return None;
    }
    let trimmed = &path[..path.len() - 1];
    let rewritten = match uri.query() {
        Some(q) => format!("{trimmed}?{q}"),
        None => trimmed.to_string(),
    };
    rewritten.parse().ok()
}

async fn trim_trailing_slash(mut req: Request, next: Next) -> Response {
    if let Some(uri) = without_trailing_slash(req.uri()) {
        *req.uri_mut() = uri;
    }
    next.run(req).await
}

/// `GET /swagger` — the Swagger UI page (loads swagger-ui from a CDN).
async fn swagger_ui() -> Response {
    http::html(StatusCode::OK, swagger::SWAGGER_HTML.into())
}

/// `GET /swagger/openapi.json` — the generated OpenAPI 3.0 document.
async fn swagger_spec() -> Response {
    use axum::response::IntoResponse;
    (
        [(header::CONTENT_TYPE, "application/json")],
        swagger::openapi_json(),
    )
        .into_response()
}

pub struct WebServer {
    shutdown: Arc<Notify>,
    task: tokio::task::JoinHandle<()>,
    robot_hubs: Arc<robot_router::RobotSseHubs>,
    log_hub: Arc<sse::SseHub>,
}

/// Builds the whole application router.
pub fn build_router(app: AppState) -> (Router, Arc<robot_router::RobotSseHubs>, Arc<sse::SseHub>) {
    let (robot, robot_hubs) = robot_router::router(app.robot.clone());
    let (valetudo, log_hub) = valetudo_router::router(app.clone());

    let mut api = Router::new()
        .nest("/api/v2/robot", robot)
        .nest("/api/v2/valetudo", valetudo)
        .nest("/api/v2/events", events_router::router(app.clone()))
        .nest("/api/v2/mqtt", mqtt_router::router(app.clone()))
        .nest(
            "/api/v2/networkadvertisement",
            network_advertisement_router::router(app.clone()),
        )
        .nest("/api/v2/ntpclient", ntp_client_router::router(app.clone()))
        .nest("/api/v2/timers", timer_router::router(app.clone()))
        .nest("/api/v2/system", system_router::router(app.clone()))
        .nest("/api/v2/updater", updater_router::router(app.clone()))
        .nest("/_ssdp", ssdp_router::router(app.clone()));
    if let Some(extra) = app.robot.extra_routes() {
        api = api.merge(extra);
    }
    // Swagger UI + the generated OpenAPI document.
    api = api
        .route("/swagger", axum::routing::get(swagger_ui))
        .route("/swagger/openapi.json", axum::routing::get(swagger_spec));
    let authenticated = api
        .fallback(static_or_not_found)
        .method_not_allowed_fallback(no_such_route)
        .layer(middleware::from_fn_with_state(
            app.robot.core().clone(),
            validation::validate,
        ))
        .layer(middleware::from_fn_with_state(app.clone(), basic_auth));
    // The killswitch is reachable without credentials.
    let router = match killswitch_router::router(&app.robot) {
        Some(killswitch) => Router::new()
            .nest("/_killswitch", killswitch)
            .fallback_service(authenticated),
        None => authenticated,
    };
    // Express ignores a trailing slash when it matches a route.
    let router = Router::new()
        .fallback_service(router)
        .layer(middleware::from_fn(trim_trailing_slash))
        .layer(middleware::from_fn_with_state(
            app.clone(),
            external_access_check,
        ))
        .layer(middleware::from_fn(common_headers))
        .layer(middleware::from_fn(validation::parse_json_body))
        .layer(tower_http::compression::CompressionLayer::new());
    (router, robot_hubs, log_hub)
}

impl WebServer {
    pub async fn start(app: AppState) -> std::io::Result<Self> {
        let port = app
            .config
            .get_path(&["webserver", "port"])
            .as_u64()
            .unwrap_or(80) as u16;
        let (router, robot_hubs, log_hub) = build_router(app);
        // Dual-stack where the host allows it, IPv4 otherwise.
        let listener = match tokio::net::TcpListener::bind(("::", port)).await {
            Ok(l) => l,
            Err(_) => tokio::net::TcpListener::bind(("0.0.0.0", port)).await?,
        };
        log_info!("Webserver running on port {port}");
        let shutdown = Arc::new(Notify::new());
        let signal = shutdown.clone();
        let task = tokio::spawn(async move {
            let service = router.into_make_service_with_connect_info::<SocketAddr>();
            let result = axum::serve(listener, service)
                .with_graceful_shutdown(async move { signal.notified().await })
                .await;
            if let Err(e) = result {
                crate::log_error!("Webserver error: {e}");
            }
        });
        Ok(Self {
            shutdown,
            task,
            robot_hubs,
            log_hub,
        })
    }

    pub async fn shutdown(self) {
        log_debug!("Webserver shutdown in progress...");
        self.robot_hubs.shutdown();
        self.log_hub.shutdown();
        self.shutdown.notify_one();
        let _ = self.task.await;
        log_debug!("Webserver shutdown done");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trailing_slashes_are_trimmed() {
        let t = |s: &str| without_trailing_slash(&s.parse().unwrap()).map(|u| u.to_string());
        assert_eq!(t("/api/v2/robot/"), Some("/api/v2/robot".into()));
        assert_eq!(t("/api/v2/robot/?a=1"), Some("/api/v2/robot?a=1".into()));
        assert_eq!(t("/"), None);
        assert_eq!(t("/api/v2/robot"), None);
    }

    #[test]
    fn local_addresses() {
        for ok in [
            "127.0.0.1",
            "192.168.1.5",
            "10.0.0.1",
            "169.254.1.1",
            "::1",
            "fe80::1",
            "fd00::1",
            "::ffff:192.168.0.2",
        ] {
            assert!(is_local_address(ok.parse().unwrap()), "{ok}");
        }
        for no in ["8.8.8.8", "2001:db8::1", "::ffff:8.8.8.8"] {
            assert!(!is_local_address(no.parse().unwrap()), "{no}");
        }
    }

    #[test]
    fn static_paths_stay_inside_the_root() {
        let root = Path::new("/srv/www");
        assert_eq!(
            resolve_static(root, "/a/b.js"),
            Some(PathBuf::from("/srv/www/a/b.js"))
        );
        assert_eq!(resolve_static(root, "/../etc/passwd"), None);
        assert_eq!(resolve_static(root, "/a/../../x"), None);
    }

    #[test]
    fn credentials_compare() {
        assert!(constant_time_eq("valetudo", "valetudo"));
        assert!(!constant_time_eq("valetudo", "valetud"));
        assert!(!constant_time_eq("", "x"));
    }

    #[test]
    fn precompressed_encoding_negotiation() {
        let pick = |ae: Option<&str>| {
            let mut b = axum::http::Request::builder().uri("/");
            if let Some(v) = ae {
                b = b.header(header::ACCEPT_ENCODING, v);
            }
            let req = b.body(axum::body::Body::empty()).unwrap();
            accepted_encodings(&req)
        };
        // Brotli wins when offered; gzip is the fallback.
        assert_eq!(pick(Some("gzip, deflate, br")), &[(".br", "br"), (".gz", "gzip")]);
        assert_eq!(pick(Some("br")), &[(".br", "br")]);
        assert_eq!(pick(Some("gzip")), &[(".gz", "gzip")]);
        // A bare "gzip" token must not match inside "x-gzip"; and unknowns/none
        // fall through to the identity file.
        assert!(pick(Some("x-gzip")).is_empty());
        assert!(pick(Some("deflate")).is_empty());
        assert!(pick(None).is_empty());
    }
}
