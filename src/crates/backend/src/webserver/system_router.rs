//! `/api/v2/system`: facts about the host and about this process.

use super::http::json;
use super::AppState;
use crate::tools;
use axum::extract::State;
use axum::routing::get;
use axum::Router;
use serde_json::{json as j, Map, Value as Json};
use std::sync::OnceLock;
use std::time::Instant;

fn process_start() -> Instant {
    static START: OnceLock<Instant> = OnceLock::new();
    *START.get_or_init(Instant::now)
}

/// Notes the time the process started. Call early in `main`.
pub fn mark_process_start() {
    process_start();
}

/// The architecture under the name Node gives it.
pub fn node_arch(arch: &str) -> &str {
    match arch {
        "x86_64" => "x64",
        "x86" => "ia32",
        "aarch64" => "arm64",
        other => other,
    }
}

/// The effective id on a `Uid:` or `Gid:` line of `/proc/self/status`, or -1.
fn effective_id(status: &str, key: &str) -> i64 {
    status
        .lines()
        .find_map(|l| l.strip_prefix(key))
        .and_then(|rest| rest.split_whitespace().nth(1)?.parse().ok())
        .unwrap_or(-1)
}

/// `GET /runtime/info`. Node-only members keep their place with the closest
/// thing a native binary has: no `execArgv`, and only our own version.
fn runtime_info(app: &AppState) -> Json {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let env: Map<String, Json> = std::env::vars_os()
        .map(|(k, v)| {
            (
                k.to_string_lossy().into_owned(),
                Json::String(v.to_string_lossy().into_owned()),
            )
        })
        .collect();
    let argv: Vec<String> = std::env::args_os()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    j!({
        "uptime": process_start().elapsed().as_secs(),
        "argv": argv,
        "execArgv": [],
        "execPath": std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default(),
        "uid": effective_id(&status, "Uid:"),
        "gid": effective_id(&status, "Gid:"),
        "pid": std::process::id(),
        "versions": { "valetudo": tools::valetudo_version() },
        "env": env,
        "phoenix": {
            "canReincarnate": app.services.phoenix.can_reincarnate(),
            "generation": app.services.phoenix.cycle_data.generation
        }
    })
}

pub fn router(app: AppState) -> Router {
    Router::new()
        .route(
            "/host/info",
            get(|| async {
                let mut info = Map::new();
                info.insert("hostname".into(), tools::hostname().into());
                info.insert("arch".into(), node_arch(std::env::consts::ARCH).into());
                info.insert("uptime".into(), tools::host_uptime().into());
                if let Json::Object(stats) = tools::system_stats().await {
                    info.extend(stats);
                }
                json(&info)
            }),
        )
        .route(
            "/runtime/info",
            get(|State(app): State<AppState>| async move { json(&runtime_info(&app)) }),
        )
        .with_state(app)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn architectures_have_node_names() {
        assert_eq!(node_arch("x86_64"), "x64");
        assert_eq!(node_arch("aarch64"), "arm64");
        assert_eq!(node_arch("arm"), "arm");
    }

    #[test]
    fn effective_ids_are_the_second_column() {
        let status = "Name:\tvaletudo\nUid:\t1000\t1001\t1000\t1000\nGid:\t5\t6\t5\t5\n";
        assert_eq!(effective_id(status, "Uid:"), 1001);
        assert_eq!(effective_id(status, "Gid:"), 6);
        assert_eq!(effective_id("", "Uid:"), -1);
    }
}
