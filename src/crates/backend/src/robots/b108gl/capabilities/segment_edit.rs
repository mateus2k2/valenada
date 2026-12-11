//! Edit the room layout on the S20+. Merge (join) is MIOT siid2/aiid12 with a
//! stringified `{"merge_roomids":[grid_ids]}` — DESTRUCTIVE to the segmentation.
//! Split is not supported yet: the `split_point` payload format has not been
//! reverse-engineered, and guessing it could corrupt the map.

use crate::core::capabilities::map_segment_edit::MapSegmentEditCapability;
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::robots::b108gl::transport::Transport;
use serde_json::json;
use std::sync::Arc;
use valetudo_types::core::Coordinate;
use valetudo_types::map::ValetudoMapSegment;

pub struct B108glMapSegmentEdit {
    transport: Transport,
}

impl B108glMapSegmentEdit {
    pub fn new(transport: Transport) -> Arc<Self> {
        Arc::new(Self { transport })
    }
}

#[async_trait::async_trait]
impl MapSegmentEditCapability for B108glMapSegmentEdit {
    async fn join_segments(&self, a: ValetudoMapSegment, b: ValetudoMapSegment) -> CapResult {
        let value = format!("{{\"merge_roomids\":[{},{}]}}", a.id, b.id);
        self.transport
            .action(2, 12, json!([{ "piid": 1, "value": value }]))
            .await
            .map_err(CapabilityError::msg)?;
        Ok(())
    }

    async fn split_segment(
        &self,
        _segment: ValetudoMapSegment,
        _p_a: Coordinate,
        _p_b: Coordinate,
    ) -> CapResult {
        Err(CapabilityError::msg(
            "splitting rooms is not supported on this robot yet",
        ))
    }
}
