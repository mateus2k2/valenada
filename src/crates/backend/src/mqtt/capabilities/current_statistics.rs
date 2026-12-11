//! Time and area of the current (or last) cleanup.

use super::{statistics_node, Statistic};
use crate::core::capabilities::CapabilityType;
use crate::mqtt::common::unit;
use crate::mqtt::handles::{HandleContext, NodeMqttHandle};
use crate::mqtt::homeassistant::{anchor_id, device_class, state_class};
use std::sync::Arc;
use valetudo_types::core::DataPointType;

pub fn build(ctx: &HandleContext) -> Option<Arc<NodeMqttHandle>> {
    statistics_node(
        ctx,
        CapabilityType::CurrentStatistics,
        "Current Statistics",
        vec![
            Statistic {
                type_: DataPointType::Time,
                topic_name: "time",
                friendly_name: "Current Statistics Time",
                unit: unit::SECONDS,
                anchor: anchor_id::CURRENT_STATISTICS_TIME,
                sensor: vec![
                    ("unit_of_measurement", unit::SECONDS.into()),
                    ("device_class", device_class::DURATION.into()),
                    ("state_class", state_class::MEASUREMENT.into()),
                ],
            },
            Statistic {
                type_: DataPointType::Area,
                topic_name: "area",
                friendly_name: "Current Statistics Area",
                unit: unit::SQUARE_CENTIMETER,
                anchor: anchor_id::CURRENT_STATISTICS_AREA,
                sensor: vec![
                    ("unit_of_measurement", unit::SQUARE_CENTIMETER.into()),
                    ("device_class", device_class::AREA.into()),
                    ("state_class", state_class::MEASUREMENT.into()),
                ],
            },
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mqtt::capabilities::testing::{autoconf, child, connect_anchors, value};
    use crate::mqtt::handles::MqttHandle;
    use crate::mqtt::testing::{attributes, fixture};

    #[tokio::test]
    async fn figures_are_fetched_on_refresh() {
        let fx = fixture(true, &[]);
        connect_anchors(&fx.controller).await;
        let node = fx.with_context(build).unwrap();
        assert_eq!(
            attributes(&*node).to_string(),
            r#"{"$name":"Current Statistics","$type":"Capability","$properties":"time,area"}"#
        );
        let area = child(&node, "area");
        assert_eq!(
            attributes(&*area).to_string(),
            r#"{"$name":"Current Statistics Area","$datatype":"integer","$settable":"false","$retained":"true","$unit":"cm²"}"#
        );
        assert_eq!(
            autoconf(&*area).to_string(),
            concat!(
                r#"{"state_topic":"valetudo/robot/CurrentStatisticsCapability/area","icon":"mdi:equalizer","#,
                r#""entity_category":"diagnostic","unit_of_measurement":"cm²","device_class":"area","#,
                r#""state_class":"measurement","name":"Current Statistics Area","#,
                r#""default_entity_id":"sensor.valetudo_robot_current_statistics_area"}"#
            )
        );
        // Nothing to publish until a refresh has fetched the figures.
        assert_eq!(value(&fx.controller, &node, "time").await, None);
        node.refresh(&fx.controller).await.unwrap();
        assert_eq!(
            value(&fx.controller, &node, "time").await.as_deref(),
            Some("1440")
        );
        assert_eq!(
            value(&fx.controller, &node, "area").await.as_deref(),
            Some("630000")
        );
    }
}
