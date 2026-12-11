//! A Homie node: a named group of properties. Nodes for capabilities and
//! state attributes also follow the robot's state: while configured, they
//! publish again whenever an attribute they care about changes.

use super::{DeconfigureOptions, HandleBase, MqttHandle};
use crate::log_error;
use crate::mqtt::{BoxFuture, MqttController};
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use valetudo_types::state::{AttributeMatcher, StateAttribute};

/// Runs before a node publishes its values, e.g. to fetch them from the
/// robot. An error ends the refresh.
pub type RefreshHook =
    Box<dyn Fn(MqttController) -> BoxFuture<'static, Result<(), String>> + Send + Sync>;

/// Wraps an async closure as a [`RefreshHook`].
pub fn refresh_hook<F, Fut>(f: F) -> Option<RefreshHook>
where
    F: Fn(MqttController) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<(), String>> + Send + 'static,
{
    Some(Box::new(move |controller| Box::pin(f(controller))))
}

pub struct NodeOptions<'a> {
    pub parent_topic: &'a str,
    pub topic_name: &'a str,
    pub friendly_name: &'a str,
    /// `$type`: `Capability`, `Status`, `Map` or `Events`.
    pub type_: &'static str,
    /// The state attributes whose changes make this node publish again.
    pub status_attributes: Vec<AttributeMatcher>,
    pub before_refresh: Option<RefreshHook>,
}

pub struct NodeMqttHandle {
    base: HandleBase,
    type_: &'static str,
    status_attributes: Vec<AttributeMatcher>,
    before_refresh: Option<RefreshHook>,
    /// Whether attribute changes currently reach this node (it is configured).
    listening: AtomicBool,
    me: Weak<Self>,
}

impl NodeMqttHandle {
    pub fn new(options: NodeOptions) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            base: HandleBase::new(
                options.parent_topic,
                options.topic_name,
                options.friendly_name,
            ),
            type_: options.type_,
            status_attributes: options.status_attributes,
            before_refresh: options.before_refresh,
            listening: AtomicBool::new(false),
            me: me.clone(),
        })
    }

    pub fn base_topic(&self) -> &str {
        &self.base.base_topic
    }

    pub fn register_child(&self, child: Arc<dyn MqttHandle>) {
        self.base.register_child(child);
    }

    /// Publishes the node's values in a task of its own, if the controller
    /// is ready.
    pub fn refresh_detached(&self, controller: &MqttController) {
        if !controller.is_initialized() {
            return;
        }
        let Some(me) = self.me.upgrade() else {
            return;
        };
        let c = controller.clone();
        controller.spawn(async move {
            if let Err(e) = me.refresh(&c).await {
                log_error!("Error during MQTT handle refresh {e}");
            }
        });
    }
}

#[async_trait::async_trait]
impl MqttHandle for NodeMqttHandle {
    fn base(&self) -> &HandleBase {
        &self.base
    }

    fn homie_attributes(&self) -> Vec<(&'static str, String)> {
        vec![
            ("$name", self.base.friendly_name.clone()),
            ("$type", self.type_.to_owned()),
            ("$properties", self.base.child_names()),
        ]
    }

    fn on_status_attribute_event(&self, controller: &MqttController, attribute: &StateAttribute) {
        if !self.listening.load(Ordering::SeqCst)
            || !self.status_attributes.iter().any(|m| m.matches(attribute))
        {
            return;
        }
        let Some(me) = self.me.upgrade() else {
            return;
        };
        let c = controller.clone();
        controller.spawn(async move {
            if let Err(e) = me.refresh(&c).await {
                log_error!("Error during MqttHandle refresh {e}");
            }
        });
    }

    async fn configure(&self, controller: &MqttController) -> Result<(), String> {
        super::configure(self, controller).await?;
        self.listening.store(true, Ordering::SeqCst);
        Ok(())
    }

    async fn deconfigure(
        &self,
        controller: &MqttController,
        options: DeconfigureOptions,
    ) -> Result<(), String> {
        self.listening.store(false, Ordering::SeqCst);
        super::deconfigure(self, controller, options).await
    }

    async fn refresh(&self, controller: &MqttController) -> Result<(), String> {
        if let Some(hook) = &self.before_refresh {
            hook(controller.clone()).await?;
        }
        super::refresh(self, controller).await
    }
}
