//! One async function per backend operation.
//!
//! Names follow the original client (`fetchX` → `fetch_x`, `sendX` →
//! `send_x`). The SSE subscriptions live in `sse.rs`.

use super::http::{delete, get, get_text, post, put};
use super::types::*;
use super::ApiError;
use serde::de::DeserializeOwned;
use serde_json::json;
use valetudo_types::map::ValetudoMap;
use valetudo_types::state::StateAttribute;

type Result<T> = std::result::Result<T, ApiError>;

/// Path of a capability's endpoint.
fn cap(capability: Capability) -> String {
    format!("/robot/capabilities/{capability}")
}

async fn get_cap<T: DeserializeOwned>(capability: Capability) -> Result<T> {
    get(&cap(capability)).await
}

async fn get_cap_properties<T: DeserializeOwned>(capability: Capability) -> Result<T> {
    get(&format!("{}/properties", cap(capability))).await
}

/// Sends `{"action": <action>}` to a capability.
async fn put_action(capability: Capability, action: &str) -> Result<()> {
    put(&cap(capability), &json!({ "action": action })).await
}

fn decode<T>(result: std::result::Result<T, serde_json::Error>) -> Result<T> {
    result.map_err(|e| ApiError::decode(e.to_string()))
}

// --- robot: state ----------------------------------------------------------

pub async fn fetch_capabilities() -> Result<Vec<Capability>> {
    let names: Vec<String> = get("/robot/capabilities").await?;
    Ok(parse_capabilities(&names))
}

pub async fn fetch_map() -> Result<ValetudoMap> {
    decode(parse_map(&get_text("/robot/state/map").await?))
}

/// The map exactly as the backend sent it (JSON text), for the map export.
pub async fn fetch_map_json() -> Result<String> {
    get_text("/robot/state/map").await
}

pub async fn fetch_state_attributes() -> Result<Vec<StateAttribute>> {
    decode(parse_state_attributes(
        &get_text("/robot/state/attributes").await?,
    ))
}

pub async fn fetch_robot_information() -> Result<RobotInformation> {
    get("/robot").await
}

pub async fn fetch_robot_properties() -> Result<RobotProperties> {
    get("/robot/properties").await
}

// --- robot: presets and basic control ---------------------------------------

/// `capability` is one of the fan speed, water usage or operation mode controls.
pub async fn fetch_preset_selections(capability: Capability) -> Result<Vec<String>> {
    get(&format!("{}/presets", cap(capability))).await
}

pub async fn update_preset_selection(capability: Capability, level: &str) -> Result<()> {
    put(
        &format!("{}/preset", cap(capability)),
        &json!({ "name": level }),
    )
    .await
}

pub async fn send_basic_control_command(command: BasicControlCommand) -> Result<()> {
    put_action(Capability::BasicControl, command.as_str()).await
}

pub async fn send_locate_command() -> Result<()> {
    put_action(Capability::Locate, "locate").await
}

// --- robot: map actions -----------------------------------------------------

pub async fn send_go_to_command(point: Point) -> Result<()> {
    put(
        &cap(Capability::GoToLocation),
        &json!({ "action": "goto", "coordinates": point.to_floored_json() }),
    )
    .await
}

pub async fn fetch_zone_properties() -> Result<ZoneProperties> {
    get_cap_properties(Capability::ZoneCleaning).await
}

pub async fn send_clean_zones_command(parameters: &ZoneActionRequestParameters) -> Result<()> {
    let zones: Vec<_> = parameters
        .zones
        .iter()
        .map(|z| json!({ "points": z.points.to_floored_json() }))
        .collect();
    let mut body = json!({ "action": "clean", "zones": zones });
    if let Some(iterations) = parameters.iterations {
        body["iterations"] = iterations.into();
    }
    put(&cap(Capability::ZoneCleaning), &body).await
}

pub async fn fetch_segments() -> Result<Vec<Segment>> {
    get_cap(Capability::MapSegmentation).await
}

pub async fn fetch_map_segmentation_properties() -> Result<MapSegmentationProperties> {
    get_cap_properties(Capability::MapSegmentation).await
}

pub async fn send_clean_segments_command(
    parameters: &MapSegmentationActionRequestParameters,
) -> Result<()> {
    put(
        &cap(Capability::MapSegmentation),
        &json!({
            "action": "start_segment_action",
            "segment_ids": parameters.segment_ids,
            "iterations": parameters.iterations.unwrap_or(1),
            "customOrder": parameters.custom_order.unwrap_or(false),
        }),
    )
    .await
}

pub async fn send_join_segments_command(
    parameters: &MapSegmentEditJoinRequestParameters,
) -> Result<()> {
    put(
        &cap(Capability::MapSegmentEdit),
        &json!({
            "action": "join_segments",
            "segment_a_id": parameters.segment_a_id,
            "segment_b_id": parameters.segment_b_id,
        }),
    )
    .await
}

pub async fn send_split_segment_command(
    parameters: &MapSegmentEditSplitRequestParameters,
) -> Result<()> {
    put(
        &cap(Capability::MapSegmentEdit),
        &json!({
            "action": "split_segment",
            "segment_id": parameters.segment_id,
            "pA": parameters.p_a.to_floored_json(),
            "pB": parameters.p_b.to_floored_json(),
        }),
    )
    .await
}

pub async fn send_rename_segment_command(
    parameters: &MapSegmentRenameRequestParameters,
) -> Result<()> {
    put(
        &cap(Capability::MapSegmentRename),
        &json!({
            "action": "rename_segment",
            "segment_id": parameters.segment_id,
            "name": parameters.name,
        }),
    )
    .await
}

pub async fn send_set_segment_material_command(
    parameters: &MapSegmentMaterialControlRequestParameters,
) -> Result<()> {
    put(
        &cap(Capability::MapSegmentMaterialControl),
        &json!({
            "action": "set_material",
            "segment_id": parameters.segment_id,
            "material": parameters.material,
        }),
    )
    .await
}

pub async fn fetch_map_segment_material_control_properties(
) -> Result<MapSegmentMaterialControlProperties> {
    get_cap_properties(Capability::MapSegmentMaterialControl).await
}

pub async fn fetch_combined_virtual_restrictions_properties(
) -> Result<CombinedVirtualRestrictionsProperties> {
    get_cap_properties(Capability::CombinedVirtualRestrictions).await
}

pub async fn send_combined_virtual_restrictions_update(
    parameters: &CombinedVirtualRestrictionsUpdateRequestParameters,
) -> Result<()> {
    // Whole numbers, written as integers like the original does.
    let walls: Vec<_> = parameters
        .virtual_walls
        .iter()
        .map(|w| {
            json!({ "points": {
                "pA": w.points.p_a.to_floored_json(),
                "pB": w.points.p_b.to_floored_json(),
            }})
        })
        .collect();
    let zones: Vec<_> = parameters
        .restricted_zones
        .iter()
        .map(|z| json!({ "type": z.type_, "points": z.points.to_floored_json() }))
        .collect();
    put(
        &cap(Capability::CombinedVirtualRestrictions),
        &json!({ "virtualWalls": walls, "restrictedZones": zones }),
    )
    .await
}

pub async fn fetch_map_annotations_properties() -> Result<MapAnnotationsProperties> {
    get_cap_properties(Capability::MapAnnotations).await
}

pub async fn send_map_annotations_update(annotations: &[ValetudoMapAnnotation]) -> Result<()> {
    let annotations: Vec<_> = annotations
        .iter()
        .map(|a| {
            let points: Vec<_> = a.points.iter().map(|p| p.to_floored_json()).collect();
            json!({ "type": a.type_, "points": points })
        })
        .collect();
    put(&cap(Capability::MapAnnotations), &annotations).await
}

pub async fn send_map_reset() -> Result<()> {
    put_action(Capability::MapReset, "reset").await
}

pub async fn send_start_mapping_pass() -> Result<()> {
    put_action(Capability::MappingPass, "start_mapping").await
}

// --- robot: dock --------------------------------------------------------------

pub async fn send_auto_empty_dock_manual_trigger_command() -> Result<()> {
    put_action(Capability::AutoEmptyDockManualTrigger, "trigger").await
}

pub async fn send_mop_dock_clean_manual_trigger_command(
    command: MopDockCleanManualTriggerCommand,
) -> Result<()> {
    put_action(Capability::MopDockCleanManualTrigger, command.as_str()).await
}

pub async fn send_mop_dock_dry_manual_trigger_command(
    command: MopDockDryManualTriggerCommand,
) -> Result<()> {
    put_action(Capability::MopDockDryManualTrigger, command.as_str()).await
}

// --- robot: consumables -------------------------------------------------------

pub async fn fetch_consumable_state_information() -> Result<Vec<ConsumableState>> {
    get_cap(Capability::ConsumableMonitoring).await
}

pub async fn send_consumable_reset(parameters: &ConsumableId) -> Result<()> {
    let mut path = format!(
        "{}/{}",
        cap(Capability::ConsumableMonitoring),
        parameters.type_
    );
    if let Some(sub_type) = parameters.sub_type.as_deref().filter(|s| !s.is_empty()) {
        path.push('/');
        path.push_str(sub_type);
    }
    put(&path, &json!({ "action": "reset" })).await
}

pub async fn fetch_consumable_properties() -> Result<ConsumableProperties> {
    get_cap_properties(Capability::ConsumableMonitoring).await
}

// --- robot: toggles -------------------------------------------------------------

/// State of any capability that is a plain on/off switch.
pub async fn fetch_toggle_state(capability: Capability) -> Result<SimpleToggleState> {
    get_cap(capability).await
}

/// Switches any on/off capability.
pub async fn send_toggle_state(capability: Capability, enable: bool) -> Result<()> {
    put_action(capability, if enable { "enable" } else { "disable" }).await
}

/// Declares the named fetch/send pair of each on/off capability.
macro_rules! toggles {
    ($($fetch:ident, $send:ident => $capability:ident;)+) => {
        $(
            pub async fn $fetch() -> Result<SimpleToggleState> {
                fetch_toggle_state(Capability::$capability).await
            }
            pub async fn $send(enable: bool) -> Result<()> {
                send_toggle_state(Capability::$capability, enable).await
            }
        )+
    };
}

toggles! {
    fetch_persistent_map_state, send_persistent_map_enabled => PersistentMapControl;
    fetch_key_lock_state, send_key_lock_enable => KeyLock;
    fetch_carpet_mode_state, send_carpet_mode_enable => CarpetModeControl;
    fetch_obstacle_avoidance_control_state, send_obstacle_avoidance_control_state => ObstacleAvoidanceControl;
    fetch_pet_obstacle_avoidance_control_state, send_pet_obstacle_avoidance_control_state => PetObstacleAvoidanceControl;
    fetch_collision_avoidant_navigation_control_state, send_collision_avoidant_navigation_control_state => CollisionAvoidantNavigation;
    fetch_mop_extension_control_state, send_mop_extension_control_state => MopExtensionControl;
    fetch_camera_light_control_state, send_camera_light_control_state => CameraLightControl;
    fetch_mop_twist_control_state, send_mop_twist_control_state => MopTwistControl;
    fetch_mop_extension_furniture_leg_handling_control_state, send_mop_extension_furniture_leg_handling_control_state => MopExtensionFurnitureLegHandlingControl;
    fetch_obstacle_images_state, send_obstacle_images_state => ObstacleImages;
    fetch_mop_dock_mop_auto_drying_control_state, send_mop_dock_mop_auto_drying_control_state => MopDockMopAutoDryingControl;
    fetch_floor_material_direction_aware_navigation_control_state, send_floor_material_direction_aware_navigation_control_state => FloorMaterialDirectionAwareNavigationControl;
}

// --- robot: selectable settings ---------------------------------------------------

pub async fn send_carpet_sensor_mode(payload: &CarpetSensorModePayload) -> Result<()> {
    put(&cap(Capability::CarpetSensorModeControl), payload).await
}

pub async fn fetch_carpet_sensor_mode() -> Result<String> {
    let payload: CarpetSensorModePayload = get_cap(Capability::CarpetSensorModeControl).await?;
    Ok(payload.mode)
}

pub async fn fetch_carpet_sensor_mode_properties() -> Result<CarpetSensorModeControlProperties> {
    get_cap_properties(Capability::CarpetSensorModeControl).await
}

pub async fn send_auto_empty_dock_auto_empty_interval(
    payload: &AutoEmptyDockAutoEmptyIntervalPayload,
) -> Result<()> {
    put(
        &cap(Capability::AutoEmptyDockAutoEmptyIntervalControl),
        payload,
    )
    .await
}

pub async fn fetch_auto_empty_dock_auto_empty_interval() -> Result<String> {
    let payload: AutoEmptyDockAutoEmptyIntervalPayload =
        get_cap(Capability::AutoEmptyDockAutoEmptyIntervalControl).await?;
    Ok(payload.interval)
}

pub async fn fetch_auto_empty_dock_auto_empty_interval_properties(
) -> Result<AutoEmptyDockAutoEmptyIntervalProperties> {
    get_cap_properties(Capability::AutoEmptyDockAutoEmptyIntervalControl).await
}

pub async fn send_auto_empty_dock_auto_empty_duration(
    payload: &AutoEmptyDockAutoEmptyDurationPayload,
) -> Result<()> {
    put(
        &cap(Capability::AutoEmptyDockAutoEmptyDurationControl),
        payload,
    )
    .await
}

pub async fn fetch_auto_empty_dock_auto_empty_duration() -> Result<String> {
    let payload: AutoEmptyDockAutoEmptyDurationPayload =
        get_cap(Capability::AutoEmptyDockAutoEmptyDurationControl).await?;
    Ok(payload.duration)
}

pub async fn fetch_auto_empty_dock_auto_empty_duration_control_properties(
) -> Result<AutoEmptyDockAutoEmptyDurationControlProperties> {
    get_cap_properties(Capability::AutoEmptyDockAutoEmptyDurationControl).await
}

pub async fn send_mop_dock_mop_wash_temperature(
    payload: &MopDockMopWashTemperaturePayload,
) -> Result<()> {
    put(&cap(Capability::MopDockMopWashTemperatureControl), payload).await
}

pub async fn fetch_mop_dock_mop_wash_temperature() -> Result<String> {
    let payload: MopDockMopWashTemperaturePayload =
        get_cap(Capability::MopDockMopWashTemperatureControl).await?;
    Ok(payload.temperature)
}

pub async fn fetch_mop_dock_mop_wash_temperature_properties(
) -> Result<MopDockMopWashTemperatureProperties> {
    get_cap_properties(Capability::MopDockMopWashTemperatureControl).await
}

pub async fn send_mop_dock_mop_drying_time(payload: &MopDockMopDryingTimePayload) -> Result<()> {
    put(&cap(Capability::MopDockMopDryingTimeControl), payload).await
}

pub async fn fetch_mop_dock_mop_drying_time() -> Result<String> {
    let payload: MopDockMopDryingTimePayload =
        get_cap(Capability::MopDockMopDryingTimeControl).await?;
    Ok(payload.duration)
}

pub async fn fetch_mop_dock_mop_drying_time_control_properties(
) -> Result<MopDockMopDryingTimeControlProperties> {
    get_cap_properties(Capability::MopDockMopDryingTimeControl).await
}

pub async fn send_clean_route(payload: &CleanRoutePayload) -> Result<()> {
    put(&cap(Capability::CleanRouteControl), payload).await
}

pub async fn fetch_clean_route() -> Result<String> {
    let payload: CleanRoutePayload = get_cap(Capability::CleanRouteControl).await?;
    Ok(payload.route)
}

pub async fn fetch_clean_route_control_properties() -> Result<CleanRouteControlProperties> {
    get_cap_properties(Capability::CleanRouteControl).await
}

// --- robot: speaker, do not disturb, quirks ------------------------------------------

pub async fn fetch_speaker_volume_state() -> Result<SpeakerVolumeState> {
    get_cap(Capability::SpeakerVolumeControl).await
}

pub async fn send_speaker_volume(volume: f64) -> Result<()> {
    put(
        &cap(Capability::SpeakerVolumeControl),
        &json!({ "action": "set_volume", "value": volume }),
    )
    .await
}

pub async fn send_speaker_test_command() -> Result<()> {
    put_action(Capability::SpeakerTest, "play_test_sound").await
}

pub async fn fetch_voice_pack_management_state() -> Result<VoicePackManagementStatus> {
    get_cap(Capability::VoicePackManagement).await
}

pub async fn send_voice_pack_management_command(
    command: &VoicePackManagementCommand,
) -> Result<()> {
    put(&cap(Capability::VoicePackManagement), command).await
}

pub async fn fetch_do_not_disturb_configuration() -> Result<DoNotDisturbConfiguration> {
    get_cap(Capability::DoNotDisturb).await
}

pub async fn send_do_not_disturb_configuration(
    configuration: &DoNotDisturbConfiguration,
) -> Result<()> {
    put(&cap(Capability::DoNotDisturb), configuration).await
}

pub async fn fetch_quirks() -> Result<Vec<Quirk>> {
    get_cap(Capability::Quirks).await
}

pub async fn send_set_quirk_value_command(command: &SetQuirkValueCommand) -> Result<()> {
    put(&cap(Capability::Quirks), command).await
}

// --- robot: wifi ----------------------------------------------------------------------

pub async fn fetch_wifi_status() -> Result<WifiStatus> {
    get_cap(Capability::WifiConfiguration).await
}

pub async fn fetch_wifi_configuration_properties() -> Result<WifiConfigurationProperties> {
    get_cap_properties(Capability::WifiConfiguration).await
}

pub async fn send_wifi_configuration(configuration: &WifiConfiguration) -> Result<()> {
    put(&cap(Capability::WifiConfiguration), configuration).await
}

pub async fn fetch_wifi_scan() -> Result<Vec<ValetudoWifiNetwork>> {
    get_cap(Capability::WifiScan).await
}

/// The setup hotspot the robot comes up as after [`enter_ap_mode`].
#[derive(Clone, serde::Deserialize)]
pub struct ApModeInfo {
    pub ssid: String,
    pub url: String,
}

/// Put the robot into a Wi-Fi setup hotspot (AP mode) so Wi-Fi can be
/// reconfigured from the web app without SSH/ADB. Returns the hotspot SSID and
/// the URL to reach the web app over it; the current LAN connection drops ~1.5s
/// after this returns.
pub async fn enter_ap_mode() -> Result<ApModeInfo> {
    super::http::put_returning("/robot/wifi/apmode", &json!({})).await
}

// --- robot: manual control ---------------------------------------------------------------

pub async fn fetch_manual_control_state() -> Result<SimpleToggleState> {
    get_cap(Capability::ManualControl).await
}

pub async fn fetch_manual_control_properties() -> Result<ManualControlProperties> {
    get_cap_properties(Capability::ManualControl).await
}

pub async fn send_manual_control_interaction(interaction: &ManualControlInteraction) -> Result<()> {
    put(&cap(Capability::ManualControl), interaction).await
}

pub async fn fetch_high_resolution_manual_control_state() -> Result<SimpleToggleState> {
    get_cap(Capability::HighResolutionManualControl).await
}

pub async fn send_high_resolution_manual_control_interaction(
    interaction: &HighResolutionManualControlInteraction,
) -> Result<()> {
    put(&cap(Capability::HighResolutionManualControl), interaction).await
}

// --- robot: statistics ---------------------------------------------------------------------

pub async fn fetch_current_statistics() -> Result<Vec<ValetudoDataPoint>> {
    get_cap(Capability::CurrentStatistics).await
}

pub async fn fetch_current_statistics_properties() -> Result<StatisticsProperties> {
    get_cap_properties(Capability::CurrentStatistics).await
}

pub async fn fetch_total_statistics() -> Result<Vec<ValetudoDataPoint>> {
    get_cap(Capability::TotalStatistics).await
}

pub async fn fetch_total_statistics_properties() -> Result<StatisticsProperties> {
    get_cap_properties(Capability::TotalStatistics).await
}

// --- robot: camera ----------------------------------------------------------------------------

pub async fn fetch_obstacle_images_properties() -> Result<ObstacleImagesProperties> {
    get_cap_properties(Capability::ObstacleImages).await
}

pub async fn fetch_duststreaming_properties() -> Result<DuststreamingProperties> {
    get_cap_properties(Capability::Duststreaming).await
}

pub async fn fetch_duststreaming_configuration() -> Result<DuststreamingConfiguration> {
    get("/valetudo/config/duststreaming").await
}

pub async fn send_duststreaming_configuration(
    configuration: &DuststreamingConfiguration,
) -> Result<()> {
    put("/valetudo/config/duststreaming", configuration).await
}

// --- valetudo -----------------------------------------------------------------------------------

pub async fn fetch_valetudo_information() -> Result<ValetudoInformation> {
    get("/valetudo").await
}

pub async fn send_dismiss_welcome_dialog_action() -> Result<()> {
    put(
        "/valetudo/action",
        &json!({ "action": "dismissWelcomeDialog" }),
    )
    .await
}

pub async fn send_restore_default_configuration_action() -> Result<()> {
    put(
        "/valetudo/action",
        &json!({ "action": "restoreDefaultConfiguration" }),
    )
    .await
}

pub async fn fetch_valetudo_version_information() -> Result<ValetudoVersion> {
    get("/valetudo/version").await
}

pub async fn fetch_valetudo_customizations() -> Result<ValetudoCustomizations> {
    get("/valetudo/config/customizations").await
}

pub async fn send_valetudo_customizations(customizations: &ValetudoCustomizations) -> Result<()> {
    put("/valetudo/config/customizations", customizations).await
}

/// The log so far, as plain text.
pub async fn fetch_valetudo_log() -> Result<String> {
    get_text("/valetudo/log/content").await
}

pub async fn fetch_valetudo_log_level() -> Result<LogLevelResponse> {
    get("/valetudo/log/level").await
}

pub async fn send_valetudo_log_level(log_level: &SetLogLevelRequest) -> Result<()> {
    put("/valetudo/log/level", log_level).await
}

pub async fn fetch_system_host_info() -> Result<SystemHostInfo> {
    get("/system/host/info").await
}

pub async fn fetch_system_runtime_info() -> Result<SystemRuntimeInfo> {
    get("/system/runtime/info").await
}

// --- connectivity ---------------------------------------------------------------------------------

pub async fn fetch_mqtt_configuration() -> Result<MQTTConfiguration> {
    get("/valetudo/config/interfaces/mqtt").await
}

pub async fn send_mqtt_configuration(configuration: &MQTTConfiguration) -> Result<()> {
    put("/valetudo/config/interfaces/mqtt", configuration).await
}

pub async fn fetch_mqtt_status() -> Result<MQTTStatus> {
    get("/mqtt/status").await
}

pub async fn fetch_mqtt_properties() -> Result<MQTTProperties> {
    get("/mqtt/properties").await
}

pub async fn fetch_http_basic_auth_configuration() -> Result<HTTPBasicAuthConfiguration> {
    get("/valetudo/config/interfaces/http/auth/basic").await
}

pub async fn send_http_basic_auth_configuration(
    configuration: &HTTPBasicAuthConfiguration,
) -> Result<()> {
    put("/valetudo/config/interfaces/http/auth/basic", configuration).await
}

pub async fn fetch_network_advertisement_configuration() -> Result<NetworkAdvertisementConfiguration>
{
    get("/networkadvertisement/config").await
}

pub async fn send_network_advertisement_configuration(
    configuration: &NetworkAdvertisementConfiguration,
) -> Result<()> {
    put("/networkadvertisement/config", configuration).await
}

pub async fn fetch_network_advertisement_properties() -> Result<NetworkAdvertisementProperties> {
    get("/networkadvertisement/properties").await
}

pub async fn fetch_ntp_client_status() -> Result<NTPClientStatus> {
    get("/ntpclient/status").await
}

pub async fn fetch_ntp_client_configuration() -> Result<NTPClientConfiguration> {
    get("/ntpclient/config").await
}

pub async fn send_ntp_client_configuration(configuration: &NTPClientConfiguration) -> Result<()> {
    put("/ntpclient/config", configuration).await
}

// --- timers -----------------------------------------------------------------------------------------

pub async fn fetch_timer_information() -> Result<TimerInformation> {
    get("/timers").await
}

pub async fn delete_timer(id: &str) -> Result<()> {
    delete(&format!("/timers/{id}")).await
}

pub async fn send_timer_creation(timer: &Timer) -> Result<()> {
    post("/timers", timer).await
}

pub async fn send_timer_update(timer: &Timer) -> Result<()> {
    put(&format!("/timers/{}", timer.id), timer).await
}

/// The only action is `execute_now`.
pub async fn send_timer_action(timer_id: &str, action: &str) -> Result<()> {
    put(
        &format!("/timers/{timer_id}/action"),
        &json!({ "action": action }),
    )
    .await
}

pub async fn fetch_timer_properties() -> Result<TimerProperties> {
    get("/timers/properties").await
}

// --- events -------------------------------------------------------------------------------------------

pub async fn fetch_valetudo_events() -> Result<Vec<ValetudoEvent>> {
    decode(parse_events(&get_text("/events").await?))
}

/// `interaction` is one of `types::event_interaction`.
pub async fn send_valetudo_event_interaction(id: &str, interaction: &str) -> Result<()> {
    put(
        &format!("/events/{id}/interact"),
        &json!({ "interaction": interaction }),
    )
    .await
}

// --- updater --------------------------------------------------------------------------------------------

pub async fn fetch_updater_configuration() -> Result<UpdaterConfiguration> {
    get("/updater/config").await
}

pub async fn send_updater_configuration(configuration: &UpdaterConfiguration) -> Result<()> {
    put("/updater/config", configuration).await
}

pub async fn fetch_updater_state() -> Result<UpdaterState> {
    get("/updater/state").await
}

pub async fn send_updater_command(command: UpdaterCommand) -> Result<()> {
    put("/updater", &json!({ "action": command.as_str() })).await
}

// --- debug sensors (b108gl) ---

pub async fn fetch_debug_sensors() -> Result<DebugSensors> {
    get("/robot/debug/sensors").await
}

/// The robot's voice-prompt audio files (b108gl custom endpoint).
pub async fn fetch_audio_files() -> Result<Vec<AudioFile>> {
    get("/robot/audio/files").await
}

/// Absolute (page-relative) URL to stream or download one audio file.
pub fn audio_file_url(name: &str) -> String {
    super::http::url(&format!("/robot/audio/files/{name}"))
}

/// Overwrite one voice-prompt file with the contents of a picked `File`.
pub async fn upload_audio_file(name: &str, file: web_sys::File) -> Result<()> {
    super::http::put_body(&format!("/robot/audio/files/{name}"), file).await
}

/// The robot's saved maps and which one is active (b108gl custom endpoint).
pub async fn fetch_robot_maps() -> Result<RobotMaps> {
    get("/robot/maps").await
}

/// Switch the active map to the one with `id`.
pub async fn switch_robot_map(id: i64) -> Result<()> {
    put("/robot/maps/current", &json!({ "id": id })).await
}

/// Rename saved map `id` (local display-name override; empty clears it).
pub async fn rename_robot_map(id: i64, name: String) -> Result<()> {
    put("/robot/maps/name", &json!({ "id": id, "name": name })).await
}
