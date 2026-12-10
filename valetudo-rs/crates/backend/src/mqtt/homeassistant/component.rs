//! One Home Assistant entity: its discovery payload, its state topics and
//! the command topics it listens on.

use super::anchor::{reference_id, AnchorRole, AnchorType, Template};
use super::controller::HassController;
use crate::mqtt::controller::Subscription;
use crate::mqtt::handles::DeconfigureOptions;
use crate::mqtt::homie::HomieState;
use crate::mqtt::MqttController;
use crate::{log_debug, log_error};
use serde_json::Value as Json;
use std::sync::{Arc, Weak};

pub struct HassComponent {
    hass: Arc<HassController>,
    component_type: &'static str,
    component_id: String,
    /// The entity's own discovery settings; the common ones are added on top.
    autoconf: Vec<(String, Template)>,
    /// State topics below the base topic and what goes to each.
    topics: Option<Template>,
    /// Topics to subscribe to, with their handlers.
    commands: Vec<(String, Subscription)>,
    me: Weak<Self>,
}

impl HassComponent {
    pub fn new(
        hass: &Arc<HassController>,
        component_type: &'static str,
        component_id: String,
        autoconf: Vec<(String, Template)>,
        topics: Option<Template>,
        commands: Vec<(String, Subscription)>,
    ) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            hass: hass.clone(),
            component_type,
            component_id,
            autoconf,
            topics,
            commands,
            me: me.clone(),
        })
    }

    /// The base topic a component with this id publishes its state below.
    pub fn base_topic_for(hass: &HassController, component_id: &str) -> String {
        format!("{}/{component_id}", hass.base_topic())
    }

    pub fn base_topic(&self) -> String {
        Self::base_topic_for(&self.hass, &self.component_id)
    }

    /// The discovery topic Home Assistant watches.
    pub fn autoconf_topic(&self) -> String {
        format!(
            "homeassistant/{}/{}/{}/config",
            self.component_type, self.hass.identifier, self.component_id
        )
    }

    /// The whole discovery payload as a template: the entity's own settings,
    /// then what every entity carries.
    fn autoconf_internal(&self) -> Template {
        let mut members = self.autoconf.clone();
        let common: [(&str, Template); 5] = [
            ("unique_id", self.component_id.clone().into()),
            (
                "availability_topic",
                self.hass
                    .anchors
                    .topic_reference(reference_id::AVAILABILITY)
                    .into(),
            ),
            ("payload_available", HomieState::Ready.as_str().into()),
            // The controller sends "lost" once before it disconnects cleanly.
            ("payload_not_available", HomieState::Lost.as_str().into()),
            ("device", self.hass.autoconf_device_boilerplate().into()),
        ];
        for (key, value) in common {
            match members.iter_mut().find(|(k, _)| k == key) {
                Some(member) => member.1 = value,
                None => members.push((key.to_owned(), value)),
            }
        }
        Template::Object(members)
    }

    /// The discovery payload, once every topic reference in it is known.
    pub fn resolved_autoconf(&self) -> Result<Option<Json>, String> {
        self.autoconf_internal().resolve(AnchorType::Reference)
    }

    fn own_autoconf(&self) -> Template {
        Template::Object(self.autoconf.clone())
    }

    /// Subscribes to the command topics and the anchors, then publishes
    /// whatever can be published already.
    pub async fn configure(&self, controller: &MqttController) -> Result<(), String> {
        controller.subscribe(self.commands.clone()).await?;
        for anchor in self.own_autoconf().anchors() {
            anchor.subscribe(&self.me, AnchorRole::Autoconf);
        }
        for anchor in self.topics.iter().flat_map(Template::anchors) {
            anchor.subscribe(&self.me, AnchorRole::Topics);
        }
        self.refresh_autoconf(controller).await;
        self.refresh(controller).await;
        Ok(())
    }

    pub async fn deconfigure(
        &self,
        controller: &MqttController,
        options: DeconfigureOptions,
    ) -> Result<(), String> {
        if options.unsubscribe {
            controller.unsubscribe().await?;
        }
        for anchor in self.own_autoconf().anchors() {
            anchor.unsubscribe(&self.me, AnchorRole::Autoconf);
        }
        for anchor in self.topics.iter().flat_map(Template::anchors) {
            anchor.unsubscribe(&self.me, AnchorRole::Topics);
        }
        Ok(())
    }

    fn debug_anchors(&self, what: &str, template: Option<&Template>) {
        if !self.hass.debug_anchors {
            return;
        }
        log_debug!(
            "Failed {what} for Hass component of type {} and id {} due to the following unresolved anchors",
            self.component_type,
            self.component_id
        );
        for anchor in template.iter().flat_map(|t| t.anchors()) {
            if anchor.value().is_null() {
                log_debug!(
                    " - type {} subtype {}",
                    match anchor.type_() {
                        AnchorType::Anchor => "anchor",
                        AnchorType::Reference => "topic reference",
                    },
                    anchor.sub_type()
                );
            }
        }
    }

    /// Publishes the discovery payload if it is complete.
    pub async fn refresh_autoconf(&self, controller: &MqttController) {
        match self.resolved_autoconf() {
            Ok(Some(payload)) => {
                self.hass
                    .refresh_autoconf(controller, &self.autoconf_topic(), &payload)
                    .await;
            }
            Ok(None) => self.debug_anchors("autoconf", Some(&self.own_autoconf())),
            Err(e) => log_error!("Error while resolving Hass autoconf: {e}"),
        }
    }

    /// Publishes the state topics if every anchor in them has a value.
    pub async fn refresh(&self, controller: &MqttController) {
        let resolved = match &self.topics {
            Some(topics) => topics.resolve(AnchorType::Anchor),
            None => Ok(None),
        };
        match resolved {
            Ok(Some(Json::Object(topics))) => {
                self.hass
                    .refresh(controller, &self.base_topic(), &topics)
                    .await;
            }
            Ok(_) => self.debug_anchors("refresh", self.topics.as_ref()),
            Err(e) => log_error!("Error while resolving Hass topics: {e}"),
        }
    }
}
