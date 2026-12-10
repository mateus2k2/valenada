//! Accepts or rejects a new map the robot proposes.

use super::{CapResult, CapabilityError, CapabilityType, RegisteredCapability};
use crate::events::ValetudoEventStore;
use crate::webserver::http::JsonBody;
use axum::routing::get;
use axum::Router;
use serde_json::{json, Value as Json};
use std::sync::Arc;

const ROUTER: &str = "PendingMapChangeHandlingCapabilityRouter";

/// The id of the event that announces a pending map change.
pub const PENDING_MAP_CHANGE_EVENT_ID: &str = "pending_map_change";

#[async_trait::async_trait]
pub trait PendingMapChangeHandlingCapability: Send + Sync {
    async fn has_pending_change(&self) -> CapResult<bool>;
    async fn accept_change(&self) -> CapResult;
    async fn reject_change(&self) -> CapResult;
    fn properties(&self) -> Json {
        json!({})
    }
}

/// Marks the "pending map change" event as processed, if there is one.
/// Implementations call this once the change is accepted or rejected.
pub fn mark_events_as_processed(store: &ValetudoEventStore) {
    // No such event is fine.
    let _ = store.set_processed(PENDING_MAP_CHANGE_EVENT_ID);
}

pub fn register(cap: Arc<dyn PendingMapChangeHandlingCapability>) -> RegisteredCapability {
    let (g, c) = (cap.clone(), cap.clone());
    let routes = Router::new().route(
        "/",
        get(move || {
            let g = g.clone();
            async move {
                let pending = g.has_pending_change().await;
                super::answer_json(ROUTER, "/", pending.map(|p| json!({ "pending": p })))
            }
        })
        .put(move |JsonBody(body): JsonBody| {
            let c = c.clone();
            async move {
                let result = match super::action(&body) {
                    Some("accept") => c.accept_change().await,
                    Some("reject") => c.reject_change().await,
                    _ => Err(CapabilityError::msg("Invalid action")),
                };
                super::answer(ROUTER, "/", &body, result)
            }
        }),
    );
    let p = cap.clone();
    RegisteredCapability::new(
        CapabilityType::PendingMapChangeHandling,
        cap,
        move || p.properties(),
        routes,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::{class, ValetudoEvent};

    #[test]
    fn marks_the_event_as_processed() {
        let store = ValetudoEventStore::new();
        mark_events_as_processed(&store);
        store.raise(ValetudoEvent::with_id(
            class::PENDING_MAP_CHANGE,
            PENDING_MAP_CHANGE_EVENT_ID,
        ));
        mark_events_as_processed(&store);
        assert!(
            store
                .get_by_id(PENDING_MAP_CHANGE_EVENT_ID)
                .unwrap()
                .processed
        );
    }
}
