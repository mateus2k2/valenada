//! Time, area and number of all cleanups so far.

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
        CapabilityType::TotalStatistics,
        "Total Statistics",
        vec![
            Statistic {
                type_: DataPointType::Time,
                topic_name: "time",
                friendly_name: "Total Statistics Time",
                unit: unit::SECONDS,
                anchor: anchor_id::TOTAL_STATISTICS_TIME,
                sensor: vec![
                    ("unit_of_measurement", unit::SECONDS.into()),
                    ("device_class", device_class::DURATION.into()),
                    ("state_class", state_class::TOTAL_INCREASING.into()),
                ],
            },
            Statistic {
                type_: DataPointType::Area,
                topic_name: "area",
                friendly_name: "Total Statistics Area",
                unit: unit::SQUARE_CENTIMETER,
                anchor: anchor_id::TOTAL_STATISTICS_AREA,
                sensor: vec![
                    ("unit_of_measurement", unit::SQUARE_CENTIMETER.into()),
                    ("device_class", device_class::AREA.into()),
                    ("state_class", state_class::TOTAL_INCREASING.into()),
                ],
            },
            Statistic {
                type_: DataPointType::Count,
                topic_name: "count",
                friendly_name: "Total Statistics Count",
                unit: unit::AMOUNT,
                anchor: anchor_id::TOTAL_STATISTICS_COUNT,
                sensor: vec![("state_class", state_class::TOTAL_INCREASING.into())],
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
    async fn count_has_no_unit_in_home_assistant() {
        let fx = fixture(true, &[]);
        connect_anchors(&fx.controller).await;
        let node = fx.with_context(build).unwrap();
        assert_eq!(
            attributes(&*node).to_string(),
            r#"{"$name":"Total Statistics","$type":"Capability","$properties":"time,area,count"}"#
        );
        let count = child(&node, "count");
        assert_eq!(
            attributes(&*count).to_string(),
            r##"{"$name":"Total Statistics Count","$datatype":"integer","$settable":"false","$retained":"true","$unit":"#"}"##
        );
        assert_eq!(
            autoconf(&*count).to_string(),
            concat!(
                r#"{"state_topic":"valetudo/robot/TotalStatisticsCapability/count","icon":"mdi:equalizer","#,
                r#""entity_category":"diagnostic","state_class":"total_increasing","name":"Total Statistics Count","#,
                r#""default_entity_id":"sensor.valetudo_robot_total_statistics_count"}"#
            )
        );
        node.refresh(&fx.controller).await.unwrap();
        assert!(value(&fx.controller, &node, "count").await.is_some());
        assert!(value(&fx.controller, &node, "time").await.is_some());
    }
}
