//! Speaker test for the S20+ — MIOT siid6/aiid8 `try-listen`. Plays a short
//! sound so the current speaker volume can be checked.

use crate::core::capabilities::speaker_test::SpeakerTestCapability;
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::robots::b108gl::transport::Transport;
use serde_json::json;
use std::sync::Arc;

pub struct B108glSpeakerTest {
    transport: Transport,
}

impl B108glSpeakerTest {
    pub fn new(transport: Transport) -> Arc<Self> {
        Arc::new(Self { transport })
    }
}

#[async_trait::async_trait]
impl SpeakerTestCapability for B108glSpeakerTest {
    async fn play_test_sound(&self) -> CapResult {
        self.transport
            .action(6, 8, json!([]))
            .await
            .map_err(CapabilityError::msg)?;
        Ok(())
    }
}
