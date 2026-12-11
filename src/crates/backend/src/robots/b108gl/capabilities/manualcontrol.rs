//! Manual (remote) control for the S20+ — MIOT service 6: enter=aiid2,
//! exit=aiid14, up/down/left/right = aiid9/12/10/11. "Active" = status 7
//! (remote) at siid2/piid1.

use crate::core::capabilities::manual_control::ManualControlCapability;
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::robots::b108gl::transport::Transport;
use serde_json::json;
use std::sync::Arc;
use valetudo_types::core::ManualControlMovementCommand as Cmd;

pub struct B108glManualControl {
    transport: Transport,
}

impl B108glManualControl {
    pub fn new(transport: Transport) -> Arc<Self> {
        Arc::new(Self { transport })
    }
}

#[async_trait::async_trait]
impl ManualControlCapability for B108glManualControl {
    fn supported_movement_commands(&self) -> Vec<Cmd> {
        vec![
            Cmd::Forward,
            Cmd::Backward,
            Cmd::RotateClockwise,
            Cmd::RotateCounterclockwise,
        ]
    }

    async fn enable_manual_control(&self) -> CapResult {
        self.transport
            .action(6, 2, json!([]))
            .await
            .map_err(CapabilityError::msg)?;
        Ok(())
    }

    async fn disable_manual_control(&self) -> CapResult {
        self.transport
            .action(6, 14, json!([]))
            .await
            .map_err(CapabilityError::msg)?;
        Ok(())
    }

    async fn manual_control_active(&self) -> CapResult<bool> {
        self.transport
            .get_properties(&[(2, 1)])
            .await
            .map_err(CapabilityError::msg)?;
        Ok(self.transport.prop_i64(2, 1) == Some(7))
    }

    async fn manual_control(&self, command: Cmd) -> CapResult {
        let aiid = match command {
            Cmd::Forward => 9,
            Cmd::Backward => 12,
            Cmd::RotateCounterclockwise => 10,
            Cmd::RotateClockwise => 11,
        };
        self.transport
            .action(6, aiid, json!([]))
            .await
            .map_err(CapabilityError::msg)?;
        Ok(())
    }
}
