//! The Homie nodes of the robot's capabilities, one module per kind of
//! handle. Each module has a `build` function that returns the node, or
//! `None` when the robot lacks the capability.

pub mod auto_empty_dock_manual_trigger;
pub mod basic_control;
pub mod carpet_sensor_mode_control;
pub mod consumable_monitoring;
pub mod current_statistics;
pub mod go_to_location;
pub mod locate;
pub mod map_segmentation;
pub mod preset_selection;
pub mod simple_toggle;
pub mod speaker_volume_control;
pub mod total_statistics;
pub mod wifi_configuration;
pub mod zone_cleaning;

use super::handles::node::{refresh_hook, RefreshHook};
use super::handles::{
    getter, Access, HandleContext, MqttHandle, NodeMqttHandle, NodeOptions, PropertyMqttHandle,
    PropertyOptions,
};
use super::homeassistant::{component_type, entity_category, inline, InlineOptions, Template};
use super::homie::DataType;
use crate::core::capabilities::statistics::StatisticsCapability;
use crate::core::capabilities::CapabilityType;
use crate::log_warn;
use std::sync::Arc;
use valetudo_types::core::{json_number, DataPointType};
use valetudo_types::state::AttributeMatcher;

/// The node of a capability: named after its type, of type `Capability`.
pub(crate) fn capability_node(
    ctx: &HandleContext,
    type_: CapabilityType,
    friendly_name: &str,
    status_attributes: Vec<AttributeMatcher>,
    before_refresh: Option<RefreshHook>,
) -> Arc<NodeMqttHandle> {
    NodeMqttHandle::new(NodeOptions {
        parent_topic: ctx.parent_topic,
        topic_name: type_.as_str(),
        friendly_name,
        type_: "Capability",
        status_attributes,
        before_refresh,
    })
}

/// One figure of a statistics capability: its property and its sensor.
pub(crate) struct Statistic {
    pub type_: DataPointType,
    pub topic_name: &'static str,
    pub friendly_name: &'static str,
    pub unit: &'static str,
    /// The anchor the figure is kept in between refreshes.
    pub anchor: &'static str,
    /// Unit, device class and state class of the Home Assistant sensor.
    pub sensor: Vec<(&'static str, Template)>,
}

/// The node of a statistics capability: one integer property per figure the
/// robot provides. The figures are fetched before every refresh.
pub(crate) fn statistics_node(
    ctx: &HandleContext,
    type_: CapabilityType,
    friendly_name: &str,
    statistics: Vec<Statistic>,
) -> Option<Arc<NodeMqttHandle>> {
    let capability = ctx
        .robot
        .core()
        .capability::<dyn StatisticsCapability>(type_)?;
    let anchor_ids: Vec<(DataPointType, &'static str)> =
        statistics.iter().map(|s| (s.type_, s.anchor)).collect();
    let (anchors, fetcher) = (ctx.anchors.clone(), capability.clone());
    let label = type_.as_str().trim_end_matches("Capability");
    let node = capability_node(
        ctx,
        type_,
        friendly_name,
        Vec::new(),
        refresh_hook(move |controller| {
            let (anchors, capability, anchor_ids) =
                (anchors.clone(), fetcher.clone(), anchor_ids.clone());
            async move {
                let points = capability
                    .get_statistics()
                    .await
                    .map_err(|e| e.to_string())?;
                for point in points {
                    match anchor_ids.iter().find(|(t, _)| *t == point.type_) {
                        Some((_, id)) => {
                            anchors
                                .anchor(id)
                                .post(&controller, json_number(point.value))
                                .await;
                        }
                        None => {
                            log_warn!("No anchor found for {label} DataPointType {}", point.type_)
                        }
                    }
                }
                Ok(())
            }
        }),
    );
    let available = capability.properties()["availableStatistics"].clone();
    for name in available.as_array().into_iter().flatten() {
        let Some(statistic) = statistics
            .iter()
            .find(|s| Some(s.type_.as_str()) == name.as_str())
        else {
            continue;
        };
        let anchor = ctx.anchors.anchor(statistic.anchor);
        let property = PropertyMqttHandle::new(PropertyOptions {
            parent_topic: node.base_topic(),
            topic_name: statistic.topic_name,
            friendly_name: statistic.friendly_name,
            datatype: DataType::Integer,
            format: None,
            unit: Some(statistic.unit),
            access: Access::Read(getter(move |_| {
                let anchor = anchor.clone();
                async move { Ok(anchor.value().into()) }
            })),
        });
        let mut autoconf: Vec<(&'static str, Template)> = vec![
            ("state_topic", property.base_topic().into()),
            ("icon", "mdi:equalizer".into()),
            ("entity_category", entity_category::DIAGNOSTIC.into()),
        ];
        autoconf.extend(statistic.sensor.iter().cloned());
        property.base().attach_home_assistant_component(inline(
            ctx,
            InlineOptions {
                name: format!("{}_{}", type_.as_str(), statistic.topic_name),
                friendly_name: statistic.friendly_name.into(),
                component_type: component_type::SENSOR,
                base_topic_reference: None,
                autoconf,
                topics: None,
            },
        ));
        node.register_child(property);
    }
    Some(node)
}

/// Helpers for the tests of the capability and status handles.
#[cfg(test)]
pub(crate) mod testing {
    use crate::mqtt::handles::{MqttHandle, NodeMqttHandle};
    use crate::mqtt::homie::Payload;
    use crate::mqtt::MqttController;
    use serde_json::Value as Json;
    use std::sync::Arc;

    /// The child with the given topic name.
    pub fn child(node: &Arc<NodeMqttHandle>, topic_name: &str) -> Arc<dyn MqttHandle> {
        node.base()
            .children()
            .into_iter()
            .find(|c| c.base().topic_name == topic_name)
            .unwrap_or_else(|| panic!("no property {topic_name}"))
    }

    /// What a property would publish right now.
    pub async fn value(
        controller: &MqttController,
        node: &Arc<NodeMqttHandle>,
        topic_name: &str,
    ) -> Option<String> {
        match child(node, topic_name).get_homie(controller).await {
            Some(Payload::Text(text)) => Some(text),
            Some(Payload::Bytes(_)) => panic!("unexpected bytes"),
            None => None,
        }
    }

    /// Sends a payload to a property's `/set` topic handler.
    pub async fn set(
        controller: &MqttController,
        node: &Arc<NodeMqttHandle>,
        topic_name: &str,
        payload: &str,
    ) {
        let topics = child(node, topic_name).interesting_topics();
        assert_eq!(topics.len(), 1, "{topic_name} is not settable");
        (topics[0].1)(controller.clone(), payload.to_owned())
            .await
            .unwrap();
    }

    /// The discovery payload of the only Home Assistant component attached to
    /// a handle, without the members every component has.
    pub fn autoconf(handle: &dyn MqttHandle) -> Json {
        let components = handle.base().hass_components();
        assert_eq!(components.len(), 1);
        let mut payload = components[0]
            .resolved_autoconf()
            .unwrap()
            .expect("all references are known");
        let object = payload.as_object_mut().unwrap();
        for key in [
            "unique_id",
            "availability_topic",
            "payload_available",
            "payload_not_available",
            "device",
        ] {
            assert!(object.shift_remove(key).is_some(), "{key} is missing");
        }
        payload
    }

    /// Makes the availability topic known, as a broker connection would.
    pub async fn connect_anchors(controller: &MqttController) {
        controller
            .session()
            .anchors
            .topic_reference(crate::mqtt::homeassistant::reference_id::AVAILABILITY)
            .post(controller, "valetudo/robot/$state".into())
            .await;
    }
}
