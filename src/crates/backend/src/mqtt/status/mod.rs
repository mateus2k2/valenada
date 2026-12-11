//! The Homie nodes of the robot's state attributes, one module per attribute
//! class. A node is attached once the robot reports an attribute of its class.

pub mod attachment_state;
pub mod battery_state;
pub mod dock_component_state;
pub mod dock_status_state;
pub mod status_state;

use super::handles::{HandleContext, NodeMqttHandle, NodeOptions};
use std::sync::Arc;
use valetudo_types::state::{AttributeClass, AttributeMatcher};

/// The node of a state attribute class: named after the class, of type
/// `Status`, publishing again whenever an attribute of the class changes.
pub(crate) fn status_node(
    ctx: &HandleContext,
    class: AttributeClass,
    friendly_name: &str,
) -> Arc<NodeMqttHandle> {
    NodeMqttHandle::new(NodeOptions {
        parent_topic: ctx.parent_topic,
        topic_name: class.as_str(),
        friendly_name,
        type_: "Status",
        status_attributes: vec![AttributeMatcher::class(class)],
        before_refresh: None,
    })
}

/// The values of a string enum, comma separated, as `$format` lists them.
pub(crate) fn enum_format<T: std::fmt::Display>(values: &[T]) -> String {
    let values: Vec<String> = values.iter().map(T::to_string).collect();
    values.join(",")
}
