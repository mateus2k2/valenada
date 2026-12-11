//! Mock capabilities for settings, consumables, statistics and voice packs.

use crate::core::capabilities::auto_empty_dock_auto_empty_interval_control::AutoEmptyDockAutoEmptyIntervalControlCapability;
use crate::core::capabilities::carpet_sensor_mode_control::CarpetSensorModeControlCapability;
use crate::core::capabilities::consumable_monitoring::{
    mark_events_as_processed, raise_event_if_required, ConsumableMonitoringCapability,
};
use crate::core::capabilities::do_not_disturb::DoNotDisturbCapability;
use crate::core::capabilities::speaker_test::SpeakerTestCapability;
use crate::core::capabilities::speaker_volume_control::SpeakerVolumeControlCapability;
use crate::core::capabilities::statistics::StatisticsCapability;
use crate::core::capabilities::voice_pack_management::{
    VoicePackDownload, VoicePackManagementCapability,
};
use crate::core::capabilities::{CapResult, CapabilityError, CapabilityType};
use crate::core::RobotCore;
use crate::{log_info, logger};
use serde_json::{json, Value as Json};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::time::Instant;
use valetudo_types::core::{
    json_number, AutoEmptyDockAutoEmptyInterval, CarpetSensorMode, ConsumableSubType,
    ConsumableType, ConsumableUnit, DataPointType, ScheduleTime, ValetudoConsumable,
    ValetudoDNDConfiguration, ValetudoDataPoint, ValetudoVoicePackOperationStatus,
    VoicePackOperationStatusType,
};
use valetudo_types::state::{is_active_state, AttributeClass, AttributeMatcher, StateAttribute};

/// Type, sub type and service life in minutes of the mock's consumables.
const CONSUMABLES: [(ConsumableType, ConsumableSubType, f64); 5] = [
    (ConsumableType::Brush, ConsumableSubType::Main, 60.0),
    (ConsumableType::Brush, ConsumableSubType::SideRight, 30.0),
    (ConsumableType::Filter, ConsumableSubType::Main, 10.0),
    (ConsumableType::Cleaning, ConsumableSubType::Sensor, 5.0),
    (ConsumableType::Mop, ConsumableSubType::Main, 1.0),
];

pub struct MockConsumableMonitoring {
    core: Arc<RobotCore>,
    remaining: Mutex<[f64; 5]>,
}

impl MockConsumableMonitoring {
    /// Starts the wear simulation: a minute of activity costs every
    /// consumable a minute of its life.
    pub fn new(core: Arc<RobotCore>) -> Arc<Self> {
        let cap = Arc::new(Self {
            core,
            remaining: Mutex::new(CONSUMABLES.map(|c| c.2)),
        });
        let weak = Arc::downgrade(&cap);
        super::spawn_simulation(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(60));
            tick.tick().await;
            loop {
                tick.tick().await;
                let Some(cap) = weak.upgrade() else { break };
                cap.wear();
            }
        });
        cap
    }

    fn wear(&self) {
        let active = matches!(
            self.core
                .first_matching_attribute(&AttributeMatcher::class(AttributeClass::Status)),
            Some(StateAttribute::Status { value, .. }) if is_active_state(value)
        );
        if active {
            for remaining in self.remaining.lock().unwrap().iter_mut() {
                *remaining = (*remaining - 1.0).max(0.0);
            }
        }
    }
}

#[async_trait::async_trait]
impl ConsumableMonitoringCapability for MockConsumableMonitoring {
    async fn get_consumables(&self) -> CapResult<Vec<ValetudoConsumable>> {
        let remaining = *self.remaining.lock().unwrap();
        let consumables: Vec<_> = CONSUMABLES
            .iter()
            .zip(remaining)
            .map(|((type_, sub_type, _), remaining)| {
                ValetudoConsumable::new(*type_, *sub_type, remaining, ConsumableUnit::Minutes)
            })
            .collect();
        raise_event_if_required(&self.core.event_store, &consumables);
        Ok(consumables)
    }

    async fn reset_consumable(&self, type_: &str, sub_type: Option<&str>) -> CapResult {
        let index = CONSUMABLES
            .iter()
            .position(|(t, s, _)| t.as_str() == type_ && Some(s.as_str()) == sub_type)
            .ok_or_else(|| CapabilityError::msg("No such consumable"))?;
        self.remaining.lock().unwrap()[index] = CONSUMABLES[index].2;
        mark_events_as_processed(&self.core.event_store, type_, sub_type);
        Ok(())
    }

    fn properties(&self) -> Json {
        let available: Vec<Json> = CONSUMABLES
            .iter()
            .map(|(type_, sub_type, life)| {
                // The original mock announces its mop in percent.
                let unit = if *type_ == ConsumableType::Mop {
                    ConsumableUnit::Percent
                } else {
                    ConsumableUnit::Minutes
                };
                json!({
                    "type": type_,
                    "subType": sub_type,
                    "unit": unit,
                    "maxValue": json_number(*life)
                })
            })
            .collect();
        json!({ "availableConsumables": available })
    }
}

pub struct MockDoNotDisturb(Mutex<ValetudoDNDConfiguration>);

impl MockDoNotDisturb {
    pub fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new(ValetudoDNDConfiguration::new(
            Some(true),
            ScheduleTime::new(22, 0),
            ScheduleTime::new(8, 0),
        ))))
    }
}

#[async_trait::async_trait]
impl DoNotDisturbCapability for MockDoNotDisturb {
    async fn get_dnd_configuration(&self) -> CapResult<ValetudoDNDConfiguration> {
        Ok(self.0.lock().unwrap().clone())
    }
    async fn set_dnd_configuration(&self, config: ValetudoDNDConfiguration) -> CapResult {
        *self.0.lock().unwrap() = config;
        Ok(())
    }
}

pub struct MockSpeakerVolumeControl(Mutex<f64>);

impl MockSpeakerVolumeControl {
    pub fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new(80.0)))
    }
}

#[async_trait::async_trait]
impl SpeakerVolumeControlCapability for MockSpeakerVolumeControl {
    async fn get_volume(&self) -> CapResult<f64> {
        Ok(*self.0.lock().unwrap())
    }
    async fn set_volume(&self, value: f64) -> CapResult {
        *self.0.lock().unwrap() = value;
        Ok(())
    }
}

pub struct MockSpeakerTest {
    core: Arc<RobotCore>,
}

impl MockSpeakerTest {
    pub fn new(core: Arc<RobotCore>) -> Arc<Self> {
        Arc::new(Self { core })
    }
}

#[async_trait::async_trait]
impl SpeakerTestCapability for MockSpeakerTest {
    async fn play_test_sound(&self) -> CapResult {
        let volume = self
            .core
            .capability::<dyn SpeakerVolumeControlCapability>(CapabilityType::SpeakerVolumeControl)
            .ok_or_else(|| {
                CapabilityError::msg("Cannot read properties of undefined (reading 'getVolume')")
            })?
            .get_volume()
            .await?;
        log_info!("Playing test sound at {} % volume", json_number(volume));
        Ok(())
    }
}

pub struct MockAutoEmptyDockAutoEmptyIntervalControl(Mutex<AutoEmptyDockAutoEmptyInterval>);

impl MockAutoEmptyDockAutoEmptyIntervalControl {
    pub fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new(AutoEmptyDockAutoEmptyInterval::Normal)))
    }
}

#[async_trait::async_trait]
impl AutoEmptyDockAutoEmptyIntervalControlCapability for MockAutoEmptyDockAutoEmptyIntervalControl {
    async fn get_interval(&self) -> CapResult<AutoEmptyDockAutoEmptyInterval> {
        Ok(*self.0.lock().unwrap())
    }
    async fn set_interval(&self, value: AutoEmptyDockAutoEmptyInterval) -> CapResult {
        *self.0.lock().unwrap() = value;
        Ok(())
    }
    fn properties(&self) -> Json {
        json!({ "supportedIntervals": AutoEmptyDockAutoEmptyInterval::ALL })
    }
}

pub struct MockCarpetSensorModeControl(Mutex<CarpetSensorMode>);

impl MockCarpetSensorModeControl {
    pub fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new(CarpetSensorMode::Lift)))
    }
}

#[async_trait::async_trait]
impl CarpetSensorModeControlCapability for MockCarpetSensorModeControl {
    async fn get_mode(&self) -> CapResult<CarpetSensorMode> {
        Ok(*self.0.lock().unwrap())
    }
    async fn set_mode(&self, value: CarpetSensorMode) -> CapResult {
        *self.0.lock().unwrap() = value;
        Ok(())
    }
    fn properties(&self) -> Json {
        json!({
            "supportedModes": [CarpetSensorMode::Lift, CarpetSensorMode::Avoid, CarpetSensorMode::Off]
        })
    }
}

/// Fixed figures: 24 minutes and 63 m² per cleanup.
pub struct MockStatistics(Vec<(DataPointType, f64)>);

impl MockStatistics {
    pub fn current() -> Arc<Self> {
        Arc::new(Self(vec![
            (DataPointType::Time, 24.0 * 60.0),
            (DataPointType::Area, 63.0 * 10_000.0),
        ]))
    }
    pub fn total() -> Arc<Self> {
        let count = 5.0;
        Arc::new(Self(vec![
            (DataPointType::Time, count * 24.0 * 60.0),
            (DataPointType::Area, count * 63.0 * 10_000.0),
            (DataPointType::Count, count),
        ]))
    }
}

#[async_trait::async_trait]
impl StatisticsCapability for MockStatistics {
    async fn get_statistics(&self) -> CapResult<Vec<ValetudoDataPoint>> {
        let now = logger::iso_now();
        Ok(self
            .0
            .iter()
            .map(|(type_, value)| ValetudoDataPoint::new(now.clone(), *type_, *value))
            .collect())
    }
    fn properties(&self) -> Json {
        let available: Vec<DataPointType> = self.0.iter().map(|(type_, _)| *type_).collect();
        json!({ "availableStatistics": available })
    }
}

struct VoicePackState {
    language: Option<String>,
    status: VoicePackOperationStatusType,
    progress: Option<f64>,
}

pub struct MockVoicePackManagement(Arc<Mutex<VoicePackState>>);

impl MockVoicePackManagement {
    pub fn new() -> Arc<Self> {
        Arc::new(Self(Arc::new(Mutex::new(VoicePackState {
            language: Some("EN".into()),
            status: VoicePackOperationStatusType::Idle,
            progress: None,
        }))))
    }
}

fn advance(state: &Mutex<VoicePackState>) {
    let mut state = state.lock().unwrap();
    state.progress = Some(state.progress.unwrap_or(0.0) + 20.0);
}

#[async_trait::async_trait]
impl VoicePackManagementCapability for MockVoicePackManagement {
    async fn get_current_voice_language(&self) -> CapResult<Option<String>> {
        Ok(self.0.lock().unwrap().language.clone())
    }

    /// Pretends to download for five seconds and to install for another
    /// five, then reports the requested language as the current one.
    async fn download_voice_pack(&self, download: VoicePackDownload) -> CapResult {
        {
            let mut state = self.0.lock().unwrap();
            state.status = VoicePackOperationStatusType::Downloading;
            state.progress = Some(0.0);
        }
        // The first step is due at once.
        advance(&self.0);
        let state = self.0.clone();
        let start = Instant::now();
        tokio::spawn(async move {
            let at = |seconds: u64| tokio::time::sleep_until(start + Duration::from_secs(seconds));
            for second in 1..5 {
                at(second).await;
                advance(&state);
            }
            at(6).await;
            {
                let mut state = state.lock().unwrap();
                state.status = VoicePackOperationStatusType::Installing;
                state.progress = Some(0.0);
            }
            for second in 7..12 {
                at(second).await;
                advance(&state);
            }
            at(13).await;
            let mut state = state.lock().unwrap();
            state.status = VoicePackOperationStatusType::Idle;
            state.language = download.language;
        });
        Ok(())
    }

    async fn get_voice_pack_operation_status(&self) -> CapResult<ValetudoVoicePackOperationStatus> {
        let state = self.0.lock().unwrap();
        Ok(ValetudoVoicePackOperationStatus::new(
            state.status,
            state.progress,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::capabilities::testing;
    use valetudo_types::state::{StatusFlag, StatusValue};

    #[tokio::test]
    async fn consumables_wear_while_active_and_reset() {
        let core = testing::core();
        let cap = MockConsumableMonitoring::new(core.clone());
        cap.wear();
        assert_eq!(*cap.remaining.lock().unwrap(), [60.0, 30.0, 10.0, 5.0, 1.0]);
        core.upsert_attribute(StateAttribute::status(
            StatusValue::Cleaning,
            StatusFlag::None,
            None,
        ));
        cap.wear();
        cap.wear();
        assert_eq!(*cap.remaining.lock().unwrap(), [58.0, 28.0, 8.0, 3.0, 0.0]);

        // Listing them raises the event for the worn out mop.
        let consumables = cap.get_consumables().await.unwrap();
        assert_eq!(consumables[4].remaining.value, 0.0);
        let event = "consumable_depleted_mop_main";
        assert!(!core.event_store.get_by_id(event).unwrap().processed);

        cap.reset_consumable("mop", Some("main")).await.unwrap();
        assert!(core.event_store.get_by_id(event).unwrap().processed);
        assert_eq!(cap.remaining.lock().unwrap()[4], 1.0);
        for (type_, sub_type) in [
            ("mop", None),
            ("mop", Some("none")),
            ("wheel", Some("main")),
        ] {
            assert_eq!(
                cap.reset_consumable(type_, sub_type)
                    .await
                    .unwrap_err()
                    .message(),
                "No such consumable"
            );
        }
        assert_eq!(
            cap.properties()["availableConsumables"][4],
            json!({"type": "mop", "subType": "main", "unit": "percent", "maxValue": 1})
        );
    }

    #[tokio::test]
    async fn statistics_and_settings() {
        let total = MockStatistics::total();
        let points = total.get_statistics().await.unwrap();
        assert_eq!(
            points.iter().map(|p| p.value).collect::<Vec<_>>(),
            [7200.0, 3_150_000.0, 5.0]
        );
        assert_eq!(
            total.properties(),
            json!({"availableStatistics": ["time", "area", "count"]})
        );
        assert_eq!(
            MockStatistics::current().properties(),
            json!({"availableStatistics": ["time", "area"]})
        );
        assert_eq!(
            MockAutoEmptyDockAutoEmptyIntervalControl::new().properties(),
            json!({"supportedIntervals": ["off", "infrequent", "normal", "frequent"]})
        );
        assert_eq!(
            MockCarpetSensorModeControl::new().properties(),
            json!({"supportedModes": ["lift", "avoid", "off"]})
        );
        let dnd = MockDoNotDisturb::new();
        assert_eq!(
            dnd.get_dnd_configuration().await.unwrap().start,
            ScheduleTime::new(22, 0)
        );
    }

    #[tokio::test]
    async fn speaker_test_reads_the_volume() {
        let core = testing::core();
        let test = MockSpeakerTest::new(core.clone());
        assert!(test.play_test_sound().await.is_err());
        core.register_capability(crate::core::capabilities::speaker_volume_control::register(
            MockSpeakerVolumeControl::new(),
        ));
        test.play_test_sound().await.unwrap();
    }

    #[tokio::test]
    async fn voice_pack_download_starts_at_once() {
        let cap = MockVoicePackManagement::new();
        assert_eq!(
            cap.get_voice_pack_operation_status().await.unwrap(),
            ValetudoVoicePackOperationStatus::new(VoicePackOperationStatusType::Idle, None)
        );
        cap.download_voice_pack(VoicePackDownload {
            url: "http://example.com/pack".into(),
            language: Some("DE".into()),
            hash: None,
        })
        .await
        .unwrap();
        assert_eq!(
            cap.get_voice_pack_operation_status().await.unwrap(),
            ValetudoVoicePackOperationStatus::new(
                VoicePackOperationStatusType::Downloading,
                Some(20.0)
            )
        );
        assert_eq!(
            cap.get_current_voice_language().await.unwrap().as_deref(),
            Some("EN")
        );
    }
}
