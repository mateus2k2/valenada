//! A robot-provided timer store.
//!
//! Some robots run their own on-device scheduler that fires cleans from the
//! real-time clock, independent of Valetudo (and of any cloud) — e.g. the
//! Xiaomi S20+'s `order_config`. When a robot exposes one of these, Valetudo's
//! timer HTTP API reads and writes it instead of the config-backed store, so
//! the Valetudo UI manages the schedules that the robot actually fires. The
//! built-in once-a-minute scheduler then sees no configured timers and fires
//! nothing, so a clean never runs twice.
//!
//! Timers are exchanged in Valetudo's stored timer shape: an object with
//! `id`, `enabled`, `dow` (0 = Sunday … 6 = Saturday), `hour`, `minute` (all
//! UTC), `action` and `pre_actions`.

use serde_json::{Map, Value as Json};

#[async_trait::async_trait]
pub trait NativeTimerBackend: Send + Sync {
    /// Every stored timer, keyed by id, newest-relevant order preserved.
    async fn list(&self) -> Result<Map<String, Json>, String>;
    /// Creates or replaces the timer (already built into the stored shape).
    async fn upsert(&self, timer: &Json) -> Result<(), String>;
    /// Removes the timer with this id. Removing an absent id is not an error.
    async fn delete(&self, id: &str) -> Result<(), String>;
}
