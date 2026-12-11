//! Rename rooms (segments) for the S20+. The robot's own `room_name` is
//! cloud-only and empty when running cloud-free, so a rename is kept as a LOCAL
//! override that the map renderer applies. Reversible; changes no robot state.

use crate::core::capabilities::map_segment_rename::MapSegmentRenameCapability;
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::robots::b108gl::map;
use std::sync::Arc;
use valetudo_types::map::ValetudoMapSegment;

pub struct B108glMapSegmentRename;

impl B108glMapSegmentRename {
    pub fn new() -> Arc<Self> {
        Arc::new(Self)
    }
}

#[async_trait::async_trait]
impl MapSegmentRenameCapability for B108glMapSegmentRename {
    async fn rename_segment(&self, segment: ValetudoMapSegment, name: &str) -> CapResult {
        map::set_room_name(&segment.id, name).map_err(CapabilityError::msg)
    }
}
