//! BasicControl for the S20+ — start / stop / pause / return-to-dock, driven
//! over the MIOT loopback with the action codes RE'd from the stock firmware.

use crate::core::capabilities::basic_control::BasicControlCapability;
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::robots::b108gl::transport::Transport;
use serde_json::json;
use std::sync::Arc;

pub struct B108glBasicControl {
    transport: Transport,
}

impl B108glBasicControl {
    pub fn new(transport: Transport) -> Arc<Self> {
        Arc::new(Self { transport })
    }
}

#[async_trait::async_trait]
impl BasicControlCapability for B108glBasicControl {
    async fn start(&self) -> CapResult {
        // sweep-type = whole-house (siid2/piid4=1), then start-sweep (siid2/aiid1)
        self.transport
            .set_property(2, 4, json!(1))
            .await
            .map_err(CapabilityError::msg)?;
        self.transport
            .action(2, 1, json!([]))
            .await
            .map_err(CapabilityError::msg)?;
        Ok(())
    }

    async fn stop(&self) -> CapResult {
        self.transport
            .action(2, 2, json!([]))
            .await
            .map_err(CapabilityError::msg)?;
        Ok(())
    }

    async fn pause(&self) -> CapResult {
        self.transport
            .action(2, 6, json!([]))
            .await
            .map_err(CapabilityError::msg)?;
        Ok(())
    }

    async fn home(&self) -> CapResult {
        // stop-and-go-charge (siid6/aiid15)
        self.transport
            .action(6, 15, json!([]))
            .await
            .map_err(CapabilityError::msg)?;
        Ok(())
    }
}
