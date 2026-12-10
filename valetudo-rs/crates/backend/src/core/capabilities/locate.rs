use super::{CapResult, CapabilityType, RegisteredCapability};
use crate::webserver::http::{capability_error, send_status, JsonBody};
use axum::http::StatusCode;
use axum::routing::put;
use axum::Router;
use serde_json::{json, Value as Json};
use std::sync::Arc;

#[async_trait::async_trait]
pub trait LocateCapability: Send + Sync {
    /// Makes the robot play a sound so it can be found.
    async fn locate(&self) -> CapResult;
    fn properties(&self) -> Json {
        json!({})
    }
}

pub fn register(cap: Arc<dyn LocateCapability>) -> RegisteredCapability {
    let c = cap.clone();
    let routes = Router::new().route(
        "/",
        put(move |JsonBody(body): JsonBody| {
            let c = c.clone();
            async move {
                if body.get("action").and_then(Json::as_str) != Some("locate") {
                    return send_status(StatusCode::BAD_REQUEST);
                }
                match c.locate().await {
                    Ok(()) => send_status(StatusCode::OK),
                    Err(e) => capability_error("LocateCapabilityRouter", "/", &body, &e),
                }
            }
        }),
    );
    let p = cap.clone();
    RegisteredCapability::new(CapabilityType::Locate, cap, move || p.properties(), routes)
}
