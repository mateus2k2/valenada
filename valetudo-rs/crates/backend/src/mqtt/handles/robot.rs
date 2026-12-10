//! The Homie device: the root of the tree, with one node per capability and
//! per kind of state attribute, plus the map and the events.

use super::mappings::{capability_handle, is_optional, status_handle, STATUS_ATTRIBUTE_CLASSES};
use super::node::NodeMqttHandle;
use super::{DeconfigureOptions, HandleBase, HandleContext, MqttHandle};
use crate::core::ValetudoRobot;
use crate::events::ValetudoEventStore;
use crate::mqtt::homeassistant::{vacuum, HassAnchorProvider, HassController};
use crate::mqtt::homie::HomieState;
use crate::mqtt::MqttController;
use crate::{log_debug, log_error};
use std::sync::{Arc, Mutex, Weak};
use valetudo_types::state::{AttributeClass, StateAttribute};

pub struct RobotMqttHandleOptions<'a> {
    pub controller: &'a MqttController,
    pub robot: &'a Arc<dyn ValetudoRobot>,
    pub event_store: &'a Arc<ValetudoEventStore>,
    pub anchors: &'a Arc<HassAnchorProvider>,
    pub hass: &'a Arc<HassController>,
    /// The topic prefix, e.g. `valetudo`.
    pub base_topic: &'a str,
    /// The device's identifier.
    pub topic_name: &'a str,
    pub friendly_name: &'a str,
    /// Capability types the user asked to have exposed.
    pub optional_exposed_capabilities: &'a [String],
}

pub struct RobotMqttHandle {
    base: HandleBase,
    robot: Arc<dyn ValetudoRobot>,
    anchors: Arc<HassAnchorProvider>,
    hass: Arc<HassController>,
    map_handle: Arc<NodeMqttHandle>,
    valetudo_events_handle: Arc<NodeMqttHandle>,
    /// State attribute classes that have no node yet. A class gets its node
    /// the first time one of its attributes changes.
    undiscovered: Mutex<Vec<AttributeClass>>,
    me: Weak<Self>,
}

impl RobotMqttHandle {
    pub fn new(options: RobotMqttHandleOptions) -> Arc<Self> {
        let base = HandleBase::new(
            options.base_topic,
            options.topic_name,
            options.friendly_name,
        );
        let ctx = HandleContext {
            controller: options.controller,
            robot: options.robot,
            anchors: options.anchors,
            hass: options.hass,
            parent_topic: &base.base_topic,
        };
        let map_handle = super::map_node::build(&ctx);
        base.register_child(map_handle.clone());
        let valetudo_events_handle = super::valetudo_events_node::build(&ctx, options.event_store);
        base.register_child(valetudo_events_handle.clone());

        for type_ in options.robot.core().capability_types() {
            let exposed = match is_optional(type_) {
                Some(true) => options
                    .optional_exposed_capabilities
                    .iter()
                    .any(|t| t == type_.as_str()),
                Some(false) => true,
                None => false,
            };
            if exposed {
                if let Some(handle) = capability_handle(&ctx, type_) {
                    base.register_child(handle);
                }
            }
        }
        base.attach_home_assistant_component(vacuum::vacuum(&ctx));

        Arc::new_cyclic(|me| Self {
            base,
            robot: options.robot.clone(),
            anchors: options.anchors.clone(),
            hass: options.hass.clone(),
            map_handle,
            valetudo_events_handle,
            undiscovered: Mutex::new(STATUS_ATTRIBUTE_CLASSES.to_vec()),
            me: me.clone(),
        })
    }

    pub fn map_handle(&self) -> &Arc<NodeMqttHandle> {
        &self.map_handle
    }

    pub fn valetudo_events_handle(&self) -> &Arc<NodeMqttHandle> {
        &self.valetudo_events_handle
    }

    /// Adds the node for a state attribute class and publishes the changed
    /// tree, if there is a broker to publish to.
    async fn attach_status_handle(
        &self,
        controller: &MqttController,
        class: AttributeClass,
    ) -> Result<(), String> {
        controller
            .reconfigure(HomieState::Ready, || async {
                if controller.is_initialized() {
                    return Err("New children may only be registered while the MQTT controller is not initialized".to_string());
                }
                let ctx = HandleContext {
                    controller,
                    robot: &self.robot,
                    anchors: &self.anchors,
                    hass: &self.hass,
                    parent_topic: &self.base.base_topic,
                };
                if let Some(handle) = status_handle(&ctx, class) {
                    self.base.register_child(handle);
                }
                if controller.is_connected() {
                    self.deconfigure(controller, DeconfigureOptions { unsubscribe: false })
                        .await?;
                    self.configure(controller).await?;
                } else {
                    log_debug!("Skipping (de)configure on robot status attribute discovery, as we're not connected to MQTT.");
                }
                Ok(())
            })
            .await
    }
}

#[async_trait::async_trait]
impl MqttHandle for RobotMqttHandle {
    fn base(&self) -> &HandleBase {
        &self.base
    }

    fn homie_attributes(&self) -> Vec<(&'static str, String)> {
        // `$state` is the controller's to publish.
        vec![
            ("$homie", "4.0.0".to_owned()),
            ("$name", self.base.friendly_name.clone()),
            ("$nodes", self.base.child_names()),
            ("$extensions", String::new()),
            ("$implementation", "Valetudo".to_owned()),
        ]
    }

    fn on_status_attribute_event(&self, controller: &MqttController, attribute: &StateAttribute) {
        let class = attribute.class();
        let discovered = {
            let mut undiscovered = self.undiscovered.lock().unwrap();
            let before = undiscovered.len();
            undiscovered.retain(|c| *c != class);
            undiscovered.len() != before
        };
        if discovered {
            if let Some(me) = self.me.upgrade() {
                let c = controller.clone();
                controller.spawn(async move {
                    if let Err(e) = me.attach_status_handle(&c, class).await {
                        log_error!("Error in onStatusAttributeEvent {e}");
                    }
                });
            }
        }
        for child in self.base.children() {
            child.on_status_attribute_event(controller, attribute);
        }
    }

    async fn refresh(&self, controller: &MqttController) -> Result<(), String> {
        if let Err(e) = self.robot.poll_state().await {
            log_error!("RobotMQTTHandle: Error while polling the robots state {e}");
        }
        super::refresh(self, controller).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mqtt::testing::{attributes, fixture};
    use valetudo_types::state::DockStatusValue;

    fn nodes(handle: &RobotMqttHandle) -> Vec<String> {
        handle
            .base()
            .children()
            .iter()
            .map(|c| c.base().topic_name.clone())
            .collect()
    }

    #[tokio::test]
    async fn device_has_a_node_per_exposed_capability() {
        let fx = fixture(true, &[]);
        let handle = fx.controller.session().robot_handle.clone().unwrap();
        assert_eq!(handle.base().base_topic, "valetudo/robot");
        let names = nodes(&handle);
        assert_eq!(&names[..2], ["MapData", "ValetudoEvents"]);
        assert!(names.contains(&"BasicControlCapability".to_string()));
        assert!(names.contains(&"FanSpeedControlCapability".to_string()));
        // Optional ones stay out until they are asked for, and capabilities
        // without a handle always do.
        assert!(!names.contains(&"ConsumableMonitoringCapability".to_string()));
        assert!(!names.contains(&"SpeakerVolumeControlCapability".to_string()));
        assert!(!names.contains(&"DoNotDisturbCapability".to_string()));
        let attrs = attributes(&*handle);
        assert_eq!(attrs["$homie"], "4.0.0");
        assert_eq!(attrs["$nodes"], names.join(","));
        assert_eq!(attrs["$extensions"], "");
        assert_eq!(attrs["$implementation"], "Valetudo");
        assert_eq!(handle.base().hass_components().len(), 1);

        let fx = fixture(
            true,
            &[
                "ConsumableMonitoringCapability",
                "SpeakerVolumeControlCapability",
            ],
        );
        let handle = fx.controller.session().robot_handle.clone().unwrap();
        let names = nodes(&handle);
        assert!(names.contains(&"ConsumableMonitoringCapability".to_string()));
        assert!(names.contains(&"SpeakerVolumeControlCapability".to_string()));
    }

    #[tokio::test]
    async fn a_status_node_appears_with_the_first_change_of_its_class() {
        let fx = fixture(true, &[]);
        let handle = fx.controller.session().robot_handle.clone().unwrap();
        let before = nodes(&handle);
        assert!(!before.contains(&"DockStatusStateAttribute".to_string()));
        fx.robot
            .core()
            .upsert_attribute(StateAttribute::dock_status(DockStatusValue::Cleaning));
        for _ in 0..50 {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            if nodes(&handle).len() > before.len() {
                break;
            }
        }
        let after = nodes(&handle);
        assert_eq!(after.len(), before.len() + 1);
        assert_eq!(after.last().unwrap(), "DockStatusStateAttribute");
        // A second change does not add it again.
        fx.robot
            .core()
            .upsert_attribute(StateAttribute::dock_status(DockStatusValue::Idle));
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert_eq!(nodes(&handle).len(), after.len());
    }
}
