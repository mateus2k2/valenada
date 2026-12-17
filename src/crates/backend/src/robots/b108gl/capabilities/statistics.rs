//! Current-cleanup statistics for the S20+: cleaned area (siid2/piid5, in
//! 0.01 m² units → cm²) and elapsed time (siid2/piid6, seconds).

use crate::core::capabilities::statistics::StatisticsCapability;
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::logger;
use crate::robots::b108gl::transport::Transport;
use serde_json::{json, Value as Json};
use std::sync::Arc;
use valetudo_types::core::{DataPointType, ValetudoDataPoint};

pub struct B108glCurrentStatistics {
    transport: Transport,
}

impl B108glCurrentStatistics {
    pub fn new(transport: Transport) -> Arc<Self> {
        Arc::new(Self { transport })
    }
}

#[async_trait::async_trait]
impl StatisticsCapability for B108glCurrentStatistics {
    async fn get_statistics(&self) -> CapResult<Vec<ValetudoDataPoint>> {
        self.transport
            .get_properties(&[(2, 5), (2, 6)])
            .await
            .map_err(CapabilityError::msg)?;
        let now = logger::iso_now();
        let mut out = Vec::new();
        if let Some(area) = self.transport.prop_i64(2, 5) {
            // raw is in 0.01 m² units; Valetudo wants cm² (1 m² = 10_000 cm²).
            out.push(ValetudoDataPoint::new(
                now.clone(),
                DataPointType::Area,
                area as f64 * 100.0,
            ));
        }
        if let Some(time) = self.transport.prop_i64(2, 6) {
            out.push(ValetudoDataPoint::new(
                now.clone(),
                DataPointType::Time,
                time as f64,
            ));
        }
        Ok(out)
    }

    fn properties(&self) -> Json {
        json!({ "availableStatistics": [DataPointType::Area, DataPointType::Time] })
    }
}

/// Lifetime (all-time) statistics for the S20+.
///
/// There is NO MIOT property for totals, but the firmware persists them in a
/// small binary file, `/data/mi_robot/history.data`:
///   - bytes 0..2  = magic `"mi"`
///   - u32 LE @ 8  = file size
///   - u32 LE @ 16 = total clean TIME, seconds
///   - u32 LE @ 20 = total clean AREA, in 0.001 m² units
///   - u32 LE @ 24 = total clean COUNT
///   - then fixed 80-byte per-clean records (ts, time_s, type, area, `mo<unix>`).
/// Reverse-engineered and calibrated live: the last record's time/area matched
/// CurrentStatistics (siid2 piid5/6) exactly (time in s, area ×10 = cm²).
const HISTORY_FILE: &str = "/data/mi_robot/history.data";

pub struct B108glTotalStatistics;

impl B108glTotalStatistics {
    pub fn new() -> Arc<Self> {
        Arc::new(Self)
    }
}

#[async_trait::async_trait]
impl StatisticsCapability for B108glTotalStatistics {
    async fn get_statistics(&self) -> CapResult<Vec<ValetudoDataPoint>> {
        let data = std::fs::read(HISTORY_FILE).map_err(|e| CapabilityError::msg(e.to_string()))?;
        if data.len() < 28 || &data[0..2] != b"mi" {
            return Ok(Vec::new());
        }
        let u32le = |off: usize| {
            u32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]]) as f64
        };
        let total_time_s = u32le(16);
        let total_area_milli_m2 = u32le(20);
        let total_count = u32le(24);
        let now = logger::iso_now();
        Ok(vec![
            // 0.001 m² → cm² (Valetudo area unit, as CurrentStatistics also uses).
            ValetudoDataPoint::new(now.clone(), DataPointType::Area, total_area_milli_m2 * 10.0),
            ValetudoDataPoint::new(now.clone(), DataPointType::Time, total_time_s),
            ValetudoDataPoint::new(now, DataPointType::Count, total_count),
        ])
    }

    fn properties(&self) -> Json {
        json!({
            "availableStatistics": [DataPointType::Area, DataPointType::Time, DataPointType::Count]
        })
    }
}
