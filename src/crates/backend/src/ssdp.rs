//! A minimal SSDP (UPnP discovery) responder: just enough for the robot to
//! show up in the network view of Windows Explorer. IPv4 only.

use crate::{log_debug, log_warn, tools};
use socket2::{Domain, Protocol, Socket, Type};
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::task::JoinHandle;

pub const MULTICAST_ADDRESS: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
pub const MULTICAST_PORT: u16 = 1900;
/// Joining the group right after binding does not work reliably, so wait.
const MEMBERSHIP_DELAY: Duration = Duration::from_millis(2500);

/// A UDP socket bound to `port` on all IPv4 interfaces, with address reuse
/// so that other responders on the host can share the port.
pub(crate) fn bind_reusable(port: u16) -> std::io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_reuse_address(true)?;
    socket.set_nonblocking(true)?;
    socket.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)).into())?;
    UdpSocket::from_std(socket.into())
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// Whether a datagram is a search for UPnP root devices.
pub fn is_root_device_search(message: &[u8]) -> bool {
    contains(message, b"M-SEARCH") && contains(message, b"ST: upnp:rootdevice")
}

/// The answer to a root device search, pointing at the device description
/// served by the web server.
pub fn search_response(system_id: &str, version: &str, ip: &str, webserver_port: u16) -> String {
    [
        "HTTP/1.1 200 OK".to_string(),
        "ST: upnp:rootdevice".to_string(),
        format!("USN: uuid:{system_id}::upnp:rootdevice"),
        "CACHE-CONTROL: max-age=1800".to_string(),
        format!("SERVER: Valetudo/{version} UPnP/1.1"),
        format!("LOCATION: http://{ip}:{webserver_port}/_ssdp/valetudo.xml"),
        // The empty line at the end is required.
        String::new(),
        String::new(),
    ]
    .join("\r\n")
}

pub struct SsdpServer {
    task: JoinHandle<()>,
}

impl SsdpServer {
    /// Starts answering searches. `interfaces` are the IPv4 addresses to
    /// listen on; the first one is the address clients are sent to.
    pub fn start(webserver_port: u16, interfaces: Vec<Ipv4Addr>) -> std::io::Result<Self> {
        Self::start_on(MULTICAST_PORT, webserver_port, interfaces).map(|(server, _)| server)
    }

    /// Like [`start`](Self::start), listening on `port` (0 for any free
    /// one). Also returns the port in use.
    fn start_on(
        port: u16,
        webserver_port: u16,
        interfaces: Vec<Ipv4Addr>,
    ) -> std::io::Result<(Self, u16)> {
        let socket = bind_reusable(port)?;
        let port = socket.local_addr()?.port();
        log_debug!("SSDP: Socket bound to port {port}");
        let ip = interfaces
            .first()
            .map_or_else(|| "127.0.0.1".to_string(), Ipv4Addr::to_string);
        let task = tokio::spawn(async move {
            let join = tokio::time::sleep(MEMBERSHIP_DELAY);
            tokio::pin!(join);
            let mut joined = false;
            let mut buffer = [0u8; 2048];
            loop {
                tokio::select! {
                    () = &mut join, if !joined => {
                        joined = true;
                        for interface in &interfaces {
                            log_debug!("SSDP: Adding Multicast membership to {MULTICAST_ADDRESS} for {interface}");
                            if let Err(e) = socket.join_multicast_v4(MULTICAST_ADDRESS, *interface) {
                                log_warn!("SSDP: Error while adding Multicast membership to {MULTICAST_ADDRESS} for {interface} {e}");
                            }
                        }
                        if let Err(e) = socket.set_multicast_ttl_v4(4) {
                            log_warn!("SSDP: Socket error {e}");
                        }
                    }
                    received = socket.recv_from(&mut buffer) => match received {
                        Ok((length, from)) => {
                            if is_root_device_search(&buffer[..length]) {
                                log_debug!("SSDP: Received M-SEARCH request for upnp:rootdevice from {from}");
                                let response = search_response(
                                    tools::system_id(),
                                    tools::valetudo_version(),
                                    &ip,
                                    webserver_port,
                                );
                                let _ = socket.send_to(response.as_bytes(), from).await;
                            }
                        }
                        Err(e) => {
                            log_warn!("SSDP: Socket error {e}");
                            tokio::time::sleep(Duration::from_secs(1)).await;
                        }
                    }
                }
            }
        });
        Ok((Self { task }, port))
    }

    pub fn stop(self) {
        self.task.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_root_device_searches_are_answered() {
        let search = b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: upnp:rootdevice\r\n\r\n";
        assert!(is_root_device_search(search));
        assert!(!is_root_device_search(
            b"M-SEARCH * HTTP/1.1\r\nST: ssdp:all\r\n\r\n"
        ));
        assert!(!is_root_device_search(
            b"NOTIFY * HTTP/1.1\r\nNT: upnp:rootdevice\r\n\r\n"
        ));
        assert!(!is_root_device_search(b""));
    }

    #[test]
    fn response_points_at_the_device_description() {
        assert_eq!(
            search_response("0000-1111", "2026.10.0", "192.168.1.7", 80),
            "HTTP/1.1 200 OK\r\n\
             ST: upnp:rootdevice\r\n\
             USN: uuid:0000-1111::upnp:rootdevice\r\n\
             CACHE-CONTROL: max-age=1800\r\n\
             SERVER: Valetudo/2026.10.0 UPnP/1.1\r\n\
             LOCATION: http://192.168.1.7:80/_ssdp/valetudo.xml\r\n\
             \r\n"
        );
    }

    #[tokio::test]
    async fn a_search_is_answered_over_udp() {
        // Loopback only: no interfaces, so no multicast group is joined.
        let (server, port) = SsdpServer::start_on(0, 8123, Vec::new()).unwrap();
        let client = UdpSocket::bind(("127.0.0.1", 0)).await.unwrap();
        client
            .send_to(b"NOTIFY * HTTP/1.1\r\n\r\n", ("127.0.0.1", port))
            .await
            .unwrap();
        client
            .send_to(
                b"M-SEARCH * HTTP/1.1\r\nST: upnp:rootdevice\r\n\r\n",
                ("127.0.0.1", port),
            )
            .await
            .unwrap();
        let mut buffer = [0u8; 1024];
        let (length, _) =
            tokio::time::timeout(Duration::from_secs(5), client.recv_from(&mut buffer))
                .await
                .unwrap()
                .unwrap();
        // The one answer is the one to the search.
        assert_eq!(
            String::from_utf8_lossy(&buffer[..length]),
            search_response(
                tools::system_id(),
                tools::valetudo_version(),
                "127.0.0.1",
                8123
            )
        );
        server.stop();
    }
}
