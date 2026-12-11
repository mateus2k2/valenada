//! Sends the robot out to map the home without cleaning.

super::action_capability!(
    MappingPassCapability for MappingPass via "MappingPassCapabilityRouter",
    { "start_mapping" => start_mapping }
);
