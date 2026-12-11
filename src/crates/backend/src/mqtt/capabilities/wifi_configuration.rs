//! The Wi-Fi connection: network name, addresses, band and signal strength.

use super::capability_node;
use crate::core::capabilities::wifi_configuration::WifiConfigurationCapability;
use crate::core::capabilities::CapabilityType;
use crate::mqtt::common::unit;
use crate::mqtt::handles::node::refresh_hook;
use crate::mqtt::handles::{
    getter, Access, HandleContext, MqttHandle, NodeMqttHandle, PropertyMqttHandle, PropertyOptions,
};
use crate::mqtt::homeassistant::{
    anchor_id, component_type, device_class, entity_category, inline, reference_id, state_class,
    HassAnchor, InlineOptions, Template,
};
use crate::mqtt::homie::DataType;
use serde_json::{json, Value as Json};
use std::sync::Arc;

const TYPE: CapabilityType = CapabilityType::WifiConfiguration;

/// The addresses as one comma separated string.
fn joined(ips: &Json) -> Json {
    match ips.as_array() {
        Some(ips) => Json::String(
            ips.iter()
                .map(|ip| match ip {
                    Json::String(ip) => ip.clone(),
                    other => other.to_string(),
                })
                .collect::<Vec<_>>()
                .join(","),
        ),
        None => Json::Null,
    }
}

/// A property that publishes what an anchor holds.
fn anchor_property(
    node: &NodeMqttHandle,
    topic_name: &str,
    friendly_name: &str,
    datatype: DataType,
    unit: Option<&'static str>,
    anchor: Arc<HassAnchor>,
    convert: fn(&Json) -> Json,
) {
    node.register_child(PropertyMqttHandle::new(PropertyOptions {
        parent_topic: node.base_topic(),
        topic_name,
        friendly_name,
        datatype,
        format: None,
        unit,
        access: Access::Read(getter(move |_| {
            let anchor = anchor.clone();
            async move { Ok(convert(&anchor.value()).into()) }
        })),
    }));
}

pub fn build(ctx: &HandleContext) -> Option<Arc<NodeMqttHandle>> {
    let capability = ctx
        .robot
        .core()
        .capability::<dyn WifiConfigurationCapability>(TYPE)?;
    let ssid = ctx.anchors.anchor(anchor_id::WIFI_SSID);
    let ips = ctx.anchors.anchor(anchor_id::WIFI_IPS);
    let frequency = ctx.anchors.anchor(anchor_id::WIFI_FREQUENCY);
    let signal = ctx.anchors.anchor(anchor_id::WIFI_SIGNAL);

    let targets = [
        ("ssid", ssid.clone(), json!("")),
        ("ips", ips.clone(), json!([])),
        ("frequency", frequency.clone(), json!("")),
        ("signal", signal.clone(), json!(0)),
    ];
    let node = capability_node(
        ctx,
        TYPE,
        "Wi-Fi configuration",
        Vec::new(),
        refresh_hook(move |controller| {
            let (capability, targets) = (capability.clone(), targets.clone());
            async move {
                let status = capability
                    .get_wifi_status()
                    .await
                    .map_err(|e| e.to_string())?;
                for (key, anchor, fallback) in targets {
                    let value = match status.details.get(key) {
                        Some(value) if !value.is_null() => value.clone(),
                        _ => fallback,
                    };
                    anchor.post(&controller, value).await;
                }
                Ok(())
            }
        }),
    );
    let same = |value: &Json| value.clone();
    anchor_property(
        &node,
        "ssid",
        "Wireless network",
        DataType::String,
        None,
        ssid.clone(),
        same,
    );
    anchor_property(
        &node,
        "ips",
        "IP addresses",
        DataType::String,
        None,
        ips.clone(),
        joined,
    );
    anchor_property(
        &node,
        "frequency",
        "Frequency",
        DataType::String,
        None,
        frequency.clone(),
        same,
    );
    anchor_property(
        &node,
        "signal",
        "Signal",
        DataType::Integer,
        Some(unit::DECIBEL_MILLIWATT),
        signal.clone(),
        same,
    );

    let attrs = ctx
        .anchors
        .topic_reference(reference_id::HASS_WIFI_CONFIG_ATTRS);
    node.base().attach_home_assistant_component(inline(
        ctx,
        InlineOptions {
            name: TYPE.as_str().into(),
            friendly_name: "Wi-Fi configuration".into(),
            component_type: component_type::SENSOR,
            base_topic_reference: Some(attrs.clone()),
            autoconf: vec![
                ("state_topic", attrs.clone().into()),
                ("value_template", "{{ value_json.state }}".into()),
                ("unit_of_measurement", unit::DECIBEL_MILLIWATT.into()),
                ("icon", "mdi:wifi".into()),
                ("json_attributes_topic", attrs.into()),
                (
                    "json_attributes_template",
                    "{{ value_json.attributes | to_json }}".into(),
                ),
                ("entity_category", entity_category::DIAGNOSTIC.into()),
                ("device_class", device_class::SIGNAL_STRENGTH.into()),
                ("state_class", state_class::MEASUREMENT.into()),
            ],
            topics: Some(Template::object([(
                "",
                Template::object([
                    ("state", signal.clone().into()),
                    (
                        "attributes",
                        Template::object([
                            ("ssid", Template::from(ssid)),
                            ("ips", ips.into()),
                            ("frequency", frequency.into()),
                            ("signal", signal.into()),
                        ]),
                    ),
                ]),
            )])),
        },
    ));
    Some(node)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mqtt::capabilities::testing::{autoconf, connect_anchors, value};
    use crate::mqtt::testing::{attributes, fixture};

    #[test]
    fn addresses_are_joined_with_commas() {
        assert_eq!(joined(&json!(["10.0.0.2", "fe80::1"])), "10.0.0.2,fe80::1");
        assert_eq!(joined(&json!([])), "");
        assert_eq!(joined(&json!(null)), Json::Null);
    }

    #[tokio::test]
    async fn status_is_published_per_property_and_as_one_sensor() {
        let fx = fixture(true, &[]);
        connect_anchors(&fx.controller).await;
        let node = fx.with_context(build).unwrap();
        assert_eq!(
            attributes(&*node).to_string(),
            r#"{"$name":"Wi-Fi configuration","$type":"Capability","$properties":"ssid,ips,frequency,signal"}"#
        );
        assert_eq!(
            autoconf(&*node).to_string(),
            concat!(
                r#"{"state_topic":"valetudo/robot/hass/robot_sensor_WifiConfigurationCapability","#,
                r#""value_template":"{{ value_json.state }}","unit_of_measurement":"dBm","icon":"mdi:wifi","#,
                r#""json_attributes_topic":"valetudo/robot/hass/robot_sensor_WifiConfigurationCapability","#,
                r#""json_attributes_template":"{{ value_json.attributes | to_json }}","entity_category":"diagnostic","#,
                r#""device_class":"signal_strength","state_class":"measurement","name":"Wi-Fi configuration","#,
                r#""default_entity_id":"sensor.valetudo_robot_wi-fi_configuration"}"#
            )
        );
        assert_eq!(value(&fx.controller, &node, "ssid").await, None);
        node.refresh(&fx.controller).await.unwrap();
        let anchors = fx.controller.session().anchors.clone();
        let ssid = anchors.anchor(anchor_id::WIFI_SSID).value();
        assert_eq!(
            value(&fx.controller, &node, "ssid").await,
            ssid.as_str().map(str::to_owned)
        );
        let signal = value(&fx.controller, &node, "signal").await.unwrap();
        assert!(signal.parse::<i64>().is_ok(), "{signal}");
        assert!(anchors.anchor(anchor_id::WIFI_IPS).value().is_array());
    }
}
