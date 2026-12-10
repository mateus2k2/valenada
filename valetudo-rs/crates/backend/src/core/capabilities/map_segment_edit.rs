//! Joins and splits the segments (rooms) of the map.

use super::{
    coordinate, non_empty_str, segment, truthy, CapResult, CapabilityType, RegisteredCapability,
};
use crate::webserver::http::{send_status, JsonBody};
use axum::http::StatusCode;
use axum::routing::put;
use axum::Router;
use serde_json::{json, Value as Json};
use std::sync::Arc;
use valetudo_types::core::Coordinate;
use valetudo_types::map::ValetudoMapSegment;

const ROUTER: &str = "MapSegmentEditCapabilityRouter";

#[async_trait::async_trait]
pub trait MapSegmentEditCapability: Send + Sync {
    async fn join_segments(&self, a: ValetudoMapSegment, b: ValetudoMapSegment) -> CapResult;
    /// Splits a segment along the line from `p_a` to `p_b`.
    async fn split_segment(
        &self,
        segment: ValetudoMapSegment,
        p_a: Coordinate,
        p_b: Coordinate,
    ) -> CapResult;
    fn properties(&self) -> Json {
        json!({})
    }
}

pub fn register(cap: Arc<dyn MapSegmentEditCapability>) -> RegisteredCapability {
    let c = cap.clone();
    let routes = Router::new().route(
        "/",
        put(move |JsonBody(body): JsonBody| {
            let c = c.clone();
            async move {
                let bad_request = || send_status(StatusCode::BAD_REQUEST);
                let result = match super::action(&body) {
                    Some("join_segments") => {
                        let (Some(a), Some(b)) = (
                            non_empty_str(&body, "segment_a_id"),
                            non_empty_str(&body, "segment_b_id"),
                        ) else {
                            return bad_request();
                        };
                        c.join_segments(segment(a), segment(b)).await
                    }
                    Some("split_segment") => {
                        if !(truthy(body.get("pA")) && truthy(body.get("pB"))) {
                            return bad_request();
                        }
                        // Points without numeric coordinates are a 400 here;
                        // the original would pass `undefined` on to the robot.
                        let (Some(id), Some(p_a), Some(p_b)) = (
                            non_empty_str(&body, "segment_id"),
                            coordinate(body.get("pA")),
                            coordinate(body.get("pB")),
                        ) else {
                            return bad_request();
                        };
                        c.split_segment(segment(id), p_a, p_b).await
                    }
                    _ => return bad_request(),
                };
                super::answer(ROUTER, "/", &body, result)
            }
        }),
    );
    let p = cap.clone();
    RegisteredCapability::new(
        CapabilityType::MapSegmentEdit,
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
    struct Fake(Mutex<Vec<String>>);

    #[async_trait::async_trait]
    impl MapSegmentEditCapability for Fake {
        async fn join_segments(&self, a: ValetudoMapSegment, b: ValetudoMapSegment) -> CapResult {
            self.0
                .lock()
                .unwrap()
                .push(format!("join {} {}", a.id, b.id));
            Ok(())
        }
        async fn split_segment(
            &self,
            segment: ValetudoMapSegment,
            p_a: Coordinate,
            p_b: Coordinate,
        ) -> CapResult {
            self.0.lock().unwrap().push(format!(
                "split {} {},{} {},{}",
                segment.id, p_a.x, p_a.y, p_b.x, p_b.y
            ));
            Ok(())
        }
    }

    #[tokio::test]
    async fn routes() {
        let fake = Arc::new(Fake::default());
        let cap = register(fake.clone());
        for (body, status) in [
            (
                r#"{"action":"join_segments","segment_a_id":"1","segment_b_id":"2"}"#,
                200,
            ),
            (r#"{"action":"join_segments","segment_a_id":"1"}"#, 400),
            (
                r#"{"action":"join_segments","segment_a_id":"1","segment_b_id":""}"#,
                400,
            ),
            (
                r#"{"action":"split_segment","segment_id":"3","pA":{"x":1,"y":2},"pB":{"x":3,"y":4}}"#,
                200,
            ),
            (
                r#"{"action":"split_segment","segment_id":"3","pA":{"x":1,"y":2}}"#,
                400,
            ),
            (
                r#"{"action":"split_segment","pA":{"x":1,"y":2},"pB":{"x":3,"y":4}}"#,
                400,
            ),
            (r#"{"action":"merge"}"#, 400),
        ] {
            assert_eq!(
                put_request(&cap, "/", body).await.0.as_u16(),
                status,
                "{body}"
            );
        }
        assert_eq!(
            *fake.0.lock().unwrap(),
            vec!["join 1 2".to_string(), "split 3 1,2 3,4".to_string()]
        );
    }
}
