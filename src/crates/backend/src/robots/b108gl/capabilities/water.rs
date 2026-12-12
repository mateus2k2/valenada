//! Water-usage (mop water output) presets for the S20+ — MIOT siid2/piid9,
//! enum 0=off, 1=low, 2=med, 3=high.

use crate::core::capabilities::preset_selection::{
    PresetSelectionCapability, ValetudoSelectionPreset,
};
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::core::RobotCore;
use crate::robots::b108gl::transport::Transport;
use serde_json::json;
use std::sync::Arc;
use valetudo_types::state::{intensity, PresetType, StateAttribute};

pub struct B108glWaterUsage {
    transport: Transport,
    core: Arc<RobotCore>,
    presets: Vec<ValetudoSelectionPreset>,
}

impl B108glWaterUsage {
    pub fn new(transport: Transport, core: Arc<RobotCore>) -> Arc<Self> {
        Arc::new(Self {
            transport,
            core,
            presets: vec![
                ValetudoSelectionPreset::new(intensity::OFF, 0),
                ValetudoSelectionPreset::new(intensity::LOW, 1),
                ValetudoSelectionPreset::new(intensity::MEDIUM, 2),
                ValetudoSelectionPreset::new(intensity::HIGH, 3),
            ],
        })
    }
}

#[async_trait::async_trait]
impl PresetSelectionCapability for B108glWaterUsage {
    fn presets(&self) -> &[ValetudoSelectionPreset] {
        &self.presets
    }
    async fn select_preset(&self, preset: &str) -> CapResult {
        let p = self
            .presets
            .iter()
            .find(|p| p.name == preset)
            .ok_or_else(|| CapabilityError::msg(format!("unknown water preset {preset}")))?;
        self.transport
            .set_property(2, 9, json!(p.value.clone()))
            .await
            .map_err(CapabilityError::msg)?;
        self.core
            .upsert_attribute(StateAttribute::preset(PresetType::WaterGrade, p.name.clone()));
        Ok(())
    }
}
