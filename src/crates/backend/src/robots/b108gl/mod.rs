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
pub mod transport;

use crate::config::Configuration;
use crate::core::capabilities::{
    basic_control, combined_virtual_restrictions, consumable_monitoring, locate, manual_control,
    map_segment_edit, map_segment_rename, map_segmentation, preset_selection, simple_toggle,
    speaker_volume_control, statistics, CapabilityType,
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
            capabilities::B108glFanSpeed::new(transport.clone()),
        ));
        core.register_capability(preset_selection::register(
            CapabilityType::WaterUsageControl,
            capabilities::B108glWaterUsage::new(transport.clone()),
        ));
        core.register_capability(preset_selection::register(
            CapabilityType::OperationModeControl,
            capabilities::B108glOperationMode::new(transport.clone()),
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
        core.register_capability(simple_toggle::register(
            CapabilityType::KeyLock,
            capabilities::B108glKeyLock::new(transport.clone()),
        ));
        core.register_capability(simple_toggle::register(
            CapabilityType::CarpetModeControl,
            capabilities::B108glCarpetMode::new(transport.clone()),
        ));

        Arc::new(Self {
            core,
            transport,
            last_map: Mutex::new(None),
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
    }

    async fn poll_state(&self) -> Result<RobotState, String> {
        // Refresh status + battery + current presets (read-only; no movement).
        let _ = self
            .transport
            .get_properties(&[(2, 1), (3, 1), (3, 2), (7, 4), (2, 8), (2, 9), (2, 3)])
            .await;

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
            let (value, flag) = map_status(s);
            self.core
                .upsert_attribute(StateAttribute::status(value, flag, None));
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
        use axum::routing::{any, get};
        Some(
            axum::Router::new()
                .route("/mapup", any(mapup_handler))
                .route("/api/v2/robot/debug/sensors", get(debug_sensors::sensors_api))
                .route("/api/v2/robot/camera/frame", get(camera_frame))
                .route("/api/v2/robot/camera/stream", get(camera_stream))
                .route("/api/v2/robot/audio/play", any(audio_play)),
        )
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
    match std::fs::write(&dest, &body) {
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

/// MJPEG stream (`multipart/x-mixed-replace`) — renders directly in an `<img>`.
/// `?cam=0|1&q=10..95&fps=1..20&g=20..200&scale=1..4`. A blocking thread
/// captures frames and feeds a channel; it stops when the client disconnects.
async fn camera_stream(axum::extract::RawQuery(query): axum::extract::RawQuery) -> axum::response::Response {
    use axum::response::IntoResponse;
    let (mut cam, mut quality, mut gamma, mut scale, mut fps) = (1u8, 60u8, 100u8, 1u8, 7u64);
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
        let Ok(mut f) = camera::open_mem() else { return };
        let mut tk = camera::Tracker::new();
        let interval = std::time::Duration::from_millis(1000 / fps);
        loop {
            if let Ok(jpg) =
                camera::grab_jpeg_stream(&mut f, &c, cam, quality, true, scale, gamma, &mut tk)
            {
                let mut chunk = format!(
                    "--frame\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n",
                    jpg.len()
                )
                .into_bytes();
                chunk.extend_from_slice(&jpg);
                chunk.extend_from_slice(b"\r\n");
                if tx.blocking_send(Ok(axum::body::Bytes::from(chunk))).is_err() {
                    break; // client disconnected
                }
            }
            std::thread::sleep(interval);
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
