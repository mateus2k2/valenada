//! The plain logic of the Wi-Fi provisioning page: when it is shown, how
//! scan results are listed and when the form can be sent.

use crate::api::types::ValetudoWifiNetwork;

/// How many more scan results each "See more results" reveals.
pub const SCAN_RESULT_BATCH_SIZE: usize = 5;

/// Whether the provisioning page replaces the app (`RouterChoice.tsx`): on a
/// robot (embedded) with Wi-Fi configuration that reports not being
/// connected, unless it was connected before in this session.
pub fn needs_provisioning(
    embedded: bool,
    wifi_configuration_supported: bool,
    wifi_state: Option<&str>,
    bypassed: bool,
) -> bool {
    embedded && wifi_configuration_supported && !bypassed && wifi_state == Some("not_connected")
}

/// The number of bars (0 to 4) of the signal icon; `None` when the signal
/// strength is unknown. Thresholds as in Android 7.1.2, like the original.
pub fn signal_bars(signal: Option<f64>) -> Option<u8> {
    let signal = signal?;
    Some(if signal >= -55.0 {
        4
    } else if signal >= -66.0 {
        3
    } else if signal >= -77.0 {
        2
    } else if signal >= -88.0 {
        1
    } else {
        0
    })
}

/// A network as listed: one entry per SSID.
#[derive(Clone, Debug, PartialEq)]
pub struct ScanEntry {
    pub ssid: String,
    pub signal: Option<f64>,
}

impl ScanEntry {
    /// "-60 dBm", or "unknown dBm".
    pub fn signal_label(&self) -> String {
        match self.signal {
            Some(signal) => format!("{signal} dBm"),
            None => "unknown dBm".to_owned(),
        }
    }
}

/// One entry per named network, strongest first. Of several access points
/// with the same SSID the last one reported counts, as in the original.
pub fn list_networks(networks: &[ValetudoWifiNetwork]) -> Vec<ScanEntry> {
    let mut entries: Vec<ScanEntry> = Vec::new();
    for network in networks {
        let Some(ssid) = network.details.ssid.as_deref().filter(|s| !s.is_empty()) else {
            continue;
        };
        match entries.iter_mut().find(|e| e.ssid == ssid) {
            Some(entry) => entry.signal = network.details.signal,
            None => entries.push(ScanEntry {
                ssid: ssid.to_owned(),
                signal: network.details.signal,
            }),
        }
    }
    let strength = |e: &ScanEntry| e.signal.unwrap_or(-999.0);
    entries.sort_by(|a, b| strength(b).total_cmp(&strength(a)));
    entries
}

/// The entries to show for a limit, and whether more are hidden.
pub fn visible_networks(entries: &[ScanEntry], limit: usize) -> (&[ScanEntry], bool) {
    if entries.len() > limit {
        (&entries[..limit], true)
    } else {
        (entries, false)
    }
}

/// The form can be sent once both fields are filled in.
pub fn can_apply(ssid: &str, password: &str) -> bool {
    !ssid.is_empty() && !password.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::types::WifiNetworkDetails;

    fn network(ssid: Option<&str>, signal: Option<f64>) -> ValetudoWifiNetwork {
        ValetudoWifiNetwork {
            bssid: "00:00:00:00:00:00".into(),
            details: WifiNetworkDetails {
                ssid: ssid.map(str::to_owned),
                signal,
            },
        }
    }

    #[test]
    fn provisioning_is_only_for_unconnected_robots() {
        assert!(needs_provisioning(true, true, Some("not_connected"), false));
        assert!(!needs_provisioning(
            false,
            true,
            Some("not_connected"),
            false
        ));
        assert!(!needs_provisioning(
            true,
            false,
            Some("not_connected"),
            false
        ));
        assert!(!needs_provisioning(true, true, Some("connected"), false));
        assert!(!needs_provisioning(true, true, Some("unknown"), false));
        assert!(!needs_provisioning(true, true, None, false));
        assert!(!needs_provisioning(true, true, Some("not_connected"), true));
    }

    #[test]
    fn bars() {
        assert_eq!(signal_bars(None), None);
        assert_eq!(signal_bars(Some(-40.0)), Some(4));
        assert_eq!(signal_bars(Some(-55.0)), Some(4));
        assert_eq!(signal_bars(Some(-56.0)), Some(3));
        assert_eq!(signal_bars(Some(-66.0)), Some(3));
        assert_eq!(signal_bars(Some(-77.0)), Some(2));
        assert_eq!(signal_bars(Some(-88.0)), Some(1));
        assert_eq!(signal_bars(Some(-89.0)), Some(0));
    }

    #[test]
    fn networks_are_deduplicated_and_sorted() {
        let listed = list_networks(&[
            network(Some("weak"), Some(-90.0)),
            network(Some("home"), Some(-70.0)),
            network(None, Some(-10.0)),
            network(Some(""), Some(-10.0)),
            network(Some("mystery"), None),
            network(Some("home"), Some(-50.0)),
            network(Some("strong"), Some(-30.0)),
        ]);
        let names: Vec<&str> = listed.iter().map(|e| e.ssid.as_str()).collect();
        assert_eq!(names, ["strong", "home", "weak", "mystery"]);
        assert_eq!(listed[1].signal, Some(-50.0));
        assert_eq!(listed[1].signal_label(), "-50 dBm");
        assert_eq!(listed[3].signal_label(), "unknown dBm");
        assert!(list_networks(&[]).is_empty());
    }

    #[test]
    fn results_come_in_batches() {
        let entries: Vec<ScanEntry> = (0..7)
            .map(|i| ScanEntry {
                ssid: format!("net{i}"),
                signal: None,
            })
            .collect();
        let (shown, more) = visible_networks(&entries, SCAN_RESULT_BATCH_SIZE);
        assert_eq!((shown.len(), more), (5, true));
        let (shown, more) = visible_networks(&entries, 2 * SCAN_RESULT_BATCH_SIZE);
        assert_eq!((shown.len(), more), (7, false));
        let (shown, more) = visible_networks(&entries[..5], SCAN_RESULT_BATCH_SIZE);
        assert_eq!((shown.len(), more), (5, false));
    }

    #[test]
    fn form_validation() {
        assert!(can_apply("net", "secret"));
        assert!(!can_apply("", "secret"));
        assert!(!can_apply("net", ""));
    }
}
