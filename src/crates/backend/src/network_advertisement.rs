//! Makes the robot discoverable on the local network, via SSDP (UPnP) and
//! mDNS (Bonjour/zeroconf). Only an embedded instance advertises itself.

use crate::config::Configuration;
use crate::core::ValetudoRobot;
use crate::linux_tools::{self, InterfaceAddress};
use crate::mdns::{MdnsResponder, Service};
use crate::ssdp::SsdpServer;
use crate::valetudo_helper::ValetudoHelper;
use crate::{log_debug, log_info, log_warn, tools};
use serde_json::Value as Json;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::task::JoinHandle;
use valetudo_types::services::NetworkAdvertisementProperties;

const NETWORK_STATE_CHECK_INTERVAL: Duration = Duration::from_secs(30);

/// The host's addresses as one string, to notice when they change.
fn ip_address_fingerprint() -> String {
    let mut ips = tools::current_host_ip_addresses();
    ips.sort();
    ips.join(",")
}

/// The IPv4 addresses SSDP listens on: those of interfaces whose MAC does
/// not start with `00:00`.
pub fn ssdp_interfaces(addresses: &[InterfaceAddress]) -> Vec<Ipv4Addr> {
    addresses
        .iter()
        .filter(|a| !a.mac.starts_with("00:00"))
        .filter_map(|a| match a.address {
            IpAddr::V4(v4) => Some(v4),
            IpAddr::V6(_) => None,
        })
        .collect()
}

/// The addresses published for the mDNS host name: everything that is not
/// loopback and has a real MAC.
pub fn mdns_addresses(addresses: &[InterfaceAddress]) -> Vec<IpAddr> {
    addresses
        .iter()
        .filter(|a| !a.internal && a.mac != "00:00:00:00:00:00")
        .map(|a| a.address)
        .collect()
}

/// The interfaces mDNS joins its group on: the first IPv4 address of each.
pub fn mdns_interfaces(addresses: &[InterfaceAddress]) -> Vec<Ipv4Addr> {
    let mut seen: Vec<&str> = Vec::new();
    let mut out = Vec::new();
    for a in addresses {
        if let IpAddr::V4(v4) = a.address {
            if !seen.contains(&a.name.as_str()) {
                seen.push(&a.name);
                out.push(v4);
            }
        }
    }
    out
}

#[derive(Default)]
struct Running {
    ssdp: Option<SsdpServer>,
    mdns: Option<MdnsResponder>,
    network_state_check: Option<JoinHandle<()>>,
}

pub struct NetworkAdvertisementManager {
    config: Arc<Configuration>,
    robot: Arc<dyn ValetudoRobot>,
    valetudo_helper: Arc<ValetudoHelper>,
    webserver_port: u16,
    running: Mutex<Running>,
}

impl NetworkAdvertisementManager {
    /// Creates the manager and starts advertising if configured to.
    pub fn new(
        config: Arc<Configuration>,
        robot: Arc<dyn ValetudoRobot>,
        valetudo_helper: Arc<ValetudoHelper>,
    ) -> Arc<Self> {
        let webserver_port = config
            .get_path(&["webserver", "port"])
            .as_u64()
            .unwrap_or(80) as u16;
        let manager = Arc::new(Self {
            config: config.clone(),
            robot,
            valetudo_helper: valetudo_helper.clone(),
            webserver_port,
            running: Mutex::new(Running::default()),
        });

        let weak = Arc::downgrade(&manager);
        config.on_update(move |key| {
            if key == "networkAdvertisement" {
                if let Some(manager) = weak.upgrade() {
                    manager.restart_in_background();
                }
            }
        });
        let weak = Arc::downgrade(&manager);
        valetudo_helper.on_friendly_name_changed(move || {
            if let Some(manager) = weak.upgrade() {
                manager.restart_in_background();
            }
        });

        manager.set_up();
        manager
    }

    pub fn properties(&self) -> NetworkAdvertisementProperties {
        NetworkAdvertisementProperties {
            port: self.webserver_port,
            zeroconf_hostname: tools::zeroconf_hostname(),
        }
    }

    fn restart_in_background(self: &Arc<Self>) {
        let manager = self.clone();
        tokio::spawn(async move { manager.restart().await });
    }

    /// The services to publish: the web interface as `_http._tcp` and the
    /// instance itself as `_valetudo._tcp`, with the same TXT record.
    pub fn services(&self) -> Vec<Service> {
        let id = tools::human_readable_system_id();
        let mut txt = vec![
            ("id".to_string(), id.clone()),
            ("model".to_string(), self.robot.model_name()),
            ("manufacturer".to_string(), self.robot.manufacturer()),
            ("version".to_string(), tools::valetudo_version().to_string()),
        ];
        if self.valetudo_helper.has_friendly_name() {
            txt.push(("name".to_string(), self.valetudo_helper.friendly_name()));
        }
        [
            (format!("Valetudo {id} Web"), "http"),
            (format!("Valetudo {id}"), "valetudo"),
        ]
        .into_iter()
        .map(|(name, type_)| Service {
            name,
            type_: type_.to_string(),
            host: tools::zeroconf_hostname(),
            port: self.webserver_port,
            txt: txt.clone(),
        })
        .collect()
    }

    fn set_up(self: &Arc<Self>) {
        if self.config.get("embedded") != Json::Bool(true)
            || self.config.get_path(&["networkAdvertisement", "enabled"]) != Json::Bool(true)
        {
            return;
        }
        let addresses = linux_tools::interface_addresses();
        let ssdp = SsdpServer::start(self.webserver_port, ssdp_interfaces(&addresses))
            .map_err(|e| log_warn!("Error while starting SSDP/UPnP advertisement {e}"))
            .ok();

        log_info!(
            "Valetudo can be reached via: {}",
            tools::zeroconf_hostname()
        );
        let mdns = MdnsResponder::start(
            &self.services(),
            &mdns_addresses(&addresses),
            &mdns_interfaces(&addresses),
        )
        .map_err(|e| log_warn!("Error while starting Bonjour advertisement {e}"))
        .ok();

        let known = ip_address_fingerprint();
        let weak = Arc::downgrade(self);
        let network_state_check = tokio::spawn(async move {
            loop {
                tokio::time::sleep(NETWORK_STATE_CHECK_INTERVAL).await;
                if ip_address_fingerprint() == known {
                    continue;
                }
                log_info!("Network state changed");
                if let Some(manager) = weak.upgrade() {
                    // Restarting stops this task, so hand the work to another one.
                    manager.restart_in_background();
                }
                return;
            }
        });

        let previous = std::mem::replace(
            &mut *self.running.lock().unwrap(),
            Running {
                ssdp,
                mdns,
                network_state_check: Some(network_state_check),
            },
        );
        // Nothing should be running here; make sure of it.
        if let Some(task) = previous.network_state_check {
            task.abort();
        }
        if let Some(ssdp) = previous.ssdp {
            ssdp.stop();
        }
    }

    pub async fn shutdown(&self) {
        log_debug!("NetworkAdvertisementManager shutdown in progress...");
        let running = std::mem::take(&mut *self.running.lock().unwrap());
        if let Some(task) = running.network_state_check {
            task.abort();
        }
        if let Some(ssdp) = running.ssdp {
            ssdp.stop();
        }
        if let Some(mdns) = running.mdns {
            mdns.stop().await;
        }
        log_debug!("NetworkAdvertisementManager shutdown done");
    }

    pub async fn restart(self: &Arc<Self>) {
        log_info!("Restarting NetworkAdvertisementManager");
        self.shutdown().await;
        self.set_up();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::ValetudoEventStore;
    use crate::robots::mock::MockValetudoRobot;
    use serde_json::json;

    fn address(name: &str, ip: &str, mac: &str) -> InterfaceAddress {
        InterfaceAddress {
            name: name.into(),
            address: ip.parse().unwrap(),
            mac: mac.into(),
            internal: name == "lo",
        }
    }

    fn host() -> Vec<InterfaceAddress> {
        vec![
            address("lo", "127.0.0.1", "00:00:00:00:00:00"),
            address("lo", "::1", "00:00:00:00:00:00"),
            address("wlan0", "192.168.1.7", "b0:11:22:33:44:55"),
            address("wlan0", "192.168.1.8", "b0:11:22:33:44:55"),
            address("wlan0", "fe80::1", "b0:11:22:33:44:55"),
            address("usb0", "10.0.0.1", "00:00:aa:bb:cc:dd"),
        ]
    }

    #[test]
    fn interfaces_are_chosen_per_protocol() {
        let host = host();
        assert_eq!(
            ssdp_interfaces(&host),
            [
                "192.168.1.7".parse::<Ipv4Addr>().unwrap(),
                "192.168.1.8".parse().unwrap()
            ]
        );
        let published: Vec<String> = mdns_addresses(&host)
            .iter()
            .map(IpAddr::to_string)
            .collect();
        assert_eq!(
            published,
            ["192.168.1.7", "192.168.1.8", "fe80::1", "10.0.0.1"]
        );
        let joined: Vec<String> = mdns_interfaces(&host)
            .iter()
            .map(Ipv4Addr::to_string)
            .collect();
        assert_eq!(joined, ["127.0.0.1", "192.168.1.7", "10.0.0.1"]);
    }

    #[tokio::test]
    async fn nothing_is_advertised_unless_embedded_and_enabled() {
        let path =
            std::env::temp_dir().join(format!("valetudo-rs-netadv-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let config = Arc::new(Configuration::load(path));
        config.set("embedded", json!(false));
        config.set(
            "webserver",
            json!({"port": 8123, "basicAuth": {"enabled": false, "username": "", "password": ""}, "blockExternalAccess": true}),
        );
        config.set(
            "valetudo",
            json!({"customizations": {"friendlyName": "Robo"}}),
        );
        let robot = MockValetudoRobot::create(config.clone(), Arc::new(ValetudoEventStore::new()));
        let helper = ValetudoHelper::new(config.clone(), robot.clone());
        let manager = NetworkAdvertisementManager::new(config, robot, helper);

        {
            let running = manager.running.lock().unwrap();
            assert!(running.ssdp.is_none() && running.mdns.is_none());
            assert!(running.network_state_check.is_none());
        }
        let properties = manager.properties();
        assert_eq!(properties.port, 8123);
        assert_eq!(properties.zeroconf_hostname, tools::zeroconf_hostname());

        let services = manager.services();
        let id = tools::human_readable_system_id();
        assert_eq!(services[0].name, format!("Valetudo {id} Web"));
        assert_eq!(services[0].type_, "http");
        assert_eq!(services[1].name, format!("Valetudo {id}"));
        assert_eq!(services[1].type_, "valetudo");
        assert_eq!(services[1].port, 8123);
        let keys: Vec<&str> = services[1].txt.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["id", "model", "manufacturer", "version", "name"]);
        assert_eq!(services[1].txt[4].1, "Robo");
        manager.shutdown().await;
    }
}
