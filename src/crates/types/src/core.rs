//! Entities exchanged with capabilities: consumables, zones, Wi-Fi status and
//! the like.
//!
//! Each serializes as the original does: `__class`, `metaData`, then the
//! entity's own members. Members the original leaves `undefined` are `Option`s
//! and are omitted from the JSON.

use crate::map::ValetudoMap;
use crate::state::string_enum;
use crate::{Json, MetaData};
use serde::{Deserialize, Serialize};

/// Serializes an `f64` the way JavaScript prints numbers: whole values
/// without a fraction (`80`, not `80.0`).
pub mod js_number {
    use serde::{Deserialize, Deserializer, Serializer};

    /// Above this magnitude an `f64` no longer holds every integer.
    const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

    pub fn serialize<S: Serializer>(v: &f64, s: S) -> Result<S::Ok, S::Error> {
        if !v.is_finite() {
            // JSON.stringify turns NaN and the infinities into null.
            s.serialize_unit()
        } else if v.fract() == 0.0 && v.abs() <= MAX_SAFE_INTEGER {
            s.serialize_i64(*v as i64)
        } else {
            s.serialize_f64(*v)
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
        f64::deserialize(d)
    }

    /// The same for an optional number.
    pub mod option {
        use serde::{Deserialize, Deserializer, Serializer};

        pub fn serialize<S: Serializer>(v: &Option<f64>, s: S) -> Result<S::Ok, S::Error> {
            match v {
                Some(v) => super::serialize(v, s),
                None => s.serialize_none(),
            }
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
            Option::<f64>::deserialize(d)
        }
    }
}

/// A JSON number as a [`Json`] value, whole values as integers.
pub fn json_number(v: f64) -> Json {
    serde_json::to_value(JsNumber(v)).unwrap_or(Json::Null)
}

#[derive(Serialize)]
struct JsNumber(#[serde(with = "js_number")] f64);

/// A point in map coordinates (cm).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Coordinate {
    #[serde(with = "js_number")]
    pub x: f64,
    #[serde(with = "js_number")]
    pub y: f64,
}

impl Coordinate {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

// --- consumables ---

string_enum!(ConsumableType {
    Filter => "filter",
    Brush => "brush",
    Mop => "mop",
    Detergent => "detergent",
    Bin => "bin",
    Cleaning => "cleaning",
});

string_enum!(ConsumableSubType {
    None => "none",
    All => "all",
    Main => "main",
    Secondary => "secondary",
    SideLeft => "side_left",
    SideRight => "side_right",
    Dock => "dock",
    Sensor => "sensor",
    Wheel => "wheel",
});

string_enum!(ConsumableUnit { Minutes => "minutes", Percent => "percent" });

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConsumableRemaining {
    #[serde(with = "js_number")]
    pub value: f64,
    pub unit: ConsumableUnit,
}

/// A part that wears out, and how much of its service life is left.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "__class", rename = "ValetudoConsumable")]
pub struct ValetudoConsumable {
    #[serde(rename = "metaData", default)]
    pub meta_data: MetaData,
    #[serde(rename = "type")]
    pub type_: ConsumableType,
    #[serde(rename = "subType")]
    pub sub_type: ConsumableSubType,
    pub remaining: ConsumableRemaining,
}

impl ValetudoConsumable {
    pub fn new(
        type_: ConsumableType,
        sub_type: ConsumableSubType,
        value: f64,
        unit: ConsumableUnit,
    ) -> Self {
        Self {
            meta_data: MetaData::new(),
            type_,
            sub_type,
            remaining: ConsumableRemaining { value, unit },
        }
    }
}

// --- do not disturb ---

/// A time of day. The API does not require either member, so a client may
/// leave them out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleTime {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hour: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minute: Option<i64>,
}

impl ScheduleTime {
    pub fn new(hour: i64, minute: i64) -> Self {
        Self {
            hour: Some(hour),
            minute: Some(minute),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "__class", rename = "ValetudoDNDConfiguration")]
pub struct ValetudoDNDConfiguration {
    #[serde(rename = "metaData", default)]
    pub meta_data: MetaData,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    pub start: ScheduleTime,
    pub end: ScheduleTime,
}

impl ValetudoDNDConfiguration {
    pub fn new(enabled: Option<bool>, start: ScheduleTime, end: ScheduleTime) -> Self {
        Self {
            meta_data: MetaData::new(),
            enabled,
            start,
            end,
        }
    }
}

// --- statistics ---

string_enum!(
    /// `time` is in seconds, `area` in cm².
    DataPointType { Count => "count", Time => "time", Area => "area" }
);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "__class", rename = "ValetudoDataPoint")]
pub struct ValetudoDataPoint {
    #[serde(rename = "metaData", default)]
    pub meta_data: MetaData,
    /// ISO 8601, as JavaScript's `Date.toJSON` prints it.
    pub timestamp: String,
    #[serde(rename = "type")]
    pub type_: DataPointType,
    #[serde(with = "js_number")]
    pub value: f64,
}

impl ValetudoDataPoint {
    pub fn new(timestamp: impl Into<String>, type_: DataPointType, value: f64) -> Self {
        Self {
            meta_data: MetaData::new(),
            timestamp: timestamp.into(),
            type_,
            value,
        }
    }
}

// --- locations, zones, restrictions ---

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "__class", rename = "ValetudoGoToLocation")]
pub struct ValetudoGoToLocation {
    #[serde(rename = "metaData", default)]
    pub meta_data: MetaData,
    pub coordinates: Coordinate,
}

impl ValetudoGoToLocation {
    pub fn new(x: f64, y: f64) -> Self {
        Self {
            meta_data: MetaData::new(),
            coordinates: Coordinate::new(x, y),
        }
    }
}

/// The corners of a rectangle-like area.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AreaPoints {
    #[serde(rename = "pA")]
    pub p_a: Coordinate,
    #[serde(rename = "pB")]
    pub p_b: Coordinate,
    #[serde(rename = "pC")]
    pub p_c: Coordinate,
    #[serde(rename = "pD")]
    pub p_d: Coordinate,
}

/// The two ends of a line.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinePoints {
    #[serde(rename = "pA")]
    pub p_a: Coordinate,
    #[serde(rename = "pB")]
    pub p_b: Coordinate,
}

/// An area to clean.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "__class", rename = "ValetudoZone")]
pub struct ValetudoZone {
    #[serde(rename = "metaData", default)]
    pub meta_data: MetaData,
    pub points: AreaPoints,
}

impl ValetudoZone {
    pub fn new(points: AreaPoints) -> Self {
        Self {
            meta_data: MetaData::new(),
            points,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "__class", rename = "ValetudoVirtualWall")]
pub struct ValetudoVirtualWall {
    #[serde(rename = "metaData", default)]
    pub meta_data: MetaData,
    pub points: LinePoints,
}

impl ValetudoVirtualWall {
    pub fn new(points: LinePoints) -> Self {
        Self {
            meta_data: MetaData::new(),
            points,
        }
    }
}

string_enum!(RestrictedZoneType { Regular => "regular", Mop => "mop" });

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "__class", rename = "ValetudoRestrictedZone")]
pub struct ValetudoRestrictedZone {
    #[serde(rename = "metaData", default)]
    pub meta_data: MetaData,
    pub points: AreaPoints,
    /// Absent when the source did not say which kind of zone it is.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub type_: Option<RestrictedZoneType>,
}

impl ValetudoRestrictedZone {
    pub fn new(points: AreaPoints, type_: Option<RestrictedZoneType>) -> Self {
        Self {
            meta_data: MetaData::new(),
            points,
            type_,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "__class", rename = "ValetudoVirtualRestrictions")]
pub struct ValetudoVirtualRestrictions {
    #[serde(rename = "metaData", default)]
    pub meta_data: MetaData,
    #[serde(rename = "virtualWalls")]
    pub virtual_walls: Vec<ValetudoVirtualWall>,
    #[serde(rename = "restrictedZones")]
    pub restricted_zones: Vec<ValetudoRestrictedZone>,
}

impl ValetudoVirtualRestrictions {
    pub fn new(
        virtual_walls: Vec<ValetudoVirtualWall>,
        restricted_zones: Vec<ValetudoRestrictedZone>,
    ) -> Self {
        Self {
            meta_data: MetaData::new(),
            virtual_walls,
            restricted_zones,
        }
    }
}

// --- manual control ---

string_enum!(ManualControlMovementCommand {
    Forward => "forward",
    Backward => "backward",
    RotateClockwise => "rotate_clockwise",
    RotateCounterclockwise => "rotate_counterclockwise",
});

/// A movement for high resolution manual control: `velocity` in `-1..=1`,
/// `angle` in `-180..=180` degrees.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "__class", rename = "ValetudoManualMovementVector")]
pub struct ValetudoManualMovementVector {
    #[serde(rename = "metaData", default)]
    pub meta_data: MetaData,
    #[serde(with = "js_number")]
    pub velocity: f64,
    #[serde(with = "js_number")]
    pub angle: f64,
}

impl ValetudoManualMovementVector {
    pub fn new(velocity: f64, angle: f64) -> Result<Self, String> {
        if !(-1.0..=1.0).contains(&velocity) {
            return Err("Velocity must be between -1 and 1".into());
        }
        if !(-180.0..=180.0).contains(&angle) {
            return Err("Angle must be between -180 and 180".into());
        }
        Ok(Self {
            meta_data: MetaData::new(),
            velocity,
            angle,
        })
    }
}

// --- map ---

string_enum!(MapAnnotationType { Threshold => "threshold", Curtain => "curtain", Ramp => "ramp" });

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "__class", rename = "ValetudoMapAnnotation")]
pub struct ValetudoMapAnnotation {
    #[serde(rename = "metaData", default)]
    pub meta_data: MetaData,
    #[serde(rename = "type")]
    pub type_: MapAnnotationType,
    pub points: Vec<Coordinate>,
}

impl ValetudoMapAnnotation {
    pub fn new(type_: MapAnnotationType, points: Vec<Coordinate>) -> Result<Self, String> {
        if points.len() < 2 {
            return Err("Annotations require at least 2 points".into());
        }
        Ok(Self {
            meta_data: MetaData::new(),
            type_,
            points,
        })
    }
}

/// A stored copy of the map that the robot can go back to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "__class", rename = "ValetudoMapSnapshot")]
pub struct ValetudoMapSnapshot {
    #[serde(rename = "metaData", default)]
    pub meta_data: MetaData,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub map: Option<ValetudoMap>,
}

impl ValetudoMapSnapshot {
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            meta_data: MetaData::new(),
            id: id.into(),
            timestamp: None,
            map: None,
        }
    }
}

// --- robot error ---

string_enum!(RobotErrorSeverityKind {
    Transient => "transient",
    Permanent => "permanent",
    Unknown => "unknown",
    None => "none",
});

string_enum!(RobotErrorSeverityLevel {
    Info => "info",
    Warning => "warning",
    Error => "error",
    Catastrophic => "catastrophic",
    Unknown => "unknown",
    None => "none",
});

string_enum!(RobotErrorSubsystem {
    Core => "core",
    Power => "power",
    Sensors => "sensors",
    Motors => "motors",
    Navigation => "navigation",
    Attachments => "attachments",
    Dock => "dock",
    Unknown => "unknown",
    None => "none",
});

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RobotErrorSeverity {
    pub kind: RobotErrorSeverityKind,
    pub level: RobotErrorSeverityLevel,
}

/// What a status attribute carries while the robot is in the error state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "__class", rename = "ValetudoRobotError")]
pub struct ValetudoRobotError {
    #[serde(rename = "metaData", default)]
    pub meta_data: MetaData,
    pub severity: RobotErrorSeverity,
    pub subsystem: RobotErrorSubsystem,
    pub message: String,
    #[serde(rename = "vendorErrorCode")]
    pub vendor_error_code: String,
}

// --- voice packs ---

string_enum!(VoicePackOperationStatusType {
    Idle => "idle",
    Downloading => "downloading",
    Installing => "installing",
    Error => "error",
});

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "__class", rename = "ValetudoVoicePackOperationStatus")]
pub struct ValetudoVoicePackOperationStatus {
    #[serde(rename = "metaData", default)]
    pub meta_data: MetaData,
    #[serde(rename = "type")]
    pub type_: VoicePackOperationStatusType,
    /// Percentage.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number::option"
    )]
    pub progress: Option<f64>,
}

impl ValetudoVoicePackOperationStatus {
    pub fn new(type_: VoicePackOperationStatusType, progress: Option<f64>) -> Self {
        Self {
            meta_data: MetaData::new(),
            type_,
            progress,
        }
    }
}

// --- Wi-Fi ---

pub mod wifi_credentials_type {
    pub const WPA2_PSK: &str = "wpa2_psk";
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiTypeSpecificSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiCredentials {
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub type_: Option<String>,
    #[serde(rename = "typeSpecificSettings", default)]
    pub type_specific_settings: WifiTypeSpecificSettings,
}

/// The network a robot should join. `metaData.force` asks for the change
/// even if the robot is already provisioned.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "__class", rename = "ValetudoWifiConfiguration")]
pub struct ValetudoWifiConfiguration {
    #[serde(rename = "metaData", default)]
    pub meta_data: MetaData,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssid: Option<String>,
    pub credentials: WifiCredentials,
}

impl ValetudoWifiConfiguration {
    pub fn new(ssid: Option<String>, credentials: WifiCredentials, force: bool) -> Self {
        let mut meta_data = MetaData::new();
        meta_data.insert("force".into(), force.into());
        Self {
            meta_data,
            ssid,
            credentials,
        }
    }

    pub fn force(&self) -> bool {
        self.meta_data.get("force") == Some(&Json::Bool(true))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WifiNetworkDetails {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssid: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number::option"
    )]
    pub signal: Option<f64>,
}

/// A network found by a Wi-Fi scan.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "__class", rename = "ValetudoWifiNetwork")]
pub struct ValetudoWifiNetwork {
    #[serde(rename = "metaData", default)]
    pub meta_data: MetaData,
    pub bssid: String,
    pub details: WifiNetworkDetails,
}

impl ValetudoWifiNetwork {
    pub fn new(bssid: impl Into<String>, ssid: Option<&str>, signal: Option<f64>) -> Self {
        Self {
            meta_data: MetaData::new(),
            bssid: bssid.into(),
            details: WifiNetworkDetails {
                ssid: ssid.map(str::to_owned),
                signal,
            },
        }
    }
}

string_enum!(WifiState {
    Connected => "connected",
    NotConnected => "not_connected",
    Unknown => "unknown",
});

pub mod wifi_frequency {
    pub const W2_4GHZ: &str = "2.4ghz";
    pub const W5GHZ: &str = "5ghz";
}

/// The robot's Wi-Fi connection. `details` is a JSON object whose members
/// (`ssid`, `bssid`, `signal`, `upspeed`, `downspeed`, `ips`, `frequency`)
/// are all optional and keep the order the robot implementation set them in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "__class", rename = "ValetudoWifiStatus")]
pub struct ValetudoWifiStatus {
    #[serde(rename = "metaData", default)]
    pub meta_data: MetaData,
    pub state: WifiState,
    #[serde(default)]
    pub details: MetaData,
}

impl ValetudoWifiStatus {
    pub fn new(state: WifiState, details: MetaData) -> Self {
        Self {
            meta_data: MetaData::new(),
            state,
            details,
        }
    }

    pub fn ssid(&self) -> Option<&str> {
        self.details.get("ssid").and_then(Json::as_str)
    }

    pub fn bssid(&self) -> Option<&str> {
        self.details.get("bssid").and_then(Json::as_str)
    }

    pub fn signal(&self) -> Option<f64> {
        self.details.get("signal").and_then(Json::as_f64)
    }

    pub fn frequency(&self) -> Option<&str> {
        self.details.get("frequency").and_then(Json::as_str)
    }

    pub fn ips(&self) -> Vec<&str> {
        self.details
            .get("ips")
            .and_then(Json::as_array)
            .map(|ips| ips.iter().filter_map(Json::as_str).collect())
            .unwrap_or_default()
    }
}

// --- quirks ---

/// A firmware-specific setting as the API lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SerializedQuirk {
    pub id: String,
    pub options: Vec<String>,
    pub title: String,
    pub description: String,
    pub value: String,
}

// --- values of the "pick one" capabilities ---

string_enum!(AutoEmptyDockAutoEmptyDuration {
    Auto => "auto",
    Short => "short",
    Medium => "medium",
    Long => "long",
});

string_enum!(AutoEmptyDockAutoEmptyInterval {
    Off => "off",
    Infrequent => "infrequent",
    Normal => "normal",
    Frequent => "frequent",
});

string_enum!(CarpetSensorMode {
    Off => "off",
    Avoid => "avoid",
    Lift => "lift",
    Detach => "detach",
});

string_enum!(CleanRoute {
    Normal => "normal",
    Quick => "quick",
    Intensive => "intensive",
    Deep => "deep",
});

string_enum!(MopDockMopDryingTime {
    TwoHours => "2h",
    ThreeHours => "3h",
    FourHours => "4h",
    FiveHours => "5h",
    Cold => "cold",
    Quiet => "quiet",
});

string_enum!(MopDockMopWashTemperature {
    Cold => "cold",
    Warm => "warm",
    Hot => "hot",
    Scalding => "scalding",
    Boiling => "boiling",
});

string_enum!(ImageFileFormat { Png => "png", Jpg => "jpg" });

impl ImageFileFormat {
    pub fn content_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpg => "image/jpeg",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s<T: Serialize>(v: &T) -> String {
        serde_json::to_string(v).unwrap()
    }

    fn area() -> AreaPoints {
        AreaPoints {
            p_a: Coordinate::new(1.0, 2.0),
            p_b: Coordinate::new(3.0, 2.0),
            p_c: Coordinate::new(3.0, 4.5),
            p_d: Coordinate::new(1.0, 4.5),
        }
    }

    #[test]
    fn numbers_print_as_in_javascript() {
        assert_eq!(s(&Coordinate::new(80.0, -0.0)), r#"{"x":80,"y":0}"#);
        assert_eq!(s(&Coordinate::new(72.2, -1.5)), r#"{"x":72.2,"y":-1.5}"#);
        assert_eq!(json_number(5.0), serde_json::json!(5));
        assert_eq!(json_number(f64::NAN), Json::Null);
    }

    #[test]
    fn consumable_and_data_point() {
        let c = ValetudoConsumable::new(
            ConsumableType::Brush,
            ConsumableSubType::SideRight,
            30.0,
            ConsumableUnit::Minutes,
        );
        assert_eq!(
            s(&c),
            r#"{"__class":"ValetudoConsumable","metaData":{},"type":"brush","subType":"side_right","remaining":{"value":30,"unit":"minutes"}}"#
        );
        assert_eq!(
            serde_json::from_str::<ValetudoConsumable>(&s(&c)).unwrap(),
            c
        );
        let d = ValetudoDataPoint::new("2026-01-01T00:00:00.000Z", DataPointType::Area, 630000.0);
        assert_eq!(
            s(&d),
            r#"{"__class":"ValetudoDataPoint","metaData":{},"timestamp":"2026-01-01T00:00:00.000Z","type":"area","value":630000}"#
        );
    }

    #[test]
    fn dnd_omits_what_is_undefined() {
        let full = ValetudoDNDConfiguration::new(
            Some(true),
            ScheduleTime::new(22, 0),
            ScheduleTime::new(8, 0),
        );
        assert_eq!(
            s(&full),
            r#"{"__class":"ValetudoDNDConfiguration","metaData":{},"enabled":true,"start":{"hour":22,"minute":0},"end":{"hour":8,"minute":0}}"#
        );
        let partial = ValetudoDNDConfiguration::new(
            None,
            ScheduleTime {
                hour: Some(1),
                minute: None,
            },
            ScheduleTime::default(),
        );
        assert_eq!(
            s(&partial),
            r#"{"__class":"ValetudoDNDConfiguration","metaData":{},"start":{"hour":1},"end":{}}"#
        );
    }

    #[test]
    fn zones_walls_and_restrictions() {
        assert_eq!(
            s(&ValetudoZone::new(area())),
            r#"{"__class":"ValetudoZone","metaData":{},"points":{"pA":{"x":1,"y":2},"pB":{"x":3,"y":2},"pC":{"x":3,"y":4.5},"pD":{"x":1,"y":4.5}}}"#
        );
        let r = ValetudoVirtualRestrictions::new(
            vec![ValetudoVirtualWall::new(LinePoints {
                p_a: Coordinate::new(0.0, 0.0),
                p_b: Coordinate::new(5.0, 5.0),
            })],
            vec![ValetudoRestrictedZone::new(
                area(),
                Some(RestrictedZoneType::Mop),
            )],
        );
        assert_eq!(
            s(&r),
            concat!(
                r#"{"__class":"ValetudoVirtualRestrictions","metaData":{},"virtualWalls":["#,
                r#"{"__class":"ValetudoVirtualWall","metaData":{},"points":{"pA":{"x":0,"y":0},"pB":{"x":5,"y":5}}}],"#,
                r#""restrictedZones":[{"__class":"ValetudoRestrictedZone","metaData":{},"points":{"pA":{"x":1,"y":2},"pB":{"x":3,"y":2},"pC":{"x":3,"y":4.5},"pD":{"x":1,"y":4.5}},"type":"mop"}]}"#
            )
        );
        assert_eq!(
            s(&ValetudoGoToLocation::new(10.0, 20.0)),
            r#"{"__class":"ValetudoGoToLocation","metaData":{},"coordinates":{"x":10,"y":20}}"#
        );
    }

    #[test]
    fn movement_vector_is_range_checked() {
        assert_eq!(
            ValetudoManualMovementVector::new(1.5, 0.0).unwrap_err(),
            "Velocity must be between -1 and 1"
        );
        assert_eq!(
            ValetudoManualMovementVector::new(1.0, -181.0).unwrap_err(),
            "Angle must be between -180 and 180"
        );
        assert_eq!(
            s(&ValetudoManualMovementVector::new(-1.0, 180.0).unwrap()),
            r#"{"__class":"ValetudoManualMovementVector","metaData":{},"velocity":-1,"angle":180}"#
        );
    }

    #[test]
    fn annotations_need_two_points() {
        let p = Coordinate::new(0.0, 0.0);
        assert_eq!(
            ValetudoMapAnnotation::new(MapAnnotationType::Ramp, vec![p]).unwrap_err(),
            "Annotations require at least 2 points"
        );
        assert_eq!(
            s(&ValetudoMapAnnotation::new(MapAnnotationType::Curtain, vec![p, p]).unwrap()),
            r#"{"__class":"ValetudoMapAnnotation","metaData":{},"type":"curtain","points":[{"x":0,"y":0},{"x":0,"y":0}]}"#
        );
        assert_eq!(
            s(&ValetudoMapSnapshot::new("7")),
            r#"{"__class":"ValetudoMapSnapshot","metaData":{},"id":"7"}"#
        );
    }

    #[test]
    fn voice_pack_status_and_robot_error() {
        assert_eq!(
            s(&ValetudoVoicePackOperationStatus::new(
                VoicePackOperationStatusType::Idle,
                None
            )),
            r#"{"__class":"ValetudoVoicePackOperationStatus","metaData":{},"type":"idle"}"#
        );
        assert_eq!(
            s(&ValetudoVoicePackOperationStatus::new(
                VoicePackOperationStatusType::Downloading,
                Some(40.0)
            )),
            r#"{"__class":"ValetudoVoicePackOperationStatus","metaData":{},"type":"downloading","progress":40}"#
        );
        let e = ValetudoRobotError {
            meta_data: MetaData::new(),
            severity: RobotErrorSeverity {
                kind: RobotErrorSeverityKind::Transient,
                level: RobotErrorSeverityLevel::Warning,
            },
            subsystem: RobotErrorSubsystem::Motors,
            message: "Wheel stuck".into(),
            vendor_error_code: "12".into(),
        };
        assert_eq!(
            s(&e),
            r#"{"__class":"ValetudoRobotError","metaData":{},"severity":{"kind":"transient","level":"warning"},"subsystem":"motors","message":"Wheel stuck","vendorErrorCode":"12"}"#
        );
    }

    #[test]
    fn wifi_entities() {
        let c = ValetudoWifiConfiguration::new(
            Some("net".into()),
            WifiCredentials {
                type_: Some(wifi_credentials_type::WPA2_PSK.into()),
                type_specific_settings: WifiTypeSpecificSettings {
                    password: Some("pw".into()),
                },
            },
            true,
        );
        assert!(c.force());
        assert_eq!(
            s(&c),
            r#"{"__class":"ValetudoWifiConfiguration","metaData":{"force":true},"ssid":"net","credentials":{"type":"wpa2_psk","typeSpecificSettings":{"password":"pw"}}}"#
        );
        assert_eq!(
            s(&ValetudoWifiNetwork::new("aa:bb", Some("x"), Some(-50.0))),
            r#"{"__class":"ValetudoWifiNetwork","metaData":{},"bssid":"aa:bb","details":{"ssid":"x","signal":-50}}"#
        );
        assert_eq!(
            s(&ValetudoWifiNetwork::new("aa:bb", None, None)),
            r#"{"__class":"ValetudoWifiNetwork","metaData":{},"bssid":"aa:bb","details":{}}"#
        );
        let mut details = MetaData::new();
        details.insert("signal".into(), json_number(-42.0));
        details.insert("ssid".into(), "x".into());
        let status = ValetudoWifiStatus::new(WifiState::Connected, details);
        assert_eq!(
            s(&status),
            r#"{"__class":"ValetudoWifiStatus","metaData":{},"state":"connected","details":{"signal":-42,"ssid":"x"}}"#
        );
        assert_eq!(status.ssid(), Some("x"));
        assert_eq!(status.signal(), Some(-42.0));
        assert!(status.ips().is_empty());
    }
}
