//! Carpet sensor mode for the S20+ — MIOT siid2/piid20 `carpet-cleaning-method`
//! (0 = adaptive, 1 = avoid carpet, 2 = cross carpet). Mapped onto Valetudo's
//! `CarpetSensorMode`:
//!   - `avoid`  (1) → `Avoid` (drive around carpet)
//!   - `cross`  (2) → `Off`   (go over it, no special handling)
//!   - `adaptive` (0) → `Lift` (the robot decides — the "smart" handling)
//! The robot has no mop-detach hardware, so `Detach` is not offered.

use crate::core::capabilities::carpet_sensor_mode_control::CarpetSensorModeControlCapability;
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::robots::b108gl::transport::Transport;
use serde_json::{json, Value as Json};
use std::sync::Arc;
use valetudo_types::core::CarpetSensorMode;

pub struct B108glCarpetSensorMode {
    transport: Transport,
}

impl B108glCarpetSensorMode {
    pub fn new(transport: Transport) -> Arc<Self> {
        Arc::new(Self { transport })
    }
}

#[async_trait::async_trait]
impl CarpetSensorModeControlCapability for B108glCarpetSensorMode {
    async fn get_mode(&self) -> CapResult<CarpetSensorMode> {
        self.transport
            .get_properties(&[(2, 20)])
            .await
            .map_err(CapabilityError::msg)?;
        Ok(match self.transport.prop_i64(2, 20) {
            Some(1) => CarpetSensorMode::Avoid,
            Some(2) => CarpetSensorMode::Off,
            _ => CarpetSensorMode::Lift, // 0 adaptive (and the safe default)
        })
    }

    async fn set_mode(&self, value: CarpetSensorMode) -> CapResult {
        let raw = match value {
            CarpetSensorMode::Avoid => 1,
            CarpetSensorMode::Off => 2,
            // Lift / Detach → adaptive (the robot has no detach hardware)
            _ => 0,
        };
        self.transport
            .set_property(2, 20, json!(raw))
            .await
            .map_err(CapabilityError::msg)?;
        Ok(())
    }

    fn properties(&self) -> Json {
        json!({
            "supportedModes": [
                CarpetSensorMode::Off,
                CarpetSensorMode::Avoid,
                CarpetSensorMode::Lift,
            ]
        })
    }
}
