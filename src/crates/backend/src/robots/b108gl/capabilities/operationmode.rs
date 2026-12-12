//! Operation-mode presets for the S20+ — MIOT siid2/piid3 (sweep-mop-type),
//! enum 1=sweep, 2=mop, 3=sweep+mop, 4=sweep-then-mop.

use crate::core::capabilities::preset_selection::{
    PresetSelectionCapability, ValetudoSelectionPreset,
};
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::core::RobotCore;
use crate::robots::b108gl::transport::Transport;
use serde_json::json;
use std::sync::Arc;
use valetudo_types::state::{mode, PresetType, StateAttribute};

pub struct B108glOperationMode {
    transport: Transport,
    core: Arc<RobotCore>,
    presets: Vec<ValetudoSelectionPreset>,
}

impl B108glOperationMode {
    pub fn new(transport: Transport, core: Arc<RobotCore>) -> Arc<Self> {
        Arc::new(Self {
            transport,
            core,
            presets: vec![
                ValetudoSelectionPreset::new(mode::VACUUM, 1),
                ValetudoSelectionPreset::new(mode::MOP, 2),
                ValetudoSelectionPreset::new(mode::VACUUM_AND_MOP, 3),
                ValetudoSelectionPreset::new(mode::VACUUM_THEN_MOP, 4),
            ],
        })
    }
}

#[async_trait::async_trait]
impl PresetSelectionCapability for B108glOperationMode {
    fn presets(&self) -> &[ValetudoSelectionPreset] {
        &self.presets
    }
    async fn select_preset(&self, preset: &str) -> CapResult {
        let p = self
            .presets
            .iter()
            .find(|p| p.name == preset)
            .ok_or_else(|| CapabilityError::msg(format!("unknown operation mode {preset}")))?;
        self.transport
            .set_property(2, 3, json!(p.value.clone()))
            .await
            .map_err(CapabilityError::msg)?;
        self.core
            .upsert_attribute(StateAttribute::preset(PresetType::OperationMode, p.name.clone()));
        Ok(())
    }
}
