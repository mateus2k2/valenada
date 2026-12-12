//! Pages below `/options` (the original's `options/`, plus the robot
//! options in `robot/RobotOptions.tsx` and the map editors in `map/`).
//!
//! To port a page: write its component in a file of this directory and
//! return it from [`page`] for its route instead of the placeholder.

//!
//! `*_logic` modules are plain Rust and tested on the host; everything else
//! here only exists in the browser build.

pub mod settings_logic;

#[cfg(target_arch = "wasm32")]
mod settings;

#[cfg(target_arch = "wasm32")]
mod map_management;

#[cfg(target_arch = "wasm32")]
use crate::components::NotPorted;
#[cfg(target_arch = "wasm32")]
use leptos::prelude::*;

/// The page for an `/options/...` route, or `None` for routes of other areas.
#[cfg(target_arch = "wasm32")]
pub fn page(route: &'static str) -> Option<AnyView> {
    // Connectivity, robot, system, quirks and Valetudo options.
    if let Some(view) = settings::page(route) {
        return Some(view);
    }
    // The map pages.
    if let Some(view) = map_management::map_page(route) {
        return Some(view);
    }
    let (title, source) = match route {
        "/options/map_management" => ("Map Options", "options/MapManagement.tsx"),
        "/options/map_management/segments" => {
            ("Segment Management", "map/EditMapPage.tsx (mode segments)")
        }
        "/options/map_management/virtual_restrictions" => (
            "Virtual Restriction Management",
            "map/EditMapPage.tsx (mode virtual_restrictions)",
        ),
        "/options/map_management/annotations" => {
            ("Map Annotations", "map/EditMapPage.tsx (mode annotations)")
        }
        "/options/map_management/saved_maps" => ("Saved Maps", "options/SavedMapsPage.tsx"),
        "/options/map_management/robot_coverage" => {
            ("Robot Coverage Map", "map/RobotCoverageMapPage.tsx")
        }
        "/options/map_management/spectator" => ("Spectator Map", "map/SpectatorMapPage.tsx"),
        "/options/connectivity" => (
            "Connectivity Options",
            "options/connectivity/ConnectivityOptions.tsx",
        ),
        "/options/connectivity/auth" => {
            ("Auth Settings", "options/connectivity/AuthSettingsPage.tsx")
        }
        "/options/connectivity/mqtt" => (
            "MQTT Connectivity",
            "options/connectivity/MQTTConnectivityPage.tsx",
        ),
        "/options/connectivity/networkadvertisement" => (
            "Network Advertisement",
            "options/connectivity/NetworkAdvertisementSettingsPage.tsx",
        ),
        "/options/connectivity/ntp" => (
            "NTP Connectivity",
            "options/connectivity/NTPConnectivityPage.tsx",
        ),
        "/options/connectivity/wifi" => (
            "Wi-Fi Connectivity",
            "options/connectivity/WifiConnectivityPage.tsx",
        ),
        "/options/robot" => ("Robot Options", "robot/RobotOptions.tsx"),
        "/options/robot/system" => (
            "System Options",
            "robot/capabilities/SystemRobotOptions.tsx",
        ),
        "/options/robot/quirks" => ("Quirks", "robot/capabilities/Quirks.tsx"),
        "/options/valetudo" => ("Valenada Options", "options/ValetudoOptions.tsx"),
        "/options/valetudo/analytics" => ("Analytics", "valetudo/Analytics.tsx"),
        _ => return None,
    };
    Some(view! { <NotPorted title=title route=route source=source/> }.into_any())
}
