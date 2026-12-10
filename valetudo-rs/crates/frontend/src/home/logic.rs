//! State derivation for the home page controls: which buttons are enabled,
//! what they are called, how presets are ordered. No browser types in here.

use crate::api::types::BasicControlCommand;
use valetudo_types::state::{
    DockComponentType, DockComponentValue, DockStatusValue, StateAttribute, StatusFlag, StatusValue,
};

/// One of the four basic control buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandButton {
    pub command: BasicControlCommand,
    pub enabled: bool,
    pub label: &'static str,
}

/// The basic control buttons for a robot status, in display order.
pub fn basic_control_buttons(value: StatusValue, flag: StatusFlag) -> [CommandButton; 4] {
    use StatusValue::*;
    let resumable = flag == StatusFlag::Resumable;
    [
        CommandButton {
            command: BasicControlCommand::Start,
            enabled: matches!(value, Idle | Docked | Paused | Error),
            label: if resumable { "Resume" } else { "Start" },
        },
        CommandButton {
            command: BasicControlCommand::Pause,
            enabled: matches!(value, Cleaning | Returning | Moving),
            label: "Pause",
        },
        CommandButton {
            command: BasicControlCommand::Stop,
            enabled: resumable || !matches!(value, Idle | Docked),
            label: "Stop",
        },
        CommandButton {
            command: BasicControlCommand::Home,
            enabled: matches!(value, Idle | Error | Paused),
            label: "Dock",
        },
    ]
}

/// The robot status line: the value, plus the flag unless it is `none`.
pub fn status_text(value: StatusValue, flag: StatusFlag) -> String {
    if flag == StatusFlag::None {
        value.as_str().to_owned()
    } else {
        format!("{value} \u{2013} {flag}")
    }
}

/// Traffic-light rating used for the battery bar and dock components.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Green,
    Yellow,
    Red,
    Purple,
}

impl Tone {
    /// The CSS custom property holding this tone's colour.
    pub fn css_var(self) -> &'static str {
        match self {
            Tone::Green => "var(--c-green)",
            Tone::Yellow => "var(--c-yellow)",
            Tone::Red => "var(--c-red)",
            Tone::Purple => "var(--c-purple)",
        }
    }
}

pub fn battery_tone(level: f64) -> Tone {
    if level > 60.0 {
        Tone::Green
    } else if level > 20.0 {
        Tone::Yellow
    } else {
        Tone::Red
    }
}

/// "Battery: 87%", numbered when the robot has several.
pub fn battery_label(index: usize, count: usize, level: f64) -> String {
    let number = if count > 1 {
        format!(" {}", index + 1)
    } else {
        String::new()
    };
    format!("Battery{number}: {}%", (level + 0.5).floor())
}

/// All battery levels found in the state, in order.
pub fn battery_levels(attributes: &[StateAttribute]) -> Vec<f64> {
    attributes
        .iter()
        .filter_map(|a| match a {
            StateAttribute::Battery { level, .. } => Some(*level),
            _ => None,
        })
        .collect()
}

/// The robot's status attribute.
pub fn robot_status(attributes: &[StateAttribute]) -> Option<(StatusValue, StatusFlag)> {
    attributes.iter().find_map(|a| match a {
        StateAttribute::Status { value, flag, .. } => Some((*value, *flag)),
        _ => None,
    })
}

const PRESET_ORDER: [&str; 11] = [
    "off",
    "min",
    "low",
    "medium",
    "high",
    "max",
    "turbo",
    "vacuum",
    "vacuum_and_mop",
    "vacuum_then_mop",
    "mop",
];

/// The presets a selector offers: `custom` removed, weakest first. Values
/// this frontend has never heard of sort to the front, as in the original.
pub fn selectable_presets(presets: &[String]) -> Vec<String> {
    let rank = |p: &String| {
        PRESET_ORDER
            .iter()
            .position(|o| o == p)
            .map_or(-1, |i| i as i32)
    };
    let mut out: Vec<String> = presets.iter().filter(|p| *p != "custom").cloned().collect();
    out.sort_by_key(rank);
    out
}

pub fn preset_friendly_name(preset: &str) -> &str {
    match preset {
        "off" => "Off",
        "min" => "Min",
        "low" => "Low",
        "medium" => "Medium",
        "high" => "High",
        "max" => "Max",
        "turbo" => "Turbo",
        "custom" => "Custom",
        "vacuum_and_mop" => "Vacuum & Mop",
        "vacuum_then_mop" => "Vacuum then Mop",
        "vacuum" => "Vacuum",
        "mop" => "Mop",
        other => other,
    }
}

/// The slider position of the current preset; 0 when it is not selectable.
pub fn preset_index(presets: &[String], current: Option<&str>) -> usize {
    current
        .and_then(|c| presets.iter().position(|p| p == c))
        .unwrap_or(0)
}

/// One row of the dock's "Components" box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DockComponentInfo {
    pub type_: DockComponentType,
    pub label: &'static str,
    pub status_text: &'static str,
    pub tone: Tone,
}

/// The dock components the robot model has, in display order, with the state
/// reported for each (`unknown` when the robot has not reported one).
pub fn dock_components(
    supported: &[DockComponentType],
    attributes: &[StateAttribute],
) -> Vec<DockComponentInfo> {
    use DockComponentType::*;
    let order = |t: &DockComponentType| match t {
        WaterTankClean => 0,
        WaterTankDirty => 1,
        Detergent => 2,
        Dustbag => 3,
    };
    let mut types = supported.to_vec();
    types.sort_by_key(order);
    types
        .into_iter()
        .map(|type_| {
            let value = attributes
                .iter()
                .find_map(|a| match a {
                    StateAttribute::DockComponent {
                        type_: t, value, ..
                    } if *t == type_ => Some(*value),
                    _ => None,
                })
                .unwrap_or(DockComponentValue::Unknown);
            let (status_text, tone) = match value {
                DockComponentValue::Ok => ("OK", Tone::Green),
                DockComponentValue::Empty => ("Empty", Tone::Red),
                DockComponentValue::Full => ("Full", Tone::Red),
                DockComponentValue::Missing => ("Missing", Tone::Yellow),
                DockComponentValue::Unknown => ("Unknown", Tone::Purple),
            };
            DockComponentInfo {
                type_,
                label: match type_ {
                    WaterTankClean => "Freshwater",
                    WaterTankDirty => "Wastewater",
                    Detergent => "Detergent",
                    Dustbag => "Dustbag",
                },
                status_text,
                tone,
            }
        })
        .collect()
}

/// The worst tone among the components: red beats yellow beats purple.
pub fn dock_components_tone(components: &[DockComponentInfo]) -> Tone {
    let mut tone = Tone::Green;
    for c in components {
        match c.tone {
            Tone::Red => return Tone::Red,
            Tone::Yellow => tone = Tone::Yellow,
            Tone::Purple if tone == Tone::Green => tone = Tone::Purple,
            _ => {}
        }
    }
    tone
}

/// What the dock card needs to know to enable its buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DockContext {
    pub dock: DockStatusValue,
    pub robot: StatusValue,
    pub mop_attached: bool,
    /// A dock command request is in flight.
    pub busy: bool,
    /// A mop command was sent and the dock has not reacted to it yet.
    pub feedback_pending: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DockButton {
    pub enabled: bool,
    pub label: &'static str,
    /// Whether pressing sends "stop" rather than "start".
    pub stops: bool,
}

impl DockContext {
    pub fn from_attributes(
        attributes: &[StateAttribute],
        busy: bool,
        feedback_pending: bool,
    ) -> Option<Self> {
        let (robot, _) = robot_status(attributes)?;
        Some(Self {
            dock: dock_status(attributes).unwrap_or(DockStatusValue::Idle),
            robot,
            mop_attached: attributes.iter().any(|a| {
                matches!(a, StateAttribute::Attachment { type_, attached: true, .. }
                    if *type_ == valetudo_types::state::AttachmentType::Mop)
            }),
            busy,
            feedback_pending,
        })
    }

    fn ready(&self, extra: DockStatusValue) -> bool {
        use DockStatusValue::*;
        !self.busy
            && (matches!(self.dock, Idle | Pause) || self.dock == extra)
            && self.robot == StatusValue::Docked
    }

    pub fn clean_button(&self) -> DockButton {
        let stops = self.dock == DockStatusValue::Cleaning;
        DockButton {
            enabled: self.ready(DockStatusValue::Cleaning)
                && self.mop_attached
                && !self.feedback_pending,
            label: if stops { "Stop" } else { "Clean" },
            stops,
        }
    }

    pub fn dry_button(&self) -> DockButton {
        let stops = self.dock == DockStatusValue::Drying;
        DockButton {
            enabled: self.ready(DockStatusValue::Drying)
                && self.mop_attached
                && !self.feedback_pending,
            label: if stops { "Stop" } else { "Dry" },
            stops,
        }
    }

    pub fn empty_button(&self) -> DockButton {
        DockButton {
            // Idle and pause only: emptying cannot be stopped from here.
            enabled: self.ready(DockStatusValue::Idle),
            label: "Empty",
            stops: false,
        }
    }
}

/// The dock's status attribute, if the robot reports exactly one.
pub fn dock_status(attributes: &[StateAttribute]) -> Option<DockStatusValue> {
    let mut all = attributes.iter().filter_map(|a| match a {
        StateAttribute::DockStatus { value, .. } => Some(*value),
        _ => None,
    });
    let first = all.next()?;
    all.next().is_none().then_some(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use valetudo_types::state::{AttachmentType, BatteryFlag};

    fn enabled(value: StatusValue, flag: StatusFlag) -> [bool; 4] {
        basic_control_buttons(value, flag).map(|b| b.enabled)
    }

    #[test]
    fn basic_controls_follow_the_robot_status() {
        use StatusValue::*;
        //                                          start  pause  stop   home
        assert_eq!(
            enabled(Docked, StatusFlag::None),
            [true, false, false, false]
        );
        assert_eq!(enabled(Idle, StatusFlag::None), [true, false, false, true]);
        assert_eq!(
            enabled(Cleaning, StatusFlag::None),
            [false, true, true, false]
        );
        assert_eq!(
            enabled(Returning, StatusFlag::None),
            [false, true, true, false]
        );
        assert_eq!(
            enabled(Moving, StatusFlag::None),
            [false, true, true, false]
        );
        assert_eq!(enabled(Paused, StatusFlag::None), [true, false, true, true]);
        assert_eq!(enabled(Error, StatusFlag::None), [true, false, true, true]);
        assert_eq!(
            enabled(ManualControl, StatusFlag::None),
            [false, false, true, false]
        );
        // A resumable cleanup can be stopped even while docked.
        assert_eq!(
            enabled(Docked, StatusFlag::Resumable),
            [true, false, true, false]
        );

        let buttons = basic_control_buttons(Docked, StatusFlag::Resumable);
        assert_eq!(
            buttons.map(|b| b.label),
            ["Resume", "Pause", "Stop", "Dock"]
        );
        assert_eq!(
            basic_control_buttons(Docked, StatusFlag::None)[0].label,
            "Start"
        );
        assert_eq!(
            buttons.map(|b| b.command.as_str()),
            ["start", "pause", "stop", "home"]
        );
    }

    #[test]
    fn status_and_battery_texts() {
        assert_eq!(status_text(StatusValue::Docked, StatusFlag::None), "docked");
        assert_eq!(
            status_text(StatusValue::Cleaning, StatusFlag::Segment),
            "cleaning \u{2013} segment"
        );
        assert_eq!(battery_tone(61.0), Tone::Green);
        assert_eq!(battery_tone(60.0), Tone::Yellow);
        assert_eq!(battery_tone(20.0), Tone::Red);
        assert_eq!(battery_label(0, 1, 86.5), "Battery: 87%");
        assert_eq!(battery_label(1, 2, 12.2), "Battery 2: 12%");
        let attrs = vec![
            StateAttribute::battery(80.0, BatteryFlag::Charging),
            StateAttribute::status(StatusValue::Idle, StatusFlag::None, None),
        ];
        assert_eq!(battery_levels(&attrs), vec![80.0]);
        assert_eq!(
            robot_status(&attrs),
            Some((StatusValue::Idle, StatusFlag::None))
        );
        assert_eq!(robot_status(&attrs[..1]), None);
    }

    #[test]
    fn presets_are_filtered_and_sorted() {
        let presets: Vec<String> = ["max", "custom", "low", "off", "weird", "medium"]
            .map(String::from)
            .to_vec();
        let sorted = selectable_presets(&presets);
        assert_eq!(sorted, ["weird", "off", "low", "medium", "max"]);
        assert_eq!(preset_index(&sorted, Some("medium")), 3);
        assert_eq!(preset_index(&sorted, Some("custom")), 0);
        assert_eq!(preset_index(&sorted, None), 0);
        assert_eq!(preset_friendly_name("vacuum_and_mop"), "Vacuum & Mop");
        assert_eq!(preset_friendly_name("weird"), "weird");
        let modes: Vec<String> = ["mop", "vacuum_then_mop", "vacuum", "vacuum_and_mop"]
            .map(String::from)
            .to_vec();
        assert_eq!(
            selectable_presets(&modes),
            ["vacuum", "vacuum_and_mop", "vacuum_then_mop", "mop"]
        );
    }

    #[test]
    fn dock_components_are_ordered_and_rated() {
        use DockComponentType::*;
        let attrs = vec![
            StateAttribute::dock_component(Dustbag, DockComponentValue::Full),
            StateAttribute::dock_component(WaterTankClean, DockComponentValue::Ok),
            StateAttribute::dock_component(Detergent, DockComponentValue::Missing),
        ];
        let supported = [Dustbag, Detergent, WaterTankDirty, WaterTankClean];
        let components = dock_components(&supported, &attrs);
        assert_eq!(
            components.iter().map(|c| c.label).collect::<Vec<_>>(),
            ["Freshwater", "Wastewater", "Detergent", "Dustbag"]
        );
        assert_eq!(
            components.iter().map(|c| c.status_text).collect::<Vec<_>>(),
            ["OK", "Unknown", "Missing", "Full"]
        );
        assert_eq!(dock_components_tone(&components), Tone::Red);
        assert_eq!(dock_components_tone(&components[..3]), Tone::Yellow);
        assert_eq!(dock_components_tone(&components[..2]), Tone::Purple);
        assert_eq!(dock_components_tone(&components[..1]), Tone::Green);
        assert_eq!(dock_components_tone(&[]), Tone::Green);
    }

    fn ctx(dock: DockStatusValue, robot: StatusValue, mop: bool) -> DockContext {
        DockContext {
            dock,
            robot,
            mop_attached: mop,
            busy: false,
            feedback_pending: false,
        }
    }

    #[test]
    fn dock_buttons() {
        use DockStatusValue::*;
        let idle = ctx(Idle, StatusValue::Docked, true);
        assert!(idle.clean_button().enabled && idle.dry_button().enabled);
        assert!(idle.empty_button().enabled);
        assert_eq!(idle.clean_button().label, "Clean");

        // While the dock cleans the mop, that can be stopped; nothing else.
        let cleaning = ctx(Cleaning, StatusValue::Docked, true);
        assert_eq!(
            cleaning.clean_button(),
            DockButton {
                enabled: true,
                label: "Stop",
                stops: true
            }
        );
        assert!(!cleaning.dry_button().enabled && !cleaning.empty_button().enabled);
        let drying = ctx(Drying, StatusValue::Docked, true);
        assert!(drying.dry_button().enabled && drying.dry_button().stops);
        assert!(!drying.clean_button().enabled);
        assert!(
            !ctx(Emptying, StatusValue::Docked, true)
                .empty_button()
                .enabled
        );
        assert!(ctx(Pause, StatusValue::Docked, true).empty_button().enabled);

        // Mop actions need the mop; emptying does not.
        let no_mop = ctx(Idle, StatusValue::Docked, false);
        assert!(!no_mop.clean_button().enabled && !no_mop.dry_button().enabled);
        assert!(no_mop.empty_button().enabled);
        // Nothing works away from the dock or while a command is pending.
        let away = ctx(Idle, StatusValue::Cleaning, true);
        assert!(!away.clean_button().enabled && !away.empty_button().enabled);
        let busy = DockContext { busy: true, ..idle };
        assert!(!busy.clean_button().enabled && !busy.empty_button().enabled);
        // Waiting for the dock to react only blocks the mop buttons.
        let waiting = DockContext {
            feedback_pending: true,
            ..idle
        };
        assert!(!waiting.clean_button().enabled && !waiting.dry_button().enabled);
        assert!(waiting.empty_button().enabled);
    }

    #[test]
    fn dock_context_from_attributes() {
        let mut attrs = vec![
            StateAttribute::status(StatusValue::Docked, StatusFlag::None, None),
            StateAttribute::attachment(AttachmentType::Mop, true),
            StateAttribute::dock_status(DockStatusValue::Drying),
        ];
        let c = DockContext::from_attributes(&attrs, false, false).unwrap();
        assert_eq!(c, ctx(DockStatusValue::Drying, StatusValue::Docked, true));
        assert_eq!(dock_status(&attrs), Some(DockStatusValue::Drying));
        // Two dock states are an error for the dock card.
        attrs.push(StateAttribute::dock_status(DockStatusValue::Idle));
        assert_eq!(dock_status(&attrs), None);
        assert!(DockContext::from_attributes(&attrs[1..], false, false).is_none());
    }
}
