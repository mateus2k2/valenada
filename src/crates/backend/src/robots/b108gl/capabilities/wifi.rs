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

/// The provisioning AP's address (matches the stock firmware's AP subnet, so
/// the bundled `/etc/udhcpd.conf` — router 192.168.14.1 — works unchanged).
pub const AP_IP: &str = "192.168.14.1";
/// How long the provisioning AP stays up with no completed re-provisioning
/// before we restore the known-good STA connection, so a half-finished
/// re-provision can never strand the robot off the network.
const AP_AUTO_REVERT_SECS: u64 = 600;

/// True while we are serving a provisioning access point (hostapd running).
pub async fn ap_mode_active() -> bool {
    sh("pgrep hostapd 2>/dev/null".into())
        .await
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
}

/// This robot's provisioning SSID: `Valenada-<last 4 hex of the wlan0 MAC>`.
async fn ap_ssid() -> String {
    let mac = std::fs::read_to_string("/sys/class/net/wlan0/address").unwrap_or_default();
    let hex: Vec<char> = mac.trim().chars().filter(char::is_ascii_hexdigit).collect();
    let tail: String = hex.iter().rev().take(4).rev().collect::<String>().to_uppercase();
    if tail.is_empty() {
        "Valenada".into()
    } else {
        format!("Valenada-{tail}")
    }
}

/// Bring `wlan0` up as an OPEN provisioning AP at [`AP_IP`] (hostapd + udhcpd).
/// The daemon is bound on all interfaces, so it is then reachable at
/// `http://192.168.14.1:8080`. The known-good STA config ([`WPA_CONF`]) is left
/// untouched, so a reboot always returns to normal Wi-Fi.
async fn bring_up_ap(ssid: &str) {
    crate::log_info!("wifi: entering provisioning AP mode (ssid {ssid}, {AP_IP})");
    let conf = format!(
        "interface={IFACE}\nctrl_interface=/var/run/hostapd\nssid={ssid}\n\
         channel=6\nhw_mode=g\nignore_broadcast_ssid=0\n"
    );
    let _ = std::fs::write("/tmp/valenada-hostapd.conf", conf);
    sh(format!(
        "killall -9 udhcpc wpa_supplicant hostapd udhcpd 2>/dev/null; sleep 1; \
         ifconfig {IFACE} up; ifconfig {IFACE} {AP_IP} netmask 255.255.255.0; \
         hostapd /tmp/valenada-hostapd.conf -B; \
         cp /etc/udhcpd.conf /tmp/valenada-udhcpd.conf; \
         touch /var/lib/misc/udhcpd.leases; \
         udhcpd /tmp/valenada-udhcpd.conf"
    ))
    .await;
}

/// Switch `wlan0` back to client (STA) mode using the current [`WPA_CONF`]
/// (validated live: kill AP, re-associate, renew DHCP).
async fn restore_sta() {
    crate::log_info!("wifi: restoring STA (client) connection from {WPA_CONF}");
    sh(format!(
        "killall -9 hostapd udhcpd 2>/dev/null; \
         ifconfig {IFACE} down; ifconfig {IFACE} up; iwconfig {IFACE} mode Managed; \
         mkdir -p /var/run/wpa_supplicant; \
         wpa_supplicant -Dnl80211 -i{IFACE} -c {WPA_CONF} -B; \
         udhcpc -i {IFACE} -q"
    ))
    .await;
}

/// Enter provisioning AP mode and return the SSID to show the user. The actual
/// radio switch is delayed ~1.5 s so the HTTP response reaches the browser
/// before the LAN connection drops. An auto-revert watchdog restores STA if the
/// user never completes re-provisioning.
pub async fn enter_ap_mode() -> String {
    let ssid = ap_ssid().await;
    let ssid_bg = ssid.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
        bring_up_ap(&ssid_bg).await;
        tokio::time::sleep(std::time::Duration::from_secs(AP_AUTO_REVERT_SECS)).await;
        if ap_mode_active().await {
            restore_sta().await;
        }
    });
    ssid
}

/// Boot-time provisioning fallback: if the robot comes up with NO saved Wi-Fi
/// network (a wiped / factory-reset state, so it can never associate), bring up
/// our setup hotspot after a grace period so it can be reconfigured from the web
/// app. A config that merely fails to connect right now (transient outage) is
/// left alone, and if we are already serving the AP we do nothing. This is how
/// a factory reset — or any reset that clears the Wi-Fi config — lands on the
/// clean Valenada flow on the next boot.
pub async fn boot_provisioning_fallback() {
    tokio::time::sleep(std::time::Duration::from_secs(75)).await;
    if ap_mode_active().await {
        return;
    }
    let status = sh(format!("wpa_cli -i {IFACE} status 2>/dev/null"))
        .await
        .unwrap_or_default();
    if field(&status, "wpa_state") == Some("COMPLETED") {
        return; // already connected
    }
    // Only auto-provision when there is genuinely no network to join.
    if std::fs::read_to_string(WPA_CONF)
        .unwrap_or_default()
        .contains("network={")
    {
        return;
    }
    crate::log_info!("wifi: unprovisioned at boot — starting setup hotspot");
    enter_ap_mode().await;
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

        sh("sync".into()).await;

        // Join the new network. If we are currently serving the provisioning AP
        // (hostapd up), switch the radio from AP back to STA with the new config;
        // otherwise just reconfigure the already-running supplicant and renew DHCP.
        if ap_mode_active().await {
            restore_sta().await;
        } else {
            sh(format!(
                "wpa_cli -i {IFACE} reconfigure >/dev/null 2>&1; \
                 (killall -USR1 udhcpc 2>/dev/null; true)"
            ))
            .await;
        }

        Ok(())
    }
}
