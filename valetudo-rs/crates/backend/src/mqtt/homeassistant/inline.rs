//! Components described where they are used: a handle states the entity's
//! name, platform and settings, and gets a component attached to it.

use super::anchor::{HassAnchor, Template};
use super::component::HassComponent;
use crate::mqtt::handles::HandleContext;
use serde_json::Value as Json;
use std::sync::Arc;

pub struct InlineOptions {
    /// Makes the component id unique among the device's entities.
    pub name: String,
    pub friendly_name: String,
    pub component_type: &'static str,
    /// A topic reference that is told the component's base topic.
    pub base_topic_reference: Option<Arc<HassAnchor>>,
    /// The entity's discovery settings.
    pub autoconf: Vec<(&'static str, Template)>,
    pub topics: Option<Template>,
}

/// The entity id Home Assistant should give the entity.
fn default_entity_id(component_type: &str, object_id: &str, friendly_name: &str) -> String {
    format!(
        "{component_type}.{object_id}_{}",
        friendly_name.to_lowercase().replace(' ', "_")
    )
}

pub fn inline(ctx: &HandleContext, options: InlineOptions) -> Arc<HassComponent> {
    let component_id = format!(
        "{}_{}_{}",
        ctx.hass.identifier, options.component_type, options.name
    );
    if let Some(reference) = &options.base_topic_reference {
        reference.post_detached(
            ctx.controller,
            Json::String(HassComponent::base_topic_for(ctx.hass, &component_id)),
        );
    }
    let mut autoconf: Vec<(String, Template)> = options
        .autoconf
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect();
    autoconf.push(("name".into(), options.friendly_name.clone().into()));
    autoconf.push((
        "default_entity_id".into(),
        default_entity_id(
            options.component_type,
            &ctx.hass.object_id,
            &options.friendly_name,
        )
        .into(),
    ));
    HassComponent::new(
        ctx.hass,
        options.component_type,
        component_id,
        autoconf,
        options.topics,
        Vec::new(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mqtt::homeassistant::{component_type, reference_id};
    use crate::mqtt::testing::fixture;
    use crate::tools;
    use serde_json::json;

    #[test]
    fn entity_ids_are_lower_case_with_underscores() {
        assert_eq!(
            default_entity_id("sensor", "valetudo_robot", "Main Brush"),
            "sensor.valetudo_robot_main_brush"
        );
    }

    #[tokio::test]
    async fn discovery_payload_waits_for_its_references() {
        let fx = fixture(true, &[]);
        let state = fx
            .controller
            .session()
            .anchors
            .topic_reference("test_state");
        let component = fx.with_context(|ctx| {
            inline(
                ctx,
                InlineOptions {
                    name: "Thing".into(),
                    friendly_name: "Some Thing".into(),
                    component_type: component_type::SENSOR,
                    base_topic_reference: Some(state.clone()),
                    autoconf: vec![
                        ("state_topic", state.clone().into()),
                        ("icon", "mdi:bell".into()),
                    ],
                    topics: None,
                },
            )
        });
        assert_eq!(
            component.autoconf_topic(),
            "homeassistant/sensor/robot/robot_sensor_Thing/config"
        );
        assert_eq!(
            component.base_topic(),
            "valetudo/robot/hass/robot_sensor_Thing"
        );
        assert_eq!(state.value(), json!(component.base_topic()));
        // The availability topic is only known once the broker is reached.
        assert_eq!(component.resolved_autoconf(), Ok(None));
        fx.controller
            .session()
            .anchors
            .topic_reference(reference_id::AVAILABILITY)
            .post(&fx.controller, json!("valetudo/robot/$state"))
            .await;
        let payload = component.resolved_autoconf().unwrap().unwrap();
        assert_eq!(
            payload.to_string(),
            format!(
                concat!(
                    r#"{{"state_topic":"valetudo/robot/hass/robot_sensor_Thing","icon":"mdi:bell","#,
                    r#""name":"Some Thing","default_entity_id":"sensor.valetudo_robot_some_thing","#,
                    r#""unique_id":"robot_sensor_Thing","availability_topic":"valetudo/robot/$state","#,
                    r#""payload_available":"ready","payload_not_available":"lost","#,
                    r#""device":{{"manufacturer":"Valetudo","model":"Valetudo MockValetudoRobot","#,
                    r#""name":"Valetudo MockValetudoRobot {id}","identifiers":["robot"],"#,
                    r#""sw_version":"{version}","configuration_url":"http://{host}"}}}}"#
                ),
                id = tools::human_readable_system_id(),
                version = tools::valetudo_version(),
                host = tools::zeroconf_hostname()
            )
        );
    }
}
