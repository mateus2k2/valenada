//! What the robot does when its sensor finds carpet.

use valetudo_types::core::CarpetSensorMode;

super::selection_capability!(
    CarpetSensorModeControlCapability for CarpetSensorModeControl via "CarpetSensorModeControlCapabilityRouter",
    "mode": CarpetSensorMode => get_mode, set_mode,
    properties { "supportedModes": [] }
);
