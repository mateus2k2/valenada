//! Makes the dock empty the robot's dustbin now.

super::action_capability!(
    AutoEmptyDockManualTriggerCapability for AutoEmptyDockManualTrigger via "AutoEmptyDockManualTriggerCapabilityRouter",
    { "trigger" => trigger_auto_empty }
);
