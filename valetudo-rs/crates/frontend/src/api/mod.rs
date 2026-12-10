//! Backend API: types, REST client, SSE subscriptions and the reactive store.
//!
//! `types` and `error` are plain Rust and tested on the host; the rest needs
//! a browser.

pub mod error;
pub mod types;

#[cfg(target_arch = "wasm32")]
pub mod client;
#[cfg(target_arch = "wasm32")]
pub mod http;
#[cfg(target_arch = "wasm32")]
pub mod sse;
#[cfg(target_arch = "wasm32")]
pub mod store;

pub use error::ApiError;
