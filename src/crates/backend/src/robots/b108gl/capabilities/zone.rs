//! Zone cleaning for the S20+ — MIOT action siid2/aiid9 "set-zone".
//!
//! Reverse-engineered (Ghidra, libsweep_iot.so):
//!   `MiCloudTcp::do_vacuum_action` case 9 → `do_vacuum_set_block_region(0x32, in)`,
//!   which reads the action input `in=[{piid,value}]`, parses the `value` string
//!   as JSON, pulls the `"blocks_region"` array (a flat list of x,y ints, up to 4
//!   points → a quad; its stack buffer is `int[8]`), and sends SLAM command 0x32
//!   (`clean_rect`) — i.e. it both sets the zone and starts cleaning it.
//!
//! Coordinates are robot world-mm = Valetudo cm × 10, same convention as the
//! restriction/segment-edit payloads. The op hits SLAM, so it is slow.

use crate::core::capabilities::zone_cleaning::ZoneCleaningCapability;
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::robots::b108gl::transport::Transport;
use serde_json::json;
use std::sync::Arc;
use valetudo_types::core::ValetudoZone;

pub struct B108glZoneCleaning {
    transport: Transport,
}

impl B108glZoneCleaning {
    pub fn new(transport: Transport) -> Arc<Self> {
        Arc::new(Self { transport })
    }
}

#[async_trait::async_trait]
impl ZoneCleaningCapability for B108glZoneCleaning {
    async fn start(&self, zones: Vec<ValetudoZone>, _iterations: f64) -> CapResult {
        // The robot's set-zone action takes a single quad region and starts
        // immediately; it does not loop, so iterations beyond 1 are ignored
        // (properties() advertises zoneCount/iterationCount max 1).
        let zone = zones
            .into_iter()
            .next()
            .ok_or_else(|| CapabilityError::msg("no zone provided"))?;
        let p = zone.points;
        let mm = |c: f64| (c * 10.0).round() as i64;
        let value = format!(
            r#"{{"blocks_region":[{},{},{},{},{},{},{},{}]}}"#,
            mm(p.p_a.x),
            mm(p.p_a.y),
            mm(p.p_b.x),
            mm(p.p_b.y),
            mm(p.p_c.x),
            mm(p.p_c.y),
            mm(p.p_d.x),
            mm(p.p_d.y),
        );
        self.transport
            .action_slow(2, 9, json!([{ "piid": 1, "value": value }]))
            .await
            .map_err(CapabilityError::msg)?;
        Ok(())
    }
}
