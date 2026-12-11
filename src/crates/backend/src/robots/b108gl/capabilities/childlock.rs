//! Child lock (Valetudo "key lock") for the S20+ — MIOT siid5/piid1 (bool).

use crate::core::capabilities::simple_toggle::SimpleToggleCapability;
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::robots::b108gl::transport::Transport;
use serde_json::json;
use std::sync::Arc;

pub struct B108glKeyLock {
    transport: Transport,
}

impl B108glKeyLock {
    pub fn new(transport: Transport) -> Arc<Self> {
        Arc::new(Self { transport })
    }
}

#[async_trait::async_trait]
impl SimpleToggleCapability for B108glKeyLock {
    async fn is_enabled(&self) -> CapResult<bool> {
        self.transport
            .get_properties(&[(5, 1)])
            .await
            .map_err(CapabilityError::msg)?;
        // The firmware may report the flag as a bool or as 0/1.
        let enabled = self
            .transport
            .prop(5, 1)
            .map(|v| v.as_bool().unwrap_or_else(|| v.as_i64().is_some_and(|n| n != 0)))
            .unwrap_or(false);
        Ok(enabled)
    }
    async fn enable(&self) -> CapResult {
        self.transport
            .set_property(5, 1, json!(true))
            .await
            .map_err(CapabilityError::msg)?;
        Ok(())
    }
    async fn disable(&self) -> CapResult {
        self.transport
            .set_property(5, 1, json!(false))
            .await
            .map_err(CapabilityError::msg)?;
        Ok(())
    }
}
