//! Fan-speed presets for the S20+ (MIOT siid2/piid8, levels 1..4).

use crate::core::capabilities::preset_selection::{
    PresetSelectionCapability, ValetudoSelectionPreset,
};
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::core::RobotCore;
use crate::robots::b108gl::transport::Transport;
use serde_json::json;
use std::sync::Arc;
use valetudo_types::state::{PresetType, StateAttribute};

pub struct B108glFanSpeed {
    transport: Transport,
    core: Arc<RobotCore>,
    presets: Vec<ValetudoSelectionPreset>,
}

impl B108glFanSpeed {
    pub fn new(transport: Transport, core: Arc<RobotCore>) -> Arc<Self> {
        Arc::new(Self {
            transport,
            core,
            presets: vec![
                ValetudoSelectionPreset::new("low", 1),
                ValetudoSelectionPreset::new("medium", 2),
                ValetudoSelectionPreset::new("high", 3),
                ValetudoSelectionPreset::new("max", 4),
            ],
        })
    }
}

#[async_trait::async_trait]
impl PresetSelectionCapability for B108glFanSpeed {
    fn presets(&self) -> &[ValetudoSelectionPreset] {
        &self.presets
    }
    async fn select_preset(&self, preset: &str) -> CapResult {
        let p = self
            .presets
            .iter()
            .find(|p| p.name == preset)
            .ok_or_else(|| CapabilityError::msg(format!("unknown fan preset {preset}")))?;
        self.transport
            .set_property(2, 8, json!(p.value.clone()))
            .await
            .map_err(CapabilityError::msg)?;
        // Reflect the new preset immediately so the UI does not revert while
        // waiting for the next state poll to read it back from the robot.
        self.core
            .upsert_attribute(StateAttribute::preset(PresetType::FanSpeed, p.name.clone()));
        Ok(())
    }
}
