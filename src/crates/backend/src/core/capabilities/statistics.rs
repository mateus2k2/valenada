//! Cleaning statistics: of the current (or last) cleanup, or of all time.

use super::{CapResult, CapabilityType, RegisteredCapability};
use axum::routing::get;
use axum::Router;
use serde_json::{json, Value as Json};
use std::sync::Arc;
use valetudo_types::core::ValetudoDataPoint;

const ROUTER: &str = "StatisticsCapabilityRouter";

#[async_trait::async_trait]
pub trait StatisticsCapability: Send + Sync {
    async fn get_statistics(&self) -> CapResult<Vec<ValetudoDataPoint>>;
    fn properties(&self) -> Json {
        json!({ "availableStatistics": [] })
    }
}

/// Registers statistics as `type_` (current or total).
pub fn register(type_: CapabilityType, cap: Arc<dyn StatisticsCapability>) -> RegisteredCapability {
    let g = cap.clone();
    let routes = Router::new().route(
        "/",
        get(move || {
            let g = g.clone();
            async move { super::answer_json(ROUTER, "/", g.get_statistics().await) }
        }),
    );
    let p = cap.clone();
    RegisteredCapability::new(type_, cap, move || p.properties(), routes)
}
