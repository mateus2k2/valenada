//! Brushes, filters and other parts that wear out.

use super::{CapResult, CapabilityType, RegisteredCapability};
use crate::events::{ValetudoEvent, ValetudoEventStore};
use crate::webserver::http::{send_status, JsonBody};
use axum::extract::Path;
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get, put};
use axum::Router;
use serde_json::{json, Value as Json};
use std::sync::Arc;
use valetudo_types::core::ValetudoConsumable;

const ROUTER: &str = "ConsumableMonitoringCapabilityRouter";

#[async_trait::async_trait]
pub trait ConsumableMonitoringCapability: Send + Sync {
    async fn get_consumables(&self) -> CapResult<Vec<ValetudoConsumable>>;

    /// Marks a consumable as replaced. `sub_type` is `None` when the request
    /// named none.
    async fn reset_consumable(&self, type_: &str, sub_type: Option<&str>) -> CapResult;

    fn properties(&self) -> Json {
        json!({ "availableConsumables": [] })
    }
}

/// Raises a "consumable depleted" event for every consumable with nothing
/// left. Implementations call this when they fetch the consumables.
pub fn raise_event_if_required(store: &ValetudoEventStore, consumables: &[ValetudoConsumable]) {
    for consumable in consumables {
        if consumable.remaining.value == 0.0 {
            store.raise(ValetudoEvent::consumable_depleted(
                consumable.type_.as_str(),
                consumable.sub_type.as_str(),
            ));
        }
    }
}

/// Marks the "consumable depleted" event of a consumable as processed, if
/// there is one. Implementations call this after a reset.
pub fn mark_events_as_processed(store: &ValetudoEventStore, type_: &str, sub_type: Option<&str>) {
    // The original interpolates a missing sub type as "undefined".
    let sub_type = sub_type.unwrap_or("undefined");
    // No such event is fine.
    let _ = store.set_processed(&format!("consumable_depleted_{type_}_{sub_type}"));
}

async fn reset(
    cap: Arc<dyn ConsumableMonitoringCapability>,
    type_: String,
    sub_type: Option<String>,
    body: Json,
) -> Response {
    if super::action(&body) != Some("reset") {
        return send_status(StatusCode::BAD_REQUEST);
    }
    let path = match &sub_type {
        Some(sub_type) => format!("/{type_}/{sub_type}"),
        None => format!("/{type_}"),
    };
    let result = cap.reset_consumable(&type_, sub_type.as_deref()).await;
    super::answer(ROUTER, &path, &body, result)
}

pub fn register(cap: Arc<dyn ConsumableMonitoringCapability>) -> RegisteredCapability {
    let (g, c1, c2, c3) = (cap.clone(), cap.clone(), cap.clone(), cap.clone());
    let routes = Router::new()
        .route(
            "/",
            get(move || {
                let g = g.clone();
                async move { super::answer_json(ROUTER, "/", g.get_consumables().await) }
            }),
        )
        // `/properties` is a GET route of every capability; as a PUT it is a
        // consumable type like any other.
        .route(
            "/properties",
            put(move |JsonBody(body): JsonBody| reset(c3.clone(), "properties".into(), None, body)),
        )
        .route(
            "/{type}",
            put(move |Path(type_): Path<String>, JsonBody(body): JsonBody| {
                reset(c1.clone(), type_, None, body)
            }),
        )
        .route(
            "/{type}/{sub_type}",
            put(
                move |Path((type_, sub_type)): Path<(String, String)>, JsonBody(body): JsonBody| {
                    reset(c2.clone(), type_, Some(sub_type), body)
                },
            ),
        );
    let p = cap.clone();
    RegisteredCapability::new(
        CapabilityType::ConsumableMonitoring,
        cap,
        move || p.properties(),
        routes,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::capabilities::testing::{get as get_request, put as put_request};
    use crate::core::capabilities::CapabilityError;
    use std::sync::Mutex;
    use valetudo_types::core::{ConsumableSubType, ConsumableType, ConsumableUnit};

    #[derive(Default)]
    struct Fake(Mutex<Vec<(String, Option<String>)>>);

    #[async_trait::async_trait]
    impl ConsumableMonitoringCapability for Fake {
        async fn get_consumables(&self) -> CapResult<Vec<ValetudoConsumable>> {
            Ok(vec![ValetudoConsumable::new(
                ConsumableType::Filter,
                ConsumableSubType::Main,
                0.0,
                ConsumableUnit::Percent,
            )])
        }
        async fn reset_consumable(&self, type_: &str, sub_type: Option<&str>) -> CapResult {
            if type_ == "nope" {
                return Err(CapabilityError::msg("No such consumable"));
            }
            self.0
                .lock()
                .unwrap()
                .push((type_.into(), sub_type.map(str::to_owned)));
            Ok(())
        }
    }

    #[tokio::test]
    async fn routes() {
        let fake = Arc::new(Fake::default());
        let cap = register(fake.clone());
        assert_eq!(
            get_request(&cap, "/").await.1,
            r#"[{"__class":"ValetudoConsumable","metaData":{},"type":"filter","subType":"main","remaining":{"value":0,"unit":"percent"}}]"#
        );
        assert_eq!(
            get_request(&cap, "/properties").await.1,
            r#"{"availableConsumables":[]}"#
        );
        let reset = r#"{"action":"reset"}"#;
        for path in ["/brush/main", "/filter", "/properties"] {
            assert_eq!(
                put_request(&cap, path, reset).await.0,
                StatusCode::OK,
                "{path}"
            );
        }
        assert_eq!(
            *fake.0.lock().unwrap(),
            vec![
                ("brush".to_string(), Some("main".to_string())),
                ("filter".to_string(), None),
                ("properties".to_string(), None)
            ]
        );
        assert_eq!(
            put_request(&cap, "/brush/main", r#"{"action":"replace"}"#)
                .await
                .0,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            put_request(&cap, "/nope", reset).await,
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                r#""No such consumable""#.into()
            )
        );
    }

    #[tokio::test]
    async fn events_follow_the_consumables() {
        let store = ValetudoEventStore::new();
        let consumables = Fake::default().get_consumables().await.unwrap();
        raise_event_if_required(&store, &consumables);
        let id = "consumable_depleted_filter_main";
        assert!(!store.get_by_id(id).unwrap().processed);
        mark_events_as_processed(&store, "filter", Some("main"));
        assert!(store.get_by_id(id).unwrap().processed);
        // Unknown events are ignored.
        mark_events_as_processed(&store, "brush", None);
    }
}
