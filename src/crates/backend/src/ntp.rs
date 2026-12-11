//! The NTP client: asks a time server for the time and sets the robot's
//! clock, which has no battery-backed RTC to keep it.

use crate::config::Configuration;
use crate::{linux_tools, log_debug, log_info, log_warn, logger, tools};
use serde_json::Value as Json;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use time::OffsetDateTime;
use tokio::net::UdpSocket;
use tokio::task::JoinHandle;
use valetudo_types::services::{NtpClientErrorType, NtpClientState, NtpClientStateCommon};

pub const PACKET_LENGTH: usize = 48;
/// Seconds between the NTP epoch (1900) and the Unix epoch (1970).
const NTP_UNIX_OFFSET: i64 = 2_208_988_800;
const BASE_RETRY_WAIT: Duration = Duration::from_secs(60);
const MAX_RETRY_WAIT: Duration = Duration::from_secs(8 * 60 * 60);
/// How long after startup the first sync happens.
const STARTUP_DELAY: Duration = Duration::from_secs(10);

/// An SNTP client request: no leap warning, version 3, mode 3 (client).
pub fn request_packet() -> [u8; PACKET_LENGTH] {
    let mut packet = [0u8; PACKET_LENGTH];
    packet[0] = 0x1b;
    packet
}

/// The server's transmit timestamp as milliseconds since the Unix epoch, or
/// `None` when the packet is too short to hold one.
pub fn parse_response(packet: &[u8]) -> Option<i64> {
    let field = |at: usize| {
        packet
            .get(at..at + 4)
            .and_then(|b| <[u8; 4]>::try_from(b).ok())
            .map(u32::from_be_bytes)
    };
    let (seconds, fraction) = (i64::from(field(40)?), i64::from(field(44)?));
    // Seconds wrap around in 2036. A value from before 1968 belongs to the next era.
    let era = if seconds < 0x7c55_8180 { 1i64 << 32 } else { 0 };
    Some((seconds + era - NTP_UNIX_OFFSET) * 1000 + ((fraction * 1000) >> 32))
}

/// A failed sync: how to classify it and what to tell the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncError {
    pub type_: NtpClientErrorType,
    pub message: String,
}

impl SyncError {
    fn new(type_: NtpClientErrorType, message: impl Into<String>) -> Self {
        Self {
            type_,
            message: message.into(),
        }
    }

    fn lookup(server: &str, error: &std::io::Error) -> Self {
        // The resolver reports failures as text only.
        if error.to_string().contains("Temporary failure") {
            Self::new(
                NtpClientErrorType::Transient,
                format!("getaddrinfo EAI_AGAIN {server}"),
            )
        } else {
            Self::new(
                NtpClientErrorType::NameResolution,
                format!("getaddrinfo ENOTFOUND {server}"),
            )
        }
    }

    fn io(error: &std::io::Error) -> Self {
        use std::io::ErrorKind as K;
        let type_ = match error.kind() {
            K::NetworkUnreachable
            | K::NetworkDown
            | K::WouldBlock
            | K::ConnectionAborted
            | K::ConnectionReset
            | K::BrokenPipe => NtpClientErrorType::Transient,
            _ => NtpClientErrorType::Unknown,
        };
        Self::new(type_, error.to_string())
    }
}

async fn query(server: &str, port: u16) -> Result<i64, SyncError> {
    let address: SocketAddr = tokio::net::lookup_host((server, port))
        .await
        .map_err(|e| SyncError::lookup(server, &e))?
        .find(SocketAddr::is_ipv4)
        .ok_or_else(|| {
            SyncError::new(
                NtpClientErrorType::NameResolution,
                format!("getaddrinfo ENOTFOUND {server}"),
            )
        })?;
    let socket = UdpSocket::bind(("0.0.0.0", 0))
        .await
        .map_err(|e| SyncError::io(&e))?;
    socket
        .send_to(&request_packet(), address)
        .await
        .map_err(|e| SyncError::io(&e))?;
    let mut buffer = [0u8; 512];
    let (length, _) = socket
        .recv_from(&mut buffer)
        .await
        .map_err(|e| SyncError::io(&e))?;
    parse_response(&buffer[..length]).ok_or_else(|| {
        SyncError::new(
            NtpClientErrorType::Unknown,
            format!("Received NTP response from {server}:{port} is too short: {length}"),
        )
    })
}

/// Asks `server` for the current time (milliseconds since the Unix epoch).
pub async fn get_network_time(
    server: &str,
    port: u16,
    timeout: Duration,
) -> Result<i64, SyncError> {
    match tokio::time::timeout(timeout, query(server, port)).await {
        Ok(result) => result,
        Err(_) => Err(SyncError::new(
            NtpClientErrorType::Connection,
            format!("Timeout waiting for NTP response from {server}:{port}"),
        )),
    }
}

/// Sets the system clock, or says why it could not.
pub type TimeSetter = Arc<dyn Fn(OffsetDateTime) -> Result<(), String> + Send + Sync>;

fn common() -> NtpClientStateCommon {
    NtpClientStateCommon {
        meta_data: Default::default(),
        timestamp: logger::iso_now(),
    }
}

pub struct NtpClient {
    config: Arc<Configuration>,
    state: Mutex<NtpClientState>,
    /// The task that polls now and then, or waits to start doing so.
    task: Mutex<Option<JoinHandle<()>>>,
    set_time: TimeSetter,
}

impl NtpClient {
    /// Creates the client. It starts working ten seconds later and whenever
    /// its configuration changes.
    pub fn new(config: Arc<Configuration>) -> Arc<Self> {
        Self::with_time_setter(config, Arc::new(linux_tools::set_time))
    }

    pub fn with_time_setter(config: Arc<Configuration>, set_time: TimeSetter) -> Arc<Self> {
        let state = if config.get_path(&["ntpClient", "enabled"]) == Json::Bool(true) {
            NtpClientState::Enabled { common: common() }
        } else {
            NtpClientState::Disabled { common: common() }
        };
        let client = Arc::new(Self {
            config: config.clone(),
            state: Mutex::new(state),
            task: Mutex::new(None),
            set_time,
        });
        let weak = Arc::downgrade(&client);
        config.on_update(move |key| {
            if key == "ntpClient" {
                if let Some(client) = weak.upgrade() {
                    client.reconfigure();
                }
            }
        });
        let delayed = client.clone();
        client.replace_task(Some(tokio::spawn(async move {
            tokio::time::sleep(STARTUP_DELAY).await;
            delayed.start();
        })));
        client
    }

    pub fn state(&self) -> NtpClientState {
        self.state.lock().unwrap().clone()
    }

    pub fn is_synced(&self) -> bool {
        matches!(*self.state.lock().unwrap(), NtpClientState::Synced { .. })
    }

    fn set_state(&self, state: NtpClientState) {
        *self.state.lock().unwrap() = state;
    }

    fn replace_task(&self, task: Option<JoinHandle<()>>) {
        if let Some(old) = std::mem::replace(&mut *self.task.lock().unwrap(), task) {
            old.abort();
        }
    }

    /// Applies the configuration: stops what is running and, if enabled and
    /// embedded, starts syncing.
    pub fn reconfigure(self: &Arc<Self>) {
        self.replace_task(None);
        self.start();
    }

    fn start(self: &Arc<Self>) {
        if self.config.get_path(&["ntpClient", "enabled"]) != Json::Bool(true) {
            self.set_state(NtpClientState::Disabled { common: common() });
            return;
        }
        self.set_state(NtpClientState::Enabled { common: common() });
        if self.config.get("embedded") == Json::Bool(true) {
            let client = self.clone();
            // The caller may be the startup task itself, so the handle is only
            // stored, never used to abort here.
            *self.task.lock().unwrap() = Some(tokio::spawn(async move {
                let mut retry_wait = BASE_RETRY_WAIT;
                loop {
                    let wait = match client.poll_time().await {
                        Ok(interval) => {
                            retry_wait = BASE_RETRY_WAIT;
                            interval
                        }
                        Err(()) => {
                            let wait = retry_wait;
                            log_debug!("Next NTP sync attempt in {}ms", wait.as_millis());
                            retry_wait = (retry_wait * 2).min(MAX_RETRY_WAIT);
                            wait
                        }
                    };
                    tokio::time::sleep(wait).await;
                }
            }));
        }
    }

    /// One sync. Returns how long to wait until the next one; on failure the
    /// state holds the error.
    async fn poll_time(&self) -> Result<Duration, ()> {
        let ntp = self.config.get("ntpClient");
        let number = |key: &str| ntp.get(key).and_then(Json::as_u64).unwrap_or(0);
        let server = ntp.get("server").and_then(Json::as_str).unwrap_or_default();
        let (port, timeout, interval) = (number("port"), number("timeout"), number("interval"));
        log_debug!(
            "Starting NTP Query for {{ server: '{server}', port: {port}, timeout: {timeout} }}"
        );
        let result = get_network_time(server, port as u16, Duration::from_millis(timeout))
            .await
            .and_then(|ntp_time| {
                let pre_sync_time = tools::now_ms();
                let date =
                    OffsetDateTime::from_unix_timestamp_nanos(i128::from(ntp_time) * 1_000_000)
                        .map_err(|e| SyncError::new(NtpClientErrorType::Unknown, e.to_string()))?;
                log_debug!("Got Time from NTP Server: {}", logger::iso(date));
                self.apply_time(date)?;
                Ok(ntp_time - pre_sync_time)
            });
        match result {
            Ok(offset) => {
                self.set_state(NtpClientState::Synced {
                    common: common(),
                    offset,
                });
                log_debug!("Next NTP sync in {interval}ms");
                Ok(Duration::from_millis(interval))
            }
            Err(error) => {
                let line = format!(
                    "{} error during time sync: {}",
                    tools::capitalize(error.type_.as_str()),
                    error.message
                );
                if error.type_ == NtpClientErrorType::Transient {
                    log_debug!("{line}");
                } else {
                    log_warn!("{line}");
                }
                self.set_state(NtpClientState::Error {
                    common: common(),
                    type_: error.type_,
                    message: error.message,
                });
                Err(())
            }
        }
    }

    /// Sets the clock, which only an embedded instance may do.
    fn apply_time(&self, date: OffsetDateTime) -> Result<(), SyncError> {
        if self.config.get("embedded") == Json::Bool(true) {
            (self.set_time)(date)
                .map_err(|output| SyncError::new(NtpClientErrorType::Persisting, output))?;
            log_info!(
                "Successfully set the robot time via NTP to {}",
                logger::iso(date)
            );
        } else {
            log_warn!("Cannot set the time. We are not embedded.");
        }
        Ok(())
    }

    pub async fn shutdown(&self) {
        log_debug!("NTPClient shutdown in progress...");
        self.replace_task(None);
        log_debug!("NTPClient shutdown done");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A response whose transmit timestamp is `unix_ms`.
    fn response(unix_ms: i64) -> [u8; PACKET_LENGTH] {
        let mut packet = [0u8; PACKET_LENGTH];
        packet[0] = 0x1c;
        let seconds = (unix_ms / 1000 + NTP_UNIX_OFFSET) as u32;
        let fraction = (((unix_ms % 1000) << 32) / 1000) as u32;
        packet[40..44].copy_from_slice(&seconds.to_be_bytes());
        packet[44..48].copy_from_slice(&fraction.to_be_bytes());
        packet
    }

    /// A server answering each request with `reply`, on a local port.
    async fn fake_server(reply: Vec<u8>) -> u16 {
        let socket = UdpSocket::bind(("127.0.0.1", 0)).await.unwrap();
        let port = socket.local_addr().unwrap().port();
        tokio::spawn(async move {
            let mut buffer = [0u8; 64];
            while let Ok((length, from)) = socket.recv_from(&mut buffer).await {
                assert_eq!(buffer[..length], request_packet());
                let _ = socket.send_to(&reply, from).await;
            }
        });
        port
    }

    fn config(name: &str, embedded: bool, port: u16) -> Arc<Configuration> {
        let path = std::env::temp_dir().join(format!(
            "valetudo-rs-ntp-{}-{name}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let config = Configuration::load(path);
        config.set("embedded", json!(embedded));
        config.set(
            "ntpClient",
            json!({"enabled": true, "server": "127.0.0.1", "port": port, "interval": 3_600_000, "timeout": 200}),
        );
        Arc::new(config)
    }

    #[test]
    fn request_is_a_version_3_client_packet() {
        let packet = request_packet();
        assert_eq!(packet.len(), 48);
        assert_eq!(packet[0] >> 6, 0, "leap indicator");
        assert_eq!((packet[0] >> 3) & 0b111, 3, "version");
        assert_eq!(packet[0] & 0b111, 3, "mode");
        assert!(packet[1..].iter().all(|b| *b == 0));
    }

    #[test]
    fn transmit_timestamp_is_decoded() {
        // 2026-12-10T12:00:00.500Z
        let unix_ms = 1_796_904_000_500;
        assert_eq!(parse_response(&response(unix_ms)), Some(unix_ms));
        // The NTP epoch itself falls into the next era, in 2036.
        let epoch = [0u8; PACKET_LENGTH];
        assert_eq!(
            parse_response(&epoch),
            Some(((1i64 << 32) - NTP_UNIX_OFFSET) * 1000)
        );
        assert_eq!(parse_response(&[0u8; 47]), None);
        assert_eq!(parse_response(&[]), None);
    }

    #[tokio::test]
    async fn time_is_fetched_from_a_server() {
        let port = fake_server(response(1_796_904_000_500).to_vec()).await;
        let time = get_network_time("127.0.0.1", port, Duration::from_secs(2)).await;
        assert_eq!(time, Ok(1_796_904_000_500));
    }

    #[tokio::test]
    async fn failures_are_classified() {
        let short = fake_server(vec![0u8; 12]).await;
        let error = get_network_time("127.0.0.1", short, Duration::from_secs(2))
            .await
            .unwrap_err();
        assert_eq!(error.type_, NtpClientErrorType::Unknown);
        assert_eq!(
            error.message,
            format!("Received NTP response from 127.0.0.1:{short} is too short: 12")
        );

        // Nobody answers on this port.
        let silent = UdpSocket::bind(("127.0.0.1", 0)).await.unwrap();
        let port = silent.local_addr().unwrap().port();
        let error = get_network_time("127.0.0.1", port, Duration::from_millis(50))
            .await
            .unwrap_err();
        assert_eq!(error.type_, NtpClientErrorType::Connection);
        assert_eq!(
            error.message,
            format!("Timeout waiting for NTP response from 127.0.0.1:{port}")
        );

        let refused = std::io::Error::from(std::io::ErrorKind::ConnectionReset);
        assert_eq!(SyncError::io(&refused).type_, NtpClientErrorType::Transient);
        let denied = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        assert_eq!(SyncError::io(&denied).type_, NtpClientErrorType::Unknown);
        let again = std::io::Error::other(
            "failed to lookup address information: Temporary failure in name resolution",
        );
        assert_eq!(
            SyncError::lookup("pool", &again),
            SyncError::new(NtpClientErrorType::Transient, "getaddrinfo EAI_AGAIN pool")
        );
        let unknown = std::io::Error::other(
            "failed to lookup address information: Name or service not known",
        );
        assert_eq!(
            SyncError::lookup("pool", &unknown),
            SyncError::new(
                NtpClientErrorType::NameResolution,
                "getaddrinfo ENOTFOUND pool"
            )
        );
    }

    #[tokio::test]
    async fn a_sync_sets_the_clock_through_the_setter_only() {
        let port = fake_server(response(1_796_904_000_500).to_vec()).await;
        let seen = Arc::new(Mutex::new(Vec::new()));
        let record = seen.clone();
        let client = NtpClient::with_time_setter(
            config("sync", true, port),
            Arc::new(move |date| {
                record.lock().unwrap().push(logger::iso(date));
                Ok(())
            }),
        );
        assert!(matches!(client.state(), NtpClientState::Enabled { .. }));
        assert_eq!(client.poll_time().await, Ok(Duration::from_secs(3600)));
        assert_eq!(*seen.lock().unwrap(), vec!["2026-12-10T12:00:00.500Z"]);
        assert!(client.is_synced());
        client.shutdown().await;
    }

    #[tokio::test]
    async fn a_failing_clock_is_a_persisting_error() {
        let port = fake_server(response(1_796_904_000_500).to_vec()).await;
        let client = NtpClient::with_time_setter(
            config("persisting", true, port),
            Arc::new(|_| Err(" date: can't set date: Operation not permitted".into())),
        );
        assert_eq!(client.poll_time().await, Err(()));
        let NtpClientState::Error { type_, message, .. } = client.state() else {
            panic!("expected an error state");
        };
        assert_eq!(type_, NtpClientErrorType::Persisting);
        assert_eq!(message, " date: can't set date: Operation not permitted");
        client.shutdown().await;
    }

    #[tokio::test]
    async fn configuration_changes_are_applied() {
        let setter: TimeSetter = Arc::new(|_| panic!("the clock must not be touched"));
        let config = config("reconfigure", false, 9);
        let client = NtpClient::with_time_setter(config.clone(), setter);
        let mut ntp = config.get("ntpClient");
        ntp["enabled"] = json!(false);
        config.set("ntpClient", ntp.clone());
        assert!(matches!(client.state(), NtpClientState::Disabled { .. }));
        ntp["enabled"] = json!(true);
        config.set("ntpClient", ntp);
        // Not embedded: enabled, but nothing is polled.
        assert!(matches!(client.state(), NtpClientState::Enabled { .. }));
        assert!(client.task.lock().unwrap().is_none());
        client.shutdown().await;
    }
}
