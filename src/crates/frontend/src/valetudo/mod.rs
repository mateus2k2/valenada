//! Pages below `/valetudo` (the original's `valetudo/`).
//!
//! The `*_logic` modules, `texts` and `eliza` are plain Rust and tested on
//! the host; the page components need a browser.

pub mod eliza;
pub mod log_logic;
pub mod system_logic;
pub mod texts;
pub mod timer_logic;
pub mod updater_logic;

#[cfg(target_arch = "wasm32")]
mod about;
#[cfg(target_arch = "wasm32")]
mod ai;
#[cfg(target_arch = "wasm32")]
mod debug_sensors;
#[cfg(target_arch = "wasm32")]
mod help;
#[cfg(target_arch = "wasm32")]
mod log;
#[cfg(target_arch = "wasm32")]
mod system_information;
#[cfg(target_arch = "wasm32")]
mod timer_edit_dialog;
#[cfg(target_arch = "wasm32")]
mod timers;
#[cfg(target_arch = "wasm32")]
mod updater;

#[cfg(target_arch = "wasm32")]
pub use pages::page;

#[cfg(target_arch = "wasm32")]
mod pages {
    use super::{about, ai, debug_sensors, help, log, system_information, timers, updater};
    use leptos::prelude::*;

    /// The page for a `/valetudo/...` route, or `None` for routes of other areas.
    pub fn page(route: &'static str) -> Option<AnyView> {
        Some(match route {
            "/valetudo/debug_sensors" => view! { <debug_sensors::DebugSensors/> }.into_any(),
            "/valetudo/timers" => view! { <timers::Timers/> }.into_any(),
            "/valetudo/log" => view! { <log::Log/> }.into_any(),
            "/valetudo/updater" => view! { <updater::Updater/> }.into_any(),
            "/valetudo/system_information" => {
                view! { <system_information::SystemInformation/> }.into_any()
            }
            "/valetudo/ai" => view! { <ai::ValetudoAi/> }.into_any(),
            "/valetudo/help" => view! { <help::Help/> }.into_any(),
            "/valetudo/about" => view! { <about::About/> }.into_any(),
            _ => return None,
        })
    }
}

/// Changes a setting; a failure is reported the way the original's
/// `useOnSettingsChangeError` words it.
#[cfg(target_arch = "wasm32")]
fn run_setting<T: 'static>(
    store: crate::api::store::Store,
    pending: leptos::prelude::RwSignal<bool>,
    setting: &'static str,
    command: impl std::future::Future<Output = Result<T, crate::api::ApiError>> + 'static,
    on_success: impl FnOnce(T) + 'static,
) {
    use leptos::prelude::*;
    pending.set(true);
    leptos::task::spawn_local(async move {
        let result = command.await;
        pending.try_set(false);
        match result {
            Ok(value) => on_success(value),
            Err(e) => store.toast(
                format!("An error occurred while updating {setting} settings: {e}"),
                true,
            ),
        }
    });
}
