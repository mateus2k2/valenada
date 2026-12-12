//! The settings pages: connectivity, robot options with its sub pages, and
//! Valetudo options. Their plain logic is in `super::settings_logic`.

mod analytics;
mod audio_files;
mod common;
mod connectivity;
mod debug_sensors;
mod mqtt;
mod quirks;
mod robot_options;
mod system_options;
mod valetudo_options;

use leptos::prelude::*;

/// The page for a settings route, or `None` for other routes.
pub fn page(route: &'static str) -> Option<AnyView> {
    Some(match route {
        "/options/connectivity" => view! { <connectivity::ConnectivityOptions/> }.into_any(),
        "/options/connectivity/auth" => view! { <connectivity::AuthSettingsPage/> }.into_any(),
        "/options/connectivity/mqtt" => view! { <mqtt::MQTTConnectivityPage/> }.into_any(),
        "/options/connectivity/networkadvertisement" => {
            view! { <connectivity::NetworkAdvertisementSettingsPage/> }.into_any()
        }
        "/options/connectivity/ntp" => view! { <connectivity::NTPConnectivityPage/> }.into_any(),
        "/options/connectivity/wifi" => view! { <connectivity::WifiConnectivityPage/> }.into_any(),
        "/options/robot" => view! { <robot_options::RobotOptions/> }.into_any(),
        "/options/robot/system" => view! { <system_options::SystemRobotOptions/> }.into_any(),
        "/options/robot/quirks" => view! { <quirks::Quirks/> }.into_any(),
        "/options/robot/audio_files" => view! { <audio_files::AudioFiles/> }.into_any(),
        "/options/robot/debug_sensors" => view! { <debug_sensors::DebugSensors/> }.into_any(),
        "/options/valetudo" => view! { <valetudo_options::ValetudoOptions/> }.into_any(),
        "/options/valetudo/analytics" => view! { <analytics::AnalyticsPage/> }.into_any(),
        _ => return None,
    })
}
