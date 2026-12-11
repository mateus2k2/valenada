//! Live telemetry JSON for the Debug Sensors page (served at
//! `/api/v2/robot/debug/sensors`). Parses the tail of the robot's SLAM log
//! (`/mnt/milog/rp_log`, override with `B108GL_RPLOG`) for motor duty/current,
//! bumper, cliff, IR, and battery. Read-only; nothing here moves the robot.

use axum::Json;
use serde_json::{json, Value};

fn tail_bytes(path: &str, n: u64) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(n))).ok()?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

fn ts(line: &str) -> String {
    match line.find('T') {
        Some(i) if line.len() >= i + 9 => line[i + 1..i + 9].to_string(),
        _ => String::new(),
    }
}
fn after_i(line: &str, key: &str) -> Option<i64> {
    let i = line.find(key)? + key.len();
    let rest = &line[i..];
    let b = rest.as_bytes();
    let mut e = 0;
    while e < b.len() && ((b[e] == b'-' && e == 0) || b[e].is_ascii_digit()) {
        e += 1;
    }
    (e != 0).then(|| rest[..e].parse().ok()).flatten()
}
fn after_hex(line: &str, key: &str) -> Option<i64> {
    let i = line.find(key)? + key.len();
    let rest = &line[i..];
    let e = rest.find(|c: char| !c.is_ascii_hexdigit()).unwrap_or(rest.len());
    (e != 0).then(|| i64::from_str_radix(&rest[..e], 16).ok()).flatten()
}

/// Live sensor snapshot from the SLAM log tail.
pub fn sensors_json() -> Value {
    let path = std::env::var("B108GL_RPLOG").unwrap_or_else(|_| "/mnt/milog/rp_log".into());
    let data = tail_bytes(&path, 65536).unwrap_or_default();
    let lines: Vec<&str> = data.lines().collect();

    let mut bumps: Vec<Value> = Vec::new();
    for line in &lines {
        if let Some(i) = line.find("p-bump:") {
            let v = line[i + 7..].split_whitespace().next().unwrap_or("");
            if !v.is_empty() {
                bumps.push(json!({ "time": ts(line), "v": v }));
            }
        }
    }
    let n = bumps.len();
    if n > 14 {
        bumps = bumps.split_off(n - 14);
    }
    let last_bump = bumps.last().cloned();

    let (mut cliff, mut avoid, mut ir0, mut ir1) = (None, None, None, None);
    let (mut duty, mut curr, mut bms, mut rstate) = (None, None, None, None);
    for line in lines.iter().rev() {
        if cliff.is_none() && line.contains("==cliff on=") {
            cliff = after_i(line, "==cliff on=");
        }
        if avoid.is_none() && line.contains("avoid:") {
            avoid = after_i(line, "avoid:");
        }
        if ir0.is_none() && line.contains("IR0:") {
            ir0 = after_hex(line, "IR0:");
        }
        if ir1.is_none() && line.contains("IR1:") {
            ir1 = after_hex(line, "IR1:");
        }
        if duty.is_none() && line.contains("==Duty:") {
            duty = Some(json!({
                "lwheel": after_i(line, "lwheel:"), "rwheel": after_i(line, "rwheel:"),
                "fan": after_i(line, "fan:"), "roll": after_i(line, "roll:"),
                "side": after_i(line, "side:"), "pump": after_i(line, "pump:"),
                "lmop": after_i(line, "lmop:"), "rmop": after_i(line, "rmop:"),
                "time": ts(line),
            }));
        }
        if curr.is_none() && line.contains("==Curr:") {
            curr = Some(json!({
                "lwheel": after_i(line, "lwheel:"), "rwheel": after_i(line, "rwheel:"),
                "side": after_i(line, "side:"), "roll": after_i(line, "roll:"),
            }));
        }
        if bms.is_none() && line.contains("[BMS]") && line.contains(" mv:") {
            bms = Some(json!({
                "mv": after_i(line, " mv:"), "ma": after_i(line, " ma:"),
                "soc": after_i(line, "soc:"), "temp": after_i(line, "temp:"),
                "time": ts(line),
            }));
        }
        if rstate.is_none() {
            if let Some(i) = line.find("Robot: ROBOT_STATE_") {
                rstate = Some(
                    line[i + 7..]
                        .split(|c: char| c == ',' || c.is_whitespace())
                        .next()
                        .unwrap_or("")
                        .to_string(),
                );
            }
        }
        if cliff.is_some() && avoid.is_some() && ir0.is_some() && ir1.is_some()
            && duty.is_some() && curr.is_some() && bms.is_some() && rstate.is_some()
        {
            break;
        }
    }
    json!({
        "ok": true, "state": rstate,
        "bump": { "last": last_bump, "events": bumps },
        "cliff": cliff, "avoid": avoid, "ir0": ir0, "ir1": ir1,
        "duty": duty, "curr": curr, "bms": bms,
    })
}

pub async fn sensors_api() -> Json<Value> {
    Json(sensors_json())
}
