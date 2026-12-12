//! Start a mapping run on the S20+ — the robot leaves the dock and explores
//! the home to build a fresh map, without cleaning.
//!
//! MIOT action (2,14) "start-build-map" (the firmware's
//! `arobot_dev_slam_rp_cmd_build_map_quick`, reached via `IOT_EVENT_BUILD_MAP`).

use crate::core::capabilities::mapping_pass::MappingPassCapability;
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::robots::b108gl::transport::Transport;
use serde_json::json;
use std::sync::Arc;

pub struct B108glMappingPass {
    transport: Transport,
}

impl B108glMappingPass {
    pub fn new(transport: Transport) -> Arc<Self> {
        Arc::new(Self { transport })
    }
}

#[async_trait::async_trait]
impl MappingPassCapability for B108glMappingPass {
    async fn start_mapping(&self) -> CapResult {
        self.transport
            .action(2, 14, json!([]))
            .await
            .map_err(CapabilityError::msg)?;
        Ok(())
    }
}
