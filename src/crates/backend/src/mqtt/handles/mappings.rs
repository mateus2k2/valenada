//! Which handle goes with which capability type and state attribute class.

use super::node::NodeMqttHandle;
use super::HandleContext;
use crate::core::capabilities::CapabilityType;
use crate::mqtt::{capabilities, status};
use std::sync::Arc;
use valetudo_types::state::AttributeClass;

/// Whether the handle of a capability type is only exposed on request.
/// `None` for types without a handle.
pub fn is_optional(type_: CapabilityType) -> Option<bool> {
    use CapabilityType as T;
    match type_ {
        T::BasicControl
        | T::FanSpeedControl
        | T::GoToLocation
        | T::Locate
        | T::MapSegmentation
        | T::WaterUsageControl
        | T::OperationModeControl
        | T::WifiConfiguration
        | T::ZoneCleaning
        | T::AutoEmptyDockManualTrigger => Some(false),
        T::ConsumableMonitoring
        | T::CurrentStatistics
        | T::TotalStatistics
        | T::SpeakerVolumeControl
        | T::KeyLock
        | T::ObstacleAvoidanceControl
        | T::PetObstacleAvoidanceControl
        | T::CarpetModeControl
        | T::CarpetSensorModeControl => Some(true),
        _ => None,
    }
}

/// Builds the node for a capability type. `None` if the type has no handle
/// or the robot does not have the capability.
pub fn capability_handle(
    ctx: &HandleContext,
    type_: CapabilityType,
) -> Option<Arc<NodeMqttHandle>> {
    use CapabilityType as T;
    match type_ {
        T::BasicControl => capabilities::basic_control::build(ctx),
        T::ConsumableMonitoring => capabilities::consumable_monitoring::build(ctx),
        T::FanSpeedControl | T::WaterUsageControl | T::OperationModeControl => {
            capabilities::preset_selection::build(ctx, type_)
        }
        T::GoToLocation => capabilities::go_to_location::build(ctx),
        T::Locate => capabilities::locate::build(ctx),
        T::MapSegmentation => capabilities::map_segmentation::build(ctx),
        T::WifiConfiguration => capabilities::wifi_configuration::build(ctx),
        T::ZoneCleaning => capabilities::zone_cleaning::build(ctx),
        T::AutoEmptyDockManualTrigger => capabilities::auto_empty_dock_manual_trigger::build(ctx),
        T::CurrentStatistics => capabilities::current_statistics::build(ctx),
        T::TotalStatistics => capabilities::total_statistics::build(ctx),
        T::SpeakerVolumeControl => capabilities::speaker_volume_control::build(ctx),
        T::KeyLock
        | T::ObstacleAvoidanceControl
        | T::PetObstacleAvoidanceControl
        | T::CarpetModeControl => capabilities::simple_toggle::build(ctx, type_),
        T::CarpetSensorModeControl => capabilities::carpet_sensor_mode_control::build(ctx),
        _ => None,
    }
}

/// The state attribute classes that get a node once the robot reports them.
pub const STATUS_ATTRIBUTE_CLASSES: [AttributeClass; 5] = [
    AttributeClass::Attachment,
    AttributeClass::Battery,
    AttributeClass::Status,
    AttributeClass::DockStatus,
    AttributeClass::DockComponent,
];

/// Builds the node for a state attribute class. Preset selections have none:
/// their capabilities publish them.
pub fn status_handle(ctx: &HandleContext, class: AttributeClass) -> Option<Arc<NodeMqttHandle>> {
    Some(match class {
        AttributeClass::Attachment => status::attachment_state::build(ctx),
        AttributeClass::Battery => status::battery_state::build(ctx),
        AttributeClass::Status => status::status_state::build(ctx),
        AttributeClass::DockStatus => status::dock_status_state::build(ctx),
        AttributeClass::DockComponent => status::dock_component_state::build(ctx),
        AttributeClass::PresetSelection => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nine_handles_are_optional_and_ten_are_not() {
        let count = |wanted| {
            CapabilityType::ALL
                .iter()
                .filter(|t| is_optional(**t) == Some(wanted))
                .count()
        };
        assert_eq!(count(true), 9);
        assert_eq!(count(false), 10);
        assert_eq!(is_optional(CapabilityType::DoNotDisturb), None);
    }
}
