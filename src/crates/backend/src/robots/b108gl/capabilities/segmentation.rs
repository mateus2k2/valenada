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

    // Valetudo preset name -> the robot's room-config integer.
    fn fan_level(name: &str) -> Option<i64> {
        Some(match name {
            "low" => 1,
            "medium" => 2,
            "high" => 3,
            "max" => 4,
            _ => return None,
        })
    }
    fn water_level(name: &str) -> Option<i64> {
        Some(match name {
            "off" => 0,
            "low" => 1,
            "medium" => 2,
            "high" => 3,
            _ => return None,
        })
    }
    fn clean_mode(name: &str) -> Option<i64> {
        Some(match name {
            "vacuum" => 1,
            "mop" => 2,
            "vacuum_and_mop" => 3,
            "vacuum_then_mop" => 4,
            _ => return None,
        })
    }

    /// Apply per-segment cleaning configs before a room sweep. Reads the robot's
    /// current per-room table (`get-room-configs`, siid2/aiid8), overrides the
    /// rooms named in `cfgs` with the timer's choices (fan/water/clean-type/
    /// passes), and writes the full table back (`set-room-clean-configs`,
    /// siid2/aiid10). The firmware then honours these per room on the sweep.
    /// `cfgs` is `{ "<id>": { fanSpeed, waterGrade, operationMode, iterations } }`.
    async fn apply_room_configs(
        &self,
        cfgs: &serde_json::Map<String, Json>,
    ) -> Result<(), String> {
        // get-room-configs returns the WHOLE table regardless of the ids asked.
        let ask = cfgs.keys().cloned().collect::<Vec<_>>().join(",");
        let resp = self
            .transport
            .action(2, 8, json!([{ "piid": 13, "value": format!("{{\"room\":[{ask}]}}") }]))
            .await?;
        let raw = resp
            .get("result")
            .and_then(|r| r.get("out"))
            .and_then(|o| o.get(0))
            .and_then(|e| e.get("value"))
            .and_then(|v| v.as_str())
            .ok_or("get-room-configs returned no table")?;
        let mut table: Json = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        let rows = table
            .get_mut("room_attrs")
            .and_then(|v| v.as_array_mut())
            .ok_or("no room_attrs in table")?;
        let header = rows.first().and_then(|r| r.as_array()).ok_or("bad header")?;
        let col = |name: &str| header.iter().position(|c| c.as_str() == Some(name));
        let (c_id, c_fan, c_water, c_mode, c_times) = (
            col("id").ok_or("no id column")?,
            col("fan_level"),
            col("water_level"),
            col("clean_mode"),
            col("clean_times"),
        );
        for row in rows.iter_mut().skip(1) {
            let Some(arr) = row.as_array_mut() else { continue };
            let Some(id) = arr.get(c_id).and_then(|v| v.as_i64()) else { continue };
            let Some(cfg) = cfgs.get(&id.to_string()).and_then(|c| c.as_object()) else {
                continue;
            };
            let str_of = |k: &str| cfg.get(k).and_then(|v| v.as_str());
            let fan = str_of("fanSpeed").and_then(Self::fan_level);
            let water = str_of("waterGrade").and_then(Self::water_level);
            let mode = str_of("operationMode").and_then(Self::clean_mode);
            let times = cfg
                .get("iterations")
                .and_then(|v| v.as_i64())
                .map(|n| n.clamp(1, 2));
            let mut put = |col: Option<usize>, val: Option<i64>| {
                if let (Some(i), Some(v)) = (col, val) {
                    if i < arr.len() {
                        arr[i] = json!(v);
                    }
                }
            };
            put(c_fan, fan);
            put(c_water, water);
            put(c_mode, mode);
            put(c_times, times);
        }
        let new_val = serde_json::to_string(&table).map_err(|e| e.to_string())?;
        self.transport
            .action(2, 10, json!([{ "piid": 14, "value": new_val }]))
            .await?;
        Ok(())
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
        options: SegmentActionOptions,
    ) -> CapResult {
        let rooms: Vec<i64> = segments.iter().filter_map(|s| s.id.parse().ok()).collect();
        if rooms.is_empty() {
            return Err(CapabilityError::msg("no valid segment ids"));
        }
        // Per-segment config (fan/water/clean-type/passes), from a Valenada timer:
        // write the robot's room-clean configs before the sweep. Best-effort — on
        // failure we still clean, with whatever configs are currently set.
        if let Some(cfgs) = options.segment_configs.as_ref().and_then(|v| v.as_object()) {
            if let Err(e) = self.apply_room_configs(cfgs).await {
                crate::log_warn!(
                    "Per-segment config not applied; cleaning with current room configs: {e}"
                );
            }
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
