//! Robot state attributes.

use crate::MetaData;
use serde::{Deserialize, Serialize};

macro_rules! string_enum {
    ($(#[$m:meta])* $name:ident { $($variant:ident => $s:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name {
            $(#[serde(rename = $s)] $variant),+
        }
        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),+];
            pub fn as_str(&self) -> &'static str {
                match self { $($name::$variant => $s),+ }
            }
            pub fn parse(s: &str) -> Option<Self> {
                match s { $($s => Some($name::$variant),)+ _ => None }
            }
        }
        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}
pub(crate) use string_enum;

string_enum!(AttachmentType { Dustbin => "dustbin", Watertank => "watertank", Mop => "mop" });

string_enum!(BatteryFlag {
    None => "none",
    Charging => "charging",
    Discharging => "discharging",
    Charged => "charged",
});

string_enum!(DockComponentType {
    WaterTankClean => "water_tank_clean",
    WaterTankDirty => "water_tank_dirty",
    Dustbag => "dustbag",
    Detergent => "detergent",
});

string_enum!(DockComponentValue {
    Ok => "ok",
    Missing => "missing",
    Empty => "empty",
    Full => "full",
    Unknown => "unknown",
});

string_enum!(DockStatusValue {
    Error => "error",
    Idle => "idle",
    Pause => "pause",
    Emptying => "emptying",
    Cleaning => "cleaning",
    Drying => "drying",
});

string_enum!(PresetType {
    FanSpeed => "fan_speed",
    WaterGrade => "water_grade",
    OperationMode => "operation_mode",
});

string_enum!(StatusValue {
    Error => "error",
    Docked => "docked",
    Idle => "idle",
    Returning => "returning",
    Cleaning => "cleaning",
    Paused => "paused",
    ManualControl => "manual_control",
    Moving => "moving",
});

string_enum!(StatusFlag {
    None => "none",
    Zone => "zone",
    Segment => "segment",
    Spot => "spot",
    Target => "target",
    Resumable => "resumable",
    Mapping => "mapping",
});

/// Preset intensities (`PresetSelectionStateAttribute.INTENSITY`).
pub mod intensity {
    pub const OFF: &str = "off";
    pub const MIN: &str = "min";
    pub const LOW: &str = "low";
    pub const MEDIUM: &str = "medium";
    pub const HIGH: &str = "high";
    pub const MAX: &str = "max";
    pub const TURBO: &str = "turbo";
    pub const CUSTOM: &str = "custom";
}

/// Operation modes (`PresetSelectionStateAttribute.MODE`).
pub mod mode {
    pub const VACUUM: &str = "vacuum";
    pub const MOP: &str = "mop";
    pub const VACUUM_AND_MOP: &str = "vacuum_and_mop";
    pub const VACUUM_THEN_MOP: &str = "vacuum_then_mop";
}

/// The error carried by a [`StateAttribute::Status`] whose value is `error`
/// (a serialized `ValetudoRobotError`).
pub type RobotError = crate::Json;

/// One attribute of the robot state.
///
/// Serialized with a `__class` tag followed by `metaData`, matching the
/// original API.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "__class")]
pub enum StateAttribute {
    #[serde(rename = "AttachmentStateAttribute")]
    Attachment {
        #[serde(rename = "metaData", default)]
        meta_data: MetaData,
        #[serde(rename = "type")]
        type_: AttachmentType,
        attached: bool,
    },
    #[serde(rename = "BatteryStateAttribute")]
    Battery {
        #[serde(rename = "metaData", default)]
        meta_data: MetaData,
        #[serde(with = "crate::core::js_number")]
        level: f64,
        flag: BatteryFlag,
    },
    #[serde(rename = "DockComponentStateAttribute")]
    DockComponent {
        #[serde(rename = "metaData", default)]
        meta_data: MetaData,
        #[serde(rename = "type")]
        type_: DockComponentType,
        value: DockComponentValue,
    },
    #[serde(rename = "DockStatusStateAttribute")]
    DockStatus {
        #[serde(rename = "metaData", default)]
        meta_data: MetaData,
        value: DockStatusValue,
    },
    #[serde(rename = "PresetSelectionStateAttribute")]
    PresetSelection {
        #[serde(rename = "metaData", default)]
        meta_data: MetaData,
        #[serde(rename = "type")]
        type_: PresetType,
        value: String,
        #[serde(
            rename = "customValue",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        custom_value: Option<f64>,
    },
    #[serde(rename = "StatusStateAttribute")]
    Status {
        #[serde(rename = "metaData", default)]
        meta_data: MetaData,
        value: StatusValue,
        flag: StatusFlag,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<RobotError>,
    },
}

impl StateAttribute {
    pub fn attachment(type_: AttachmentType, attached: bool) -> Self {
        Self::Attachment {
            meta_data: MetaData::new(),
            type_,
            attached,
        }
    }
    pub fn battery(level: f64, flag: BatteryFlag) -> Self {
        Self::Battery {
            meta_data: MetaData::new(),
            level,
            flag,
        }
    }
    pub fn dock_component(type_: DockComponentType, value: DockComponentValue) -> Self {
        Self::DockComponent {
            meta_data: MetaData::new(),
            type_,
            value,
        }
    }
    pub fn dock_status(value: DockStatusValue) -> Self {
        Self::DockStatus {
            meta_data: MetaData::new(),
            value,
        }
    }
    pub fn preset(type_: PresetType, value: impl Into<String>) -> Self {
        Self::PresetSelection {
            meta_data: MetaData::new(),
            type_,
            value: value.into(),
            custom_value: None,
        }
    }
    /// A status. As in the original, `error` is only kept when the value is `error`.
    pub fn status(value: StatusValue, flag: StatusFlag, error: Option<RobotError>) -> Self {
        Self::Status {
            meta_data: MetaData::new(),
            value,
            flag,
            error: if value == StatusValue::Error {
                error
            } else {
                None
            },
        }
    }

    /// The class name used on the wire and for matching.
    pub fn class(&self) -> AttributeClass {
        match self {
            Self::Attachment { .. } => AttributeClass::Attachment,
            Self::Battery { .. } => AttributeClass::Battery,
            Self::DockComponent { .. } => AttributeClass::DockComponent,
            Self::DockStatus { .. } => AttributeClass::DockStatus,
            Self::PresetSelection { .. } => AttributeClass::PresetSelection,
            Self::Status { .. } => AttributeClass::Status,
        }
    }

    /// The attribute's `type` field, when its class has one.
    pub fn type_str(&self) -> Option<&'static str> {
        match self {
            Self::Attachment { type_, .. } => Some(type_.as_str()),
            Self::DockComponent { type_, .. } => Some(type_.as_str()),
            Self::PresetSelection { type_, .. } => Some(type_.as_str()),
            _ => None,
        }
    }

    /// Whether this attribute occupies the same slot as `other`
    /// (same class and type), i.e. an upsert of one replaces the other.
    pub fn same_slot(&self, other: &Self) -> bool {
        self.class() == other.class() && self.type_str() == other.type_str()
    }
}

string_enum!(AttributeClass {
    Attachment => "AttachmentStateAttribute",
    Battery => "BatteryStateAttribute",
    DockComponent => "DockComponentStateAttribute",
    DockStatus => "DockStatusStateAttribute",
    PresetSelection => "PresetSelectionStateAttribute",
    Status => "StatusStateAttribute",
});

/// Whether a status value counts as the robot being active.
pub fn is_active_state(value: StatusValue) -> bool {
    matches!(
        value,
        StatusValue::Returning
            | StatusValue::Cleaning
            | StatusValue::ManualControl
            | StatusValue::Moving
    )
}

/// Selects attributes by class and, optionally, type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttributeMatcher {
    pub class: AttributeClass,
    pub type_: Option<&'static str>,
}

impl AttributeMatcher {
    pub fn class(class: AttributeClass) -> Self {
        Self { class, type_: None }
    }
    pub fn typed(class: AttributeClass, type_: &'static str) -> Self {
        Self {
            class,
            type_: Some(type_),
        }
    }
    pub fn matches(&self, attr: &StateAttribute) -> bool {
        attr.class() == self.class && self.type_.is_none_or(|t| attr.type_str() == Some(t))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_like_the_original() {
        let a = StateAttribute::attachment(AttachmentType::Dustbin, false);
        assert_eq!(
            serde_json::to_string(&a).unwrap(),
            r#"{"__class":"AttachmentStateAttribute","metaData":{},"type":"dustbin","attached":false}"#
        );
        let s = StateAttribute::status(
            StatusValue::Docked,
            StatusFlag::None,
            Some(serde_json::json!({})),
        );
        assert_eq!(
            serde_json::to_string(&s).unwrap(),
            r#"{"__class":"StatusStateAttribute","metaData":{},"value":"docked","flag":"none"}"#
        );
    }

    #[test]
    fn matcher_and_slots() {
        let fan = StateAttribute::preset(PresetType::FanSpeed, intensity::LOW);
        let water = StateAttribute::preset(PresetType::WaterGrade, intensity::LOW);
        assert!(!fan.same_slot(&water));
        assert!(AttributeMatcher::class(AttributeClass::PresetSelection).matches(&water));
        assert!(
            !AttributeMatcher::typed(AttributeClass::PresetSelection, "fan_speed").matches(&water)
        );
    }
}
