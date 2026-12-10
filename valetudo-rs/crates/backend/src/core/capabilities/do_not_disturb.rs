//! The hours during which the robot stays quiet.

use super::{truthy, CapResult, CapabilityType, RegisteredCapability};
use crate::webserver::http::{send_status, JsonBody};
use axum::http::StatusCode;
use axum::routing::get;
use axum::Router;
use serde_json::{json, Value as Json};
use std::sync::Arc;
use valetudo_types::core::{ScheduleTime, ValetudoDNDConfiguration};

const ROUTER: &str = "DoNotDisturbCapabilityRouter";

#[async_trait::async_trait]
pub trait DoNotDisturbCapability: Send + Sync {
    async fn get_dnd_configuration(&self) -> CapResult<ValetudoDNDConfiguration>;
    async fn set_dnd_configuration(&self, config: ValetudoDNDConfiguration) -> CapResult;
    fn properties(&self) -> Json {
        json!({})
    }
}

/// A member of the wrong type.
#[derive(Debug, PartialEq, Eq)]
struct WrongType;

/// An optional member: `Ok(None)` when absent, `Err` when it has the wrong type.
fn optional<T>(
    value: Option<&Json>,
    convert: impl Fn(&Json) -> Option<T>,
) -> Result<Option<T>, WrongType> {
    match value {
        None => Ok(None),
        Some(v) => convert(v).map(Some).ok_or(WrongType),
    }
}

/// A JSON number without a fraction (`22` or `22.0`).
fn integer(value: &Json) -> Option<i64> {
    value.as_i64().or_else(|| {
        value
            .as_f64()
            .filter(|f| f.fract() == 0.0 && f.abs() < 9e15)
            .map(|f| f as i64)
    })
}

fn time(value: Option<&Json>) -> Result<ScheduleTime, WrongType> {
    Ok(ScheduleTime {
        hour: optional(value.and_then(|v| v.get("hour")), integer)?,
        minute: optional(value.and_then(|v| v.get("minute")), integer)?,
    })
}

/// Builds the configuration a request asks for. As in the original, members
/// the request leaves out stay unset; ones of the wrong type are an error
/// (its schema does not let them through).
fn parse(body: &Json) -> Result<ValetudoDNDConfiguration, WrongType> {
    Ok(ValetudoDNDConfiguration::new(
        optional(body.get("enabled"), Json::as_bool)?,
        time(body.get("start"))?,
        time(body.get("end"))?,
    ))
}

pub fn register(cap: Arc<dyn DoNotDisturbCapability>) -> RegisteredCapability {
    let (g, c) = (cap.clone(), cap.clone());
    let routes = Router::new().route(
        "/",
        get(move || {
            let g = g.clone();
            async move { super::answer_json(ROUTER, "/", g.get_dnd_configuration().await) }
        })
        .put(move |JsonBody(body): JsonBody| {
            let c = c.clone();
            async move {
                if !(truthy(body.get("start")) && truthy(body.get("end"))) {
                    return send_status(StatusCode::BAD_REQUEST);
                }
                let Ok(config) = parse(&body) else {
                    return send_status(StatusCode::BAD_REQUEST);
                };
                super::answer(ROUTER, "/", &body, c.set_dnd_configuration(config).await)
            }
        }),
    );
    let p = cap.clone();
    RegisteredCapability::new(
        CapabilityType::DoNotDisturb,
        cap,
        move || p.properties(),
        routes,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_complete_and_partial_requests() {
        let full = parse(&json!({
            "enabled": false,
            "start": {"hour": 23, "minute": 30.0},
            "end": {"hour": 7, "minute": 0}
        }))
        .unwrap();
        assert_eq!(
            full,
            ValetudoDNDConfiguration::new(
                Some(false),
                ScheduleTime::new(23, 30),
                ScheduleTime::new(7, 0)
            )
        );
        let partial = parse(&json!({"start": {"hour": 1}, "end": {}})).unwrap();
        assert_eq!(partial.enabled, None);
        assert_eq!(
            partial.start,
            ScheduleTime {
                hour: Some(1),
                minute: None
            }
        );
        assert_eq!(partial.end, ScheduleTime::default());
    }

    #[test]
    fn rejects_members_of_the_wrong_type() {
        assert!(parse(&json!({"enabled": "yes", "start": {}, "end": {}})).is_err());
        assert!(parse(&json!({"start": {"hour": 1.5}, "end": {}})).is_err());
        assert!(parse(&json!({"start": {"hour": "1"}, "end": {}})).is_err());
    }
}
