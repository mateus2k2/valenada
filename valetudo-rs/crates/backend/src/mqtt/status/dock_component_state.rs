//! The state of the dock's tanks, dustbag and detergent.

use super::{enum_format, status_node};
use crate::mqtt::handles::{
    getter, Access, HandleContext, MqttHandle, NodeMqttHandle, PropertyMqttHandle, PropertyOptions,
};
use crate::mqtt::homeassistant::{component_type, entity_category, inline, InlineOptions};
use crate::mqtt::homie::DataType;
use std::sync::Arc;
use valetudo_types::state::{
    AttributeClass, AttributeMatcher, DockComponentType, DockComponentValue, StateAttribute,
};

/// The name and icon a dock component is shown with.
fn presentation(component: DockComponentType) -> (&'static str, &'static str) {
    match component {
        DockComponentType::WaterTankClean => ("Freshwater", "mdi:water"),
        DockComponentType::WaterTankDirty => ("Wastewater", "mdi:water-off"),
        DockComponentType::Dustbag => ("Dustbag", "mdi:delete"),
        DockComponentType::Detergent => ("Detergent", "mdi:bottle-tonic"),
    }
}

pub fn build(ctx: &HandleContext) -> Arc<NodeMqttHandle> {
    let node = status_node(ctx, AttributeClass::DockComponent, "Dock Component state");
    for component in ctx.robot.model_details().supported_dock_components {
        let (name, icon) = presentation(component);
        let robot = ctx.robot.clone();
        let matcher = AttributeMatcher::typed(AttributeClass::DockComponent, component.as_str());
        let property = PropertyMqttHandle::new(PropertyOptions {
            parent_topic: node.base_topic(),
            topic_name: component.as_str(),
            friendly_name: name,
            datatype: DataType::Enum,
            format: Some(enum_format(DockComponentValue::ALL)),
            unit: None,
            access: Access::Read(getter(move |_| {
                let value = match robot.core().first_matching_attribute(&matcher) {
                    Some(StateAttribute::DockComponent { value, .. }) => value,
                    _ => DockComponentValue::Unknown,
                };
                async move { Ok(value.as_str().into()) }
            })),
        });
        property.base().attach_home_assistant_component(inline(
            ctx,
            InlineOptions {
                name: format!("{component}_dock_component"),
                friendly_name: format!("{name} Dock Component"),
                component_type: component_type::SENSOR,
                base_topic_reference: None,
                autoconf: vec![
                    ("state_topic", property.base_topic().into()),
                    ("icon", icon.into()),
                    ("entity_category", entity_category::DIAGNOSTIC.into()),
                ],
                topics: None,
            },
        ));
        node.register_child(property);
    }
    node
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mqtt::capabilities::testing::{autoconf, child, connect_anchors, value};
    use crate::mqtt::testing::{attributes, fixture};

    #[tokio::test]
    async fn dock_components_are_enum_sensors() {
        let fx = fixture(true, &[]);
        connect_anchors(&fx.controller).await;
        let node = fx.with_context(build);
        let supported = fx.robot.model_details().supported_dock_components;
        let names: Vec<&str> = supported.iter().map(|c| c.as_str()).collect();
        let attrs = attributes(&*node);
        assert_eq!(attrs["$name"], "Dock Component state");
        assert_eq!(attrs["$properties"], names.join(","));
        assert_eq!(presentation(DockComponentType::Dustbag).0, "Dustbag");
        let Some(first) = supported.first().copied() else {
            return;
        };
        let property = child(&node, first.as_str());
        assert_eq!(
            attributes(&*property)["$format"],
            "ok,missing,empty,full,unknown"
        );
        let payload = autoconf(&*property);
        assert_eq!(payload["icon"], presentation(first).1);
        assert_eq!(
            payload["name"],
            format!("{} Dock Component", presentation(first).0)
        );
        fx.robot
            .core()
            .upsert_attribute(StateAttribute::dock_component(
                first,
                DockComponentValue::Full,
            ));
        assert_eq!(
            value(&fx.controller, &node, first.as_str())
                .await
                .as_deref(),
            Some("full")
        );
    }
}
