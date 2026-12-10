//! Consumables for the S20+. Each wear part is its own MIOT service, with the
//! remaining service life in percent at piid 2 and a reset action at aiid 1:
//! main brush (8), side brush (9), filter (10), mop cloth (11).

use crate::core::capabilities::consumable_monitoring::{
    mark_events_as_processed, raise_event_if_required, ConsumableMonitoringCapability,
};
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::core::RobotCore;
use crate::robots::b108gl::transport::Transport;
use serde_json::{json, Value as Json};
use std::sync::Arc;
use valetudo_types::core::{
    ConsumableSubType, ConsumableType, ConsumableUnit, ValetudoConsumable,
};

/// (service id, Valetudo type, Valetudo sub-type) for each wear part.
const PARTS: &[(i64, ConsumableType, ConsumableSubType)] = &[
    (8, ConsumableType::Brush, ConsumableSubType::Main),
    (9, ConsumableType::Brush, ConsumableSubType::SideRight),
    (10, ConsumableType::Filter, ConsumableSubType::Main),
    (11, ConsumableType::Mop, ConsumableSubType::Main),
];

pub struct B108glConsumables {
    transport: Transport,
    core: Arc<RobotCore>,
}

impl B108glConsumables {
    pub fn new(transport: Transport, core: Arc<RobotCore>) -> Arc<Self> {
        Arc::new(Self { transport, core })
    }
}

#[async_trait::async_trait]
impl ConsumableMonitoringCapability for B108glConsumables {
    async fn get_consumables(&self) -> CapResult<Vec<ValetudoConsumable>> {
        let props: Vec<(i64, i64)> = PARTS.iter().map(|(s, _, _)| (*s, 2)).collect();
        self.transport
            .get_properties(&props)
            .await
            .map_err(CapabilityError::msg)?;
        let consumables: Vec<_> = PARTS
            .iter()
            .map(|(siid, type_, sub)| {
                let pct = self.transport.prop_i64(*siid, 2).unwrap_or(0) as f64;
                ValetudoConsumable::new(*type_, *sub, pct, ConsumableUnit::Percent)
            })
            .collect();
        raise_event_if_required(&self.core.event_store, &consumables);
        Ok(consumables)
    }

    async fn reset_consumable(&self, type_: &str, sub_type: Option<&str>) -> CapResult {
        let part = PARTS
            .iter()
            .find(|(_, t, s)| t.as_str() == type_ && Some(s.as_str()) == sub_type)
            .ok_or_else(|| CapabilityError::msg("No such consumable"))?;
        self.transport
            .action(part.0, 1, json!([]))
            .await
            .map_err(CapabilityError::msg)?;
        mark_events_as_processed(&self.core.event_store, type_, sub_type);
        Ok(())
    }

    fn properties(&self) -> Json {
        let available: Vec<Json> = PARTS
            .iter()
            .map(|(_, type_, sub)| {
                json!({
                    "type": type_,
                    "subType": sub,
                    "unit": ConsumableUnit::Percent,
                    "maxValue": 100
                })
            })
            .collect();
        json!({ "availableConsumables": available })
    }
}
