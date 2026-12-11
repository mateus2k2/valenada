//! Drives the robot around with a velocity and a direction.

use super::{number, CapResult, CapabilityError, CapabilityType, RegisteredCapability};
use crate::webserver::http::{send_status, JsonBody};
use axum::http::StatusCode;
use axum::routing::get;
use axum::Router;
use serde_json::{json, Value as Json};
use std::sync::Arc;
use valetudo_types::core::ValetudoManualMovementVector;

const ROUTER: &str = "HighResolutionManualControlCapabilityRouter";

#[async_trait::async_trait]
pub trait HighResolutionManualControlCapability: Send + Sync {
    async fn enable_manual_control(&self) -> CapResult;
    async fn disable_manual_control(&self) -> CapResult;
    async fn manual_control_active(&self) -> CapResult<bool>;
    async fn manual_control(&self, vector: ValetudoManualMovementVector) -> CapResult;
    fn properties(&self) -> Json {
        json!({})
    }
}

pub fn register(cap: Arc<dyn HighResolutionManualControlCapability>) -> RegisteredCapability {
    let (g, c) = (cap.clone(), cap.clone());
    let routes = Router::new().route(
        "/",
        get(move || {
            let g = g.clone();
            async move {
                let active = g.manual_control_active().await;
                super::answer_json(ROUTER, "/", active.map(|a| json!({ "enabled": a })))
            }
        })
        .put(move |JsonBody(body): JsonBody| {
            let c = c.clone();
            async move {
                let result = match super::action(&body) {
                    Some("enable") => c.enable_manual_control().await,
                    Some("disable") => c.disable_manual_control().await,
                    Some("move") => {
                        let vector = match body.get("vector") {
                            None => return send_status(StatusCode::BAD_REQUEST),
                            // Reading a member of null throws in the original's
                            // handler, which its web server turns into a bare 500.
                            Some(Json::Null) => {
                                return send_status(StatusCode::INTERNAL_SERVER_ERROR)
                            }
                            Some(vector) => vector,
                        };
                        let (Some(velocity), Some(angle)) =
                            (number(vector.get("velocity")), number(vector.get("angle")))
                        else {
                            return send_status(StatusCode::BAD_REQUEST);
                        };
                        match ValetudoManualMovementVector::new(velocity, angle) {
                            Ok(vector) => c.manual_control(vector).await,
                            Err(message) => Err(CapabilityError::msg(message)),
                        }
                    }
                    _ => return send_status(StatusCode::BAD_REQUEST),
                };
                super::answer(ROUTER, "/", &body, result)
            }
        }),
    );
    let p = cap.clone();
    RegisteredCapability::new(
        CapabilityType::HighResolutionManualControl,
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

    #[derive(Default)]
    struct Fake {
        active: Mutex<bool>,
        moves: Mutex<Vec<(f64, f64)>>,
    }

    #[async_trait::async_trait]
    impl HighResolutionManualControlCapability for Fake {
        async fn enable_manual_control(&self) -> CapResult {
            *self.active.lock().unwrap() = true;
            Ok(())
        }
        async fn disable_manual_control(&self) -> CapResult {
            *self.active.lock().unwrap() = false;
            Ok(())
        }
        async fn manual_control_active(&self) -> CapResult<bool> {
            Ok(*self.active.lock().unwrap())
        }
        async fn manual_control(&self, vector: ValetudoManualMovementVector) -> CapResult {
            self.moves
                .lock()
                .unwrap()
                .push((vector.velocity, vector.angle));
            Ok(())
        }
    }

    #[tokio::test]
    async fn routes() {
        let fake = Arc::new(Fake::default());
        let cap = register(fake.clone());
        assert_eq!(get_request(&cap, "/").await.1, r#"{"enabled":false}"#);
        assert_eq!(
            put(&cap, "/", r#"{"action":"enable"}"#).await.0,
            StatusCode::OK
        );
        assert_eq!(get_request(&cap, "/").await.1, r#"{"enabled":true}"#);
        assert_eq!(
            put(
                &cap,
                "/",
                r#"{"action":"move","vector":{"velocity":0.5,"angle":-90}}"#
            )
            .await
            .0,
            StatusCode::OK
        );
        assert_eq!(*fake.moves.lock().unwrap(), vec![(0.5, -90.0)]);
        for (body, status, answer) in [
            (r#"{"action":"move"}"#, 400, "Bad Request"),
            (
                r#"{"action":"move","vector":{"velocity":0.5}}"#,
                400,
                "Bad Request",
            ),
            (
                r#"{"action":"move","vector":null}"#,
                500,
                "Internal Server Error",
            ),
            (
                r#"{"action":"move","vector":{"velocity":2,"angle":0}}"#,
                500,
                r#""Velocity must be between -1 and 1""#,
            ),
            (
                r#"{"action":"move","vector":{"velocity":0,"angle":200}}"#,
                500,
                r#""Angle must be between -180 and 180""#,
            ),
            (r#"{"action":"jump"}"#, 400, "Bad Request"),
        ] {
            let (s, b) = put(&cap, "/", body).await;
            assert_eq!((s.as_u16(), b.as_str()), (status, answer), "{body}");
        }
        assert_eq!(
            put(&cap, "/", r#"{"action":"disable"}"#).await.0,
            StatusCode::OK
        );
        assert!(!*fake.active.lock().unwrap());
    }
}
