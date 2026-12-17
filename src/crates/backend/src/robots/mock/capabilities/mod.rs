//! In-memory capability implementations for the mock robot.

mod dock;
mod extras;
mod navigation;
mod network;
mod settings;

pub use dock::*;
pub use extras::*;
pub use navigation::*;
pub use network::*;
pub use settings::*;

use crate::core::capabilities::basic_control::BasicControlCapability;
use crate::core::capabilities::locate::LocateCapability;
use crate::core::capabilities::preset_selection::{
    PresetSelectionCapability, ValetudoSelectionPreset,
};
use crate::core::capabilities::simple_toggle::SimpleToggleCapability;
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::core::RobotCore;
use crate::log_info;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use valetudo_types::state::{
    intensity, mode, AttributeClass, AttributeMatcher, BatteryFlag, PresetType, StateAttribute,
    StatusFlag, StatusValue,
};

/// Runs a background simulation of the mock. Without a Tokio runtime (a
/// plain unit test building the robot) the simulation is left out.
pub(crate) fn spawn_simulation(simulation: impl std::future::Future<Output = ()> + Send + 'static) {
    if let Ok(runtime) = tokio::runtime::Handle::try_current() {
        runtime.spawn(simulation);
    }
}

fn status_matcher() -> AttributeMatcher {
    AttributeMatcher::class(AttributeClass::Status)
}

pub struct MockBasicControl {
    core: Arc<RobotCore>,
}

impl MockBasicControl {
    /// Adds the status and battery attributes and starts the battery
    /// simulation: it charges while docked and drains otherwise.
    pub fn new(core: Arc<RobotCore>) -> Arc<Self> {
        core.upsert_attribute(StateAttribute::status(
            StatusValue::Docked,
            StatusFlag::None,
            None,
        ));
        core.upsert_attribute(StateAttribute::battery(100.0, BatteryFlag::None));
        let c = core.clone();
        spawn_simulation(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(5));
            tick.tick().await;
            loop {
                tick.tick().await;
                let docked = matches!(
                    c.first_matching_attribute(&status_matcher()),
                    Some(StateAttribute::Status {
                        value: StatusValue::Docked,
                        ..
                    })
                );
                c.mutate_attribute(&AttributeMatcher::class(AttributeClass::Battery), |a| {
                    if let StateAttribute::Battery { level, .. } = a {
                        if docked && *level < 100.0 {
                            *level += 1.0;
                        } else if !docked && *level > 0.0 {
                            *level -= 1.0;
                        }
                    }
                });
            }
        });
        Arc::new(Self { core })
    }

    fn set_status(core: &RobotCore, new: StatusValue) {
        core.mutate_attribute(&status_matcher(), |a| {
            if let StateAttribute::Status { value, .. } = a {
                *value = new;
            }
        });
    }
}

#[async_trait::async_trait]
impl BasicControlCapability for MockBasicControl {
    async fn start(&self) -> CapResult {
        Self::set_status(&self.core, StatusValue::Cleaning);
        Ok(())
    }
    async fn stop(&self) -> CapResult {
        Self::set_status(&self.core, StatusValue::Idle);
        Ok(())
    }
    async fn pause(&self) -> CapResult {
        Self::set_status(&self.core, StatusValue::Paused);
        Ok(())
    }
    async fn home(&self) -> CapResult {
        Self::set_status(&self.core, StatusValue::Returning);
        let core = self.core.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(10)).await;
            Self::set_status(&core, StatusValue::Docked);
        });
        Ok(())
    }
}

/// A preset list whose selection is mirrored in a state attribute.
pub struct MockPresets {
    core: Arc<RobotCore>,
    type_: PresetType,
    presets: Vec<ValetudoSelectionPreset>,
}

impl MockPresets {
    fn new(core: Arc<RobotCore>, type_: PresetType, names: &[&str], initial: &str) -> Arc<Self> {
        let presets = names
            .iter()
            .enumerate()
            .map(|(i, n)| ValetudoSelectionPreset::new(n, i as u64))
            .collect();
        core.upsert_attribute(StateAttribute::preset(type_, initial));
        Arc::new(Self {
            core,
            type_,
            presets,
        })
    }
    pub fn fan_speed(core: Arc<RobotCore>) -> Arc<Self> {
        use intensity::*;
        Self::new(
            core,
            PresetType::FanSpeed,
            &[OFF, MIN, LOW, MEDIUM, HIGH, TURBO, MAX],
            MEDIUM,
        )
    }
    pub fn water_usage(core: Arc<RobotCore>) -> Arc<Self> {
        use intensity::*;
        Self::new(
            core,
            PresetType::WaterGrade,
            &[OFF, MIN, LOW, MEDIUM, HIGH, MAX],
            MEDIUM,
        )
    }
    pub fn operation_mode(core: Arc<RobotCore>) -> Arc<Self> {
        use mode::*;
        Self::new(
            core,
            PresetType::OperationMode,
            &[MOP, VACUUM, VACUUM_AND_MOP, VACUUM_THEN_MOP],
            VACUUM,
        )
    }
}

#[async_trait::async_trait]
impl PresetSelectionCapability for MockPresets {
    fn presets(&self) -> &[ValetudoSelectionPreset] {
        &self.presets
    }
    async fn select_preset(&self, preset: &str) -> CapResult {
        if !self.presets.iter().any(|p| p.name == preset) {
            return Err(CapabilityError::msg("Invalid Preset"));
        }
        let matcher = AttributeMatcher::typed(AttributeClass::PresetSelection, self.type_.as_str());
        self.core.mutate_attribute(&matcher, |a| {
            if let StateAttribute::PresetSelection { value, .. } = a {
                *value = preset.to_string();
            }
        });
        Ok(())
    }
}

/// An on/off setting kept in memory.
pub struct MockToggle(AtomicBool);

impl MockToggle {
    pub fn new(enabled: bool) -> Arc<Self> {
        Arc::new(Self(AtomicBool::new(enabled)))
    }
}

#[async_trait::async_trait]
impl SimpleToggleCapability for MockToggle {
    async fn is_enabled(&self) -> CapResult<bool> {
        Ok(self.0.load(Ordering::Relaxed))
    }
    async fn enable(&self) -> CapResult {
        self.0.store(true, Ordering::Relaxed);
        Ok(())
    }
    async fn disable(&self) -> CapResult {
        self.0.store(false, Ordering::Relaxed);
        Ok(())
    }
}

pub struct MockLocate;

#[async_trait::async_trait]
impl LocateCapability for MockLocate {
    async fn locate(&self) -> CapResult {
        // The terminal bell stands in for the robot's speaker.
        print!("\x07");
        log_info!("Locating robot");
        Ok(())
    }
}
