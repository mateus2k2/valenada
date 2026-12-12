//! On-device scheduler bridge for the S20+ (a [`NativeTimerBackend`]).
//!
//! The robot runs its own scheduler: the firmware fires scheduled cleans from
//! the SoC RTC — offline, with no cloud and no Valetudo running, and across
//! reboots. This bridge makes Valetudo's timer API read and write it so the UI
//! manages the schedules the robot actually fires.
//!
//! The live schedule is MIOT property siid6/piid5 ("order-clean"), a JSON array
//!   `[{"id":N,"days":<bitmask>,"times":<hour<<8|min>,"on":<bool>,
//!      "room_attrs":[[id,"name",clean_way,suction,water,<bool>], ...]}]`
//! (RE'd by reading the live property; the persisted `/data/mi_robot/order_config`
//! uses a different object layout — this bridge uses the MIOT form end to end).
//! Writes go through service-6 actions a3 add / a4 modify / a5 delete
//! (`do_add/modify/delete_timing_clean`), each `in=[{"piid":1,"value":"<json>"}]`.
//!
//! Time model: `times` is LOCAL (`hour<<8|minute`) and `days` is a weekday
//! bitmask with bit 0 = Sunday; Valetudo timers are UTC with `dow` 0 = Sunday.
//! We convert using the robot's live UTC offset (`date +%z`), shifting the
//! weekday mask when the clock crosses midnight. `id 255` = the whole map.

use crate::core::native_timers::NativeTimerBackend;
use crate::robots::b108gl::transport::Transport;
use serde_json::{json, Map, Value as Json};
use std::sync::Arc;

pub struct B108glNativeTimers {
    transport: Transport,
}

impl B108glNativeTimers {
    pub fn new(transport: Transport) -> Arc<Self> {
        Arc::new(Self { transport })
    }

    /// The robot's live schedule array from siid6/piid5.
    async fn orders(&self) -> Vec<Json> {
        if self.transport.get_properties(&[(6, 5)]).await.is_err() {
            return Vec::new();
        }
        self.transport
            .prop(6, 5)
            .and_then(|v| match v {
                Json::String(s) => serde_json::from_str(&s).ok(),
                Json::Array(_) => Some(v),
                _ => None,
            })
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
    }
}

/// The robot's local offset from UTC in minutes (e.g. -180 for UTC-3), live
/// from the system clock. `local = UTC + offset`.
fn utc_offset_minutes() -> i64 {
    let s = std::process::Command::new("date")
        .arg("+%z")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .unwrap_or_default();
    let s = s.trim();
    if s.len() >= 5 && (s.starts_with('+') || s.starts_with('-')) {
        let sign = if s.starts_with('-') { -1 } else { 1 };
        if let (Ok(h), Ok(m)) = (s[1..3].parse::<i64>(), s[3..5].parse::<i64>()) {
            return sign * (h * 60 + m);
        }
    }
    0
}

#[async_trait::async_trait]
impl NativeTimerBackend for B108glNativeTimers {
    async fn list(&self) -> Result<Map<String, Json>, String> {
        let offset = utc_offset_minutes();
        let mut out = Map::new();
        let orders = self.orders().await;
        crate::log_info!("[b108gl] native timers: {} schedule(s)", orders.len());

        for e in orders {
            let id = e.get("id").and_then(Json::as_i64).unwrap_or(0);
            let enabled = e.get("on").and_then(Json::as_bool).unwrap_or(false);
            let times = e.get("times").and_then(Json::as_i64).unwrap_or(0);
            let (lh, lm) = (times >> 8, times & 0xff);
            let days = e.get("days").and_then(Json::as_i64).unwrap_or(0);

            // local → UTC (may roll the day over)
            let total = lh * 60 + lm - offset;
            let day_shift = total.div_euclid(1440);
            let utc = total.rem_euclid(1440);
            let dow: Vec<Json> = (0..7)
                .filter(|d| days & (1 << d) != 0)
                .map(|d| json!((d + day_shift).rem_euclid(7)))
                .collect();

            // room_attrs: [[id, name, clean_way, suction, water, on], ...]
            let rooms: Vec<i64> = e
                .get("room_attrs")
                .and_then(Json::as_array)
                .into_iter()
                .flatten()
                .filter_map(|r| r.as_array().and_then(|a| a.first()).and_then(Json::as_i64))
                .collect();
            let action = if rooms.is_empty() || rooms.contains(&255) {
                json!({ "type": "full_cleanup", "params": {} })
            } else {
                let ids: Vec<String> = rooms.iter().map(|id| id.to_string()).collect();
                json!({
                    "type": "segment_cleanup",
                    "params": { "segment_ids": ids, "iterations": 1, "custom_order": true }
                })
            };

            out.insert(
                id.to_string(),
                json!({
                    "__class": "ValetudoTimer",
                    "metaData": {},
                    "id": id.to_string(),
                    "enabled": enabled,
                    "dow": dow,
                    "hour": utc / 60,
                    "minute": utc % 60,
                    "action": action,
                    "pre_actions": []
                }),
            );
        }
        Ok(out)
    }

    async fn upsert(&self, timer: &Json) -> Result<(), String> {
        let existing: Vec<i64> = self
            .orders()
            .await
            .iter()
            .filter_map(|o| o.get("id").and_then(Json::as_i64))
            .collect();

        // Reuse the id when editing (list() set it = the robot id); otherwise
        // take the next free small integer.
        let id = match timer.get("id").and_then(Json::as_str).and_then(|s| s.parse::<i64>().ok()) {
            Some(id) if existing.contains(&id) => id,
            _ => (0..).find(|n| !existing.contains(n)).unwrap_or(0),
        };
        let is_modify = existing.contains(&id);

        let enabled = timer.get("enabled") == Some(&Json::Bool(true));
        let uh = timer.get("hour").and_then(Json::as_i64).unwrap_or(0);
        let um = timer.get("minute").and_then(Json::as_i64).unwrap_or(0);
        let offset = utc_offset_minutes();

        // UTC → local (may roll the day over)
        let total = uh * 60 + um + offset;
        let day_shift = total.div_euclid(1440);
        let local = total.rem_euclid(1440);
        let times = ((local / 60) << 8) | (local % 60);

        let mut days = 0i64;
        for d in timer.get("dow").and_then(Json::as_array).into_iter().flatten() {
            if let Some(d) = d.as_i64() {
                days |= 1 << (d - day_shift).rem_euclid(7);
            }
        }

        // room_attrs: [id, name, clean_way, suction, water, on]. Whole map = 255.
        let action = timer.get("action");
        let room_ids: Vec<i64> = if action.and_then(|a| a.get("type")).and_then(Json::as_str)
            == Some("segment_cleanup")
        {
            action
                .and_then(|a| a.get("params"))
                .and_then(|p| p.get("segment_ids"))
                .and_then(Json::as_array)
                .map(|ids| {
                    ids.iter()
                        .filter_map(|v| v.as_str().and_then(|s| s.parse().ok()).or_else(|| v.as_i64()))
                        .collect()
                })
                .filter(|v: &Vec<i64>| !v.is_empty())
                .unwrap_or_else(|| vec![255])
        } else {
            vec![255]
        };
        let room_attrs: Vec<Json> = room_ids
            .iter()
            .map(|&rid| json!([rid, "", 1, 4, 3, true]))
            .collect();

        let order = json!({
            "id": id,
            "days": days,
            "times": times,
            "on": enabled,
            "room_attrs": room_attrs,
        });

        let aiid = if is_modify { 4 } else { 3 };
        let resp = self
            .transport
            .action(6, aiid, json!([{ "piid": 1, "value": order.to_string() }]))
            .await?;
        // The action returns out piid 12 = "-1" when the firmware rejects it.
        let rejected = resp
            .get("result")
            .and_then(|r| r.get("out"))
            .and_then(Json::as_array)
            .is_some_and(|out| {
                out.iter()
                    .any(|o| o.get("value").and_then(Json::as_str) == Some("-1"))
            });
        if rejected {
            return Err("robot rejected the schedule".into());
        }
        Ok(())
    }

    async fn delete(&self, id: &str) -> Result<(), String> {
        let order_id: i64 = id.parse().map_err(|_| format!("bad timer id: {id}"))?;
        self.transport
            .action(6, 5, json!([{ "piid": 1, "value": format!("{{\"id\":{order_id}}}") }]))
            .await
            .map(|_| ())
    }
}
