//! A button that makes the robot say where it is.

use super::capability_node;
use crate::core::capabilities::locate::LocateCapability;
use crate::core::capabilities::CapabilityType;
use crate::mqtt::common::commands;
use crate::mqtt::handles::{
    setter, Access, HandleContext, MqttHandle, NodeMqttHandle, PropertyMqttHandle, PropertyOptions,
};
use crate::mqtt::homeassistant::{component_type, entity_category, inline, InlineOptions};
use crate::mqtt::homie::DataType;
use std::sync::Arc;

const TYPE: CapabilityType = CapabilityType::Locate;

pub fn build(ctx: &HandleContext) -> Option<Arc<NodeMqttHandle>> {
    let capability = ctx.robot.core().capability::<dyn LocateCapability>(TYPE)?;
    let node = capability_node(ctx, TYPE, "Locate", Vec::new(), None);
    let locate = PropertyMqttHandle::new(PropertyOptions {
        parent_topic: node.base_topic(),
        topic_name: "locate",
        friendly_name: "Locate",
        datatype: DataType::Enum,
        format: Some(commands::PERFORM.into()),
        unit: None,
        access: Access::Command(setter(move |_, _| {
            let capability = capability.clone();
            async move { capability.locate().await.map_err(|e| e.to_string()) }
        })),
    });
    locate.base().attach_home_assistant_component(inline(
        ctx,
        InlineOptions {
            name: TYPE.as_str().into(),
            friendly_name: "Play locate sound".into(),
            component_type: component_type::BUTTON,
            base_topic_reference: None,
            autoconf: vec![
                (
                    "command_topic",
                    format!("{}/set", locate.base_topic()).into(),
                ),
                ("payload_press", commands::PERFORM.into()),
                ("icon", "mdi:map-marker-question".into()),
                ("enabled_by_default", false.into()),
                ("entity_category", entity_category::DIAGNOSTIC.into()),
            ],
            topics: None,
        },
    ));
    node.register_child(locate);
    Some(node)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mqtt::capabilities::testing::{autoconf, child, connect_anchors};
    use crate::mqtt::testing::{attributes, fixture};

    #[tokio::test]
    async fn locate_is_a_disabled_diagnostic_button() {
        let fx = fixture(true, &[]);
        connect_anchors(&fx.controller).await;
        let node = fx.with_context(build).unwrap();
        assert_eq!(
            attributes(&*node).to_string(),
            r#"{"$name":"Locate","$type":"Capability","$properties":"locate"}"#
        );
        assert_eq!(
            autoconf(&*child(&node, "locate")).to_string(),
            concat!(
                r#"{"command_topic":"valetudo/robot/LocateCapability/locate/set","payload_press":"PERFORM","#,
                r#""icon":"mdi:map-marker-question","enabled_by_default":false,"entity_category":"diagnostic","#,
                r#""name":"Play locate sound","default_entity_id":"button.valetudo_robot_play_locate_sound"}"#
            )
        );
    }
}
