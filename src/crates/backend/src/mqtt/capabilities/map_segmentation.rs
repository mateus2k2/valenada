//! Cleans segments, given as the JSON the REST API takes.

use super::capability_node;
use crate::core::capabilities::map_segmentation::{
    MapSegmentationCapability, SegmentActionOptions,
};
use crate::core::capabilities::CapabilityType;
use crate::mqtt::handles::{
    setter, Access, HandleContext, NodeMqttHandle, PropertyMqttHandle, PropertyOptions,
};
use crate::mqtt::homeassistant::reference_id;
use crate::mqtt::homie::DataType;
use serde_json::Value as Json;
use std::sync::Arc;

const TYPE: CapabilityType = CapabilityType::MapSegmentation;

/// A segment id as the request gave it, printed the way JavaScript would.
fn id_text(id: &Json) -> String {
    match id {
        Json::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// The segment ids and options of a payload like
/// `{"segment_ids": ["17"], "iterations": 2, "customOrder": true}`.
fn parse(payload: &str) -> Result<(Vec<String>, SegmentActionOptions), String> {
    let request: Json = serde_json::from_str(payload).map_err(|e| e.to_string())?;
    if request.is_null() {
        return Err("Cannot read properties of null (reading 'segment_ids')".into());
    }
    let ids = match request.get("segment_ids").and_then(Json::as_array) {
        Some(ids) if !ids.is_empty() => ids.iter().map(id_text).collect(),
        _ => return Err("Missing or empty segment_ids Array in payload".into()),
    };
    let options = SegmentActionOptions {
        iterations: request
            .get("iterations")
            .filter(|i| i.is_number())
            .and_then(Json::as_f64),
        custom_order: request.get("customOrder") == Some(&Json::Bool(true)),
        // Per-segment config is a Valenada-timer-only feature; MQTT segment
        // cleaning uses the robot's current room configs.
        segment_configs: None,
    };
    Ok((ids, options))
}

pub fn build(ctx: &HandleContext) -> Option<Arc<NodeMqttHandle>> {
    let capability = ctx
        .robot
        .core()
        .capability::<dyn MapSegmentationCapability>(TYPE)?;
    let node = capability_node(ctx, TYPE, "Segment cleaning", Vec::new(), None);
    let clean = PropertyMqttHandle::new(PropertyOptions {
        parent_topic: node.base_topic(),
        topic_name: "clean",
        friendly_name: "Clean segments",
        datatype: DataType::String,
        format: Some("same json as the REST interface".into()),
        unit: None,
        access: Access::Command(setter(move |_, value: Json| {
            let capability = capability.clone();
            async move {
                let (ids, options) = parse(value.as_str().unwrap_or_default())?;
                let known = capability.get_segments().await.map_err(|e| e.to_string())?;
                let mut segments = Vec::with_capacity(ids.len());
                for id in ids {
                    let segment = known.iter().find(|s| s.id == id).ok_or_else(|| {
                        format!("Segment ID does not exist, or map was not loaded: {id}")
                    })?;
                    segments.push(segment.clone());
                }
                capability
                    .execute_segment_action(segments, options)
                    .await
                    .map_err(|e| e.to_string())
            }
        })),
    });
    ctx.anchors
        .topic_reference(reference_id::CLEAN_SEGMENT_COMMAND)
        .post_detached(ctx.controller, format!("{}/set", clean.base_topic()).into());
    node.register_child(clean);
    Some(node)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mqtt::capabilities::testing::child;
    use crate::mqtt::testing::{attributes, fixture};

    #[test]
    fn payload_needs_a_list_of_segment_ids() {
        let (ids, options) =
            parse(r#"{"segment_ids": ["17", 3], "iterations": 2, "customOrder": true}"#).unwrap();
        assert_eq!(ids, ["17", "3"]);
        assert_eq!(options.iterations, Some(2.0));
        assert!(options.custom_order);
        let (_, options) =
            parse(r#"{"segment_ids": ["1"], "iterations": "2", "customOrder": 1}"#).unwrap();
        assert_eq!(options, SegmentActionOptions::default());
        for invalid in [r#"{"segment_ids": []}"#, r#"{"segment_ids": "17"}"#, "{}"] {
            assert_eq!(
                parse(invalid).unwrap_err(),
                "Missing or empty segment_ids Array in payload"
            );
        }
        assert!(parse("null").is_err());
        assert!(parse("{").is_err());
    }

    #[tokio::test]
    async fn unknown_segments_are_refused() {
        let fx = fixture(true, &[]);
        let node = fx.with_context(build).unwrap();
        assert_eq!(
            attributes(&*child(&node, "clean")).to_string(),
            r#"{"$name":"Clean segments","$datatype":"string","$settable":"true","$retained":"false","$format":"same json as the REST interface"}"#
        );
        let handler = child(&node, "clean").interesting_topics().remove(0).1;
        // The handler logs the error; the command's value stays unset.
        handler(fx.controller.clone(), r#"{"segment_ids": ["999"]}"#.into())
            .await
            .unwrap();
        assert_eq!(child(&node, "clean").get_homie(&fx.controller).await, None);
    }
}
