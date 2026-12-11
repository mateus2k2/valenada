//! Battery level and charging state.

use super::{enum_format, status_node};
use crate::mqtt::common::unit;
use crate::mqtt::handles::{
    getter, Access, HandleContext, MqttHandle, NodeMqttHandle, PropertyMqttHandle, PropertyOptions,
};
use crate::mqtt::homeassistant::{
    component_type, device_class, entity_category, inline, state_class, InlineOptions,
};
use crate::mqtt::homie::DataType;
use serde_json::Value as Json;
use std::sync::Arc;
use valetudo_types::core::json_number;
use valetudo_types::state::{AttributeClass, AttributeMatcher, BatteryFlag, StateAttribute};

pub fn build(ctx: &HandleContext) -> Arc<NodeMqttHandle> {
    let node = status_node(ctx, AttributeClass::Battery, "Battery state");
    let matcher = AttributeMatcher::class(AttributeClass::Battery);

    let (robot, level_matcher) = (ctx.robot.clone(), matcher.clone());
    let level = PropertyMqttHandle::new(PropertyOptions {
        parent_topic: node.base_topic(),
        topic_name: "level",
        friendly_name: "Battery level",
        datatype: DataType::Integer,
        format: None,
        unit: Some(unit::PERCENT),
        access: Access::Read(getter(move |_| {
            let level = match robot.core().first_matching_attribute(&level_matcher) {
                Some(StateAttribute::Battery { level, .. }) => json_number(level),
                _ => Json::Null,
            };
            async move { Ok(level.into()) }
        })),
    });
    level.base().attach_home_assistant_component(inline(
        ctx,
        InlineOptions {
            name: "battery_level".into(),
            friendly_name: "Battery level".into(),
            component_type: component_type::SENSOR,
            base_topic_reference: None,
            autoconf: vec![
                ("state_topic", level.base_topic().into()),
                ("icon", "mdi:battery".into()),
                ("entity_category", entity_category::DIAGNOSTIC.into()),
                ("unit_of_measurement", unit::PERCENT.into()),
                ("device_class", device_class::BATTERY.into()),
                ("state_class", state_class::MEASUREMENT.into()),
            ],
            topics: None,
        },
    ));
    node.register_child(level);

    let robot = ctx.robot.clone();
    node.register_child(PropertyMqttHandle::new(PropertyOptions {
        parent_topic: node.base_topic(),
        topic_name: "status",
        friendly_name: "Battery status",
        datatype: DataType::Enum,
        format: Some(enum_format(BatteryFlag::ALL)),
        unit: None,
        access: Access::Read(getter(move |_| {
            let flag = match robot.core().first_matching_attribute(&matcher) {
                Some(StateAttribute::Battery { flag, .. }) => flag.as_str().into(),
                _ => Json::Null,
            };
            async move { Ok(flag.into()) }
        })),
    }));
    node
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mqtt::capabilities::testing::{autoconf, child, connect_anchors, value};
    use crate::mqtt::testing::{attributes, fixture};

    #[tokio::test]
    async fn level_and_status_follow_the_attribute() {
        let fx = fixture(true, &[]);
        connect_anchors(&fx.controller).await;
        let node = fx.with_context(build);
        assert_eq!(
            attributes(&*node).to_string(),
            r#"{"$name":"Battery state","$type":"Status","$properties":"level,status"}"#
        );
        assert_eq!(
            attributes(&*child(&node, "status")).to_string(),
            r#"{"$name":"Battery status","$datatype":"enum","$settable":"false","$retained":"true","$format":"none,charging,discharging,charged"}"#
        );
        assert_eq!(
            autoconf(&*child(&node, "level")).to_string(),
            concat!(
                r#"{"state_topic":"valetudo/robot/BatteryStateAttribute/level","icon":"mdi:battery","#,
                r#""entity_category":"diagnostic","unit_of_measurement":"%","device_class":"battery","#,
                r#""state_class":"measurement","name":"Battery level","#,
                r#""default_entity_id":"sensor.valetudo_robot_battery_level"}"#
            )
        );
        fx.robot
            .core()
            .upsert_attribute(StateAttribute::battery(87.4, BatteryFlag::Discharging));
        assert_eq!(
            value(&fx.controller, &node, "level").await.as_deref(),
            Some("87")
        );
        assert_eq!(
            value(&fx.controller, &node, "status").await.as_deref(),
            Some("discharging")
        );
    }
}
