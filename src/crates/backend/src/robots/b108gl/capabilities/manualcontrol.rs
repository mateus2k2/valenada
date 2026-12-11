//! Manual (remote) control for the S20+ — MIOT service 6: enter=aiid2,
//! exit=aiid14, up/down/left/right = aiid9/12/10/11.
//!
//! The robot does NOT report remote mode in its status (siid2/piid1 stays
//! `docked` while you drive from the dock), so "active" is tracked locally from
//! our own enter/exit calls instead of read back.

use crate::core::capabilities::manual_control::ManualControlCapability;
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::robots::b108gl::transport::Transport;
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use valetudo_types::core::ManualControlMovementCommand as Cmd;

pub struct B108glManualControl {
    transport: Transport,
    active: AtomicBool,
}

impl B108glManualControl {
    pub fn new(transport: Transport) -> Arc<Self> {
        Arc::new(Self {
            transport,
            active: AtomicBool::new(false),
        })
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
        self.active.store(true, Ordering::Relaxed);
        Ok(())
    }

    async fn disable_manual_control(&self) -> CapResult {
        self.transport
            .action(6, 14, json!([]))
            .await
            .map_err(CapabilityError::msg)?;
        self.active.store(false, Ordering::Relaxed);
        Ok(())
    }

    async fn manual_control_active(&self) -> CapResult<bool> {
        Ok(self.active.load(Ordering::Relaxed))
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
