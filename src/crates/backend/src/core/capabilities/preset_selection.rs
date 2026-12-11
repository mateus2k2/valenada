//! Fan speed, water usage and operation mode: pick one of a list of presets.

use super::{CapResult, CapabilityType, RegisteredCapability};
use crate::webserver::http::{capability_error, json as json_response, send_status, JsonBody};
use axum::http::StatusCode;
use axum::routing::{get, put};
use axum::Router;
use serde_json::{json, Value as Json};
use std::sync::Arc;

/// A selectable preset: its name and the robot-specific value behind it.
#[derive(Clone, Debug, PartialEq)]
pub struct ValetudoSelectionPreset {
    pub name: String,
    pub value: Json,
}

impl ValetudoSelectionPreset {
    pub fn new(name: &str, value: impl Into<Json>) -> Self {
        Self {
            name: name.to_string(),
            value: value.into(),
        }
    }
}

#[async_trait::async_trait]
pub trait PresetSelectionCapability: Send + Sync {
    fn presets(&self) -> &[ValetudoSelectionPreset];
    async fn select_preset(&self, preset: &str) -> CapResult;
    fn properties(&self) -> Json {
        json!({})
    }
    fn preset_names(&self) -> Vec<String> {
        self.presets().iter().map(|p| p.name.clone()).collect()
    }
}

/// Registers a preset capability as `type_` (fan speed, water usage or
/// operation mode).
pub fn register(
    type_: CapabilityType,
    cap: Arc<dyn PresetSelectionCapability>,
) -> RegisteredCapability {
    let (g, c) = (cap.clone(), cap.clone());
    let routes = Router::new()
        .route(
            "/presets",
            get(move || {
                let g = g.clone();
                async move { json_response(&g.preset_names()) }
            }),
        )
        .route(
            "/preset",
            put(move |JsonBody(body): JsonBody| {
                let c = c.clone();
                async move {
                    let Some(name) = body
                        .get("name")
                        .and_then(Json::as_str)
                        .filter(|n| !n.is_empty())
                    else {
                        return send_status(StatusCode::BAD_REQUEST);
                    };
                    match c.select_preset(name).await {
                        Ok(()) => send_status(StatusCode::OK),
                        Err(e) => capability_error(
                            "PresetSelectionCapabilityRouter",
                            "/preset",
                            &body,
                            &e,
                        ),
                    }
                }
            }),
        );
    let p = cap.clone();
    RegisteredCapability::new(type_, cap, move || p.properties(), routes)
}
