//! Lists the segments (rooms) of the map and cleans a selection of them.

use super::{number, segment, CapResult, CapabilityType, RegisteredCapability};
use crate::webserver::http::{send_status, JsonBody};
use axum::http::StatusCode;
use axum::routing::get;
use axum::Router;
use serde_json::{json, Value as Json};
use std::sync::Arc;
use valetudo_types::map::{ValetudoMap, ValetudoMapSegment};

const ROUTER: &str = "MapSegmentationCapabilityRouter";

/// How to clean the chosen segments.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SegmentActionOptions {
    /// How often to clean each segment; `None` leaves it to the robot.
    pub iterations: Option<f64>,
    /// Clean the segments in the order given.
    pub custom_order: bool,
    /// Optional per-segment cleaning config (fan speed, water, clean type,
    /// passes), keyed by segment id. A robot that supports it (the S20+ via
    /// its room-clean configs) applies these per room before cleaning; others
    /// ignore it. Raw JSON so the core stays robot-agnostic:
    /// `{ "<id>": { "fanSpeed": "max", "waterGrade": "high",
    ///             "operationMode": "vacuum_and_mop", "iterations": 2 } }`.
    pub segment_configs: Option<Json>,
}

#[async_trait::async_trait]
pub trait MapSegmentationCapability: Send + Sync {
    /// The robot's current map, which is where the segments are read from.
    fn map(&self) -> Arc<ValetudoMap>;

    async fn get_segments(&self) -> CapResult<Vec<ValetudoMapSegment>> {
        Ok(self.map().segments())
    }

    async fn execute_segment_action(
        &self,
        segments: Vec<ValetudoMapSegment>,
        options: SegmentActionOptions,
    ) -> CapResult;

    fn properties(&self) -> Json {
        json!({
            "iterationCount": { "min": 1, "max": 1 },
            "customOrderSupport": false
        })
    }
}

pub fn register(cap: Arc<dyn MapSegmentationCapability>) -> RegisteredCapability {
    let (g, c) = (cap.clone(), cap.clone());
    let routes = Router::new().route(
        "/",
        get(move || {
            let g = g.clone();
            async move { super::answer_json(ROUTER, "/", g.get_segments().await) }
        })
        .put(move |JsonBody(body): JsonBody| {
            let c = c.clone();
            async move {
                let (Some("start_segment_action"), Some(ids)) = (
                    super::action(&body),
                    body.get("segment_ids").and_then(Json::as_array),
                ) else {
                    return send_status(StatusCode::BAD_REQUEST);
                };
                // Ids are strings; the original's schema allows nothing else.
                let Some(segments) = ids
                    .iter()
                    .map(|id| id.as_str().map(segment))
                    .collect::<Option<Vec<_>>>()
                else {
                    return send_status(StatusCode::BAD_REQUEST);
                };
                let options = SegmentActionOptions {
                    iterations: number(body.get("iterations")),
                    custom_order: body.get("customOrder") == Some(&Json::Bool(true)),
                    // The manual segment-clean UI has no per-segment config; only
                    // Valenada timers set these.
                    segment_configs: None,
                };
                super::answer(
                    ROUTER,
                    "/",
                    &body,
                    c.execute_segment_action(segments, options).await,
                )
            }
        }),
    );
    let p = cap.clone();
    RegisteredCapability::new(
        CapabilityType::MapSegmentation,
        cap,
        move || p.properties(),
        routes,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::capabilities::testing::{get as get_request, put};
    use std::sync::Mutex;
    use valetudo_types::map::{LayerType, MapLayer, MapSize};
    use valetudo_types::MetaData;

    struct Fake {
        map: Arc<ValetudoMap>,
        calls: Mutex<Vec<(Vec<String>, SegmentActionOptions)>>,
    }

    #[async_trait::async_trait]
    impl MapSegmentationCapability for Fake {
        fn map(&self) -> Arc<ValetudoMap> {
            self.map.clone()
        }
        async fn execute_segment_action(
            &self,
            segments: Vec<ValetudoMapSegment>,
            options: SegmentActionOptions,
        ) -> CapResult {
            let ids = segments.into_iter().map(|s| s.id).collect();
            self.calls.lock().unwrap().push((ids, options));
            Ok(())
        }
    }

    #[tokio::test]
    async fn routes() {
        let mut meta = MetaData::new();
        meta.insert("segmentId".into(), 17.into());
        meta.insert("name".into(), "Kitchen".into());
        let layer = MapLayer::new(LayerType::Segment, &[0, 0], meta).unwrap();
        let map = ValetudoMap::new(
            MetaData::new(),
            MapSize { x: 10, y: 10 },
            5,
            vec![layer],
            vec![],
            "n".into(),
        );
        let fake = Arc::new(Fake {
            map: Arc::new(map),
            calls: Mutex::new(Vec::new()),
        });
        let cap = register(fake.clone());
        assert_eq!(
            get_request(&cap, "/").await.1,
            r#"[{"__class":"ValetudoMapSegment","metaData":{},"id":"17","name":"Kitchen"}]"#
        );
        assert_eq!(
            get_request(&cap, "/properties").await.1,
            r#"{"iterationCount":{"min":1,"max":1},"customOrderSupport":false}"#
        );
        for (body, status) in [
            (
                r#"{"action":"start_segment_action","segment_ids":["17","3"],"iterations":2,"customOrder":true}"#,
                200,
            ),
            (r#"{"action":"start_segment_action","segment_ids":[]}"#, 200),
            (
                r#"{"action":"start_segment_action","segment_ids":"17"}"#,
                400,
            ),
            (
                r#"{"action":"start_segment_action","segment_ids":[17]}"#,
                400,
            ),
            (r#"{"action":"stop","segment_ids":["17"]}"#, 400),
        ] {
            assert_eq!(put(&cap, "/", body).await.0.as_u16(), status, "{body}");
        }
        assert_eq!(
            *fake.calls.lock().unwrap(),
            vec![
                (
                    vec!["17".to_string(), "3".to_string()],
                    SegmentActionOptions {
                        iterations: Some(2.0),
                        custom_order: true
                    }
                ),
                (vec![], SegmentActionOptions::default())
            ]
        );
    }
}
