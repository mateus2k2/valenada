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
