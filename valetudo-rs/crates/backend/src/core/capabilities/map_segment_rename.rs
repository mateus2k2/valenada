//! Names the segments (rooms) of the map.

use super::{non_empty_str, segment, CapResult, CapabilityType, RegisteredCapability};
use crate::webserver::http::{send_status, JsonBody};
use axum::http::StatusCode;
use axum::routing::put;
use axum::Router;
use serde_json::{json, Value as Json};
use std::sync::Arc;
use valetudo_types::map::ValetudoMapSegment;

const ROUTER: &str = "MapSegmentRenameCapabilityRouter";

#[async_trait::async_trait]
pub trait MapSegmentRenameCapability: Send + Sync {
    async fn rename_segment(&self, segment: ValetudoMapSegment, name: &str) -> CapResult;
    fn properties(&self) -> Json {
        json!({})
    }
}

pub fn register(cap: Arc<dyn MapSegmentRenameCapability>) -> RegisteredCapability {
    let c = cap.clone();
    let routes = Router::new().route(
        "/",
        put(move |JsonBody(body): JsonBody| {
            let c = c.clone();
            async move {
                // An empty name is allowed; it removes the name.
                let (Some("rename_segment"), Some(id), Some(name)) = (
                    super::action(&body),
                    non_empty_str(&body, "segment_id"),
                    body.get("name").and_then(Json::as_str),
                ) else {
                    return send_status(StatusCode::BAD_REQUEST);
                };
                super::answer(
                    ROUTER,
                    "/",
                    &body,
                    c.rename_segment(segment(id), name).await,
                )
            }
        }),
    );
    let p = cap.clone();
    RegisteredCapability::new(
        CapabilityType::MapSegmentRename,
        cap,
        move || p.properties(),
        routes,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::capabilities::testing::put as put_request;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Fake(Mutex<Vec<(String, String)>>);

    #[async_trait::async_trait]
    impl MapSegmentRenameCapability for Fake {
        async fn rename_segment(&self, segment: ValetudoMapSegment, name: &str) -> CapResult {
            self.0.lock().unwrap().push((segment.id, name.into()));
            Ok(())
        }
    }

    #[tokio::test]
    async fn routes() {
        let fake = Arc::new(Fake::default());
        let cap = register(fake.clone());
        for (body, status) in [
            (
                r#"{"action":"rename_segment","segment_id":"4","name":"Hall"}"#,
                200,
            ),
            (
                r#"{"action":"rename_segment","segment_id":"4","name":""}"#,
                200,
            ),
            (r#"{"action":"rename_segment","segment_id":"4"}"#, 400),
            (r#"{"action":"rename_segment","name":"Hall"}"#, 400),
            (r#"{"action":"rename","segment_id":"4","name":"Hall"}"#, 400),
        ] {
            assert_eq!(
                put_request(&cap, "/", body).await.0.as_u16(),
                status,
                "{body}"
            );
        }
        assert_eq!(
            *fake.0.lock().unwrap(),
            vec![
                ("4".to_string(), "Hall".to_string()),
                ("4".to_string(), String::new())
            ]
        );
    }
}
