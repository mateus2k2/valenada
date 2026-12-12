//! Segment (room) cleaning for the S20+.
//!
//! Segment ids are the map's room grid_ids (3..12). To clean a selection we set
//! sweep-type = room (siid2/piid4 = 8) then invoke start-room-sweep
//! (siid2/aiid13) with `in = [{piid:1, value:"{\"room\":[ids]}"}]`.

use crate::core::capabilities::map_segmentation::{
    MapSegmentationCapability, SegmentActionOptions,
};
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::core::RobotCore;
use crate::robots::b108gl::transport::Transport;
use serde_json::{json, Value as Json};
use std::sync::Arc;
use valetudo_types::map::{ValetudoMap, ValetudoMapSegment};

pub struct B108glMapSegmentation {
    transport: Transport,
    core: Arc<RobotCore>,
}

impl B108glMapSegmentation {
    pub fn new(transport: Transport, core: Arc<RobotCore>) -> Arc<Self> {
        Arc::new(Self { transport, core })
    }
}

#[async_trait::async_trait]
impl MapSegmentationCapability for B108glMapSegmentation {
    fn map(&self) -> Arc<ValetudoMap> {
        self.core.map()
    }

    /// The robot's room-sweep (siid2/aiid13) cleans the rooms in the order the
    /// id list is given (`do_sweep_start_room` stores them in sequence), so we
    /// support a custom cleaning order. Per-room repeat counts are not exposed
    /// by this action, so iterations stays at 1.
    fn properties(&self) -> Json {
        json!({
            "iterationCount": { "min": 1, "max": 1 },
            "customOrderSupport": true
        })
    }

    async fn execute_segment_action(
        &self,
        segments: Vec<ValetudoMapSegment>,
        _options: SegmentActionOptions,
    ) -> CapResult {
        let rooms: Vec<i64> = segments.iter().filter_map(|s| s.id.parse().ok()).collect();
        if rooms.is_empty() {
            return Err(CapabilityError::msg("no valid segment ids"));
        }
        let list = rooms
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let value = format!("{{\"room\":[{list}]}}");

        self.transport
            .set_property(2, 4, json!(8)) // sweep-type = room
            .await
            .map_err(CapabilityError::msg)?;
        self.transport
            .action(2, 13, json!([{ "piid": 1, "value": value }]))
            .await
            .map_err(CapabilityError::msg)?;
        Ok(())
    }
}
