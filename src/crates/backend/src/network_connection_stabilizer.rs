//! Keeps the Wi-Fi connection alive by pinging the gateway now and then.
//! Some robots' Wi-Fi firmware drops a connection that sees no traffic.

use crate::config::Configuration;
use crate::{linux_tools, log_info};
use serde_json::Value as Json;
use std::sync::Mutex;
use std::time::Duration;
use tokio::task::JoinHandle;

const INTERVAL: Duration = Duration::from_secs(15 * 60);

pub struct NetworkConnectionStabilizer {
    task: Mutex<Option<JoinHandle<()>>>,
}

impl NetworkConnectionStabilizer {
    /// Starts pinging if this instance is embedded.
    pub fn new(config: &Configuration) -> Self {
        let task = (config.get("embedded") == Json::Bool(true)).then(|| {
            log_info!("Starting NetworkConnectionStabilizer");
            tokio::spawn(async {
                loop {
                    tokio::time::sleep(INTERVAL).await;
                    if let Some(gateway) = linux_tools::gateway_ip() {
                        // Whether the ping gets through does not matter.
                        let _ = tokio::task::spawn_blocking(move || {
                            std::process::Command::new("ping")
                                .args(["-c", "1", &gateway.to_string()])
                                .output()
                        })
                        .await;
                    }
                }
            })
        });
        Self {
            task: Mutex::new(task),
        }
    }

    pub async fn shutdown(&self) {
        if let Some(task) = self.task.lock().unwrap().take() {
            task.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_runs_when_embedded() {
        let path = std::env::temp_dir().join(format!(
            "valetudo-rs-stabilizer-{}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let config = Configuration::load(path);
        config.set("embedded", Json::Bool(false));
        let stabilizer = NetworkConnectionStabilizer::new(&config);
        assert!(stabilizer.task.lock().unwrap().is_none());
        stabilizer.shutdown().await;
    }
}
