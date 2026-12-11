//! Carpet mode (boost suction on carpet) for the S20+ — MIOT siid6/piid6
//! (carpet-boost, bool). The robot also exposes carpet-clean-method (2/20) and
//! carpet-discriminate (2/21); this toggle drives the boost switch.

use crate::core::capabilities::simple_toggle::SimpleToggleCapability;
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::robots::b108gl::transport::Transport;
use serde_json::json;
use std::sync::Arc;

pub struct B108glCarpetMode {
    transport: Transport,
}

impl B108glCarpetMode {
    pub fn new(transport: Transport) -> Arc<Self> {
        Arc::new(Self { transport })
    }
}

#[async_trait::async_trait]
impl SimpleToggleCapability for B108glCarpetMode {
    async fn is_enabled(&self) -> CapResult<bool> {
        self.transport
            .get_properties(&[(6, 6)])
            .await
            .map_err(CapabilityError::msg)?;
        let enabled = self
            .transport
            .prop(6, 6)
            .map(|v| v.as_bool().unwrap_or_else(|| v.as_i64().is_some_and(|n| n != 0)))
            .unwrap_or(false);
        Ok(enabled)
    }
    async fn enable(&self) -> CapResult {
        self.transport
            .set_property(6, 6, json!(true))
            .await
            .map_err(CapabilityError::msg)?;
        Ok(())
    }
    async fn disable(&self) -> CapResult {
        self.transport
            .set_property(6, 6, json!(false))
            .await
            .map_err(CapabilityError::msg)?;
        Ok(())
    }
}
