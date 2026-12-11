//! The MQTT interface: the robot as a Homie 4 device, plus Home Assistant
//! autodiscovery.
//!
//! - `controller.rs`: [`MqttController`], the connection state machine and
//!   the only place that publishes.
//! - `client.rs` (and `tls.rs`): the broker connection on top of `rumqttc`.
//! - `handles/`: the Homie tree (device, nodes, properties).
//! - `capabilities/`, `status/`: the nodes for robot capabilities and state
//!   attributes.
//! - `homeassistant/`: autodiscovery components and the anchors that feed them.

pub mod capabilities;
pub mod client;
pub mod common;
pub mod controller;
pub mod dedup;
pub mod handles;
pub mod homeassistant;
pub mod homie;
pub mod status;
#[cfg(feature = "mqtt-tls")]
mod tls;

pub use controller::MqttController;

/// A boxed future, as handlers and getters return them.
pub type BoxFuture<'a, T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

/// Shared fixtures for the unit tests of this module.
#[cfg(test)]
pub(crate) mod testing {
    use super::handles::HandleContext;
    use super::MqttController;
    use crate::config::Configuration;
    use crate::core::ValetudoRobot;
    use crate::events::ValetudoEventStore;
    use crate::robots::mock::MockValetudoRobot;
    use crate::valetudo_helper::ValetudoHelper;
    use serde_json::{json, Value as Json};
    use std::sync::Arc;

    pub struct Fixture {
        pub config: Arc<Configuration>,
        pub robot: Arc<dyn ValetudoRobot>,
        pub event_store: Arc<ValetudoEventStore>,
        pub controller: MqttController,
    }

    /// A controller around the mock robot. With `enabled` it builds its handle
    /// tree and keeps trying to reach a broker that does not exist.
    pub fn fixture(enabled: bool, optional: &[&str]) -> Fixture {
        let path =
            std::env::temp_dir().join(format!("valetudo-rs-mqtt-{}.json", uuid::Uuid::new_v4()));
        let config = Arc::new(Configuration::load(path));
        let mut mqtt = config.get("mqtt");
        mqtt["enabled"] = json!(enabled);
        mqtt["connection"]["host"] = json!("127.0.0.1");
        mqtt["connection"]["port"] = json!(1);
        mqtt["identity"]["identifier"] = json!("robot");
        mqtt["optionalExposedCapabilities"] = json!(optional);
        config.set("mqtt", mqtt);
        // Off the robot the mock has Wi-Fi details to report.
        config.set("embedded", json!(false));
        let event_store = Arc::new(ValetudoEventStore::new());
        let robot: Arc<dyn ValetudoRobot> =
            MockValetudoRobot::create(config.clone(), event_store.clone());
        let helper = ValetudoHelper::new(config.clone(), robot.clone());
        let controller =
            MqttController::new(config.clone(), robot.clone(), event_store.clone(), helper);
        Fixture {
            config,
            robot,
            event_store,
            controller,
        }
    }

    impl Fixture {
        /// The context handles are built with, below `valetudo/robot`.
        pub fn with_context<T>(&self, f: impl FnOnce(&HandleContext) -> T) -> T {
            let session = self.controller.session();
            let hass = session.hass.clone().expect("the fixture is enabled");
            f(&HandleContext {
                controller: &self.controller,
                robot: &self.robot,
                anchors: &session.anchors,
                hass: &hass,
                parent_topic: "valetudo/robot",
            })
        }
    }

    /// The Homie attributes of a handle as a JSON object.
    pub fn attributes(handle: &dyn super::handles::MqttHandle) -> Json {
        Json::Object(
            handle
                .homie_attributes()
                .into_iter()
                .map(|(k, v)| (k.to_string(), Json::String(v)))
                .collect(),
        )
    }
}
