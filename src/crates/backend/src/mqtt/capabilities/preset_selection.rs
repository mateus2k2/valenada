//! Fan speed, water usage and operation mode as selects over their presets.

use super::capability_node;
use crate::core::capabilities::preset_selection::PresetSelectionCapability;
use crate::core::capabilities::CapabilityType;
use crate::core::RobotCore;
use crate::mqtt::common::commands::inc_dec;
use crate::mqtt::handles::{
    getter, setter, Access, HandleContext, MqttHandle, NodeMqttHandle, PropertyMqttHandle,
    PropertyOptions,
};
use crate::mqtt::homeassistant::{
    anchor_id, component_type, entity_category, inline, reference_id, InlineOptions,
};
use crate::mqtt::homie::DataType;
use serde_json::{json, Value as Json};
use std::sync::Arc;
use valetudo_types::state::{AttributeClass, AttributeMatcher, PresetType, StateAttribute};

/// Name, icon and the state attribute a preset capability goes with.
fn presentation(type_: CapabilityType) -> Option<(&'static str, &'static str, PresetType)> {
    Some(match type_ {
        CapabilityType::FanSpeedControl => ("Fan", "mdi:fan", PresetType::FanSpeed),
        CapabilityType::WaterUsageControl => ("Water", "mdi:water-pump", PresetType::WaterGrade),
        CapabilityType::OperationModeControl => {
            ("Mode", "mdi:developer-board", PresetType::OperationMode)
        }
        _ => return None,
    })
}

/// The preset the robot is on, according to its state.
fn current_preset(core: &RobotCore, matcher: &AttributeMatcher) -> Option<String> {
    match core.first_matching_attribute(matcher) {
        Some(StateAttribute::PresetSelection { value, .. }) => Some(value),
        _ => None,
    }
}

pub fn build(ctx: &HandleContext, type_: CapabilityType) -> Option<Arc<NodeMqttHandle>> {
    let (friendly_name, icon, preset_type) = presentation(type_)?;
    let capability = ctx
        .robot
        .core()
        .capability::<dyn PresetSelectionCapability>(type_)?;
    let matcher = AttributeMatcher::typed(AttributeClass::PresetSelection, preset_type.as_str());
    let presets = capability.preset_names();
    let is_fan_speed = type_ == CapabilityType::FanSpeedControl;
    let node = capability_node(
        ctx,
        type_,
        &format!("{friendly_name} control"),
        vec![matcher.clone()],
        None,
    );

    let (reader, anchors, read_matcher) = (ctx.robot.clone(), ctx.anchors.clone(), matcher.clone());
    let (writer, robot) = (capability, ctx.robot.clone());
    let preset = PropertyMqttHandle::new(PropertyOptions {
        parent_topic: node.base_topic(),
        topic_name: "preset",
        friendly_name,
        datatype: DataType::Enum,
        format: Some(presets.join(",")),
        unit: None,
        access: Access::ReadWrite(
            getter(move |controller| {
                let value = current_preset(reader.core(), &read_matcher);
                let anchors = anchors.clone();
                async move {
                    let Some(value) = value else {
                        return Ok(Json::Null.into());
                    };
                    if is_fan_speed {
                        anchors
                            .anchor(anchor_id::FAN_SPEED)
                            .post(&controller, value.clone().into())
                            .await;
                    }
                    Ok(Json::String(value).into())
                }
            }),
            setter(move |_, value: Json| {
                let (capability, robot, matcher) = (writer.clone(), robot.clone(), matcher.clone());
                async move {
                    let mut preset = value.as_str().unwrap_or_default().to_owned();
                    if inc_dec::ALL.contains(&preset.as_str()) {
                        // Stepping through the presets was never finished in
                        // the original: it selects the current one again.
                        let Some(current) = current_preset(robot.core(), &matcher) else {
                            return Ok(());
                        };
                        if !capability.preset_names().contains(&current) {
                            return Ok(());
                        }
                        preset = current;
                    }
                    capability
                        .select_preset(&preset)
                        .await
                        .map_err(|e| e.to_string())
                }
            }),
        ),
    });
    preset.base().attach_home_assistant_component(inline(
        ctx,
        InlineOptions {
            name: type_.as_str().into(),
            friendly_name: friendly_name.into(),
            component_type: component_type::SELECT,
            base_topic_reference: None,
            autoconf: vec![
                ("state_topic", preset.base_topic().into()),
                ("value_template", "{{ value }}".into()),
                (
                    "command_topic",
                    format!("{}/set", preset.base_topic()).into(),
                ),
                ("options", json!(presets).into()),
                ("icon", icon.into()),
                ("entity_category", entity_category::CONFIG.into()),
            ],
            topics: None,
        },
    ));
    if is_fan_speed {
        // Home Assistant's vacuum entity has a fan speed setting of its own,
        // so the same control is offered twice; these feed that entity.
        ctx.anchors
            .topic_reference(reference_id::FAN_SPEED_PRESETS)
            .post_detached(ctx.controller, json!(presets));
        ctx.anchors
            .topic_reference(reference_id::FAN_SPEED_SET)
            .post_detached(
                ctx.controller,
                format!("{}/set", preset.base_topic()).into(),
            );
    }
    node.register_child(preset);
    Some(node)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mqtt::capabilities::testing::{autoconf, child, connect_anchors, set, value};
    use crate::mqtt::testing::{attributes, fixture};

    #[tokio::test]
    async fn fan_speed_is_a_select_and_feeds_the_vacuum_entity() {
        let fx = fixture(true, &[]);
        connect_anchors(&fx.controller).await;
        assert!(fx
            .with_context(|ctx| build(ctx, CapabilityType::Locate))
            .is_none());
        let node = fx
            .with_context(|ctx| build(ctx, CapabilityType::FanSpeedControl))
            .unwrap();
        assert_eq!(
            attributes(&*node).to_string(),
            r#"{"$name":"Fan control","$type":"Capability","$properties":"preset"}"#
        );
        let preset = child(&node, "preset");
        let attrs = attributes(&*preset);
        assert_eq!(attrs["$name"], "Fan");
        assert_eq!(attrs["$datatype"], "enum");
        let format = attrs["$format"].as_str().unwrap().to_owned();
        let presets: Vec<&str> = format.split(',').collect();
        assert!(presets.len() > 1, "{format}");

        let payload = autoconf(&*preset);
        assert_eq!(payload["options"], json!(presets));
        assert_eq!(payload["icon"], "mdi:fan");
        assert_eq!(payload["name"], "Fan");
        assert_eq!(payload["default_entity_id"], "select.valetudo_robot_fan");
        assert_eq!(
            payload["command_topic"],
            "valetudo/robot/FanSpeedControlCapability/preset/set"
        );
        let anchors = fx.controller.session().anchors.clone();
        assert_eq!(
            anchors
                .topic_reference(reference_id::FAN_SPEED_PRESETS)
                .value(),
            json!(presets)
        );

        let target = presets[presets.len() - 1];
        set(&fx.controller, &node, "preset", target).await;
        assert_eq!(
            value(&fx.controller, &node, "preset").await.as_deref(),
            Some(target)
        );
        assert_eq!(anchors.anchor(anchor_id::FAN_SPEED).value(), json!(target));
        // Not a preset: refused by the enum check.
        set(&fx.controller, &node, "preset", "warp").await;
        assert_eq!(
            value(&fx.controller, &node, "preset").await.as_deref(),
            Some(target)
        );
    }

    #[tokio::test]
    async fn water_usage_does_not_touch_the_fan_speed_anchor() {
        let fx = fixture(true, &[]);
        let node = fx
            .with_context(|ctx| build(ctx, CapabilityType::WaterUsageControl))
            .unwrap();
        assert_eq!(attributes(&*node)["$name"], "Water control");
        assert!(value(&fx.controller, &node, "preset").await.is_some());
        assert!(fx
            .controller
            .session()
            .anchors
            .anchor(anchor_id::FAN_SPEED)
            .value()
            .is_null());
    }
}
