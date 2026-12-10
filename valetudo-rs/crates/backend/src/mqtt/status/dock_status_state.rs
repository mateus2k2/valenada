//! What the dock is doing.

use super::{enum_format, status_node};
use crate::mqtt::handles::{
    getter, Access, HandleContext, MqttHandle, NodeMqttHandle, PropertyMqttHandle, PropertyOptions,
};
use crate::mqtt::homeassistant::{component_type, entity_category, inline, InlineOptions};
use crate::mqtt::homie::DataType;
use serde_json::Value as Json;
use std::sync::Arc;
use valetudo_types::state::{AttributeClass, AttributeMatcher, DockStatusValue, StateAttribute};

pub fn build(ctx: &HandleContext) -> Arc<NodeMqttHandle> {
    let node = status_node(ctx, AttributeClass::DockStatus, "Dock state");
    let robot = ctx.robot.clone();
    let matcher = AttributeMatcher::class(AttributeClass::DockStatus);
    let status = PropertyMqttHandle::new(PropertyOptions {
        parent_topic: node.base_topic(),
        topic_name: "status",
        friendly_name: "Status",
        datatype: DataType::Enum,
        format: Some(enum_format(DockStatusValue::ALL)),
        unit: None,
        access: Access::Read(getter(move |_| {
            let value = match robot.core().first_matching_attribute(&matcher) {
                Some(StateAttribute::DockStatus { value, .. }) => value.as_str().into(),
                // Not a value of the enum, so nothing gets published.
                _ => Json::Bool(false),
            };
            async move { Ok(value.into()) }
        })),
    });
    status.base().attach_home_assistant_component(inline(
        ctx,
        InlineOptions {
            name: "dock_status".into(),
            friendly_name: "Dock Status".into(),
            component_type: component_type::SENSOR,
            base_topic_reference: None,
            autoconf: vec![
                ("state_topic", status.base_topic().into()),
                ("icon", "mdi:home".into()),
                ("entity_category", entity_category::DIAGNOSTIC.into()),
            ],
            topics: None,
        },
    ));
    node.register_child(status);
    node
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mqtt::capabilities::testing::{autoconf, child, connect_anchors, value};
    use crate::mqtt::testing::{attributes, fixture};

    #[tokio::test]
    async fn status_is_an_enum_sensor() {
        let fx = fixture(true, &[]);
        connect_anchors(&fx.controller).await;
        let node = fx.with_context(build);
        assert_eq!(
            attributes(&*node).to_string(),
            r#"{"$name":"Dock state","$type":"Status","$properties":"status"}"#
        );
        let status = child(&node, "status");
        assert_eq!(
            attributes(&*status).to_string(),
            r#"{"$name":"Status","$datatype":"enum","$settable":"false","$retained":"true","$format":"error,idle,pause,emptying,cleaning,drying"}"#
        );
        assert_eq!(
            autoconf(&*status).to_string(),
            concat!(
                r#"{"state_topic":"valetudo/robot/DockStatusStateAttribute/status","icon":"mdi:home","#,
                r#""entity_category":"diagnostic","name":"Dock Status","#,
                r#""default_entity_id":"sensor.valetudo_robot_dock_status"}"#
            )
        );
        fx.robot
            .core()
            .upsert_attribute(StateAttribute::dock_status(DockStatusValue::Drying));
        assert_eq!(
            value(&fx.controller, &node, "status").await.as_deref(),
            Some("drying")
        );
        fx.robot
            .core()
            .remove_matching_attributes(&AttributeMatcher::class(AttributeClass::DockStatus));
        assert_eq!(value(&fx.controller, &node, "status").await, None);
    }
}
