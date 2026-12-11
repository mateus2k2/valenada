//! Process-wide logger: console, optional log file, and a broadcast of every
//! line for the log SSE endpoint.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::sync::{Mutex, OnceLock};
use tokio::sync::broadcast;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Trace = -2,
    Debug = -1,
    Info = 0,
    Warn = 1,
    Error = 2,
}

impl Level {
    pub const NAMES: [&'static str; 5] = ["trace", "debug", "info", "warn", "error"];
    pub fn name(self) -> &'static str {
        match self {
            Level::Trace => "trace",
            Level::Debug => "debug",
            Level::Info => "info",
            Level::Warn => "warn",
            Level::Error => "error",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "trace" => Level::Trace,
            "debug" => Level::Debug,
            "info" => Level::Info,
            "warn" => Level::Warn,
            "error" => Level::Error,
            _ => return None,
        })
    }
}

const LOG_FILE_MAX_SIZE: u64 = 4 * 1024 * 1024;
pub const DEFAULT_LOGFILE_PATH: &str = "/dev/null";

struct Inner {
    level: Level,
    path: String,
    file: Option<File>,
    line_counter: u32,
}

pub struct Logger {
    inner: Mutex<Inner>,
    lines: broadcast::Sender<String>,
}

fn logger() -> &'static Logger {
    static LOGGER: OnceLock<Logger> = OnceLock::new();
    LOGGER.get_or_init(|| Logger {
        inner: Mutex::new(Inner {
            level: Level::Info,
            path: DEFAULT_LOGFILE_PATH.to_string(),
            file: None,
            line_counter: 1,
        }),
        lines: broadcast::channel(64).0,
    })
}

fn open(path: &str) -> Option<File> {
    OpenOptions::new().append(true).create(true).open(path).ok()
}

/// The current time as JavaScript's `Date.toISOString()` prints it.
pub fn iso_now() -> String {
    iso(time::OffsetDateTime::now_utc())
}

pub fn iso(t: time::OffsetDateTime) -> String {
    let t = t.to_offset(time::UtcOffset::UTC);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        t.year(),
        u8::from(t.month()),
        t.day(),
        t.hour(),
        t.minute(),
        t.second(),
        t.millisecond()
    )
}

pub fn level() -> Level {
    logger().inner.lock().unwrap().level
}

pub fn set_level(name: &str) -> Result<(), String> {
    match Level::parse(name) {
        Some(l) => {
            logger().inner.lock().unwrap().level = l;
            Ok(())
        }
        None => Err(format!(
            "Invalid log level '{name}', valid are '{}'",
            Level::NAMES.join("','")
        )),
    }
}

pub fn log_file_path() -> String {
    logger().inner.lock().unwrap().path.clone()
}

pub fn set_log_file_path(path: &str) {
    {
        let mut inner = logger().inner.lock().unwrap();
        if inner.path == path {
            return;
        }
        inner.path = path.to_string();
        inner.file = if path == "/proc/self/fd/1" || path == DEFAULT_LOGFILE_PATH {
            None
        } else {
            open(path)
        };
    }
    log(Level::Info, format!("Set Logfile to {path}"));
}

/// Subscribes to every emitted log line.
pub fn subscribe() -> broadcast::Receiver<String> {
    logger().lines.subscribe()
}

pub fn log(level: Level, message: String) {
    let l = logger();
    let line = {
        let mut inner = l.inner.lock().unwrap();
        if inner.level > level {
            return;
        }
        let line = format!(
            "[{}] [{}] {}",
            iso_now(),
            level.name().to_uppercase(),
            message
        );
        if level >= Level::Warn {
            eprintln!("{line}");
        } else {
            println!("{line}");
        }
        let mut cleared = None;
        if inner.file.is_some() {
            inner.line_counter = (inner.line_counter + 1) % 100;
            if inner.line_counter == 0 {
                let size = std::fs::metadata(&inner.path).map(|m| m.len()).unwrap_or(0);
                if size > LOG_FILE_MAX_SIZE {
                    let _ = std::fs::write(&inner.path, "");
                    inner.file = open(&inner.path);
                    cleared = Some(size);
                }
            }
            if let Some(f) = inner.file.as_mut() {
                let _ = writeln!(f, "{line}");
            }
        }
        if let Some(size) = cleared {
            let path = inner.path.clone();
            drop(inner);
            log(
                Level::Warn,
                format!("Logfile {path} was cleared after reaching a size of {size} bytes."),
            );
        }
        line
    };
    let _ = l.lines.send(line);
}

#[macro_export]
macro_rules! log_trace { ($($a:tt)*) => { $crate::logger::log($crate::logger::Level::Trace, format!($($a)*)) } }
#[macro_export]
macro_rules! log_debug { ($($a:tt)*) => { $crate::logger::log($crate::logger::Level::Debug, format!($($a)*)) } }
#[macro_export]
macro_rules! log_info { ($($a:tt)*) => { $crate::logger::log($crate::logger::Level::Info, format!($($a)*)) } }
#[macro_export]
macro_rules! log_warn { ($($a:tt)*) => { $crate::logger::log($crate::logger::Level::Warn, format!($($a)*)) } }
#[macro_export]
macro_rules! log_error { ($($a:tt)*) => { $crate::logger::log($crate::logger::Level::Error, format!($($a)*)) } }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_matches_javascript() {
        let t = time::macros::datetime!(2026-01-02 03:04:05.006 UTC);
        assert_eq!(iso(t), "2026-01-02T03:04:05.006Z");
    }

    #[test]
    fn rejects_unknown_level() {
        assert!(set_level("loud").is_err());
        assert_eq!(Level::parse("warn"), Some(Level::Warn));
    }
}
