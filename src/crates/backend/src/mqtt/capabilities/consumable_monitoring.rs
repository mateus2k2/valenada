//! How much life the consumables have left, and buttons to reset them.

use super::capability_node;
use crate::core::capabilities::consumable_monitoring::ConsumableMonitoringCapability;
use crate::core::capabilities::CapabilityType;
use crate::mqtt::common::{commands, unit};
use crate::mqtt::handles::node::refresh_hook;
use crate::mqtt::handles::{
    getter, setter, Access, HandleContext, MqttHandle, NodeMqttHandle, PropertyMqttHandle,
    PropertyOptions,
};
use crate::mqtt::homeassistant::{
    anchor_id, component_type, device_class, entity_category, inline, reference_id, state_class,
    InlineOptions, Template,
};
use crate::mqtt::homie::DataType;
use serde_json::Value as Json;
use std::sync::{Arc, Mutex};
use valetudo_types::core::{json_number, ValetudoConsumable};

const TYPE: CapabilityType = CapabilityType::ConsumableMonitoring;

/// The topic of a consumable: its type, and its sub type unless that is `none`.
fn topic_id(type_: &str, sub_type: &str) -> String {
    if sub_type == "none" {
        type_.to_owned()
    } else {
        format!("{type_}-{sub_type}")
    }
}

/// E.g. "Main Brush" or "Filter".
fn friendly_name(type_: &str, sub_type: &str) -> String {
    let part = match sub_type {
        "main" => "Main ",
        "secondary" => "Secondary ",
        "side_right" => "Right ",
        "side_left" => "Left ",
        "dock" => "Dock ",
        "sensor" => "Sensor ",
        "wheel" => "Wheel ",
        _ => "",
    };
    let kind = match type_ {
        "brush" => "Brush",
        "filter" => "Filter",
        "cleaning" => "Cleaning",
        "mop" => "Mop",
        "detergent" => "Detergent",
        "bin" => "Bin",
        _ => "undefined",
    };
    format!("{part}{kind}")
}

/// The consumables as last fetched from the robot.
type Consumables = Arc<Mutex<Vec<ValetudoConsumable>>>;

/// Fetches the consumables; on an error the old ones stay.
async fn update(capability: &Arc<dyn ConsumableMonitoringCapability>, consumables: &Consumables) {
    if let Ok(new) = capability.get_consumables().await {
        *consumables.lock().unwrap() = new;
    }
}

pub fn build(ctx: &HandleContext) -> Option<Arc<NodeMqttHandle>> {
    let capability = ctx
        .robot
        .core()
        .capability::<dyn ConsumableMonitoringCapability>(TYPE)?;
    let consumables: Consumables = Arc::default();
    let (fetcher, cache) = (capability.clone(), consumables.clone());
    let node = capability_node(
        ctx,
        TYPE,
        "Consumables monitoring",
        Vec::new(),
        refresh_hook(move |_| {
            let (capability, consumables) = (fetcher.clone(), cache.clone());
            async move {
                update(&capability, &consumables).await;
                Ok(())
            }
        }),
    );
    let available = capability.properties()["availableConsumables"].clone();
    for consumable in available.as_array().into_iter().flatten() {
        let text = |key| consumable[key].as_str().unwrap_or_default().to_owned();
        let (type_, sub_type) = (text("type"), text("subType"));
        let percent = consumable["unit"] == "percent";
        add_consumable(
            ctx,
            &node,
            &capability,
            &consumables,
            type_,
            sub_type,
            percent,
        );
    }
    Some(node)
}

/// Adds the value property and the reset command of one consumable.
fn add_consumable(
    ctx: &HandleContext,
    node: &Arc<NodeMqttHandle>,
    capability: &Arc<dyn ConsumableMonitoringCapability>,
    consumables: &Consumables,
    type_: String,
    sub_type: String,
    percent: bool,
) {
    let topic_id = topic_id(&type_, &sub_type);
    let name = friendly_name(&type_, &sub_type);
    let component_name = format!("{}_{}", TYPE.as_str(), topic_id.replacen('-', "_", 1));
    let value_anchor = ctx
        .anchors
        .anchor(&format!("{}{topic_id}", anchor_id::CONSUMABLE_VALUE));

    let (cache, anchor) = (consumables.clone(), value_anchor.clone());
    let (wanted_type, wanted_sub_type) = (type_.clone(), sub_type.clone());
    let remaining = PropertyMqttHandle::new(PropertyOptions {
        parent_topic: node.base_topic(),
        topic_name: &topic_id,
        friendly_name: &name,
        datatype: DataType::Integer,
        format: percent.then(|| "0:100".to_owned()),
        unit: percent.then_some(unit::PERCENT),
        access: Access::Read(getter(move |controller| {
            let value = cache
                .lock()
                .unwrap()
                .iter()
                .find(|c| c.type_.as_str() == wanted_type && c.sub_type.as_str() == wanted_sub_type)
                .map(|c| c.remaining.value);
            let anchor = anchor.clone();
            async move {
                let Some(value) = value else {
                    return Ok(Json::Null.into());
                };
                // Home Assistant gets the value as it is, Homie gets seconds.
                anchor.post(&controller, json_number(value)).await;
                Ok(json_number(value * if percent { 1.0 } else { 60.0 }).into())
            }
        })),
    });
    let state = ctx.anchors.topic_reference(&format!(
        "{}{topic_id}",
        reference_id::HASS_CONSUMABLE_STATE
    ));
    let mut autoconf: Vec<(&'static str, Template)> = vec![
        ("state_topic", state.clone().into()),
        (
            "unit_of_measurement",
            if percent {
                unit::PERCENT
            } else {
                unit::MINUTES
            }
            .into(),
        ),
        ("icon", "mdi:progress-wrench".into()),
        ("entity_category", entity_category::DIAGNOSTIC.into()),
        ("state_class", state_class::MEASUREMENT.into()),
    ];
    if !percent {
        autoconf.push(("device_class", device_class::DURATION.into()));
    }
    remaining.base().attach_home_assistant_component(inline(
        ctx,
        InlineOptions {
            name: component_name.clone(),
            friendly_name: name.clone(),
            component_type: component_type::SENSOR,
            base_topic_reference: Some(state),
            autoconf,
            topics: Some(Template::object([("", value_anchor.into())])),
        },
    ));
    node.register_child(remaining);

    let (capability, cache) = (capability.clone(), consumables.clone());
    let reset = PropertyMqttHandle::new(PropertyOptions {
        parent_topic: node.base_topic(),
        topic_name: &format!("{topic_id}/reset"),
        friendly_name: "Reset the consumable",
        datatype: DataType::Enum,
        format: Some(commands::PERFORM.into()),
        unit: None,
        access: Access::Command(setter(move |_, _| {
            let (capability, cache) = (capability.clone(), cache.clone());
            let (type_, sub_type) = (type_.clone(), sub_type.clone());
            async move {
                capability
                    .reset_consumable(&type_, Some(&sub_type))
                    .await
                    .map_err(|e| e.to_string())?;
                // The value property only publishes the new figure with the
                // next refresh of the node.
                update(&capability, &cache).await;
                Ok(())
            }
        })),
    });
    reset.base().attach_home_assistant_component(inline(
        ctx,
        InlineOptions {
            name: format!("{component_name}_reset"),
            friendly_name: format!("Reset {name} Consumable"),
            component_type: component_type::BUTTON,
            base_topic_reference: None,
            autoconf: vec![
                (
                    "command_topic",
                    format!("{}/set", reset.base_topic()).into(),
                ),
                ("payload_press", commands::PERFORM.into()),
                ("icon", "mdi:restore".into()),
                ("entity_category", entity_category::DIAGNOSTIC.into()),
            ],
            topics: None,
        },
    ));
    node.register_child(reset);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mqtt::capabilities::testing::{autoconf, child, connect_anchors, set, value};
    use crate::mqtt::testing::{attributes, fixture};

    #[test]
    fn names_and_topics_follow_type_and_sub_type() {
        assert_eq!(topic_id("brush", "main"), "brush-main");
        assert_eq!(topic_id("filter", "none"), "filter");
        assert_eq!(topic_id("cleaning", "all"), "cleaning-all");
        assert_eq!(friendly_name("brush", "side_right"), "Right Brush");
        assert_eq!(friendly_name("filter", "none"), "Filter");
        assert_eq!(friendly_name("cleaning", "all"), "Cleaning");
        assert_eq!(friendly_name("mop", "dock"), "Dock Mop");
    }

    #[tokio::test]
    async fn consumables_have_a_sensor_and_a_reset_button() {
        let fx = fixture(true, &[]);
        connect_anchors(&fx.controller).await;
        let node = fx.with_context(build).unwrap();
        let properties = attributes(&*node)["$properties"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(
            properties.starts_with("brush-main,brush-main/reset,"),
            "{properties}"
        );
        assert!(
            properties.contains("mop-main,mop-main/reset"),
            "{properties}"
        );

        let brush = child(&node, "brush-main");
        assert_eq!(
            attributes(&*brush).to_string(),
            r#"{"$name":"Main Brush","$datatype":"integer","$settable":"false","$retained":"true"}"#
        );
        assert_eq!(
            autoconf(&*brush).to_string(),
            concat!(
                r#"{"state_topic":"valetudo/robot/hass/robot_sensor_ConsumableMonitoringCapability_brush_main","#,
                r#""unit_of_measurement":"min","icon":"mdi:progress-wrench","entity_category":"diagnostic","#,
                r#""state_class":"measurement","device_class":"duration","name":"Main Brush","#,
                r#""default_entity_id":"sensor.valetudo_robot_main_brush"}"#
            )
        );
        let mop = child(&node, "mop-main");
        assert_eq!(
            attributes(&*mop).to_string(),
            r#"{"$name":"Main Mop","$datatype":"integer","$settable":"false","$retained":"true","$unit":"%","$format":"0:100"}"#
        );
        assert_eq!(autoconf(&*mop)["unit_of_measurement"], "%");
        assert!(autoconf(&*mop).get("device_class").is_none());
        assert_eq!(
            autoconf(&*child(&node, "brush-main/reset")).to_string(),
            concat!(
                r#"{"command_topic":"valetudo/robot/ConsumableMonitoringCapability/brush-main/reset/set","#,
                r#""payload_press":"PERFORM","icon":"mdi:restore","entity_category":"diagnostic","#,
                r#""name":"Reset Main Brush Consumable","#,
                r#""default_entity_id":"button.valetudo_robot_reset_main_brush_consumable"}"#
            )
        );

        // Values appear once the node has fetched them: minutes go out as seconds.
        assert_eq!(value(&fx.controller, &node, "brush-main").await, None);
        node.refresh(&fx.controller).await.unwrap();
        let seconds: f64 = value(&fx.controller, &node, "brush-main")
            .await
            .unwrap()
            .parse()
            .unwrap();
        let minutes = fx
            .controller
            .session()
            .anchors
            .anchor("consumable_value_brush-main")
            .value()
            .as_f64()
            .unwrap();
        assert_eq!(seconds, (minutes * 60.0 + 0.5).floor());
        set(&fx.controller, &node, "brush-main/reset", "PERFORM").await;
        assert_eq!(
            value(&fx.controller, &node, "brush-main/reset")
                .await
                .as_deref(),
            Some("PERFORM")
        );
    }
}
