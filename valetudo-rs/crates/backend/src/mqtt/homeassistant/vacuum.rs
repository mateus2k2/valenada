//! The `vacuum` entity: Home Assistant's own idea of a robot vacuum, with
//! state, basic commands, fan speed and segment cleaning.

use super::anchor::{anchor_id, reference_id, Template};
use super::component::HassComponent;
use super::component_type;
use crate::core::capabilities::basic_control::BasicControlCapability;
use crate::core::capabilities::locate::LocateCapability;
use crate::core::capabilities::CapabilityType;
use crate::mqtt::common::commands;
use crate::mqtt::controller::Subscription;
use crate::mqtt::handles::HandleContext;
use serde_json::{json, Value as Json};
use std::sync::Arc;

pub fn vacuum(ctx: &HandleContext) -> Arc<HassComponent> {
    let core = ctx.robot.core();
    let component_id = format!("{}_vacuum", ctx.hass.identifier);
    let base_topic = HassComponent::base_topic_for(ctx.hass, &component_id);
    let basic_control = core.capability::<dyn BasicControlCapability>(CapabilityType::BasicControl);
    let locate = core.capability::<dyn LocateCapability>(CapabilityType::Locate);
    let has_fan_speed = core.has_capability(CapabilityType::FanSpeedControl);
    let has_segments = core.has_capability(CapabilityType::MapSegmentation);

    let mut features = vec!["status", "start", "stop", "pause", "return_home"];
    if locate.is_some() {
        features.push("locate");
    }
    if has_fan_speed {
        features.push("fan_speed");
    }
    let mut autoconf: Vec<(String, Template)> = vec![
        ("name".into(), "Robot".into()),
        (
            "default_entity_id".into(),
            format!("{}.{}", component_type::VACUUM, ctx.hass.object_id).into(),
        ),
        ("supported_features".into(), json!(features).into()),
        ("state_topic".into(), format!("{base_topic}/state").into()),
        (
            "command_topic".into(),
            format!("{base_topic}/command").into(),
        ),
        (
            "payload_start".into(),
            commands::basic_control::START.into(),
        ),
        (
            "payload_pause".into(),
            commands::basic_control::PAUSE.into(),
        ),
        (
            "payload_return_to_base".into(),
            commands::basic_control::HOME.into(),
        ),
        ("payload_stop".into(), commands::basic_control::STOP.into()),
        ("payload_locate".into(), commands::HASS_LOCATE.into()),
    ];
    let mut state: Vec<(String, Template)> = vec![(
        "state".into(),
        ctx.anchors.anchor(anchor_id::VACUUM_STATE).into(),
    )];
    if has_fan_speed {
        // Both are only known once the fan speed handle exists.
        autoconf.push((
            "fan_speed_list".into(),
            ctx.anchors
                .topic_reference(reference_id::FAN_SPEED_PRESETS)
                .into(),
        ));
        autoconf.push((
            "set_fan_speed_topic".into(),
            ctx.anchors
                .topic_reference(reference_id::FAN_SPEED_SET)
                .into(),
        ));
        state.push((
            "fan_speed".into(),
            ctx.anchors.anchor(anchor_id::FAN_SPEED).into(),
        ));
    }
    if has_segments {
        autoconf.push((
            "clean_segments_command_topic".into(),
            ctx.anchors
                .topic_reference(reference_id::CLEAN_SEGMENT_COMMAND)
                .into(),
        ));
        autoconf.push((
            "clean_segments_command_template".into(),
            "{\"segment_ids\": {{value | to_json}}, \"customOrder\": true}".into(),
        ));
        state.push((
            "segments".into(),
            ctx.anchors.anchor(anchor_id::MAP_SEGMENTS).into(),
        ));
    }

    let command: Subscription = Arc::new(move |_controller, value: String| {
        let (basic_control, locate) = (basic_control.clone(), locate.clone());
        Box::pin(async move {
            let missing = || "The robot has no BasicControlCapability".to_string();
            let result = match value.as_str() {
                commands::basic_control::START => basic_control.ok_or_else(missing)?.start().await,
                commands::basic_control::STOP => basic_control.ok_or_else(missing)?.stop().await,
                commands::basic_control::PAUSE => basic_control.ok_or_else(missing)?.pause().await,
                commands::basic_control::HOME => basic_control.ok_or_else(missing)?.home().await,
                commands::HASS_LOCATE => match locate {
                    Some(locate) => locate.locate().await,
                    None => Ok(()),
                },
                _ => Ok(()),
            };
            result.map_err(|e| e.to_string())
        })
    });

    HassComponent::new(
        ctx.hass,
        component_type::VACUUM,
        component_id,
        autoconf,
        Some(Template::object([("state", Template::Object(state))])),
        vec![(format!("{base_topic}/command"), command)],
    )
}

/// The value the vacuum entity shows for a robot status.
pub fn hass_state(status: valetudo_types::state::StatusValue) -> Json {
    use valetudo_types::state::StatusValue;
    Json::String(
        match status {
            StatusValue::Error => "error",
            StatusValue::Docked => "docked",
            StatusValue::Idle => "idle",
            StatusValue::Returning => "returning",
            StatusValue::Paused => "paused",
            StatusValue::Cleaning | StatusValue::ManualControl | StatusValue::Moving => "cleaning",
        }
        .to_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mqtt::testing::fixture;
    use valetudo_types::state::StatusValue;

    #[tokio::test]
    async fn vacuum_entity_lists_what_the_robot_can_do() {
        let fx = fixture(true, &[]);
        let component = fx.with_context(vacuum);
        assert_eq!(
            component.autoconf_topic(),
            "homeassistant/vacuum/robot/robot_vacuum/config"
        );
        let anchors = fx.controller.session().anchors.clone();
        anchors
            .topic_reference(reference_id::AVAILABILITY)
            .post(&fx.controller, json!("valetudo/robot/$state"))
            .await;
        // The mock robot has fan speed and segments: their references were
        // posted when the fixture built its handle tree.
        let payload = component.resolved_autoconf().unwrap().unwrap();
        let text = payload.to_string();
        assert!(
            text.starts_with(concat!(
                r#"{"name":"Robot","default_entity_id":"vacuum.valetudo_robot","#,
                r#""supported_features":["status","start","stop","pause","return_home","locate","fan_speed"],"#,
                r#""state_topic":"valetudo/robot/hass/robot_vacuum/state","#,
                r#""command_topic":"valetudo/robot/hass/robot_vacuum/command","#,
                r#""payload_start":"START","payload_pause":"PAUSE","payload_return_to_base":"HOME","#,
                r#""payload_stop":"STOP","payload_locate":"LOCATE","fan_speed_list":["#
            )),
            "{text}"
        );
        assert_eq!(
            payload["set_fan_speed_topic"],
            json!("valetudo/robot/FanSpeedControlCapability/preset/set")
        );
        assert_eq!(
            payload["clean_segments_command_topic"],
            json!("valetudo/robot/MapSegmentationCapability/clean/set")
        );
        assert_eq!(payload["unique_id"], json!("robot_vacuum"));
        assert_eq!(hass_state(StatusValue::Moving), json!("cleaning"));
        assert_eq!(hass_state(StatusValue::Docked), json!("docked"));
    }
}
