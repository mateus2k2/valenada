//! Anchors: named slots for values that are only known at runtime.
//!
//! Home Assistant payloads are written as templates with anchors in them. A
//! component publishes once every anchor of its template holds a value, and
//! again whenever one of them is posted a new one. "Anchors" carry state
//! values, "topic references" carry topics (and other discovery settings).

use super::component::HassComponent;
use crate::mqtt::MqttController;
use serde_json::{Map, Value as Json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnchorType {
    Anchor,
    Reference,
}

impl AnchorType {
    fn name(self) -> &'static str {
        match self {
            Self::Anchor => "anchor",
            Self::Reference => "topic reference",
        }
    }
}

/// Ids of the state anchors.
pub mod anchor_id {
    /// Followed by the consumable's topic id.
    pub const CONSUMABLE_VALUE: &str = "consumable_value_";
    pub const CURRENT_STATISTICS_TIME: &str = "current_statistics_time";
    pub const CURRENT_STATISTICS_AREA: &str = "current_statistics_area";
    pub const TOTAL_STATISTICS_TIME: &str = "total_statistics_time";
    pub const TOTAL_STATISTICS_AREA: &str = "total_statistics_area";
    pub const TOTAL_STATISTICS_COUNT: &str = "total_statistics_count";
    pub const FAN_SPEED: &str = "fan_speed";
    pub const MAP_SEGMENTS_LEN: &str = "map_segments_len";
    pub const MAP_SEGMENTS: &str = "map_segments";
    pub const ACTIVE_VALETUDO_EVENTS_COUNT: &str = "active_valetudo_events_count";
    pub const VACUUM_STATE: &str = "vacuum_state";
    pub const WIFI_IPS: &str = "wifi_ips";
    pub const WIFI_FREQUENCY: &str = "wifi_freq";
    pub const WIFI_SIGNAL: &str = "wifi_signal";
    pub const WIFI_SSID: &str = "wifi_ssid";
}

/// Ids of the topic references.
pub mod reference_id {
    pub const AVAILABILITY: &str = "availability";
    pub const BASIC_CONTROL_COMMAND: &str = "basic_control_command";
    pub const CLEAN_SEGMENT_COMMAND: &str = "clean_segment_command";
    pub const FAN_SPEED_SET: &str = "fan_speed_set";
    /// Holds the list of presets, not a topic.
    pub const FAN_SPEED_PRESETS: &str = "fan_speed_presets";
    pub const ERROR_STATE_DESCRIPTION: &str = "error_state_description";
    pub const VALETUDO_ROBOT_ERROR: &str = "valetudo_robot_error";
    /// Followed by the consumable's topic id.
    pub const HASS_CONSUMABLE_STATE: &str = "hass_consumable_state_";
    pub const HASS_MAP_SEGMENTS_STATE: &str = "hass_map_segments_state";
    pub const HASS_ACTIVE_VALETUDO_EVENTS: &str = "hass_active_valetudo_events";
    pub const HASS_WIFI_CONFIG_ATTRS: &str = "hass_wifi_config_attrs";
}

/// Which of a component's two payloads an anchor feeds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnchorRole {
    /// The discovery payload.
    Autoconf,
    /// The state topics.
    Topics,
}

pub struct HassAnchor {
    type_: AnchorType,
    sub_type: String,
    value: Mutex<Json>,
    subscribers: Mutex<Vec<(Weak<HassComponent>, AnchorRole)>>,
}

/// Whether posting `new` over `old` counts as a change. As in JavaScript,
/// lists and objects never compare equal to another one.
fn differs(old: &Json, new: &Json) -> bool {
    matches!(new, Json::Array(_) | Json::Object(_)) || old != new
}

impl HassAnchor {
    fn new(type_: AnchorType, sub_type: &str) -> Arc<Self> {
        Arc::new(Self {
            type_,
            sub_type: sub_type.to_owned(),
            value: Mutex::new(Json::Null),
            subscribers: Mutex::new(Vec::new()),
        })
    }

    pub fn type_(&self) -> AnchorType {
        self.type_
    }

    pub fn sub_type(&self) -> &str {
        &self.sub_type
    }

    /// The posted value; `Json::Null` until there is one.
    pub fn value(&self) -> Json {
        self.value.lock().unwrap().clone()
    }

    /// Stores the value. Returns who to tell, if it changed and is not null.
    fn store(&self, value: Json) -> Vec<(Weak<HassComponent>, AnchorRole)> {
        let mut current = self.value.lock().unwrap();
        if !differs(&current, &value) {
            return Vec::new();
        }
        let notify = !value.is_null();
        *current = value;
        drop(current);
        if notify {
            self.subscribers.lock().unwrap().clone()
        } else {
            Vec::new()
        }
    }

    async fn notify(
        controller: &MqttController,
        subscribers: Vec<(Weak<HassComponent>, AnchorRole)>,
    ) {
        for (component, role) in subscribers {
            let Some(component) = component.upgrade() else {
                continue;
            };
            match role {
                AnchorRole::Autoconf => component.refresh_autoconf(controller).await,
                AnchorRole::Topics => component.refresh(controller).await,
            }
        }
    }

    /// Sets the value and, if it changed, lets the subscribed components
    /// publish again, one after the other.
    pub async fn post(&self, controller: &MqttController, value: Json) {
        let subscribers = self.store(value);
        Self::notify(controller, subscribers).await;
    }

    /// [`post`](Self::post) for callers that cannot wait: subscribers are told
    /// in a task of their own.
    pub fn post_detached(&self, controller: &MqttController, value: Json) {
        let subscribers = self.store(value);
        if !subscribers.is_empty() {
            let c = controller.clone();
            controller.spawn(async move { Self::notify(&c, subscribers).await });
        }
    }

    pub(super) fn subscribe(&self, component: &Weak<HassComponent>, role: AnchorRole) {
        let mut subscribers = self.subscribers.lock().unwrap();
        if !subscribers
            .iter()
            .any(|(c, r)| c.ptr_eq(component) && *r == role)
        {
            subscribers.push((component.clone(), role));
        }
    }

    pub(super) fn unsubscribe(&self, component: &Weak<HassComponent>, role: AnchorRole) {
        self.subscribers
            .lock()
            .unwrap()
            .retain(|(c, r)| !(c.ptr_eq(component) && *r == role));
    }
}

/// Hands out the anchors by id, creating them on first use. A controller
/// gets a new provider with every configuration, which forgets all values.
#[derive(Default)]
pub struct HassAnchorProvider {
    anchors: Mutex<HashMap<String, Arc<HassAnchor>>>,
    references: Mutex<HashMap<String, Arc<HassAnchor>>>,
}

impl HassAnchorProvider {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn anchor(&self, id: &str) -> Arc<HassAnchor> {
        self.anchors
            .lock()
            .unwrap()
            .entry(id.to_owned())
            .or_insert_with(|| HassAnchor::new(AnchorType::Anchor, id))
            .clone()
    }

    pub fn topic_reference(&self, id: &str) -> Arc<HassAnchor> {
        self.references
            .lock()
            .unwrap()
            .entry(id.to_owned())
            .or_insert_with(|| HassAnchor::new(AnchorType::Reference, id))
            .clone()
    }
}

/// A JSON object in the making: plain values, anchors, and nested objects
/// that may hold anchors themselves. Members keep their order.
#[derive(Clone)]
pub enum Template {
    Value(Json),
    Anchor(Arc<HassAnchor>),
    Object(Vec<(String, Template)>),
}

impl Template {
    pub fn object<K: Into<String>>(members: impl IntoIterator<Item = (K, Template)>) -> Self {
        Self::Object(members.into_iter().map(|(k, v)| (k.into(), v)).collect())
    }

    /// Every anchor in the template, in order, repeats included.
    pub fn anchors(&self) -> Vec<Arc<HassAnchor>> {
        let mut found = Vec::new();
        self.collect_anchors(&mut found);
        found
    }

    fn collect_anchors(&self, found: &mut Vec<Arc<HassAnchor>>) {
        match self {
            Self::Value(_) => {}
            Self::Anchor(anchor) => found.push(anchor.clone()),
            Self::Object(members) => members.iter().for_each(|(_, m)| m.collect_anchors(found)),
        }
    }

    /// The template with every anchor replaced by its value, or `None` while
    /// one of them has none. All anchors must be of `type_`.
    pub fn resolve(&self, type_: AnchorType) -> Result<Option<Json>, String> {
        Ok(match self {
            Self::Value(value) => Some(value.clone()),
            Self::Anchor(anchor) => {
                if anchor.type_() != type_ {
                    return Err(format!(
                        "Wrong anchor type! Expecting {}, found {}",
                        type_.name(),
                        anchor.type_().name()
                    ));
                }
                Some(anchor.value()).filter(|v| !v.is_null())
            }
            Self::Object(members) => {
                let mut object = Map::with_capacity(members.len());
                for (key, member) in members {
                    match member.resolve(type_)? {
                        Some(value) => object.insert(key.clone(), value),
                        None => return Ok(None),
                    };
                }
                Some(Json::Object(object))
            }
        })
    }
}

impl From<Json> for Template {
    fn from(value: Json) -> Self {
        Self::Value(value)
    }
}

impl From<&str> for Template {
    fn from(value: &str) -> Self {
        Self::Value(Json::String(value.to_owned()))
    }
}

impl From<String> for Template {
    fn from(value: String) -> Self {
        Self::Value(Json::String(value))
    }
}

impl From<bool> for Template {
    fn from(value: bool) -> Self {
        Self::Value(Json::Bool(value))
    }
}

impl From<Arc<HassAnchor>> for Template {
    fn from(anchor: Arc<HassAnchor>) -> Self {
        Self::Anchor(anchor)
    }
}

/// An object built the way JavaScript orders the keys of one: keys that look
/// like array indices first, ascending, then the rest as inserted. A repeated
/// key keeps its place and takes the later value.
pub fn js_object(members: impl IntoIterator<Item = (String, Json)>) -> Json {
    fn index(key: &str) -> Option<u32> {
        let canonical = key == "0" || (!key.starts_with('0') && !key.is_empty());
        key.parse::<u32>()
            .ok()
            .filter(|&n| canonical && n != u32::MAX && key.bytes().all(|b| b.is_ascii_digit()))
    }
    let mut indexed: Vec<(u32, String, Json)> = Vec::new();
    let mut named = Map::new();
    for (key, value) in members {
        match index(&key) {
            Some(n) => match indexed.iter_mut().find(|(i, _, _)| *i == n) {
                Some(entry) => entry.2 = value,
                None => indexed.push((n, key, value)),
            },
            None => {
                named.insert(key, value);
            }
        }
    }
    indexed.sort_by_key(|(n, _, _)| *n);
    let mut object: Map<String, Json> = indexed.into_iter().map(|(_, k, v)| (k, v)).collect();
    object.extend(named);
    Json::Object(object)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn provider_hands_out_one_anchor_per_id_and_kind() {
        let provider = HassAnchorProvider::new();
        let a = provider.anchor("x");
        assert!(Arc::ptr_eq(&a, &provider.anchor("x")));
        assert!(!Arc::ptr_eq(&a, &provider.topic_reference("x")));
        assert_eq!(a.type_(), AnchorType::Anchor);
        assert_eq!(provider.topic_reference("x").type_(), AnchorType::Reference);
        assert_eq!(a.sub_type(), "x");
        assert_eq!(a.value(), Json::Null);
    }

    #[test]
    fn storing_follows_javascript_equality() {
        assert!(!differs(&json!(1), &json!(1)));
        assert!(differs(&json!(1), &json!(2)));
        assert!(differs(&json!(null), &json!("")));
        assert!(!differs(&json!(null), &json!(null)));
        assert!(differs(&json!([]), &json!([])));
        assert!(differs(&json!({"a": 1}), &json!({"a": 1})));

        let anchor = HassAnchor::new(AnchorType::Anchor, "x");
        assert!(anchor.store(json!(5)).is_empty());
        assert_eq!(anchor.value(), json!(5));
    }

    #[test]
    fn templates_resolve_once_every_anchor_has_a_value() {
        let provider = HassAnchorProvider::new();
        let state = provider.anchor("state");
        let ips = provider.anchor("ips");
        let template = Template::object([
            ("plain", Template::from("text")),
            ("state", state.clone().into()),
            (
                "attributes",
                Template::object([("ips", ips.clone().into()), ("list", json!([1, 2]).into())]),
            ),
        ]);
        assert_eq!(template.anchors().len(), 2);
        assert_eq!(template.resolve(AnchorType::Anchor), Ok(None));
        let _ = state.store(json!(-60));
        assert_eq!(template.resolve(AnchorType::Anchor), Ok(None));
        let _ = ips.store(json!(["10.0.0.1"]));
        let resolved = template.resolve(AnchorType::Anchor).unwrap().unwrap();
        assert_eq!(
            resolved.to_string(),
            r#"{"plain":"text","state":-60,"attributes":{"ips":["10.0.0.1"],"list":[1,2]}}"#
        );
        assert_eq!(
            template.resolve(AnchorType::Reference),
            Err("Wrong anchor type! Expecting topic reference, found anchor".into())
        );
    }

    #[test]
    fn objects_order_keys_like_javascript() {
        let object = js_object([
            ("17".to_string(), json!("Kitchen")),
            ("b".to_string(), json!(1)),
            ("3".to_string(), json!("Hall")),
            ("01".to_string(), json!("not an index")),
            ("a".to_string(), json!(2)),
            ("17".to_string(), json!("Bath")),
        ]);
        assert_eq!(
            object.to_string(),
            r#"{"3":"Hall","17":"Bath","b":1,"01":"not an index","a":2}"#
        );
    }
}
