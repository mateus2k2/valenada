//! How long the dock runs when it empties the robot's dustbin.

use valetudo_types::core::AutoEmptyDockAutoEmptyDuration;

super::selection_capability!(
    AutoEmptyDockAutoEmptyDurationControlCapability for AutoEmptyDockAutoEmptyDurationControl via "AutoEmptyDockAutoEmptyDurationControlCapabilityRouter",
    "duration": AutoEmptyDockAutoEmptyDuration => get_duration, set_duration,
    properties { "supportedDurations": [] }
);
