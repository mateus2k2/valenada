//! The connection to the broker.
//!
//! `rumqttc` moves packets; this module adds what the controller expects of
//! a client: publishes, subscriptions and unsubscriptions that complete when
//! the broker has acknowledged them, events for connect, message, error and
//! close, and reconnecting every few seconds.
//!
//! Every connection attempt gets a fresh `rumqttc` client. The session
//! (`clean_session` off) lives on the broker, which keeps the subscriptions
//! and queues QoS 1 commands while the robot is away; whatever was not
//! acknowledged when a connection broke is published again by the controller
//! once it is back.

use super::common::QoS;
use rumqttc::{AsyncClient, ConnectionError, Event, LastWill, MqttOptions, Outgoing, Packet};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

/// How long to wait before trying to connect again.
const RECONNECT_PERIOD: Duration = Duration::from_secs(3);
const KEEP_ALIVE: Duration = Duration::from_secs(60);
/// How long a clean disconnect may take before the connection is dropped.
const DISCONNECT_TIMEOUT: Duration = Duration::from_millis(1500);
/// Commands are small; maps are not.
const MAX_INCOMING_PACKET_SIZE: usize = 256 * 1024;
const MAX_OUTGOING_PACKET_SIZE: usize = 256 * 1024 * 1024;
/// Requests queued towards the connection before senders have to wait.
const REQUEST_QUEUE: usize = 32;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TlsOptions {
    /// PEM; the Mozilla roots are used when empty.
    pub ca: String,
    pub ignore_certificate_errors: bool,
    /// PEM certificate chain and key.
    pub client_certificate: Option<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectOptions {
    pub client_id: String,
    pub host: String,
    pub port: u16,
    pub tls: Option<TlsOptions>,
    /// User name and password.
    pub credentials: Option<(String, String)>,
    /// Topic and payload the broker publishes (retained, QoS 1) if the
    /// connection is lost.
    pub will: (String, String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientError {
    /// The client is being shut down.
    Disconnecting,
    /// There is no connection, or it broke before the broker answered.
    ConnectionClosed,
    Other(String),
}

impl ClientError {
    /// Whether the error only says that the connection is going or gone,
    /// which callers expect and do not report.
    pub fn is_disconnect(&self) -> bool {
        matches!(self, Self::Disconnecting | Self::ConnectionClosed)
    }
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Disconnecting => f.write_str("client disconnecting"),
            Self::ConnectionClosed => f.write_str("connection closed"),
            Self::Other(message) => f.write_str(message),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ClientEvent {
    /// The broker accepted the connection.
    Connect,
    Message {
        topic: String,
        payload: Vec<u8>,
        retain: bool,
        /// The size of the packet without its fixed header.
        length: usize,
    },
    Error(String),
    /// About to try connecting again.
    Reconnect,
    /// The connection ended, or an attempt to connect failed.
    Close,
}

type Waiter = oneshot::Sender<Result<(), ClientError>>;

/// Who waits for which acknowledgement. Requests of one kind reach the wire
/// in the order they were made, so the packet id the connection reports for
/// an outgoing packet belongs to the oldest waiter of that kind.
#[derive(Default)]
struct Waiters {
    /// Publishes not written yet, with their payload sizes.
    publishes: VecDeque<(usize, Waiter)>,
    subscribes: VecDeque<Waiter>,
    unsubscribes: VecDeque<Waiter>,
    publish_acks: HashMap<u16, Waiter>,
    subscribe_acks: HashMap<u16, Waiter>,
    unsubscribe_acks: HashMap<u16, Waiter>,
}

struct Shared {
    connected: AtomicBool,
    reconnecting: AtomicBool,
    disconnecting: AtomicBool,
    reconnect: AtomicBool,
    /// Bytes of payload handed over but not written to the socket yet.
    buffered: AtomicUsize,
    /// The client of the current connection attempt. Held while a request is
    /// queued, which keeps requests and their waiters in the same order.
    link: tokio::sync::Mutex<Option<AsyncClient>>,
    waiters: Mutex<Waiters>,
}

impl Shared {
    fn done(waiter: Option<Waiter>) {
        if let Some(waiter) = waiter {
            let _ = waiter.send(Ok(()));
        }
    }

    /// Books an outgoing or incoming packet against the waiters.
    fn on_event(&self, event: &Event) {
        let mut waiters = self.waiters.lock().unwrap();
        match event {
            Event::Outgoing(Outgoing::Publish(pkid)) => {
                if let Some((size, waiter)) = waiters.publishes.pop_front() {
                    self.buffered.fetch_sub(size, Ordering::SeqCst);
                    if *pkid == 0 {
                        // QoS 0: written is all there is to wait for.
                        Self::done(Some(waiter));
                    } else {
                        waiters.publish_acks.insert(*pkid, waiter);
                    }
                }
            }
            Event::Outgoing(Outgoing::Subscribe(pkid)) => {
                if let Some(waiter) = waiters.subscribes.pop_front() {
                    waiters.subscribe_acks.insert(*pkid, waiter);
                }
            }
            Event::Outgoing(Outgoing::Unsubscribe(pkid)) => {
                if let Some(waiter) = waiters.unsubscribes.pop_front() {
                    waiters.unsubscribe_acks.insert(*pkid, waiter);
                }
            }
            Event::Incoming(Packet::PubAck(ack)) => {
                Self::done(waiters.publish_acks.remove(&ack.pkid));
            }
            Event::Incoming(Packet::SubAck(ack)) => {
                Self::done(waiters.subscribe_acks.remove(&ack.pkid));
            }
            Event::Incoming(Packet::UnsubAck(ack)) => {
                Self::done(waiters.unsubscribe_acks.remove(&ack.pkid));
            }
            _ => {}
        }
    }

    /// Forgets the connection: everyone still waiting learns that it closed.
    fn reset(&self) {
        self.connected.store(false, Ordering::SeqCst);
        self.buffered.store(0, Ordering::SeqCst);
        // Dropping the senders completes the waiters with "connection closed".
        *self.waiters.lock().unwrap() = Waiters::default();
    }
}

pub struct MqttClient {
    shared: Arc<Shared>,
    task: Mutex<Option<JoinHandle<()>>>,
}

#[cfg(feature = "mqtt-tls")]
fn transport(tls: &TlsOptions) -> Result<rumqttc::Transport, String> {
    Ok(rumqttc::Transport::tls_with_config(
        rumqttc::TlsConfiguration::Rustls(super::tls::client_config(tls)?),
    ))
}

#[cfg(not(feature = "mqtt-tls"))]
fn transport(_tls: &TlsOptions) -> Result<rumqttc::Transport, String> {
    Err("This build has no support for MQTT over TLS".into())
}

fn mqtt_options(options: &ConnectOptions) -> Result<MqttOptions, String> {
    let mut mqtt = MqttOptions::new(&options.client_id, &options.host, options.port);
    mqtt.set_keep_alive(KEEP_ALIVE);
    // The broker keeps subscriptions and QoS 1 commands across connections,
    // which helps on flaky Wi-Fi.
    mqtt.set_clean_session(false);
    mqtt.set_max_packet_size(MAX_INCOMING_PACKET_SIZE, MAX_OUTGOING_PACKET_SIZE);
    mqtt.set_last_will(LastWill::new(
        &options.will.0,
        options.will.1.as_bytes(),
        QoS::AtLeastOnce,
        true,
    ));
    if let Some((username, password)) = &options.credentials {
        mqtt.set_credentials(username, password);
    }
    if let Some(tls) = &options.tls {
        mqtt.set_transport(transport(tls)?);
    }
    Ok(mqtt)
}

/// Whether a connection ended because the broker went away, as opposed to
/// something going wrong.
fn closed_by_peer(error: &ConnectionError) -> bool {
    use rumqttc::StateError;
    match error {
        ConnectionError::MqttState(StateError::ConnectionAborted) => true,
        ConnectionError::MqttState(StateError::Io(e)) | ConnectionError::Io(e) => matches!(
            e.kind(),
            std::io::ErrorKind::ConnectionAborted | std::io::ErrorKind::UnexpectedEof
        ),
        _ => false,
    }
}

/// The size of a publish packet without its fixed header.
fn remaining_length(topic: &str, payload: &[u8], qos: QoS) -> usize {
    2 + topic.len() + if qos == QoS::AtMostOnce { 0 } else { 2 } + payload.len()
}

/// Runs one connection after the other until told to stop.
async fn run(
    shared: Arc<Shared>,
    options: ConnectOptions,
    events: mpsc::UnboundedSender<ClientEvent>,
) {
    let send = |event| {
        let _ = events.send(event);
    };
    loop {
        match mqtt_options(&options) {
            Ok(mqtt) => {
                let (client, mut eventloop) = AsyncClient::new(mqtt, REQUEST_QUEUE);
                *shared.link.lock().await = Some(client);
                loop {
                    match eventloop.poll().await {
                        Ok(event) => {
                            shared.on_event(&event);
                            match event {
                                Event::Incoming(Packet::ConnAck(_)) => {
                                    shared.reconnecting.store(false, Ordering::SeqCst);
                                    shared.connected.store(true, Ordering::SeqCst);
                                    send(ClientEvent::Connect);
                                }
                                Event::Incoming(Packet::Publish(publish)) => {
                                    send(ClientEvent::Message {
                                        length: remaining_length(
                                            &publish.topic,
                                            &publish.payload,
                                            publish.qos,
                                        ),
                                        topic: publish.topic,
                                        payload: publish.payload.to_vec(),
                                        retain: publish.retain,
                                    });
                                }
                                Event::Outgoing(Outgoing::Disconnect) => break,
                                _ => {}
                            }
                        }
                        Err(error) => {
                            if !closed_by_peer(&error) {
                                send(ClientEvent::Error(error.to_string()));
                            }
                            break;
                        }
                    }
                }
                // The event loop goes first: a sender waiting for room in its
                // queue then fails instead of holding the link forever.
                drop(eventloop);
                *shared.link.lock().await = None;
            }
            Err(error) => send(ClientEvent::Error(error)),
        }
        shared.reset();
        let again = shared.reconnect.load(Ordering::SeqCst);
        if again {
            shared.reconnecting.store(true, Ordering::SeqCst);
        }
        send(ClientEvent::Close);
        if !again {
            break;
        }
        tokio::time::sleep(RECONNECT_PERIOD).await;
        if !shared.reconnect.load(Ordering::SeqCst) {
            shared.reconnecting.store(false, Ordering::SeqCst);
            break;
        }
        send(ClientEvent::Reconnect);
    }
}

impl MqttClient {
    /// Starts connecting. Must be called inside the tokio runtime.
    pub fn connect(options: ConnectOptions) -> (Arc<Self>, mpsc::UnboundedReceiver<ClientEvent>) {
        let (events, receiver) = mpsc::unbounded_channel();
        let shared = Arc::new(Shared {
            connected: AtomicBool::new(false),
            reconnecting: AtomicBool::new(false),
            disconnecting: AtomicBool::new(false),
            reconnect: AtomicBool::new(true),
            buffered: AtomicUsize::new(0),
            link: tokio::sync::Mutex::new(None),
            waiters: Mutex::new(Waiters::default()),
        });
        let task = tokio::spawn(run(shared.clone(), options, events));
        let client = Arc::new(Self {
            shared,
            task: Mutex::new(Some(task)),
        });
        (client, receiver)
    }

    /// Connected and not on the way out.
    pub fn is_connected(&self) -> bool {
        self.shared.connected.load(Ordering::SeqCst)
            && !self.shared.disconnecting.load(Ordering::SeqCst)
    }

    pub fn is_reconnecting(&self) -> bool {
        self.shared.reconnecting.load(Ordering::SeqCst)
    }

    /// Payload bytes waiting to be written to the socket.
    pub fn buffered_bytes(&self) -> usize {
        self.shared.buffered.load(Ordering::SeqCst)
    }

    /// Stops reconnecting after the current connection ends.
    pub fn disable_reconnect(&self) {
        self.shared.reconnect.store(false, Ordering::SeqCst);
    }

    /// Queues a request made by `send` and waits until the broker has
    /// acknowledged it.
    async fn request<F, Fut>(
        &self,
        enqueue: impl FnOnce(&mut Waiters, Waiter),
        withdraw: impl FnOnce(&mut Waiters),
        send: F,
    ) -> Result<(), ClientError>
    where
        F: FnOnce(AsyncClient) -> Fut,
        Fut: std::future::Future<Output = Result<(), rumqttc::ClientError>>,
    {
        let (waiter, done) = oneshot::channel();
        {
            let link = self.shared.link.lock().await;
            if self.shared.disconnecting.load(Ordering::SeqCst) {
                return Err(ClientError::Disconnecting);
            }
            let client = match link.as_ref() {
                Some(client) if self.shared.connected.load(Ordering::SeqCst) => client.clone(),
                _ => return Err(ClientError::ConnectionClosed),
            };
            enqueue(&mut self.shared.waiters.lock().unwrap(), waiter);
            if send(client).await.is_err() {
                withdraw(&mut self.shared.waiters.lock().unwrap());
                return Err(ClientError::ConnectionClosed);
            }
        }
        done.await.unwrap_or(Err(ClientError::ConnectionClosed))
    }

    /// Publishes and waits for the broker's acknowledgement (QoS 1) or for
    /// the packet to be written (QoS 0).
    pub async fn publish(
        &self,
        topic: &str,
        payload: Vec<u8>,
        qos: QoS,
        retain: bool,
    ) -> Result<(), ClientError> {
        let size = payload.len();
        let shared = &self.shared;
        self.request(
            |waiters, waiter| {
                shared.buffered.fetch_add(size, Ordering::SeqCst);
                waiters.publishes.push_back((size, waiter));
            },
            |waiters| {
                if waiters.publishes.pop_back().is_some() {
                    shared.buffered.fetch_sub(size, Ordering::SeqCst);
                }
            },
            |client| async move { client.publish(topic, qos, retain, payload).await },
        )
        .await
    }

    /// Subscribes with QoS 1 and waits for the broker's acknowledgement.
    pub async fn subscribe(&self, topic: &str) -> Result<(), ClientError> {
        self.request(
            |waiters, waiter| waiters.subscribes.push_back(waiter),
            |waiters| {
                waiters.subscribes.pop_back();
            },
            |client| async move { client.subscribe(topic, QoS::AtLeastOnce).await },
        )
        .await
    }

    pub async fn unsubscribe(&self, topic: &str) -> Result<(), ClientError> {
        self.request(
            |waiters, waiter| waiters.unsubscribes.push_back(waiter),
            |waiters| {
                waiters.unsubscribes.pop_back();
            },
            |client| async move { client.unsubscribe(topic).await },
        )
        .await
    }

    /// Says goodbye to the broker and stops. Returns whether the connection
    /// had to be dropped because that took too long.
    pub async fn end(&self) -> bool {
        self.shared.disconnecting.store(true, Ordering::SeqCst);
        self.shared.reconnect.store(false, Ordering::SeqCst);
        let Some(mut task) = self.task.lock().unwrap().take() else {
            return false;
        };
        let mut forced = false;
        if self.shared.connected.load(Ordering::SeqCst) {
            let goodbye = async {
                let client = self.shared.link.lock().await.clone();
                if let Some(client) = client {
                    let _ = client.disconnect().await;
                }
                let _ = (&mut task).await;
            };
            forced = tokio::time::timeout(DISCONNECT_TIMEOUT, goodbye)
                .await
                .is_err();
        }
        // Not connected (or too slow): there is nothing to say goodbye to.
        task.abort();
        self.shared.reset();
        self.shared.reconnecting.store(false, Ordering::SeqCst);
        forced
    }
}

impl Drop for MqttClient {
    fn drop(&mut self) {
        if let Some(task) = self.task.lock().unwrap().take() {
            task.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(port: u16) -> ConnectOptions {
        ConnectOptions {
            client_id: "valetudo_test".into(),
            host: "127.0.0.1".into(),
            port,
            tls: None,
            credentials: Some(("user".into(), "secret".into())),
            will: ("valetudo/robot/$state".into(), "lost".into()),
        }
    }

    #[test]
    fn options_carry_will_session_and_credentials() {
        let mqtt = mqtt_options(&options(1883)).unwrap();
        assert_eq!(mqtt.client_id(), "valetudo_test");
        assert_eq!(mqtt.broker_address(), ("127.0.0.1".to_string(), 1883));
        assert!(!mqtt.clean_session());
        assert_eq!(mqtt.keep_alive(), KEEP_ALIVE);
        let will = mqtt.last_will().unwrap();
        assert_eq!(will.topic, "valetudo/robot/$state");
        assert_eq!(&will.message[..], b"lost");
        assert_eq!(will.qos, QoS::AtLeastOnce);
        assert!(will.retain);
        assert!(mqtt.credentials().is_some());
    }

    #[test]
    fn packet_length_counts_topic_id_and_payload() {
        assert_eq!(remaining_length("a/b", b"hello", QoS::AtMostOnce), 10);
        assert_eq!(remaining_length("a/b", b"hello", QoS::AtLeastOnce), 12);
    }

    #[test]
    fn disconnect_errors_are_expected() {
        assert!(ClientError::Disconnecting.is_disconnect());
        assert!(ClientError::ConnectionClosed.is_disconnect());
        assert!(!ClientError::Other("boom".into()).is_disconnect());
        assert_eq!(
            ClientError::ConnectionClosed.to_string(),
            "connection closed"
        );
    }

    #[test]
    fn acknowledgements_complete_the_oldest_waiter_of_their_kind() {
        let shared = Shared {
            connected: AtomicBool::new(true),
            reconnecting: AtomicBool::new(false),
            disconnecting: AtomicBool::new(false),
            reconnect: AtomicBool::new(true),
            buffered: AtomicUsize::new(30),
            link: tokio::sync::Mutex::new(None),
            waiters: Mutex::new(Waiters::default()),
        };
        let (first, mut first_done) = oneshot::channel();
        let (second, mut second_done) = oneshot::channel();
        let (third, mut third_done) = oneshot::channel();
        {
            let mut waiters = shared.waiters.lock().unwrap();
            waiters.publishes.push_back((10, first));
            waiters.publishes.push_back((20, second));
            waiters.subscribes.push_back(third);
        }
        // A QoS 0 publish is done when written.
        shared.on_event(&Event::Outgoing(Outgoing::Publish(0)));
        assert_eq!(first_done.try_recv(), Ok(Ok(())));
        assert_eq!(shared.buffered.load(Ordering::SeqCst), 20);
        // A QoS 1 publish waits for its acknowledgement.
        shared.on_event(&Event::Outgoing(Outgoing::Publish(7)));
        assert!(second_done.try_recv().is_err());
        assert_eq!(shared.buffered.load(Ordering::SeqCst), 0);
        shared.on_event(&Event::Incoming(Packet::PubAck(rumqttc::PubAck::new(7))));
        assert_eq!(second_done.try_recv(), Ok(Ok(())));
        // A lost connection ends the wait.
        shared.on_event(&Event::Outgoing(Outgoing::Subscribe(8)));
        shared.reset();
        assert!(matches!(
            third_done.try_recv(),
            Err(oneshot::error::TryRecvError::Closed)
        ));
        assert!(!shared.connected.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn an_unreachable_broker_gives_error_close_and_no_connection() {
        let (client, mut events) = MqttClient::connect(options(1));
        assert!(matches!(events.recv().await, Some(ClientEvent::Error(_))));
        assert_eq!(events.recv().await, Some(ClientEvent::Close));
        assert!(!client.is_connected());
        assert!(client.is_reconnecting());
        assert_eq!(
            client
                .publish("a", b"b".to_vec(), QoS::AtLeastOnce, true)
                .await,
            Err(ClientError::ConnectionClosed)
        );
        assert!(!client.end().await);
        assert!(!client.is_reconnecting());
        assert_eq!(client.subscribe("a").await, Err(ClientError::Disconnecting));
    }
}
