//! The volume of the robot's speaker, in percent.

use super::{number, CapResult, CapabilityType, RegisteredCapability};
use crate::webserver::http::{send_status, JsonBody};
use axum::http::StatusCode;
use axum::routing::get;
use axum::Router;
use serde_json::{json, Value as Json};
use std::sync::Arc;
use valetudo_types::core::json_number;

const ROUTER: &str = "SpeakerVolumeControlCapabilityRouter";

#[async_trait::async_trait]
pub trait SpeakerVolumeControlCapability: Send + Sync {
    async fn get_volume(&self) -> CapResult<f64>;
    async fn set_volume(&self, value: f64) -> CapResult;
    fn properties(&self) -> Json {
        json!({})
    }
}

pub fn register(cap: Arc<dyn SpeakerVolumeControlCapability>) -> RegisteredCapability {
    let (g, c) = (cap.clone(), cap.clone());
    let routes = Router::new().route(
        "/",
        get(move || {
            let g = g.clone();
            async move {
                let volume = g.get_volume().await;
                super::answer_json(
                    ROUTER,
                    "/",
                    volume.map(|v| json!({ "volume": json_number(v) })),
                )
            }
        })
        .put(move |JsonBody(body): JsonBody| {
            let c = c.clone();
            async move {
                let (Some("set_volume"), Some(value)) =
                    (super::action(&body), number(body.get("value")))
                else {
                    return send_status(StatusCode::BAD_REQUEST);
                };
                super::answer(ROUTER, "/", &body, c.set_volume(value).await)
            }
        }),
    );
    let p = cap.clone();
    RegisteredCapability::new(
        CapabilityType::SpeakerVolumeControl,
        cap,
        move || p.properties(),
        routes,
    )
}
