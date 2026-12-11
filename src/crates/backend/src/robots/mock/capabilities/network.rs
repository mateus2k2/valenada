//! Mock Wi-Fi capabilities.

use crate::core::capabilities::wifi_configuration::WifiConfigurationCapability;
use crate::core::capabilities::wifi_scan::WifiScanCapability;
use crate::core::capabilities::{CapResult, CapabilityError};
use crate::core::RobotCore;
use serde_json::{json, Value as Json};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use valetudo_types::core::{
    json_number, wifi_frequency, ValetudoWifiConfiguration, ValetudoWifiNetwork,
    ValetudoWifiStatus, WifiState,
};
use valetudo_types::MetaData;

/// A random number in `0..1`, as JavaScript's `Math.random`.
fn random() -> f64 {
    // The top 53 bits of a random UUID.
    (uuid::Uuid::new_v4().as_u128() >> 75) as f64 / (1u64 << 53) as f64
}

struct Connection {
    connected: bool,
    ssid: Option<String>,
}

pub struct MockWifiConfiguration {
    core: Arc<RobotCore>,
    state: Arc<Mutex<Connection>>,
}

impl MockWifiConfiguration {
    pub fn new(core: Arc<RobotCore>) -> Arc<Self> {
        Arc::new(Self {
            core,
            state: Arc::new(Mutex::new(Connection {
                connected: true,
                ssid: Some("Valetudo Wi-Fi".into()),
            })),
        })
    }
}

#[async_trait::async_trait]
impl WifiConfigurationCapability for MockWifiConfiguration {
    async fn get_wifi_status(&self) -> CapResult<ValetudoWifiStatus> {
        if self.core.config.get("embedded") == Json::Bool(true) {
            // The original defers to its base class here, which has nothing.
            return Err(CapabilityError::NotImplemented);
        }
        let state = self.state.lock().unwrap();
        if !state.connected {
            return Ok(ValetudoWifiStatus::new(
                WifiState::NotConnected,
                MetaData::new(),
            ));
        }
        let mut details = MetaData::new();
        let signal = (-20.0 - 70.0 * random()).floor();
        details.insert("signal".into(), json_number(signal));
        details.insert("upspeed".into(), json!(72.2));
        details.insert("downspeed".into(), json!(54));
        details.insert(
            "ips".into(),
            json!([
                "192.168.100.100",
                "fe80::1ff:fe23:4567:890a",
                "fdff:ffff:ffff:ffff:ffff:ffff:ffff:ffff"
            ]),
        );
        details.insert("frequency".into(), wifi_frequency::W2_4GHZ.into());
        if let Some(ssid) = &state.ssid {
            details.insert("ssid".into(), ssid.clone().into());
        }
        Ok(ValetudoWifiStatus::new(WifiState::Connected, details))
    }

    /// Takes the new network's name and is offline for ten seconds.
    async fn set_wifi_configuration(&self, config: ValetudoWifiConfiguration) -> CapResult {
        {
            let mut state = self.state.lock().unwrap();
            state.ssid = config.ssid;
            state.connected = false;
        }
        let state = self.state.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(10)).await;
            state.lock().unwrap().connected = true;
        });
        Ok(())
    }
}

fn random_rssi() -> f64 {
    -((random() * 100.0).round() + 10.0)
}

pub struct MockWifiScan;

#[async_trait::async_trait]
impl WifiScanCapability for MockWifiScan {
    /// Takes up to three seconds and now and then finds nothing at all.
    async fn scan(&self) -> CapResult<Vec<ValetudoWifiNetwork>> {
        let delay = (random() * 3000.0).round() as u64;
        tokio::time::sleep(Duration::from_millis(delay)).await;
        if random() > 0.78 {
            return Ok(Vec::new());
        }
        Ok(networks(random_rssi))
    }
}

fn networks(mut rssi: impl FnMut() -> f64) -> Vec<ValetudoWifiNetwork> {
    let mut signal = || Some(rssi());
    vec![
        ValetudoWifiNetwork::new("23:CF:D7:E0:54:5E", Some("SingleAP"), signal()),
        ValetudoWifiNetwork::new("2A:C4:FB:F5:EF:40", Some("MultiAP"), signal()),
        ValetudoWifiNetwork::new("AA:A2:21:E8:38:B6", Some("MultiAP"), signal()),
        ValetudoWifiNetwork::new(
            "72:87:8F:9D:F1:66",
            Some("ThirtyTwo_CharacterSSID_SendHelp"),
            signal(),
        ),
        ValetudoWifiNetwork::new("66:C6:C5:7D:96:88", Some("NoSignal"), None),
        ValetudoWifiNetwork::new("AE:02:EE:A8:00:7A", None, signal()),
        ValetudoWifiNetwork::new("24:77:AF:A3:BF:96", None, None),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::capabilities::testing;
    use valetudo_types::core::WifiCredentials;

    #[test]
    fn random_numbers_stay_in_range() {
        for _ in 0..1000 {
            let r = random();
            assert!((0.0..1.0).contains(&r), "{r}");
            let rssi = random_rssi();
            assert!((-110.0..=-10.0).contains(&rssi), "{rssi}");
        }
    }

    #[test]
    fn scan_results_have_the_original_shape() {
        let found = networks(|| -50.0);
        assert_eq!(found.len(), 7);
        assert_eq!(
            serde_json::to_string(&found[4..]).unwrap(),
            concat!(
                r#"[{"__class":"ValetudoWifiNetwork","metaData":{},"bssid":"66:C6:C5:7D:96:88","details":{"ssid":"NoSignal"}},"#,
                r#"{"__class":"ValetudoWifiNetwork","metaData":{},"bssid":"AE:02:EE:A8:00:7A","details":{"signal":-50}},"#,
                r#"{"__class":"ValetudoWifiNetwork","metaData":{},"bssid":"24:77:AF:A3:BF:96","details":{}}]"#
            )
        );
    }

    #[tokio::test]
    async fn reconfiguring_disconnects_for_a_while() {
        let core = testing::core();
        core.config.set("embedded", false.into());
        let cap = MockWifiConfiguration::new(core.clone());
        let status = cap.get_wifi_status().await.unwrap();
        assert_eq!(status.state, WifiState::Connected);
        assert_eq!(status.ssid(), Some("Valetudo Wi-Fi"));
        assert!((-90.0..=-20.0).contains(&status.signal().unwrap()));
        assert_eq!(
            status.details.keys().collect::<Vec<_>>(),
            ["signal", "upspeed", "downspeed", "ips", "frequency", "ssid"]
        );

        cap.set_wifi_configuration(ValetudoWifiConfiguration::new(
            Some("Other".into()),
            WifiCredentials::default(),
            false,
        ))
        .await
        .unwrap();
        assert_eq!(
            serde_json::to_string(&cap.get_wifi_status().await.unwrap()).unwrap(),
            r#"{"__class":"ValetudoWifiStatus","metaData":{},"state":"not_connected","details":{}}"#
        );

        core.config.set("embedded", true.into());
        assert_eq!(
            cap.get_wifi_status().await.unwrap_err(),
            CapabilityError::NotImplemented
        );
    }
}
