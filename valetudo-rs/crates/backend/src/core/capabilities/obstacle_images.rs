//! Photos the robot takes of the obstacles it avoids.

use super::{CapResult, CapabilityError, CapabilityType, RegisteredCapability};
use crate::core::RobotCore;
use crate::log_warn;
use crate::webserver::http::{html, send_status, JsonBody};
use axum::extract::Path;
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use serde_json::{json, Value as Json};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use valetudo_types::core::ImageFileFormat;
use valetudo_types::map::entity_type;

const ROUTER: &str = "ObstacleImagesCapabilityRouter";

#[async_trait::async_trait]
pub trait ObstacleImagesCapability: Send + Sync {
    fn file_format(&self) -> ImageFileFormat;
    /// Width and height of the images in pixels.
    fn dimensions(&self) -> (u32, u32);
    async fn is_enabled(&self) -> CapResult<bool>;
    async fn enable(&self) -> CapResult;
    async fn disable(&self) -> CapResult;
    /// Loads the image an obstacle entity refers to in its `metaData.image`.
    /// `None` when there is no such image.
    async fn image(&self, image: &Json) -> CapResult<Option<Vec<u8>>>;
    fn properties(&self) -> Json {
        let (width, height) = self.dimensions();
        json!({
            "fileFormat": self.file_format(),
            "dimensions": { "width": width, "height": height }
        })
    }
}

/// The image of the obstacle with the given id on the current map, if the
/// feature is on and the obstacle has one.
pub async fn image_for_id(
    core: &RobotCore,
    cap: &dyn ObstacleImagesCapability,
    id: &str,
) -> CapResult<Option<Vec<u8>>> {
    if core.config.get("embedded") != Json::Bool(true) {
        log_warn!("Can't provide obstacle image since we're not embedded");
        return Ok(None);
    }
    // Images may still be on disk after the user turned the feature off, so
    // ask the robot every time.
    if !cap.is_enabled().await? {
        return Ok(None);
    }
    let map = core.map();
    let image = map
        .entities
        .iter()
        .filter(|e| e.type_ == entity_type::OBSTACLE)
        .filter(|e| e.meta_data.get("id").and_then(Json::as_str) == Some(id))
        .find_map(|e| e.meta_data.get("image"));
    match image {
        Some(image) => cap.image(image).await,
        None => Ok(None),
    }
}

/// Allows `limit` requests per `window`, counted from the first request of
/// each window.
struct RateLimit {
    limit: u32,
    window: Duration,
    state: Mutex<(Instant, u32)>,
}

impl RateLimit {
    fn new(limit: u32, window: Duration) -> Self {
        Self {
            limit,
            window,
            state: Mutex::new((Instant::now(), 0)),
        }
    }

    fn allow(&self, now: Instant) -> bool {
        // INFALLIBLE: nothing panics while holding this lock.
        let mut state = self.state.lock().unwrap();
        if now.duration_since(state.0) >= self.window {
            *state = (now, 0);
        }
        state.1 += 1;
        state.1 <= self.limit
    }
}

pub fn register(
    cap: Arc<dyn ObstacleImagesCapability>,
    core: Arc<RobotCore>,
) -> RegisteredCapability {
    let (g, c, i) = (cap.clone(), cap.clone(), cap.clone());
    // One budget for all clients: the robot has little memory to spare.
    let limits = Arc::new([
        RateLimit::new(3, Duration::from_secs(1)),
        RateLimit::new(10, Duration::from_secs(5)),
        RateLimit::new(30, Duration::from_secs(20)),
    ]);
    let routes = Router::new()
        .route(
            "/",
            get(move || {
                let g = g.clone();
                async move {
                    let enabled = g.is_enabled().await;
                    super::answer_json(ROUTER, "/", enabled.map(|e| json!({ "enabled": e })))
                }
            })
            .put(move |JsonBody(body): JsonBody| {
                let c = c.clone();
                async move {
                    let result = match super::action(&body) {
                        Some("enable") => c.enable().await,
                        Some("disable") => c.disable().await,
                        _ => Err(CapabilityError::msg("Invalid action")),
                    };
                    super::answer(ROUTER, "/", &body, result)
                }
            }),
        )
        .route(
            "/img/{id}",
            get(move |Path(id): Path<String>| {
                let (cap, core, limits) = (i.clone(), core.clone(), limits.clone());
                async move {
                    let now = Instant::now();
                    // A limiter that refuses stops the ones after it from counting.
                    if !limits.iter().all(|l| l.allow(now)) {
                        return html(
                            StatusCode::TOO_MANY_REQUESTS,
                            "Too many requests, please try again later.".into(),
                        );
                    }
                    let path = format!("/img/{id}");
                    match image_for_id(&core, cap.as_ref(), &id).await {
                        Err(e) => super::answer(ROUTER, &path, &Json::Null, Err(e)),
                        Ok(None) => send_status(StatusCode::NOT_FOUND),
                        Ok(Some(bytes)) => image_response(cap.file_format(), bytes),
                    }
                }
            }),
        );
    let p = cap.clone();
    RegisteredCapability::new(
        CapabilityType::ObstacleImages,
        cap,
        move || p.properties(),
        routes,
    )
}

fn image_response(format: ImageFileFormat, bytes: Vec<u8>) -> Response {
    let mut response = bytes.into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(format.content_type()),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("inline"),
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::capabilities::testing::{self, call, get as get_request, put};
    use std::sync::atomic::{AtomicBool, Ordering};
    use valetudo_types::map::{MapEntity, MapSize, ValetudoMap};
    use valetudo_types::MetaData;

    struct Fake(AtomicBool);

    #[async_trait::async_trait]
    impl ObstacleImagesCapability for Fake {
        fn file_format(&self) -> ImageFileFormat {
            ImageFileFormat::Jpg
        }
        fn dimensions(&self) -> (u32, u32) {
            (640, 480)
        }
        async fn is_enabled(&self) -> CapResult<bool> {
            Ok(self.0.load(Ordering::Relaxed))
        }
        async fn enable(&self) -> CapResult {
            self.0.store(true, Ordering::Relaxed);
            Ok(())
        }
        async fn disable(&self) -> CapResult {
            self.0.store(false, Ordering::Relaxed);
            Ok(())
        }
        async fn image(&self, image: &Json) -> CapResult<Option<Vec<u8>>> {
            Ok(image.as_str().map(|path| path.as_bytes().to_vec()))
        }
    }

    fn core_with_obstacle(embedded: bool) -> Arc<RobotCore> {
        let core = testing::core();
        core.config.set("embedded", embedded.into());
        let mut obstacle = MapEntity::point(entity_type::OBSTACLE, 1, 1);
        obstacle.meta_data.insert("id".into(), "7".into());
        obstacle
            .meta_data
            .insert("image".into(), "/tmp/7.jpg".into());
        core.set_map(ValetudoMap::new(
            MetaData::new(),
            MapSize { x: 10, y: 10 },
            5,
            vec![],
            vec![obstacle, MapEntity::point(entity_type::OBSTACLE, 2, 2)],
            "n".into(),
        ));
        core
    }

    #[tokio::test]
    async fn toggles_and_describes_itself() {
        let cap = register(Arc::new(Fake(AtomicBool::new(false))), testing::core());
        assert_eq!(get_request(&cap, "/").await.1, r#"{"enabled":false}"#);
        assert_eq!(
            get_request(&cap, "/properties").await.1,
            r#"{"fileFormat":"jpg","dimensions":{"width":640,"height":480}}"#
        );
        assert_eq!(
            put(&cap, "/", r#"{"action":"enable"}"#).await.0,
            StatusCode::OK
        );
        assert_eq!(get_request(&cap, "/").await.1, r#"{"enabled":true}"#);
        assert_eq!(
            put(&cap, "/", r#"{"action":"toggle"}"#).await,
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                r#""Invalid action""#.into()
            )
        );
    }

    #[tokio::test]
    async fn serves_images_of_known_obstacles_only() {
        let fake = Arc::new(Fake(AtomicBool::new(true)));
        let core = core_with_obstacle(true);
        assert_eq!(
            image_for_id(&core, fake.as_ref(), "7").await.unwrap(),
            Some(b"/tmp/7.jpg".to_vec())
        );
        assert_eq!(image_for_id(&core, fake.as_ref(), "8").await.unwrap(), None);
        fake.0.store(false, Ordering::Relaxed);
        assert_eq!(image_for_id(&core, fake.as_ref(), "7").await.unwrap(), None);
        fake.0.store(true, Ordering::Relaxed);
        let not_embedded = core_with_obstacle(false);
        assert_eq!(
            image_for_id(&not_embedded, fake.as_ref(), "7")
                .await
                .unwrap(),
            None
        );

        let cap = register(fake, core);
        let (status, content_type, body) = call(&cap.router, "GET", "/img/7", None).await;
        assert_eq!(
            (status, content_type.as_str(), body.as_str()),
            (StatusCode::OK, "image/jpeg", "/tmp/7.jpg")
        );
        assert_eq!(
            get_request(&cap, "/img/8").await,
            (StatusCode::NOT_FOUND, "Not Found".into())
        );
        // Two requests so far; the fourth within a second is one too many.
        assert_eq!(get_request(&cap, "/img/7").await.0, StatusCode::OK);
        assert_eq!(
            get_request(&cap, "/img/7").await,
            (
                StatusCode::TOO_MANY_REQUESTS,
                "Too many requests, please try again later.".into()
            )
        );
    }

    #[test]
    fn rate_limit_windows_reset() {
        let limit = RateLimit::new(2, Duration::from_secs(1));
        let start = Instant::now();
        assert!(limit.allow(start));
        assert!(limit.allow(start));
        assert!(!limit.allow(start + Duration::from_millis(900)));
        assert!(limit.allow(start + Duration::from_millis(1900)));
    }
}
