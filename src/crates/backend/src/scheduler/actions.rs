//! What a timer does: its action, and the pre-actions that run before it.

use crate::core::capabilities::basic_control::BasicControlCapability;
use crate::core::capabilities::map_segmentation::{
    MapSegmentationCapability, SegmentActionOptions,
};
use crate::core::capabilities::preset_selection::PresetSelectionCapability;
use crate::core::capabilities::{segment, CapabilityType};
use crate::core::RobotCore;
use serde_json::Value as Json;
use valetudo_types::timers::{TimerActionType, TimerPreActionType};

/// A timer's action, taken from its stored definition.
#[derive(Clone, Debug, PartialEq)]
pub enum TimerAction {
    FullCleanup,
    SegmentCleanup {
        /// Empty when the definition has no list of ids.
        segment_ids: Vec<String>,
        iterations: Option<f64>,
        custom_order: Option<bool>,
        /// Optional per-segment config (fan/water/clean-type/passes), keyed by
        /// segment id. Passed through to the segmentation capability.
        segment_configs: Option<Json>,
    },
}

impl TimerAction {
    /// The action a stored `action` object describes, if its type is known.
    pub fn from_definition(action: &Json) -> Option<Self> {
        let type_ = action.get("type").and_then(Json::as_str)?;
        match TimerActionType::parse(type_)? {
            TimerActionType::FullCleanup => Some(Self::FullCleanup),
            TimerActionType::SegmentCleanup => {
                let param = |key: &str| action.get("params").and_then(|p| p.get(key));
                let segment_ids = param("segment_ids")
                    .and_then(Json::as_array)
                    .map(|ids| {
                        ids.iter()
                            .map(|id| match id {
                                Json::String(id) => id.clone(),
                                other => other.to_string(),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                Some(Self::SegmentCleanup {
                    segment_ids,
                    iterations: param("iterations").and_then(Json::as_f64),
                    custom_order: param("custom_order").and_then(Json::as_bool),
                    segment_configs: param("segment_configs").cloned(),
                })
            }
        }
    }

    pub async fn run(&self, core: &RobotCore) -> Result<(), String> {
        match self {
            Self::FullCleanup => {
                let Some(capability) =
                    core.capability::<dyn BasicControlCapability>(CapabilityType::BasicControl)
                else {
                    return Err("Robot is missing the BasicControlCapability".into());
                };
                capability.start().await.map_err(|e| e.to_string())
            }
            Self::SegmentCleanup {
                segment_ids,
                iterations,
                custom_order,
                segment_configs,
            } => {
                if segment_ids.is_empty() {
                    return Err("Missing segmentIds".into());
                }
                let Some(capability) = core
                    .capability::<dyn MapSegmentationCapability>(CapabilityType::MapSegmentation)
                else {
                    return Err("Robot is missing the MapSegmentationCapability".into());
                };
                let segments = segment_ids.iter().map(|id| segment(id)).collect();
                // One pass in the robot's own order unless the timer says otherwise.
                let options = SegmentActionOptions {
                    iterations: Some(iterations.unwrap_or(1.0)),
                    custom_order: custom_order.unwrap_or(false),
                    segment_configs: segment_configs.clone(),
                };
                capability
                    .execute_segment_action(segments, options)
                    .await
                    .map_err(|e| e.to_string())
            }
        }
    }
}

/// A pre-action: selecting a preset of one of the preset capabilities.
#[derive(Clone, Debug, PartialEq)]
pub struct TimerPreAction {
    pub capability: CapabilityType,
    pub value: Option<Json>,
}

impl TimerPreAction {
    /// The pre-action a stored definition describes. `Ok(None)` is an
    /// unknown type; `Err` a definition without `params`, on which the
    /// original fails.
    pub fn from_definition(definition: &Json) -> Result<Option<Self>, String> {
        let type_ = match definition {
            Json::Null => return Err("Cannot read properties of null (reading 'type')".into()),
            other => other.get("type").and_then(Json::as_str),
        };
        let capability = match type_.and_then(TimerPreActionType::parse) {
            Some(TimerPreActionType::FanSpeedControl) => CapabilityType::FanSpeedControl,
            Some(TimerPreActionType::WaterUsageControl) => CapabilityType::WaterUsageControl,
            Some(TimerPreActionType::OperationModeControl) => CapabilityType::OperationModeControl,
            None => return Ok(None),
        };
        match definition.get("params") {
            None | Some(Json::Null) => {
                Err("Cannot read properties of undefined (reading 'value')".into())
            }
            Some(params) => Ok(Some(Self {
                capability,
                value: params.get("value").cloned(),
            })),
        }
    }

    pub async fn run(&self, core: &RobotCore) -> Result<(), String> {
        let Some(value) = &self.value else {
            return Err("Missing value".into());
        };
        let Some(capability) = core.capability::<dyn PresetSelectionCapability>(self.capability)
        else {
            return Err(format!("Robot is missing the {}", self.capability));
        };
        // Presets are named by strings; anything else cannot match one.
        let preset = match value {
            Json::String(s) => s.clone(),
            other => other.to_string(),
        };
        capability
            .select_preset(&preset)
            .await
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn actions_are_read_from_definitions() {
        assert_eq!(
            TimerAction::from_definition(&json!({"type": "full_cleanup", "params": {}})),
            Some(TimerAction::FullCleanup)
        );
        assert_eq!(
            TimerAction::from_definition(
                &json!({"type": "segment_cleanup", "params": {"segment_ids": ["7", 15], "iterations": 2}})
            ),
            Some(TimerAction::SegmentCleanup {
                segment_ids: vec!["7".to_string(), "15".to_string()],
                iterations: Some(2.0),
                custom_order: None
            })
        );
        assert_eq!(
            TimerAction::from_definition(&json!({"type": "segment_cleanup"})),
            Some(TimerAction::SegmentCleanup {
                segment_ids: vec![],
                iterations: None,
                custom_order: None
            })
        );
        assert_eq!(
            TimerAction::from_definition(&json!({"type": "dance"})),
            None
        );
        assert_eq!(TimerAction::from_definition(&json!({})), None);
    }

    #[test]
    fn pre_actions_are_read_from_definitions() {
        assert_eq!(
            TimerPreAction::from_definition(
                &json!({"type": "fan_speed_control", "params": {"value": "max"}})
            ),
            Ok(Some(TimerPreAction {
                capability: CapabilityType::FanSpeedControl,
                value: Some(json!("max"))
            }))
        );
        assert_eq!(
            TimerPreAction::from_definition(&json!({"type": "sing", "params": {}})),
            Ok(None)
        );
        assert!(TimerPreAction::from_definition(&json!({"type": "water_usage_control"})).is_err());
        assert!(TimerPreAction::from_definition(&Json::Null).is_err());
    }
}
