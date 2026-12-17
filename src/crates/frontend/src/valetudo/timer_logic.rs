//! Timer conversion, labels and validation (the logic of
//! `valetudo/timers/*`).
//!
//! Timers are stored and evaluated in UTC and only shown in the browser's
//! time zone. As in the original, the conversion uses the browser's current
//! UTC offset, so timers do not follow daylight saving time.

use crate::api::types::{
    Segment, Timer, TimerAction, TimerPreAction, ValetudoTimerActionType,
    ValetudoTimerPreActionType,
};
use crate::i18n::tr;
use valetudo_types::{Json, JsonMap};

/// Weekdays in display order with their `dow` number (0 is Sunday).
pub const WEEKDAYS: [(&str, u8); 7] = [
    ("Monday", 1),
    ("Tuesday", 2),
    ("Wednesday", 3),
    ("Thursday", 4),
    ("Friday", 5),
    ("Saturday", 6),
    ("Sunday", 0),
];

/// The longest custom label the dialog accepts.
pub const MAX_LABEL_LENGTH: usize = 24;

const DAY_IN_MINUTES: i32 = 24 * 60;

/// "MON" for "Monday".
pub fn weekday_short(label: &str) -> String {
    label.chars().take(3).collect::<String>().to_uppercase()
}

pub fn action_label(action: ValetudoTimerActionType) -> &'static str {
    match action {
        ValetudoTimerActionType::FullCleanup => "Full cleanup",
        ValetudoTimerActionType::SegmentCleanup => "Segment cleanup",
    }
}

/// The checkbox label of a pre-action.
pub fn pre_action_label(pre_action: ValetudoTimerPreActionType) -> &'static str {
    match pre_action {
        ValetudoTimerPreActionType::FanSpeedControl => "Set Fan to",
        ValetudoTimerPreActionType::WaterUsageControl => "Set Water to",
        ValetudoTimerPreActionType::OperationModeControl => "Set Mode to",
    }
}

/// The timer a new one starts from: weekdays at 06:00, full cleanup.
pub fn template() -> Timer {
    Timer {
        id: String::new(),
        enabled: true,
        label: None,
        dow: vec![1, 2, 3, 4, 5],
        hour: 6,
        minute: 0,
        action: TimerAction {
            type_: ValetudoTimerActionType::FullCleanup,
            params: JsonMap::new(),
        },
        pre_actions: None,
    }
}

/// Shifts a timer by `offset_minutes`, moving the weekdays along when the
/// time crosses midnight.
///
/// With JavaScript's `getTimezoneOffset()` (UTC minus local time, in
/// minutes): UTC to local is `-offset`, local to UTC is `+offset`.
pub fn convert_timer(timer: &Timer, offset_minutes: i32) -> Timer {
    let mut converted = timer.clone();
    let mut minutes = i32::from(timer.hour) * 60 + i32::from(timer.minute) + offset_minutes;
    if minutes >= DAY_IN_MINUTES {
        converted.dow = timer.dow.iter().map(|day| (day + 1) % 7).collect();
        minutes -= DAY_IN_MINUTES;
    } else if minutes < 0 {
        converted.dow = timer.dow.iter().map(|day| (day + 6) % 7).collect();
        minutes += DAY_IN_MINUTES;
    }
    // Offsets are less than a day, so one step is enough; stay in range anyway.
    let minutes = minutes.rem_euclid(DAY_IN_MINUTES);
    converted.hour = (minutes / 60) as u8;
    converted.minute = (minutes % 60) as u8;
    converted
}

/// "06:05".
pub fn time_label(hour: u8, minute: u8) -> String {
    format!("{hour:02}:{minute:02}")
}

/// Reads the value of a time input ("06:05", possibly with seconds).
pub fn parse_time_input(value: &str) -> Option<(u8, u8)> {
    let mut parts = value.split(':');
    let hour: u8 = parts.next()?.parse().ok()?;
    let minute: u8 = parts.next()?.parse().ok()?;
    (hour < 24 && minute < 60).then_some((hour, minute))
}

/// The card title: the custom label or "Timer".
pub fn timer_title(timer: &Timer) -> String {
    match timer.label.as_deref() {
        Some(label) if !label.is_empty() => label.to_owned(),
        _ => tr("Timer"),
    }
}

/// How the confirmation dialogs refer to a timer.
pub fn dialog_timer_text(timer: &Timer) -> String {
    match timer.label.as_deref() {
        Some(label) if !label.is_empty() => format!("\"{label}\""),
        _ => tr("this timer"),
    }
}

/// "2 Pre-Actions"; nothing without pre-actions.
pub fn pre_action_summary(timer: &Timer) -> Option<String> {
    let count = timer.pre_actions.as_ref().map_or(0, Vec::len);
    (count > 0).then(|| format!("{count} Pre-Action{}", if count > 1 { "s" } else { "" }))
}

/// Applies the label input: cut to 24 characters, empty means no label.
pub fn label_from_input(input: &str) -> Option<String> {
    let label: String = input.chars().take(MAX_LABEL_LENGTH).collect();
    (!label.is_empty()).then_some(label)
}

/// Selects or deselects a weekday. The last selected day stays selected, as
/// with the original's toggle buttons. Returns whether anything changed.
pub fn toggle_weekday(dow: &mut Vec<u8>, day: u8) -> bool {
    match dow.iter().position(|d| *d == day) {
        Some(_) if dow.len() == 1 => false,
        Some(index) => {
            dow.remove(index);
            true
        }
        None => {
            dow.push(day);
            true
        }
    }
}

// --- action parameters ------------------------------------------------------

/// The `segment_ids` of a segment cleanup.
pub fn segment_ids(params: &JsonMap<String, Json>) -> Vec<String> {
    params
        .get("segment_ids")
        .and_then(Json::as_array)
        .map(|ids| {
            ids.iter()
                .filter_map(|id| id.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// The iteration count of a segment cleanup; 1 when not set.
pub fn iterations(params: &JsonMap<String, Json>) -> u64 {
    params
        .get("iterations")
        .and_then(Json::as_u64)
        .filter(|i| *i > 0)
        .unwrap_or(1)
}

pub fn custom_order(params: &JsonMap<String, Json>) -> bool {
    params
        .get("custom_order")
        .and_then(Json::as_bool)
        .unwrap_or(false)
}

fn set_segment_ids(params: &mut JsonMap<String, Json>, ids: Vec<String>) {
    params.insert(
        "segment_ids".to_owned(),
        Json::Array(ids.into_iter().map(Json::String).collect()),
    );
}

/// Appends a segment to the selection (the order is the cleaning order when
/// "custom order" is on).
pub fn add_segment(params: &mut JsonMap<String, Json>, id: &str) {
    let mut ids = segment_ids(params);
    if !ids.iter().any(|x| x == id) {
        ids.push(id.to_owned());
    }
    set_segment_ids(params, ids);
}

pub fn remove_segment(params: &mut JsonMap<String, Json>, id: &str) {
    let mut ids = segment_ids(params);
    ids.retain(|x| x != id);
    set_segment_ids(params, ids);
    // A deselected segment keeps no per-segment config.
    remove_segment_config(params, id);
}

/// Moves the selected segment at position `from` to position `to`
/// (drag-and-drop reorder). The order is the cleaning order when "custom order"
/// is on.
pub fn move_segment(params: &mut JsonMap<String, Json>, from: usize, to: usize) {
    let mut ids = segment_ids(params);
    if from >= ids.len() || to >= ids.len() || from == to {
        return;
    }
    let id = ids.remove(from);
    ids.insert(to, id);
    set_segment_ids(params, ids);
}

pub fn set_iterations(params: &mut JsonMap<String, Json>, iterations: u64) {
    params.insert("iterations".to_owned(), Json::from(iterations));
}

pub fn set_custom_order(params: &mut JsonMap<String, Json>, custom_order: bool) {
    params.insert("custom_order".to_owned(), Json::Bool(custom_order));
}

// --- per-segment cleaning config --------------------------------------------
//
// Optional overrides stored under `segment_configs`, keyed by the segment id
// as a string:
//
//     "segment_configs": { "<id>": { "fanSpeed": ..., "waterGrade": ...,
//                                     "operationMode": ..., "iterations": ... } }
//
// Each field is optional; omitting one means "use the robot default for that
// room". Only segments with at least one non-default value get an entry, and an
// empty `segment_configs` is dropped entirely.

/// Selectable fan-speed values for a per-segment override.
pub const SEGMENT_FAN_SPEEDS: [&str; 4] = ["low", "medium", "high", "max"];
/// Selectable water-grade values for a per-segment override.
pub const SEGMENT_WATER_GRADES: [&str; 4] = ["off", "low", "medium", "high"];
/// Selectable operation-mode values for a per-segment override.
pub const SEGMENT_OPERATION_MODES: [&str; 4] =
    ["vacuum", "mop", "vacuum_and_mop", "vacuum_then_mop"];
/// Selectable pass counts (iterations) for a per-segment override.
pub const SEGMENT_PASSES: [u64; 2] = [1, 2];

/// The current value of one per-segment config field (e.g. `"fanSpeed"`) as a
/// string, for binding a dropdown. `None` means the field is unset (default).
/// A numeric field such as `"iterations"` comes back as its digits ("1").
pub fn segment_config_field(
    params: &JsonMap<String, Json>,
    id: &str,
    field: &str,
) -> Option<String> {
    match params
        .get("segment_configs")?
        .as_object()?
        .get(id)?
        .as_object()?
        .get(field)?
    {
        Json::String(s) => Some(s.clone()),
        Json::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// Sets or clears one per-segment config field. `value` of `None` clears it;
/// clearing a segment's last field drops its entry, and dropping the last
/// entry drops `segment_configs` so no empty objects are stored.
pub fn set_segment_config_field(
    params: &mut JsonMap<String, Json>,
    id: &str,
    field: &str,
    value: Option<Json>,
) {
    match value {
        Some(value) => {
            let configs = params
                .entry("segment_configs")
                .or_insert_with(|| Json::Object(JsonMap::new()));
            if !configs.is_object() {
                *configs = Json::Object(JsonMap::new());
            }
            let configs = configs.as_object_mut().expect("just ensured object");
            let entry = configs
                .entry(id.to_owned())
                .or_insert_with(|| Json::Object(JsonMap::new()));
            if !entry.is_object() {
                *entry = Json::Object(JsonMap::new());
            }
            entry
                .as_object_mut()
                .expect("just ensured object")
                .insert(field.to_owned(), value);
        }
        None => {
            let Some(configs) = params
                .get_mut("segment_configs")
                .and_then(Json::as_object_mut)
            else {
                return;
            };
            if let Some(entry) = configs.get_mut(id).and_then(Json::as_object_mut) {
                entry.remove(field);
                if entry.is_empty() {
                    configs.remove(id);
                }
            }
            if configs.is_empty() {
                params.remove("segment_configs");
            }
        }
    }
}

/// Drops a segment's whole per-segment config (used when it is deselected).
pub fn remove_segment_config(params: &mut JsonMap<String, Json>, id: &str) {
    if let Some(configs) = params
        .get_mut("segment_configs")
        .and_then(Json::as_object_mut)
    {
        configs.remove(id);
        if configs.is_empty() {
            params.remove("segment_configs");
        }
    }
}

/// Whether the action can be saved. A segment cleanup needs at least one
/// segment and must not ask for zero iterations.
pub fn is_valid_action(action: &TimerAction) -> bool {
    match action.type_ {
        ValetudoTimerActionType::FullCleanup => true,
        ValetudoTimerActionType::SegmentCleanup => {
            let has_segments = action
                .params
                .get("segment_ids")
                .and_then(Json::as_array)
                .is_some_and(|ids| !ids.is_empty());
            // The original's `iterations ?? 1 > 0`: unset is fine, a falsy
            // value is not.
            let iterations_ok = match action.params.get("iterations") {
                None | Some(Json::Null) => true,
                Some(Json::Number(n)) => n.as_f64().is_some_and(|n| n != 0.0),
                Some(Json::Bool(b)) => *b,
                Some(Json::String(s)) => !s.is_empty(),
                Some(_) => true,
            };
            has_segments && iterations_ok
        }
    }
}

/// The name shown for a segment id.
pub fn segment_label(segments: &[Segment], id: &str) -> String {
    segments
        .iter()
        .find(|s| s.id == id)
        .and_then(|s| s.name.clone())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| format!("{}: {id}", tr("Unnamed segment")))
}

/// "1 Iteration", "2 Iterations".
pub fn iteration_label(count: u64) -> String {
    format!(
        "{count} {}",
        if count == 1 {
            tr("Iteration")
        } else {
            tr("Iterations")
        }
    )
}

// --- pre-actions ------------------------------------------------------------

/// The preset a pre-action of this type is set to, if the timer has one.
pub fn pre_action_value(timer: &Timer, type_: ValetudoTimerPreActionType) -> Option<String> {
    timer
        .pre_actions
        .as_ref()?
        .iter()
        .find(|p| p.type_ == type_)
        .map(|p| {
            p.params
                .get("value")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_owned()
        })
}

/// Sets or removes the pre-action of one type. It is only kept when it is
/// enabled and `value` is one of the presets the robot offers.
pub fn set_pre_action(
    timer: &mut Timer,
    type_: ValetudoTimerPreActionType,
    enabled: bool,
    value: &str,
    available: &[String],
) {
    let mut pre_actions = timer.pre_actions.take().unwrap_or_default();
    pre_actions.retain(|p| p.type_ != type_);
    if enabled && available.iter().any(|p| p == value) {
        let mut params = JsonMap::new();
        params.insert("value".to_owned(), Json::String(value.to_owned()));
        pre_actions.push(TimerPreAction { type_, params });
    }
    timer.pre_actions = Some(pre_actions);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timer(dow: &[u8], hour: u8, minute: u8) -> Timer {
        Timer {
            dow: dow.to_vec(),
            hour,
            minute,
            ..template()
        }
    }

    #[test]
    fn conversion_within_the_day() {
        // UTC+2 (offset -120): 06:00 UTC is 08:00 local.
        let local = convert_timer(&timer(&[1, 2], 6, 0), 120);
        assert_eq!(
            (local.hour, local.minute, local.dow.as_slice()),
            (8, 0, &[1, 2][..])
        );
        let utc = convert_timer(&local, -120);
        assert_eq!(
            (utc.hour, utc.minute, utc.dow.as_slice()),
            (6, 0, &[1, 2][..])
        );
        // Half-hour zones.
        let local = convert_timer(&timer(&[3], 10, 45), 330);
        assert_eq!((local.hour, local.minute), (16, 15));
        // No offset.
        assert_eq!(convert_timer(&timer(&[0], 23, 59), 0), timer(&[0], 23, 59));
    }

    #[test]
    fn conversion_across_midnight_shifts_weekdays() {
        // 23:30 UTC on Saturday and Sunday is 01:30 the next day at UTC+2.
        let local = convert_timer(&timer(&[6, 0], 23, 30), 120);
        assert_eq!((local.hour, local.minute), (1, 30));
        assert_eq!(local.dow, [0, 1]);
        // 01:00 UTC on Sunday and Monday is 20:00 the day before at UTC-5.
        let local = convert_timer(&timer(&[0, 1], 1, 0), -300);
        assert_eq!((local.hour, local.minute), (20, 0));
        assert_eq!(local.dow, [6, 0]);
        // Exactly midnight counts as the next day.
        let local = convert_timer(&timer(&[5], 22, 0), 120);
        assert_eq!(
            (local.hour, local.minute, local.dow.as_slice()),
            (0, 0, &[6][..])
        );
        // Everything but the schedule is kept.
        let mut t = timer(&[1], 12, 0);
        t.id = "abc".to_owned();
        t.label = Some("Morning".to_owned());
        t.enabled = false;
        let c = convert_timer(&t, -720);
        assert_eq!(
            (c.id.as_str(), c.label.as_deref(), c.enabled),
            ("abc", Some("Morning"), false)
        );
        assert_eq!((c.hour, c.dow.as_slice()), (0, &[1][..]));
    }

    #[test]
    fn conversion_round_trips_for_every_offset() {
        for offset in (-14 * 60..=14 * 60).step_by(15) {
            for (hour, minute) in [(0, 0), (0, 1), (6, 0), (12, 30), (23, 59)] {
                let original = timer(&[0, 3, 6], hour, minute);
                let there = convert_timer(&original, offset);
                assert!(there.hour < 24 && there.minute < 60);
                assert!(there.dow.iter().all(|d| *d < 7));
                assert_eq!(convert_timer(&there, -offset), original, "offset {offset}");
            }
        }
    }

    #[test]
    fn labels_and_inputs() {
        assert_eq!(time_label(6, 5), "06:05");
        assert_eq!(parse_time_input("06:05"), Some((6, 5)));
        assert_eq!(parse_time_input("23:59:30"), Some((23, 59)));
        assert_eq!(parse_time_input(""), None);
        assert_eq!(parse_time_input("24:00"), None);
        assert_eq!(parse_time_input("ab:cd"), None);
        assert_eq!(weekday_short("Wednesday"), "WED");

        let mut t = template();
        assert_eq!(timer_title(&t), "Timer");
        assert_eq!(dialog_timer_text(&t), "this timer");
        assert_eq!(pre_action_summary(&t), None);
        t.label = label_from_input("Kitchen after breakfast, every day");
        assert_eq!(t.label.as_deref(), Some("Kitchen after breakfast,"));
        assert_eq!(timer_title(&t), "Kitchen after breakfast,");
        assert_eq!(dialog_timer_text(&t), "\"Kitchen after breakfast,\"");
        assert_eq!(label_from_input(""), None);
        // Counted in characters, not bytes.
        assert_eq!(
            label_from_input(&"ä".repeat(30)).unwrap().chars().count(),
            24
        );

        set_pre_action(
            &mut t,
            ValetudoTimerPreActionType::FanSpeedControl,
            true,
            "max",
            &["low".to_owned(), "max".to_owned()],
        );
        assert_eq!(pre_action_summary(&t).as_deref(), Some("1 Pre-Action"));
        set_pre_action(
            &mut t,
            ValetudoTimerPreActionType::WaterUsageControl,
            true,
            "low",
            &["low".to_owned()],
        );
        assert_eq!(pre_action_summary(&t).as_deref(), Some("2 Pre-Actions"));
    }

    #[test]
    fn weekday_selection_keeps_one_day() {
        let mut dow = vec![1, 2];
        assert!(toggle_weekday(&mut dow, 2));
        assert_eq!(dow, [1]);
        assert!(!toggle_weekday(&mut dow, 1));
        assert_eq!(dow, [1]);
        assert!(toggle_weekday(&mut dow, 0));
        assert_eq!(dow, [1, 0]);
    }

    #[test]
    fn action_validation() {
        let mut action = template().action;
        assert!(is_valid_action(&action));
        action.type_ = ValetudoTimerActionType::SegmentCleanup;
        assert!(!is_valid_action(&action));
        add_segment(&mut action.params, "17");
        add_segment(&mut action.params, "3");
        add_segment(&mut action.params, "17");
        assert_eq!(segment_ids(&action.params), ["17", "3"]);
        assert!(is_valid_action(&action));
        assert_eq!(iterations(&action.params), 1);
        set_iterations(&mut action.params, 0);
        assert!(!is_valid_action(&action));
        assert_eq!(iterations(&action.params), 1);
        set_iterations(&mut action.params, 2);
        assert!(is_valid_action(&action));
        assert_eq!(iterations(&action.params), 2);
        assert!(!custom_order(&action.params));
        set_custom_order(&mut action.params, true);
        assert!(custom_order(&action.params));
        remove_segment(&mut action.params, "17");
        remove_segment(&mut action.params, "3");
        assert!(!is_valid_action(&action));
        assert_eq!(
            serde_json::to_string(&action).unwrap(),
            r#"{"type":"segment_cleanup","params":{"segment_ids":[],"iterations":2,"custom_order":true}}"#
        );
    }

    #[test]
    fn pre_actions_are_kept_only_when_enabled_and_valid() {
        let presets = ["low".to_owned(), "high".to_owned()];
        let fan = ValetudoTimerPreActionType::FanSpeedControl;
        let mut t = template();
        assert_eq!(pre_action_value(&t, fan), None);
        set_pre_action(&mut t, fan, true, "high", &presets);
        assert_eq!(pre_action_value(&t, fan).as_deref(), Some("high"));
        // Replaced, not duplicated.
        set_pre_action(&mut t, fan, true, "low", &presets);
        assert_eq!(t.pre_actions.as_ref().unwrap().len(), 1);
        assert_eq!(pre_action_value(&t, fan).as_deref(), Some("low"));
        // A preset the robot does not offer, or nothing selected yet.
        set_pre_action(&mut t, fan, true, "turbo", &presets);
        assert_eq!(pre_action_value(&t, fan), None);
        set_pre_action(&mut t, fan, true, "", &presets);
        assert_eq!(pre_action_value(&t, fan), None);
        set_pre_action(&mut t, fan, true, "low", &presets);
        set_pre_action(&mut t, fan, false, "low", &presets);
        assert_eq!(t.pre_actions, Some(vec![]));
        assert_eq!(
            serde_json::to_value(&t).unwrap()["pre_actions"],
            serde_json::json!([])
        );
    }

    #[test]
    fn per_segment_config_round_trips() {
        let mut params = JsonMap::new();
        add_segment(&mut params, "7");
        assert_eq!(segment_config_field(&params, "7", "fanSpeed"), None);

        set_segment_config_field(&mut params, "7", "fanSpeed", Some(Json::from("max")));
        set_segment_config_field(&mut params, "7", "iterations", Some(Json::from(2u64)));
        assert_eq!(
            segment_config_field(&params, "7", "fanSpeed").as_deref(),
            Some("max")
        );
        assert_eq!(
            segment_config_field(&params, "7", "iterations").as_deref(),
            Some("2")
        );
        assert_eq!(
            serde_json::to_value(params.get("segment_configs")).unwrap(),
            serde_json::json!({ "7": { "fanSpeed": "max", "iterations": 2 } })
        );

        // Clearing one field keeps the entry; clearing the last drops the key.
        set_segment_config_field(&mut params, "7", "fanSpeed", None);
        assert!(params.contains_key("segment_configs"));
        set_segment_config_field(&mut params, "7", "iterations", None);
        assert!(!params.contains_key("segment_configs"));

        // Deselecting a segment removes its config too.
        set_segment_config_field(&mut params, "7", "waterGrade", Some(Json::from("low")));
        remove_segment(&mut params, "7");
        assert!(!params.contains_key("segment_configs"));
    }

    #[test]
    fn segment_names() {
        let segments: Vec<Segment> = serde_json::from_str(
            r#"[{"__class":"ValetudoMapSegment","id":"1","name":"Kitchen","metaData":{}},{"__class":"ValetudoMapSegment","id":"2","metaData":{}}]"#,
        )
        .unwrap();
        assert_eq!(segment_label(&segments, "1"), "Kitchen");
        assert_eq!(segment_label(&segments, "2"), "Unnamed segment: 2");
        assert_eq!(segment_label(&segments, "9"), "Unnamed segment: 9");
        assert_eq!(iteration_label(1), "1 Iteration");
        assert_eq!(iteration_label(3), "3 Iterations");
    }
}
