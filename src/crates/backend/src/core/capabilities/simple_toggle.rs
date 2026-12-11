//! Settings that are either on or off (carpet mode, key lock, ...).

use super::{CapResult, CapabilityError, CapabilityType, RegisteredCapability};
use crate::webserver::http::{capability_error, json as json_response, send_status, JsonBody};
use axum::http::StatusCode;
use axum::routing::get;
use axum::Router;
use serde_json::{json, Value as Json};
use std::sync::Arc;

#[async_trait::async_trait]
pub trait SimpleToggleCapability: Send + Sync {
    async fn is_enabled(&self) -> CapResult<bool>;
    async fn enable(&self) -> CapResult;
    async fn disable(&self) -> CapResult;
    fn properties(&self) -> Json {
        json!({})
    }
}

/// Registers a toggle as `type_`.
pub fn register(
    type_: CapabilityType,
    cap: Arc<dyn SimpleToggleCapability>,
) -> RegisteredCapability {
    let (g, c) = (cap.clone(), cap.clone());
    let routes = Router::new().route(
        "/",
        get(move || {
            let g = g.clone();
            async move {
                match g.is_enabled().await {
                    Ok(enabled) => json_response(&json!({ "enabled": enabled })),
                    Err(e) => {
                        capability_error("SimpleToggleCapabilityRouter", "/", &Json::Null, &e)
                    }
                }
            }
        })
        .put(move |JsonBody(body): JsonBody| {
            let c = c.clone();
            async move {
                let result = match body.get("action").and_then(Json::as_str) {
                    Some("enable") => c.enable().await,
                    Some("disable") => c.disable().await,
                    _ => Err(CapabilityError::msg("Invalid action")),
                };
                match result {
                    Ok(()) => send_status(StatusCode::OK),
                    Err(e) => capability_error("SimpleToggleCapabilityRouter", "/", &body, &e),
                }
            }
        }),
    );
    let p = cap.clone();
    RegisteredCapability::new(type_, cap, move || p.properties(), routes)
}
