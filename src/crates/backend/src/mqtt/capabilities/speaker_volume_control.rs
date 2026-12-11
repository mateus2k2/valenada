//! The speaker volume as a number from 0 to 100.

use super::capability_node;
use crate::core::capabilities::speaker_volume_control::SpeakerVolumeControlCapability;
use crate::core::capabilities::CapabilityType;
use crate::mqtt::handles::{
    getter, setter, Access, HandleContext, MqttHandle, NodeMqttHandle, PropertyMqttHandle,
    PropertyOptions,
};
use crate::mqtt::homeassistant::{component_type, entity_category, inline, InlineOptions};
use crate::mqtt::homie::DataType;
use serde_json::Value as Json;
use std::sync::Arc;
use valetudo_types::core::json_number;

const TYPE: CapabilityType = CapabilityType::SpeakerVolumeControl;

/// The volume a payload asks for, if it is a whole number from 0 to 100.
fn valid_volume(value: &Json) -> Option<f64> {
    value
        .as_f64()
        .filter(|v| v.fract() == 0.0 && (0.0..=100.0).contains(v))
}

pub fn build(ctx: &HandleContext) -> Option<Arc<NodeMqttHandle>> {
    let capability = ctx
        .robot
        .core()
        .capability::<dyn SpeakerVolumeControlCapability>(TYPE)?;
    let node = capability_node(ctx, TYPE, "Speaker volume control", Vec::new(), None);
    let (reader, writer) = (capability.clone(), capability);
    let value = PropertyMqttHandle::new(PropertyOptions {
        parent_topic: node.base_topic(),
        topic_name: "value",
        friendly_name: "Speaker volume",
        datatype: DataType::Integer,
        format: Some("0:100".into()),
        unit: None,
        access: Access::ReadWrite(
            getter(move |_| {
                let capability = reader.clone();
                async move {
                    let volume = capability.get_volume().await.map_err(|e| e.to_string())?;
                    Ok(json_number(volume).into())
                }
            }),
            setter(move |_, value: Json| {
                let capability = writer.clone();
                async move {
                    let volume = valid_volume(&value).ok_or("Invalid speaker volume")?;
                    capability
                        .set_volume(volume)
                        .await
                        .map_err(|e| e.to_string())
                }
            }),
        ),
    });
    value.base().attach_home_assistant_component(inline(
        ctx,
        InlineOptions {
            name: TYPE.as_str().into(),
            friendly_name: "Speaker volume".into(),
            component_type: component_type::NUMBER,
            base_topic_reference: None,
            autoconf: vec![
                ("state_topic", value.base_topic().into()),
                (
                    "command_topic",
                    format!("{}/set", value.base_topic()).into(),
                ),
                ("icon", "mdi:volume-source".into()),
                ("entity_category", entity_category::CONFIG.into()),
            ],
            topics: None,
        },
    ));
    node.register_child(value);
    Some(node)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mqtt::capabilities::testing::{autoconf, child, connect_anchors, set, value};
    use crate::mqtt::testing::{attributes, fixture};
    use serde_json::json;

    #[test]
    fn only_whole_percentages_are_volumes() {
        assert_eq!(valid_volume(&json!(0)), Some(0.0));
        assert_eq!(valid_volume(&json!(100)), Some(100.0));
        assert_eq!(valid_volume(&json!(101)), None);
        assert_eq!(valid_volume(&json!(-1)), None);
        assert_eq!(valid_volume(&json!(50.5)), None);
        assert_eq!(valid_volume(&json!(null)), None);
    }

    #[tokio::test]
    async fn volume_is_a_number_entity() {
        let fx = fixture(true, &[]);
        connect_anchors(&fx.controller).await;
        let node = fx.with_context(build).unwrap();
        let property = child(&node, "value");
        assert_eq!(
            attributes(&*property).to_string(),
            r#"{"$name":"Speaker volume","$datatype":"integer","$settable":"true","$retained":"true","$format":"0:100"}"#
        );
        assert_eq!(
            autoconf(&*property).to_string(),
            concat!(
                r#"{"state_topic":"valetudo/robot/SpeakerVolumeControlCapability/value","#,
                r#""command_topic":"valetudo/robot/SpeakerVolumeControlCapability/value/set","#,
                r#""icon":"mdi:volume-source","entity_category":"config","name":"Speaker volume","#,
                r#""default_entity_id":"number.valetudo_robot_speaker_volume"}"#
            )
        );
        set(&fx.controller, &node, "value", "42").await;
        assert_eq!(
            value(&fx.controller, &node, "value").await.as_deref(),
            Some("42")
        );
        for invalid in ["142", "loud", "-3"] {
            set(&fx.controller, &node, "value", invalid).await;
        }
        assert_eq!(
            value(&fx.controller, &node, "value").await.as_deref(),
            Some("42")
        );
    }
}
