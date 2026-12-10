//! Starts and stops the dock's mop drying.

super::action_capability!(
    MopDockDryManualTriggerCapability for MopDockDryManualTrigger via "MopDockDryManualTriggerCapabilityRouter",
    { "start" => start_drying, "stop" => stop_drying }
);
