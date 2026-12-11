//! The pattern the robot cleans in.

use valetudo_types::core::CleanRoute;

super::selection_capability!(
    CleanRouteControlCapability for CleanRouteControl via "CleanRouteControlCapabilityRouter",
    "route": CleanRoute => get_route, set_route,
    properties { "supportedRoutes": [], "mopOnly": [], "oneTime": [] }
);
