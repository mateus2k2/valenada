//! Do Not Disturb (quiet hours) for the S20+ — MIOT service 6.
//!
//! Reverse-engineered (Ghidra, libsweep_iot.so + wifi_app_server):
//!   * siid6/piid3 "dnd-switch" (rw bool) — quiet hours on/off.
//!   * siid6/piid4 "dnd-time"  (rw uint) — start/end packed into one u32:
//!       (start_hour << 24) | (start_min << 16) | (end_hour << 8) | end_min
//!     Confirmed from the report path `update_sweep_dnd_timer`
//!     (`CONCAT22(start_word, end_word)`, each word = hour<<8|min) and the
//!     decode path `set_dnd_time_callback` → `amicro_set_dnd_time` (a 5-byte
//!     SLAM 0x26 command `[0, start_h, start_m, end_h, end_m]`).

use crate::core::capabilities::do_not_disturb::DoNotDisturbCapability;
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::robots::b108gl::transport::Transport;
use serde_json::json;
use std::sync::Arc;
use valetudo_types::core::{ScheduleTime, ValetudoDNDConfiguration};

pub struct B108glDoNotDisturb {
    transport: Transport,
}

impl B108glDoNotDisturb {
    pub fn new(transport: Transport) -> Arc<Self> {
        Arc::new(Self { transport })
    }
}

/// Pack start/end into the siid6/piid4 u32.
fn pack(sh: i64, sm: i64, eh: i64, em: i64) -> u32 {
    let b = |n: i64| (n.clamp(0, 255) as u32) & 0xff;
    (b(sh) << 24) | (b(sm) << 16) | (b(eh) << 8) | b(em)
}

#[async_trait::async_trait]
impl DoNotDisturbCapability for B108glDoNotDisturb {
    async fn get_dnd_configuration(&self) -> CapResult<ValetudoDNDConfiguration> {
        self.transport
            .get_properties(&[(6, 3), (6, 4)])
            .await
            .map_err(CapabilityError::msg)?;

        let enabled = self.transport.prop(6, 3).map(|v| {
            v.as_bool()
                .unwrap_or_else(|| v.as_i64().is_some_and(|n| n != 0))
        });
        let v = self.transport.prop(6, 4).and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        let start = ScheduleTime::new(((v >> 24) & 0xff) as i64, ((v >> 16) & 0xff) as i64);
        let end = ScheduleTime::new(((v >> 8) & 0xff) as i64, (v & 0xff) as i64);
        Ok(ValetudoDNDConfiguration::new(enabled, start, end))
    }

    async fn set_dnd_configuration(&self, config: ValetudoDNDConfiguration) -> CapResult {
        // Fill any field the request omits from the robot's current setting.
        let current = self.get_dnd_configuration().await.ok();
        let cur = |pick: fn(&ValetudoDNDConfiguration) -> Option<i64>| {
            current.as_ref().and_then(pick).unwrap_or(0)
        };
        let sh = config.start.hour.unwrap_or_else(|| cur(|c| c.start.hour));
        let sm = config.start.minute.unwrap_or_else(|| cur(|c| c.start.minute));
        let eh = config.end.hour.unwrap_or_else(|| cur(|c| c.end.hour));
        let em = config.end.minute.unwrap_or_else(|| cur(|c| c.end.minute));

        self.transport
            .set_property(6, 4, json!(pack(sh, sm, eh, em)))
            .await
            .map_err(CapabilityError::msg)?;

        if let Some(enabled) = config.enabled {
            self.transport
                .set_property(6, 3, json!(enabled))
                .await
                .map_err(CapabilityError::msg)?;
        }
        Ok(())
    }
}
