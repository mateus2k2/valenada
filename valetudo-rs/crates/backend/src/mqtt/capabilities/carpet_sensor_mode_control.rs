//! What the robot does when its sensor finds carpet, as a select.

use super::capability_node;
use crate::core::capabilities::carpet_sensor_mode_control::CarpetSensorModeControlCapability;
use crate::core::capabilities::CapabilityType;
use crate::mqtt::handles::{
    getter, setter, Access, HandleContext, MqttHandle, NodeMqttHandle, PropertyMqttHandle,
    PropertyOptions,
};
use crate::mqtt::homeassistant::{component_type, entity_category, inline, InlineOptions};
use crate::mqtt::homie::DataType;
use serde_json::{json, Value as Json};
use std::sync::Arc;
use valetudo_types::core::CarpetSensorMode;

const TYPE: CapabilityType = CapabilityType::CarpetSensorModeControl;

pub fn build(ctx: &HandleContext) -> Option<Arc<NodeMqttHandle>> {
    let capability = ctx
        .robot
        .core()
        .capability::<dyn CarpetSensorModeControlCapability>(TYPE)?;
    let supported_modes: Vec<String> = capability.properties()["supportedModes"]
        .as_array()
        .map(|modes| {
            modes
                .iter()
                .filter_map(|m| m.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let node = capability_node(ctx, TYPE, "Carpet Sensor Mode", Vec::new(), None);
    let (reader, writer) = (capability.clone(), capability);
    let mode = PropertyMqttHandle::new(PropertyOptions {
        parent_topic: node.base_topic(),
        topic_name: "mode",
        friendly_name: "Carpet Sensor Mode",
        datatype: DataType::Enum,
        format: Some(supported_modes.join(",")),
        unit: None,
        access: Access::ReadWrite(
            getter(move |_| {
                let capability = reader.clone();
                async move {
                    let mode = capability.get_mode().await.map_err(|e| e.to_string())?;
                    Ok(mode.as_str().into())
                }
            }),
            setter(move |_, value: Json| {
                let capability = writer.clone();
                async move {
                    let mode = value
                        .as_str()
                        .and_then(CarpetSensorMode::parse)
                        .ok_or_else(|| format!("Invalid carpet sensor mode {value}"))?;
                    capability.set_mode(mode).await.map_err(|e| e.to_string())
                }
            }),
        ),
    });
    mode.base().attach_home_assistant_component(inline(
        ctx,
        InlineOptions {
            name: TYPE.as_str().into(),
            friendly_name: "Carpet Sensor Mode".into(),
            component_type: component_type::SELECT,
            base_topic_reference: None,
            autoconf: vec![
                ("state_topic", mode.base_topic().into()),
                ("value_template", "{{ value }}".into()),
                ("command_topic", format!("{}/set", mode.base_topic()).into()),
                ("options", json!(supported_modes).into()),
                ("icon", "mdi:waves".into()),
                ("entity_category", entity_category::CONFIG.into()),
            ],
            topics: None,
        },
    ));
    node.register_child(mode);
    Some(node)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mqtt::capabilities::testing::{autoconf, child, connect_anchors, set, value};
    use crate::mqtt::testing::{attributes, fixture};

    #[tokio::test]
    async fn mode_is_a_select_over_the_supported_modes() {
        let fx = fixture(true, &[]);
        connect_anchors(&fx.controller).await;
        let node = fx.with_context(build).unwrap();
        let mode = child(&node, "mode");
        assert_eq!(
            attributes(&*mode).to_string(),
            r#"{"$name":"Carpet Sensor Mode","$datatype":"enum","$settable":"true","$retained":"true","$format":"lift,avoid,off"}"#
        );
        assert_eq!(
            autoconf(&*mode).to_string(),
            concat!(
                r#"{"state_topic":"valetudo/robot/CarpetSensorModeControlCapability/mode","value_template":"{{ value }}","#,
                r#""command_topic":"valetudo/robot/CarpetSensorModeControlCapability/mode/set","options":["lift","avoid","off"],"#,
                r#""icon":"mdi:waves","entity_category":"config","name":"Carpet Sensor Mode","#,
                r#""default_entity_id":"select.valetudo_robot_carpet_sensor_mode"}"#
            )
        );
        set(&fx.controller, &node, "mode", "avoid").await;
        assert_eq!(
            value(&fx.controller, &node, "mode").await.as_deref(),
            Some("avoid")
        );
        // "detach" is a mode, but not one this robot supports.
        set(&fx.controller, &node, "mode", "detach").await;
        assert_eq!(
            value(&fx.controller, &node, "mode").await.as_deref(),
            Some("avoid")
        );
    }
}
