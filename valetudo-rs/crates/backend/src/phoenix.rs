//! Rebirth: replacing the running process with a fresh one of the same
//! program, keeping the map and the events (the original's `PhoenixManager`
//! and `PhoenixCycleData`).
//!
//! A rebirth happens after an update was applied and when the process uses
//! too much memory. Generation and history travel to the next process in an
//! environment variable, the map and the events in files in the temp
//! directory.

use crate::config::Configuration;
use crate::core::RobotCore;
use crate::events::{class, ValetudoEvent, ValetudoEventStore};
use crate::{log_error, log_info, log_warn, tools};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

pub const CYCLE_DATA_ENV: &str = "VALETUDO_PHOENIX_CYCLE_DATA";
pub const MAP_DUMP_FILENAME: &str = "valetudo_phnx_map.json";
pub const EVENTS_DUMP_FILENAME: &str = "valetudo_phnx_events.json";

pub mod rebirth_reasons {
    pub const MEMORY_USAGE: &str = "memory_usage";
    pub const UPDATED: &str = "updated";
}

const HISTORY_LIMIT: usize = 10;
/// Three rebirths within this many milliseconds count as a crash loop.
const CRASHLOOP_WINDOW_MS: i64 = 60 * 1000;
/// How often the memory watchdog looks at the process size.
const MEMORY_CHECK_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HistoryEntry {
    /// Milliseconds since the Unix epoch.
    pub timestamp: i64,
    pub reason: String,
    #[serde(rename = "metaData", default)]
    pub meta_data: Map<String, Json>,
}

/// How many rebirths led to this process, and why. The history is newest first.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct PhoenixCycleData {
    pub generation: u64,
    pub history: Vec<HistoryEntry>,
}

impl PhoenixCycleData {
    fn new(generation: u64, mut history: Vec<HistoryEntry>) -> Self {
        history.sort_by_key(|entry| std::cmp::Reverse(entry.timestamp));
        Self {
            generation,
            history,
        }
    }

    /// Reads what the previous process left in the environment variable. Its
    /// generation is one below ours. Anything unreadable starts from scratch.
    pub fn from_env_value(value: Option<&str>) -> Self {
        let Some(value) = value.filter(|v| !v.is_empty()) else {
            return Self::default();
        };
        let parsed = match serde_json::from_str::<Json>(value) {
            Ok(parsed @ Json::Object(_)) => parsed,
            Ok(_) => return Self::default(),
            Err(e) => {
                log_warn!("Failed to parse phoenix cycle data. {e}");
                return Self::default();
            }
        };
        let generation = parsed
            .get("generation")
            .and_then(Json::as_u64)
            .map_or(0, |g| g + 1);
        let history = match parsed.get("history") {
            None | Some(Json::Null) => Vec::new(),
            Some(history) => match serde_json::from_value(history.clone()) {
                Ok(history) => history,
                Err(e) => {
                    log_warn!("Failed to parse phoenix cycle data. {e}");
                    return Self::default();
                }
            },
        };
        Self::new(generation, history)
    }

    pub fn from_env() -> Self {
        Self::from_env_value(std::env::var(CYCLE_DATA_ENV).ok().as_deref())
    }

    /// Why this process was born, if it was reborn.
    pub fn reason(&self) -> Option<&str> {
        self.history.first().map(|h| h.reason.as_str())
    }

    pub fn meta_data(&self) -> Option<&Map<String, Json>> {
        self.history.first().map(|h| &h.meta_data)
    }

    /// The data to hand to the next process: the same generation (the next
    /// process adds one) with a new entry at the head of the history.
    pub fn prepare_next(&self, reason: &str, meta_data: Map<String, Json>, now_ms: i64) -> Self {
        let mut history = vec![HistoryEntry {
            timestamp: now_ms,
            reason: reason.to_string(),
            meta_data,
        }];
        history.extend(self.history.iter().cloned());
        history.truncate(HISTORY_LIMIT);
        Self::new(self.generation, history)
    }

    pub fn to_env(&self) -> String {
        // INFALLIBLE: numbers, strings and JSON maps always serialize.
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Whether the third most recent rebirth is younger than a minute.
    pub fn is_crashloop(&self, now_ms: i64) -> bool {
        self.history
            .get(2)
            .is_some_and(|h| h.timestamp >= now_ms - CRASHLOOP_WINDOW_MS)
    }
}

pub struct PhoenixManager {
    event_store: Arc<ValetudoEventStore>,
    core: Arc<RobotCore>,
    pub cycle_data: PhoenixCycleData,
    dump_dir: PathBuf,
    /// The cycle data for the next process, once a rebirth is under way.
    pending: Mutex<Option<String>>,
    requested: Notify,
}

impl PhoenixManager {
    pub fn new(event_store: Arc<ValetudoEventStore>, core: Arc<RobotCore>) -> Arc<Self> {
        Self::with(
            event_store,
            core,
            PhoenixCycleData::from_env(),
            std::env::temp_dir(),
        )
    }

    /// Like [`new`](Self::new), with explicit cycle data and dump directory.
    pub fn with(
        event_store: Arc<ValetudoEventStore>,
        core: Arc<RobotCore>,
        cycle_data: PhoenixCycleData,
        dump_dir: PathBuf,
    ) -> Arc<Self> {
        let manager = Arc::new(Self {
            event_store,
            core,
            cycle_data,
            dump_dir,
            pending: Mutex::new(None),
            requested: Notify::new(),
        });
        if manager.can_reincarnate() {
            if manager.cycle_data.generation > 0 {
                log_info!(
                    "Current generation: '{}'. Reason: '{}'",
                    manager.cycle_data.generation,
                    manager.cycle_data.reason().unwrap_or("null")
                );
            }
        } else {
            log_info!("Reincarnation is impossible");
        }
        manager.restore_state();
        manager.raise_rebirth_event();
        manager
    }

    /// Whether the process can replace itself. That takes `execve`, which the
    /// port has wherever it runs.
    pub fn can_reincarnate(&self) -> bool {
        cfg!(target_os = "linux")
    }

    fn restore_file<T>(path: &Path, what: &str, apply: impl FnOnce(Json) -> Result<T, String>) {
        if path.exists() {
            let parsed = std::fs::read_to_string(path)
                .map_err(|e| e.to_string())
                .and_then(|text| serde_json::from_str::<Json>(&text).map_err(|e| e.to_string()))
                .and_then(apply);
            match parsed {
                Ok(_) => log_info!("Successfully rehydrated {what} after reincarnation"),
                Err(e) => log_warn!("Failed to restore {what}. {e}"),
            }
        }
        let _ = std::fs::remove_file(path);
    }

    /// Loads the map and the events the previous process left behind.
    fn restore_state(&self) {
        if self.cycle_data.generation == 0 {
            return;
        }
        Self::restore_file(&self.dump_dir.join(MAP_DUMP_FILENAME), "map", |json| {
            let map = serde_json::from_value(json).map_err(|e| e.to_string())?;
            self.core.set_map(map);
            Ok(())
        });
        Self::restore_file(
            &self.dump_dir.join(EVENTS_DUMP_FILENAME),
            "events",
            |json| {
                self.event_store.rehydrate_events(&json);
                Ok::<(), String>(())
            },
        );
    }

    /// Tells the user why the process was reborn.
    fn raise_rebirth_event(&self) {
        let data = &self.cycle_data;
        if data.generation == 0 {
            return;
        }
        let meta = |key: &str| {
            data.meta_data()
                .and_then(|m| m.get(key))
                .filter(|v| !v.is_null())
                .cloned()
        };
        match data.reason() {
            Some(rebirth_reasons::MEMORY_USAGE) => {
                let mut event = ValetudoEvent::new(class::RUNTIME_ERROR)
                    .field("reason", "memory_usage".into())
                    .field("generation", data.generation.into());
                if let Some(description) = meta("description") {
                    event = event.field("description", description);
                }
                self.event_store.raise(event);
            }
            Some(rebirth_reasons::UPDATED) => self.event_store.raise(
                ValetudoEvent::new(class::VALETUDO_UPDATED)
                    .field(
                        "previousVersion",
                        meta("previousVersion").unwrap_or_else(|| "Unknown".into()),
                    )
                    .field(
                        "newVersion",
                        meta("newVersion").unwrap_or_else(|| "Unknown".into()),
                    ),
            ),
            reason => log_error!(
                "Unable to raise rebirth event. Unknown reason '{}'",
                reason.unwrap_or("null")
            ),
        }
    }

    /// Starts a rebirth: saves the map and the events and asks the main loop
    /// to shut down and [`exec`](Self::exec). In a crash loop the process
    /// exits instead.
    pub fn do_rebirth(&self, reason: &str, meta_data: Map<String, Json>) {
        let now = tools::now_ms();
        if self.cycle_data.is_crashloop(now) {
            log_error!("Crashloop detected. Exiting...");
            std::process::exit(1);
        }
        let mut pending = self.pending.lock().unwrap();
        if pending.is_some() {
            return;
        }
        *pending = Some(
            self.cycle_data
                .prepare_next(reason, meta_data, now)
                .to_env(),
        );
        drop(pending);

        let dump = |name: &str, content: Result<String, serde_json::Error>| {
            content.map_err(|e| e.to_string()).and_then(|c| {
                std::fs::write(self.dump_dir.join(name), c).map_err(|e| e.to_string())
            })
        };
        let result =
            dump(MAP_DUMP_FILENAME, serde_json::to_string(&*self.core.map())).and_then(|()| {
                dump(
                    EVENTS_DUMP_FILENAME,
                    serde_json::to_string(&self.event_store.get_all()),
                )
            });
        if let Err(e) = result {
            log_warn!("Failed to persist state for reincarnation. {e}");
        }
        log_info!("Operation Phoenix initiated");
        self.requested.notify_one();
    }

    /// Completes once a rebirth was started.
    pub async fn rebirth_requested(&self) {
        self.requested.notified().await;
    }

    /// The cycle data for the next process, if a rebirth is under way.
    pub fn pending_cycle_data(&self) -> Option<String> {
        self.pending.lock().unwrap().clone()
    }

    /// Replaces this process with a new one running the same program with the
    /// same arguments. Only returns if that failed.
    pub fn exec(&self) -> std::io::Error {
        use std::os::unix::process::CommandExt;
        let mut args = std::env::args_os();
        let Some(program) = args.next() else {
            return std::io::Error::other("the process has no program name");
        };
        let mut command = std::process::Command::new(program);
        command.args(args);
        if let Some(data) = self.pending_cycle_data() {
            command.env(CYCLE_DATA_ENV, data);
        }
        command.exec()
    }
}

/// Watches the size of the process. In embedded mode, once it holds more
/// than a third of the system's memory, the process is reborn to protect the
/// robot's own software.
pub fn spawn_memory_watchdog(
    config: Arc<Configuration>,
    phoenix: Arc<PhoenixManager>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let limit = tools::total_memory() / 3;
        let mut tick = tokio::time::interval(MEMORY_CHECK_INTERVAL);
        loop {
            tick.tick().await;
            let rss = tools::resident_memory();
            if limit == 0 || rss <= limit || config.get("embedded") != Json::Bool(true) {
                continue;
            }
            let mib = |bytes: u64| format!("{:.2}", bytes as f64 / 1024.0 / 1024.0);
            log_error!(
                "Valetudo is currently taking up {} MiB, which is more than 1/3 of available system memory. To ensure safe robot operation, it will now shutdown.",
                mib(rss)
            );
            if phoenix.can_reincarnate() {
                let mut meta = Map::new();
                meta.insert(
                    "description".into(),
                    format!(
                        "RSS {} MiB exceeding the safe limit of {} MiB.",
                        mib(rss),
                        mib(limit)
                    )
                    .into(),
                );
                phoenix.do_rebirth(rebirth_reasons::MEMORY_USAGE, meta);
            } else {
                std::process::exit(1);
            }
            return;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ModelDetails;
    use serde_json::json;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("valetudo-rs-phoenix-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn manager(dir: &Path, data: PhoenixCycleData) -> Arc<PhoenixManager> {
        let events = Arc::new(ValetudoEventStore::new());
        let config = Arc::new(Configuration::load(dir.join("config.json")));
        let core = RobotCore::new(config, events.clone(), &ModelDetails::default());
        PhoenixManager::with(events, core, data, dir.to_path_buf())
    }

    /// Runs this very test in a child process, which asks for a rebirth and
    /// `exec`s itself. Its second life finds the cycle data in its
    /// environment and reports the generation.
    #[test]
    fn exec_replaces_the_process_and_hands_over_cycle_data() {
        const ROLE: &str = "VALETUDO_TEST_PHOENIX_ROLE";
        const DIR: &str = "VALETUDO_TEST_PHOENIX_DIR";
        if std::env::var(ROLE).as_deref() == Ok("child") {
            let data = PhoenixCycleData::from_env();
            if data.generation == 0 {
                let dir = PathBuf::from(std::env::var(DIR).unwrap());
                let first_life = manager(&dir, data);
                first_life.do_rebirth(rebirth_reasons::UPDATED, Map::new());
                panic!("exec failed: {}", first_life.exec());
            }
            println!(
                "reborn: generation {} ({:?})",
                data.generation,
                data.reason()
            );
            return;
        }
        let dir = temp_dir("exec");
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "phoenix::tests::exec_replaces_the_process_and_hands_over_cycle_data",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(ROLE, "child")
            .env(DIR, &dir)
            .env_remove(CYCLE_DATA_ENV)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{stdout}");
        assert!(
            stdout.contains("reborn: generation 1 (Some(\"updated\"))"),
            "{stdout}"
        );
    }

    #[test]
    fn cycle_data_round_trips_through_the_environment() {
        let first = PhoenixCycleData::from_env_value(None);
        assert_eq!((first.generation, first.reason()), (0, None));

        let mut meta = Map::new();
        meta.insert("newVersion".into(), json!("2026.11.0"));
        let env = first
            .prepare_next(rebirth_reasons::UPDATED, meta, 1000)
            .to_env();
        assert_eq!(
            env,
            r#"{"generation":0,"history":[{"timestamp":1000,"reason":"updated","metaData":{"newVersion":"2026.11.0"}}]}"#
        );
        let second = PhoenixCycleData::from_env_value(Some(&env));
        assert_eq!(second.generation, 1);
        assert_eq!(second.reason(), Some("updated"));
        assert_eq!(
            second.meta_data().unwrap()["newVersion"],
            json!("2026.11.0")
        );
    }

    #[test]
    fn broken_cycle_data_starts_from_scratch() {
        for broken in ["{nope", "[]", r#"{"generation":3,"history":{}}"#, ""] {
            assert_eq!(
                PhoenixCycleData::from_env_value(Some(broken)),
                PhoenixCycleData::default(),
                "{broken}"
            );
        }
        // A missing generation counts as none, a missing history as empty.
        let partial = PhoenixCycleData::from_env_value(Some(r#"{"history":null}"#));
        assert_eq!(partial, PhoenixCycleData::default());
        let no_history = PhoenixCycleData::from_env_value(Some(r#"{"generation":4}"#));
        assert_eq!((no_history.generation, no_history.history.len()), (5, 0));
    }

    #[test]
    fn history_is_newest_first_and_capped() {
        let mut data = PhoenixCycleData::default();
        for i in 0..12 {
            data = data.prepare_next("memory_usage", Map::new(), i);
        }
        assert_eq!(data.history.len(), 10);
        assert_eq!(data.history[0].timestamp, 11);
        assert_eq!(data.history[9].timestamp, 2);
    }

    #[test]
    fn three_recent_rebirths_are_a_crashloop() {
        let entry = |timestamp| HistoryEntry {
            timestamp,
            reason: "memory_usage".into(),
            meta_data: Map::new(),
        };
        let now = 1_000_000;
        let recent =
            PhoenixCycleData::new(3, vec![entry(now - 10), entry(now - 20), entry(now - 30)]);
        assert!(recent.is_crashloop(now));
        let old = PhoenixCycleData::new(
            3,
            vec![entry(now - 10), entry(now - 20), entry(now - 70_000)],
        );
        assert!(!old.is_crashloop(now));
        let few = PhoenixCycleData::new(2, vec![entry(now - 10), entry(now - 20)]);
        assert!(!few.is_crashloop(now));
    }

    #[test]
    fn state_survives_a_rebirth() {
        let dir = temp_dir("state");
        let before = manager(&dir, PhoenixCycleData::default());
        before
            .event_store
            .raise(ValetudoEvent::with_id(class::DUST_BIN_FULL, "bin"));
        let nonce = before.core.map().nonce().map(str::to_string);
        let mut meta = Map::new();
        meta.insert("previousVersion".into(), json!("1"));
        meta.insert("newVersion".into(), json!("2"));
        before.do_rebirth(rebirth_reasons::UPDATED, meta);
        let env = before.pending_cycle_data().unwrap();
        assert!(dir.join(MAP_DUMP_FILENAME).exists());

        let after = manager(&dir, PhoenixCycleData::from_env_value(Some(&env)));
        assert_eq!(after.cycle_data.generation, 1);
        assert_eq!(after.core.map().nonce().map(str::to_string), nonce);
        let events = after.event_store.get_all();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].class, class::VALETUDO_UPDATED);
        assert_eq!(events[0].fields["previousVersion"], json!("1"));
        assert_eq!(events[0].fields["newVersion"], json!("2"));
        assert_eq!(events[1].id, "bin");
        // The dumps are used once.
        assert!(!dir.join(MAP_DUMP_FILENAME).exists());
        assert!(!dir.join(EVENTS_DUMP_FILENAME).exists());
    }

    #[test]
    fn memory_rebirth_raises_a_runtime_error_event() {
        let dir = temp_dir("memory");
        let mut meta = Map::new();
        meta.insert("description".into(), json!("RSS too high"));
        let data = PhoenixCycleData::default().prepare_next(rebirth_reasons::MEMORY_USAGE, meta, 5);
        let reborn = manager(&dir, PhoenixCycleData::from_env_value(Some(&data.to_env())));
        let events = reborn.event_store.get_all();
        assert_eq!(events[0].class, class::RUNTIME_ERROR);
        assert_eq!(
            serde_json::to_value(&events[0].fields).unwrap(),
            json!({"reason": "memory_usage", "generation": 1, "description": "RSS too high"})
        );
    }
}
