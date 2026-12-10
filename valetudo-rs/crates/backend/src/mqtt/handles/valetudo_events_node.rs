//! The `ValetudoEvents` node: the events waiting for the user, and a command
//! to answer them.

use super::node::{NodeMqttHandle, NodeOptions};
use super::property::{getter, setter, Access, PropertyMqttHandle, PropertyOptions};
use super::{HandleContext, MqttHandle};
use crate::events::ValetudoEventStore;
use crate::log_warn;
use crate::mqtt::homeassistant::anchor::js_object;
use crate::mqtt::homeassistant::{
    anchor_id, component_type, inline, reference_id, InlineOptions, Template,
};
use crate::mqtt::homie::DataType;
use serde_json::Value as Json;
use std::sync::Arc;

/// The unprocessed events by id, newest first.
fn active_events(store: &ValetudoEventStore) -> Json {
    js_object(
        store
            .get_all()
            .into_iter()
            .filter(|event| !event.processed)
            .map(|event| {
                let serialized = serde_json::to_value(&event).unwrap_or(Json::Null);
                (event.id, serialized)
            }),
    )
}

/// Whether a member is truthy the way the original checks the payload.
fn present(value: Option<&Json>) -> bool {
    crate::core::capabilities::truthy(value)
}

/// Answers an event as `{"id": ..., "interaction": ...}` asks. A payload
/// that makes no sense is logged and dropped.
async fn interact(store: &ValetudoEventStore, payload: &str) {
    let payload: Json = serde_json::from_str(payload).unwrap_or(Json::Null);
    let (id, interaction) = (payload.get("id"), payload.get("interaction"));
    if !present(id) || !present(interaction) {
        log_warn!("Received invalid valetudo_events/interact/set payload.");
        return;
    }
    let event = id.and_then(Json::as_str).and_then(|id| store.get_by_id(id));
    let Some(event) = event else {
        log_warn!("Received valetudo_events/interact/set payload with invalid ID.");
        return;
    };
    // Anything but a string is an interaction no event knows.
    let interaction = interaction.and_then(Json::as_str).unwrap_or_default();
    if let Err(e) = store.interact(&event, interaction).await {
        log_warn!("Error while interacting with ValetudoEvent {e}");
    }
}

pub fn build(ctx: &HandleContext, event_store: &Arc<ValetudoEventStore>) -> Arc<NodeMqttHandle> {
    let node = NodeMqttHandle::new(NodeOptions {
        parent_topic: ctx.parent_topic,
        topic_name: "ValetudoEvents",
        friendly_name: "Valetudo Events",
        type_: "Events",
        status_attributes: Vec::new(),
        before_refresh: None,
    });
    let ctx = ctx.below(node.base_topic());

    let (store, anchors) = (event_store.clone(), ctx.anchors.clone());
    let events = PropertyMqttHandle::new(PropertyOptions {
        parent_topic: ctx.parent_topic,
        topic_name: "valetudo_events",
        friendly_name: "Events",
        datatype: DataType::String,
        format: Some("json".into()),
        unit: None,
        access: Access::Read(getter(move |controller| {
            let (store, anchors) = (store.clone(), anchors.clone());
            async move {
                let active = active_events(&store);
                let count = active.as_object().map_or(0, |a| a.len());
                anchors
                    .anchor(anchor_id::ACTIVE_VALETUDO_EVENTS_COUNT)
                    .post(&controller, count.into())
                    .await;
                Ok(active.into())
            }
        })),
    });
    let state = ctx
        .anchors
        .topic_reference(reference_id::HASS_ACTIVE_VALETUDO_EVENTS);
    events.base().attach_home_assistant_component(inline(
        &ctx,
        InlineOptions {
            name: "ValetudoEvents".into(),
            friendly_name: "Events".into(),
            component_type: component_type::SENSOR,
            base_topic_reference: Some(state.clone()),
            autoconf: vec![
                ("state_topic", state.into()),
                ("icon", "mdi:bell".into()),
                ("json_attributes_topic", events.base_topic().into()),
                ("json_attributes_template", "{{ value }}".into()),
            ],
            topics: Some(Template::object([(
                "",
                ctx.anchors
                    .anchor(anchor_id::ACTIVE_VALETUDO_EVENTS_COUNT)
                    .into(),
            )])),
        },
    ));
    node.register_child(events);

    let store = event_store.clone();
    node.register_child(PropertyMqttHandle::new(PropertyOptions {
        parent_topic: ctx.parent_topic,
        topic_name: "valetudo_events/interact",
        friendly_name: "Interact with Events",
        datatype: DataType::String,
        format: Some("json".into()),
        unit: None,
        access: Access::Command(setter(move |_, value| {
            let store = store.clone();
            async move {
                interact(&store, value.as_str().unwrap_or_default()).await;
                Ok(())
            }
        })),
    }));
    node
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event_handlers::RobotEventHandler;
    use crate::events::{class, ValetudoEvent};
    use crate::mqtt::homie::Payload;
    use crate::mqtt::testing::{attributes, fixture};

    #[tokio::test]
    async fn lists_active_events_and_answers_them() {
        let fx = fixture(true, &[]);
        fx.event_store
            .set_event_handler(RobotEventHandler::new(fx.robot.core().clone()));
        let node = fx.with_context(|ctx| build(ctx, &fx.event_store));
        assert_eq!(
            attributes(&*node).to_string(),
            r#"{"$name":"Valetudo Events","$type":"Events","$properties":"valetudo_events,valetudo_events/interact"}"#
        );
        fx.event_store
            .raise(ValetudoEvent::with_id(class::DUST_BIN_FULL, "a"));
        fx.event_store
            .raise(ValetudoEvent::with_id(class::ERROR_STATE, "b"));
        fx.event_store.set_processed("a").unwrap();

        let children = node.base().children();
        let Some(Payload::Text(text)) = children[0].get_homie(&fx.controller).await else {
            panic!("no payload");
        };
        let events: Json = serde_json::from_str(&text).unwrap();
        let count = events.as_object().unwrap().len();
        assert!(events.get("a").is_none());
        assert_eq!(events["b"]["__class"], "ErrorStateValetudoEvent");
        assert!(text.starts_with(
            r#"{"b":{"__class":"ErrorStateValetudoEvent","metaData":{},"id":"b","timestamp":""#
        ));
        assert_eq!(
            fx.controller
                .session()
                .anchors
                .anchor(anchor_id::ACTIVE_VALETUDO_EVENTS_COUNT)
                .value(),
            Json::from(count)
        );

        interact(&fx.event_store, "not json").await;
        interact(&fx.event_store, r#"{"id": "b"}"#).await;
        interact(&fx.event_store, r#"{"id": "nope", "interaction": "ok"}"#).await;
        assert!(!fx.event_store.get_by_id("b").unwrap().processed);
        interact(&fx.event_store, r#"{"id": "b", "interaction": "ok"}"#).await;
        assert!(fx.event_store.get_by_id("b").unwrap().processed);
    }
}
