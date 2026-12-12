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
        // Merge is destructive and takes real robot-side time; block on it (25 s)
        // so the UI's "joining" spinner reflects the true duration, like split.
        self.transport
            .action_slow(2, 12, json!([{ "piid": 1, "value": value }]))
            .await
            .map_err(CapabilityError::msg)?;
        Ok(())
    }

    /// Split a room along the line p_a..p_b (MIOT siid2/aiid11): value =
    /// {"split_point":[x0,y0,x1,y1],"room_id":N} with flat mm coords.
    async fn split_segment(
        &self,
        segment: ValetudoMapSegment,
        p_a: Coordinate,
        p_b: Coordinate,
    ) -> CapResult {
        let mm = |c: f64| (c * 10.0).round() as i64;
        let value = format!(
            r#"{{"split_point":[{},{},{},{}],"room_id":{}}}"#,
            mm(p_a.x),
            mm(p_a.y),
            mm(p_b.x),
            mm(p_b.y),
            segment.id
        );
        self.transport
            .action_slow(2, 11, json!([{ "piid": 1, "value": value }]))
            .await
            .map_err(CapabilityError::msg)?;
        Ok(())
    }
}
