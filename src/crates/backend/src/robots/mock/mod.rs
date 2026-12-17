//! A robot that exists only in memory, for development and tests.

pub mod capabilities;

use crate::config::Configuration;
use crate::core::capabilities::pending_map_change_handling::PENDING_MAP_CHANGE_EVENT_ID;
use crate::core::capabilities::{
    auto_empty_dock_auto_empty_duration_control, auto_empty_dock_auto_empty_interval_control,
    auto_empty_dock_manual_trigger, basic_control, carpet_sensor_mode_control, clean_route_control,
    combined_virtual_restrictions, consumable_monitoring, do_not_disturb, duststreaming,
    go_to_location, high_resolution_manual_control, locate, manual_control, map_annotations,
    map_reset, map_segment_edit, map_segment_material_control, map_segment_rename, map_segmentation,
    map_snapshot, mapping_pass, mop_dock_clean_manual_trigger, mop_dock_dry_manual_trigger,
    mop_dock_mop_drying_time_control, mop_dock_mop_wash_temperature_control, obstacle_images,
    pending_map_change_handling, preset_selection, quirks, simple_toggle, speaker_test,
    speaker_volume_control, statistics, voice_pack_management, wifi_configuration, wifi_scan,
    zone_cleaning, CapabilityType,
};
use crate::core::{ModelDetails, RobotCore, ValetudoRobot, PROPERTY_FIRMWARE_VERSION};
use crate::events::{class, ValetudoEvent, ValetudoEventStore};
use crate::tools;
use capabilities as mock;
use serde_json::{json, Value as Json};
use std::sync::Arc;
use valetudo_types::map::{entity_type, LayerType, MapEntity, MapLayer, MapSize, ValetudoMap};
use valetudo_types::state::{AttachmentType, DockComponentType, DockStatusValue, StateAttribute};
use valetudo_types::MetaData;

const MAP_SIZE: i64 = 5000;
const PIXEL_SIZE: i64 = 5;
const RANGE_MIN: i64 = 200;
const RANGE_MAX: i64 = 800;

pub struct MockValetudoRobot {
    core: Arc<RobotCore>,
}

fn model_details() -> ModelDetails {
    ModelDetails {
        supported_attachments: vec![
            AttachmentType::Dustbin,
            AttachmentType::Watertank,
            AttachmentType::Mop,
        ],
        supported_dock_components: vec![
            DockComponentType::WaterTankClean,
            DockComponentType::WaterTankDirty,
            DockComponentType::Detergent,
            DockComponentType::Dustbag,
        ],
    }
}

impl MockValetudoRobot {
    pub fn create(
        config: Arc<Configuration>,
        events: Arc<ValetudoEventStore>,
    ) -> Arc<dyn ValetudoRobot> {
        let core = RobotCore::new(config, events.clone(), &model_details());
        build_map(&core);

        use simple_toggle::register as toggle;
        use CapabilityType as T;
        let c = || core.clone();
        // In the original's order, which is the order the API lists them in.
        let capabilities = [
            basic_control::register(mock::MockBasicControl::new(c())),
            toggle(T::CarpetModeControl, mock::MockToggle::new(false)),
            consumable_monitoring::register(mock::MockConsumableMonitoring::new(c())),
            do_not_disturb::register(mock::MockDoNotDisturb::new()),
            preset_selection::register(T::FanSpeedControl, mock::MockPresets::fan_speed(c())),
            preset_selection::register(T::WaterUsageControl, mock::MockPresets::water_usage(c())),
            speaker_volume_control::register(mock::MockSpeakerVolumeControl::new()),
            speaker_test::register(mock::MockSpeakerTest::new(c())),
            toggle(T::KeyLock, mock::MockToggle::new(false)),
            toggle(T::ObstacleAvoidanceControl, mock::MockToggle::new(true)),
            locate::register(Arc::new(mock::MockLocate)),
            wifi_configuration::register(mock::MockWifiConfiguration::new(c())),
            wifi_scan::register(Arc::new(mock::MockWifiScan)),
            go_to_location::register(mock::MockGoToLocation::new(c())),
            map_reset::register(mock::MockMapReset::new(c())),
            toggle(T::PersistentMapControl, mock::MockToggle::new(true)),
            pending_map_change_handling::register(mock::MockPendingMapChangeHandling::new(c())),
            map_segmentation::register(mock::MockMapSegmentation::new(c())),
            zone_cleaning::register(Arc::new(mock::MockZoneCleaning)),
            auto_empty_dock_manual_trigger::register(Arc::new(
                mock::MockAutoEmptyDockManualTrigger,
            )),
            auto_empty_dock_auto_empty_interval_control::register(
                mock::MockAutoEmptyDockAutoEmptyIntervalControl::new(),
            ),
            mapping_pass::register(Arc::new(mock::MockMappingPass)),
            voice_pack_management::register(mock::MockVoicePackManagement::new()),
            manual_control::register(mock::MockManualControl::new(c())),
            statistics::register(T::CurrentStatistics, mock::MockStatistics::current()),
            statistics::register(T::TotalStatistics, mock::MockStatistics::total()),
            preset_selection::register(
                T::OperationModeControl,
                mock::MockPresets::operation_mode(c()),
            ),
            toggle(T::PetObstacleAvoidanceControl, mock::MockToggle::new(true)),
            toggle(
                T::CollisionAvoidantNavigationControl,
                mock::MockToggle::new(true),
            ),
            carpet_sensor_mode_control::register(mock::MockCarpetSensorModeControl::new()),
            mop_dock_clean_manual_trigger::register(mock::MockMopDock::new(c())),
            mop_dock_dry_manual_trigger::register(mock::MockMopDock::new(c())),
            // Remaining capabilities, so the mock is a reference implementation
            // of every capability type even where a real robot has none.
            combined_virtual_restrictions::register(mock::MockCombinedVirtualRestrictions::new(
                c(),
            )),
            map_segment_edit::register(Arc::new(mock::MockMapSegmentEdit)),
            map_segment_rename::register(Arc::new(mock::MockMapSegmentRename)),
            map_segment_material_control::register(Arc::new(mock::MockMapSegmentMaterialControl)),
            map_annotations::register(Arc::new(mock::MockMapAnnotations)),
            map_snapshot::register(Arc::new(mock::MockMapSnapshot)),
            high_resolution_manual_control::register(mock::MockHighResolutionManualControl::new()),
            obstacle_images::register(mock::MockObstacleImages::new(), c()),
            quirks::register(mock::MockQuirks::new()),
            duststreaming::register(mock::MockDuststreaming::new(), core.config.clone()),
            auto_empty_dock_auto_empty_duration_control::register(
                mock::MockAutoEmptyDockAutoEmptyDurationControl::new(),
            ),
            clean_route_control::register(mock::MockCleanRouteControl::new()),
            mop_dock_mop_drying_time_control::register(
                mock::MockMopDockMopDryingTimeControl::new(),
            ),
            mop_dock_mop_wash_temperature_control::register(
                mock::MockMopDockMopWashTemperatureControl::new(),
            ),
            toggle(T::CameraLightControl, mock::MockToggle::new(true)),
            toggle(
                T::FloorMaterialDirectionAwareNavigationControl,
                mock::MockToggle::new(true),
            ),
            toggle(T::MopDockMopAutoDryingControl, mock::MockToggle::new(true)),
            toggle(T::MopExtensionControl, mock::MockToggle::new(true)),
            toggle(
                T::MopExtensionFurnitureLegHandlingControl,
                mock::MockToggle::new(true),
            ),
            toggle(T::MopTwistControl, mock::MockToggle::new(true)),
        ];
        for capability in capabilities {
            core.register_capability(capability);
        }

        // Raise events to make them visible in the UI.
        events.raise(ValetudoEvent::new(class::DUST_BIN_FULL));
        events.raise(ValetudoEvent::with_id(
            class::MOP_ATTACHMENT_REMINDER,
            "mop_attachment_reminder",
        ));
        events.raise(ValetudoEvent::with_id(
            class::PENDING_MAP_CHANGE,
            PENDING_MAP_CHANGE_EVENT_ID,
        ));
        events.raise(ValetudoEvent::error_state("This is an error message"));

        core.upsert_attribute(StateAttribute::dock_status(DockStatusValue::Idle));
        Arc::new(Self { core })
    }
}

/// Builds the mock's square room: a floor, its walls, the charger and the robot.
pub fn build_map(core: &RobotCore) {
    let mut floor = Vec::new();
    for x in RANGE_MIN..=RANGE_MAX {
        for y in RANGE_MIN..=RANGE_MAX {
            floor.extend([x, y]);
        }
    }
    let mut wall = Vec::new();
    for x in RANGE_MIN..=RANGE_MAX {
        wall.extend([x, RANGE_MIN, x, RANGE_MAX]);
    }
    for y in RANGE_MIN..=RANGE_MAX {
        wall.extend([RANGE_MIN, y, RANGE_MAX, y]);
    }
    // INFALLIBLE: both pixel lists are non-empty and hold whole coordinate pairs.
    let layers = [(LayerType::Floor, floor), (LayerType::Wall, wall)]
        .into_iter()
        .map(|(t, px)| MapLayer::new(t, &px, MetaData::new()).expect("mock layers are valid"))
        .collect();

    let origin = RANGE_MIN * PIXEL_SIZE;
    let mut robot = MapEntity::point(entity_type::ROBOT_POSITION, origin + 50, origin + 50);
    robot.meta_data.insert("angle".into(), 180.into());
    let mut meta = MetaData::new();
    meta.insert("pendingMapChange".into(), true.into());
    core.set_map(ValetudoMap::new(
        meta,
        MapSize {
            x: MAP_SIZE,
            y: MAP_SIZE,
        },
        PIXEL_SIZE,
        layers,
        vec![
            MapEntity::point(entity_type::CHARGER_LOCATION, origin + 50, origin),
            robot,
        ],
        uuid::Uuid::new_v4().to_string(),
    ));
    core.emit_map_updated();
}

#[async_trait::async_trait]
impl ValetudoRobot for MockValetudoRobot {
    fn core(&self) -> &Arc<RobotCore> {
        &self.core
    }
    fn implementation(&self) -> &'static str {
        "MockValetudoRobot"
    }
    fn model_name(&self) -> String {
        "MockValetudoRobot".into()
    }
    fn model_details(&self) -> ModelDetails {
        model_details()
    }
    fn properties(&self) -> Json {
        json!({ PROPERTY_FIRMWARE_VERSION: tools::valetudo_version() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::capabilities::testing::{self, call};
    use axum::http::StatusCode;

    fn robot() -> Arc<dyn ValetudoRobot> {
        let core = testing::core();
        MockValetudoRobot::create(core.config.clone(), core.event_store.clone())
    }

    /// Sends a request to the routes of one of the robot's capabilities.
    async fn request(
        robot: &Arc<dyn ValetudoRobot>,
        type_: CapabilityType,
        method: &str,
        path: &str,
        body: Option<&str>,
    ) -> (u16, String) {
        let capability = robot
            .core()
            .registered_capabilities()
            .into_iter()
            .find(|c| c.type_ == type_)
            .unwrap();
        let (status, _, body) = call(&capability.router, method, path, body).await;
        (status.as_u16(), body)
    }

    #[tokio::test]
    async fn capabilities_are_listed_in_the_original_order() {
        let names: Vec<&str> = robot()
            .core()
            .capability_types()
            .iter()
            .map(CapabilityType::as_str)
            .collect();
        assert_eq!(
            names,
            [
                "BasicControlCapability",
                "CarpetModeControlCapability",
                "ConsumableMonitoringCapability",
                "DoNotDisturbCapability",
                "FanSpeedControlCapability",
                "WaterUsageControlCapability",
                "SpeakerVolumeControlCapability",
                "SpeakerTestCapability",
                "KeyLockCapability",
                "ObstacleAvoidanceControlCapability",
                "LocateCapability",
                "WifiConfigurationCapability",
                "WifiScanCapability",
                "GoToLocationCapability",
                "MapResetCapability",
                "PersistentMapControlCapability",
                "PendingMapChangeHandlingCapability",
                "MapSegmentationCapability",
                "ZoneCleaningCapability",
                "AutoEmptyDockManualTriggerCapability",
                "AutoEmptyDockAutoEmptyIntervalControlCapability",
                "MappingPassCapability",
                "VoicePackManagementCapability",
                "ManualControlCapability",
                "CurrentStatisticsCapability",
                "TotalStatisticsCapability",
                "OperationModeControlCapability",
                "PetObstacleAvoidanceControlCapability",
                "CollisionAvoidantNavigationControlCapability",
                "CarpetSensorModeControlCapability",
                "MopDockCleanManualTriggerCapability",
                "MopDockDryManualTriggerCapability",
                "CombinedVirtualRestrictionsCapability",
                "MapSegmentEditCapability",
                "MapSegmentRenameCapability",
                "MapSegmentMaterialControlCapability",
                "MapAnnotationsCapability",
                "MapSnapshotCapability",
                "HighResolutionManualControlCapability",
                "ObstacleImagesCapability",
                "QuirksCapability",
                "DuststreamingCapability",
                "AutoEmptyDockAutoEmptyDurationControlCapability",
                "CleanRouteControlCapability",
                "MopDockMopDryingTimeControlCapability",
                "MopDockMopWashTemperatureControlCapability",
                "CameraLightControlCapability",
                "FloorMaterialDirectionAwareNavigationControlCapability",
                "MopDockMopAutoDryingControlCapability",
                "MopExtensionControlCapability",
                "MopExtensionFurnitureLegHandlingControlCapability",
                "MopTwistControlCapability",
            ]
        );
    }

    #[tokio::test]
    async fn toggles_start_as_in_the_original() {
        let robot = robot();
        for (type_, enabled) in [
            (CapabilityType::CarpetModeControl, false),
            (CapabilityType::KeyLock, false),
            (CapabilityType::ObstacleAvoidanceControl, true),
            (CapabilityType::PersistentMapControl, true),
            (CapabilityType::PetObstacleAvoidanceControl, true),
            (CapabilityType::CollisionAvoidantNavigationControl, true),
        ] {
            assert_eq!(
                request(&robot, type_, "GET", "/", None).await,
                (200, format!(r#"{{"enabled":{enabled}}}"#)),
                "{type_}"
            );
        }
    }

    #[tokio::test]
    async fn events_have_the_original_ids() {
        let robot = robot();
        let events = &robot.core().event_store;
        assert!(events.get_by_id("pending_map_change").is_some());
        assert!(events.get_by_id("mop_attachment_reminder").is_some());
        assert_eq!(events.get_all().len(), 4);
    }

    #[tokio::test]
    async fn speaker_volume_and_test_sound() {
        use CapabilityType::{SpeakerTest, SpeakerVolumeControl};
        let robot = robot();
        assert_eq!(
            request(&robot, SpeakerVolumeControl, "GET", "/", None).await,
            (200, r#"{"volume":80}"#.into())
        );
        for (body, status) in [
            (r#"{"action":"set_volume","value":12.5}"#, 200),
            (r#"{"action":"set_volume","value":"loud"}"#, 400),
            (r#"{"action":"set_volume"}"#, 400),
            (r#"{"action":"mute","value":1}"#, 400),
        ] {
            assert_eq!(
                request(&robot, SpeakerVolumeControl, "PUT", "/", Some(body))
                    .await
                    .0,
                status,
                "{body}"
            );
        }
        assert_eq!(
            request(&robot, SpeakerVolumeControl, "GET", "/", None)
                .await
                .1,
            r#"{"volume":12.5}"#
        );
        assert_eq!(
            request(
                &robot,
                SpeakerTest,
                "PUT",
                "/",
                Some(r#"{"action":"play_test_sound"}"#)
            )
            .await,
            (200, "OK".into())
        );
        assert_eq!(
            request(
                &robot,
                SpeakerTest,
                "PUT",
                "/",
                Some(r#"{"action":"beep"}"#)
            )
            .await
            .0,
            400
        );
    }

    #[tokio::test]
    async fn manual_control_routes() {
        use CapabilityType::ManualControl;
        let robot = robot();
        assert_eq!(
            request(&robot, ManualControl, "GET", "/properties", None)
                .await
                .1,
            r#"{"supportedMovementCommands":["forward","backward","rotate_clockwise","rotate_counterclockwise"]}"#
        );
        let forward = r#"{"action":"move","movementCommand":"forward"}"#;
        assert_eq!(
            request(&robot, ManualControl, "PUT", "/", Some(forward)).await,
            (500, r#""Manual control mode is not active.""#.into())
        );
        assert_eq!(
            request(
                &robot,
                ManualControl,
                "PUT",
                "/",
                Some(r#"{"action":"enable"}"#)
            )
            .await
            .0,
            200
        );
        assert_eq!(
            request(&robot, ManualControl, "GET", "/", None).await.1,
            r#"{"enabled":true}"#
        );
        for (body, status) in [
            (forward, 200),
            (r#"{"action":"move"}"#, 400),
            (r#"{"action":"move","movementCommand":"jump"}"#, 400),
            (r#"{"action":"fly"}"#, 400),
            (r#"{"action":"disable"}"#, 200),
        ] {
            assert_eq!(
                request(&robot, ManualControl, "PUT", "/", Some(body))
                    .await
                    .0,
                status,
                "{body}"
            );
        }
    }

    #[tokio::test]
    async fn statistics_voice_pack_and_wifi_routes() {
        use CapabilityType as T;
        let robot = robot();
        robot.core().config.set("embedded", false.into());

        let (status, body) = request(&robot, T::CurrentStatistics, "GET", "/", None).await;
        assert_eq!(status, 200);
        let points: Vec<valetudo_types::core::ValetudoDataPoint> =
            serde_json::from_str(&body).unwrap();
        assert_eq!(
            points.iter().map(|p| p.value).collect::<Vec<_>>(),
            [1440.0, 630_000.0]
        );
        assert!(body.contains(r#""type":"time","value":1440}"#), "{body}");

        assert_eq!(
            request(&robot, T::VoicePackManagement, "GET", "/", None)
                .await
                .1,
            r#"{"currentLanguage":"EN","operationStatus":{"__class":"ValetudoVoicePackOperationStatus","metaData":{},"type":"idle"}}"#
        );
        for (body, status) in [
            (r#"{"action":"download"}"#, 400),
            (r#"{"action":"download","url":""}"#, 400),
            (
                r#"{"action":"fetch","url":"http://example.invalid/p"}"#,
                400,
            ),
            (
                r#"{"action":"download","url":"http://example.invalid/p","language":"DE"}"#,
                200,
            ),
        ] {
            assert_eq!(
                request(&robot, T::VoicePackManagement, "PUT", "/", Some(body))
                    .await
                    .0,
                status,
                "{body}"
            );
        }
        assert_eq!(
            request(&robot, T::VoicePackManagement, "GET", "/", None)
                .await
                .1,
            r#"{"currentLanguage":"EN","operationStatus":{"__class":"ValetudoVoicePackOperationStatus","metaData":{},"type":"downloading","progress":20}}"#
        );

        assert_eq!(
            request(
                &robot,
                T::WifiConfiguration,
                "PUT",
                "/",
                Some(r#"{"ssid":"x"}"#)
            )
            .await,
            (
                StatusCode::INTERNAL_SERVER_ERROR.as_u16(),
                r#""Cannot read properties of undefined (reading 'type')""#.into()
            )
        );
        assert_eq!(
            request(
                &robot,
                T::WifiConfiguration,
                "PUT",
                "/",
                Some(r#"{"credentials":{"type":"open"}}"#)
            )
            .await
            .0,
            200
        );
        assert_eq!(
            request(&robot, T::WifiConfiguration, "GET", "/", None)
                .await
                .1,
            r#"{"__class":"ValetudoWifiStatus","metaData":{},"state":"not_connected","details":{}}"#
        );
        assert_eq!(
            request(&robot, T::WifiScan, "GET", "/properties", None).await,
            (200, "{}".into())
        );
    }

    #[tokio::test]
    async fn dock_and_map_routes() {
        use CapabilityType as T;
        let robot = robot();
        let put = |type_, body: &'static str| {
            let robot = robot.clone();
            async move { request(&robot, type_, "PUT", "/", Some(body)).await.0 }
        };
        assert_eq!(
            put(T::AutoEmptyDockManualTrigger, r#"{"action":"trigger"}"#).await,
            200
        );
        assert_eq!(
            put(T::AutoEmptyDockManualTrigger, r#"{"action":"empty"}"#).await,
            400
        );
        assert_eq!(
            put(T::MappingPass, r#"{"action":"start_mapping"}"#).await,
            200
        );
        assert_eq!(
            put(T::MopDockDryManualTrigger, r#"{"action":"start"}"#).await,
            200
        );
        assert!(robot
            .core()
            .attributes()
            .contains(&StateAttribute::dock_status(DockStatusValue::Drying)));
        assert_eq!(
            put(T::MopDockCleanManualTrigger, r#"{"action":"stop"}"#).await,
            200
        );
        assert!(robot
            .core()
            .attributes()
            .contains(&StateAttribute::dock_status(DockStatusValue::Idle)));

        assert_eq!(
            put(
                T::MapSegmentation,
                r#"{"action":"start_segment_action","segment_ids":["foo_id"]}"#
            )
            .await,
            200
        );
        assert!(robot.core().attributes().iter().any(|a| matches!(
            a,
            StateAttribute::Status {
                value: valetudo_types::state::StatusValue::Cleaning,
                ..
            }
        )));

        let nonce = robot.core().map().nonce().map(str::to_owned);
        assert_eq!(put(T::MapReset, r#"{"action":"reset"}"#).await, 200);
        assert_ne!(robot.core().map().nonce().map(str::to_owned), nonce);
        assert_eq!(
            request(&robot, T::PendingMapChangeHandling, "GET", "/", None)
                .await
                .1,
            r#"{"pending":true}"#
        );
        assert_eq!(
            put(T::PendingMapChangeHandling, r#"{"action":"accept"}"#).await,
            200
        );
        assert_eq!(
            put(T::PendingMapChangeHandling, r#"{"action":"maybe"}"#).await,
            500
        );
        assert_eq!(
            put(
                T::ZoneCleaning,
                r#"{"action":"clean","zones":[{"points":{}}]}"#
            )
            .await,
            500
        );
        assert_eq!(
            put(T::ZoneCleaning, r#"{"action":"clean","zones":[]}"#).await,
            200
        );
        assert_eq!(
            request(&robot, T::ZoneCleaning, "GET", "/properties", None)
                .await
                .1,
            r#"{"zoneCount":{"min":1,"max":1},"iterationCount":{"min":1,"max":1}}"#
        );
    }
}
