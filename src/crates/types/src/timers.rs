//! Timers: clean-ups scheduled by weekday and time of day (UTC).

use crate::state::string_enum;
use crate::{Json, JsonMap, MetaData};
use serde::{Deserialize, Serialize};

string_enum!(
    /// What a timer does when it fires.
    TimerActionType {
        FullCleanup => "full_cleanup",
        SegmentCleanup => "segment_cleanup",
    }
);

string_enum!(
    /// A setting a timer applies before its action.
    TimerPreActionType {
        FanSpeedControl => "fan_speed_control",
        WaterUsageControl => "water_usage_control",
        OperationModeControl => "operation_mode_control",
    }
);

/// A timer's action. `params` holds `segment_ids`, `iterations` and
/// `custom_order` for a segment clean-up and is empty for a full one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TimerAction {
    #[serde(rename = "type")]
    pub type_: String,
    #[serde(default)]
    pub params: JsonMap<String, Json>,
}

/// A pre-action. `params.value` is the preset to select.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TimerPreAction {
    #[serde(rename = "type")]
    pub type_: String,
    #[serde(default)]
    pub params: JsonMap<String, Json>,
}

/// A stored timer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ValetudoTimer {
    #[serde(rename = "__class")]
    pub class: String,
    #[serde(rename = "metaData", default)]
    pub meta_data: MetaData,
    pub id: String,
    pub enabled: bool,
    /// At most 24 characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Days of the week, 0 (Sunday) to 6, ascending.
    pub dow: Vec<u8>,
    pub hour: u8,
    pub minute: u8,
    pub action: TimerAction,
    #[serde(default)]
    pub pre_actions: Vec<TimerPreAction>,
}

impl ValetudoTimer {
    pub const CLASS: &'static str = "ValetudoTimer";
}

/// The body of `GET /api/v2/timers/properties`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TimerProperties {
    #[serde(rename = "supportedActions")]
    pub supported_actions: Vec<TimerActionType>,
    #[serde(rename = "supportedPreActions")]
    pub supported_pre_actions: Vec<TimerPreActionType>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timer_round_trips_in_the_original_key_order() {
        let text = r#"{"__class":"ValetudoTimer","metaData":{},"id":"a","enabled":true,"label":"Morning","dow":[1,2],"hour":8,"minute":15,"action":{"type":"segment_cleanup","params":{"segment_ids":["7"],"iterations":2,"custom_order":true}},"pre_actions":[{"type":"fan_speed_control","params":{"value":"max"}}]}"#;
        let timer: ValetudoTimer = serde_json::from_str(text).unwrap();
        assert_eq!(timer.action.type_, TimerActionType::SegmentCleanup.as_str());
        assert_eq!(timer.pre_actions[0].params["value"], "max");
        assert_eq!(serde_json::to_string(&timer).unwrap(), text);
    }

    #[test]
    fn label_is_optional() {
        let text = r#"{"__class":"ValetudoTimer","metaData":{},"id":"a","enabled":false,"dow":[0],"hour":0,"minute":0,"action":{"type":"full_cleanup","params":{}},"pre_actions":[]}"#;
        let timer: ValetudoTimer = serde_json::from_str(text).unwrap();
        assert_eq!(timer.label, None);
        assert_eq!(serde_json::to_string(&timer).unwrap(), text);
    }
}
