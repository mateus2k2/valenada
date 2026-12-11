//! Thresholds, curtains and ramps the user marks on the map.

use super::{coordinate, CapResult, CapabilityType, RegisteredCapability};
use crate::webserver::http::{send_status, JsonBody};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::put;
use axum::Router;
use serde_json::{json, Value as Json};
use std::sync::Arc;
use valetudo_types::core::{MapAnnotationType, ValetudoMapAnnotation};

const ROUTER: &str = "MapAnnotationsCapabilityRouter";

#[async_trait::async_trait]
pub trait MapAnnotationsCapability: Send + Sync {
    fn supported_annotation_types(&self) -> Vec<MapAnnotationType> {
        Vec::new()
    }
    /// Replaces all annotations on the map.
    async fn set_map_annotations(&self, annotations: Vec<ValetudoMapAnnotation>) -> CapResult;
    fn properties(&self) -> Json {
        json!({ "supportedAnnotationTypes": self.supported_annotation_types() })
    }
}

/// Builds the annotations of a request.
///
/// The original builds them outside its error handling, so an annotation
/// without a `points` array or with fewer than two points ends in its web
/// server's bare 500. A type or coordinate its schema would not accept is a
/// 400 here.
fn parse(items: &[Json]) -> Result<Vec<ValetudoMapAnnotation>, Response> {
    let bad_request = || send_status(StatusCode::BAD_REQUEST);
    let thrown = || send_status(StatusCode::INTERNAL_SERVER_ERROR);
    let mut annotations = Vec::with_capacity(items.len());
    for item in items {
        let points = item
            .get("points")
            .and_then(Json::as_array)
            .ok_or_else(thrown)?;
        let type_ = item
            .get("type")
            .and_then(Json::as_str)
            .and_then(MapAnnotationType::parse)
            .ok_or_else(bad_request)?;
        let points = points
            .iter()
            .map(|p| match p {
                Json::Null => Err(thrown()),
                p => coordinate(Some(p)).ok_or_else(bad_request),
            })
            .collect::<Result<Vec<_>, _>>()?;
        annotations.push(ValetudoMapAnnotation::new(type_, points).map_err(|_| thrown())?);
    }
    Ok(annotations)
}

pub fn register(cap: Arc<dyn MapAnnotationsCapability>) -> RegisteredCapability {
    let c = cap.clone();
    let routes = Router::new().route(
        "/",
        put(move |JsonBody(body): JsonBody| {
            let c = c.clone();
            async move {
                let Some(items) = body.as_array() else {
                    return send_status(StatusCode::BAD_REQUEST);
                };
                let annotations = match parse(items) {
                    Ok(a) => a,
                    Err(response) => return response,
                };
                super::answer(ROUTER, "/", &body, c.set_map_annotations(annotations).await)
            }
        }),
    );
    let p = cap.clone();
    RegisteredCapability::new(
        CapabilityType::MapAnnotations,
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
    struct Fake(Mutex<Vec<ValetudoMapAnnotation>>);

    #[async_trait::async_trait]
    impl MapAnnotationsCapability for Fake {
        fn supported_annotation_types(&self) -> Vec<MapAnnotationType> {
            vec![MapAnnotationType::Threshold, MapAnnotationType::Ramp]
        }
        async fn set_map_annotations(&self, annotations: Vec<ValetudoMapAnnotation>) -> CapResult {
            *self.0.lock().unwrap() = annotations;
            Ok(())
        }
    }

    #[tokio::test]
    async fn routes() {
        let fake = Arc::new(Fake::default());
        let cap = register(fake.clone());
        assert_eq!(
            get(&cap, "/properties").await.1,
            r#"{"supportedAnnotationTypes":["threshold","ramp"]}"#
        );
        assert_eq!(
            put_request(
                &cap,
                "/",
                r#"[{"type":"ramp","points":[{"x":1,"y":2},{"x":3,"y":4}]}]"#
            )
            .await,
            (StatusCode::OK, "OK".into())
        );
        assert_eq!(fake.0.lock().unwrap()[0].type_, MapAnnotationType::Ramp);
        for (body, status) in [
            (r#"{"type":"ramp"}"#, 400),
            (r#"[{"type":"ramp","points":[{"x":1,"y":2}]}]"#, 500),
            (r#"[{"type":"ramp"}]"#, 500),
            (
                r#"[{"type":"moat","points":[{"x":1,"y":2},{"x":3,"y":4}]}]"#,
                400,
            ),
            (r#"[{"type":"ramp","points":[{"x":1},{"x":3,"y":4}]}]"#, 400),
        ] {
            assert_eq!(
                put_request(&cap, "/", body).await.0.as_u16(),
                status,
                "{body}"
            );
        }
    }
}
