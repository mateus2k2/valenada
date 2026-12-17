//! Wi-Fi scan for the S20+ — not a MIOT capability (the spec has none), but the
//! daemon runs on the robot, so it drives `wpa_cli` on `wlan0` directly. We kick
//! a fresh scan, give the supplicant a moment, then parse `scan_results`
//! (tab-separated: `bssid  frequency  signal  flags  ssid`).

use crate::core::capabilities::wifi_scan::WifiScanCapability;
use crate::core::capabilities::{CapResult, CapabilityError};
use serde_json::{json, Value as Json};
use std::sync::Arc;
use std::time::Duration;
use valetudo_types::core::ValetudoWifiNetwork;

const IFACE: &str = "wlan0";

pub struct B108glWifiScan;

impl B108glWifiScan {
    pub fn new() -> Arc<Self> {
        Arc::new(Self)
    }
}

/// Run a command via `sh -c` and return its stdout.
async fn sh(cmd: String) -> Option<String> {
    tokio::task::spawn_blocking(move || {
        std::process::Command::new("sh")
            .arg("-c")
            .arg(&cmd)
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
    })
    .await
    .ok()
    .flatten()
}

/// Parse one `scan_results` data line into a network, if it has a usable BSSID.
fn parse_line(line: &str) -> Option<ValetudoWifiNetwork> {
    let mut cols = line.split('\t');
    let bssid = cols.next()?.trim();
    if bssid.is_empty() || !bssid.contains(':') {
        return None; // header or junk
    }
    let _freq = cols.next();
    let signal = cols.next().and_then(|s| s.trim().parse::<f64>().ok());
    let _flags = cols.next();
    let ssid = cols.next().map(str::trim).filter(|s| !s.is_empty());
    Some(ValetudoWifiNetwork::new(bssid, ssid, signal))
}

#[async_trait::async_trait]
impl WifiScanCapability for B108glWifiScan {
    async fn scan(&self) -> CapResult<Vec<ValetudoWifiNetwork>> {
        // Trigger a fresh scan, then let the supplicant complete it.
        let _ = sh(format!("wpa_cli -i {IFACE} scan")).await;
        tokio::time::sleep(Duration::from_millis(2500)).await;
        let out = sh(format!("wpa_cli -i {IFACE} scan_results"))
            .await
            .ok_or_else(|| CapabilityError::msg("wpa_cli scan_results failed"))?;
        Ok(out.lines().filter_map(parse_line).collect())
    }

    fn properties(&self) -> Json {
        json!({})
    }
}
