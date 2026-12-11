//! A button that makes the dock empty the dustbin.

use super::capability_node;
use crate::core::capabilities::auto_empty_dock_manual_trigger::AutoEmptyDockManualTriggerCapability;
use crate::core::capabilities::CapabilityType;
use crate::mqtt::common::commands;
use crate::mqtt::handles::{
    setter, Access, HandleContext, MqttHandle, NodeMqttHandle, PropertyMqttHandle, PropertyOptions,
};
use crate::mqtt::homeassistant::{component_type, inline, InlineOptions};
use crate::mqtt::homie::DataType;
use std::sync::Arc;

const TYPE: CapabilityType = CapabilityType::AutoEmptyDockManualTrigger;

pub fn build(ctx: &HandleContext) -> Option<Arc<NodeMqttHandle>> {
    let capability = ctx
        .robot
        .core()
        .capability::<dyn AutoEmptyDockManualTriggerCapability>(TYPE)?;
    let node = capability_node(
        ctx,
        TYPE,
        "Auto Empty Dock Manual Trigger",
        Vec::new(),
        None,
    );
    let trigger = PropertyMqttHandle::new(PropertyOptions {
        parent_topic: node.base_topic(),
        topic_name: "trigger",
        friendly_name: "Auto Empty Dock Manual Trigger",
        datatype: DataType::Enum,
        format: Some(commands::PERFORM.into()),
        unit: None,
        access: Access::Command(setter(move |_, _| {
            let capability = capability.clone();
            async move {
                capability
                    .trigger_auto_empty()
                    .await
                    .map_err(|e| e.to_string())
            }
        })),
    });
    trigger.base().attach_home_assistant_component(inline(
        ctx,
        InlineOptions {
            name: TYPE.as_str().into(),
            friendly_name: "Trigger Auto Empty Dock".into(),
            component_type: component_type::BUTTON,
            base_topic_reference: None,
            autoconf: vec![
                (
                    "command_topic",
                    format!("{}/set", trigger.base_topic()).into(),
                ),
                ("payload_press", commands::PERFORM.into()),
                ("icon", "mdi:delete-restore".into()),
            ],
            topics: None,
        },
    ));
    node.register_child(trigger);
    Some(node)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mqtt::capabilities::testing::{autoconf, child, connect_anchors, set, value};
    use crate::mqtt::testing::{attributes, fixture};

    #[tokio::test]
    async fn trigger_is_a_button() {
        let fx = fixture(true, &[]);
        connect_anchors(&fx.controller).await;
        let node = fx.with_context(build).unwrap();
        assert_eq!(
            attributes(&*node).to_string(),
            r#"{"$name":"Auto Empty Dock Manual Trigger","$type":"Capability","$properties":"trigger"}"#
        );
        let trigger = child(&node, "trigger");
        assert_eq!(
            attributes(&*trigger).to_string(),
            r#"{"$name":"Auto Empty Dock Manual Trigger","$datatype":"enum","$settable":"true","$retained":"false","$format":"PERFORM"}"#
        );
        assert_eq!(
            autoconf(&*trigger).to_string(),
            concat!(
                r#"{"command_topic":"valetudo/robot/AutoEmptyDockManualTriggerCapability/trigger/set","#,
                r#""payload_press":"PERFORM","icon":"mdi:delete-restore","name":"Trigger Auto Empty Dock","#,
                r#""default_entity_id":"button.valetudo_robot_trigger_auto_empty_dock"}"#
            )
        );
        assert_eq!(value(&fx.controller, &node, "trigger").await, None);
        set(&fx.controller, &node, "trigger", "PERFORM").await;
        assert_eq!(
            value(&fx.controller, &node, "trigger").await.as_deref(),
            Some("PERFORM")
        );
    }
}
