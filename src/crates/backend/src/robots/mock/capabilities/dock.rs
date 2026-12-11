//! Mock capabilities of the dock.

use crate::core::capabilities::auto_empty_dock_manual_trigger::AutoEmptyDockManualTriggerCapability;
use crate::core::capabilities::mop_dock_clean_manual_trigger::MopDockCleanManualTriggerCapability;
use crate::core::capabilities::mop_dock_dry_manual_trigger::MopDockDryManualTriggerCapability;
use crate::core::capabilities::CapResult;
use crate::core::RobotCore;
use crate::log_info;
use std::sync::Arc;
use valetudo_types::state::{DockStatusValue, StateAttribute};

pub struct MockAutoEmptyDockManualTrigger;

#[async_trait::async_trait]
impl AutoEmptyDockManualTriggerCapability for MockAutoEmptyDockManualTrigger {
    async fn trigger_auto_empty(&self) -> CapResult {
        log_info!("Auto Empty Dock Auto Empty triggered manually");
        Ok(())
    }
}

/// Mop cleaning and drying, which only show in the dock status attribute.
pub struct MockMopDock {
    core: Arc<RobotCore>,
}

impl MockMopDock {
    pub fn new(core: Arc<RobotCore>) -> Arc<Self> {
        Arc::new(Self { core })
    }

    fn set_status(&self, value: DockStatusValue) -> CapResult {
        self.core
            .upsert_attribute(StateAttribute::dock_status(value));
        Ok(())
    }
}

#[async_trait::async_trait]
impl MopDockCleanManualTriggerCapability for MockMopDock {
    async fn start_cleaning(&self) -> CapResult {
        self.set_status(DockStatusValue::Cleaning)
    }
    async fn stop_cleaning(&self) -> CapResult {
        self.set_status(DockStatusValue::Idle)
    }
}

#[async_trait::async_trait]
impl MopDockDryManualTriggerCapability for MockMopDock {
    async fn start_drying(&self) -> CapResult {
        self.set_status(DockStatusValue::Drying)
    }
    async fn stop_drying(&self) -> CapResult {
        self.set_status(DockStatusValue::Idle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::capabilities::testing;
    use valetudo_types::state::{AttributeClass, AttributeMatcher};

    #[tokio::test]
    async fn mop_dock_actions_show_in_the_dock_status() {
        let core = testing::core();
        let dock = MockMopDock::new(core.clone());
        let status = || match core
            .first_matching_attribute(&AttributeMatcher::class(AttributeClass::DockStatus))
        {
            Some(StateAttribute::DockStatus { value, .. }) => Some(value),
            _ => None,
        };
        dock.start_cleaning().await.unwrap();
        assert_eq!(status(), Some(DockStatusValue::Cleaning));
        dock.start_drying().await.unwrap();
        assert_eq!(status(), Some(DockStatusValue::Drying));
        dock.stop_drying().await.unwrap();
        assert_eq!(status(), Some(DockStatusValue::Idle));
        assert_eq!(core.attributes().len(), 1);
    }
}
