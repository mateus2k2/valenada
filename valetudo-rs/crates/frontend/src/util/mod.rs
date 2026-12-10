//! Small helpers shared across pages.

pub mod event_text;
pub mod format;
pub mod markdown;
pub mod ratio_bar;
pub mod splash_hints;

#[cfg(target_arch = "wasm32")]
pub mod browser;
