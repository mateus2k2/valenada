//! Zone cleaning for the S20+ — MIOT action siid2/aiid9 "set-zone".
//!
//! Reverse-engineered (Ghidra, libsweep_iot.so):
//!   `MiCloudTcp::do_vacuum_action` case → `do_vacuum_set_block_region`, which
//!   parses the `"blocks_region"` quad from the action input and issues SLAM
//!   command 0x32 (`clean_rect`) — it both sets the zone and starts cleaning it.
//!
//! The catch (confirmed on hardware): `clean_rect` only cleans a rectangle the
//! robot can already REACH. Started from the dock (or far away) the firmware
//! accepts it (returns code 0) and then aborts during execution with a "can't
//! reach the area" fault — it will not relocate across the map for a bare rect.
//! Room cleaning, however, relocates and navigates reliably. So, exactly like
//! go-to, we relocate first: if the zone's centre sits in a room the robot isn't
//! in, start a room clean of that room (the robot localises and drives there),
//! then fire the zone rect once the robot is inside — now a short hop that
//! succeeds. Zones already in reach fire directly.
//!
//! Coordinates are robot world-mm = Valetudo cm × 10, same convention as the
//! restriction/segment-edit payloads. The op hits SLAM, so it is slow.

use crate::core::capabilities::zone_cleaning::ZoneCleaningCapability;
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::core::RobotCore;
use crate::robots::b108gl::transport::Transport;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use valetudo_types::core::ValetudoZone;
use valetudo_types::map::LayerType;

pub struct B108glZoneCleaning {
    transport: Transport,
    core: Arc<RobotCore>,
    /// Bumped on every start; a pending phase-2 fire only runs if its captured
    /// generation is still current (so a newer zone/room request cancels it).
    generation: Arc<AtomicU64>,
}

impl B108glZoneCleaning {
    pub fn new(transport: Transport, core: Arc<RobotCore>) -> Arc<Self> {
        Arc::new(Self {
            transport,
            core,
            generation: Arc::new(AtomicU64::new(0)),
        })
    }
}

/// Robot pose in cm `(x, y)` from siid7/piid4, if parseable.
fn pose_cm(transport: &Transport) -> Option<(f64, f64)> {
    let v = transport.prop(7, 4)?;
    let nums: Vec<f64> = match &v {
        Value::Array(a) => a.iter().filter_map(Value::as_f64).collect(),
        Value::String(s) => serde_json::from_str::<Value>(s)
            .ok()
            .and_then(|o| o.get("position").and_then(|p| p.as_array().cloned()))
            .map(|a| a.iter().filter_map(Value::as_f64).collect())
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    (nums.len() >= 2).then(|| (nums[0] / 10.0, nums[1] / 10.0))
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

        // Zone centre (cm) → map pixel, to find which room it sits in.
        let (cx_cm, cy_cm) = (
            (p.p_a.x + p.p_b.x + p.p_c.x + p.p_d.x) / 4.0,
            (p.p_a.y + p.p_b.y + p.p_c.y + p.p_d.y) / 4.0,
        );
        let map = self.core.map();
        let ps = map.pixel_size.max(1) as f64;
        let (tx, ty) = ((cx_cm / ps).round() as i64, (cy_cm / ps).round() as i64);

        // The room (segment) the zone centre is in, with its pixel set.
        let mut target: Option<(i64, HashSet<(i64, i64)>)> = None;
        for layer in map.layers.iter().filter(|l| l.type_ == LayerType::Segment) {
            // Pixel data is RLE-compressed (`[x, y, count]` runs); `pixels` is empty.
            let mut pixels: HashSet<(i64, i64)> = HashSet::new();
            for run in layer.compressed_pixels.chunks_exact(3) {
                for k in 0..run[2] {
                    pixels.insert((run[0] + k, run[1]));
                }
            }
            if pixels.contains(&(tx, ty)) {
                if let Some(id) = layer
                    .meta_data
                    .get("segmentId")
                    .and_then(Value::as_str)
                    .and_then(|s| s.parse::<i64>().ok())
                {
                    target = Some((id, pixels));
                }
                break;
            }
        }

        // Already in reach (robot in the same room, or no room info): fire directly.
        let robot_in_room = pose_cm(&self.transport).map(|(rx, ry)| {
            let (px, py) = ((rx / ps).round() as i64, (ry / ps).round() as i64);
            target
                .as_ref()
                .is_some_and(|(_, set)| set.contains(&(px, py)))
        });
        let direct = target.is_none() || robot_in_room == Some(true);

        if direct {
            self.transport
                .action_slow(2, 9, json!([{ "piid": 1, "value": value }]))
                .await
                .map_err(CapabilityError::msg)?;
            return Ok(());
        }

        let (room, pixels) = target.unwrap();
        // Phase 1: clean that room so the robot relocates and drives there.
        self.transport
            .set_property(2, 4, json!(8))
            .await
            .map_err(CapabilityError::msg)?;
        self.transport
            .action(2, 13, json!([{ "piid": 1, "value": format!("{{\"room\":[{room}]}}") }]))
            .await
            .map_err(CapabilityError::msg)?;

        // Phase 2: once the robot is inside the room, fire the zone rect — now a
        // short hop that succeeds. Gen-guarded so a newer request cancels this.
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let gen = self.generation.clone();
        let transport = self.transport.clone();
        tokio::spawn(async move {
            for _ in 0..80 {
                tokio::time::sleep(Duration::from_secs(3)).await;
                if gen.load(Ordering::SeqCst) != generation {
                    return;
                }
                let _ = transport.get_properties(&[(7, 4), (2, 1)]).await;
                if let Some((rx, ry)) = pose_cm(&transport) {
                    let (px, py) = ((rx / ps).round() as i64, (ry / ps).round() as i64);
                    let inside = (-2..=2)
                        .any(|dx| (-2..=2).any(|dy| pixels.contains(&(px + dx, py + dy))));
                    if inside {
                        let _ = transport
                            .action_slow(2, 9, json!([{ "piid": 1, "value": value }]))
                            .await;
                        return;
                    }
                }
            }
        });
        Ok(())
    }
}
