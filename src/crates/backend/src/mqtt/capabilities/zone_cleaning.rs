//! Cleans zones, given as the JSON the REST API takes.

use super::capability_node;
use crate::core::capabilities::zone_cleaning::ZoneCleaningCapability;
use crate::core::capabilities::{coordinate, truthy, CapabilityType};
use crate::mqtt::handles::{
    setter, Access, HandleContext, NodeMqttHandle, PropertyMqttHandle, PropertyOptions,
};
use crate::mqtt::homie::DataType;
use serde_json::Value as Json;
use std::sync::Arc;
use valetudo_types::core::{AreaPoints, ValetudoZone};

const TYPE: CapabilityType = CapabilityType::ZoneCleaning;

fn parse_zone(zone: &Json) -> Result<ValetudoZone, String> {
    if zone.is_null() {
        return Err("Cannot read properties of null (reading 'points')".into());
    }
    let points = zone.get("points");
    if !truthy(points) {
        return Err("Invalid Zone".into());
    }
    let corner = |name| coordinate(points.and_then(|p| p.get(name)));
    match (corner("pA"), corner("pB"), corner("pC"), corner("pD")) {
        (Some(p_a), Some(p_b), Some(p_c), Some(p_d)) => {
            Ok(ValetudoZone::new(AreaPoints { p_a, p_b, p_c, p_d }))
        }
        _ => Err("Invalid Zone points data".into()),
    }
}

/// The zones and iterations of a payload like
/// `{"zones": [{"points": {"pA": {"x": 1, "y": 2}, ...}}], "iterations": 1}`.
fn parse(payload: &str) -> Result<(Vec<ValetudoZone>, f64), String> {
    let request: Json = serde_json::from_str(payload).map_err(|e| e.to_string())?;
    let Some(zones) = request.get("zones").and_then(Json::as_array) else {
        return Err("Invalid zone cleaning payload".into());
    };
    let zones = zones.iter().map(parse_zone).collect::<Result<_, _>>()?;
    let iterations = request
        .get("iterations")
        .and_then(Json::as_f64)
        .unwrap_or(1.0);
    Ok((zones, iterations))
}

pub fn build(ctx: &HandleContext) -> Option<Arc<NodeMqttHandle>> {
    let capability = ctx
        .robot
        .core()
        .capability::<dyn ZoneCleaningCapability>(TYPE)?;
    let node = capability_node(ctx, TYPE, "Zone cleaning", Vec::new(), None);
    node.register_child(PropertyMqttHandle::new(PropertyOptions {
        parent_topic: node.base_topic(),
        topic_name: "start",
        friendly_name: "Start zoned cleaning",
        datatype: DataType::String,
        format: Some("same json as the REST interface".into()),
        unit: None,
        access: Access::Command(setter(move |_, value: Json| {
            let capability = capability.clone();
            async move {
                let (zones, iterations) = parse(value.as_str().unwrap_or_default())?;
                capability
                    .start(zones, iterations)
                    .await
                    .map_err(|e| e.to_string())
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

    const ZONE: &str = r#"{"points": {"pA": {"x": 1, "y": 2}, "pB": {"x": 3, "y": 2}, "pC": {"x": 3, "y": 4}, "pD": {"x": 1, "y": 4}}}"#;

    #[test]
    fn payload_needs_zones_with_four_corners() {
        let (zones, iterations) = parse(&format!(r#"{{"zones": [{ZONE}]}}"#)).unwrap();
        assert_eq!(zones.len(), 1);
        assert_eq!(zones[0].points.p_c.x, 3.0);
        assert_eq!(iterations, 1.0);
        let (_, iterations) = parse(&format!(r#"{{"zones": [{ZONE}], "iterations": 3}}"#)).unwrap();
        assert_eq!(iterations, 3.0);
        assert_eq!(
            parse(r#"{"zones": {}}"#).unwrap_err(),
            "Invalid zone cleaning payload"
        );
        assert_eq!(parse("null").unwrap_err(), "Invalid zone cleaning payload");
        assert_eq!(parse(r#"{"zones": [{}]}"#).unwrap_err(), "Invalid Zone");
        assert_eq!(
            parse(r#"{"zones": [{"points": {"pA": {"x": 1, "y": 2}}}]}"#).unwrap_err(),
            "Invalid Zone points data"
        );
        assert!(parse(r#"{"zones": [null]}"#).is_err());
    }

    #[tokio::test]
    async fn start_is_a_command() {
        let fx = fixture(true, &[]);
        let node = fx.with_context(build).unwrap();
        assert_eq!(
            attributes(&*child(&node, "start")).to_string(),
            r#"{"$name":"Start zoned cleaning","$datatype":"string","$settable":"true","$retained":"false","$format":"same json as the REST interface"}"#
        );
    }
}
