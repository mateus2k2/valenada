//! What the Home Assistant components share: naming, the device description,
//! and the two kinds of publish they do.

use super::anchor::HassAnchorProvider;
use crate::core::ValetudoRobot;
use crate::mqtt::common::QoS;
use crate::mqtt::homie::Payload;
use crate::mqtt::MqttController;
use crate::tools;
use serde_json::{json, Map, Value as Json};
use std::sync::Arc;

pub struct HassController {
    pub topic_prefix: String,
    pub identifier: String,
    pub qos: QoS,
    /// `valetudo_<identifier>`, lower case; entity ids start with it.
    pub object_id: String,
    /// Log which anchors keep a component from publishing.
    pub debug_anchors: bool,
    pub anchors: Arc<HassAnchorProvider>,
    friendly_name: String,
    model: String,
}

impl HassController {
    pub fn new(
        topic_prefix: &str,
        identifier: &str,
        qos: QoS,
        debug_anchors: bool,
        friendly_name: String,
        robot: &dyn ValetudoRobot,
        anchors: Arc<HassAnchorProvider>,
    ) -> Arc<Self> {
        Arc::new(Self {
            topic_prefix: topic_prefix.to_owned(),
            identifier: identifier.to_owned(),
            qos,
            object_id: format!("valetudo_{}", identifier.to_lowercase()),
            debug_anchors,
            anchors,
            friendly_name,
            model: format!("{} {}", robot.manufacturer(), robot.model_name()),
        })
    }

    /// Where the components keep their state topics.
    pub fn base_topic(&self) -> String {
        format!("{}/{}/hass", self.topic_prefix, self.identifier)
    }

    /// The `device` member of every discovery payload.
    pub fn autoconf_device_boilerplate(&self) -> Json {
        json!({
            "manufacturer": "Valetudo",
            "model": self.model,
            "name": self.friendly_name,
            "identifiers": [self.identifier],
            "sw_version": tools::valetudo_version(),
            "configuration_url": format!("http://{}", tools::zeroconf_hostname())
        })
    }

    /// Publishes a component's state: one retained JSON payload per member of
    /// `topics`, the member `""` going to the component's base topic.
    pub async fn refresh(
        &self,
        controller: &MqttController,
        base_topic: &str,
        topics: &Map<String, Json>,
    ) {
        for (topic, payload) in topics {
            let topic = if topic.is_empty() {
                base_topic.to_owned()
            } else {
                format!("{base_topic}/{topic}")
            };
            controller
                .publish_hass(&topic, Payload::Text(payload.to_string()), self.qos, true)
                .await;
        }
    }

    /// Publishes a component's discovery payload.
    pub async fn refresh_autoconf(&self, controller: &MqttController, topic: &str, payload: &Json) {
        controller
            .publish_hass(
                topic,
                Payload::Text(payload.to_string()),
                QoS::AtLeastOnce,
                true,
            )
            .await;
    }
}
