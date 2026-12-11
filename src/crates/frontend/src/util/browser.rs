//! Small wrappers around browser APIs.

use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{EventTarget, Storage};

fn storage() -> Option<Storage> {
    web_sys::window()?.local_storage().ok()?
}

/// Reads a value the way the original's `useLocalStorage` stores it (as JSON).
pub fn local_storage_get_json(key: &str) -> Option<String> {
    let raw = storage()?.get_item(key).ok()??;
    serde_json::from_str::<String>(&raw).ok()
}

pub fn local_storage_set_json(key: &str, value: &str) {
    if let (Some(storage), Ok(json)) = (storage(), serde_json::to_string(value)) {
        let _ = storage.set_item(key, &json);
    }
}

/// Reads a value stored as a plain string.
pub fn local_storage_get(key: &str) -> Option<String> {
    storage()?.get_item(key).ok()?
}

pub fn local_storage_set(key: &str, value: &str) {
    if let Some(storage) = storage() {
        let _ = storage.set_item(key, value);
    }
}

pub fn prefers_dark_mode() -> bool {
    web_sys::window()
        .and_then(|w| w.match_media("(prefers-color-scheme: dark)").ok().flatten())
        .is_some_and(|m| m.matches())
}

pub fn device_pixel_ratio() -> f64 {
    web_sys::window().map_or(1.0, |w| w.device_pixel_ratio())
}

/// Milliseconds since the epoch.
pub fn now_ms() -> f64 {
    js_sys::Date::now()
}

/// Milliseconds since the epoch for an ISO timestamp; `None` if unparsable.
pub fn parse_timestamp(timestamp: &str) -> Option<f64> {
    let ms = js_sys::Date::parse(timestamp);
    ms.is_finite().then_some(ms)
}

/// Local date and time as "2024-01-31 09:05:00".
pub fn format_local(timestamp_ms: f64) -> String {
    let d = js_sys::Date::new(&JsValue::from_f64(timestamp_ms));
    crate::util::format::format_8601ish(
        d.get_full_year() as i32,
        d.get_month() + 1,
        d.get_date(),
        d.get_hours(),
        d.get_minutes(),
        d.get_seconds(),
    )
}

/// "5 minutes ago" for recent timestamps, the local date for older ones.
pub fn format_relative(timestamp: &str) -> String {
    match parse_timestamp(timestamp) {
        Some(ms) => {
            crate::util::format::relative_time(ms, now_ms()).unwrap_or_else(|| format_local(ms))
        }
        None => timestamp.to_owned(),
    }
}

/// An event listener that is removed again when this value is dropped.
/// Unlike `on:` attributes these are never delegated and never passive, so
/// `prevent_default` works for wheel and touch events.
pub struct Listener {
    target: EventTarget,
    event: &'static str,
    callback: Closure<dyn FnMut(web_sys::Event)>,
}

impl Listener {
    pub fn new(
        target: &EventTarget,
        event: &'static str,
        handler: impl FnMut(web_sys::Event) + 'static,
    ) -> Self {
        let callback = Closure::<dyn FnMut(web_sys::Event)>::new(handler);
        let options = web_sys::AddEventListenerOptions::new();
        options.set_passive(false);
        let _ = target.add_event_listener_with_callback_and_add_event_listener_options(
            event,
            callback.as_ref().unchecked_ref(),
            &options,
        );
        Self {
            target: target.clone(),
            event,
            callback,
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.target.remove_event_listener_with_callback(
            self.event,
            self.callback.as_ref().unchecked_ref(),
        );
    }
}
