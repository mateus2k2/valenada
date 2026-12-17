//! Runs the configured timers: once a minute, every enabled timer whose
//! weekday, hour and minute (UTC) match is executed.

pub mod actions;

use crate::config::Configuration;
use crate::core::ValetudoRobot;
use crate::ntp::NtpClient;
use crate::{log_debug, log_error, log_info, log_warn, tools};
use actions::{TimerAction, TimerPreAction};
use serde_json::Value as Json;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::task::JoinHandle;

const MS_PER_MIN: i64 = 60 * 1000;
/// How long the firmware gets to report the changes pre-actions made.
const PRE_ACTION_SETTLE_TIME: Duration = Duration::from_secs(5);

/// A minute of a week in UTC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckTime {
    /// Day of the week, 0 being Sunday.
    pub dow: i64,
    pub hour: i64,
    pub minute: i64,
}

impl CheckTime {
    pub fn from_unix_ms(ms: i64) -> Self {
        let minutes = ms.div_euclid(MS_PER_MIN);
        let days = minutes.div_euclid(24 * 60);
        Self {
            // 1970-01-01 was a Thursday.
            dow: (days + 4).rem_euclid(7),
            hour: minutes.div_euclid(60).rem_euclid(24),
            minute: minutes.rem_euclid(60),
        }
    }
}

/// Whether the clock can be trusted enough to run timers. An embedded
/// instance needs a successful NTP sync or a clock that is at least past the
/// build date; elsewhere the clock only has to be past the build date.
pub fn should_evaluate_timers(
    embedded: bool,
    ntp_synced: bool,
    build_timestamp_ms: i64,
    now_ms: i64,
) -> bool {
    // An unknown build date is 0, which still counts as having one.
    let has_build_timestamp = build_timestamp_ms > -1;
    let time_is_plausible = build_timestamp_ms < now_ms;
    if embedded {
        ntp_synced || (has_build_timestamp && time_is_plausible)
    } else if has_build_timestamp {
        time_is_plausible
    } else {
        true
    }
}

/// Minute-of-day (0..1440) in the robot's local timezone for a UTC unix-ms,
/// used to compare "now" against the local-time Do Not Disturb window.
fn local_minutes_of_day(now_ms: i64) -> i64 {
    (now_ms.div_euclid(MS_PER_MIN) + utc_offset_minutes()).rem_euclid(24 * 60)
}

/// The system's UTC offset in minutes, via `date +%z` (e.g. `-0300` -> -180).
fn utc_offset_minutes() -> i64 {
    let s = std::process::Command::new("date")
        .arg("+%z")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .unwrap_or_default();
    let s = s.trim();
    if s.len() >= 5 && (s.starts_with('+') || s.starts_with('-')) {
        let sign = if s.starts_with('-') { -1 } else { 1 };
        if let (Ok(h), Ok(m)) = (s[1..3].parse::<i64>(), s[3..5].parse::<i64>()) {
            return sign * (h * 60 + m);
        }
    }
    0
}

/// The minutes to check at `now_ms`, given where the previous evaluation
/// left off, and where the next one starts. Normally that is the one minute
/// that just passed; after a late wake-up it is every minute missed. Without
/// a usable starting point (first run, or the clock jumped by more than an
/// hour or backwards) only the last minute is checked.
pub fn due_check_times(next_scheduled: Option<i64>, now_ms: i64) -> (Vec<i64>, i64) {
    let mut next = match next_scheduled {
        Some(next) if next <= now_ms && next >= now_ms - 60 * MS_PER_MIN => next,
        _ => now_ms - MS_PER_MIN,
    };
    let mut due = Vec::new();
    while next < now_ms {
        due.push(next);
        next += MS_PER_MIN;
    }
    (due, next)
}

/// Whether a stored timer is enabled and set for `time`.
pub fn timer_is_due(timer: &Json, time: CheckTime) -> bool {
    let is = |key: &str, value: i64| timer.get(key).and_then(Json::as_f64) == Some(value as f64);
    timer.get("enabled") == Some(&Json::Bool(true))
        && timer
            .get("dow")
            .and_then(Json::as_array)
            .is_some_and(|dow| dow.iter().any(|d| d.as_f64() == Some(time.dow as f64)))
        && is("hour", time.hour)
        && is("minute", time.minute)
}

fn timer_id(timer: &Json) -> &str {
    timer
        .get("id")
        .and_then(Json::as_str)
        .unwrap_or("undefined")
}

pub struct Scheduler {
    config: Arc<Configuration>,
    robot: Arc<dyn ValetudoRobot>,
    ntp_client: Arc<NtpClient>,
    next_scheduled_check_time: Mutex<Option<i64>>,
    task: Mutex<Option<JoinHandle<()>>>,
}

impl Scheduler {
    /// Creates the scheduler and starts its once-a-minute evaluation. The
    /// first one happens after a minute, when the robot is likely connected.
    pub fn new(
        config: Arc<Configuration>,
        robot: Arc<dyn ValetudoRobot>,
        ntp_client: Arc<NtpClient>,
    ) -> Arc<Self> {
        let scheduler = Arc::new(Self {
            config,
            robot,
            ntp_client,
            next_scheduled_check_time: Mutex::new(None),
            task: Mutex::new(None),
        });
        let weak = Arc::downgrade(&scheduler);
        let task = tokio::spawn(async move {
            let period = Duration::from_millis(MS_PER_MIN as u64);
            let mut tick = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
            loop {
                tick.tick().await;
                match weak.upgrade() {
                    Some(scheduler) => scheduler.evaluate_timers(tools::now_ms()),
                    None => break,
                }
            }
        });
        *scheduler.task.lock().unwrap() = Some(task);
        scheduler
    }

    /// Starts every timer that became due since the last evaluation.
    pub fn evaluate_timers(self: &Arc<Self>, now_ms: i64) {
        let embedded = self.config.get("embedded") == Json::Bool(true);
        if !should_evaluate_timers(
            embedded,
            self.ntp_client.is_synced(),
            tools::build_timestamp_ms(),
            now_ms,
        ) {
            return;
        }
        let timers = self.config.get("timers");
        let due = {
            let mut next_check = self.next_scheduled_check_time.lock().unwrap();
            let (due, next) = due_check_times(*next_check, now_ms);
            *next_check = Some(next);
            due
        };
        for check in due {
            let time = CheckTime::from_unix_ms(check);
            for timer in timers.as_object().into_iter().flat_map(|t| t.values()) {
                if !timer_is_due(timer, time) {
                    continue;
                }
                log_info!("Executing timer {}", timer_id(timer));
                let (scheduler, timer) = (self.clone(), timer.clone());
                tokio::spawn(async move {
                    if let Err(e) = scheduler.execute_timer(&timer).await {
                        log_error!("Error while executing timer {} {e}", timer_id(&timer));
                    }
                });
            }
        }
    }

    /// Runs a timer now: its pre-actions, a pause for the robot to take them
    /// in, then its action. A timer with an unknown action or pre-action is
    /// skipped as a whole, with a warning.
    pub async fn execute_timer(&self, timer: &Json) -> Result<(), String> {
        let id = timer_id(timer);
        // Respect the robot's Do Not Disturb window: a timer that comes due
        // during quiet hours is skipped, so Valenada never starts a clean the
        // robot's own DND would have blocked.
        if self.in_dnd_window().await {
            log_info!("Skipping timer {id}: within the Do Not Disturb window");
            return Ok(());
        }
        let Some(action_definition) = timer.get("action").filter(|a| !a.is_null()) else {
            return Err("Cannot read properties of undefined (reading 'type')".into());
        };
        let Some(action) = TimerAction::from_definition(action_definition) else {
            log_warn!(
                "Error while executing timer {id} Couldn't find timer action for type: {}",
                action_definition
                    .get("type")
                    .and_then(Json::as_str)
                    .unwrap_or("undefined")
            );
            return Ok(());
        };

        // All pre-actions are resolved before any runs, so that a timer with a
        // broken one is not executed halfway.
        let mut pre_actions = Vec::new();
        for definition in timer
            .get("pre_actions")
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
        {
            match TimerPreAction::from_definition(definition)? {
                Some(pre_action) => pre_actions.push(pre_action),
                None => {
                    log_warn!(
                        "Error while executing timer {id} Couldn't find timer pre_action for type: {}",
                        definition
                            .get("type")
                            .and_then(Json::as_str)
                            .unwrap_or("undefined")
                    );
                    return Ok(());
                }
            }
        }

        let core = self.robot.core();
        for pre_action in &pre_actions {
            pre_action.run(core).await?;
        }
        if !pre_actions.is_empty() {
            tokio::time::sleep(PRE_ACTION_SETTLE_TIME).await;
        }
        action.run(core).await
    }

    /// True if the robot has Do Not Disturb enabled and the current local time
    /// is inside its quiet-hours window (so a scheduled timer should not fire).
    /// Robots without the capability, or that error, are treated as not-in-DND.
    async fn in_dnd_window(&self) -> bool {
        use crate::core::capabilities::do_not_disturb::DoNotDisturbCapability;
        use crate::core::capabilities::CapabilityType;
        let Some(dnd) = self
            .robot
            .core()
            .capability::<dyn DoNotDisturbCapability>(CapabilityType::DoNotDisturb)
        else {
            return false;
        };
        let Ok(cfg) = dnd.get_dnd_configuration().await else {
            return false;
        };
        if cfg.enabled != Some(true) {
            return false;
        }
        let (Some(sh), Some(sm), Some(eh), Some(em)) =
            (cfg.start.hour, cfg.start.minute, cfg.end.hour, cfg.end.minute)
        else {
            return false;
        };
        let now = local_minutes_of_day(tools::now_ms());
        let (start, end) = (sh * 60 + sm, eh * 60 + em);
        if start == end {
            false // zero-length window
        } else if start < end {
            (start..end).contains(&now)
        } else {
            // crosses midnight, e.g. 22:00 -> 08:00
            now >= start || now < end
        }
    }

    pub async fn shutdown(&self) {
        log_debug!("Scheduler shutdown in progress...");
        if let Some(task) = self.task.lock().unwrap().take() {
            task.abort();
        }
        log_debug!("Scheduler shutdown done");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::ValetudoEventStore;
    use crate::robots::mock::MockValetudoRobot;
    use serde_json::json;
    use valetudo_types::state::{AttributeClass, AttributeMatcher, StateAttribute, StatusValue};

    // 2026-12-10T08:15:00Z, a Thursday.
    const THURSDAY_0815: i64 = 1_796_890_500_000;

    #[test]
    fn check_time_is_utc_weekday_hour_minute() {
        assert_eq!(
            CheckTime::from_unix_ms(THURSDAY_0815),
            CheckTime {
                dow: 4,
                hour: 8,
                minute: 15
            }
        );
        assert_eq!(
            CheckTime::from_unix_ms(THURSDAY_0815 + 59_999),
            CheckTime {
                dow: 4,
                hour: 8,
                minute: 15
            }
        );
        // Sunday 2026-12-13T00:00:00Z and the minute before it.
        let sunday = THURSDAY_0815 + (2 * 24 * 60 + 15 * 60 + 45) * MS_PER_MIN;
        assert_eq!(
            CheckTime::from_unix_ms(sunday),
            CheckTime {
                dow: 0,
                hour: 0,
                minute: 0
            }
        );
        assert_eq!(
            CheckTime::from_unix_ms(sunday - 1),
            CheckTime {
                dow: 6,
                hour: 23,
                minute: 59
            }
        );
        assert_eq!(
            CheckTime::from_unix_ms(0),
            CheckTime {
                dow: 4,
                hour: 0,
                minute: 0
            }
        );
    }

    #[test]
    fn evaluation_needs_a_plausible_clock() {
        let (build, before, after) = (1_000, 500, 2_000);
        // Embedded: NTP sync, or a clock past the build date.
        assert!(should_evaluate_timers(true, true, build, before));
        assert!(should_evaluate_timers(true, false, build, after));
        assert!(!should_evaluate_timers(true, false, build, before));
        // Not embedded: NTP does not matter.
        assert!(should_evaluate_timers(false, false, build, after));
        assert!(!should_evaluate_timers(false, true, build, before));
        // No build date known.
        assert!(should_evaluate_timers(false, false, 0, after));
        assert!(should_evaluate_timers(true, false, 0, after));
    }

    #[test]
    fn missed_minutes_are_caught_up() {
        let now = THURSDAY_0815 + 30_000;
        // First run: just the minute that passed.
        assert_eq!(due_check_times(None, now), (vec![now - MS_PER_MIN], now));
        // On time: one minute.
        let (due, next) = due_check_times(Some(now - 100), now);
        assert_eq!((due, next), (vec![now - 100], now - 100 + MS_PER_MIN));
        // Woken late: two minutes.
        let start = now - MS_PER_MIN - 100;
        let (due, next) = due_check_times(Some(start), now);
        assert_eq!(due, vec![start, start + MS_PER_MIN]);
        assert_eq!(next, start + 2 * MS_PER_MIN);
        // Nothing is due yet when the last run reached past now.
        assert_eq!(due_check_times(Some(now), now), (vec![], now));
        // The clock jumped: forwards by more than an hour, or backwards.
        assert_eq!(
            due_check_times(Some(now - 61 * MS_PER_MIN), now).0,
            vec![now - MS_PER_MIN]
        );
        assert_eq!(
            due_check_times(Some(now + 1), now).0,
            vec![now - MS_PER_MIN]
        );
    }

    #[test]
    fn timers_match_their_minute() {
        let time = CheckTime::from_unix_ms(THURSDAY_0815);
        let timer = json!({"id": "t", "enabled": true, "dow": [1, 4], "hour": 8, "minute": 15});
        assert!(timer_is_due(&timer, time));
        for (key, value) in [
            ("enabled", json!(false)),
            ("dow", json!([1, 2])),
            ("hour", json!(9)),
            ("minute", json!(16)),
        ] {
            let mut other = timer.clone();
            other[key] = value;
            assert!(!timer_is_due(&other, time), "{key}");
        }
        assert!(!timer_is_due(&json!({}), time));
    }

    fn scheduler(name: &str) -> (Arc<Scheduler>, Arc<dyn ValetudoRobot>) {
        let path = std::env::temp_dir().join(format!(
            "valetudo-rs-scheduler-{}-{name}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let config = Arc::new(Configuration::load(path));
        config.set("embedded", json!(false));
        let robot = MockValetudoRobot::create(config.clone(), Arc::new(ValetudoEventStore::new()));
        let ntp_client = NtpClient::new(config.clone());
        (Scheduler::new(config, robot.clone(), ntp_client), robot)
    }

    fn status(robot: &Arc<dyn ValetudoRobot>) -> Option<StatusValue> {
        match robot
            .core()
            .first_matching_attribute(&AttributeMatcher::class(AttributeClass::Status))
        {
            Some(StateAttribute::Status { value, .. }) => Some(value),
            _ => None,
        }
    }

    #[tokio::test]
    async fn a_full_cleanup_timer_starts_the_robot() {
        let (scheduler, robot) = scheduler("full");
        let before = status(&robot);
        let timer =
            json!({"id": "t", "action": {"type": "full_cleanup", "params": {}}, "pre_actions": []});
        assert_eq!(scheduler.execute_timer(&timer).await, Ok(()));
        assert_eq!(status(&robot), Some(StatusValue::Cleaning));
        assert_ne!(before, Some(StatusValue::Cleaning));
        scheduler.shutdown().await;
    }

    #[tokio::test]
    async fn broken_timers_do_not_run() {
        let (scheduler, robot) = scheduler("broken");
        let before = status(&robot);
        // Unknown action and unknown pre-action: skipped with a warning.
        let unknown = json!({"id": "t", "action": {"type": "dance"}});
        assert_eq!(scheduler.execute_timer(&unknown).await, Ok(()));
        let unknown_pre = json!({"id": "t", "action": {"type": "full_cleanup"},
            "pre_actions": [{"type": "sing", "params": {}}]});
        assert_eq!(scheduler.execute_timer(&unknown_pre).await, Ok(()));
        // Errors: no action at all, a pre-action without a value, no segments.
        assert!(scheduler.execute_timer(&json!({"id": "t"})).await.is_err());
        let no_value = json!({"id": "t", "action": {"type": "full_cleanup"},
            "pre_actions": [{"type": "fan_speed_control", "params": {}}]});
        assert_eq!(
            scheduler.execute_timer(&no_value).await,
            Err("Missing value".into())
        );
        let no_segments = json!({"id": "t", "action": {"type": "segment_cleanup", "params": {"segment_ids": []}}});
        assert_eq!(
            scheduler.execute_timer(&no_segments).await,
            Err("Missing segmentIds".into())
        );
        assert_eq!(status(&robot), before);
        scheduler.shutdown().await;
    }

    #[tokio::test]
    async fn due_timers_are_executed_once() {
        let (scheduler, robot) = scheduler("due");
        scheduler.config.set(
            "timers",
            json!({"t": {"id": "t", "enabled": true, "dow": [4], "hour": 8, "minute": 15,
                "action": {"type": "full_cleanup", "params": {}}, "pre_actions": []}}),
        );
        // The check covers the minute before now.
        scheduler.evaluate_timers(THURSDAY_0815 + MS_PER_MIN + 10);
        tokio::task::yield_now().await;
        tokio::task::yield_now().await;
        assert_eq!(status(&robot), Some(StatusValue::Cleaning));
        assert_eq!(
            *scheduler.next_scheduled_check_time.lock().unwrap(),
            Some(THURSDAY_0815 + MS_PER_MIN + 10)
        );
        scheduler.shutdown().await;
    }
}
