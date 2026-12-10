//! Speaker volume for the S20+ — MIOT siid4/piid2, 0..100 %.

use crate::core::capabilities::speaker_volume_control::SpeakerVolumeControlCapability;
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::robots::b108gl::transport::Transport;
use serde_json::json;
use std::sync::Arc;

pub struct B108glSpeakerVolume {
    transport: Transport,
}

impl B108glSpeakerVolume {
    pub fn new(transport: Transport) -> Arc<Self> {
        Arc::new(Self { transport })
    }
}

#[async_trait::async_trait]
impl SpeakerVolumeControlCapability for B108glSpeakerVolume {
    async fn get_volume(&self) -> CapResult<f64> {
        self.transport
            .get_properties(&[(4, 2)])
            .await
            .map_err(CapabilityError::msg)?;
        Ok(self.transport.prop_i64(4, 2).unwrap_or(0) as f64)
    }

    async fn set_volume(&self, value: f64) -> CapResult {
        let level = (value.round() as i64).clamp(0, 100);
        self.transport
            .set_property(4, 2, json!(level))
            .await
            .map_err(CapabilityError::msg)?;
        Ok(())
    }
}
