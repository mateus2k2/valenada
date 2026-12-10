//! Discards the robot's map.

super::action_capability!(
    MapResetCapability for MapReset via "MapResetCapabilityRouter",
    { "reset" => reset }
);
