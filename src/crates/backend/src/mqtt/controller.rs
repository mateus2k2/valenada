//! The MQTT controller: owns the broker connection and the handle tree,
//! decides when the tree may be changed and when values may be published,
//! and is the one place that talks to the client.
//!
//! The device state at `$state` doubles as the controller's own state:
//! handles publish values only while it is `ready`, and the tree (Homie
//! attributes, children) only changes while it is not.

use super::client::{ClientEvent, ConnectOptions, MqttClient, TlsOptions};
use super::common::QoS;
use super::dedup::KeyValueDeduplicationCache;
use super::handles::mappings::is_optional;
use super::handles::robot::RobotMqttHandleOptions;
use super::handles::{DeconfigureOptions, MqttHandle, RobotMqttHandle};
use super::homeassistant::{reference_id, HassAnchorProvider, HassController};
use super::homie::{HomieState, Payload};
use super::BoxFuture;
use crate::config::Configuration;
use crate::core::{RobotEvent, ValetudoRobot};
use crate::events::ValetudoEventStore;
use crate::valetudo_helper::ValetudoHelper;
use crate::{log_debug, log_error, log_info, log_trace, log_warn, tools};
use indexmap::IndexMap;
use serde_json::{json, Value as Json};
use std::future::Future;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;
use tokio::task::JoinHandle;
use valetudo_types::state::{AttributeClass, AttributeMatcher, StateAttribute};

/// How often all values are fetched and published again.
const REFRESH_INTERVAL: Duration = Duration::from_secs(30);
/// Publishes are dropped while this much payload waits for a stale connection.
const MAX_BUFFERED_BYTES: usize = 1024 * 1024;
const DEFAULT_TOPIC_PREFIX: &str = "valetudo";

/// Handles a payload received on a subscribed topic.
pub type Subscription =
    Arc<dyn Fn(MqttController, String) -> BoxFuture<'static, Result<(), String>> + Send + Sync>;

/// The `mqtt` section of the configuration with the defaults filled in.
#[derive(Clone, Debug, PartialEq)]
pub struct InternalConfig {
    pub client_id: String,
    pub qos: QoS,
    pub enabled: bool,
    pub host: String,
    /// As configured; checked when connecting.
    pub port: Json,
    pub tls: Option<TlsOptions>,
    pub credentials: Option<(String, String)>,
    pub identifier: String,
    pub topic_prefix: String,
    pub optional_exposed_capabilities: Vec<String>,
    /// Where `$state` goes; also the last will and Home Assistant's
    /// availability topic.
    pub state_topic: String,
}

impl InternalConfig {
    pub fn load(mqtt: &Json) -> Self {
        let text = |path: &[&str]| -> String {
            path.iter()
                .try_fold(mqtt, |value, key| value.get(key))
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let flag = |path: &[&str]| -> bool {
            path.iter().try_fold(mqtt, |value, key| value.get(key)) == Some(&Json::Bool(true))
        };
        let or_default = |value: String, default: String| {
            if value.is_empty() {
                default
            } else {
                value
            }
        };
        let identifier = or_default(
            text(&["identity", "identifier"]),
            tools::human_readable_system_id(),
        );
        let topic_prefix = or_default(
            text(&["customizations", "topicPrefix"]),
            DEFAULT_TOPIC_PREFIX.to_owned(),
        );
        let client_certificate = flag(&[
            "connection",
            "authentication",
            "clientCertificate",
            "enabled",
        ])
        .then(|| {
            let base = ["connection", "authentication", "clientCertificate"];
            (
                text(&[base[0], base[1], base[2], "certificate"]),
                text(&[base[0], base[1], base[2], "key"]),
            )
        });
        Self {
            client_id: format!("valetudo_{}", tools::human_readable_system_id()),
            qos: QoS::AtLeastOnce,
            enabled: flag(&["enabled"]),
            host: text(&["connection", "host"]),
            port: mqtt["connection"]["port"].clone(),
            tls: flag(&["connection", "tls", "enabled"]).then(|| TlsOptions {
                ca: text(&["connection", "tls", "ca"]),
                ignore_certificate_errors: flag(&["connection", "tls", "ignoreCertificateErrors"]),
                client_certificate: client_certificate.clone(),
            }),
            credentials: flag(&["connection", "authentication", "credentials", "enabled"]).then(
                || {
                    let base = ["connection", "authentication", "credentials"];
                    (
                        text(&[base[0], base[1], base[2], "username"]),
                        text(&[base[0], base[1], base[2], "password"]),
                    )
                },
            ),
            state_topic: format!("{topic_prefix}/{identifier}/$state"),
            identifier,
            topic_prefix,
            optional_exposed_capabilities: mqtt["optionalExposedCapabilities"]
                .as_array()
                .map(|list| {
                    list.iter()
                        .filter_map(|c| c.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    fn connect_options(&self) -> Result<ConnectOptions, String> {
        let port = self
            .port
            .as_u64()
            .and_then(|p| u16::try_from(p).ok())
            .ok_or_else(|| format!("Invalid MQTT port {}", self.port))?;
        Ok(ConnectOptions {
            client_id: self.client_id.clone(),
            host: self.host.clone(),
            port,
            tls: self.tls.clone(),
            credentials: self.credentials.clone(),
            will: (
                self.state_topic.clone(),
                HomieState::Lost.as_str().to_owned(),
            ),
        })
    }
}

/// What belongs to one configuration: replaced as a whole when it changes.
#[derive(Clone)]
pub struct Session {
    pub config: Arc<InternalConfig>,
    pub anchors: Arc<HassAnchorProvider>,
    /// These two exist while MQTT is enabled.
    pub hass: Option<Arc<HassController>>,
    pub robot_handle: Option<Arc<RobotMqttHandle>>,
}

#[derive(Default)]
struct Stats {
    messages_received: u64,
    messages_sent: u64,
    bytes_received: u64,
    bytes_sent: u64,
    connects: u64,
    disconnects: u64,
    reconnects: u64,
    errors: u64,
}

struct Inner {
    config: Arc<Configuration>,
    robot: Arc<dyn ValetudoRobot>,
    event_store: Arc<ValetudoEventStore>,
    valetudo_helper: Arc<ValetudoHelper>,
    runtime: tokio::runtime::Handle,
    /// One reconfiguration at a time.
    reconfigure_lock: tokio::sync::Mutex<()>,
    /// One configuration change at a time.
    config_update_lock: tokio::sync::Mutex<()>,
    state: Mutex<HomieState>,
    stats: Mutex<Stats>,
    deduplication: Mutex<KeyValueDeduplicationCache>,
    session: Mutex<Session>,
    client: Mutex<Option<Arc<MqttClient>>>,
    /// Feeds the client's events to the controller.
    event_pump: Mutex<Option<JoinHandle<()>>>,
    /// Handlers by topic, in the order the topics were first subscribed to.
    subscriptions: Mutex<IndexMap<String, Subscription>>,
    autorefresh: Mutex<Option<JoinHandle<()>>>,
}

#[derive(Clone)]
pub struct MqttController {
    inner: Arc<Inner>,
}

impl MqttController {
    /// Creates the controller and, if MQTT is enabled, starts connecting.
    /// Must be called inside the tokio runtime.
    pub fn new(
        config: Arc<Configuration>,
        robot: Arc<dyn ValetudoRobot>,
        event_store: Arc<ValetudoEventStore>,
        valetudo_helper: Arc<ValetudoHelper>,
    ) -> Self {
        let internal = Arc::new(InternalConfig::load(&config.get("mqtt")));
        let controller = Self {
            inner: Arc::new(Inner {
                config,
                robot,
                event_store,
                valetudo_helper,
                runtime: tokio::runtime::Handle::current(),
                reconfigure_lock: tokio::sync::Mutex::new(()),
                config_update_lock: tokio::sync::Mutex::new(()),
                state: Mutex::new(HomieState::Disconnected),
                stats: Mutex::new(Stats::default()),
                deduplication: Mutex::new(KeyValueDeduplicationCache::default()),
                session: Mutex::new(Session {
                    config: internal.clone(),
                    anchors: HassAnchorProvider::new(),
                    hass: None,
                    robot_handle: None,
                }),
                client: Mutex::new(None),
                event_pump: Mutex::new(None),
                subscriptions: Mutex::new(IndexMap::new()),
                autorefresh: Mutex::new(None),
            }),
        };
        controller.listen();
        if internal.enabled {
            let session = controller.build_session(internal);
            *controller.inner.session.lock().unwrap() = session;
            controller.connect();
        }
        controller
    }

    /// Hooks the controller up to the robot, the event store and the
    /// configuration. The hooks do not keep the controller alive.
    fn listen(&self) {
        let inner = &self.inner;
        let weak = Arc::downgrade(inner);
        let upgrade = |weak: &Weak<Inner>| weak.upgrade().map(|inner| MqttController { inner });

        let mut robot_events = inner.robot.core().events();
        let w = weak.clone();
        self.spawn(async move {
            use tokio::sync::broadcast::error::RecvError;
            loop {
                match robot_events.recv().await {
                    Ok(RobotEvent::MapUpdated) | Err(RecvError::Lagged(_)) => match upgrade(&w) {
                        Some(controller) => controller.on_map_updated(),
                        None => break,
                    },
                    Ok(_) => {}
                    Err(RecvError::Closed) => break,
                }
            }
        });

        let w = weak.clone();
        inner.event_store.on_events_updated(move |_| {
            if let Some(controller) = upgrade(&w) {
                controller.on_valetudo_events_updated();
            }
        });

        for class in AttributeClass::ALL {
            let w = weak.clone();
            inner.robot.core().subscribe(
                AttributeMatcher::class(*class),
                Arc::new(move |_, attribute, _| {
                    if let Some(controller) = upgrade(&w) {
                        controller.on_status_attribute_event(attribute);
                    }
                }),
            );
        }

        let reconfigure = move |weak: &Weak<Inner>, reason: &'static str| {
            if let Some(controller) = upgrade(weak) {
                let c = controller.clone();
                controller.spawn(async move {
                    if let Err(e) = c.handle_config_updated().await {
                        log_warn!("Error while reconfiguring MQTT after {reason} {e}");
                    }
                });
            }
        };
        let w = weak.clone();
        inner.config.on_update(move |key| {
            if key == "mqtt" {
                reconfigure(&w, "configuration change");
            }
        });
        inner
            .valetudo_helper
            .on_friendly_name_changed(move || reconfigure(&weak, "friendly name change"));
    }

    /// Runs a future on the runtime the controller was created on.
    pub fn spawn<F>(&self, future: F) -> JoinHandle<()>
    where
        F: Future<Output = ()> + Send + 'static,
    {
        self.inner.runtime.spawn(future)
    }

    /// The current configuration and what was built from it.
    pub fn session(&self) -> Session {
        self.inner.session.lock().unwrap().clone()
    }

    fn client(&self) -> Option<Arc<MqttClient>> {
        self.inner.client.lock().unwrap().clone()
    }

    fn state(&self) -> HomieState {
        *self.inner.state.lock().unwrap()
    }

    /// Builds the Home Assistant controller and the handle tree for a
    /// configuration, with fresh anchors.
    fn build_session(&self, config: Arc<InternalConfig>) -> Session {
        let inner = &self.inner;
        let anchors = HassAnchorProvider::new();
        let friendly_name = inner.valetudo_helper.friendly_name();
        let debug_anchors =
            inner.config.get_path(&["debug", "debugHassAnchors"]) == Json::Bool(true);
        let hass = HassController::new(
            &config.topic_prefix,
            &config.identifier,
            config.qos,
            debug_anchors,
            friendly_name.clone(),
            &*inner.robot,
            anchors.clone(),
        );
        let robot_handle = RobotMqttHandle::new(RobotMqttHandleOptions {
            controller: self,
            robot: &inner.robot,
            event_store: &inner.event_store,
            anchors: &anchors,
            hass: &hass,
            base_topic: &config.topic_prefix,
            topic_name: &config.identifier,
            friendly_name: &friendly_name,
            optional_exposed_capabilities: &config.optional_exposed_capabilities,
        });
        Session {
            config,
            anchors,
            hass: Some(hass),
            robot_handle: Some(robot_handle),
        }
    }

    /// Shuts down, reads the configuration again and starts over with it.
    async fn handle_config_updated(&self) -> Result<(), String> {
        let _guard = self.inner.config_update_lock.lock().await;
        self.shutdown().await?;
        let config = Arc::new(InternalConfig::load(&self.inner.config.get("mqtt")));
        if config.enabled {
            let session = self.build_session(config);
            *self.inner.session.lock().unwrap() = session;
            self.connect();
        } else {
            *self.inner.session.lock().unwrap() = Session {
                config,
                anchors: HassAnchorProvider::new(),
                hass: None,
                robot_handle: None,
            };
        }
        Ok(())
    }

    // --- what the web server shows ---

    /// State and counters for `/api/v2/mqtt/status`.
    pub fn status(&self) -> Json {
        let stats = self.inner.stats.lock().unwrap();
        json!({
            "state": self.state().as_str(),
            "stats": {
                "messages": {
                    "count": {
                        "received": stats.messages_received,
                        "sent": stats.messages_sent
                    },
                    "bytes": {
                        "received": stats.bytes_received,
                        "sent": stats.bytes_sent
                    }
                },
                "connection": {
                    "connects": stats.connects,
                    "disconnects": stats.disconnects,
                    "reconnects": stats.reconnects,
                    "errors": stats.errors
                }
            }
        })
    }

    /// What empty identifier and topic prefix settings stand for.
    pub fn config_defaults(&self) -> Json {
        json!({
            "identity": { "identifier": tools::human_readable_system_id() },
            "customizations": { "topicPrefix": DEFAULT_TOPIC_PREFIX }
        })
    }

    /// The robot's capabilities whose handles are only exposed on request.
    pub fn optional_exposable_capabilities(&self) -> Vec<&'static str> {
        self.inner
            .robot
            .core()
            .capability_types()
            .into_iter()
            .filter(|type_| is_optional(*type_) == Some(true))
            .map(|type_| type_.as_str())
            .collect()
    }

    // --- connection ---

    fn start_autorefresh(&self) {
        let mut task = self.inner.autorefresh.lock().unwrap();
        if task.is_some() {
            return;
        }
        let weak = Arc::downgrade(&self.inner);
        *task = Some(self.spawn(async move {
            loop {
                tokio::time::sleep(REFRESH_INTERVAL).await;
                let Some(inner) = weak.upgrade() else {
                    break;
                };
                let controller = MqttController { inner };
                let Some(handle) = controller.session().robot_handle else {
                    continue;
                };
                if controller.state() != HomieState::Ready {
                    continue;
                }
                let c = controller.clone();
                controller.spawn(async move {
                    if let Err(e) = handle.refresh(&c).await {
                        log_error!("Failed auto refresh: {e}");
                    }
                });
            }
        }));
    }

    fn stop_autorefresh(&self) {
        if let Some(task) = self.inner.autorefresh.lock().unwrap().take() {
            task.abort();
        }
    }

    /// Starts a client, unless there is one that is connected or on its way.
    fn connect(&self) {
        let mut slot = self.inner.client.lock().unwrap();
        if let Some(client) = &*slot {
            if client.is_connected() || client.is_reconnecting() {
                return;
            }
        }
        let options = match self.session().config.connect_options() {
            Ok(options) => options,
            Err(e) => {
                log_error!("Error during MQTT connect {e}");
                return;
            }
        };
        let (client, mut events) = MqttClient::connect(options);
        *slot = Some(client);
        let weak = Arc::downgrade(&self.inner);
        let pump = self.spawn(async move {
            while let Some(event) = events.recv().await {
                let Some(inner) = weak.upgrade() else {
                    break;
                };
                MqttController { inner }.on_client_event(event).await;
            }
        });
        if let Some(old) = self.inner.event_pump.lock().unwrap().replace(pump) {
            old.abort();
        }
    }

    async fn on_client_event(&self, event: ClientEvent) {
        match event {
            ClientEvent::Connect => self.on_connect(),
            ClientEvent::Message {
                topic,
                payload,
                retain,
                length,
            } => self.on_message(topic, &payload, retain, length),
            ClientEvent::Error(error) => {
                self.inner.stats.lock().unwrap().errors += 1;
                log_error!("MQTT error: {error}");
                if self.is_initialized() {
                    if let Err(e) = self.set_state(HomieState::Alert).await {
                        log_error!("Error while setting state due to mqtt client error {e}");
                    }
                }
            }
            ClientEvent::Reconnect => {
                self.inner.stats.lock().unwrap().reconnects += 1;
                log_info!("Attempting to reconnect to MQTT broker");
            }
            ClientEvent::Close => self.handle_unclean_disconnect().await,
        }
    }

    /// Publishes the whole tree to a broker that was just reached, then the
    /// values.
    fn on_connect(&self) {
        log_info!("Connected successfully to MQTT broker");
        self.inner.stats.lock().unwrap().connects += 1;
        self.inner.deduplication.lock().unwrap().clear();
        let session = self.session();
        let Some(robot_handle) = session.robot_handle.clone() else {
            return;
        };
        let c = self.clone();
        self.spawn(async move {
            let configured = c
                .reconfigure(HomieState::Ready, || async {
                    session
                        .anchors
                        .topic_reference(reference_id::AVAILABILITY)
                        .post(&c, session.config.state_topic.clone().into())
                        .await;
                    if let Err(e) = robot_handle.configure(&c).await {
                        log_error!("Error while configuring robotHandle {e}");
                    }
                    c.start_autorefresh();
                    log_info!("MQTT configured");
                    Ok(())
                })
                .await;
            if let Err(e) = configured {
                log_error!("Error on MQTT reconfigure {e}");
                return;
            }
            if let Err(e) = c.set_state(HomieState::Ready).await {
                log_error!("Error on MQTT reconfigure state change {e}");
                return;
            }
            // The events are not part of the refresh below.
            c.on_valetudo_events_updated();
            if let Err(e) = robot_handle.refresh(&c).await {
                log_error!("Error during MQTT handle refresh {e}");
            }
        });
    }

    fn on_message(&self, topic: String, payload: &[u8], retain: bool, length: usize) {
        {
            let mut stats = self.inner.stats.lock().unwrap();
            stats.messages_received += 1;
            stats.bytes_received += length as u64;
        }
        let Some(handler) = self
            .inner
            .subscriptions
            .lock()
            .unwrap()
            .get(&topic)
            .cloned()
        else {
            return;
        };
        let message = String::from_utf8_lossy(payload).into_owned();
        if retain {
            log_warn!(
                "Received a retained MQTT message. Most certainly you or the home automation software integration \
                 you are using is sending the MQTT command incorrectly. Please remove the \"retained\" flag to fix this issue. Discarding message. \
                 topic: {topic} message: {message}"
            );
            return;
        }
        let c = self.clone();
        self.spawn(async move {
            if let Err(e) = handler(c, message).await {
                log_error!("Error during handling of incoming MQTT message {e}");
            }
        });
    }

    /// The connection is gone without a goodbye; the broker has published
    /// the last will by now.
    async fn handle_unclean_disconnect(&self) {
        if self.state() == HomieState::Ready {
            log_info!("Connection to MQTT broker closed");
            self.inner.deduplication.lock().unwrap().clear();
        }
        self.stop_autorefresh();
        // Nothing is published without a connection, so this cannot fail.
        let _ = self.set_state(HomieState::Lost).await;
    }

    async fn disconnect(&self) {
        let Some(client) = self.inner.client.lock().unwrap().take() else {
            return;
        };
        log_info!("Disconnecting from the MQTT Broker...");
        // This close is wanted: stop listening for it.
        if let Some(pump) = self.inner.event_pump.lock().unwrap().take() {
            pump.abort();
        }
        if client.end().await {
            log_warn!("Forced MQTT disconnect");
        }
        self.inner.deduplication.lock().unwrap().clear();
        log_info!("Successfully disconnected from the MQTT Broker");
        self.inner.stats.lock().unwrap().disconnects += 1;
    }

    /// Takes the device offline in an orderly way and closes the connection.
    pub async fn shutdown(&self) -> Result<(), String> {
        let Some(client) = self.client() else {
            return Ok(());
        };
        client.disable_reconnect();
        self.stop_autorefresh();
        let robot_handle = self.session().robot_handle;
        self.reconfigure(HomieState::Disconnected, || async {
            if let Some(handle) = &robot_handle {
                handle
                    .deconfigure(self, DeconfigureOptions { unsubscribe: true })
                    .await?;
            }
            Ok(())
        })
        .await?;
        // "lost" is what Home Assistant takes for unavailable (it is also the
        // last will), so it is sent on a clean shutdown as well, right before
        // the "disconnected" that Homie expects.
        self.set_state(HomieState::Lost).await?;
        self.set_state(HomieState::Disconnected).await?;
        self.disconnect().await;
        Ok(())
    }

    // --- state ---

    /// Whether values may be published. The tree may only change while not.
    pub fn is_initialized(&self) -> bool {
        self.state() == HomieState::Ready
    }

    pub fn is_connected(&self) -> bool {
        self.client().is_some_and(|client| client.is_connected())
    }

    async fn set_state(&self, state: HomieState) -> Result<(), String> {
        let previous = self.state();
        if state == previous {
            return Ok(());
        }
        if self.is_connected() {
            let topic = self.session().config.state_topic.clone();
            // QoS 0: waiting for an acknowledgement here could take long.
            self.publish(&topic, state.as_str().into(), QoS::AtMostOnce, true)
                .await
                .map_err(|e| e.to_string())?;
        }
        log_trace!(
            "MQTT State change prev: {} new: {}",
            previous.as_str(),
            state.as_str()
        );
        *self.inner.state.lock().unwrap() = state;
        Ok(())
    }

    fn on_map_updated(&self) {
        let session = self.session();
        if !session.config.enabled || !self.is_initialized() {
            return;
        }
        if let Some(handle) = session.robot_handle {
            handle.map_handle().refresh_detached(self);
        }
    }

    fn on_valetudo_events_updated(&self) {
        let session = self.session();
        if !session.config.enabled || !self.is_initialized() {
            return;
        }
        if let Some(handle) = session.robot_handle {
            handle.valetudo_events_handle().refresh_detached(self);
        }
    }

    fn on_status_attribute_event(&self, attribute: &StateAttribute) {
        if let Some(handle) = self.session().robot_handle {
            handle.on_status_attribute_event(self, attribute);
        }
    }

    /// Puts the device into the `init` state, runs `change`, and moves on to
    /// `target` (or `alert` if the change failed). Homie attributes and the
    /// handle tree may be changed inside `change`.
    pub async fn reconfigure<F, Fut>(&self, target: HomieState, change: F) -> Result<(), String>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<(), String>>,
    {
        let _guard = self.inner.reconfigure_lock.lock().await;
        let previous = self.state();
        let result = async {
            self.set_state(HomieState::Init).await?;
            change().await?;
            // Handles take `ready` as permission to publish, so it must not
            // be entered without a connection.
            let target = if target == HomieState::Ready && !self.is_connected() {
                log_debug!(
                    "Overriding reconfigure target state '{}' with '{}' since we're not connected.",
                    target.as_str(),
                    previous.as_str()
                );
                previous
            } else {
                target
            };
            self.set_state(target).await
        }
        .await;
        if let Err(e) = &result {
            log_error!("MQTT reconfiguration error {e}");
            let _ = self.set_state(HomieState::Alert).await;
        }
        result
    }

    // --- what handles and components ask for ---

    /// Subscribes to topics (QoS 1) and routes their messages to the handlers.
    pub async fn subscribe(&self, topics: Vec<(String, Subscription)>) -> Result<(), String> {
        if topics.is_empty() {
            return Ok(());
        }
        if let Some(client) = self.client() {
            for (topic, _) in &topics {
                match client.subscribe(topic).await {
                    Ok(()) => {}
                    Err(e) if e.is_disconnect() => break,
                    Err(e) => return Err(e.to_string()),
                }
            }
        }
        self.inner.subscriptions.lock().unwrap().extend(topics);
        Ok(())
    }

    /// Drops every subscription, whoever made it.
    pub async fn unsubscribe(&self) -> Result<(), String> {
        let topics: Vec<String> = {
            let subscriptions = self.inner.subscriptions.lock().unwrap();
            subscriptions.keys().cloned().collect()
        };
        if topics.is_empty() {
            return Ok(());
        }
        if let Some(client) = self.client() {
            for topic in &topics {
                match client.unsubscribe(topic).await {
                    Ok(()) => {}
                    Err(e) if e.is_disconnect() => break,
                    Err(e) => return Err(e.to_string()),
                }
            }
        }
        let mut subscriptions = self.inner.subscriptions.lock().unwrap();
        for topic in topics {
            subscriptions.shift_remove(&topic);
        }
        Ok(())
    }

    /// Publishes a handle's value. Failures are logged, not returned.
    pub async fn publish_value(&self, topic: &str, value: Payload, qos: QoS, retain: bool) {
        if let Err(e) = self.publish(topic, value, qos, retain).await {
            if !e.is_disconnect() {
                log_warn!("MQTT publication failed, topic {topic} {e}");
            }
        }
    }

    /// Publishes a handle's Homie attributes (retained, QoS 1). Only possible
    /// while the controller is not ready.
    pub async fn publish_homie_attributes(
        &self,
        base_topic: &str,
        attributes: &[(&'static str, String)],
    ) -> Result<(), String> {
        if self.is_initialized() {
            return Err(
                "Homie attributes may be altered only while the MQTT controller is not initialized"
                    .into(),
            );
        }
        for (name, value) in attributes {
            let topic = format!("{base_topic}/{name}");
            let payload = Payload::Text(value.clone());
            if let Err(e) = self.publish(&topic, payload, QoS::AtLeastOnce, true).await {
                if !e.is_disconnect() {
                    log_warn!("Failed to publish Homie attributes for handle {base_topic}. {e}");
                    return Err(e.to_string());
                }
            }
        }
        Ok(())
    }

    /// Publishes for the Home Assistant controller. Failures are logged.
    pub async fn publish_hass(&self, topic: &str, message: Payload, qos: QoS, retain: bool) {
        if let Err(e) = self.publish(topic, message, qos, retain).await {
            if !e.is_disconnect() {
                log_error!("MQTT publication error: {e}");
            }
        }
    }

    /// The one way out to the broker. Skips payloads the topic already holds,
    /// and drops everything while the connection is stale or gone.
    async fn publish(
        &self,
        topic: &str,
        message: Payload,
        qos: QoS,
        retain: bool,
    ) -> Result<(), super::client::ClientError> {
        let client = self.client();
        if client
            .as_ref()
            .is_some_and(|c| c.buffered_bytes() > MAX_BUFFERED_BYTES)
        {
            log_warn!("Stale MQTT connection detected. Dropping message for {topic}");
            return Ok(());
        }
        let Some(client) = client.filter(|c| c.is_connected()) else {
            log_warn!(
                "Aborting publish to {topic} since we're currently not connected to any MQTT broker"
            );
            return Ok(());
        };
        let changed = self
            .inner
            .deduplication
            .lock()
            .unwrap()
            .update(topic, message.as_bytes());
        if !changed {
            return Ok(());
        }
        {
            let mut stats = self.inner.stats.lock().unwrap();
            stats.messages_sent += 1;
            stats.bytes_sent += message.counted_length();
        }
        client
            .publish(topic, message.into_bytes(), qos, retain)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mqtt::testing::fixture;

    #[test]
    fn configuration_gets_its_defaults() {
        let id = tools::human_readable_system_id();
        let config = InternalConfig::load(&json!({
            "enabled": true,
            "connection": {
                "host": "broker.example",
                "port": 8883,
                "tls": { "enabled": true, "ca": "CA", "ignoreCertificateErrors": true },
                "authentication": {
                    "credentials": { "enabled": true, "username": "user", "password": "pass" },
                    "clientCertificate": { "enabled": true, "certificate": "CERT", "key": "KEY" }
                }
            },
            "identity": { "identifier": "" },
            "customizations": { "topicPrefix": "" },
            "optionalExposedCapabilities": ["KeyLockCapability"]
        }));
        assert!(config.enabled);
        assert_eq!(config.client_id, format!("valetudo_{id}"));
        assert_eq!(config.identifier, id);
        assert_eq!(config.topic_prefix, "valetudo");
        assert_eq!(config.state_topic, format!("valetudo/{id}/$state"));
        assert_eq!(config.optional_exposed_capabilities, ["KeyLockCapability"]);
        assert_eq!(config.credentials, Some(("user".into(), "pass".into())));
        assert_eq!(
            config.tls,
            Some(TlsOptions {
                ca: "CA".into(),
                ignore_certificate_errors: true,
                client_certificate: Some(("CERT".into(), "KEY".into())),
            })
        );
        let options = config.connect_options().unwrap();
        assert_eq!(options.port, 8883);
        assert_eq!(options.will, (config.state_topic.clone(), "lost".into()));

        let config = InternalConfig::load(&json!({
            "enabled": false,
            "connection": { "host": "h", "port": 70000 },
            "identity": { "identifier": "Robo" },
            "customizations": { "topicPrefix": "home/robots" }
        }));
        assert!(!config.enabled);
        assert_eq!(config.state_topic, "home/robots/Robo/$state");
        assert_eq!(config.tls, None);
        assert_eq!(config.credentials, None);
        assert!(config.connect_options().is_err());
    }

    #[tokio::test]
    async fn status_and_properties_for_the_web_server() {
        let fx = fixture(false, &[]);
        assert_eq!(
            fx.controller.status().to_string(),
            concat!(
                r#"{"state":"disconnected","stats":{"messages":{"count":{"received":0,"sent":0},"#,
                r#""bytes":{"received":0,"sent":0}},"connection":{"connects":0,"disconnects":0,"#,
                r#""reconnects":0,"errors":0}}}"#
            )
        );
        assert_eq!(
            fx.controller.config_defaults().to_string(),
            format!(
                r#"{{"identity":{{"identifier":"{}"}},"customizations":{{"topicPrefix":"valetudo"}}}}"#,
                tools::human_readable_system_id()
            )
        );
        let optional = fx.controller.optional_exposable_capabilities();
        assert!(optional.contains(&"ConsumableMonitoringCapability"));
        assert!(optional.contains(&"KeyLockCapability"));
        assert!(!optional.contains(&"BasicControlCapability"));
        assert!(fx.controller.session().robot_handle.is_none());
    }

    #[tokio::test]
    async fn state_changes_without_a_broker() {
        let fx = fixture(true, &[]);
        let c = &fx.controller;
        assert!(!c.is_connected());
        assert!(!c.is_initialized());
        // `ready` is not entered without a connection.
        c.reconfigure(HomieState::Ready, || async { Ok(()) })
            .await
            .unwrap();
        assert_eq!(c.state(), HomieState::Disconnected);
        c.reconfigure(HomieState::Lost, || async { Ok(()) })
            .await
            .unwrap();
        assert_eq!(c.state(), HomieState::Lost);
        // A failed change ends in `alert`.
        let result = c
            .reconfigure(HomieState::Ready, || async { Err("boom".to_string()) })
            .await;
        assert_eq!(result, Err("boom".into()));
        assert_eq!(c.state(), HomieState::Alert);
        // Nothing is published, and nothing is counted, without a connection.
        c.publish_value("a/b", "x".into(), QoS::AtLeastOnce, true)
            .await;
        assert_eq!(c.status()["stats"]["messages"]["count"]["sent"], 0);
    }

    #[tokio::test]
    async fn the_tree_is_rebuilt_when_the_configuration_changes() {
        let fx = fixture(true, &[]);
        let before = fx.controller.session();
        assert_eq!(before.config.state_topic, "valetudo/robot/$state");
        assert!(fx.controller.client().is_some());

        let mut mqtt = fx.config.get("mqtt");
        mqtt["identity"]["identifier"] = json!("other");
        mqtt["customizations"]["topicPrefix"] = json!("home");
        fx.config.set("mqtt", mqtt.clone());
        let mut session = fx.controller.session();
        for _ in 0..100 {
            if session.config.identifier == "other" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
            session = fx.controller.session();
        }
        assert_eq!(session.config.state_topic, "home/other/$state");
        let handle = session.robot_handle.clone().unwrap();
        assert_eq!(handle.base().base_topic, "home/other");
        assert!(!Arc::ptr_eq(&session.anchors, &before.anchors));
        assert_eq!(
            fx.controller.status()["stats"]["connection"]["disconnects"],
            1
        );

        mqtt["enabled"] = json!(false);
        fx.config.set("mqtt", mqtt);
        for _ in 0..100 {
            if fx.controller.session().robot_handle.is_none() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(fx.controller.session().robot_handle.is_none());
        assert!(fx.controller.client().is_none());
        fx.controller.shutdown().await.unwrap();
    }
}
