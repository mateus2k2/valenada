//! Version, system identity and host statistics.

use serde_json::{json, Value as Json};
use std::sync::OnceLock;

pub mod env {
    pub const CONFIG_PATH: &str = "VALETUDO_CONFIG_PATH";
    pub const LOG_PATH: &str = "VALETUDO_LOG_PATH";
    pub const HUMAN_READABLE_SYSTEM_ID: &str = "VALETUDO_HUMAN_READABLE_SYSTEM_ID";
    /// Directory holding the built frontend, overriding the embedded one.
    pub const FRONTEND_PATH: &str = "VALETUDO_FRONTEND_PATH";
}

const VALETUDO_NAMESPACE: uuid::Uuid = uuid::uuid!("be5f1ffc-c150-4785-9ebb-08fcfe90c933");

pub fn valetudo_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub fn commit_id() -> &'static str {
    option_env!("VALETUDO_COMMIT_ID").unwrap_or("unknown")
}

/// When this binary was built, in milliseconds since the Unix epoch. Taken
/// from `VALETUDO_BUILD_TIMESTAMP` (RFC 3339) at compile time; 0 without it,
/// like the original without build metadata.
pub fn build_timestamp_ms() -> i64 {
    option_env!("VALETUDO_BUILD_TIMESTAMP")
        .and_then(|t| {
            time::OffsetDateTime::parse(t, &time::format_description::well_known::Rfc3339).ok()
        })
        .map_or(0, |t| (t.unix_timestamp_nanos() / 1_000_000) as i64)
}

/// The current time in milliseconds since the Unix epoch (`Date.now()`).
pub fn now_ms() -> i64 {
    (time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000) as i64
}

/// The system id derived from the given MAC addresses.
fn system_id_from(macs: &[String]) -> String {
    uuid::Uuid::new_v5(&VALETUDO_NAMESPACE, macs.join("").as_bytes()).to_string()
}

pub fn system_id() -> &'static str {
    static ID: OnceLock<String> = OnceLock::new();
    ID.get_or_init(|| {
        let macs = crate::linux_tools::network_interface_macs().unwrap_or_else(|e| {
            // The logger may not be set up yet when the id is first needed.
            eprintln!("Error while retrieving network interface macs from sysfs {e}");
            Vec::new()
        });
        system_id_from(&macs)
    })
}

/// Upper-cases the first character.
pub fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The addresses of all interfaces whose MAC does not start with `00:00`
/// (which leaves out loopback), without duplicates.
pub fn current_host_ip_addresses() -> Vec<String> {
    let mut ips: Vec<String> = Vec::new();
    for i in crate::linux_tools::interface_addresses() {
        let ip = i.address.to_string();
        if !i.mac.starts_with("00:00") && !ips.contains(&ip) {
            ips.push(ip);
        }
    }
    ips
}

/// The host name, as the kernel reports it.
pub fn hostname() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname")
        .map(|h| h.trim().to_string())
        .unwrap_or_default()
}

/// Whole seconds since the host booted.
pub fn host_uptime() -> u64 {
    std::fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|u| u.split_whitespace().next()?.parse::<f64>().ok())
        .map_or(0, |seconds| seconds as u64)
}

/// The resident set size of this process in bytes.
pub fn resident_memory() -> u64 {
    self_status_kb("VmRSS:") * 1024
}

pub fn human_readable_system_id() -> String {
    match std::env::var(env::HUMAN_READABLE_SYSTEM_ID) {
        Ok(v) if !v.is_empty() => v,
        _ => crate::zoo_ids::generate_id(system_id()),
    }
}

pub fn zeroconf_hostname() -> String {
    format!(
        "valetudo-{}.local",
        human_readable_system_id().to_lowercase()
    )
}

fn meminfo() -> (u64, u64) {
    let text = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let info = crate::linux_tools::parse_proc_meminfo(&text);
    let total = info.get("MemTotal").copied().unwrap_or(0);
    (total, crate::linux_tools::free_memory_from(&info))
}

pub fn total_memory() -> u64 {
    meminfo().0
}

pub fn is_lowmem_host() -> bool {
    total_memory() < 300 * 1024 * 1024
}

/// Per-CPU jiffies from `/proc/stat` as (user, nice, sys, idle, irq).
fn cpu_times() -> Vec<[u64; 5]> {
    std::fs::read_to_string("/proc/stat")
        .unwrap_or_default()
        .lines()
        .filter(|l| l.starts_with("cpu") && !l.starts_with("cpu "))
        .map(|l| {
            let v: Vec<u64> = l
                .split_whitespace()
                .skip(1)
                .filter_map(|x| x.parse().ok())
                .collect();
            let g = |i: usize| v.get(i).copied().unwrap_or(0);
            [g(0), g(1), g(2), g(3), g(5)]
        })
        .collect()
}

fn self_status_kb(field: &str) -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap_or_default()
        .lines()
        .find(|l| l.starts_with(field))
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0)
}

pub async fn system_stats() -> Json {
    let start = cpu_times();
    let cpu_count = start.len().max(1) as f64;
    let load: Vec<f64> = std::fs::read_to_string("/proc/loadavg")
        .unwrap_or_default()
        .split_whitespace()
        .take(3)
        .filter_map(|v| v.parse::<f64>().ok())
        .map(|v| v / cpu_count)
        .collect();
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    let end = cpu_times();
    let names = ["user", "nice", "sys", "idle", "irq"];
    let cpus: Vec<Json> = end
        .iter()
        .zip(start.iter())
        .map(|(e, s)| {
            let d: Vec<u64> = e.iter().zip(s).map(|(a, b)| a.saturating_sub(*b)).collect();
            let total: u64 = d.iter().sum();
            let mut usage = serde_json::Map::new();
            for (n, v) in names.iter().zip(&d) {
                // No time passed at all: the original's division yields NaN, which
                // JSON has no number for.
                let pct = if total == 0 {
                    Json::Null
                } else {
                    json!((*v as f64 / total as f64 * 10000.0).round() / 100.0)
                };
                usage.insert((*n).to_string(), pct);
            }
            json!({ "usage": usage })
        })
        .collect();
    let (total, free) = meminfo();
    let l = |i: usize| load.get(i).copied().unwrap_or(0.0);
    json!({
        "mem": {
            "total": total,
            "free": free,
            "valetudo_current": self_status_kb("VmRSS:") * 1024,
            "valetudo_max": self_status_kb("VmHWM:") * 1024
        },
        "load": { "1": l(0), "5": l(1), "15": l(2) },
        "cpus": cpus
    })
}
