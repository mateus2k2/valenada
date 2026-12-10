//! Start, stop, pause and return to the dock.

use super::capability_node;
use crate::core::capabilities::basic_control::BasicControlCapability;
use crate::core::capabilities::CapabilityType;
use crate::mqtt::common::commands::basic_control as command;
use crate::mqtt::handles::{
    setter, Access, HandleContext, NodeMqttHandle, PropertyMqttHandle, PropertyOptions,
};
use crate::mqtt::homeassistant::reference_id;
use crate::mqtt::homie::DataType;
use serde_json::Value as Json;
use std::sync::Arc;

const TYPE: CapabilityType = CapabilityType::BasicControl;

pub fn build(ctx: &HandleContext) -> Option<Arc<NodeMqttHandle>> {
    let capability = ctx
        .robot
        .core()
        .capability::<dyn BasicControlCapability>(TYPE)?;
    let node = capability_node(ctx, TYPE, "Basic control", Vec::new(), None);
    let operation = PropertyMqttHandle::new(PropertyOptions {
        parent_topic: node.base_topic(),
        topic_name: "operation",
        friendly_name: "Operation",
        datatype: DataType::Enum,
        format: Some(command::ALL.join(",")),
        unit: None,
        access: Access::Command(setter(move |_, value: Json| {
            let capability = capability.clone();
            async move {
                let result = match value.as_str() {
                    Some(command::START) => capability.start().await,
                    Some(command::STOP) => capability.stop().await,
                    Some(command::PAUSE) => capability.pause().await,
                    Some(command::HOME) => capability.home().await,
                    _ => Ok(()),
                };
                result.map_err(|e| e.to_string())
            }
        })),
    });
    ctx.anchors
        .topic_reference(reference_id::BASIC_CONTROL_COMMAND)
        .post_detached(
            ctx.controller,
            format!("{}/set", operation.base_topic()).into(),
        );
    node.register_child(operation);
    Some(node)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mqtt::capabilities::testing::{child, set, value};
    use crate::mqtt::testing::{attributes, fixture};
    use valetudo_types::state::{AttributeClass, AttributeMatcher, StateAttribute, StatusValue};

    fn status(fx: &crate::mqtt::testing::Fixture) -> StatusValue {
        match fx
            .robot
            .core()
            .first_matching_attribute(&AttributeMatcher::class(AttributeClass::Status))
        {
            Some(StateAttribute::Status { value, .. }) => value,
            _ => panic!("no status"),
        }
    }

    #[tokio::test]
    async fn operation_commands_reach_the_robot() {
        let fx = fixture(true, &[]);
        let node = fx.with_context(build).unwrap();
        assert_eq!(
            attributes(&*child(&node, "operation")).to_string(),
            r#"{"$name":"Operation","$datatype":"enum","$settable":"true","$retained":"false","$format":"START,STOP,PAUSE,HOME"}"#
        );
        assert_eq!(
            fx.controller
                .session()
                .anchors
                .topic_reference(reference_id::BASIC_CONTROL_COMMAND)
                .value(),
            "valetudo/robot/BasicControlCapability/operation/set"
        );
        set(&fx.controller, &node, "operation", "START").await;
        assert_eq!(status(&fx), StatusValue::Cleaning);
        // Not a command: ignored, the last one stays.
        set(&fx.controller, &node, "operation", "start").await;
        assert_eq!(
            value(&fx.controller, &node, "operation").await.as_deref(),
            Some("START")
        );
        set(&fx.controller, &node, "operation", "PAUSE").await;
        assert_eq!(status(&fx), StatusValue::Paused);
    }
}
