use super::{CapResult, CapabilityType, RegisteredCapability};
use crate::webserver::http::{capability_error, send_status, JsonBody};
use axum::http::StatusCode;
use axum::routing::put;
use axum::Router;
use serde_json::{json, Value as Json};
use std::sync::Arc;

#[async_trait::async_trait]
pub trait BasicControlCapability: Send + Sync {
    async fn start(&self) -> CapResult;
    async fn stop(&self) -> CapResult;
    async fn pause(&self) -> CapResult;
    async fn home(&self) -> CapResult;
    fn properties(&self) -> Json {
        json!({})
    }
}

pub fn register(cap: Arc<dyn BasicControlCapability>) -> RegisteredCapability {
    let c = cap.clone();
    let routes = Router::new().route(
        "/",
        put(move |JsonBody(body): JsonBody| {
            let c = c.clone();
            async move {
                let result = match body.get("action").and_then(Json::as_str) {
                    Some("start") => c.start().await,
                    Some("stop") => c.stop().await,
                    Some("pause") => c.pause().await,
                    Some("home") => c.home().await,
                    _ => return send_status(StatusCode::BAD_REQUEST),
                };
                match result {
                    Ok(()) => send_status(StatusCode::OK),
                    Err(e) => capability_error("BasicControlCapabilityRouter", "/", &body, &e),
                }
            }
        }),
    );
    let p = cap.clone();
    RegisteredCapability::new(
        CapabilityType::BasicControl,
        cap,
        move || p.properties(),
        routes,
    )
}
