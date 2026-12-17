//! The valetudo-rs web UI.
//!
//! Modules that hold plain logic (decoding, geometry, formatting, state
//! derivation) build on every target and are unit-tested on the host with
//! `cargo test`. Everything that touches the browser is compiled for
//! `wasm32` only (`#[cfg(target_arch = "wasm32")]`).

pub mod api;
pub mod home;
pub mod i18n;
pub mod icons;
pub mod map;
pub mod options;
pub mod provisioning;
pub mod robot;
pub mod router;
pub mod util;
pub mod valetudo;

#[cfg(target_arch = "wasm32")]
pub mod app;
#[cfg(target_arch = "wasm32")]
pub mod components;
