//! The `MapData` node: the map as deflated JSON, the same inside a PNG for
//! Home Assistant's camera entity, and the segment names.

use super::node::{NodeMqttHandle, NodeOptions};
use super::property::{getter, Access, PropertyMqttHandle, PropertyOptions};
use super::{HandleContext, MqttHandle};
use crate::mqtt::homeassistant::anchor::js_object;
use crate::mqtt::homeassistant::{
    anchor_id, component_type, inline, reference_id, InlineOptions, Template,
};
use crate::mqtt::homie::{DataType, HomieValue};
use serde_json::Value as Json;
use std::sync::Arc;
use valetudo_types::map::ValetudoMap;

/// A picture that tells Home Assistant users to install the map card.
const PNG_WRAPPER: &[u8] = include_bytes!("../../../res/valetudo_home_assistant_mqtt_wrapper.png");
/// The IEND chunk closing every PNG: length, type, no data, checksum.
const PNG_END_CHUNK_LENGTH: usize = 12;
const TEXT_CHUNK_TYPE: &[u8] = b"zTXt";
/// Keyword, its terminator, and the compression method (0, deflate).
const TEXT_CHUNK_METADATA: &[u8] = b"ValetudoMap\0\0";

/// The map as zlib-deflated JSON.
fn deflate_map(map: &ValetudoMap) -> Result<Vec<u8>, String> {
    let json = serde_json::to_vec(map).map_err(|e| e.to_string())?;
    Ok(miniz_oxide::deflate::compress_to_vec_zlib(&json, 6))
}

/// Puts deflated data into the wrapper image as a compressed text chunk in
/// front of the end chunk.
fn wrap_in_png(deflated: &[u8]) -> Vec<u8> {
    let (image, end_chunk) = PNG_WRAPPER.split_at(PNG_WRAPPER.len() - PNG_END_CHUNK_LENGTH);
    let data_length = (TEXT_CHUNK_METADATA.len() + deflated.len()) as u32;
    let mut checksum = crc32fast::Hasher::new();
    checksum.update(TEXT_CHUNK_TYPE);
    checksum.update(TEXT_CHUNK_METADATA);
    checksum.update(deflated);
    let mut payload = Vec::with_capacity(PNG_WRAPPER.len() + 12 + data_length as usize);
    payload.extend_from_slice(image);
    payload.extend_from_slice(&data_length.to_be_bytes());
    payload.extend_from_slice(TEXT_CHUNK_TYPE);
    payload.extend_from_slice(TEXT_CHUNK_METADATA);
    payload.extend_from_slice(deflated);
    payload.extend_from_slice(&checksum.finalize().to_be_bytes());
    payload.extend_from_slice(end_chunk);
    payload
}

/// Segment ids mapped to their names (or ids, where there is no name).
fn segment_names(map: &ValetudoMap) -> Json {
    js_object(map.segments().into_iter().map(|segment| {
        let name = segment.name.unwrap_or_else(|| segment.id.clone());
        (segment.id, Json::String(name))
    }))
}

fn map_data_getter(ctx: &HandleContext, wrap: bool) -> Access {
    let robot = ctx.robot.clone();
    Access::Read(getter(move |controller| {
        let robot = robot.clone();
        async move {
            if !controller.is_initialized() {
                return Ok(Json::Null.into());
            }
            let deflated = deflate_map(&robot.core().map())?;
            Ok(HomieValue::Bytes(if wrap {
                wrap_in_png(&deflated)
            } else {
                deflated
            }))
        }
    }))
}

pub fn build(ctx: &HandleContext) -> Arc<NodeMqttHandle> {
    let node = NodeMqttHandle::new(NodeOptions {
        parent_topic: ctx.parent_topic,
        topic_name: "MapData",
        friendly_name: "Map data",
        type_: "Map",
        status_attributes: Vec::new(),
        before_refresh: None,
    });
    let ctx = ctx.below(node.base_topic());

    node.register_child(PropertyMqttHandle::new(PropertyOptions {
        parent_topic: ctx.parent_topic,
        topic_name: "map-data",
        friendly_name: "Raw map data",
        datatype: DataType::String,
        format: Some("json, but deflated".into()),
        unit: None,
        access: map_data_getter(&ctx, false),
    }));

    let (robot, anchors) = (ctx.robot.clone(), ctx.anchors.clone());
    let segments = PropertyMqttHandle::new(PropertyOptions {
        parent_topic: ctx.parent_topic,
        topic_name: "segments",
        friendly_name: "Map segments",
        datatype: DataType::String,
        format: Some("json".into()),
        unit: None,
        access: Access::Read(getter(move |controller| {
            let (robot, anchors) = (robot.clone(), anchors.clone());
            async move {
                if !controller.is_initialized() {
                    return Ok(Json::Object(Default::default()).into());
                }
                let names = segment_names(&robot.core().map());
                let count = names.as_object().map_or(0, |n| n.len());
                anchors
                    .anchor(anchor_id::MAP_SEGMENTS_LEN)
                    .post(&controller, count.into())
                    .await;
                anchors
                    .anchor(anchor_id::MAP_SEGMENTS)
                    .post(&controller, names.clone())
                    .await;
                Ok(names.into())
            }
        })),
    });
    let state = ctx
        .anchors
        .topic_reference(reference_id::HASS_MAP_SEGMENTS_STATE);
    segments.base().attach_home_assistant_component(inline(
        &ctx,
        InlineOptions {
            name: "MapSegments".into(),
            friendly_name: "Map segments".into(),
            component_type: component_type::SENSOR,
            base_topic_reference: Some(state.clone()),
            autoconf: vec![
                ("state_topic", state.into()),
                ("icon", "mdi:vector-selection".into()),
                ("json_attributes_topic", segments.base_topic().into()),
                ("json_attributes_template", "{{ value }}".into()),
            ],
            topics: Some(Template::object([(
                "",
                ctx.anchors.anchor(anchor_id::MAP_SEGMENTS_LEN).into(),
            )])),
        },
    ));
    node.register_child(segments);

    let for_hass = PropertyMqttHandle::new(PropertyOptions {
        parent_topic: ctx.parent_topic,
        topic_name: "map-data-hass",
        friendly_name: "Raw map data for Home Assistant",
        datatype: DataType::String,
        format: None,
        unit: None,
        access: map_data_getter(&ctx, true),
    });
    for_hass.base().attach_home_assistant_component(inline(
        &ctx,
        InlineOptions {
            name: "MapData".into(),
            friendly_name: "Map data".into(),
            component_type: component_type::CAMERA,
            base_topic_reference: None,
            autoconf: vec![("topic", for_hass.base_topic().into())],
            topics: None,
        },
    ));
    node.register_child(for_hass);
    node
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::default_map;
    use crate::mqtt::testing::{attributes, fixture};

    #[test]
    fn map_round_trips_through_deflate() {
        let map = default_map();
        let deflated = deflate_map(&map).unwrap();
        // zlib header: deflate with a 32K window.
        assert_eq!(deflated[0], 0x78);
        let inflated = miniz_oxide::inflate::decompress_to_vec_zlib(&deflated).unwrap();
        assert_eq!(inflated, serde_json::to_vec(&map).unwrap());
    }

    #[test]
    fn png_wrapper_carries_the_map_in_a_text_chunk() {
        let deflated = b"not really deflated";
        let png = wrap_in_png(deflated);
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
        let chunk = PNG_WRAPPER.len() - PNG_END_CHUNK_LENGTH;
        let length = u32::from_be_bytes(png[chunk..chunk + 4].try_into().unwrap()) as usize;
        assert_eq!(length, 13 + deflated.len());
        let data = &png[chunk + 4..chunk + 8 + length];
        assert_eq!(&data[..17], b"zTXtValetudoMap\0\0");
        assert_eq!(&data[17..], deflated);
        let crc = u32::from_be_bytes(
            png[chunk + 8 + length..chunk + 12 + length]
                .try_into()
                .unwrap(),
        );
        assert_eq!(crc, crc32fast::hash(data));
        assert_eq!(png.len(), PNG_WRAPPER.len() + 12 + length);
    }

    #[test]
    fn segments_are_named_and_ordered_by_id() {
        let mut map = default_map();
        assert_eq!(segment_names(&map).to_string(), "{}");
        let segment = |id: &str, name: Option<&str>| {
            let mut layer = map.layers[0].clone();
            layer.type_ = valetudo_types::map::LayerType::Segment;
            layer.meta_data.insert("segmentId".into(), id.into());
            if let Some(name) = name {
                layer.meta_data.insert("name".into(), name.into());
            }
            layer
        };
        let segments = vec![segment("17", Some("Kitchen")), segment("3", None)];
        map.layers.extend(segments);
        assert_eq!(
            segment_names(&map).to_string(),
            r#"{"3":"3","17":"Kitchen"}"#
        );
    }

    #[tokio::test]
    async fn node_lists_its_properties() {
        let fx = fixture(true, &[]);
        let node = fx.with_context(build);
        assert_eq!(
            attributes(&*node).to_string(),
            r#"{"$name":"Map data","$type":"Map","$properties":"map-data,segments,map-data-hass"}"#
        );
        let children = node.base().children();
        assert_eq!(
            attributes(&*children[0]).to_string(),
            r#"{"$name":"Raw map data","$datatype":"string","$settable":"false","$retained":"true","$format":"json, but deflated"}"#
        );
        assert_eq!(
            children[2].base().base_topic,
            "valetudo/robot/MapData/map-data-hass"
        );
        // Nothing is published before the controller is ready.
        assert_eq!(children[0].get_homie(&fx.controller).await, None);
        assert_eq!(
            children[1].get_homie(&fx.controller).await,
            Some(crate::mqtt::homie::Payload::Text("{}".into()))
        );
    }
}
