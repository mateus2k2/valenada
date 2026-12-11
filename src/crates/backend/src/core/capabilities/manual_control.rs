//! Drives the robot around step by step.

use super::{CapResult, CapabilityType, RegisteredCapability};
use crate::webserver::http::{send_status, JsonBody};
use axum::http::StatusCode;
use axum::routing::get;
use axum::Router;
use serde_json::{json, Value as Json};
use std::sync::Arc;
use valetudo_types::core::ManualControlMovementCommand;

const ROUTER: &str = "ManualControlCapabilityRouter";

#[async_trait::async_trait]
pub trait ManualControlCapability: Send + Sync {
    fn supported_movement_commands(&self) -> Vec<ManualControlMovementCommand>;
    async fn enable_manual_control(&self) -> CapResult;
    async fn disable_manual_control(&self) -> CapResult;
    async fn manual_control_active(&self) -> CapResult<bool>;
    async fn manual_control(&self, command: ManualControlMovementCommand) -> CapResult;
    fn properties(&self) -> Json {
        json!({ "supportedMovementCommands": self.supported_movement_commands() })
    }
}

pub fn register(cap: Arc<dyn ManualControlCapability>) -> RegisteredCapability {
    let (g, c) = (cap.clone(), cap.clone());
    let routes = Router::new().route(
        "/",
        get(move || {
            let g = g.clone();
            async move {
                let active = g.manual_control_active().await;
                super::answer_json(ROUTER, "/", active.map(|a| json!({ "enabled": a })))
            }
        })
        .put(move |JsonBody(body): JsonBody| {
            let c = c.clone();
            async move {
                let result = match super::action(&body) {
                    Some("enable") => c.enable_manual_control().await,
                    Some("disable") => c.disable_manual_control().await,
                    Some("move") => {
                        // Only the known commands get past the original's schema.
                        let Some(command) = body
                            .get("movementCommand")
                            .and_then(Json::as_str)
                            .and_then(ManualControlMovementCommand::parse)
                        else {
                            return send_status(StatusCode::BAD_REQUEST);
                        };
                        c.manual_control(command).await
                    }
                    _ => return send_status(StatusCode::BAD_REQUEST),
                };
                super::answer(ROUTER, "/", &body, result)
            }
        }),
    );
    let p = cap.clone();
    RegisteredCapability::new(
        CapabilityType::ManualControl,
        cap,
        move || p.properties(),
        routes,
    )
}
