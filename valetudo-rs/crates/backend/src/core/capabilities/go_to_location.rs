//! Sends the robot to a spot on the map.

use super::{
    number, property_read_error, CapResult, CapabilityError, CapabilityType, RegisteredCapability,
};
use crate::webserver::http::{send_status, JsonBody};
use axum::http::StatusCode;
use axum::routing::put;
use axum::Router;
use serde_json::{json, Value as Json};
use std::sync::Arc;
use valetudo_types::core::ValetudoGoToLocation;

const ROUTER: &str = "GoToLocationCapabilityRouter";

#[async_trait::async_trait]
pub trait GoToLocationCapability: Send + Sync {
    async fn go_to(&self, location: ValetudoGoToLocation) -> CapResult;
    fn properties(&self) -> Json {
        json!({})
    }
}

/// Builds the location from a request's `coordinates`, failing the way the
/// original's entity constructor does.
fn parse(coordinates: &Json) -> CapResult<ValetudoGoToLocation> {
    if let Some(e) = property_read_error(Some(coordinates), "x") {
        return Err(e);
    }
    match (number(coordinates.get("x")), number(coordinates.get("y"))) {
        (Some(x), Some(y)) => Ok(ValetudoGoToLocation::new(x, y)),
        _ => Err(CapabilityError::msg("Invalid coordinates")),
    }
}

pub fn register(cap: Arc<dyn GoToLocationCapability>) -> RegisteredCapability {
    let c = cap.clone();
    let routes = Router::new().route(
        "/",
        put(move |JsonBody(body): JsonBody| {
            let c = c.clone();
            async move {
                let (Some("goto"), Some(coordinates)) =
                    (super::action(&body), body.get("coordinates"))
                else {
                    return send_status(StatusCode::BAD_REQUEST);
                };
                let result = match parse(coordinates) {
                    Ok(location) => c.go_to(location).await,
                    Err(e) => Err(e),
                };
                super::answer(ROUTER, "/", &body, result)
            }
        }),
    );
    let p = cap.clone();
    RegisteredCapability::new(
        CapabilityType::GoToLocation,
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
    struct Fake(Mutex<Vec<ValetudoGoToLocation>>);

    #[async_trait::async_trait]
    impl GoToLocationCapability for Fake {
        async fn go_to(&self, location: ValetudoGoToLocation) -> CapResult {
            self.0.lock().unwrap().push(location);
            Ok(())
        }
    }

    #[tokio::test]
    async fn validates_the_coordinates() {
        let fake = Arc::new(Fake::default());
        let cap = register(fake.clone());
        assert_eq!(
            put_request(
                &cap,
                "/",
                r#"{"action":"goto","coordinates":{"x":10,"y":20.5}}"#
            )
            .await,
            (StatusCode::OK, "OK".into())
        );
        assert_eq!(
            fake.0.lock().unwrap()[0],
            ValetudoGoToLocation::new(10.0, 20.5)
        );
        for (body, status, answer) in [
            (r#"{"action":"goto"}"#, 400, "Bad Request"),
            (
                r#"{"action":"go","coordinates":{"x":1,"y":2}}"#,
                400,
                "Bad Request",
            ),
            (
                r#"{"action":"goto","coordinates":{"x":1}}"#,
                500,
                r#""Invalid coordinates""#,
            ),
            (
                r#"{"action":"goto","coordinates":{"x":"1","y":2}}"#,
                500,
                r#""Invalid coordinates""#,
            ),
            (
                r#"{"action":"goto","coordinates":null}"#,
                500,
                r#""Cannot read properties of null (reading 'x')""#,
            ),
        ] {
            let (s, b) = put_request(&cap, "/", body).await;
            assert_eq!((s.as_u16(), b.as_str()), (status, answer), "{body}");
        }
        assert_eq!(fake.0.lock().unwrap().len(), 1);
    }
}
