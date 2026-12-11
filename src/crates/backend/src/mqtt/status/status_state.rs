//! What the robot is doing, and what is wrong if something is.

use super::{enum_format, status_node};
use crate::mqtt::handles::{
    getter, Access, HandleContext, MqttHandle, NodeMqttHandle, PropertyMqttHandle, PropertyOptions,
};
use crate::mqtt::homeassistant::vacuum::hass_state;
use crate::mqtt::homeassistant::{
    anchor_id, component_type, entity_category, inline, reference_id, InlineOptions,
};
use crate::mqtt::homie::DataType;
use serde_json::{json, Map, Value as Json};
use std::sync::Arc;
use valetudo_types::state::{
    AttributeClass, AttributeMatcher, StateAttribute, StatusFlag, StatusValue,
};

/// Severity, subsystem and message of the robot's error; a blank "no error"
/// when it is not in the error state.
fn robot_error(status: Option<&StateAttribute>) -> Json {
    if let Some(StateAttribute::Status {
        value: StatusValue::Error,
        error,
        ..
    }) = status
    {
        // An error state without an error: the original fails here, so that
        // nothing is published.
        let Some(error) = error else {
            return Json::Null;
        };
        let mut picked = Map::new();
        for key in ["severity", "subsystem", "message"] {
            if let Some(value) = error.get(key) {
                picked.insert(key.to_owned(), value.clone());
            }
        }
        return Json::Object(picked);
    }
    json!({
        "severity": { "kind": "none", "level": "none" },
        "subsystem": "none",
        "message": ""
    })
}

fn error_description(status: Option<&StateAttribute>) -> Json {
    match status {
        None => "Unknown".into(),
        Some(StateAttribute::Status {
            value: StatusValue::Error,
            error,
            ..
        }) => match error.as_ref().and_then(|e| e.get("message")) {
            Some(message) if !message.is_null() => message.clone(),
            _ => "Unknown error".into(),
        },
        Some(_) => "No error".into(),
    }
}

pub fn build(ctx: &HandleContext) -> Arc<NodeMqttHandle> {
    let node = status_node(ctx, AttributeClass::Status, "Vacuum status");
    let matcher = AttributeMatcher::class(AttributeClass::Status);
    let read = |robot: &Arc<dyn crate::core::ValetudoRobot>, matcher: &AttributeMatcher| {
        robot.core().first_matching_attribute(matcher)
    };

    let (robot, m, anchors) = (ctx.robot.clone(), matcher.clone(), ctx.anchors.clone());
    node.register_child(PropertyMqttHandle::new(PropertyOptions {
        parent_topic: node.base_topic(),
        topic_name: "status",
        friendly_name: "Status",
        datatype: DataType::Enum,
        format: Some(enum_format(StatusValue::ALL)),
        unit: None,
        access: Access::Read(getter(move |controller| {
            let status = read(&robot, &m);
            let anchors = anchors.clone();
            async move {
                let Some(StateAttribute::Status { value, .. }) = status else {
                    return Ok(Json::Null.into());
                };
                anchors
                    .anchor(anchor_id::VACUUM_STATE)
                    .post(&controller, hass_state(value))
                    .await;
                Ok(value.as_str().into())
            }
        })),
    }));

    let (robot, m) = (ctx.robot.clone(), matcher.clone());
    let flag = PropertyMqttHandle::new(PropertyOptions {
        parent_topic: node.base_topic(),
        topic_name: "flag",
        friendly_name: "Status flag",
        datatype: DataType::Enum,
        format: Some(enum_format(StatusFlag::ALL)),
        unit: None,
        access: Access::Read(getter(move |_| {
            let flag = match read(&robot, &m) {
                Some(StateAttribute::Status { flag, .. }) => flag.as_str().into(),
                _ => Json::Null,
            };
            async move { Ok(flag.into()) }
        })),
    });
    flag.base().attach_home_assistant_component(inline(
        ctx,
        InlineOptions {
            name: "status_flag".into(),
            friendly_name: "Status Flag".into(),
            component_type: component_type::SENSOR,
            base_topic_reference: None,
            autoconf: vec![
                ("state_topic", flag.base_topic().into()),
                ("icon", "mdi:flag".into()),
                ("entity_category", entity_category::DIAGNOSTIC.into()),
            ],
            topics: None,
        },
    ));
    node.register_child(flag);

    let (robot, m) = (ctx.robot.clone(), matcher.clone());
    let description = PropertyMqttHandle::new(PropertyOptions {
        parent_topic: node.base_topic(),
        topic_name: "error_description",
        friendly_name: "Error description",
        datatype: DataType::String,
        format: None,
        unit: None,
        access: Access::Read(getter(move |_| {
            let description = error_description(read(&robot, &m).as_ref());
            async move { Ok(description.into()) }
        })),
    });
    let description_topic = ctx
        .anchors
        .topic_reference(reference_id::ERROR_STATE_DESCRIPTION);
    description_topic.post_detached(ctx.controller, description.base_topic().into());
    node.register_child(description);

    let robot = ctx.robot.clone();
    let error = PropertyMqttHandle::new(PropertyOptions {
        parent_topic: node.base_topic(),
        topic_name: "error",
        friendly_name: "Robot Error",
        datatype: DataType::String,
        format: Some("json".into()),
        unit: None,
        access: Access::Read(getter(move |_| {
            let error = robot_error(read(&robot, &matcher).as_ref());
            async move { Ok(error.into()) }
        })),
    });
    let error_topic = ctx
        .anchors
        .topic_reference(reference_id::VALETUDO_ROBOT_ERROR);
    error_topic.post_detached(ctx.controller, error.base_topic().into());
    node.register_child(error);

    node.base().attach_home_assistant_component(inline(
        ctx,
        InlineOptions {
            name: "error".into(),
            friendly_name: "Error".into(),
            component_type: component_type::SENSOR,
            base_topic_reference: None,
            autoconf: vec![
                ("state_topic", description_topic.into()),
                ("icon", "mdi:alert".into()),
                ("entity_category", entity_category::DIAGNOSTIC.into()),
                ("json_attributes_topic", error_topic.into()),
            ],
            topics: None,
        },
    ));
    node
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mqtt::capabilities::testing::{autoconf, child, connect_anchors, value};
    use crate::mqtt::testing::{attributes, fixture};

    #[tokio::test]
    async fn status_error_and_home_assistant_state() {
        let fx = fixture(true, &[]);
        connect_anchors(&fx.controller).await;
        let node = fx.with_context(build);
        assert_eq!(
            attributes(&*node).to_string(),
            r#"{"$name":"Vacuum status","$type":"Status","$properties":"status,flag,error_description,error"}"#
        );
        assert_eq!(
            attributes(&*child(&node, "status"))["$format"],
            "error,docked,idle,returning,cleaning,paused,manual_control,moving"
        );
        assert_eq!(
            attributes(&*child(&node, "flag"))["$format"],
            "none,zone,segment,spot,target,resumable,mapping"
        );
        assert_eq!(
            autoconf(&*node).to_string(),
            concat!(
                r#"{"state_topic":"valetudo/robot/StatusStateAttribute/error_description","icon":"mdi:alert","#,
                r#""entity_category":"diagnostic","json_attributes_topic":"valetudo/robot/StatusStateAttribute/error","#,
                r#""name":"Error","default_entity_id":"sensor.valetudo_robot_error"}"#
            )
        );

        let core = fx.robot.core();
        core.upsert_attribute(StateAttribute::status(
            StatusValue::Moving,
            StatusFlag::Target,
            None,
        ));
        assert_eq!(
            value(&fx.controller, &node, "status").await.as_deref(),
            Some("moving")
        );
        assert_eq!(
            fx.controller
                .session()
                .anchors
                .anchor(anchor_id::VACUUM_STATE)
                .value(),
            "cleaning"
        );
        assert_eq!(
            value(&fx.controller, &node, "flag").await.as_deref(),
            Some("target")
        );
        assert_eq!(
            value(&fx.controller, &node, "error_description")
                .await
                .as_deref(),
            Some("No error")
        );
        assert_eq!(
            value(&fx.controller, &node, "error").await.as_deref(),
            Some(r#"{"severity":{"kind":"none","level":"none"},"subsystem":"none","message":""}"#)
        );

        core.upsert_attribute(StateAttribute::status(
            StatusValue::Error,
            StatusFlag::None,
            Some(json!({
                "__class": "ValetudoRobotError",
                "metaData": {},
                "severity": { "kind": "permanent", "level": "error" },
                "subsystem": "motors",
                "message": "Wheel stuck",
                "vendorErrorCode": "12"
            })),
        ));
        assert_eq!(
            value(&fx.controller, &node, "error_description")
                .await
                .as_deref(),
            Some("Wheel stuck")
        );
        assert_eq!(
            value(&fx.controller, &node, "error").await.as_deref(),
            Some(
                r#"{"severity":{"kind":"permanent","level":"error"},"subsystem":"motors","message":"Wheel stuck"}"#
            )
        );
    }

    #[test]
    fn descriptions_without_a_status_or_a_message() {
        assert_eq!(error_description(None), "Unknown");
        let error = StateAttribute::status(StatusValue::Error, StatusFlag::None, Some(json!({})));
        assert_eq!(error_description(Some(&error)), "Unknown error");
    }
}
