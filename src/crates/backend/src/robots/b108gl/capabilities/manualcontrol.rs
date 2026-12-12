//! Manual (remote) control for the S20+ — MIOT service 6: enter=aiid2,
//! exit=aiid14, up/down/left/right = aiid9/12/10/11, remote-stop=aiid13.
//!
//! The robot does NOT report remote mode in its status (siid2/piid1 stays
//! `docked` while you drive from the dock), so "active" is tracked locally from
//! our own enter/exit calls instead of read back.
//!
//! This robot's remote moves are CONTINUOUS (a direction command keeps the
//! robot going until the next command), but the Valetudo UI samples a held
//! direction every [`SAMPLE_INTERVAL_MS`] and sends nothing on release — so the
//! robot would run on forever. We debounce an auto-stop: every move schedules a
//! `remote-stop` (aiid13) that only fires if no newer move arrives within
//! [`STOP_AFTER_MS`], i.e. the button was let go.

use crate::core::capabilities::manual_control::ManualControlCapability;
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::robots::b108gl::transport::Transport;
use serde_json::json;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use valetudo_types::core::ManualControlMovementCommand as Cmd;

/// The UI samples a held direction every 250 ms; the auto-stop must outlast
/// that (plus jitter) so it only fires after the button is released.
const STOP_AFTER_MS: u64 = 450;

pub struct B108glManualControl {
    transport: Transport,
    active: AtomicBool,
    /// Bumped on every move (and on disable); a scheduled stop only fires when
    /// the generation it captured is still current.
    generation: Arc<AtomicU64>,
}

impl B108glManualControl {
    pub fn new(transport: Transport) -> Arc<Self> {
        Arc::new(Self {
            transport,
            active: AtomicBool::new(false),
            generation: Arc::new(AtomicU64::new(0)),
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
        // Invalidate any pending auto-stop before leaving remote mode.
        self.generation.fetch_add(1, Ordering::SeqCst);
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
        // Bump first so any stop pending from the previous sample is cancelled
        // before this move goes out (no gap in motion while the button is held).
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;

        self.transport
            .action(6, aiid, json!([]))
            .await
            .map_err(CapabilityError::msg)?;

        // Schedule the auto-stop; it fires only if this is still the latest move
        // after STOP_AFTER_MS (i.e. the UI stopped sampling → button released).
        let gen = self.generation.clone();
        let transport = self.transport.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(STOP_AFTER_MS)).await;
            if gen.load(Ordering::SeqCst) == generation {
                let _ = transport.action(6, 13, json!([])).await; // remote-stop
            }
        });
        Ok(())
    }
}
