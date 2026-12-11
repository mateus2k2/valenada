//! The water temperature the dock washes the mops with.

use valetudo_types::core::MopDockMopWashTemperature;

super::selection_capability!(
    MopDockMopWashTemperatureControlCapability for MopDockMopWashTemperatureControl via "MopDockMopWashTemperatureControlCapabilityRouter",
    "temperature": MopDockMopWashTemperature => get_temperature, set_temperature,
    properties { "supportedTemperatures": [] }
);
