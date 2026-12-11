//! What happens when the user interacts with an event.

use crate::core::capabilities::consumable_monitoring::ConsumableMonitoringCapability;
use crate::core::capabilities::pending_map_change_handling::PendingMapChangeHandlingCapability;
use crate::core::capabilities::CapabilityType;
use crate::core::RobotCore;
use crate::events::{class, EventHandler, ValetudoEvent};
use serde_json::Value as Json;
use std::sync::Arc;

pub mod interactions {
    pub const OK: &str = "ok";
    pub const YES: &str = "yes";
    pub const NO: &str = "no";
    pub const RESET: &str = "reset";
}

const INVALID_INTERACTION: &str = "Invalid Interaction";

/// Picks the handling for an event by its class, as the original's handler
/// factory does, and carries it out on the robot.
pub struct RobotEventHandler {
    core: Arc<RobotCore>,
}

impl RobotEventHandler {
    pub fn new(core: Arc<RobotCore>) -> Arc<Self> {
        Arc::new(Self { core })
    }

    /// "reset" resets the consumable the event is about.
    async fn consumable_depleted(
        &self,
        event: &ValetudoEvent,
        interaction: &str,
    ) -> Result<bool, String> {
        if interaction != interactions::RESET {
            return Err(INVALID_INTERACTION.into());
        }
        let capability = self
            .core
            .capability::<dyn ConsumableMonitoringCapability>(CapabilityType::ConsumableMonitoring)
            .ok_or("Robot is missing the required ConsumableMonitoringCapability")?;
        let field = |key: &str| event.fields.get(key).and_then(Json::as_str);
        capability
            .reset_consumable(field("type").unwrap_or_default(), field("subType"))
            .await
            .map_err(|e| e.message().to_owned())?;
        Ok(true)
    }

    /// "yes" accepts the new map, "no" rejects it.
    async fn pending_map_change(&self, interaction: &str) -> Result<bool, String> {
        let accept = match interaction {
            interactions::YES => true,
            interactions::NO => false,
            _ => return Err(INVALID_INTERACTION.into()),
        };
        let capability = self
            .core
            .capability::<dyn PendingMapChangeHandlingCapability>(
                CapabilityType::PendingMapChangeHandling,
            )
            .ok_or("Robot is missing the required PendingMapChangeHandlingCapability")?;
        let result = if accept {
            capability.accept_change().await
        } else {
            capability.reject_change().await
        };
        result.map_err(|e| e.message().to_owned())?;
        Ok(true)
    }
}

#[async_trait::async_trait]
impl EventHandler for RobotEventHandler {
    async fn interact(&self, event: &ValetudoEvent, interaction: &str) -> Result<bool, String> {
        if class::DISMISSIBLE.contains(&event.class) {
            return if interaction == interactions::OK {
                Ok(true)
            } else {
                Err(INVALID_INTERACTION.into())
            };
        }
        match event.class {
            class::CONSUMABLE_DEPLETED => self.consumable_depleted(event, interaction).await,
            class::PENDING_MAP_CHANGE => self.pending_map_change(interaction).await,
            _ => Err(format!("Missing Handler for Event: {}", event.class)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::capabilities::testing;
    use crate::core::capabilities::{
        consumable_monitoring, pending_map_change_handling, CapResult, CapabilityError,
    };
    use std::sync::Mutex;
    use valetudo_types::core::ValetudoConsumable;

    #[derive(Default)]
    struct Recorder(Mutex<Vec<String>>);

    #[async_trait::async_trait]
    impl ConsumableMonitoringCapability for Recorder {
        async fn get_consumables(&self) -> CapResult<Vec<ValetudoConsumable>> {
            Ok(Vec::new())
        }
        async fn reset_consumable(&self, type_: &str, sub_type: Option<&str>) -> CapResult {
            if type_ == "filter" {
                return Err(CapabilityError::msg("No such consumable"));
            }
            self.0
                .lock()
                .unwrap()
                .push(format!("reset {type_} {sub_type:?}"));
            Ok(())
        }
    }

    #[async_trait::async_trait]
    impl PendingMapChangeHandlingCapability for Recorder {
        async fn has_pending_change(&self) -> CapResult<bool> {
            Ok(true)
        }
        async fn accept_change(&self) -> CapResult {
            self.0.lock().unwrap().push("accept".into());
            Ok(())
        }
        async fn reject_change(&self) -> CapResult {
            self.0.lock().unwrap().push("reject".into());
            Ok(())
        }
    }

    #[tokio::test]
    async fn dismissible_events_take_ok() {
        let handler = RobotEventHandler::new(testing::core());
        let event = ValetudoEvent::new(class::DUST_BIN_FULL);
        assert_eq!(handler.interact(&event, "ok").await, Ok(true));
        assert_eq!(
            handler.interact(&event, "yes").await,
            Err("Invalid Interaction".into())
        );
    }

    #[tokio::test]
    async fn consumable_events_reset_the_consumable() {
        let core = testing::core();
        let handler = RobotEventHandler::new(core.clone());
        let event = ValetudoEvent::consumable_depleted("brush", "main");
        assert_eq!(
            handler.interact(&event, "reset").await,
            Err("Robot is missing the required ConsumableMonitoringCapability".into())
        );
        let recorder = Arc::new(Recorder::default());
        core.register_capability(consumable_monitoring::register(recorder.clone()));
        assert_eq!(handler.interact(&event, "reset").await, Ok(true));
        assert_eq!(
            *recorder.0.lock().unwrap(),
            vec![r#"reset brush Some("main")"#.to_string()]
        );
        assert_eq!(
            handler.interact(&event, "ok").await,
            Err("Invalid Interaction".into())
        );
        // What the capability fails with is what the interaction fails with.
        let other = ValetudoEvent::consumable_depleted("filter", "main");
        assert_eq!(
            handler.interact(&other, "reset").await,
            Err("No such consumable".into())
        );
    }

    #[tokio::test]
    async fn map_change_events_accept_or_reject() {
        let core = testing::core();
        let handler = RobotEventHandler::new(core.clone());
        let event = ValetudoEvent::with_id(class::PENDING_MAP_CHANGE, "pending_map_change");
        assert_eq!(
            handler.interact(&event, "yes").await,
            Err("Robot is missing the required PendingMapChangeHandlingCapability".into())
        );
        let recorder = Arc::new(Recorder::default());
        core.register_capability(pending_map_change_handling::register(recorder.clone()));
        assert_eq!(handler.interact(&event, "yes").await, Ok(true));
        assert_eq!(handler.interact(&event, "no").await, Ok(true));
        assert_eq!(
            *recorder.0.lock().unwrap(),
            vec!["accept".to_string(), "reject".to_string()]
        );
        assert_eq!(
            handler.interact(&event, "reset").await,
            Err("Invalid Interaction".into())
        );
    }
}
