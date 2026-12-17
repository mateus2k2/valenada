//! Map reset for the S20+ — MIOT siid7/aiid1 `clean-permanent-map`. Discards the
//! active map; the robot re-maps on the next clean. The firmware runs the full
//! clear path (SLAM + the maplist cache), so this is the same wipe the app does.

use crate::core::capabilities::map_reset::MapResetCapability;
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::robots::b108gl::transport::Transport;
use serde_json::json;
use std::sync::Arc;

pub struct B108glMapReset {
    transport: Transport,
}

impl B108glMapReset {
    pub fn new(transport: Transport) -> Arc<Self> {
        Arc::new(Self { transport })
    }
}

#[async_trait::async_trait]
impl MapResetCapability for B108glMapReset {
    async fn reset(&self) -> CapResult {
        self.transport
            .action(7, 1, json!([]))
            .await
            .map_err(CapabilityError::msg)?;
        Ok(())
    }
}
