//! Locate (find-vacuum) for the S20+ — MIOT siid6/aiid6.

use crate::core::capabilities::locate::LocateCapability;
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::robots::b108gl::transport::Transport;
use serde_json::json;
use std::sync::Arc;

pub struct B108glLocate {
    transport: Transport,
}

impl B108glLocate {
    pub fn new(transport: Transport) -> Arc<Self> {
        Arc::new(Self { transport })
    }
}

#[async_trait::async_trait]
impl LocateCapability for B108glLocate {
    async fn locate(&self) -> CapResult {
        self.transport
            .action(6, 6, json!([]))
            .await
            .map_err(CapabilityError::msg)?;
        Ok(())
    }
}
