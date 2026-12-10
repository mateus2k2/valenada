//! Lists the Wi-Fi networks the robot can see.

use super::{CapResult, CapabilityType, RegisteredCapability};
use axum::routing::get;
use axum::Router;
use serde_json::{json, Value as Json};
use std::sync::Arc;
use valetudo_types::core::ValetudoWifiNetwork;

const ROUTER: &str = "WifiScanCapabilityRouter";

#[async_trait::async_trait]
pub trait WifiScanCapability: Send + Sync {
    async fn scan(&self) -> CapResult<Vec<ValetudoWifiNetwork>>;
    fn properties(&self) -> Json {
        json!({})
    }
}

pub fn register(cap: Arc<dyn WifiScanCapability>) -> RegisteredCapability {
    let g = cap.clone();
    let routes = Router::new().route(
        "/",
        get(move || {
            let g = g.clone();
            async move { super::answer_json(ROUTER, "/", g.scan().await) }
        }),
    );
    let p = cap.clone();
    RegisteredCapability::new(
        CapabilityType::WifiScan,
        cap,
        move || p.properties(),
        routes,
    )
}
