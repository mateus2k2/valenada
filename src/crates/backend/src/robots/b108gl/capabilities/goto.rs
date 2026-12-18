//! "Go to location" for the S20+ — **drive to the spot, then clean a small
//! area there** — done in two phases so it works even far from the dock.
//!
//! Why two phases: the firmware's rect/zone clean (`block_region`) can only
//! clean a rectangle the robot can already reach; starting one from the dock to
//! a distant spot fails ("relocation goto clean rects failed"). Room cleaning,
//! however, relocates and navigates reliably. So:
//!   1. Start a clean of the ROOM the tapped point is in (robot relocates and
//!      drives there).
//!   2. Once the robot is inside that room (localized and close), fire the
//!      small-area zone clean at the point — now a short hop, so it succeeds.

use crate::core::capabilities::go_to_location::GoToLocationCapability;
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::core::RobotCore;
use crate::robots::b108gl::transport::Transport;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use valetudo_types::core::ValetudoGoToLocation;
use valetudo_types::map::LayerType;

/// Half-size of the cleaned square, in robot world-mm (20 cm → 40×40 cm).
const HALF_MM: i64 = 200;

pub struct B108glGoToLocation {
    transport: Transport,
    core: Arc<RobotCore>,
    generation: Arc<AtomicU64>,
}

impl B108glGoToLocation {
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

/// The small-area zone-clean payload for a point (Valetudo cm).
fn zone_value(x_cm: f64, y_cm: f64) -> String {
    let (cx, cy) = ((x_cm * 10.0).round() as i64, (y_cm * 10.0).round() as i64);
    let r = HALF_MM;
    format!(
        r#"{{"blocks_region":[{},{},{},{},{},{},{},{}]}}"#,
        cx - r,
        cy - r,
        cx + r,
        cy - r,
        cx + r,
        cy + r,
        cx - r,
        cy + r,
    )
}

#[async_trait::async_trait]
impl GoToLocationCapability for B108glGoToLocation {
    async fn go_to(&self, location: ValetudoGoToLocation) -> CapResult {
        let (gx, gy) = (location.coordinates.x, location.coordinates.y);
        let map = self.core.map();
        let ps = map.pixel_size.max(1) as f64;
        let (tx, ty) = ((gx / ps).round() as i64, (gy / ps).round() as i64);

        // The room (segment) the tapped point is in.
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

        // If the point is already in reach (robot in the same room, or no room
        // info), just send the zone clean directly.
        let robot_room = pose_cm(&self.transport).map(|(cx, cy)| {
            let (px, py) = ((cx / ps).round() as i64, (cy / ps).round() as i64);
            target
                .as_ref()
                .is_some_and(|(_, px_set)| px_set.contains(&(px, py)))
        });
        let direct = target.is_none() || robot_room == Some(true);

        if direct {
            self.transport
                .action_slow(2, 9, json!([{ "piid": 1, "value": zone_value(gx, gy) }]))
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

        // Phase 2: once the robot reaches the room, switch to the small zone.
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
                if let Some((cx, cy)) = pose_cm(&transport) {
                    let (px, py) = ((cx / ps).round() as i64, (cy / ps).round() as i64);
                    let inside = (-2..=2)
                        .any(|dx| (-2..=2).any(|dy| pixels.contains(&(px + dx, py + dy))));
                    if inside {
                        // Robot is in the room now → the zone hop is short.
                        let _ = transport
                            .action_slow(2, 9, json!([{ "piid": 1, "value": zone_value(gx, gy) }]))
                            .await;
                        return;
                    }
                }
            }
        });
        Ok(())
    }
}
