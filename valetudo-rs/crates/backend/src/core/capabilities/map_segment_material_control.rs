//! Tells the robot what the floor of a segment is made of.

use super::{non_empty_str, segment, CapResult, CapabilityType, RegisteredCapability};
use crate::webserver::http::{send_status, JsonBody};
use axum::http::StatusCode;
use axum::routing::put;
use axum::Router;
use serde_json::{json, Value as Json};
use std::sync::Arc;
use valetudo_types::map::{material, ValetudoMapSegment};

const ROUTER: &str = "MapSegmentMaterialControlCapabilityRouter";

#[async_trait::async_trait]
pub trait MapSegmentMaterialControlCapability: Send + Sync {
    /// `material` is one of [`valetudo_types::map::material`].
    async fn set_material(&self, segment: ValetudoMapSegment, material: &str) -> CapResult;
    fn properties(&self) -> Json {
        json!({ "supportedMaterials": [material::GENERIC] })
    }
}

pub fn register(cap: Arc<dyn MapSegmentMaterialControlCapability>) -> RegisteredCapability {
    let c = cap.clone();
    let routes = Router::new().route(
        "/",
        put(move |JsonBody(body): JsonBody| {
            let c = c.clone();
            async move {
                let (Some("set_material"), Some(id), Some(material)) = (
                    super::action(&body),
                    non_empty_str(&body, "segment_id"),
                    body.get("material").and_then(Json::as_str),
                ) else {
                    return send_status(StatusCode::BAD_REQUEST);
                };
                super::answer(
                    ROUTER,
                    "/",
                    &body,
                    c.set_material(segment(id), material).await,
                )
            }
        }),
    );
    let p = cap.clone();
    RegisteredCapability::new(
        CapabilityType::MapSegmentMaterialControl,
        cap,
        move || p.properties(),
        routes,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::capabilities::testing::{get, put as put_request};
    use std::sync::Mutex;

    #[derive(Default)]
    struct Fake(Mutex<Vec<(String, String)>>);

    #[async_trait::async_trait]
    impl MapSegmentMaterialControlCapability for Fake {
        async fn set_material(&self, segment: ValetudoMapSegment, material: &str) -> CapResult {
            self.0.lock().unwrap().push((segment.id, material.into()));
            Ok(())
        }
    }

    #[tokio::test]
    async fn routes() {
        let fake = Arc::new(Fake::default());
        let cap = register(fake.clone());
        assert_eq!(
            get(&cap, "/properties").await.1,
            r#"{"supportedMaterials":["generic"]}"#
        );
        for (body, status) in [
            (
                r#"{"action":"set_material","segment_id":"4","material":"wood"}"#,
                200,
            ),
            (r#"{"action":"set_material","segment_id":"4"}"#, 400),
            (r#"{"action":"set_material","material":"wood"}"#, 400),
            (
                r#"{"action":"paint","segment_id":"4","material":"wood"}"#,
                400,
            ),
        ] {
            assert_eq!(
                put_request(&cap, "/", body).await.0.as_u16(),
                status,
                "{body}"
            );
        }
        assert_eq!(
            *fake.0.lock().unwrap(),
            vec![("4".to_string(), "wood".to_string())]
        );
    }
}
