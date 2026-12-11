//! Pages below `/robot` (the original's `robot/`).
//!
//! The `*_logic` modules are plain Rust and tested on the host; the page
//! components next to them only exist in the browser build.

pub mod camera_logic;
pub mod consumables_logic;
pub mod manual_control_logic;
pub mod statistics_logic;

#[cfg(target_arch = "wasm32")]
pub mod camera;
#[cfg(target_arch = "wasm32")]
mod consumables;
#[cfg(target_arch = "wasm32")]
mod manual_control;
#[cfg(target_arch = "wasm32")]
mod total_statistics;

#[cfg(target_arch = "wasm32")]
pub use pages::page;

#[cfg(target_arch = "wasm32")]
mod pages {
    use super::camera::Camera;
    use super::consumables::Consumables;
    use super::manual_control::ManualControl;
    use super::total_statistics::TotalStatistics;
    use leptos::prelude::*;

    /// The page for a `/robot/...` route, or `None` for routes of other areas.
    pub fn page(route: &'static str) -> Option<AnyView> {
        Some(match route {
            "/robot/consumables" => view! { <Consumables/> }.into_any(),
            "/robot/manual_control" => view! { <ManualControl/> }.into_any(),
            "/robot/total_statistics" => view! { <TotalStatistics/> }.into_any(),
            "/robot/camera" => view! { <Camera/> }.into_any(),
            _ => return None,
        })
    }
}
