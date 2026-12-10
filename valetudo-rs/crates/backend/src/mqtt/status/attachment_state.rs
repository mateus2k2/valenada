//! Whether the dustbin, water tank and mop are attached.

use super::status_node;
use crate::mqtt::handles::{
    getter, Access, HandleContext, MqttHandle, NodeMqttHandle, PropertyMqttHandle, PropertyOptions,
};
use crate::mqtt::homeassistant::{component_type, entity_category, inline, InlineOptions};
use crate::mqtt::homie::DataType;
use serde_json::Value as Json;
use std::sync::Arc;
use valetudo_types::state::{AttachmentType, AttributeClass, AttributeMatcher, StateAttribute};

fn friendly_name(attachment: AttachmentType) -> &'static str {
    match attachment {
        AttachmentType::Dustbin => "Dust bin",
        AttachmentType::Watertank => "Water tank",
        AttachmentType::Mop => "Mop",
    }
}

pub fn build(ctx: &HandleContext) -> Arc<NodeMqttHandle> {
    let node = status_node(ctx, AttributeClass::Attachment, "Attachment state");
    for attachment in ctx.robot.model_details().supported_attachments {
        let name = friendly_name(attachment);
        let robot = ctx.robot.clone();
        let matcher = AttributeMatcher::typed(AttributeClass::Attachment, attachment.as_str());
        let property = PropertyMqttHandle::new(PropertyOptions {
            parent_topic: node.base_topic(),
            topic_name: attachment.as_str(),
            friendly_name: name,
            datatype: DataType::Boolean,
            format: None,
            unit: None,
            access: Access::Read(getter(move |_| {
                let attached = matches!(
                    robot.core().first_matching_attribute(&matcher),
                    Some(StateAttribute::Attachment { attached: true, .. })
                );
                async move { Ok(Json::Bool(attached).into()) }
            })),
        });
        property.base().attach_home_assistant_component(inline(
            ctx,
            InlineOptions {
                name: format!("{attachment}_attachment"),
                friendly_name: format!("{name} Attachment"),
                component_type: component_type::BINARY_SENSOR,
                base_topic_reference: None,
                autoconf: vec![
                    ("state_topic", property.base_topic().into()),
                    ("payload_off", "false".into()),
                    ("payload_on", "true".into()),
                    ("entity_category", entity_category::DIAGNOSTIC.into()),
                ],
                topics: None,
            },
        ));
        node.register_child(property);
    }
    node
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mqtt::capabilities::testing::{autoconf, child, connect_anchors, value};
    use crate::mqtt::testing::{attributes, fixture};

    #[tokio::test]
    async fn attachments_are_binary_sensors() {
        let fx = fixture(true, &[]);
        connect_anchors(&fx.controller).await;
        let node = fx.with_context(build);
        let supported = fx.robot.model_details().supported_attachments;
        assert!(!supported.is_empty());
        let names: Vec<&str> = supported.iter().map(|a| a.as_str()).collect();
        let attrs = attributes(&*node);
        assert_eq!(attrs["$name"], "Attachment state");
        assert_eq!(attrs["$type"], "Status");
        assert_eq!(attrs["$properties"], names.join(","));
        assert_eq!(node.base_topic(), "valetudo/robot/AttachmentStateAttribute");

        let first = supported[0];
        let property = child(&node, first.as_str());
        assert_eq!(attributes(&*property)["$datatype"], "boolean");
        let payload = autoconf(&*property);
        assert_eq!(
            payload["state_topic"],
            format!("valetudo/robot/AttachmentStateAttribute/{first}")
        );
        assert_eq!(payload["payload_on"], "true");
        assert_eq!(
            payload["name"],
            format!("{} Attachment", friendly_name(first))
        );
        fx.robot
            .core()
            .upsert_attribute(StateAttribute::attachment(first, true));
        assert_eq!(
            value(&fx.controller, &node, first.as_str())
                .await
                .as_deref(),
            Some("true")
        );
        fx.robot
            .core()
            .upsert_attribute(StateAttribute::attachment(first, false));
        assert_eq!(
            value(&fx.controller, &node, first.as_str())
                .await
                .as_deref(),
            Some("false")
        );
    }
}
