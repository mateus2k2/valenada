//! On/off settings (key lock, carpet mode, obstacle avoidance) as switches.

use super::capability_node;
use crate::core::capabilities::simple_toggle::SimpleToggleCapability;
use crate::core::capabilities::CapabilityType;
use crate::mqtt::common::commands::switch;
use crate::mqtt::handles::{
    getter, setter, Access, HandleContext, MqttHandle, NodeMqttHandle, PropertyMqttHandle,
    PropertyOptions,
};
use crate::mqtt::homeassistant::{component_type, entity_category, inline, InlineOptions};
use crate::mqtt::homie::DataType;
use serde_json::Value as Json;
use std::sync::Arc;

/// The name and icon a toggle is shown with.
fn presentation(type_: CapabilityType) -> Option<(&'static str, &'static str)> {
    Some(match type_ {
        CapabilityType::KeyLock => ("Lock Keys", "mdi:lock"),
        CapabilityType::ObstacleAvoidanceControl => ("Obstacle Avoidance", "mdi:cable-data"),
        CapabilityType::PetObstacleAvoidanceControl => ("Pet Obstacle Avoidance", "mdi:paw"),
        CapabilityType::CarpetModeControl => ("Carpet Mode", "mdi:access-point"),
        _ => return None,
    })
}

pub fn build(ctx: &HandleContext, type_: CapabilityType) -> Option<Arc<NodeMqttHandle>> {
    let (friendly_name, icon) = presentation(type_)?;
    let capability = ctx
        .robot
        .core()
        .capability::<dyn SimpleToggleCapability>(type_)?;
    let node = capability_node(ctx, type_, friendly_name, Vec::new(), None);
    let (reader, writer) = (capability.clone(), capability);
    let enabled = PropertyMqttHandle::new(PropertyOptions {
        parent_topic: node.base_topic(),
        topic_name: "enabled",
        friendly_name,
        datatype: DataType::Enum,
        format: Some(switch::ALL.join(",")),
        unit: None,
        access: Access::ReadWrite(
            getter(move |_| {
                let capability = reader.clone();
                async move {
                    let enabled = capability.is_enabled().await.map_err(|e| e.to_string())?;
                    Ok(if enabled { switch::ON } else { switch::OFF }.into())
                }
            }),
            setter(move |_, value: Json| {
                let capability = writer.clone();
                async move {
                    let result = match value.as_str() {
                        Some(switch::ON) => capability.enable().await,
                        Some(switch::OFF) => capability.disable().await,
                        _ => return Err("Invalid value".to_string()),
                    };
                    result.map_err(|e| e.to_string())
                }
            }),
        ),
    });
    enabled.base().attach_home_assistant_component(inline(
        ctx,
        InlineOptions {
            name: type_.as_str().into(),
            friendly_name: friendly_name.into(),
            component_type: component_type::SWITCH,
            base_topic_reference: None,
            autoconf: vec![
                ("state_topic", enabled.base_topic().into()),
                ("value_template", "{{ value }}".into()),
                (
                    "command_topic",
                    format!("{}/set", enabled.base_topic()).into(),
                ),
                ("icon", icon.into()),
                ("entity_category", entity_category::CONFIG.into()),
            ],
            topics: None,
        },
    ));
    node.register_child(enabled);
    Some(node)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mqtt::capabilities::testing::{autoconf, child, connect_anchors, set, value};
    use crate::mqtt::testing::{attributes, fixture};

    #[tokio::test]
    async fn toggle_is_a_switch() {
        let fx = fixture(true, &[]);
        connect_anchors(&fx.controller).await;
        assert!(fx
            .with_context(|ctx| build(ctx, CapabilityType::Locate))
            .is_none());
        let node = fx
            .with_context(|ctx| build(ctx, CapabilityType::KeyLock))
            .unwrap();
        assert_eq!(
            attributes(&*node).to_string(),
            r#"{"$name":"Lock Keys","$type":"Capability","$properties":"enabled"}"#
        );
        let enabled = child(&node, "enabled");
        assert_eq!(
            attributes(&*enabled).to_string(),
            r#"{"$name":"Lock Keys","$datatype":"enum","$settable":"true","$retained":"true","$format":"ON,OFF"}"#
        );
        assert_eq!(
            autoconf(&*enabled).to_string(),
            concat!(
                r#"{"state_topic":"valetudo/robot/KeyLockCapability/enabled","value_template":"{{ value }}","#,
                r#""command_topic":"valetudo/robot/KeyLockCapability/enabled/set","icon":"mdi:lock","#,
                r#""entity_category":"config","name":"Lock Keys","default_entity_id":"switch.valetudo_robot_lock_keys"}"#
            )
        );
        for state in ["ON", "OFF", "ON"] {
            set(&fx.controller, &node, "enabled", state).await;
            assert_eq!(
                value(&fx.controller, &node, "enabled").await.as_deref(),
                Some(state)
            );
        }
        // Not one of the enum's values: nothing changes.
        set(&fx.controller, &node, "enabled", "on").await;
        assert_eq!(
            value(&fx.controller, &node, "enabled").await.as_deref(),
            Some("ON")
        );
    }
}
