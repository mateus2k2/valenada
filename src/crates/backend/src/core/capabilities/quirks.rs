//! Quirks: firmware-specific settings that fit no other capability.

use super::{non_empty_str, CapResult, CapabilityError, CapabilityType, RegisteredCapability};
use crate::log_warn;
use crate::webserver::http::{send_status, JsonBody};
use axum::http::StatusCode;
use axum::routing::get;
use axum::Router;
use serde_json::{json, Value as Json};
use std::sync::Arc;
use std::time::Duration;
use valetudo_types::core::SerializedQuirk;

const ROUTER: &str = "QuirksCapabilityRouter";

/// How long fetching all quirk values may take.
const FETCH_TIMEOUT: Duration = Duration::from_secs(9);

/// One setting: what it is, the values it can take, and how to read and
/// write it on the robot.
#[async_trait::async_trait]
pub trait Quirk: Send + Sync {
    fn id(&self) -> &str;
    fn options(&self) -> Vec<String>;
    fn title(&self) -> &str;
    fn description(&self) -> &str;
    async fn get(&self) -> CapResult<String>;
    async fn set(&self, value: &str) -> CapResult;
}

/// A quirk with its current value, as the API lists it.
pub async fn serialize(quirk: &dyn Quirk) -> CapResult<SerializedQuirk> {
    Ok(SerializedQuirk {
        id: quirk.id().to_owned(),
        options: quirk.options(),
        title: quirk.title().to_owned(),
        description: quirk.description().to_owned(),
        value: quirk.get().await?,
    })
}

#[async_trait::async_trait]
pub trait QuirksCapability: Send + Sync {
    fn quirks(&self) -> &[Arc<dyn Quirk>];

    /// All quirks with their values. A quirk whose value cannot be read is
    /// left out, so that the others stay usable.
    ///
    /// The values are read one after the other (the original reads them
    /// concurrently and lists them in the order they arrive).
    async fn get_quirks(&self) -> CapResult<Vec<SerializedQuirk>> {
        let fetch = async {
            let mut serialized = Vec::new();
            for quirk in self.quirks() {
                match serialize(quirk.as_ref()).await {
                    Ok(q) => serialized.push(q),
                    Err(e) => log_warn!(
                        "Error while serializing quirk with ID {} {}",
                        quirk.id(),
                        e.message()
                    ),
                }
            }
            serialized
        };
        tokio::time::timeout(FETCH_TIMEOUT, fetch)
            .await
            .map_err(|_| CapabilityError::msg("Timeout while fetching quirks"))
    }

    async fn set_quirk_value(&self, id: &str, value: &str) -> CapResult {
        match self.quirks().iter().find(|q| q.id() == id) {
            Some(quirk) => quirk.set(value).await,
            None => Err(CapabilityError::msg(format!("No quirk with ID {id}"))),
        }
    }

    fn properties(&self) -> Json {
        json!({})
    }
}

pub fn register(cap: Arc<dyn QuirksCapability>) -> RegisteredCapability {
    let (g, c) = (cap.clone(), cap.clone());
    let routes = Router::new().route(
        "/",
        get(move || {
            let g = g.clone();
            async move { super::answer_json(ROUTER, "/", g.get_quirks().await) }
        })
        .put(move |JsonBody(body): JsonBody| {
            let c = c.clone();
            async move {
                let (Some(id), Some(value)) =
                    (non_empty_str(&body, "id"), non_empty_str(&body, "value"))
                else {
                    return send_status(StatusCode::BAD_REQUEST);
                };
                super::answer(ROUTER, "/", &body, c.set_quirk_value(id, value).await)
            }
        }),
    );
    let p = cap.clone();
    RegisteredCapability::new(CapabilityType::Quirks, cap, move || p.properties(), routes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::capabilities::testing::{get as get_request, put};
    use std::sync::Mutex;

    struct Setting {
        id: &'static str,
        value: Mutex<String>,
        broken: bool,
    }

    #[async_trait::async_trait]
    impl Quirk for Setting {
        fn id(&self) -> &str {
            self.id
        }
        fn options(&self) -> Vec<String> {
            vec!["on".into(), "off".into()]
        }
        fn title(&self) -> &str {
            "Title"
        }
        fn description(&self) -> &str {
            "Description"
        }
        async fn get(&self) -> CapResult<String> {
            if self.broken {
                return Err(CapabilityError::Firmware("no answer".into()));
            }
            Ok(self.value.lock().unwrap().clone())
        }
        async fn set(&self, value: &str) -> CapResult {
            *self.value.lock().unwrap() = value.to_owned();
            Ok(())
        }
    }

    struct Fake(Vec<Arc<dyn Quirk>>);

    impl QuirksCapability for Fake {
        fn quirks(&self) -> &[Arc<dyn Quirk>] {
            &self.0
        }
    }

    fn setting(id: &'static str, broken: bool) -> Arc<dyn Quirk> {
        Arc::new(Setting {
            id,
            value: Mutex::new("on".into()),
            broken,
        })
    }

    #[tokio::test]
    async fn routes() {
        let cap = register(Arc::new(Fake(vec![
            setting("a", false),
            setting("b", true),
        ])));
        let listing = |value: &str| {
            format!(
                r#"[{{"id":"a","options":["on","off"],"title":"Title","description":"Description","value":"{value}"}}]"#
            )
        };
        // The quirk that fails to answer is left out.
        assert_eq!(
            get_request(&cap, "/").await,
            (StatusCode::OK, listing("on"))
        );
        assert_eq!(
            put(&cap, "/", r#"{"id":"a","value":"off"}"#).await,
            (StatusCode::OK, "OK".into())
        );
        assert_eq!(get_request(&cap, "/").await.1, listing("off"));
        assert_eq!(
            put(&cap, "/", r#"{"id":"zzz","value":"off"}"#).await,
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                r#""No quirk with ID zzz""#.into()
            )
        );
        for bad in [
            r#"{"id":"a"}"#,
            r#"{"id":"a","value":""}"#,
            r#"{"value":"x"}"#,
        ] {
            assert_eq!(
                put(&cap, "/", bad).await.0,
                StatusCode::BAD_REQUEST,
                "{bad}"
            );
        }
    }
}
