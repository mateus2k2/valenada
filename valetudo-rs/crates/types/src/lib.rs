//! Data model shared by the backend and the (wasm) frontend.
//!
//! The JSON shapes (including key order) follow the Valetudo HTTP API so that
//! existing clients keep working.

pub mod core;
pub mod map;
pub mod services;
pub mod state;
pub mod timers;

pub use serde_json::{Map as JsonMap, Value as Json};

/// `metaData` as found on every serializable entity.
pub type MetaData = JsonMap<String, Json>;
