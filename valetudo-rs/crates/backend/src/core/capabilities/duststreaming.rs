//! Duststreaming: a live video stream from the robot's camera.
//!
//! This is the trait and the stream route only. The implementation (the
//! original's `lib/duststreaming`) is not ported.

use super::{CapResult, CapabilityType, RegisteredCapability};
use crate::config::Configuration;
use crate::webserver::http::send_status;
use axum::body::{Body, Bytes};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::Response;
use axum::routing::get;
use axum::Router;
use serde_json::{json, Value as Json};
use std::convert::Infallible;
use std::sync::Arc;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tokio_stream::StreamExt;

#[async_trait::async_trait]
pub trait DuststreamingCapability: Send + Sync {
    /// Width and height of the video in pixels.
    fn dimensions(&self) -> (u32, u32);

    fn is_duststreamer_installed(&self) -> bool;

    /// Whether one more client can watch.
    fn can_subscribe(&self) -> bool;

    /// Adds a client. MPEG-TS chunks arrive on the returned channel; dropping
    /// the receiver ends the subscription, and the capability closes the
    /// channel to disconnect the client.
    ///
    /// A client that reads too slowly must not make chunks pile up in memory:
    /// send with `try_send` on a bounded channel and close it for a client
    /// that keeps lagging.
    fn register_subscriber(&self) -> mpsc::Receiver<Bytes>;

    /// Stops streaming and removes the streamer from the robot.
    async fn self_destruct(&self) -> CapResult;

    /// Called when Valetudo shuts down.
    async fn shutdown(&self) {}

    fn properties(&self) -> Json {
        let (width, height) = self.dimensions();
        json!({
            "width": width,
            "height": height,
            "duststreamerInstalled": self.is_duststreamer_installed()
        })
    }
}

pub fn register(
    cap: Arc<dyn DuststreamingCapability>,
    config: Arc<Configuration>,
) -> RegisteredCapability {
    let c = cap.clone();
    let routes = Router::new().route(
        "/stream",
        get(move || {
            let (c, config) = (c.clone(), config.clone());
            async move {
                if config.get_path(&["duststreaming", "enabled"]) != Json::Bool(true) {
                    return send_status(StatusCode::FORBIDDEN);
                }
                if !c.is_duststreamer_installed() || !c.can_subscribe() {
                    return send_status(StatusCode::SERVICE_UNAVAILABLE);
                }
                let chunks = ReceiverStream::new(c.register_subscriber()).map(Ok::<_, Infallible>);
                let mut response = Response::new(Body::from_stream(chunks));
                let headers = response.headers_mut();
                headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("video/MP2T"));
                headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
                headers.insert("x-accel-buffering", HeaderValue::from_static("no"));
                response
            }
        }),
    );
    let p = cap.clone();
    RegisteredCapability::new(
        CapabilityType::Duststreaming,
        cap,
        move || p.properties(),
        routes,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::capabilities::testing::{self, call, get as get_request};
    use std::sync::atomic::{AtomicBool, Ordering};

    struct Fake {
        installed: AtomicBool,
        free_slot: AtomicBool,
    }

    #[async_trait::async_trait]
    impl DuststreamingCapability for Fake {
        fn dimensions(&self) -> (u32, u32) {
            (672, 504)
        }
        fn is_duststreamer_installed(&self) -> bool {
            self.installed.load(Ordering::Relaxed)
        }
        fn can_subscribe(&self) -> bool {
            self.free_slot.load(Ordering::Relaxed)
        }
        fn register_subscriber(&self) -> mpsc::Receiver<Bytes> {
            let (tx, rx) = mpsc::channel(4);
            for chunk in ["ab", "cd"] {
                // INFALLIBLE: the channel has room for both chunks.
                tx.try_send(Bytes::from(chunk)).unwrap();
            }
            rx
        }
        async fn self_destruct(&self) -> CapResult {
            self.installed.store(false, Ordering::Relaxed);
            Ok(())
        }
    }

    #[tokio::test]
    async fn streams_only_when_enabled_and_available() {
        let fake = Arc::new(Fake {
            installed: AtomicBool::new(true),
            free_slot: AtomicBool::new(true),
        });
        let config = testing::core().config.clone();
        let cap = register(fake.clone(), config.clone());
        assert_eq!(
            get_request(&cap, "/properties").await.1,
            r#"{"width":672,"height":504,"duststreamerInstalled":true}"#
        );

        config.set("duststreaming", json!({"enabled": false}));
        assert_eq!(
            get_request(&cap, "/stream").await,
            (StatusCode::FORBIDDEN, "Forbidden".into())
        );

        config.set("duststreaming", json!({"enabled": true}));
        let (status, content_type, body) = call(&cap.router, "GET", "/stream", None).await;
        assert_eq!(
            (status, content_type.as_str(), body.as_str()),
            (StatusCode::OK, "video/MP2T", "abcd")
        );

        fake.free_slot.store(false, Ordering::Relaxed);
        assert_eq!(
            get_request(&cap, "/stream").await.0,
            StatusCode::SERVICE_UNAVAILABLE
        );
        fake.free_slot.store(true, Ordering::Relaxed);
        fake.self_destruct().await.unwrap();
        assert_eq!(
            get_request(&cap, "/stream").await.0,
            StatusCode::SERVICE_UNAVAILABLE
        );
    }
}
