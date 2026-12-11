//! The name this instance shows to the outside world.

use crate::config::Configuration;
use crate::core::ValetudoRobot;
use crate::tools;
use serde_json::Value as Json;
use std::sync::{Arc, Mutex};

type Listener = Arc<dyn Fn() + Send + Sync>;

pub struct ValetudoHelper {
    config: Arc<Configuration>,
    robot: Arc<dyn ValetudoRobot>,
    listeners: Mutex<Vec<Listener>>,
}

impl ValetudoHelper {
    pub fn new(config: Arc<Configuration>, robot: Arc<dyn ValetudoRobot>) -> Arc<Self> {
        let helper = Arc::new(Self {
            config: config.clone(),
            robot,
            listeners: Mutex::new(Vec::new()),
        });
        let weak = Arc::downgrade(&helper);
        config.on_update(move |key| {
            if key != "valetudo" {
                return;
            }
            if let Some(helper) = weak.upgrade() {
                let listeners: Vec<Listener> = helper.listeners.lock().unwrap().clone();
                for listener in listeners {
                    listener();
                }
            }
        });
        helper
    }

    fn configured_name(&self) -> String {
        match self
            .config
            .get_path(&["valetudo", "customizations", "friendlyName"])
        {
            Json::String(name) => name,
            _ => String::new(),
        }
    }

    /// Whether the user gave this instance a name.
    pub fn has_friendly_name(&self) -> bool {
        !self.configured_name().is_empty()
    }

    /// The user's name for this instance, or one made of model and system id.
    pub fn friendly_name(&self) -> String {
        let name = self.configured_name();
        if name.is_empty() {
            format!(
                "Valetudo {} {}",
                self.robot.model_name(),
                tools::human_readable_system_id()
            )
        } else {
            name
        }
    }

    /// Calls `listener` whenever the `valetudo` configuration section changes.
    pub fn on_friendly_name_changed(&self, listener: impl Fn() + Send + Sync + 'static) {
        self.listeners.lock().unwrap().push(Arc::new(listener));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::ValetudoEventStore;
    use crate::robots::mock::MockValetudoRobot;
    use serde_json::json;

    #[tokio::test]
    async fn name_falls_back_to_model_and_system_id() {
        let path =
            std::env::temp_dir().join(format!("valetudo-rs-helper-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let config = Arc::new(Configuration::load(path));
        let robot = MockValetudoRobot::create(config.clone(), Arc::new(ValetudoEventStore::new()));
        let helper = ValetudoHelper::new(config.clone(), robot);
        assert!(!helper.has_friendly_name());
        assert_eq!(
            helper.friendly_name(),
            format!(
                "Valetudo MockValetudoRobot {}",
                tools::human_readable_system_id()
            )
        );

        let changes = Arc::new(Mutex::new(0));
        let counter = changes.clone();
        helper.on_friendly_name_changed(move || *counter.lock().unwrap() += 1);
        config.set(
            "valetudo",
            json!({"customizations": {"friendlyName": "Robo"}}),
        );
        config.set("logLevel", json!("info"));
        assert_eq!(*changes.lock().unwrap(), 1);
        assert!(helper.has_friendly_name());
        assert_eq!(helper.friendly_name(), "Robo");
    }
}
