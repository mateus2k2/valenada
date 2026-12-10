//! Valetudo events (notifications shown in the UI) and their store.

use crate::logger;
use indexmap::IndexMap;
use serde::Serialize;
use serde_json::{Map, Value as Json};
use std::sync::{Arc, Mutex, RwLock};

/// An event. `fields` holds the class-specific members (`message`, `type`,
/// `subType`, ...), serialized after the common ones.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ValetudoEvent {
    #[serde(rename = "__class")]
    pub class: &'static str,
    #[serde(rename = "metaData")]
    pub meta_data: Map<String, Json>,
    pub id: String,
    pub timestamp: String,
    pub processed: bool,
    #[serde(flatten)]
    pub fields: Map<String, Json>,
}

pub mod class {
    pub const CONSUMABLE_DEPLETED: &str = "ConsumableDepletedValetudoEvent";
    pub const DUST_BIN_FULL: &str = "DustBinFullValetudoEvent";
    pub const ERROR_STATE: &str = "ErrorStateValetudoEvent";
    pub const MISSING_RESOURCE: &str = "MissingResourceValetudoEvent";
    pub const MOP_ATTACHMENT_REMINDER: &str = "MopAttachmentReminderValetudoEvent";
    pub const PENDING_MAP_CHANGE: &str = "PendingMapChangeValetudoEvent";
    pub const RUNTIME_ERROR: &str = "ValetudoRuntimeErrorValetudoEvent";
    pub const VALETUDO_UPDATED: &str = "ValetudoUpdatedValetudoEvent";

    /// Classes that are dismissed with the `ok` interaction.
    pub const DISMISSIBLE: &[&str] = &[
        DUST_BIN_FULL,
        ERROR_STATE,
        MISSING_RESOURCE,
        MOP_ATTACHMENT_REMINDER,
        RUNTIME_ERROR,
        VALETUDO_UPDATED,
    ];
}

impl ValetudoEvent {
    fn with(class: &'static str, id: Option<String>, fields: Map<String, Json>) -> Self {
        Self {
            class,
            meta_data: Map::new(),
            id: id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
            timestamp: logger::iso_now(),
            processed: false,
            fields,
        }
    }
    pub fn new(class: &'static str) -> Self {
        Self::with(class, None, Map::new())
    }
    pub fn with_id(class: &'static str, id: impl Into<String>) -> Self {
        Self::with(class, Some(id.into()), Map::new())
    }
    pub fn error_state(message: impl Into<String>) -> Self {
        let mut f = Map::new();
        f.insert("message".into(), Json::String(message.into()));
        Self::with(class::ERROR_STATE, None, f)
    }
    pub fn consumable_depleted(type_: &str, sub_type: &str) -> Self {
        let mut f = Map::new();
        f.insert("type".into(), type_.into());
        f.insert("subType".into(), sub_type.into());
        Self::with(
            class::CONSUMABLE_DEPLETED,
            Some(format!("consumable_depleted_{type_}_{sub_type}")),
            f,
        )
    }
    pub fn field(mut self, key: &str, value: Json) -> Self {
        self.fields.insert(key.into(), value);
        self
    }
}

/// Handles a user interaction with an event. Returns `Ok(true)` when the
/// event is thereby processed.
#[async_trait::async_trait]
pub trait EventHandler: Send + Sync {
    async fn interact(&self, event: &ValetudoEvent, interaction: &str) -> Result<bool, String>;
}

type Listener = Arc<dyn Fn(&ValetudoEvent) + Send + Sync>;

const LIMIT: usize = 50;

#[derive(Default)]
pub struct ValetudoEventStore {
    events: Mutex<IndexMap<String, ValetudoEvent>>,
    handler: RwLock<Option<Arc<dyn EventHandler>>>,
    raised: Mutex<Vec<Listener>>,
    updated: Mutex<Vec<Listener>>,
}

impl ValetudoEventStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_event_handler(&self, handler: Arc<dyn EventHandler>) {
        *self.handler.write().unwrap() = Some(handler);
    }

    pub fn get_by_id(&self, id: &str) -> Option<ValetudoEvent> {
        self.events.lock().unwrap().get(id).cloned()
    }

    /// All events, newest first.
    pub fn get_all(&self) -> Vec<ValetudoEvent> {
        self.events
            .lock()
            .unwrap()
            .values()
            .rev()
            .cloned()
            .collect()
    }

    pub fn raise(&self, event: ValetudoEvent) {
        {
            let mut events = self.events.lock().unwrap();
            if !events.contains_key(&event.id) && events.len() >= LIMIT {
                events.shift_remove_index(0);
            }
            // An existing id keeps its position, as a JS Map does.
            events.insert(event.id.clone(), event.clone());
        }
        self.notify(&self.raised, &event);
        self.notify(&self.updated, &event);
    }

    /// Raises events from their serialized form (what [`get_all`](Self::get_all)
    /// serializes to, newest first), so that the store ends up as it was.
    /// Entries of an unknown class are skipped.
    pub fn rehydrate_events(&self, serialized: &Json) {
        const CLASSES: [&str; 8] = [
            class::CONSUMABLE_DEPLETED,
            class::DUST_BIN_FULL,
            class::ERROR_STATE,
            class::MISSING_RESOURCE,
            class::MOP_ATTACHMENT_REMINDER,
            class::PENDING_MAP_CHANGE,
            class::RUNTIME_ERROR,
            class::VALETUDO_UPDATED,
        ];
        let Some(list) = serialized.as_array() else {
            return;
        };
        for entry in list.iter().rev() {
            let Some(mut fields) = entry.as_object().cloned() else {
                continue;
            };
            let name = fields.remove("__class");
            let Some(class) = CLASSES
                .into_iter()
                .find(|c| name.as_ref().and_then(Json::as_str) == Some(c))
            else {
                continue;
            };
            let text = |v: Option<Json>| v.as_ref().and_then(Json::as_str).map(str::to_string);
            let meta_data = match fields.remove("metaData") {
                Some(Json::Object(m)) => m,
                _ => Map::new(),
            };
            let id = text(fields.remove("id"));
            let timestamp = text(fields.remove("timestamp"));
            let processed = fields.remove("processed") == Some(Json::Bool(true));
            let mut event = ValetudoEvent::with(class, id, fields);
            event.meta_data = meta_data;
            event.processed = processed;
            if let Some(timestamp) = timestamp {
                event.timestamp = timestamp;
            }
            self.raise(event);
        }
    }

    fn notify(&self, list: &Mutex<Vec<Listener>>, event: &ValetudoEvent) {
        let listeners: Vec<Listener> = list.lock().unwrap().clone();
        for l in listeners {
            l(event);
        }
    }

    pub fn set_processed(&self, id: &str) -> Result<(), String> {
        let event = {
            let mut events = self.events.lock().unwrap();
            let Some(e) = events.get_mut(id) else {
                return Err("No such Event".into());
            };
            if e.processed {
                return Ok(());
            }
            e.processed = true;
            e.clone()
        };
        self.notify(&self.updated, &event);
        Ok(())
    }

    pub fn on_event_raised(&self, l: impl Fn(&ValetudoEvent) + Send + Sync + 'static) {
        self.raised.lock().unwrap().push(Arc::new(l));
    }

    pub fn on_events_updated(&self, l: impl Fn(&ValetudoEvent) + Send + Sync + 'static) {
        self.updated.lock().unwrap().push(Arc::new(l));
    }

    pub async fn interact(&self, event: &ValetudoEvent, interaction: &str) -> Result<(), String> {
        let handler = self.handler.read().unwrap().clone();
        let Some(handler) = handler else {
            return Err("Missing Event handler Factory".into());
        };
        if event.processed {
            return Err("Event is already processed".into());
        }
        if handler.interact(event, interaction).await? {
            self.set_processed(&event.id)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_newest_fifty_newest_first() {
        let store = ValetudoEventStore::new();
        for i in 0..55 {
            store.raise(ValetudoEvent::with_id(
                class::DUST_BIN_FULL,
                format!("e{i}"),
            ));
        }
        let all = store.get_all();
        assert_eq!(all.len(), 50);
        assert_eq!(all[0].id, "e54");
        assert_eq!(all[49].id, "e5");
        assert!(store.get_by_id("e0").is_none());
    }

    #[test]
    fn serializes_fields_after_the_common_members() {
        let mut e = ValetudoEvent::error_state("boom");
        e.id = "x".into();
        e.timestamp = "t".into();
        assert_eq!(
            serde_json::to_string(&e).unwrap(),
            r#"{"__class":"ErrorStateValetudoEvent","metaData":{},"id":"x","timestamp":"t","processed":false,"message":"boom"}"#
        );
        assert_eq!(
            ValetudoEvent::consumable_depleted("brush", "main").id,
            "consumable_depleted_brush_main"
        );
    }

    #[test]
    fn processed_is_set_once() {
        let store = ValetudoEventStore::new();
        store.raise(ValetudoEvent::with_id(class::DUST_BIN_FULL, "a"));
        let n = Arc::new(Mutex::new(0));
        let c = n.clone();
        store.on_events_updated(move |_| *c.lock().unwrap() += 1);
        store.set_processed("a").unwrap();
        store.set_processed("a").unwrap();
        assert_eq!(*n.lock().unwrap(), 1);
        assert!(store.set_processed("nope").is_err());
    }

    #[test]
    fn rehydrated_events_keep_order_and_content() {
        let store = ValetudoEventStore::new();
        store.raise(ValetudoEvent::with_id(class::DUST_BIN_FULL, "old"));
        store.raise(ValetudoEvent::error_state("boom"));
        store.set_processed("old").unwrap();
        let mut dump = serde_json::to_value(store.get_all()).unwrap();
        dump.as_array_mut()
            .unwrap()
            .push(serde_json::json!({"__class": "NoSuchEvent", "id": "x"}));

        let restored = ValetudoEventStore::new();
        restored.rehydrate_events(&dump);
        assert_eq!(restored.get_all(), store.get_all());
        restored.rehydrate_events(&serde_json::json!({"not": "a list"}));
        assert_eq!(restored.get_all().len(), 2);
    }
}
