//! How long the dock dries the mops.

use valetudo_types::core::MopDockMopDryingTime;

super::selection_capability!(
    MopDockMopDryingTimeControlCapability for MopDockMopDryingTimeControl via "MopDockMopDryingTimeControlCapabilityRouter",
    "duration": MopDockMopDryingTime => get_duration, set_duration,
    properties { "supportedDurations": [] }
);
