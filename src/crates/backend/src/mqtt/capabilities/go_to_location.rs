//! Sends the robot to a spot, given as the JSON the REST API takes.

use super::capability_node;
use crate::core::capabilities::go_to_location::GoToLocationCapability;
use crate::core::capabilities::CapabilityType;
use crate::mqtt::handles::{
    setter, Access, HandleContext, NodeMqttHandle, PropertyMqttHandle, PropertyOptions,
};
use crate::mqtt::homie::DataType;
use serde_json::Value as Json;
use std::sync::Arc;
use valetudo_types::core::ValetudoGoToLocation;

const TYPE: CapabilityType = CapabilityType::GoToLocation;

/// The location of a payload like `{"coordinates": {"x": 50, "y": 50}}`.
fn parse(payload: &str) -> Result<ValetudoGoToLocation, String> {
    let request: Json = serde_json::from_str(payload).map_err(|e| e.to_string())?;
    let coordinates = request.get("coordinates");
    let number = |key| {
        coordinates
            .and_then(|c| c.get(key))
            .filter(|v| v.is_number())
            .and_then(Json::as_f64)
    };
    match (number("x"), number("y")) {
        (Some(x), Some(y)) => Ok(ValetudoGoToLocation::new(x, y)),
        _ => Err("Invalid go to location payload".into()),
    }
}

pub fn build(ctx: &HandleContext) -> Option<Arc<NodeMqttHandle>> {
    let capability = ctx
        .robot
        .core()
        .capability::<dyn GoToLocationCapability>(TYPE)?;
    let node = capability_node(ctx, TYPE, "Go to location", Vec::new(), None);
    node.register_child(PropertyMqttHandle::new(PropertyOptions {
        parent_topic: node.base_topic(),
        topic_name: "go",
        friendly_name: "Go to location",
        datatype: DataType::String,
        format: Some("same json as the REST interface".into()),
        unit: None,
        access: Access::Command(setter(move |_, value: Json| {
            let capability = capability.clone();
            async move {
                let location = parse(value.as_str().unwrap_or_default())?;
                capability.go_to(location).await.map_err(|e| e.to_string())
            }
        })),
    }));
    Some(node)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mqtt::capabilities::testing::child;
    use crate::mqtt::testing::{attributes, fixture};

    #[test]
    fn payload_needs_numeric_coordinates() {
        let location = parse(r#"{"coordinates": {"x": 50, "y": 62.5}}"#).unwrap();
        assert_eq!(
            (location.coordinates.x, location.coordinates.y),
            (50.0, 62.5)
        );
        for invalid in [
            r#"{"coordinates": {"x": "50", "y": 50}}"#,
            r#"{"coordinates": {"x": 50}}"#,
            r#"{}"#,
            "null",
            "[1, 2]",
        ] {
            assert_eq!(
                parse(invalid).unwrap_err(),
                "Invalid go to location payload",
                "{invalid}"
            );
        }
        assert!(parse("not json").is_err());
    }

    #[tokio::test]
    async fn go_is_a_command() {
        let fx = fixture(true, &[]);
        let node = fx.with_context(build).unwrap();
        assert_eq!(
            attributes(&*child(&node, "go")).to_string(),
            r#"{"$name":"Go to location","$datatype":"string","$settable":"true","$retained":"false","$format":"same json as the REST interface"}"#
        );
    }
}
