//! Robot implementations and the factory that picks one from the config.

pub mod b108gl;
pub mod mock;

use crate::config::Configuration;
use crate::core::ValetudoRobot;
use crate::events::ValetudoEventStore;
use crate::log_info;
use serde_json::{json, Value as Json};
use std::sync::Arc;

type Constructor = fn(Arc<Configuration>, Arc<ValetudoEventStore>) -> Arc<dyn ValetudoRobot>;

struct Implementation {
    name: &'static str,
    /// Whether this implementation recognises the host it runs on.
    autodetect: fn() -> bool,
    construct: Constructor,
}

const IMPLEMENTATIONS: &[Implementation] = &[
    Implementation {
        name: "B108glValetudoRobot",
        autodetect: b108gl::autodetect,
        construct: |config, events| b108gl::B108glValetudoRobot::create(config, events),
    },
    Implementation {
        name: "MockValetudoRobot",
        autodetect: || false,
        construct: |config, events| mock::MockValetudoRobot::create(config, events),
    },
];

/// Builds the robot named by `robot.implementation`; `auto` (embedded only)
/// asks each implementation whether it recognises the host.
pub fn create_robot(
    config: Arc<Configuration>,
    events: Arc<ValetudoEventStore>,
) -> Result<Arc<dyn ValetudoRobot>, String> {
    let name = match config.get_path(&["robot", "implementation"]) {
        Json::String(s) => s,
        _ => String::new(),
    };
    let implementation = if name == "auto" {
        if config.get("embedded") != json!(true) {
            return Err("Implementation \"auto\" only works in embedded mode.".into());
        }
        let found = IMPLEMENTATIONS
            .iter()
            .find(|i| (i.autodetect)())
            .ok_or("Couldn't find a suitable ValetudoRobot implementation.")?;
        log_info!("Autodetected {}", found.name);
        found
    } else {
        IMPLEMENTATIONS
            .iter()
            .find(|i| i.name == name)
            .ok_or_else(|| format!("Couldn't find implementation \"{name}\""))?
    };
    Ok((implementation.construct)(config, events))
}
