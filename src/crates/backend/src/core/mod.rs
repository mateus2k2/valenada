//! The robot abstraction: shared state, change notifications and the
//! capability registry every robot implementation builds on.

pub mod capabilities;
pub mod native_timers;

use crate::config::Configuration;
use crate::events::{ValetudoEvent, ValetudoEventStore};
use crate::{log_info, tools};
use capabilities::{CapabilityType, RegisteredCapability};
use indexmap::IndexMap;
use serde::Serialize;
use serde_json::{json, Value as Json};
use std::sync::{Arc, Mutex, RwLock};
use tokio::sync::broadcast;
use valetudo_types::map::ValetudoMap;
use valetudo_types::state::{
    AttachmentType, AttributeClass, AttributeMatcher, DockComponentType, DockComponentValue,
    StateAttribute, StatusValue,
};

const DEFAULT_MAP_JSON: &str = include_str!("../../res/default_map.json");
/// 145 m² in cm².
const HUGE_MAP_THRESHOLD: i64 = 145 * 10_000;

pub mod map_polling_intervals {
    pub const DEFAULT: u64 = 60;
    pub const ACTIVE: u64 = 2;
    pub const ERROR: u64 = 30;
}

pub const PROPERTY_FIRMWARE_VERSION: &str = "firmwareVersion";

/// The placeholder map shown until the robot provides one.
pub fn default_map() -> ValetudoMap {
    // INFALLIBLE: the default map is compiled into the binary and covered by a test.
    let mut map: ValetudoMap =
        serde_json::from_str(DEFAULT_MAP_JSON).expect("default_map.json is a ValetudoMap");
    let total = map.meta_data.remove("totalLayerArea");
    map.meta_data
        .insert("nonce".into(), uuid::Uuid::new_v4().to_string().into());
    if let Some(total) = total {
        map.meta_data.insert("totalLayerArea".into(), total);
    }
    map
}

#[derive(Clone, Debug)]
pub struct RobotState {
    pub attributes: Vec<StateAttribute>,
    pub map: Arc<ValetudoMap>,
}

impl RobotState {
    pub fn first_matching(&self, matcher: &AttributeMatcher) -> Option<&StateAttribute> {
        self.attributes.iter().find(|a| matcher.matches(a))
    }
    pub fn matching(&self, matcher: &AttributeMatcher) -> Vec<&StateAttribute> {
        self.attributes
            .iter()
            .filter(|a| matcher.matches(a))
            .collect()
    }
    /// The state as the API serializes it.
    pub fn to_json(&self) -> Json {
        json!({
            "__class": "RobotState",
            "metaData": { "version": 1 },
            "attributes": self.attributes,
            "map": &*self.map
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttributeEvent {
    Add,
    Change,
    Delete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RobotEvent {
    StateUpdated,
    StateAttributesUpdated,
    MapUpdated,
}

impl RobotEvent {
    pub fn name(self) -> &'static str {
        match self {
            RobotEvent::StateUpdated => "StateUpdated",
            RobotEvent::StateAttributesUpdated => "StateAttributesUpdated",
            RobotEvent::MapUpdated => "MapUpdated",
        }
    }
}

/// Called with the event, the attribute and, for a change, the previous one.
pub type AttributeSubscriber =
    Arc<dyn Fn(AttributeEvent, &StateAttribute, Option<&StateAttribute>) + Send + Sync>;

#[derive(Clone, Debug, Default, Serialize)]
pub struct ModelDetails {
    #[serde(rename = "supportedAttachments")]
    pub supported_attachments: Vec<AttachmentType>,
    #[serde(rename = "supportedDockComponents")]
    pub supported_dock_components: Vec<DockComponentType>,
}

#[derive(Debug, Default)]
pub struct RobotFlags {
    pub lowmem_host: bool,
    pub huge_map: bool,
}

/// State and plumbing shared by every robot implementation.
pub struct RobotCore {
    pub config: Arc<Configuration>,
    pub event_store: Arc<ValetudoEventStore>,
    state: RwLock<RobotState>,
    subscribers: RwLock<Vec<(AttributeMatcher, AttributeSubscriber)>>,
    events: broadcast::Sender<RobotEvent>,
    capabilities: RwLock<IndexMap<CapabilityType, RegisteredCapability>>,
    pub flags: Mutex<RobotFlags>,
    post_active_cooldown_credits: Mutex<u8>,
}

impl RobotCore {
    pub fn new(
        config: Arc<Configuration>,
        event_store: Arc<ValetudoEventStore>,
        details: &ModelDetails,
    ) -> Arc<Self> {
        let lowmem_host = config.get("embedded") == json!(true) && tools::is_lowmem_host();
        let core = Arc::new(Self {
            config,
            event_store,
            state: RwLock::new(RobotState {
                attributes: Vec::new(),
                map: Arc::new(default_map()),
            }),
            subscribers: RwLock::new(Vec::new()),
            events: broadcast::channel(16).0,
            capabilities: RwLock::new(IndexMap::new()),
            flags: Mutex::new(RobotFlags {
                lowmem_host,
                huge_map: false,
            }),
            post_active_cooldown_credits: Mutex::new(0),
        });

        // An error status raises an event when it appears.
        let store = core.event_store.clone();
        core.subscribe(
            AttributeMatcher::class(AttributeClass::Status),
            Arc::new(move |event, attr, prev| {
                let StateAttribute::Status { value, error, .. } = attr else {
                    return;
                };
                if *value != StatusValue::Error {
                    return;
                }
                let was_error = matches!(
                    prev,
                    Some(StateAttribute::Status {
                        value: StatusValue::Error,
                        ..
                    })
                );
                if event == AttributeEvent::Add
                    || (event == AttributeEvent::Change && prev.is_some() && !was_error)
                {
                    let message = error
                        .as_ref()
                        .and_then(|e| e.get("message"))
                        .and_then(Json::as_str)
                        .unwrap_or("Unknown Error");
                    store.raise(ValetudoEvent::error_state(message));
                }
            }),
        );

        for t in &details.supported_attachments {
            core.upsert_attribute(StateAttribute::attachment(*t, false));
        }
        for t in &details.supported_dock_components {
            core.upsert_attribute(StateAttribute::dock_component(
                *t,
                DockComponentValue::Unknown,
            ));
        }
        core
    }

    // --- state ---

    pub fn state(&self) -> RobotState {
        self.state.read().unwrap().clone()
    }

    pub fn map(&self) -> Arc<ValetudoMap> {
        self.state.read().unwrap().map.clone()
    }

    pub fn attributes(&self) -> Vec<StateAttribute> {
        self.state.read().unwrap().attributes.clone()
    }

    pub fn first_matching_attribute(&self, matcher: &AttributeMatcher) -> Option<StateAttribute> {
        self.state.read().unwrap().first_matching(matcher).cloned()
    }

    pub fn subscribe(&self, matcher: AttributeMatcher, subscriber: AttributeSubscriber) {
        self.subscribers
            .write()
            .unwrap()
            .push((matcher, subscriber));
    }

    fn notify(&self, event: AttributeEvent, attr: &StateAttribute, prev: Option<&StateAttribute>) {
        let subs: Vec<AttributeSubscriber> = self
            .subscribers
            .read()
            .unwrap()
            .iter()
            .filter(|(m, _)| m.matches(attr))
            .map(|(_, s)| s.clone())
            .collect();
        for s in subs {
            s(event, attr, prev);
        }
    }

    /// Replaces the attribute in the same slot (class and type) or appends it,
    /// then notifies subscribers. Returns the previous attribute.
    pub fn upsert_attribute(&self, attr: StateAttribute) -> Option<StateAttribute> {
        let prev = {
            let mut state = self.state.write().unwrap();
            match state.attributes.iter_mut().find(|a| a.same_slot(&attr)) {
                Some(slot) => Some(std::mem::replace(slot, attr.clone())),
                None => {
                    state.attributes.push(attr.clone());
                    None
                }
            }
        };
        match &prev {
            Some(p) => self.notify(AttributeEvent::Change, &attr, Some(p)),
            None => self.notify(AttributeEvent::Add, &attr, None),
        }
        prev
    }

    /// Changes the first matching attribute in place without notifying anyone
    /// (what a robot implementation does when it mutates an attribute object).
    pub fn mutate_attribute(
        &self,
        matcher: &AttributeMatcher,
        f: impl FnOnce(&mut StateAttribute),
    ) -> bool {
        let mut state = self.state.write().unwrap();
        match state.attributes.iter_mut().find(|a| matcher.matches(a)) {
            Some(a) => {
                f(a);
                true
            }
            None => false,
        }
    }

    pub fn remove_matching_attributes(&self, matcher: &AttributeMatcher) {
        let removed: Vec<StateAttribute> = {
            let mut state = self.state.write().unwrap();
            let (gone, kept) = std::mem::take(&mut state.attributes)
                .into_iter()
                .partition(|a| matcher.matches(a));
            state.attributes = kept;
            gone
        };
        for a in &removed {
            self.notify(AttributeEvent::Delete, a, None);
        }
    }

    pub fn set_map(&self, map: ValetudoMap) {
        self.state.write().unwrap().map = Arc::new(map);
    }

    pub fn clear_map(&self) {
        self.set_map(default_map());
        self.emit_map_updated();
    }

    // --- events ---

    pub fn events(&self) -> broadcast::Receiver<RobotEvent> {
        self.events.subscribe()
    }

    pub fn emit_state_updated(&self) {
        let _ = self.events.send(RobotEvent::StateUpdated);
    }

    pub fn emit_state_attributes_updated(&self) {
        self.emit_state_updated();
        let _ = self.events.send(RobotEvent::StateAttributesUpdated);
    }

    pub fn emit_map_updated(&self) {
        self.emit_state_updated();
        let _ = self.events.send(RobotEvent::MapUpdated);
        let total = self.map().total_layer_area();
        let mut flags = self.flags.lock().unwrap();
        if !flags.huge_map && total >= HUGE_MAP_THRESHOLD {
            flags.huge_map = true;
            log_info!("Based on your map size, it looks like you might be using Valetudo in a commercial environment.");
            log_info!("If Valetudo saves your business money, please consider giving some of those savings back to the project by donating: https://github.com/sponsors/Hypfer");
            log_info!("Thank you :)");
        }
    }

    // --- capabilities ---

    pub fn register_capability(&self, capability: RegisteredCapability) {
        let mut caps = self.capabilities.write().unwrap();
        assert!(
            !caps.contains_key(&capability.type_),
            "Attempted to register more than one capability of type {}",
            capability.type_
        );
        caps.insert(capability.type_, capability);
    }

    pub fn has_capability(&self, type_: CapabilityType) -> bool {
        self.capabilities.read().unwrap().contains_key(&type_)
    }

    /// Capability types in registration order.
    pub fn capability_types(&self) -> Vec<CapabilityType> {
        self.capabilities.read().unwrap().keys().copied().collect()
    }

    pub fn registered_capabilities(&self) -> Vec<RegisteredCapability> {
        self.capabilities
            .read()
            .unwrap()
            .values()
            .cloned()
            .collect()
    }

    /// The implementation of a capability, as the trait object it was
    /// registered with, e.g. `core.capability::<dyn BasicControlCapability>(..)`.
    pub fn capability<T: ?Sized + 'static>(&self, type_: CapabilityType) -> Option<Arc<T>> {
        self.capabilities
            .read()
            .unwrap()
            .get(&type_)
            .and_then(|c| c.handle.downcast_ref::<Arc<T>>().cloned())
    }

    /// Seconds until the next map poll, given the current status.
    pub fn determine_next_map_poll_interval(&self) -> u64 {
        let mut is_active = matches!(
            self.first_matching_attribute(&AttributeMatcher::class(AttributeClass::Status)),
            Some(StateAttribute::Status { value, .. }) if valetudo_types::state::is_active_state(value)
        );
        let mut credits = self.post_active_cooldown_credits.lock().unwrap();
        if is_active {
            *credits = 3;
        } else if *credits > 0 {
            // Keep polling fast for a while to catch map updates e.g. after docking.
            is_active = true;
            *credits -= 1;
        }
        if !is_active {
            return map_polling_intervals::DEFAULT;
        }
        let flags = self.flags.lock().unwrap();
        let mut seconds = map_polling_intervals::ACTIVE;
        if flags.lowmem_host {
            seconds *= 2;
        }
        if flags.huge_map {
            seconds *= 2;
        }
        seconds
    }
}

/// A robot implementation.
#[async_trait::async_trait]
pub trait ValetudoRobot: Send + Sync + 'static {
    fn core(&self) -> &Arc<RobotCore>;

    /// The implementation's name, e.g. `MockValetudoRobot`.
    fn implementation(&self) -> &'static str;

    fn manufacturer(&self) -> String {
        "Valetudo".into()
    }

    fn model_name(&self) -> String {
        "ValetudoRobot".into()
    }

    fn model_details(&self) -> ModelDetails {
        ModelDetails::default()
    }

    /// Well-known properties such as the firmware version.
    fn properties(&self) -> Json {
        json!({})
    }

    /// Fetches the latest state from the robot.
    async fn poll_state(&self) -> Result<RobotState, String> {
        Ok(self.core().state())
    }

    fn startup(&self) {}

    async fn shutdown(&self) {}

    /// Model-specific routes merged into the web server.
    fn extra_routes(&self) -> Option<axum::Router> {
        None
    }

    /// An on-device scheduler that replaces Valetudo's config-backed timers.
    /// When `Some`, the `/api/v2/timers` API reads and writes it, and the
    /// built-in scheduler leaves firing to the robot. See [`native_timers`].
    fn native_timers(&self) -> Option<std::sync::Arc<dyn native_timers::NativeTimerBackend>> {
        None
    }

    /// One-time migration hook, run at startup: a robot whose timers used to
    /// fire natively can move them into the Valenada config store (now run by
    /// the built-in scheduler) and delete them from the robot so they are not
    /// executed twice. Default: nothing to migrate.
    async fn adopt_native_timers(&self, _config: &Arc<crate::config::Configuration>) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use valetudo_types::state::{BatteryFlag, StatusFlag};

    pub(crate) fn test_core() -> Arc<RobotCore> {
        let path =
            std::env::temp_dir().join(format!("valetudo-rs-core-{}.json", uuid::Uuid::new_v4()));
        RobotCore::new(
            Arc::new(Configuration::load(path)),
            Arc::new(ValetudoEventStore::new()),
            &ModelDetails::default(),
        )
    }

    #[test]
    fn default_map_loads() {
        let m = default_map();
        assert!(m.nonce().is_some());
        assert_eq!(m.total_layer_area(), 335175);
        assert_eq!(m.layers[0].meta_data["area"], json!(314325));
    }

    #[test]
    fn upsert_notifies_and_replaces() {
        let core = test_core();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let s = seen.clone();
        core.subscribe(
            AttributeMatcher::class(AttributeClass::Battery),
            Arc::new(move |e, _, prev| s.lock().unwrap().push((e, prev.is_some()))),
        );
        assert!(core
            .upsert_attribute(StateAttribute::battery(50.0, BatteryFlag::None))
            .is_none());
        assert!(core
            .upsert_attribute(StateAttribute::battery(51.0, BatteryFlag::None))
            .is_some());
        assert_eq!(core.attributes().len(), 1);
        assert_eq!(
            *seen.lock().unwrap(),
            vec![(AttributeEvent::Add, false), (AttributeEvent::Change, true)]
        );
    }

    #[test]
    fn error_status_raises_an_event_once() {
        let core = test_core();
        let err = json!({"message": "Stuck"});
        core.upsert_attribute(StateAttribute::status(
            StatusValue::Docked,
            StatusFlag::None,
            None,
        ));
        core.upsert_attribute(StateAttribute::status(
            StatusValue::Error,
            StatusFlag::None,
            Some(err.clone()),
        ));
        core.upsert_attribute(StateAttribute::status(
            StatusValue::Error,
            StatusFlag::None,
            Some(err),
        ));
        let events = core.event_store.get_all();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].fields["message"], json!("Stuck"));
    }

    #[test]
    fn map_poll_interval_cools_down() {
        let core = test_core();
        assert_eq!(core.determine_next_map_poll_interval(), 60);
        core.upsert_attribute(StateAttribute::status(
            StatusValue::Cleaning,
            StatusFlag::None,
            None,
        ));
        assert_eq!(core.determine_next_map_poll_interval(), 2);
        core.upsert_attribute(StateAttribute::status(
            StatusValue::Docked,
            StatusFlag::None,
            None,
        ));
        for _ in 0..3 {
            assert_eq!(core.determine_next_map_poll_interval(), 2);
        }
        assert_eq!(core.determine_next_map_poll_interval(), 60);
    }
}
