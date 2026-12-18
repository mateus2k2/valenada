//! Xiaomi Robot Vacuum S20+ (`xiaomi.vacuum.b108gl`), SoC Amicro AM890.
//!
//! Local control over the plaintext MIOT loopback (see [`transport`]). This is a
//! from-scratch robot implementation for this model; the hard reverse-engineering
//! (loopback protocol, MIOT siid/piid/aiid map, root) is documented in the repo.

pub mod camera;
pub mod capabilities;
pub mod debug_sensors;
pub mod jpeg;
pub mod map;
pub mod timers;
pub mod transport;

use crate::config::Configuration;
use crate::core::capabilities::{
    basic_control, carpet_sensor_mode_control, combined_virtual_restrictions,
    consumable_monitoring, do_not_disturb, locate, manual_control, map_reset,
    mapping_pass, map_segment_edit, map_segment_rename, map_segmentation, preset_selection, quirks,
    simple_toggle, speaker_test, speaker_volume_control, statistics, voice_pack_management,
    wifi_configuration, wifi_scan, CapabilityType,
};
use crate::core::{ModelDetails, RobotCore, RobotState, ValetudoRobot, PROPERTY_FIRMWARE_VERSION};
use crate::events::ValetudoEventStore;
use serde_json::{json, Value as Json};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;
use transport::Transport;
use valetudo_types::state::{
    intensity, mode, AttachmentType, BatteryFlag, PresetType, StateAttribute, StatusFlag,
    StatusValue,
};

/// Host signature for `implementation: "auto"`.
pub fn autodetect() -> bool {
    std::path::Path::new("/usr/bin/wifi_app_server").exists()
        && std::path::Path::new("/usr/bin/demo_rplidar").exists()
}

fn model_details() -> ModelDetails {
    ModelDetails {
        supported_attachments: vec![AttachmentType::Dustbin, AttachmentType::Watertank],
        supported_dock_components: vec![],
    }
}

pub struct B108glValetudoRobot {
    core: Arc<RobotCore>,
    transport: Transport,
    /// mtime of the map object last loaded, to skip re-decoding an unchanged map.
    last_map: Mutex<Option<SystemTime>>,
    /// Fault value (siid2/piid2) seen on the previous poll, to debounce a fault:
    /// the firmware briefly parks a bogus multi-fault bitmask in this field while
    /// the robot is re-localizing, so we only surface a fault that persists for
    /// two polls in a row rather than flashing a scary error for one tick.
    last_fault: Mutex<u32>,
}

impl B108glValetudoRobot {
    pub fn create(
        config: Arc<Configuration>,
        events: Arc<ValetudoEventStore>,
    ) -> Arc<dyn ValetudoRobot> {
        // Read our own web-server port before `config` is moved; the transport
        // hands it to the app as the `/mapup` upload URL.
        let http_port = config
            .get_path(&["webserver", "port"])
            .as_u64()
            .unwrap_or(8080) as u16;
        let core = RobotCore::new(config, events, &model_details());
        let transport = Transport::new(http_port);

        core.register_capability(basic_control::register(
            capabilities::B108glBasicControl::new(transport.clone()),
        ));
        core.register_capability(preset_selection::register(
            CapabilityType::FanSpeedControl,
            capabilities::B108glFanSpeed::new(transport.clone(), core.clone()),
        ));
        core.register_capability(preset_selection::register(
            CapabilityType::WaterUsageControl,
            capabilities::B108glWaterUsage::new(transport.clone(), core.clone()),
        ));
        core.register_capability(preset_selection::register(
            CapabilityType::OperationModeControl,
            capabilities::B108glOperationMode::new(transport.clone(), core.clone()),
        ));
        core.register_capability(manual_control::register(
            capabilities::B108glManualControl::new(transport.clone()),
        ));
        core.register_capability(map_segmentation::register(
            capabilities::B108glMapSegmentation::new(transport.clone(), core.clone()),
        ));
        core.register_capability(map_segment_edit::register(
            capabilities::B108glMapSegmentEdit::new(transport.clone()),
        ));
        core.register_capability(map_segment_rename::register(
            capabilities::B108glMapSegmentRename::new(),
        ));
        core.register_capability(combined_virtual_restrictions::register(
            capabilities::B108glVirtualRestrictions::new(transport.clone(), core.clone()),
        ));
        core.register_capability(locate::register(capabilities::B108glLocate::new(
            transport.clone(),
        )));
        core.register_capability(mapping_pass::register(
            capabilities::B108glMappingPass::new(transport.clone()),
        ));
        core.register_capability(speaker_volume_control::register(
            capabilities::B108glSpeakerVolume::new(transport.clone()),
        ));
        core.register_capability(consumable_monitoring::register(
            capabilities::B108glConsumables::new(transport.clone(), core.clone()),
        ));
        core.register_capability(statistics::register(
            CapabilityType::CurrentStatistics,
            capabilities::B108glCurrentStatistics::new(transport.clone()),
        ));
        core.register_capability(statistics::register(
            CapabilityType::TotalStatistics,
            capabilities::B108glTotalStatistics::new(),
        ));
        core.register_capability(simple_toggle::register(
            CapabilityType::KeyLock,
            capabilities::B108glKeyLock::new(transport.clone()),
        ));
        core.register_capability(simple_toggle::register(
            CapabilityType::CarpetModeControl,
            capabilities::B108glCarpetMode::new(transport.clone()),
        ));
        core.register_capability(wifi_configuration::register(
            capabilities::B108glWifiConfiguration::new(),
        ));
        core.register_capability(voice_pack_management::register(
            capabilities::B108glVoicePack::new(transport.clone()),
        ));
        core.register_capability(do_not_disturb::register(
            capabilities::B108glDoNotDisturb::new(transport.clone()),
        ));
        // Go-to and zone cleaning are intentionally NOT registered on the S20+:
        // the firmware's rect clean (SLAM clean_rect) will not relocate across the
        // map, and the only pure-navigate primitive (goto_position) is inert on
        // this SLAM build. See workspace/ZONE_GOTO_ATTEMPTS.md for the full
        // investigation and why these were removed.
        core.register_capability(map_reset::register(capabilities::B108glMapReset::new(
            transport.clone(),
        )));
        core.register_capability(speaker_test::register(capabilities::B108glSpeakerTest::new(
            transport.clone(),
        )));
        core.register_capability(carpet_sensor_mode_control::register(
            capabilities::B108glCarpetSensorMode::new(transport.clone()),
        ));
        core.register_capability(quirks::register(capabilities::B108glQuirks::new(
            transport.clone(),
        )));
        core.register_capability(wifi_scan::register(capabilities::B108glWifiScan::new()));

        Arc::new(Self {
            core,
            transport,
            last_map: Mutex::new(None),
            last_fault: Mutex::new(0),
        })
    }

    /// Live robot pose `(x_mm, y_mm, angle_deg)` from siid7/piid4, if parseable.
    fn pose(&self) -> Option<(f64, f64, f64)> {
        let v = self.transport.prop(7, 4)?;
        // siid7/piid4 is normally the JSON string `{"position":[x,y,angle]}`
        // (also seen as a bare array or a plain "x,y,angle" string); x,y are mm.
        let nums: Vec<f64> = match &v {
            Json::Array(a) => a.iter().filter_map(Json::as_f64).collect(),
            Json::String(s) => serde_json::from_str::<Json>(s)
                .ok()
                .and_then(|o| o.get("position").and_then(|p| p.as_array().cloned()))
                .map(|a| a.iter().filter_map(Json::as_f64).collect())
                .unwrap_or_else(|| {
                    s.split([',', ' ', '[', ']'])
                        .filter_map(|x| x.trim().parse().ok())
                        .collect()
                }),
            _ => v
                .get("position")
                .and_then(Json::as_array)
                .map(|a| a.iter().filter_map(Json::as_f64).collect())
                .unwrap_or_default(),
        };
        (nums.len() >= 2).then(|| (nums[0], nums[1], nums.get(2).copied().unwrap_or(0.0)))
    }

    /// Reload + convert the latest captured map object when it has changed.
    fn refresh_map(&self) {
        let dir = map::map_dir();
        let mtime = map::latest_mtime(dir);
        if mtime.is_some() && *self.last_map.lock().unwrap() == mtime {
            return;
        }
        if let Some(j) = map::load_latest(dir) {
            if let Some(m) = map::to_valetudo_map(&j, self.pose()) {
                self.core.set_map(m);
                self.core.emit_map_updated();
                *self.last_map.lock().unwrap() = mtime;
            }
        }
    }
}

/// Current fan-speed preset name for MIOT suction-level (siid2/piid8).
fn fan_preset_name(v: i64) -> Option<&'static str> {
    match v {
        1 => Some(intensity::LOW),
        2 => Some(intensity::MEDIUM),
        3 => Some(intensity::HIGH),
        4 => Some(intensity::MAX),
        _ => None,
    }
}

/// Current water-usage preset name for MIOT mop-water-output (siid2/piid9).
fn water_preset_name(v: i64) -> Option<&'static str> {
    match v {
        0 => Some(intensity::OFF),
        1 => Some(intensity::LOW),
        2 => Some(intensity::MEDIUM),
        3 => Some(intensity::HIGH),
        _ => None,
    }
}

/// Current operation-mode preset name for MIOT sweep-mop-type (siid2/piid3).
fn operation_mode_name(v: i64) -> Option<&'static str> {
    match v {
        1 => Some(mode::VACUUM),
        2 => Some(mode::MOP),
        3 => Some(mode::VACUUM_AND_MOP),
        4 => Some(mode::VACUUM_THEN_MOP),
        _ => None,
    }
}

/// Map the MIOT status enum (siid2/piid1) to Valetudo's status.
/// Fault (siid2/piid2) is a bitmask; bit order from wifi_app_server's fault
/// table (validated on the robot: bit3 lds, bit13 front bumper, bit18 stuck).
const FAULT_BITS: &[&str] = &[
    "Firmware coredump",                                                        // 0
    "Firmware upgrade fault",                                                    // 1
    "Wi-Fi fault",                                                               // 2
    "Laser distance sensor (LDS/lidar) fault - clean/unblock the lidar turret", // 3
    "Side-view (edge) sensor fault",                                            // 4
    "Downward (cliff) sensor fault",                                            // 5
    "IMU (gyro) fault",                                                         // 6
    "Drive wheel fault",                                                        // 7
    "Fan fault",                                                                // 8
    "Main (rolling) brush fault",                                               // 9
    "Side (edge) brush fault",                                                  // 10
    "Mop fault",                                                                // 11
    "Water pump fault",                                                         // 12
    "Front bumper (collision plate) fault - reseat the bumper",                 // 13
    "Laser (LDS) board fault",                                                  // 14
    "Battery fault",                                                            // 15
    "Charging fault",                                                           // 16
    "Real-time clock fault",                                                    // 17
    "Robot trapped / stuck - can't make progress",                             // 18
];

/// Known composite fault values → one primary, actionable message. 0x4E20A was
/// observed to toggle atomically (one failure mode, not independent faults).
const KNOWN_FAULTS: &[(u32, &str)] = &[(
    0x4E20A,
    "Laser distance sensor (LDS) failure - the robot is blind and cannot navigate. Clean/unblock the spinning lidar turret (also reseat the front bumper).",
)];

/// Parse the `notice` property (2/19). Its value is a JSON *string* holding
/// `{"index":<id>,"notify":<code>}`. Returns `(index, notify)`.
fn parse_notice(v: &Json) -> Option<(i64, i64)> {
    let obj: Json = match v {
        Json::String(s) => serde_json::from_str(s).ok()?,
        other => other.clone(),
    };
    let index = obj.get("index").and_then(Json::as_i64)?;
    let notify = obj.get("notify").and_then(Json::as_i64)?;
    Some((index, notify))
}

fn decode_fault(v: u32) -> String {
    if let Some((_, m)) = KNOWN_FAULTS.iter().find(|(c, _)| *c == v) {
        return (*m).to_string();
    }
    let mut out: Vec<String> = FAULT_BITS
        .iter()
        .enumerate()
        .filter(|(i, _)| v & (1u32 << i) != 0)
        .map(|(_, m)| (*m).to_string())
        .collect();
    let known: u32 = (1u32 << FAULT_BITS.len()) - 1;
    if v & !known != 0 {
        out.push(format!("Other firmware flags 0x{:x}", v & !known));
    }
    if out.is_empty() {
        out.push(format!("Fault 0x{v:x}"));
    }
    out.join("; ")
}

fn map_status(s: i64) -> (StatusValue, StatusFlag) {
    match s {
        2 | 3 | 8 => (StatusValue::Docked, StatusFlag::None), // charging / full
        4 => (StatusValue::Cleaning, StatusFlag::None),
        5 => (StatusValue::Paused, StatusFlag::Resumable),
        6 => (StatusValue::Returning, StatusFlag::None),
        7 => (StatusValue::ManualControl, StatusFlag::None),
        9 => (StatusValue::Cleaning, StatusFlag::Mapping),
        _ => (StatusValue::Idle, StatusFlag::None), // 1 standby, 10 upgrading, unknown
    }
}

#[async_trait::async_trait]
impl ValetudoRobot for B108glValetudoRobot {
    fn core(&self) -> &Arc<RobotCore> {
        &self.core
    }
    fn implementation(&self) -> &'static str {
        "B108glValetudoRobot"
    }
    fn manufacturer(&self) -> String {
        "Xiaomi".into()
    }
    fn model_name(&self) -> String {
        "Robot Vacuum S20+".into()
    }
    fn model_details(&self) -> ModelDetails {
        model_details()
    }
    fn properties(&self) -> Json {
        let fw = std::fs::read_to_string("/etc/fwversion")
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        json!({ PROPERTY_FIRMWARE_VERSION: fw })
    }

    fn startup(&self) {
        self.transport.start();
        // If the robot booted unprovisioned (e.g. a factory reset wiped its
        // Wi-Fi config), come up as our setup hotspot so it can be reconfigured
        // from the web app with no SSH/ADB/cloud.
        tokio::spawn(capabilities::wifi::boot_provisioning_fallback());
    }

    async fn poll_state(&self) -> Result<RobotState, String> {
        // Refresh status + battery + current presets (read-only; no movement).
        let _ = self
            .transport
            .get_properties(&[
                (2, 1),
                (2, 2),
                (3, 1),
                (3, 2),
                (7, 4),
                (2, 8),
                (2, 9),
                (2, 3),
                (2, 19),
            ])
            .await;

        // The robot's live announcement channel is 2/19 `notice` =
        // {"index":<id>,"notify":<code>}. `notify` is 0 when idle; a non-zero code
        // drives the spoken announcements (e.g. "não foi possível alcançar a
        // área"). Log every non-zero code with its index so a clean that skips a
        // room reveals the exact code to map to a user-facing event (feature #1).
        if let Some(code) = self
            .transport
            .prop(2, 19)
            .and_then(|v| parse_notice(&v))
            .filter(|&(_, notify)| notify != 0)
        {
            crate::log_info!(
                "[b108gl] NOTICE index={} notify={} (map this code for unreachable-room reporting)",
                code.0,
                code.1
            );
        }

        if let Some(level) = self.transport.prop_i64(3, 1) {
            let charging = self.transport.prop_i64(3, 2) == Some(1);
            let full = self.transport.prop_i64(2, 1) == Some(8);
            let flag = if charging {
                BatteryFlag::Charging
            } else if full {
                BatteryFlag::Charged
            } else {
                BatteryFlag::Discharging
            };
            self.core
                .upsert_attribute(StateAttribute::battery(level as f64, flag));
        }

        if let Some(s) = self.transport.prop_i64(2, 1) {
            // A non-zero fault bitmask (siid2/piid2) means the robot is in an
            // error state; decode it and surface it as Valetudo's error status
            // (which also raises an error event). The firmware reports 0 when ok.
            //
            // BUT while the robot is re-localizing it briefly parks a bogus
            // multi-fault bitmask here (coredump + cliff + gyro + … all at once)
            // for a single tick, which would flash a scary error. So debounce:
            // only report a fault that is the SAME non-zero value on two
            // consecutive polls; a one-poll transient is treated as healthy.
            let fault = self.transport.prop_i64(2, 2).unwrap_or(0) as u32;
            let stable = {
                let mut last = self.last_fault.lock().unwrap();
                let stable = fault != 0 && fault == *last;
                *last = fault;
                stable
            };
            if stable {
                let error = serde_json::json!({
                    "__class": "ValetudoRobotError",
                    "metaData": {},
                    "message": decode_fault(fault),
                    "vendorErrorCode": format!("0x{fault:x}"),
                });
                self.core.upsert_attribute(StateAttribute::status(
                    StatusValue::Error,
                    StatusFlag::None,
                    Some(error),
                ));
            } else {
                let (value, flag) = map_status(s);
                self.core
                    .upsert_attribute(StateAttribute::status(value, flag, None));
            }
        }

        // Current preset selections, so the UI shows them (and does not treat a
        // missing selection as a load error).
        if let Some(name) = self.transport.prop_i64(2, 8).and_then(fan_preset_name) {
            self.core
                .upsert_attribute(StateAttribute::preset(PresetType::FanSpeed, name));
        }
        if let Some(name) = self.transport.prop_i64(2, 9).and_then(water_preset_name) {
            self.core
                .upsert_attribute(StateAttribute::preset(PresetType::WaterGrade, name));
        }
        if let Some(name) = self.transport.prop_i64(2, 3).and_then(operation_mode_name) {
            self.core
                .upsert_attribute(StateAttribute::preset(PresetType::OperationMode, name));
        }

        self.refresh_map();
        self.core.emit_state_attributes_updated();
        Ok(self.core.state())
    }

    /// Serve `/mapup`: the app uploads the processed map object here during a
    /// clean (we point it here from the `_sync` cloud emulation in [`transport`]).
    fn extra_routes(&self) -> Option<axum::Router> {
        use axum::routing::{any, get, put};
        // Multi-map routes need the transport, so they carry it as state and are
        // merged in after the state is applied.
        let maps = axum::Router::new()
            .route("/api/v2/robot/maps", get(maps_list))
            .route("/api/v2/robot/maps/current", put(maps_switch))
            .route("/api/v2/robot/maps/name", put(maps_rename))
            .with_state(self.transport.clone());
        Some(
            axum::Router::new()
                .route("/mapup", any(mapup_handler))
                .route("/api/v2/robot/wifi/apmode", put(wifi_apmode))
                .route("/api/v2/robot/debug/sensors", get(debug_sensors::sensors_api))
                .route("/api/v2/robot/camera/frame", get(camera_frame))
                .route("/api/v2/robot/camera/stream", get(camera_stream))
                .route("/api/v2/robot/audio/play", any(audio_play))
                .route("/api/v2/robot/audio/files", get(audio_files_list))
                .route(
                    "/api/v2/robot/audio/files/{name}",
                    get(audio_file_get).put(audio_file_put),
                )
                .merge(maps),
        )
    }

    // Timers are run by Valenada's own scheduler (config-backed), not the robot:
    // `native_timers()` is left as the default `None`. The robot's native timers
    // are migrated into the config store and deleted from the robot once, by
    // `adopt_native_timers` below, so they never double-fire.

    /// One-time: move the robot's `order_config` timers into the Valenada config
    /// store (run by the scheduler) and delete them from the robot.
    async fn adopt_native_timers(&self, config: &Arc<Configuration>) {
        use crate::core::native_timers::NativeTimerBackend;
        use serde_json::{Map, Value as Json};
        if config.get("timersMigratedFromRobot") == Json::Bool(true) {
            return;
        }
        // Defer until the control link is up AND the robot has actually reported
        // its order-clean schedule (siid6/piid5). Otherwise an empty read looks
        // like "no timers" and would finish the migration prematurely, leaving
        // the robot's timers in place.
        if !self.transport.connected() {
            return;
        }
        let _ = self.transport.get_properties(&[(6, 5)]).await;
        if self.transport.prop(6, 5).is_none() {
            crate::log_debug!("[b108gl] timer migration deferred (order-clean not reported yet)");
            return;
        }
        let native = timers::B108glNativeTimers::new(self.transport.clone());
        let robot_timers = native.list().await.unwrap_or_default();
        if !robot_timers.is_empty() {
            let mut cfg: Map<String, Json> = match config.get("timers") {
                Json::Object(m) => m,
                _ => Map::new(),
            };
            for (robot_id, timer) in &robot_timers {
                let id = uuid::Uuid::new_v4().to_string();
                let mut t = timer.clone();
                if let Json::Object(o) = &mut t {
                    o.insert("id".into(), Json::String(id.clone()));
                }
                cfg.insert(id, t);
                if let Err(e) = native.delete(robot_id).await {
                    crate::log_warn!("[b108gl] timer migration: deleting robot timer {robot_id}: {e}");
                }
            }
            config.set("timers", Json::Object(cfg));
            crate::log_info!(
                "[b108gl] migrated {} timer(s) from the robot into Valenada and removed them from the robot",
                robot_timers.len()
            );
        }
        config.set("timersMigratedFromRobot", Json::Bool(true));
    }
}

/// Saves the uploaded map object to `mapobj_<suffix>[_<index>].bin` so the next
/// poll's `refresh_map` renders it. Must answer exactly `200` (the app's
/// uploader treats anything else as failure).
async fn mapup_handler(
    axum::extract::RawQuery(query): axum::extract::RawQuery,
    body: axum::body::Bytes,
) -> axum::http::StatusCode {
    let q = query.unwrap_or_default();
    let (mut suffix, mut index) = ("bin".to_string(), String::new());
    for kv in q.split('&') {
        let mut it = kv.splitn(2, '=');
        match (it.next(), it.next()) {
            (Some("suffix"), Some(v)) => suffix = v.to_string(),
            (Some("index"), Some(v)) => index = v.to_string(),
            _ => {}
        }
    }
    let tag = if index.is_empty() {
        suffix
    } else {
        format!("{suffix}_{index}")
    }
    .replace('/', "_");
    let dest = map::map_dir().join(format!("mapobj_{tag}.bin"));
    // Write atomically (temp + rename) so a concurrent map render never reads a
    // half-written object (which would decode to a garbled path/raster).
    let tmp = dest.with_extension("bin.tmp");
    let result = std::fs::write(&tmp, &body).and_then(|()| std::fs::rename(&tmp, &dest));
    match result {
        Ok(()) => crate::log_info!(
            "[b108gl] /mapup saved {} bytes -> {}",
            body.len(),
            dest.display()
        ),
        Err(e) => crate::log_warn!("[b108gl] /mapup write failed: {e}"),
    }
    axum::http::StatusCode::OK
}

/// One grayscale JPEG snapshot from a camera. `?cam=0|1&q=10..95&g=20..200&scale=1..4`.
/// Only produces a clean frame while the robot is navigating (cameras parked
/// when docked).
async fn camera_frame(axum::extract::RawQuery(query): axum::extract::RawQuery) -> axum::response::Response {
    use axum::response::IntoResponse;
    let (mut cam, mut quality, mut gamma, mut scale) = (1u8, 70u8, 100u8, 1u8);
    for kv in query.unwrap_or_default().split('&') {
        let mut it = kv.splitn(2, '=');
        match (it.next(), it.next().and_then(|v| v.parse::<i64>().ok())) {
            (Some("cam"), Some(v)) => cam = v.clamp(0, 1) as u8,
            (Some("q"), Some(v)) => quality = v.clamp(10, 95) as u8,
            (Some("g"), Some(v)) => gamma = v.clamp(20, 200) as u8,
            (Some("scale"), Some(v)) => scale = v.clamp(1, 4) as u8,
            _ => {}
        }
    }
    match tokio::task::spawn_blocking(move || camera::snapshot(cam, quality, true, scale, gamma)).await {
        Ok(Ok(jpg)) => (
            [
                (axum::http::header::CONTENT_TYPE, "image/jpeg"),
                (axum::http::header::CACHE_CONTROL, "no-store"),
            ],
            jpg,
        )
            .into_response(),
        Ok(Err(e)) => {
            (axum::http::StatusCode::SERVICE_UNAVAILABLE, format!("camera error: {e}")).into_response()
        }
        Err(e) => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

// Camera streaming no longer touches SLAM. Earlier builds stopped SLAM and ran
// `vkeep` to own V4L2 for a brighter image — but that disabled navigation while
// viewing, and if the daemon died or the robot rebooted mid-stream, vkeep was
// left orphaned and SLAM stopped, so the robot ignored every input, including
// the physical button. The camera now just reads the frames SLAM's own capture
// already produces (via the r8frame hook), so navigation is never affected.
// Trade-off: frames may be darker, since SLAM keeps control of the exposure.
mod active_cam {
    /// No-op: kept so the stream thread's call site stays unchanged.
    pub fn acquire() {}
    /// No-op counterpart to [`acquire`]; the camera never stops SLAM now.
    pub fn release() {}

    /// Formerly restored SLAM when the stream ended; now a no-op.
    pub struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            release();
        }
    }
}

/// MJPEG stream (`multipart/x-mixed-replace`) — renders directly in an `<img>`.
/// `?cam=0|1&q=10..95&fps=1..20&g=20..200&scale=1..4`. A blocking thread
/// captures frames and feeds a channel; it stops when the client disconnects.
async fn camera_stream(axum::extract::RawQuery(query): axum::extract::RawQuery) -> axum::response::Response {
    use axum::response::IntoResponse;
    let (mut cam, mut quality, mut gamma, mut scale, mut fps) = (1u8, 60u8, 100u8, 1u8, 15u64);
    // We deliberately do NOT touch the sensor's exposure/gain/autobrightness here.
    // SLAM owns these GC0406 sensors and relies on autobrightness to read its
    // structured-light line for forward obstacle detection; overriding the sensor
    // controls makes the robot drive blind (bumping into things, only the physical
    // bumper stops it). The feed just uses whatever exposure SLAM is running —
    // darker, but navigation stays intact.
    for kv in query.unwrap_or_default().split('&') {
        let mut it = kv.splitn(2, '=');
        match (it.next(), it.next().and_then(|v| v.parse::<i64>().ok())) {
            (Some("cam"), Some(v)) => cam = v.clamp(0, 1) as u8,
            (Some("q"), Some(v)) => quality = v.clamp(10, 95) as u8,
            (Some("g"), Some(v)) => gamma = v.clamp(20, 200) as u8,
            (Some("scale"), Some(v)) => scale = v.clamp(1, 4) as u8,
            (Some("fps"), Some(v)) => fps = v.clamp(1, 20) as u64,
            _ => {}
        }
    }
    let Some(c) = camera::cam(cam) else {
        return axum::http::StatusCode::NOT_FOUND.into_response();
    };

    let (tx, rx) = tokio::sync::mpsc::channel::<Result<axum::body::Bytes, std::convert::Infallible>>(2);
    std::thread::spawn(move || {
        // Force the cameras to stream if they're parked (docked); restored when
        // this thread ends (the guard's Drop).
        active_cam::acquire();
        let _active = active_cam::Guard;
        let interval = std::time::Duration::from_millis(1000 / fps);
        let interval_ms = (1000 / fps) as i32;
        // One MJPEG part. Returns false when the client has disconnected.
        let send = |jpg: Vec<u8>| -> bool {
            let mut chunk = format!(
                "--frame\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n",
                jpg.len()
            )
            .into_bytes();
            chunk.extend_from_slice(&jpg);
            chunk.extend_from_slice(b"\r\n");
            tx.blocking_send(Ok(axum::body::Bytes::from(chunk))).is_ok()
        };

        // Preferred path: the r8frame kernel module delivers the exact completed
        // frame on /dev/r8frame — no /dev/mem, no region scan, no tear-picking.
        if let Some(mut kcam) = camera::KernelCam::open(cam) {
            let mut skipped = 0u32;
            loop {
                let t0 = std::time::Instant::now();
                if let Some(luma) = kcam.next(interval_ms) {
                    // These cameras alternate a lit frame with a near-blank one
                    // (structured-light pulse). Prefer frames that carry real
                    // signal and drop the blank ones so the view doesn't flicker
                    // to black — but if the scene stays blank for a while (truly
                    // dark room), send anyway every ~8th frame so it still
                    // updates instead of freezing.
                    let signal = luma.iter().filter(|&&p| p > 45).count();
                    if signal >= 60 || skipped >= 8 {
                        skipped = 0;
                        if !send(camera::encode(luma, &c, quality, true, scale, gamma)) {
                            break;
                        }
                    } else {
                        skipped += 1;
                    }
                }
                if let Some(rem) = interval.checked_sub(t0.elapsed()) {
                    std::thread::sleep(rem);
                }
            }
            return;
        }

        // Fallback (module not loaded): the /dev/mem tap, paced by the DMA
        // register, re-scanning the ring span each frame.
        let Ok(mut f) = camera::open_mem() else { return };
        let mut tk = camera::Tracker::new();
        let mmio = camera::Mmio::open(cam);
        loop {
            let iter_start = std::time::Instant::now();
            if let Ok(jpg) = camera::grab_jpeg_stream(
                &mut f, &c, cam, quality, true, scale, gamma, &mut tk, mmio.as_ref(),
            ) {
                if !send(jpg) {
                    break;
                }
            }
            if let Some(rem) = interval.checked_sub(iter_start.elapsed()) {
                std::thread::sleep(rem);
            }
        }
    });

    let body = axum::body::Body::from_stream(tokio_stream::wrappers::ReceiverStream::new(rx));
    axum::response::Response::builder()
        .header(
            axum::http::header::CONTENT_TYPE,
            "multipart/x-mixed-replace; boundary=frame",
        )
        .header(axum::http::header::CACHE_CONTROL, "no-store")
        .body(body)
        .unwrap()
}

/// Talk-back: POST a WAV or MP3 body and the robot plays it out its speaker
/// (WAV via `aplay`, MP3 via `mi_play.sh`). Any current clip is stopped first.
async fn audio_play(body: axum::body::Bytes) -> axum::Json<serde_json::Value> {
    let is_wav = body.len() >= 12 && &body[0..4] == b"RIFF";
    let (ext, play_cmd) = if is_wav {
        ("wav", "aplay /tmp/b108gl_play.wav")
    } else {
        ("mp3", "mi_play.sh play_audio /tmp/b108gl_play.mp3")
    };
    let dest = format!("/tmp/b108gl_play.{ext}");
    let ok = !body.is_empty() && std::fs::write(&dest, &body).is_ok();
    let _ = std::process::Command::new("sh")
        .arg("-c")
        .arg("killall madplay aplay 2>/dev/null; true")
        .status();
    if ok {
        let _ = std::process::Command::new("sh")
            .arg("-c")
            .arg(play_cmd)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
    axum::Json(serde_json::json!({ "ok": ok, "bytes": body.len(), "fmt": ext }))
}

/// The robot's active voice-prompt directory (a symlink to the current
/// language's files). These are the clips the robot speaks; exposing them lets
/// the UI inspect the format and, later, replace them.
const VOICE_DIR: &str = "/data/mi_robot/audio_files";

/// List the voice-prompt files as `[{ "name":.., "size":.. }]`, ordered
/// naturally by their numeric stem (01, 02, 10, 100, …).
async fn audio_files_list() -> axum::Json<serde_json::Value> {
    let mut files: Vec<(i64, String, u64)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(VOICE_DIR) {
        for entry in rd.flatten() {
            if !entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            let stem = name
                .rsplit_once('.')
                .map_or(name.as_str(), |(s, _)| s)
                .parse::<i64>()
                .unwrap_or(i64::MAX);
            files.push((stem, name, size));
        }
    }
    files.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    let out: Vec<serde_json::Value> = files
        .into_iter()
        .map(|(_, name, size)| json!({ "name": name, "size": size }))
        .collect();
    axum::Json(json!(out))
}

/// Serve one voice-prompt file inline (so the UI can preview *and* download it).
async fn audio_file_get(
    axum::extract::Path(name): axum::extract::Path<String>,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    // Only a bare filename is allowed — no path traversal.
    if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains("..") {
        return (axum::http::StatusCode::BAD_REQUEST, "invalid name").into_response();
    }
    let path = std::path::Path::new(VOICE_DIR).join(&name);
    match tokio::fs::read(&path).await {
        Ok(bytes) => {
            let ct = if name.ends_with(".wav") {
                "audio/wav"
            } else if name.ends_with(".mp3") {
                "audio/mpeg"
            } else {
                "application/octet-stream"
            };
            (
                [
                    (axum::http::header::CONTENT_TYPE, ct),
                    (axum::http::header::CACHE_CONTROL, "no-store"),
                ],
                bytes,
            )
                .into_response()
        }
        Err(_) => (axum::http::StatusCode::NOT_FOUND, "not found").into_response(),
    }
}

/// Overwrite (or create) one voice-prompt file with the uploaded bytes. Written
/// atomically (`.tmp` + rename) so a half-written clip can never be played.
async fn audio_file_put(
    axum::extract::Path(name): axum::extract::Path<String>,
    body: axum::body::Bytes,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    let bad = |m: &str| (axum::http::StatusCode::BAD_REQUEST, m.to_string()).into_response();
    // Only a bare .mp3/.wav filename — no traversal, no surprise extensions.
    if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains("..") {
        return bad("invalid name");
    }
    if !(name.ends_with(".mp3") || name.ends_with(".wav")) {
        return bad("name must end in .mp3 or .wav");
    }
    if body.is_empty() {
        return bad("empty body");
    }
    let dir = std::path::Path::new(VOICE_DIR);
    let dest = dir.join(&name);
    let tmp = dir.join(format!(".{name}.tmp"));
    let write = std::fs::write(&tmp, &body)
        .and_then(|()| {
            // Keep it world-readable so the firmware's player can read it.
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o644))?;
            }
            std::fs::rename(&tmp, &dest)
        })
        .map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            e
        });
    match write {
        Ok(()) => {
            crate::log_info!("[b108gl] audio file replaced: {name} ({} bytes)", body.len());
            axum::Json(json!({ "ok": true, "bytes": body.len() })).into_response()
        }
        Err(e) => (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            format!("write failed: {e}"),
        )
            .into_response(),
    }
}

/// List the robot's saved (permanent) maps and which one is active.
///
/// `permanent-map` (7/5) is a JSON string `{"map_array":[{map_name, obj_name,
/// map_id}, …]}`; `permanent-map-id` (7/6) is the active map's id.
/// Bring up the on-device provisioning access point so Wi-Fi can be
/// reconfigured entirely from the web app — no SSH or ADB. Returns the AP SSID;
/// the radio switches ~1.5 s later (after this response is sent), then the
/// daemon is reachable at `http://192.168.14.1:8080`. Applying a new network
/// from the AP switches `wlan0` back to client mode (see `wifi.rs`); an
/// auto-revert watchdog restores the previous Wi-Fi if it is never completed.
async fn wifi_apmode() -> axum::Json<Json> {
    let ssid = capabilities::wifi::enter_ap_mode().await;
    axum::Json(json!({
        "ssid": ssid,
        "ip": capabilities::wifi::AP_IP,
        "url": format!("http://{}:8080", capabilities::wifi::AP_IP),
    }))
}

async fn maps_list(
    axum::extract::State(tx): axum::extract::State<Transport>,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    let _ = tx.get_properties(&[(7, 5), (7, 6)]).await;
    let current = tx.prop_i64(7, 6);
    // Local rename overrides win over the robot's own map_name (see map::set_map_name).
    let overrides = map::map_name_overrides();
    let maps: Vec<Json> = tx
        .prop(7, 5)
        .and_then(|v| match v {
            Json::String(s) => serde_json::from_str::<Json>(&s).ok(),
            other => Some(other),
        })
        .and_then(|j| j.get("map_array").and_then(Json::as_array).cloned())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|m| {
            let id = m.get("map_id")?.as_i64()?;
            let name = overrides.get(&id.to_string()).cloned().unwrap_or_else(|| {
                m.get("map_name")
                    .and_then(Json::as_str)
                    .unwrap_or("")
                    .to_string()
            });
            Some(json!({ "id": id, "name": name, "active": Some(id) == current }))
        })
        .collect();
    axum::Json(json!({ "current": current, "maps": maps })).into_response()
}

/// Rename a saved map via the firmware's own `set-map-name` MIOT action (7/6),
/// which does the full firmware rename (writes `/data/hoslam/MAP_<id>` and
/// regenerates the maplist cache) — persistent, Xiaomi-app-visible, and shows
/// immediately. Falls back to a local display-name override if the action fails.
/// Body `{ "id": <i64>, "name": <string> }`; an empty name clears it.
async fn maps_rename(
    axum::extract::State(tx): axum::extract::State<Transport>,
    crate::webserver::http::JsonBody(body): crate::webserver::http::JsonBody,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    let Some(id) = body.get("id").and_then(Json::as_i64) else {
        return (axum::http::StatusCode::BAD_REQUEST, "missing id").into_response();
    };
    let name = body.get("name").and_then(Json::as_str).unwrap_or("");

    // The firmware's set-map-name MIOT action (7/6, in="params"): piid 1 is a
    // JSON STRING {"map_id":<index>,"map_name":"<name>"} (map_id there is the
    // Xiaomi index = our list id). This runs the full firmware path (SLAM rename
    // of /data/hoslam/MAP_<id> + maplist cache regen), so the name is persistent,
    // visible to the Xiaomi app, and shows immediately.
    let inner = json!({ "map_id": id, "map_name": name }).to_string();
    let r = tx.action(7, 6, json!([{ "piid": 1, "value": inner }])).await;
    crate::log_info!("[b108gl] maps_rename index {id} -> {name:?} via set-map-name: {r:?}");

    match r {
        Ok(_) => {
            // Firmware owns the name now; drop any stale local override.
            let _ = map::set_map_name(id, "");
            axum::Json(json!({ "ok": true, "id": id, "name": name, "via": "miot" }))
                .into_response()
        }
        Err(e) => {
            // Fallback: local display-name override (applied in maps_list).
            crate::log_warn!("[b108gl] set-map-name action failed ({e}); using local override");
            match map::set_map_name(id, name) {
                Ok(()) => axum::Json(json!({ "ok": true, "id": id, "name": name, "via": "local" }))
                    .into_response(),
                Err(e2) => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, e2).into_response(),
            }
        }
    }
}

/// Switch the active map. `action(7,3)` set-permanent-map takes the target map
/// id in `permanent-map-id` (piid 6); the firmware
/// (`arobot_dev_slam_set_permanent_map`) loads it and relocalizes.
async fn maps_switch(
    axum::extract::State(tx): axum::extract::State<Transport>,
    crate::webserver::http::JsonBody(body): crate::webserver::http::JsonBody,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    let Some(id) = body.get("id").and_then(Json::as_i64) else {
        return (axum::http::StatusCode::BAD_REQUEST, "missing id").into_response();
    };
    match tx.action(7, 3, json!([{ "piid": 6, "value": id }])).await {
        Ok(_) => {
            crate::log_info!("[b108gl] switched active map -> {id}");
            axum::Json(json!({ "ok": true, "id": id })).into_response()
        }
        Err(e) => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}
