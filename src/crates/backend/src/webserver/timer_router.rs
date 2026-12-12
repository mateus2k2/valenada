//! `/api/v2/timers`: list, create, change, run and delete timers.

use super::http::{json, send_status, JsonBody};
use super::AppState;
use crate::core::capabilities::CapabilityType;
use crate::log_error;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get, put};
use axum::Router;
use serde_json::{Map, Value as Json};
use valetudo_types::timers::{TimerActionType, TimerPreActionType, TimerProperties, ValetudoTimer};

/// Why a request body cannot become a timer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerError {
    /// A required member is missing or of the wrong type: 400.
    Invalid,
    /// The body is shaped in a way the original trips over: 500.
    Broken,
}

/// `params` of an action or pre-action. Reading a member of a missing one
/// is what the original fails on.
fn params(definition: &Json) -> Result<&Json, TimerError> {
    match definition.get("params") {
        None | Some(Json::Null) => Err(TimerError::Broken),
        Some(params) => Ok(params),
    }
}

/// Copies the members of `source` that are present, in the given order.
fn pick(source: &Json, keys: &[&str]) -> Json {
    let mut out = Map::new();
    for key in keys {
        if let Some(value) = source.get(key) {
            out.insert((*key).to_string(), value.clone());
        }
    }
    Json::Object(out)
}

fn entry(type_: &str, params: Json) -> Json {
    let mut out = Map::new();
    out.insert("type".into(), type_.into());
    out.insert("params".into(), params);
    Json::Object(out)
}

/// The action to store for a request body, or `None` for an unknown type.
/// Only known members are kept.
pub fn map_action_from_body(body: &Json) -> Result<Option<Json>, TimerError> {
    let action = body.get("action").ok_or(TimerError::Invalid)?;
    let type_ = action
        .get("type")
        .and_then(Json::as_str)
        .ok_or(TimerError::Invalid)?;
    match TimerActionType::parse(type_) {
        Some(TimerActionType::FullCleanup) => Ok(Some(entry(type_, Json::Object(Map::new())))),
        Some(TimerActionType::SegmentCleanup) => Ok(Some(entry(
            type_,
            pick(
                params(action)?,
                &["segment_ids", "iterations", "custom_order"],
            ),
        ))),
        None => Ok(None),
    }
}

/// The pre-actions to store for a request body. Unknown ones are dropped.
pub fn map_pre_actions_from_body(body: &Json) -> Result<Json, TimerError> {
    let mut out = Vec::new();
    for pre_action in body
        .get("pre_actions")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
    {
        if pre_action.is_null() {
            return Err(TimerError::Broken);
        }
        let Some(type_) = pre_action
            .get("type")
            .and_then(Json::as_str)
            .filter(|t| TimerPreActionType::parse(t).is_some())
        else {
            continue;
        };
        out.push(entry(type_, pick(params(pre_action)?, &["value"])));
    }
    Ok(Json::Array(out))
}

/// The first 24 UTF-16 code units of a label, as `String.substring` counts.
fn truncate_label(label: &str) -> String {
    let mut units = 0;
    label
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= 24
        })
        .collect()
}

/// Builds the timer to store from a request body, with the given id or a
/// new one.
pub fn timer_from_body(id: Option<&str>, body: &Json) -> Result<Json, TimerError> {
    let (Some(dow), Some(hour), Some(minute)) = (
        body.get("dow").and_then(Json::as_array),
        body.get("hour").filter(|h| h.is_number()),
        body.get("minute").filter(|m| m.is_number()),
    ) else {
        return Err(TimerError::Invalid);
    };
    // An unknown action type is only rejected after the pre-actions were read.
    let action = map_action_from_body(body)?;
    let pre_actions = map_pre_actions_from_body(body)?;
    let action = action.ok_or(TimerError::Invalid)?;

    let mut dow = dow.clone();
    if dow.iter().all(Json::is_number) {
        dow.sort_by(|a, b| {
            let (a, b) = (a.as_f64().unwrap_or(0.0), b.as_f64().unwrap_or(0.0));
            a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal)
        });
    }

    let mut timer = Map::new();
    timer.insert("__class".into(), ValetudoTimer::CLASS.into());
    timer.insert("metaData".into(), Json::Object(Map::new()));
    timer.insert(
        "id".into(),
        id.map_or_else(|| uuid::Uuid::new_v4().to_string(), str::to_string)
            .into(),
    );
    timer.insert(
        "enabled".into(),
        (body.get("enabled") == Some(&Json::Bool(true))).into(),
    );
    if let Some(label) = body
        .get("label")
        .and_then(Json::as_str)
        .filter(|l| !l.is_empty())
    {
        timer.insert("label".into(), truncate_label(label).into());
    }
    timer.insert("dow".into(), Json::Array(dow));
    timer.insert("hour".into(), hour.clone());
    timer.insert("minute".into(), minute.clone());
    timer.insert("action".into(), action);
    timer.insert("pre_actions".into(), pre_actions);
    Ok(Json::Object(timer))
}

/// The timers to serve: the robot's own scheduler when it has one, otherwise
/// the config-backed store.
async fn timers(app: &AppState) -> Map<String, Json> {
    if let Some(backend) = app.robot.native_timers() {
        return backend.list().await.unwrap_or_else(|e| {
            log_error!("Error reading native timers: {e}");
            Map::new()
        });
    }
    match app.config.get("timers") {
        Json::Object(timers) => timers,
        _ => Map::new(),
    }
}

/// Stores the timer built from `body` under its id — into the robot's own
/// scheduler when it has one, otherwise the config.
async fn store(app: &AppState, id: Option<&str>, body: &Json) -> Response {
    match timer_from_body(id, body) {
        Ok(timer) => {
            if let Some(backend) = app.robot.native_timers() {
                return match backend.upsert(&timer).await {
                    Ok(()) => send_status(StatusCode::OK),
                    Err(e) => {
                        log_error!("Error writing native timer: {e}");
                        send_status(StatusCode::INTERNAL_SERVER_ERROR)
                    }
                };
            }
            let mut timers = match app.config.get("timers") {
                Json::Object(timers) => timers,
                _ => Map::new(),
            };
            let id = timer
                .get("id")
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_string();
            // An existing timer keeps its place in the list.
            timers.insert(id, timer);
            app.config.set("timers", Json::Object(timers));
            send_status(StatusCode::OK)
        }
        Err(TimerError::Invalid) => send_status(StatusCode::BAD_REQUEST),
        Err(TimerError::Broken) => {
            log_error!(
                "Unhandled WebServer Error: the timer's action or one of its pre-actions lacks \"params\""
            );
            send_status(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

fn properties(app: &AppState) -> TimerProperties {
    let has = |type_| app.robot.core().has_capability(type_);
    let mut properties = TimerProperties::default();
    if has(CapabilityType::BasicControl) {
        properties
            .supported_actions
            .push(TimerActionType::FullCleanup);
    }
    if has(CapabilityType::MapSegmentation) {
        properties
            .supported_actions
            .push(TimerActionType::SegmentCleanup);
    }
    for (capability, pre_action) in [
        (
            CapabilityType::FanSpeedControl,
            TimerPreActionType::FanSpeedControl,
        ),
        (
            CapabilityType::WaterUsageControl,
            TimerPreActionType::WaterUsageControl,
        ),
        (
            CapabilityType::OperationModeControl,
            TimerPreActionType::OperationModeControl,
        ),
    ] {
        if has(capability) {
            properties.supported_pre_actions.push(pre_action);
        }
    }
    properties
}

async fn put_timer_action(
    State(app): State<AppState>,
    Path(id): Path<String>,
    JsonBody(body): JsonBody,
) -> Response {
    let Some(timer) = timers(&app).await.get(&id).cloned() else {
        return send_status(StatusCode::NOT_FOUND);
    };
    if body.get("action").and_then(Json::as_str) != Some("execute_now") {
        return send_status(StatusCode::BAD_REQUEST);
    }
    match app.services.scheduler.execute_timer(&timer).await {
        Ok(()) => send_status(StatusCode::OK),
        Err(e) => {
            log_error!("Error while manually executing timer {id} {e}");
            send_status(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

pub fn router(app: AppState) -> Router {
    Router::new()
        .route(
            "/",
            get(|State(app): State<AppState>| async move { json(&timers(&app).await) }).post(
                |State(app): State<AppState>, JsonBody(body): JsonBody| async move {
                    store(&app, None, &body).await
                },
            ),
        )
        .route(
            "/properties",
            get(|State(app): State<AppState>| async move { json(&properties(&app)) }),
        )
        .route(
            "/{id}",
            get(
                |State(app): State<AppState>, Path(id): Path<String>| async move {
                    match timers(&app).await.get(&id) {
                        Some(timer) => json(timer),
                        None => send_status(StatusCode::NOT_FOUND),
                    }
                },
            )
            .put(
                |State(app): State<AppState>, Path(id): Path<String>, JsonBody(body): JsonBody| async move {
                    if !timers(&app).await.contains_key(&id) {
                        return send_status(StatusCode::NOT_FOUND);
                    }
                    store(&app, Some(&id), &body).await
                },
            )
            .delete(
                |State(app): State<AppState>, Path(id): Path<String>| async move {
                    if let Some(backend) = app.robot.native_timers() {
                        return match backend.delete(&id).await {
                            Ok(()) => send_status(StatusCode::OK),
                            Err(e) => {
                                log_error!("Error deleting native timer: {e}");
                                send_status(StatusCode::INTERNAL_SERVER_ERROR)
                            }
                        };
                    }
                    let mut timers = match app.config.get("timers") {
                        Json::Object(timers) => timers,
                        _ => Map::new(),
                    };
                    // Keeps the order of the remaining timers.
                    if timers.shift_remove(&id).is_none() {
                        return send_status(StatusCode::NOT_FOUND);
                    }
                    app.config.set("timers", Json::Object(timers));
                    send_status(StatusCode::OK)
                },
            ),
        )
        .route("/{id}/action", put(put_timer_action))
        .with_state(app)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn body() -> Json {
        json!({
            "enabled": true, "label": "Weekdays", "dow": [5, 1, 3], "hour": 8, "minute": 15,
            "action": {"type": "segment_cleanup", "params": {
                "custom_order": true, "segment_ids": ["7", "15"], "iterations": 2, "extra": 1}},
            "pre_actions": [
                {"type": "fan_speed_control", "params": {"value": "max", "extra": 1}},
                {"type": "sing", "params": {"value": "la"}},
                {"type": "water_usage_control", "params": {}}
            ],
            "extra": true
        })
    }

    #[test]
    fn a_timer_is_built_in_the_stored_shape() {
        let timer = timer_from_body(Some("abc"), &body()).unwrap();
        assert_eq!(
            serde_json::to_string(&timer).unwrap(),
            concat!(
                r#"{"__class":"ValetudoTimer","metaData":{},"id":"abc","enabled":true,"label":"Weekdays","#,
                r#""dow":[1,3,5],"hour":8,"minute":15,"#,
                r#""action":{"type":"segment_cleanup","params":{"segment_ids":["7","15"],"iterations":2,"custom_order":true}},"#,
                r#""pre_actions":[{"type":"fan_speed_control","params":{"value":"max"}},{"type":"water_usage_control","params":{}}]}"#
            )
        );
        // What is stored is what the shared type describes.
        let typed: ValetudoTimer = serde_json::from_value(timer.clone()).unwrap();
        assert_eq!(typed.dow, [1, 3, 5]);
        assert_eq!(serde_json::to_value(&typed).unwrap(), timer);
    }

    #[test]
    fn defaults_and_generated_ids() {
        let minimal =
            json!({"dow": [0], "hour": 0, "minute": 0, "action": {"type": "full_cleanup"}});
        let timer = timer_from_body(None, &minimal).unwrap();
        assert_eq!(timer["enabled"], json!(false));
        assert!(timer.get("label").is_none());
        assert_eq!(
            timer["action"],
            json!({"type": "full_cleanup", "params": {}})
        );
        assert_eq!(timer["pre_actions"], json!([]));
        assert!(uuid::Uuid::parse_str(timer["id"].as_str().unwrap()).is_ok());
        // Only `true` enables; an empty label is no label.
        let mut odd = minimal.clone();
        odd["enabled"] = json!("yes");
        odd["label"] = json!("");
        let timer = timer_from_body(None, &odd).unwrap();
        assert_eq!(timer["enabled"], json!(false));
        assert!(timer.get("label").is_none());
    }

    #[test]
    fn labels_are_cut_to_24_utf16_units() {
        assert_eq!(
            truncate_label("abcdefghijklmnopqrstuvwxyz"),
            "abcdefghijklmnopqrstuvwx"
        );
        assert_eq!(truncate_label("short"), "short");
        // Each emoji is two units; a pair is never split.
        assert_eq!(truncate_label(&"😀".repeat(13)), "😀".repeat(12));
        assert_eq!(
            truncate_label(&format!("a{}", "😀".repeat(12))),
            format!("a{}", "😀".repeat(11))
        );
    }

    #[test]
    fn invalid_bodies_are_rejected() {
        let invalid = |change: fn(&mut Json)| {
            let mut b = body();
            change(&mut b);
            timer_from_body(None, &b)
        };
        assert_eq!(
            invalid(|b| b["dow"] = json!("monday")),
            Err(TimerError::Invalid)
        );
        assert_eq!(
            invalid(|b| b["hour"] = json!("8")),
            Err(TimerError::Invalid)
        );
        assert_eq!(
            invalid(|b| {
                b.as_object_mut().unwrap().remove("minute");
            }),
            Err(TimerError::Invalid)
        );
        assert_eq!(
            invalid(|b| {
                b.as_object_mut().unwrap().remove("action");
            }),
            Err(TimerError::Invalid)
        );
        assert_eq!(
            invalid(|b| b["action"] = json!({"type": 5})),
            Err(TimerError::Invalid)
        );
        assert_eq!(
            invalid(|b| b["action"] = json!({"type": "dance"})),
            Err(TimerError::Invalid)
        );
        // Shapes the original fails on with an exception.
        assert_eq!(
            invalid(|b| b["action"] = json!({"type": "segment_cleanup"})),
            Err(TimerError::Broken)
        );
        assert_eq!(
            invalid(|b| b["pre_actions"] = json!([{"type": "fan_speed_control"}])),
            Err(TimerError::Broken)
        );
        assert_eq!(
            invalid(|b| b["pre_actions"] = json!([null])),
            Err(TimerError::Broken)
        );
        // The pre-actions are read before an unknown action type is rejected.
        assert_eq!(
            invalid(|b| {
                b["action"] = json!({"type": "dance"});
                b["pre_actions"] = json!([null]);
            }),
            Err(TimerError::Broken)
        );
        // A pre-action list that is not a list is ignored.
        assert!(invalid(|b| b["pre_actions"] = json!("none")).is_ok());
    }
}
