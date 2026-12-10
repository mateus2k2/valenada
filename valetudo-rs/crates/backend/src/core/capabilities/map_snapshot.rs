//! Stored copies of the map the robot can go back to.

use super::{CapResult, CapabilityType, RegisteredCapability};
use crate::webserver::http::{send_status, JsonBody};
use axum::http::StatusCode;
use axum::routing::get;
use axum::Router;
use serde_json::{json, Value as Json};
use std::sync::Arc;
use valetudo_types::core::ValetudoMapSnapshot;

const ROUTER: &str = "MapSnapshotCapabilityRouter";

#[async_trait::async_trait]
pub trait MapSnapshotCapability: Send + Sync {
    async fn get_snapshots(&self) -> CapResult<Vec<ValetudoMapSnapshot>>;
    async fn restore_snapshot(&self, snapshot: ValetudoMapSnapshot) -> CapResult;
    fn properties(&self) -> Json {
        json!({})
    }
}

pub fn register(cap: Arc<dyn MapSnapshotCapability>) -> RegisteredCapability {
    let (g, c) = (cap.clone(), cap.clone());
    let routes = Router::new().route(
        "/",
        get(move || {
            let g = g.clone();
            async move { super::answer_json(ROUTER, "/", g.get_snapshots().await) }
        })
        .put(move |JsonBody(body): JsonBody| {
            let c = c.clone();
            async move {
                // The id is a string; the original's schema allows nothing else.
                let (Some("restore"), Some(id)) =
                    (super::action(&body), body.get("id").and_then(Json::as_str))
                else {
                    return send_status(StatusCode::BAD_REQUEST);
                };
                super::answer(
                    ROUTER,
                    "/",
                    &body,
                    c.restore_snapshot(ValetudoMapSnapshot::new(id)).await,
                )
            }
        }),
    );
    let p = cap.clone();
    RegisteredCapability::new(
        CapabilityType::MapSnapshot,
        cap,
        move || p.properties(),
        routes,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::capabilities::testing::{get as get_request, put};
    use crate::core::capabilities::CapabilityError;

    struct Fake;

    #[async_trait::async_trait]
    impl MapSnapshotCapability for Fake {
        async fn get_snapshots(&self) -> CapResult<Vec<ValetudoMapSnapshot>> {
            Ok(vec![ValetudoMapSnapshot::new("1")])
        }
        async fn restore_snapshot(&self, snapshot: ValetudoMapSnapshot) -> CapResult {
            if snapshot.id == "1" {
                Ok(())
            } else {
                Err(CapabilityError::msg("No such snapshot"))
            }
        }
    }

    #[tokio::test]
    async fn routes() {
        let cap = register(Arc::new(Fake));
        assert_eq!(
            get_request(&cap, "/").await.1,
            r#"[{"__class":"ValetudoMapSnapshot","metaData":{},"id":"1"}]"#
        );
        assert_eq!(
            put(&cap, "/", r#"{"action":"restore","id":"1"}"#).await.0,
            StatusCode::OK
        );
        assert_eq!(
            put(&cap, "/", r#"{"action":"restore","id":"2"}"#).await,
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                r#""No such snapshot""#.into()
            )
        );
        assert_eq!(
            put(&cap, "/", r#"{"action":"restore"}"#).await.0,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            put(&cap, "/", r#"{"action":"delete","id":"1"}"#).await.0,
            StatusCode::BAD_REQUEST
        );
    }
}
