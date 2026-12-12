//! Request and response shapes of the backend's REST API.
//!
//! State attributes and the map come from `valetudo-types`; everything else
//! the API speaks is defined here. Open-ended string unions (consumable
//! types, wifi states, ...) stay `String` so that a newer backend does not
//! break decoding; the values the UI branches on are listed as constants or
//! small enums.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use valetudo_types::map::{ValetudoMap, ValetudoMapSegment};
use valetudo_types::state::{AttachmentType, DockComponentType, PresetType, StateAttribute};
use valetudo_types::{Json, JsonMap, MetaData};

/// An enum that travels as a fixed set of strings.
macro_rules! string_enum {
    ($(#[$m:meta])* $name:ident { $($variant:ident => $s:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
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

string_enum!(
    /// Everything a robot may support. The UI is gated on these.
    Capability {
    AutoEmptyDockAutoEmptyIntervalControl => "AutoEmptyDockAutoEmptyIntervalControlCapability",
    AutoEmptyDockAutoEmptyDurationControl => "AutoEmptyDockAutoEmptyDurationControlCapability",
    AutoEmptyDockManualTrigger => "AutoEmptyDockManualTriggerCapability",
    BasicControl => "BasicControlCapability",
    CarpetModeControl => "CarpetModeControlCapability",
    CarpetSensorModeControl => "CarpetSensorModeControlCapability",
    CameraLightControl => "CameraLightControlCapability",
    CleanRouteControl => "CleanRouteControlCapability",
    CollisionAvoidantNavigation => "CollisionAvoidantNavigationControlCapability",
    CombinedVirtualRestrictions => "CombinedVirtualRestrictionsCapability",
    ConsumableMonitoring => "ConsumableMonitoringCapability",
    CurrentStatistics => "CurrentStatisticsCapability",
    DoNotDisturb => "DoNotDisturbCapability",
    FanSpeedControl => "FanSpeedControlCapability",
    FloorMaterialDirectionAwareNavigationControl => "FloorMaterialDirectionAwareNavigationControlCapability",
    GoToLocation => "GoToLocationCapability",
    KeyLock => "KeyLockCapability",
    Locate => "LocateCapability",
    ManualControl => "ManualControlCapability",
    HighResolutionManualControl => "HighResolutionManualControlCapability",
    MapReset => "MapResetCapability",
    MapSegmentEdit => "MapSegmentEditCapability",
    MapSegmentRename => "MapSegmentRenameCapability",
    MapSegmentMaterialControl => "MapSegmentMaterialControlCapability",
    MapSegmentation => "MapSegmentationCapability",
    MapSnapshot => "MapSnapshotCapability",
    MappingPass => "MappingPassCapability",
    MopDockMopWashTemperatureControl => "MopDockMopWashTemperatureControlCapability",
    MopDockMopDryingTimeControl => "MopDockMopDryingTimeControlCapability",
    ObstacleAvoidanceControl => "ObstacleAvoidanceControlCapability",
    PetObstacleAvoidanceControl => "PetObstacleAvoidanceControlCapability",
    MopExtensionControl => "MopExtensionControlCapability",
    MopTwistControl => "MopTwistControlCapability",
    MopExtensionFurnitureLegHandlingControl => "MopExtensionFurnitureLegHandlingControlCapability",
    MopDockCleanManualTrigger => "MopDockCleanManualTriggerCapability",
    MopDockDryManualTrigger => "MopDockDryManualTriggerCapability",
    MopDockMopAutoDryingControl => "MopDockMopAutoDryingControlCapability",
    OperationModeControl => "OperationModeControlCapability",
    PersistentMapControl => "PersistentMapControlCapability",
    SpeakerTest => "SpeakerTestCapability",
    SpeakerVolumeControl => "SpeakerVolumeControlCapability",
    TotalStatistics => "TotalStatisticsCapability",
    VoicePackManagement => "VoicePackManagementCapability",
    WaterUsageControl => "WaterUsageControlCapability",
    WifiConfiguration => "WifiConfigurationCapability",
    WifiScan => "WifiScanCapability",
    ZoneCleaning => "ZoneCleaningCapability",
    Quirks => "QuirksCapability",
    ObstacleImages => "ObstacleImagesCapability",
    MapAnnotations => "MapAnnotationsCapability",
    Duststreaming => "DuststreamingCapability",
});

/// Keeps the capabilities this frontend knows; a newer backend may list more.
pub fn parse_capabilities(names: &[String]) -> Vec<Capability> {
    names.iter().filter_map(|n| Capability::parse(n)).collect()
}

/// The preset attribute a preset-selection capability controls.
pub fn capability_to_preset_type(capability: Capability) -> Option<PresetType> {
    match capability {
        Capability::FanSpeedControl => Some(PresetType::FanSpeed),
        Capability::WaterUsageControl => Some(PresetType::WaterGrade),
        Capability::OperationModeControl => Some(PresetType::OperationMode),
        _ => None,
    }
}

/// Decodes the attribute list, skipping entries of a class (or with a value)
/// this build does not model rather than rejecting the whole list.
pub fn parse_state_attributes(json: &str) -> Result<Vec<StateAttribute>, serde_json::Error> {
    let raw: Vec<Json> = serde_json::from_str(json)?;
    Ok(raw
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect())
}

/// Decodes a map. Layers stay run-length compressed; the renderer walks the
/// runs directly.
pub fn parse_map(json: &str) -> Result<ValetudoMap, serde_json::Error> {
    serde_json::from_str(json)
}

// --- geometry and map actions -------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    /// The robot wants whole map units.
    pub fn floored(self) -> Self {
        Self {
            x: self.x.floor(),
            y: self.y.floor(),
        }
    }

    /// Floored and written as integers (`12`, not `12.0`), which is what
    /// the original sends and what a strictly typed backend expects.
    pub fn to_floored_json(self) -> Json {
        serde_json::json!({ "x": self.x.floor() as i64, "y": self.y.floor() as i64 })
    }
}

/// Corners of a rectangle, clockwise from the top left.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ZonePoints {
    #[serde(rename = "pA")]
    pub p_a: Point,
    #[serde(rename = "pB")]
    pub p_b: Point,
    #[serde(rename = "pC")]
    pub p_c: Point,
    #[serde(rename = "pD")]
    pub p_d: Point,
}

impl ZonePoints {
    pub fn floored(self) -> Self {
        Self {
            p_a: self.p_a.floored(),
            p_b: self.p_b.floored(),
            p_c: self.p_c.floored(),
            p_d: self.p_d.floored(),
        }
    }

    /// See [`Point::to_floored_json`].
    pub fn to_floored_json(self) -> Json {
        serde_json::json!({
            "pA": self.p_a.to_floored_json(),
            "pB": self.p_b.to_floored_json(),
            "pC": self.p_c.to_floored_json(),
            "pD": self.p_d.to_floored_json(),
        })
    }
}

/// Both ends of a line.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinePoints {
    #[serde(rename = "pA")]
    pub p_a: Point,
    #[serde(rename = "pB")]
    pub p_b: Point,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Zone {
    pub points: ZonePoints,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ZoneActionRequestParameters {
    pub zones: Vec<Zone>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iterations: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MinMax {
    pub min: u32,
    pub max: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZoneProperties {
    pub zone_count: MinMax,
    pub iteration_count: MinMax,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MapSegmentationProperties {
    pub iteration_count: MinMax,
    pub custom_order_support: bool,
}

/// A segment as listed by the segmentation capability.
pub type Segment = ValetudoMapSegment;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapSegmentationActionRequestParameters {
    pub segment_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iterations: Option<u32>,
    #[serde(
        rename = "customOrder",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub custom_order: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapSegmentEditJoinRequestParameters {
    pub segment_a_id: String,
    pub segment_b_id: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MapSegmentEditSplitRequestParameters {
    pub segment_id: String,
    #[serde(rename = "pA")]
    pub p_a: Point,
    #[serde(rename = "pB")]
    pub p_b: Point,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapSegmentRenameRequestParameters {
    pub segment_id: String,
    pub name: String,
}

/// `material` is one of `valetudo_types::map::material`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapSegmentMaterialControlRequestParameters {
    pub segment_id: String,
    pub material: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MapSegmentMaterialControlProperties {
    pub supported_materials: Vec<String>,
}

string_enum!(ValetudoRestrictedZoneType { Regular => "regular", Mop => "mop" });

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ValetudoRestrictedZone {
    #[serde(rename = "type")]
    pub type_: ValetudoRestrictedZoneType,
    pub points: ZonePoints,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ValetudoVirtualWall {
    pub points: LinePoints,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CombinedVirtualRestrictionsUpdateRequestParameters {
    pub virtual_walls: Vec<ValetudoVirtualWall>,
    pub restricted_zones: Vec<ValetudoRestrictedZone>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CombinedVirtualRestrictionsProperties {
    pub supported_restricted_zone_types: Vec<ValetudoRestrictedZoneType>,
}

string_enum!(ValetudoMapAnnotationType {
    Threshold => "threshold",
    Curtain => "curtain",
    Ramp => "ramp",
});

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ValetudoMapAnnotation {
    #[serde(rename = "type")]
    pub type_: ValetudoMapAnnotationType,
    pub points: Vec<Point>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MapAnnotationsProperties {
    pub supported_annotation_types: Vec<ValetudoMapAnnotationType>,
}

// --- robot and valetudo information --------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelDetails {
    #[serde(default)]
    pub supported_attachments: Vec<AttachmentType>,
    #[serde(default)]
    pub supported_dock_components: Vec<DockComponentType>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RobotInformation {
    pub manufacturer: String,
    pub model_name: String,
    #[serde(default)]
    pub model_details: ModelDetails,
    pub implementation: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RobotProperties {
    pub firmware_version: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValetudoInformation {
    pub embedded: bool,
    pub system_id: String,
    pub welcome_dialog_dismissed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValetudoVersion {
    pub release: String,
    pub commit: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValetudoCustomizations {
    pub friendly_name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SystemMemoryInfo {
    pub total: f64,
    pub free: f64,
    pub valetudo_current: f64,
    pub valetudo_max: f64,
}

/// Load averages over one, five and fifteen minutes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SystemLoad {
    #[serde(rename = "1")]
    pub one: f64,
    #[serde(rename = "5")]
    pub five: f64,
    #[serde(rename = "15")]
    pub fifteen: f64,
}

/// Share of time per kind of work, in percent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CpuUsage {
    pub user: f64,
    pub nice: f64,
    pub sys: f64,
    pub idle: f64,
    pub irq: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CpuInfo {
    pub usage: CpuUsage,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SystemHostInfo {
    pub hostname: String,
    pub arch: String,
    pub mem: SystemMemoryInfo,
    pub uptime: f64,
    pub load: SystemLoad,
    #[serde(default)]
    pub cpus: Vec<CpuInfo>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoenixInfo {
    pub can_reincarnate: bool,
    pub generation: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemRuntimeInfo {
    pub uptime: f64,
    #[serde(default)]
    pub argv: Vec<String>,
    #[serde(default)]
    pub exec_argv: Vec<String>,
    #[serde(default)]
    pub exec_path: String,
    #[serde(default)]
    pub uid: i64,
    #[serde(default)]
    pub gid: i64,
    #[serde(default)]
    pub pid: i64,
    #[serde(default)]
    pub versions: BTreeMap<String, String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Absent on backends that cannot restart themselves.
    #[serde(default)]
    pub phoenix: PhoenixInfo,
}

// --- consumables ---------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConsumableRemaining {
    pub value: f64,
    /// `minutes` or `percent`.
    pub unit: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConsumableState {
    #[serde(rename = "type")]
    pub type_: String,
    #[serde(rename = "subType", default, skip_serializing_if = "Option::is_none")]
    pub sub_type: Option<String>,
    pub remaining: ConsumableRemaining,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsumableId {
    #[serde(rename = "type")]
    pub type_: String,
    #[serde(rename = "subType", default, skip_serializing_if = "Option::is_none")]
    pub sub_type: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConsumableMeta {
    #[serde(rename = "type")]
    pub type_: String,
    #[serde(rename = "subType")]
    pub sub_type: String,
    pub unit: String,
    #[serde(rename = "maxValue", default, skip_serializing_if = "Option::is_none")]
    pub max_value: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsumableProperties {
    pub available_consumables: Vec<ConsumableMeta>,
}

// --- timers --------------------------------------------------------------

string_enum!(ValetudoTimerActionType {
    FullCleanup => "full_cleanup",
    SegmentCleanup => "segment_cleanup",
});

string_enum!(ValetudoTimerPreActionType {
    FanSpeedControl => "fan_speed_control",
    WaterUsageControl => "water_usage_control",
    OperationModeControl => "operation_mode_control",
});

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TimerAction {
    #[serde(rename = "type")]
    pub type_: ValetudoTimerActionType,
    #[serde(default)]
    pub params: JsonMap<String, Json>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TimerPreAction {
    #[serde(rename = "type")]
    pub type_: ValetudoTimerPreActionType,
    #[serde(default)]
    pub params: JsonMap<String, Json>,
}

/// A weekly schedule entry; `dow`, `hour` and `minute` are UTC.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Timer {
    pub id: String,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub dow: Vec<u8>,
    pub hour: u8,
    pub minute: u8,
    pub action: TimerAction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_actions: Option<Vec<TimerPreAction>>,
}

/// Timers by id.
pub type TimerInformation = BTreeMap<String, Timer>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimerProperties {
    pub supported_actions: Vec<ValetudoTimerActionType>,
    pub supported_pre_actions: Vec<ValetudoTimerPreActionType>,
}

// --- MQTT ----------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MQTTTlsConfiguration {
    pub enabled: bool,
    pub ca: String,
    pub ignore_certificate_errors: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MQTTCredentials {
    pub enabled: bool,
    pub username: String,
    pub password: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MQTTClientCertificate {
    pub enabled: bool,
    pub certificate: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MQTTAuthentication {
    pub credentials: MQTTCredentials,
    pub client_certificate: MQTTClientCertificate,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MQTTConnection {
    pub host: String,
    pub port: u16,
    pub tls: MQTTTlsConfiguration,
    pub authentication: MQTTAuthentication,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MQTTIdentity {
    pub identifier: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MQTTCustomizations {
    pub topic_prefix: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MQTTConfiguration {
    pub enabled: bool,
    pub connection: MQTTConnection,
    pub identity: MQTTIdentity,
    pub customizations: MQTTCustomizations,
    #[serde(default)]
    pub optional_exposed_capabilities: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MQTTTraffic {
    pub received: u64,
    pub sent: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MQTTMessageStats {
    pub count: MQTTTraffic,
    pub bytes: MQTTTraffic,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MQTTConnectionStats {
    pub connects: u64,
    pub disconnects: u64,
    pub reconnects: u64,
    pub errors: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MQTTStats {
    pub messages: MQTTMessageStats,
    pub connection: MQTTConnectionStats,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MQTTStatus {
    /// `init`, `ready`, `disconnected`, `lost` or `alert`.
    pub state: String,
    pub stats: MQTTStats,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MQTTDefaults {
    pub identity: MQTTIdentity,
    pub customizations: MQTTCustomizations,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MQTTProperties {
    pub defaults: MQTTDefaults,
    #[serde(default)]
    pub optional_exposable_capabilities: Vec<String>,
}

// --- connectivity --------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HTTPBasicAuthConfiguration {
    pub enabled: bool,
    pub username: String,
    pub password: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkAdvertisementConfiguration {
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkAdvertisementProperties {
    pub port: u16,
    pub zeroconf_hostname: String,
}

/// NTP client state class names.
pub mod ntp_state {
    pub const DISABLED: &str = "ValetudoNTPClientDisabledState";
    pub const ENABLED: &str = "ValetudoNTPClientEnabledState";
    pub const ERROR: &str = "ValetudoNTPClientErrorState";
    pub const SYNCED: &str = "ValetudoNTPClientSyncedState";
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NTPClientState {
    #[serde(rename = "__class")]
    pub class: String,
    pub timestamp: String,
    /// Kind of error, when in the error state.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub type_: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Clock offset in milliseconds, when synced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NTPClientStatus {
    pub state: NTPClientState,
    pub robot_time: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NTPClientConfiguration {
    pub enabled: bool,
    pub server: String,
    pub port: u16,
    pub interval: u64,
    pub timeout: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiTypeSpecificSettings {
    pub password: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiCredentials {
    /// Only `wpa2_psk` exists.
    #[serde(rename = "type")]
    pub type_: String,
    #[serde(rename = "typeSpecificSettings")]
    pub type_specific_settings: WifiTypeSpecificSettings,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiConfiguration {
    pub ssid: String,
    pub credentials: WifiCredentials,
}

impl WifiConfiguration {
    pub fn wpa2_psk(ssid: impl Into<String>, password: impl Into<String>) -> Self {
        Self {
            ssid: ssid.into(),
            credentials: WifiCredentials {
                type_: "wpa2_psk".into(),
                type_specific_settings: WifiTypeSpecificSettings {
                    password: password.into(),
                },
            },
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WifiStatusDetails {
    pub ssid: Option<String>,
    pub downspeed: Option<f64>,
    pub upspeed: Option<f64>,
    pub signal: Option<f64>,
    pub ips: Option<Vec<String>>,
    /// `2.4ghz` or `5ghz`.
    pub frequency: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WifiStatus {
    /// `connected`, `not_connected` or `unknown`.
    pub state: String,
    #[serde(default)]
    pub details: WifiStatusDetails,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WifiConfigurationProperties {
    pub provisioned_reconfiguration_supported: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WifiNetworkDetails {
    pub ssid: Option<String>,
    pub signal: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ValetudoWifiNetwork {
    pub bssid: String,
    #[serde(default)]
    pub details: WifiNetworkDetails,
}

// --- events --------------------------------------------------------------

/// Event class names the UI has a dedicated rendering for.
pub mod event_class {
    pub const CONSUMABLE_DEPLETED: &str = "ConsumableDepletedValetudoEvent";
    pub const ERROR_STATE: &str = "ErrorStateValetudoEvent";
    pub const PENDING_MAP_CHANGE: &str = "PendingMapChangeValetudoEvent";
    pub const DUST_BIN_FULL: &str = "DustBinFullValetudoEvent";
    pub const MOP_ATTACHMENT_REMINDER: &str = "MopAttachmentReminderValetudoEvent";
    pub const MISSING_RESOURCE: &str = "MissingResourceValetudoEvent";
    pub const VALETUDO_UPDATED: &str = "ValetudoUpdatedValetudoEvent";
    pub const VALETUDO_RUNTIME_ERROR: &str = "ValetudoRuntimeErrorValetudoEvent";
}

/// What a user may answer an event with.
pub mod event_interaction {
    pub const OK: &str = "ok";
    pub const YES: &str = "yes";
    pub const NO: &str = "no";
    pub const RESET: &str = "reset";
}

/// Something that happened and may want an answer. Which optional fields are
/// set depends on `class`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ValetudoEvent {
    #[serde(rename = "__class")]
    pub class: String,
    #[serde(rename = "metaData", default)]
    pub meta_data: MetaData,
    pub id: String,
    pub timestamp: String,
    pub processed: bool,
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub type_: Option<String>,
    #[serde(rename = "subType", default, skip_serializing_if = "Option::is_none")]
    pub sub_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(
        rename = "previousVersion",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub previous_version: Option<String>,
    #[serde(
        rename = "newVersion",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub new_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<u64>,
}

/// Decodes the event list. Current backends send an array (newest first);
/// an object keyed by id is accepted too and keeps its order.
pub fn parse_events(json: &str) -> Result<Vec<ValetudoEvent>, serde_json::Error> {
    match serde_json::from_str::<Json>(json)? {
        Json::Object(by_id) => by_id
            .into_iter()
            .map(|(_, v)| serde_json::from_value(v))
            .collect(),
        other => serde_json::from_value(other),
    }
}

// --- log -----------------------------------------------------------------

string_enum!(LogLevel {
    Trace => "trace",
    Debug => "debug",
    Info => "info",
    Warn => "warn",
    Error => "error",
});

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogLevelResponse {
    pub current: String,
    pub presets: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetLogLevelRequest {
    pub level: LogLevel,
}

// --- simple capability states --------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimpleToggleState {
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpeakerVolumeState {
    pub volume: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VoicePackOperationStatus {
    /// `idle`, `downloading`, `installing` or `error`.
    #[serde(rename = "type")]
    pub type_: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoicePackManagementStatus {
    pub current_language: String,
    pub operation_status: VoicePackOperationStatus,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoicePackManagementCommand {
    /// Only `download` exists.
    pub action: String,
    pub url: String,
    pub language: String,
    pub hash: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoNotDisturbTime {
    pub hour: u8,
    pub minute: u8,
}

/// Quiet hours; times are UTC.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoNotDisturbConfiguration {
    pub enabled: bool,
    pub start: DoNotDisturbTime,
    pub end: DoNotDisturbTime,
}

string_enum!(BasicControlCommand {
    Start => "start",
    Stop => "stop",
    Pause => "pause",
    Home => "home",
});

string_enum!(
    /// Starts or stops a manually triggered dock operation (mop wash, mop dry).
    DockTriggerCommand { Start => "start", Stop => "stop" }
);
pub type MopDockCleanManualTriggerCommand = DockTriggerCommand;
pub type MopDockDryManualTriggerCommand = DockTriggerCommand;

string_enum!(UpdaterCommand { Check => "check", Download => "download", Apply => "apply" });

string_enum!(ManualControlAction { Enable => "enable", Disable => "disable", Move => "move" });

string_enum!(ManualControlCommand {
    Forward => "forward",
    Backward => "backward",
    RotateClockwise => "rotate_clockwise",
    RotateCounterclockwise => "rotate_counterclockwise",
});

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualControlProperties {
    pub supported_movement_commands: Vec<ManualControlCommand>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManualControlInteraction {
    pub action: ManualControlAction,
    #[serde(
        rename = "movementCommand",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub movement_command: Option<ManualControlCommand>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ValetudoManualMovementVector {
    pub velocity: f64,
    pub angle: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct HighResolutionManualControlInteraction {
    pub action: ManualControlAction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vector: Option<ValetudoManualMovementVector>,
}

// --- updater -------------------------------------------------------------

/// Updater state class names.
pub mod updater_state {
    pub const IDLE: &str = "ValetudoUpdaterIdleState";
    pub const ERROR: &str = "ValetudoUpdaterErrorState";
    pub const APPROVAL_PENDING: &str = "ValetudoUpdaterApprovalPendingState";
    pub const DOWNLOADING: &str = "ValetudoUpdaterDownloadingState";
    pub const APPLY_PENDING: &str = "ValetudoUpdaterApplyPendingState";
    pub const DISABLED: &str = "ValetudoUpdaterDisabledState";
    pub const NO_UPDATE_REQUIRED: &str = "ValetudoUpdaterNoUpdateRequiredState";
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdaterConfiguration {
    /// `github` or `github_nightly`.
    pub update_provider: String,
}

/// Which optional fields are set depends on `class`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdaterState {
    #[serde(rename = "__class")]
    pub class: String,
    pub timestamp: String,
    /// May hold `progress` while downloading.
    #[serde(default)]
    pub meta_data: MetaData,
    #[serde(default)]
    pub busy: bool,
    /// Kind of error, when in the error state.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub type_: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_timestamp: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changelog: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_path: Option<String>,
}

impl UpdaterState {
    /// Download progress in percent, if the backend reports one.
    pub fn progress(&self) -> Option<f64> {
        self.meta_data.get("progress").and_then(Json::as_f64)
    }
}

// --- statistics and quirks -----------------------------------------------

string_enum!(ValetudoDataPointType { Count => "count", Time => "time", Area => "area" });

/// One statistic: a count, seconds or square centimetres.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ValetudoDataPoint {
    pub timestamp: String,
    #[serde(rename = "type")]
    pub type_: ValetudoDataPointType,
    pub value: f64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatisticsProperties {
    pub available_statistics: Vec<ValetudoDataPointType>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quirk {
    pub id: String,
    pub options: Vec<String>,
    pub title: String,
    pub description: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetQuirkValueCommand {
    pub id: String,
    pub value: String,
}

// --- selectable settings -------------------------------------------------
// The selected value of each is a plain string out of the capability's
// `supported*` list.

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarpetSensorModePayload {
    pub mode: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CarpetSensorModeControlProperties {
    pub supported_modes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoEmptyDockAutoEmptyIntervalPayload {
    pub interval: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoEmptyDockAutoEmptyIntervalProperties {
    pub supported_intervals: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoEmptyDockAutoEmptyDurationPayload {
    pub duration: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoEmptyDockAutoEmptyDurationControlProperties {
    pub supported_durations: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MopDockMopWashTemperaturePayload {
    pub temperature: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MopDockMopWashTemperatureProperties {
    pub supported_temperatures: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MopDockMopDryingTimePayload {
    pub duration: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MopDockMopDryingTimeControlProperties {
    pub supported_durations: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanRoutePayload {
    pub route: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanRouteControlProperties {
    pub supported_routes: Vec<String>,
    #[serde(default)]
    pub mop_only: Vec<String>,
    #[serde(default)]
    pub one_time: Vec<String>,
}

// --- camera --------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageDimensions {
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObstacleImagesProperties {
    pub dimensions: ImageDimensions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuststreamingProperties {
    pub width: u32,
    pub height: u32,
    pub duststreamer_installed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuststreamingConfiguration {
    pub enabled: bool,
}

#[cfg(test)]
mod tests {
    //! The JSON samples were captured from the original backend running the
    //! mock robot.

    use super::*;
    use valetudo_types::state::{AttributeClass, StatusValue};

    fn de<T: serde::de::DeserializeOwned>(json: &str) -> T {
        serde_json::from_str(json).unwrap_or_else(|e| panic!("{e}: {json}"))
    }

    #[test]
    fn capabilities_round_trip_and_drop_unknown_names() {
        for c in Capability::ALL {
            assert_eq!(Capability::parse(c.as_str()), Some(*c));
            assert!(c.as_str().ends_with("Capability"));
        }
        assert_eq!(Capability::ALL.len(), 51);
        let names: Vec<String> =
            de(r#"["BasicControlCapability","SomeFutureCapability","ZoneCleaningCapability"]"#);
        assert_eq!(
            parse_capabilities(&names),
            vec![Capability::BasicControl, Capability::ZoneCleaning]
        );
        assert_eq!(
            serde_json::to_string(&Capability::CollisionAvoidantNavigation).unwrap(),
            r#""CollisionAvoidantNavigationControlCapability""#
        );
        assert_eq!(
            capability_to_preset_type(Capability::WaterUsageControl),
            Some(PresetType::WaterGrade)
        );
        assert_eq!(capability_to_preset_type(Capability::Locate), None);
    }

    #[test]
    fn state_attributes_skip_what_is_not_modelled() {
        let json = r#"[{"__class":"AttachmentStateAttribute","metaData":{},"type":"dustbin","attached":false},
            {"__class":"DockComponentStateAttribute","metaData":{},"type":"water_tank_clean","value":"unknown"},
            {"__class":"BrandNewStateAttribute","metaData":{},"value":1},
            {"__class":"StatusStateAttribute","metaData":{},"value":"docked","flag":"none"},
            {"__class":"StatusStateAttribute","metaData":{},"value":"levitating","flag":"none"},
            {"__class":"BatteryStateAttribute","metaData":{},"level":100,"flag":"none"},
            {"__class":"PresetSelectionStateAttribute","metaData":{},"type":"fan_speed","value":"medium"}]"#;
        let attrs = parse_state_attributes(json).unwrap();
        assert_eq!(attrs.len(), 5);
        assert_eq!(attrs[2].class(), AttributeClass::Status);
        assert!(matches!(
            attrs[2],
            StateAttribute::Status {
                value: StatusValue::Docked,
                ..
            }
        ));
        assert!(parse_state_attributes("{}").is_err());
    }

    #[test]
    fn map_keeps_compressed_pixels() {
        let json = r#"{"__class":"ValetudoMap","metaData":{"version":2,"nonce":"n","totalLayerArea":50},
            "size":{"x":10,"y":10},"pixelSize":5,
            "layers":[{"__class":"MapLayer","metaData":{"area":50},"type":"floor","pixels":[],
              "dimensions":{"x":{"min":0,"max":1,"mid":1,"avg":1},"y":{"min":0,"max":0,"mid":0,"avg":0},"pixelCount":2},
              "compressedPixels":[0,0,2]}],
            "entities":[{"__class":"PointMapEntity","metaData":{"angle":90},"points":[5,5],"type":"robot_position"}]}"#;
        let map = parse_map(json).unwrap();
        assert_eq!(map.layers[0].compressed_pixels, vec![0, 0, 2]);
        assert_eq!(map.entities[0].type_, "robot_position");
    }

    #[test]
    fn robot_and_valetudo_information() {
        let robot: RobotInformation = de(
            r#"{"manufacturer":"Valetudo","modelName":"MockValetudoRobot","modelDetails":{"supportedAttachments":["dustbin","watertank","mop"],"supportedDockComponents":["water_tank_clean","water_tank_dirty","detergent","dustbag"]},"implementation":"MockValetudoRobot"}"#,
        );
        assert_eq!(robot.model_name, "MockValetudoRobot");
        assert_eq!(robot.model_details.supported_attachments.len(), 3);
        assert_eq!(
            robot.model_details.supported_dock_components[3],
            DockComponentType::Dustbag
        );
        // Older backends do not list dock components.
        let robot: RobotInformation = de(
            r#"{"manufacturer":"a","modelName":"b","modelDetails":{"supportedAttachments":[]},"implementation":"c"}"#,
        );
        assert!(robot.model_details.supported_dock_components.is_empty());

        let info: ValetudoInformation = de(
            r#"{"embedded":false,"systemId":"BumpyDishonestGoldfinch","welcomeDialogDismissed":true}"#,
        );
        assert!(info.welcome_dialog_dismissed && !info.embedded);
        let version: ValetudoVersion =
            de(r#"{"release":"2026.10.0","commit":"08162e53081682d56c9e1b053a2df6e579851f9e"}"#);
        assert_eq!(version.release, "2026.10.0");
        let props: RobotProperties = de(r#"{"firmwareVersion":"2026.10.0"}"#);
        assert_eq!(props.firmware_version, "2026.10.0");
        let c: ValetudoCustomizations = de(r#"{"friendlyName":"Robo"}"#);
        assert_eq!(c.friendly_name, "Robo");
    }

    #[test]
    fn events() {
        let json = r#"[{"__class":"ErrorStateValetudoEvent","metaData":{},"id":"4ef48c39-5b42-4a01-956a-773fd9ad46cd","timestamp":"2026-12-10T11:49:12.874Z","processed":false,"message":"This is an error message"},
            {"__class":"PendingMapChangeValetudoEvent","metaData":{},"id":"pending_map_change","timestamp":"2026-12-10T11:49:12.874Z","processed":false},
            {"__class":"ConsumableDepletedValetudoEvent","metaData":{},"id":"x","timestamp":"2026-12-10T11:49:12.874Z","processed":true,"type":"filter","subType":"main"}]"#;
        let events = parse_events(json).unwrap();
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].class, event_class::ERROR_STATE);
        assert_eq!(
            events[0].message.as_deref(),
            Some("This is an error message")
        );
        assert_eq!(events[1].id, "pending_map_change");
        assert_eq!(events[2].sub_type.as_deref(), Some("main"));
        assert!(events[2].processed);

        // Keyed by id, as older backends answered.
        let keyed = r#"{"b":{"__class":"DustBinFullValetudoEvent","id":"b","timestamp":"t","processed":false},
            "a":{"__class":"DustBinFullValetudoEvent","id":"a","timestamp":"t","processed":false}}"#;
        let ids: Vec<String> = parse_events(keyed)
            .unwrap()
            .into_iter()
            .map(|e| e.id)
            .collect();
        assert_eq!(ids, ["b", "a"]);
    }

    #[test]
    fn timers() {
        let empty: TimerInformation = de("{}");
        assert!(empty.is_empty());
        let json = r#"{"7d2a":{"id":"7d2a","enabled":true,"label":"Morning","dow":[1,2,3],"hour":6,"minute":30,
            "action":{"type":"segment_cleanup","params":{"segment_ids":["foo_id"],"iterations":1,"custom_order":false}},
            "pre_actions":[{"type":"fan_speed_control","params":{"value":"low"}}]}}"#;
        let timers: TimerInformation = de(json);
        let t = &timers["7d2a"];
        assert_eq!(t.action.type_, ValetudoTimerActionType::SegmentCleanup);
        assert_eq!(t.action.params["segment_ids"][0], "foo_id");
        assert_eq!(
            t.pre_actions.as_ref().unwrap()[0].type_,
            ValetudoTimerPreActionType::FanSpeedControl
        );
        // What we send back is what we got.
        let again: Timer = de(&serde_json::to_string(t).unwrap());
        assert_eq!(&again, t);

        let props: TimerProperties = de(
            r#"{"supportedActions":["full_cleanup","segment_cleanup"],"supportedPreActions":["fan_speed_control","water_usage_control","operation_mode_control"]}"#,
        );
        assert_eq!(props.supported_pre_actions.len(), 3);
    }

    #[test]
    fn mqtt() {
        let json = r#"{"enabled":false,"connection":{"host":"foobar.example","port":1883,"tls":{"enabled":false,"ca":"","ignoreCertificateErrors":false},"authentication":{"credentials":{"enabled":false,"username":"","password":""},"clientCertificate":{"enabled":false,"certificate":"","key":""}}},"identity":{"identifier":""},"customizations":{"topicPrefix":""},"optionalExposedCapabilities":[]}"#;
        let config: MQTTConfiguration = de(json);
        assert_eq!(config.connection.port, 1883);
        // Sent back unchanged, key for key.
        assert_eq!(serde_json::to_string(&config).unwrap(), json);

        let status: MQTTStatus = de(
            r#"{"state":"disconnected","stats":{"messages":{"count":{"received":0,"sent":0},"bytes":{"received":0,"sent":0}},"connection":{"connects":0,"disconnects":0,"reconnects":0,"errors":0}}}"#,
        );
        assert_eq!(status.state, "disconnected");
        let props: MQTTProperties = de(
            r#"{"defaults":{"identity":{"identifier":"BumpyDishonestGoldfinch"},"customizations":{"topicPrefix":"valetudo"}},"optionalExposableCapabilities":["CarpetModeControlCapability","ConsumableMonitoringCapability"]}"#,
        );
        assert_eq!(props.defaults.customizations.topic_prefix, "valetudo");
        assert_eq!(props.optional_exposable_capabilities.len(), 2);
    }

    #[test]
    fn consumables() {
        let state: Vec<ConsumableState> = de(
            r#"[{"__class":"ValetudoConsumable","metaData":{},"type":"brush","subType":"main","remaining":{"value":60,"unit":"minutes"}},{"__class":"ValetudoConsumable","metaData":{},"type":"mop","subType":"main","remaining":{"value":1,"unit":"minutes"}}]"#,
        );
        assert_eq!(state[0].remaining.value, 60.0);
        assert_eq!(state[1].type_, "mop");
        let props: ConsumableProperties = de(
            r#"{"availableConsumables":[{"type":"brush","subType":"main","unit":"minutes","maxValue":60},{"type":"mop","subType":"main","unit":"percent"}]}"#,
        );
        assert_eq!(props.available_consumables[0].max_value, Some(60.0));
        assert_eq!(props.available_consumables[1].max_value, None);
    }

    #[test]
    fn wifi() {
        let status: WifiStatus = de(
            r#"{"__class":"ValetudoWifiStatus","metaData":{},"state":"connected","details":{"signal":-27,"upspeed":72.2,"downspeed":54,"ips":["192.168.100.100","fe80::1ff:fe23:4567:890a"],"frequency":"2.4ghz","ssid":"Valetudo Wi-Fi"}}"#,
        );
        assert_eq!(status.state, "connected");
        assert_eq!(status.details.signal, Some(-27.0));
        assert_eq!(status.details.ips.as_ref().map(Vec::len), Some(2));
        let networks: Vec<ValetudoWifiNetwork> = de(
            r#"[{"__class":"ValetudoWifiNetwork","metaData":{},"bssid":"23:CF:D7:E0:54:5E","details":{"ssid":"SingleAP","signal":-101}},{"__class":"ValetudoWifiNetwork","metaData":{},"bssid":"24:77:AF:A3:BF:96","details":{}}]"#,
        );
        assert_eq!(networks[0].details.ssid.as_deref(), Some("SingleAP"));
        assert_eq!(networks[1].details, WifiNetworkDetails::default());
        assert_eq!(
            serde_json::to_string(&WifiConfiguration::wpa2_psk("a", "b")).unwrap(),
            r#"{"ssid":"a","credentials":{"type":"wpa2_psk","typeSpecificSettings":{"password":"b"}}}"#
        );
    }

    #[test]
    fn updater_and_ntp() {
        let state: UpdaterState = de(
            r#"{"__class":"ValetudoUpdaterDisabledState","metaData":{},"timestamp":"2026-12-10T11:49:12.880Z","busy":false}"#,
        );
        assert_eq!(state.class, updater_state::DISABLED);
        assert_eq!(state.progress(), None);
        let state: UpdaterState = de(
            r#"{"__class":"ValetudoUpdaterDownloadingState","metaData":{"progress":42},"timestamp":"t","busy":true,"version":"2026.11.0","downloadUrl":"https://example.invalid/x"}"#,
        );
        assert_eq!(state.progress(), Some(42.0));
        assert_eq!(state.version.as_deref(), Some("2026.11.0"));
        assert!(state.download_url.is_some());
        let config: UpdaterConfiguration = de(r#"{"updateProvider":"github"}"#);
        assert_eq!(config.update_provider, "github");

        let ntp: NTPClientStatus = de(
            r#"{"state":{"__class":"ValetudoNTPClientDisabledState","metaData":{},"timestamp":"2026-12-10T11:49:22.879Z"},"robotTime":"2026-12-10T11:50:25.889Z"}"#,
        );
        assert_eq!(ntp.state.class, ntp_state::DISABLED);
        let config: NTPClientConfiguration = de(
            r#"{"enabled":false,"server":"valetudo.pool.ntp.org","port":123,"interval":28800000,"timeout":10000}"#,
        );
        assert_eq!(config.interval, 28_800_000);
    }

    #[test]
    fn statistics_and_map_action_properties() {
        let stats: Vec<ValetudoDataPoint> = de(
            r#"[{"__class":"ValetudoDataPoint","metaData":{},"timestamp":"2026-12-10T11:50:25.746Z","type":"time","value":1440},{"__class":"ValetudoDataPoint","metaData":{},"timestamp":"2026-12-10T11:50:25.746Z","type":"area","value":630000}]"#,
        );
        assert_eq!(stats[0].type_, ValetudoDataPointType::Time);
        assert_eq!(stats[1].value, 630_000.0);
        let props: StatisticsProperties = de(r#"{"availableStatistics":["time","area","count"]}"#);
        assert_eq!(props.available_statistics.len(), 3);

        let zones: ZoneProperties =
            de(r#"{"zoneCount":{"min":1,"max":1},"iterationCount":{"min":1,"max":1}}"#);
        assert_eq!(zones.zone_count.max, 1);
        let seg: MapSegmentationProperties =
            de(r#"{"iterationCount":{"min":1,"max":2},"customOrderSupport":true}"#);
        assert!(seg.custom_order_support && seg.iteration_count.max == 2);
        let segments: Vec<Segment> = de(
            r#"[{"__class":"ValetudoMapSegment","metaData":{},"id":"foo_id","name":"Foo"},{"__class":"ValetudoMapSegment","metaData":{},"id":"b774401e-4227-43bb-8fde-c166cfa7a028"}]"#,
        );
        assert_eq!(segments[0].name.as_deref(), Some("Foo"));
        assert_eq!(segments[1].name, None);
    }

    #[test]
    fn system_information() {
        let host: SystemHostInfo = de(
            r#"{"hostname":"host","arch":"x64","uptime":49078,"mem":{"total":25203204096,"free":20626526208,"valetudo_current":185114624,"valetudo_max":201490432},"load":{"1":0.1525,"5":0.17125,"15":0.18},"cpus":[{"usage":{"user":0,"nice":0,"sys":9.09,"idle":90.91,"irq":0}},{"usage":{"user":0,"nice":0,"sys":0,"idle":100,"irq":0}}]}"#,
        );
        assert_eq!(host.load.fifteen, 0.18);
        assert_eq!(host.cpus[0].usage.idle, 90.91);
        let runtime: SystemRuntimeInfo = de(
            r#"{"uptime":95,"argv":["/usr/bin/node","index.js"],"execArgv":[],"execPath":"/usr/bin/node","uid":1000,"gid":1000,"pid":1256053,"versions":{"node":"24.12.0","v8":"13.6.233.17-node.37"},"env":{"SHELL":"/bin/bash"}}"#,
        );
        assert_eq!(runtime.versions["node"], "24.12.0");
        assert_eq!(runtime.phoenix, PhoenixInfo::default());
    }

    #[test]
    fn small_capability_states() {
        let toggle: SimpleToggleState = de(r#"{"enabled":false}"#);
        assert!(!toggle.enabled);
        let volume: SpeakerVolumeState = de(r#"{"volume":80}"#);
        assert_eq!(volume.volume, 80.0);
        let voice: VoicePackManagementStatus = de(
            r#"{"currentLanguage":"EN","operationStatus":{"__class":"ValetudoVoicePackOperationStatus","metaData":{},"type":"idle"}}"#,
        );
        assert_eq!(voice.operation_status.type_, "idle");
        let dnd: DoNotDisturbConfiguration = de(
            r#"{"__class":"ValetudoDNDConfiguration","metaData":{},"enabled":true,"start":{"hour":22,"minute":0},"end":{"hour":8,"minute":0}}"#,
        );
        assert_eq!((dnd.start.hour, dnd.end.hour), (22, 8));
        let manual: ManualControlProperties = de(
            r#"{"supportedMovementCommands":["forward","backward","rotate_clockwise","rotate_counterclockwise"]}"#,
        );
        assert_eq!(manual.supported_movement_commands.len(), 4);
        let mode: CarpetSensorModePayload = de(r#"{"mode":"lift"}"#);
        assert_eq!(mode.mode, "lift");
        let modes: CarpetSensorModeControlProperties =
            de(r#"{"supportedModes":["lift","avoid","off"]}"#);
        assert_eq!(modes.supported_modes, ["lift", "avoid", "off"]);
        let level: LogLevelResponse =
            de(r#"{"current":"info","presets":["trace","debug","info","warn","error"]}"#);
        assert_eq!(LogLevel::parse(&level.current), Some(LogLevel::Info));
        let adv: NetworkAdvertisementProperties =
            de(r#"{"port":18580,"zeroconfHostname":"valetudo-bumpydishonestgoldfinch.local"}"#);
        assert_eq!(adv.port, 18580);
        let auth: HTTPBasicAuthConfiguration =
            de(r#"{"enabled":false,"username":"valetudo","password":""}"#);
        assert_eq!(auth.username, "valetudo");
    }

    #[test]
    fn request_bodies() {
        let p = Point { x: 12.7, y: -3.2 };
        assert_eq!(p.floored(), Point { x: 12.0, y: -4.0 });
        let zone = Zone {
            points: ZonePoints {
                p_a: p,
                p_b: p,
                p_c: p,
                p_d: p,
            },
        };
        assert_eq!(
            zone.points.to_floored_json().to_string(),
            r#"{"pA":{"x":12,"y":-4},"pB":{"x":12,"y":-4},"pC":{"x":12,"y":-4},"pD":{"x":12,"y":-4}}"#
        );
        let interaction = ManualControlInteraction {
            action: ManualControlAction::Move,
            movement_command: Some(ManualControlCommand::RotateClockwise),
        };
        assert_eq!(
            serde_json::to_string(&interaction).unwrap(),
            r#"{"action":"move","movementCommand":"rotate_clockwise"}"#
        );
        let enable = ManualControlInteraction {
            action: ManualControlAction::Enable,
            movement_command: None,
        };
        assert_eq!(
            serde_json::to_string(&enable).unwrap(),
            r#"{"action":"enable"}"#
        );
        let restrictions = CombinedVirtualRestrictionsUpdateRequestParameters::default();
        assert_eq!(
            serde_json::to_string(&restrictions).unwrap(),
            r#"{"virtualWalls":[],"restrictedZones":[]}"#
        );
        assert_eq!(BasicControlCommand::Home.as_str(), "home");
    }
}

// --- debug sensors (b108gl custom endpoint /api/v2/robot/debug/sensors) ---

/// One of the robot's voice-prompt audio files (b108gl custom endpoint).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct AudioFile {
    pub name: String,
    pub size: u64,
}

/// One saved (permanent) map on the robot (b108gl custom endpoint).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RobotMapEntry {
    pub id: i64,
    pub name: String,
    pub active: bool,
}

/// The robot's saved maps and which one is active.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct RobotMaps {
    #[serde(default)]
    pub current: Option<i64>,
    #[serde(default)]
    pub maps: Vec<RobotMapEntry>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct DebugSensors {
    pub state: Option<String>,
    pub cliff: Option<i64>,
    pub avoid: Option<i64>,
    pub ir0: Option<i64>,
    pub ir1: Option<i64>,
    pub duty: Option<DebugDuty>,
    pub curr: Option<DebugCurr>,
    pub bms: Option<DebugBms>,
    #[serde(default)]
    pub bump: DebugBump,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct DebugBump {
    pub last: Option<DebugBumpEvent>,
    #[serde(default)]
    pub events: Vec<DebugBumpEvent>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct DebugBumpEvent {
    pub time: String,
    pub v: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct DebugDuty {
    pub lwheel: Option<i64>,
    pub rwheel: Option<i64>,
    pub fan: Option<i64>,
    pub roll: Option<i64>,
    pub side: Option<i64>,
    pub pump: Option<i64>,
    pub lmop: Option<i64>,
    pub rmop: Option<i64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct DebugCurr {
    pub lwheel: Option<i64>,
    pub rwheel: Option<i64>,
    pub side: Option<i64>,
    pub roll: Option<i64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct DebugBms {
    pub mv: Option<i64>,
    pub ma: Option<i64>,
    pub soc: Option<i64>,
    pub temp: Option<i64>,
}
