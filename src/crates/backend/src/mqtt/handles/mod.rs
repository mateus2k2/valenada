//! The Homie tree: a device handle, node handles below it and property
//! handles below those. Every level is an [`MqttHandle`].

pub mod map_node;
pub mod mappings;
pub mod node;
pub mod property;
pub mod robot;
pub mod valetudo_events_node;

pub use node::{NodeMqttHandle, NodeOptions};
pub use property::{getter, setter, Access, PropertyMqttHandle, PropertyOptions};
pub use robot::RobotMqttHandle;

use super::common::QoS;
use super::controller::Subscription;
use super::homeassistant::{HassAnchorProvider, HassComponent, HassController};
use super::homie::Payload;
use super::MqttController;
use crate::core::ValetudoRobot;
use crate::log_warn;
use std::sync::{Arc, Mutex};
use valetudo_types::state::StateAttribute;

/// What a handle needs to know while it is being built.
#[derive(Clone, Copy)]
pub struct HandleContext<'a> {
    pub controller: &'a MqttController,
    pub robot: &'a Arc<dyn ValetudoRobot>,
    pub anchors: &'a Arc<HassAnchorProvider>,
    pub hass: &'a Arc<HassController>,
    /// The base topic of the handle's parent.
    pub parent_topic: &'a str,
}

impl<'a> HandleContext<'a> {
    /// The same context for the children of the handle at `topic`.
    pub fn below(&self, topic: &'a str) -> Self {
        Self {
            parent_topic: topic,
            ..*self
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeconfigureOptions {
    /// Also drop the broker subscriptions.
    pub unsubscribe: bool,
}

/// The part every handle has: its place in the tree and what hangs below it.
pub struct HandleBase {
    pub topic_name: String,
    pub friendly_name: String,
    /// The full topic of this handle.
    pub base_topic: String,
    children: Mutex<Vec<Arc<dyn MqttHandle>>>,
    hass_components: Mutex<Vec<Arc<HassComponent>>>,
}

impl HandleBase {
    pub fn new(parent_topic: &str, topic_name: &str, friendly_name: &str) -> Self {
        Self {
            topic_name: topic_name.to_owned(),
            friendly_name: friendly_name.to_owned(),
            base_topic: format!("{parent_topic}/{topic_name}"),
            children: Mutex::new(Vec::new()),
            hass_components: Mutex::new(Vec::new()),
        }
    }

    pub fn register_child(&self, child: Arc<dyn MqttHandle>) {
        self.children.lock().unwrap().push(child);
    }

    pub fn children(&self) -> Vec<Arc<dyn MqttHandle>> {
        self.children.lock().unwrap().clone()
    }

    /// The topic names of the children, as `$nodes` and `$properties` list them.
    pub fn child_names(&self) -> String {
        let children = self.children.lock().unwrap();
        let names: Vec<&str> = children
            .iter()
            .map(|c| c.base().topic_name.as_str())
            .collect();
        names.join(",")
    }

    pub fn attach_home_assistant_component(&self, component: Arc<HassComponent>) {
        self.hass_components.lock().unwrap().push(component);
    }

    pub fn hass_components(&self) -> Vec<Arc<HassComponent>> {
        self.hass_components.lock().unwrap().clone()
    }
}

/// One level of the Homie hierarchy.
#[async_trait::async_trait]
pub trait MqttHandle: Send + Sync {
    fn base(&self) -> &HandleBase;

    /// The `$`-attributes published below the base topic, in order.
    fn homie_attributes(&self) -> Vec<(&'static str, String)>;

    fn qos(&self) -> QoS {
        QoS::AtLeastOnce
    }

    /// Whether the value is published retained.
    fn retained(&self) -> bool {
        true
    }

    /// The topics this handle wants to hear from, with their handlers.
    fn interesting_topics(&self) -> Vec<(String, Subscription)> {
        Vec::new()
    }

    /// The payload for the base topic, if the handle has a value to publish.
    async fn get_homie(&self, _controller: &MqttController) -> Option<Payload> {
        None
    }

    /// Tells the handle that a state attribute of the robot changed.
    fn on_status_attribute_event(&self, _controller: &MqttController, _attribute: &StateAttribute) {
    }

    /// Publishes the Homie attributes of this handle and everything below it
    /// and subscribes to its topics. Only possible while the controller is
    /// not ready.
    async fn configure(&self, controller: &MqttController) -> Result<(), String> {
        configure(self, controller).await
    }

    async fn deconfigure(
        &self,
        controller: &MqttController,
        options: DeconfigureOptions,
    ) -> Result<(), String> {
        deconfigure(self, controller, options).await
    }

    /// Publishes the current value of this handle and everything below it.
    async fn refresh(&self, controller: &MqttController) -> Result<(), String> {
        refresh(self, controller).await
    }
}

/// What [`MqttHandle::configure`] does unless a handle adds to it.
pub async fn configure<H: MqttHandle + ?Sized>(
    handle: &H,
    controller: &MqttController,
) -> Result<(), String> {
    if controller.is_initialized() {
        return Err(
            "Handle may only be configured while the MQTT controller is not initialized".into(),
        );
    }
    let base = handle.base();
    controller
        .publish_homie_attributes(&base.base_topic, &handle.homie_attributes())
        .await?;
    controller.subscribe(handle.interesting_topics()).await?;
    for child in base.children() {
        if let Err(e) = child.configure(controller).await {
            log_warn!(
                "MQTT handle {} failed to configure {e}",
                child.base().base_topic
            );
        }
    }
    for component in base.hass_components() {
        if let Err(e) = component.configure(controller).await {
            log_warn!(
                "Hass component {} failed to configure {e}",
                component.autoconf_topic()
            );
        }
    }
    Ok(())
}

/// What [`MqttHandle::deconfigure`] does unless a handle adds to it.
pub async fn deconfigure<H: MqttHandle + ?Sized>(
    handle: &H,
    controller: &MqttController,
    options: DeconfigureOptions,
) -> Result<(), String> {
    if controller.is_initialized() {
        return Err(
            "Handle may only be deconfigured while the MQTT controller is not initialized".into(),
        );
    }
    if options.unsubscribe {
        controller.unsubscribe().await?;
    }
    let base = handle.base();
    for component in base.hass_components() {
        component.deconfigure(controller, options).await?;
    }
    for child in base.children() {
        child.deconfigure(controller, options).await?;
    }
    Ok(())
}

/// What [`MqttHandle::refresh`] does unless a handle adds to it.
pub async fn refresh<H: MqttHandle + ?Sized>(
    handle: &H,
    controller: &MqttController,
) -> Result<(), String> {
    let base = handle.base();
    if controller.is_initialized() {
        if let Some(value) = handle.get_homie(controller).await {
            controller
                .publish_value(&base.base_topic, value, handle.qos(), handle.retained())
                .await;
        }
    }
    for child in base.children() {
        child.refresh(controller).await?;
    }
    for component in base.hass_components() {
        component.refresh(controller).await;
    }
    Ok(())
}
