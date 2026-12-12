//! Wi-Fi configuration for the S20+.
//!
//! The robot runs `wpa_supplicant` on `wlan0` with its config at
//! `/etc/sysconfig/miiot/wpa_supplicant.conf` (a symlink into the rw ubifs
//! `/data/etc/sysconfig`, so edits persist and never touch the signed
//! squashfs). Status comes from `wpa_cli`/`ip`; a reconfigure is a file
//! rewrite plus `wpa_cli reconfigure`, after which `udhcpc` (running with
//! retry-forever) renews the lease.
//!
//! WARNING: wrong credentials drop the robot off the LAN — there is no local
//! recovery path short of re-provisioning. The HTTP layer accepts the change;
//! the operator owns the risk.

use crate::core::capabilities::wifi_configuration::WifiConfigurationCapability;
use crate::core::capabilities::{CapResult, CapabilityError};
use serde_json::json;
use std::sync::Arc;
use valetudo_types::core::{
    wifi_frequency, ValetudoWifiConfiguration, ValetudoWifiStatus, WifiState,
};
use valetudo_types::MetaData;

const IFACE: &str = "wlan0";
/// Active supplicant config (resolves through the `/etc/sysconfig` symlink
/// into the rw ubifs at `/data/etc/sysconfig/miiot/...`).
const WPA_CONF: &str = "/etc/sysconfig/miiot/wpa_supplicant.conf";

pub struct B108glWifiConfiguration;

impl B108glWifiConfiguration {
    pub fn new() -> Arc<Self> {
        Arc::new(Self)
    }
}

/// Run a command (`sh -c`) and return its stdout, or `None` on spawn failure.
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

/// `wpa_cli status` returns `key=value` lines; pull one out.
fn field<'a>(status: &'a str, key: &str) -> Option<&'a str> {
    status.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k == key).then_some(v)
    })
}

/// Escape a value for a double-quoted wpa_supplicant config string.
fn wpa_escape(s: &str) -> String {
    s.chars()
        .flat_map(|c| match c {
            '\\' => vec!['\\', '\\'],
            '"' => vec!['\\', '"'],
            _ => vec![c],
        })
        .collect()
}

#[async_trait::async_trait]
impl WifiConfigurationCapability for B108glWifiConfiguration {
    async fn get_wifi_status(&self) -> CapResult<ValetudoWifiStatus> {
        let status = sh(format!("wpa_cli -i {IFACE} status 2>/dev/null"))
            .await
            .ok_or_else(|| CapabilityError::msg("wpa_cli unavailable"))?;

        let connected = field(&status, "wpa_state") == Some("COMPLETED");
        if !connected {
            return Ok(ValetudoWifiStatus::new(WifiState::NotConnected, MetaData::new()));
        }

        let mut details = MetaData::new();
        if let Some(ssid) = field(&status, "ssid") {
            details.insert("ssid".into(), ssid.into());
        }
        if let Some(bssid) = field(&status, "bssid") {
            details.insert("bssid".into(), bssid.into());
        }

        // Signal (RSSI, dBm) from signal_poll; harmless if the driver lacks it.
        if let Some(poll) = sh(format!("wpa_cli -i {IFACE} signal_poll 2>/dev/null")).await {
            if let Some(rssi) = field(&poll, "RSSI").and_then(|v| v.trim().parse::<f64>().ok()) {
                details.insert("signal".into(), json!(rssi));
            }
        }

        // Frequency bucket from the associated channel's freq (MHz).
        if let Some(freq) = field(&status, "freq").and_then(|v| v.trim().parse::<i64>().ok()) {
            let band = if freq >= 5000 { wifi_frequency::W5GHZ } else { wifi_frequency::W2_4GHZ };
            details.insert("frequency".into(), band.into());
        }

        // All non-loopback IPs on the interface.
        if let Some(out) = sh(format!(
            "ip -o addr show {IFACE} 2>/dev/null | awk '{{print $4}}' | cut -d/ -f1"
        ))
        .await
        {
            let ips: Vec<String> = out.split_whitespace().map(str::to_owned).collect();
            if !ips.is_empty() {
                details.insert("ips".into(), json!(ips));
            }
        }

        Ok(ValetudoWifiStatus::new(WifiState::Connected, details))
    }

    async fn set_wifi_configuration(&self, config: ValetudoWifiConfiguration) -> CapResult {
        let ssid = config
            .ssid
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| CapabilityError::msg("ssid is required"))?;
        let password = config.credentials.type_specific_settings.password.as_deref();

        // Build a fresh supplicant config. An empty password means an open
        // network (key_mgmt=NONE); otherwise WPA-PSK with the quoted passphrase.
        let net = match password {
            Some(pw) if !pw.is_empty() => format!(
                "network={{\n\tssid=\"{}\"\n\tpsk=\"{}\"\n\tscan_ssid=1\n}}\n",
                wpa_escape(ssid),
                wpa_escape(pw),
            ),
            _ => format!(
                "network={{\n\tssid=\"{}\"\n\tkey_mgmt=NONE\n\tscan_ssid=1\n}}\n",
                wpa_escape(ssid),
            ),
        };
        let conf = format!(
            "ctrl_interface=/var/run/wpa_supplicant\nupdate_config=1\n{net}"
        );

        // Write atomically next to the target, then rename into place.
        let tmp = format!("{WPA_CONF}.new");
        std::fs::write(&tmp, conf.as_bytes()).map_err(|e| CapabilityError::msg(e.to_string()))?;
        std::fs::rename(&tmp, WPA_CONF).map_err(|e| CapabilityError::msg(e.to_string()))?;

        // Reload the supplicant so it joins the new network; renew DHCP.
        sh(format!(
            "wpa_cli -i {IFACE} reconfigure >/dev/null 2>&1; \
             sync; \
             (killall -USR1 udhcpc 2>/dev/null; true)"
        ))
        .await;

        Ok(())
    }
}
