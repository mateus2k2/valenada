//! A minimal mDNS/DNS-SD responder: it announces services and answers
//! queries for them, which is what the original uses `bonjour-service` for.
//! IPv4 transport only; AAAA records are still published.

use crate::ssdp::bind_reusable;
use crate::{log_info, log_warn};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::task::JoinHandle;

pub const MULTICAST_ADDRESS: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
pub const PORT: u16 = 5353;

const TYPE_A: u16 = 1;
const TYPE_PTR: u16 = 12;
const TYPE_TXT: u16 = 16;
const TYPE_AAAA: u16 = 28;
const TYPE_SRV: u16 = 33;
const TYPE_ANY: u16 = 255;
const CLASS_IN: u16 = 1;
/// Response, authoritative answer.
const RESPONSE_FLAGS: u16 = 0x8400;

const TTL_PTR: u32 = 28800;
const TTL_SRV: u32 = 120;
const TTL_TXT: u32 = 4500;
const TTL_ADDRESS: u32 = 120;

/// Seconds between announcements: each wait is three times the previous
/// one, for as long as it stays below an hour.
const ANNOUNCE_DELAYS: [u64; 7] = [3, 9, 27, 81, 243, 729, 2187];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordData {
    Ptr(String),
    Srv { port: u16, target: String },
    Txt(Vec<String>),
    A(Ipv4Addr),
    Aaaa(Ipv6Addr),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub name: String,
    pub ttl: u32,
    pub data: RecordData,
}

impl Record {
    fn type_code(&self) -> u16 {
        match self.data {
            RecordData::Ptr(_) => TYPE_PTR,
            RecordData::Srv { .. } => TYPE_SRV,
            RecordData::Txt(_) => TYPE_TXT,
            RecordData::A(_) => TYPE_A,
            RecordData::Aaaa(_) => TYPE_AAAA,
        }
    }
}

/// A service to advertise.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Service {
    /// The instance name, e.g. `Valetudo TestRobot Web`.
    pub name: String,
    /// The service type without underscore or protocol, e.g. `http`.
    pub type_: String,
    /// The host name including `.local`.
    pub host: String,
    pub port: u16,
    /// `key=value` entries of the TXT record, in order.
    pub txt: Vec<(String, String)>,
}

impl Service {
    fn type_name(&self) -> String {
        format!("_{}._tcp.local", self.type_)
    }

    /// The full name of this instance. Dots in the instance name become dashes.
    pub fn fqdn(&self) -> String {
        format!("{}.{}", self.name.replace('.', "-"), self.type_name())
    }

    /// The records that describe this service: PTR, SRV, TXT and one A or
    /// AAAA record per address.
    pub fn records(&self, addresses: &[std::net::IpAddr]) -> Vec<Record> {
        let mut records = vec![
            Record {
                name: self.type_name(),
                ttl: TTL_PTR,
                data: RecordData::Ptr(self.fqdn()),
            },
            Record {
                name: self.fqdn(),
                ttl: TTL_SRV,
                data: RecordData::Srv {
                    port: self.port,
                    target: self.host.clone(),
                },
            },
            Record {
                name: self.fqdn(),
                ttl: TTL_TXT,
                data: RecordData::Txt(self.txt.iter().map(|(k, v)| format!("{k}={v}")).collect()),
            },
        ];
        records.extend(addresses.iter().map(|address| Record {
            name: self.host.clone(),
            ttl: TTL_ADDRESS,
            data: match address {
                std::net::IpAddr::V4(v4) => RecordData::A(*v4),
                std::net::IpAddr::V6(v6) => RecordData::Aaaa(*v6),
            },
        }));
        records
    }
}

fn encode_name(out: &mut Vec<u8>, name: &str) {
    for label in name.split('.').filter(|l| !l.is_empty()) {
        // A label holds at most 63 bytes.
        let bytes = &label.as_bytes()[..label.len().min(63)];
        out.push(bytes.len() as u8);
        out.extend_from_slice(bytes);
    }
    out.push(0);
}

fn encode_record(out: &mut Vec<u8>, record: &Record) {
    encode_name(out, &record.name);
    out.extend_from_slice(&record.type_code().to_be_bytes());
    out.extend_from_slice(&CLASS_IN.to_be_bytes());
    out.extend_from_slice(&record.ttl.to_be_bytes());
    let mut data = Vec::new();
    match &record.data {
        RecordData::Ptr(target) => encode_name(&mut data, target),
        RecordData::Srv { port, target } => {
            // Priority and weight are both 0.
            data.extend_from_slice(&[0, 0, 0, 0]);
            data.extend_from_slice(&port.to_be_bytes());
            encode_name(&mut data, target);
        }
        RecordData::Txt(entries) => {
            for entry in entries {
                let bytes = &entry.as_bytes()[..entry.len().min(255)];
                data.push(bytes.len() as u8);
                data.extend_from_slice(bytes);
            }
        }
        RecordData::A(address) => data.extend_from_slice(&address.octets()),
        RecordData::Aaaa(address) => data.extend_from_slice(&address.octets()),
    }
    out.extend_from_slice(&(data.len() as u16).to_be_bytes());
    out.extend_from_slice(&data);
}

/// A DNS response message carrying the given records.
pub fn encode_response(answers: &[Record], additionals: &[Record]) -> Vec<u8> {
    let mut out = Vec::new();
    // Id 0, flags, no questions, the answers, no authorities, the additionals.
    for word in [
        0,
        RESPONSE_FLAGS,
        0,
        answers.len() as u16,
        0,
        additionals.len() as u16,
    ] {
        out.extend_from_slice(&word.to_be_bytes());
    }
    for record in answers.iter().chain(additionals) {
        encode_record(&mut out, record);
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub name: String,
    pub type_code: u16,
}

/// Reads a possibly compressed name starting at `*at` and moves `*at` past it.
fn decode_name(packet: &[u8], at: &mut usize) -> Option<String> {
    let mut labels: Vec<String> = Vec::new();
    let mut position = *at;
    let mut jumped = false;
    // Every pointer must lead somewhere new; this bounds the work.
    for _ in 0..packet.len() {
        let length = *packet.get(position)? as usize;
        if length & 0xc0 == 0xc0 {
            let target = ((length & 0x3f) << 8) | *packet.get(position + 1)? as usize;
            if !jumped {
                *at = position + 2;
                jumped = true;
            }
            position = target;
        } else if length == 0 {
            if !jumped {
                *at = position + 1;
            }
            return Some(labels.join("."));
        } else {
            let label = packet.get(position + 1..position + 1 + length)?;
            labels.push(String::from_utf8_lossy(label).into_owned());
            position += 1 + length;
        }
    }
    None
}

/// The questions of a DNS query. `None` for responses and broken packets.
pub fn parse_questions(packet: &[u8]) -> Option<Vec<Question>> {
    let word = |at: usize| Some(u16::from_be_bytes([*packet.get(at)?, *packet.get(at + 1)?]));
    if word(2)? & 0x8000 != 0 {
        return None;
    }
    let count = word(4)?;
    let mut at = 12;
    let mut questions = Vec::new();
    for _ in 0..count {
        let name = decode_name(packet, &mut at)?;
        questions.push(Question {
            name,
            type_code: word(at)?,
        });
        // Type and class.
        at += 4;
    }
    Some(questions)
}

/// The records this responder answers for.
#[derive(Clone, Debug, Default)]
pub struct Registry {
    records: Vec<Record>,
}

impl Registry {
    /// Adds records, skipping those already present.
    pub fn register(&mut self, records: &[Record]) {
        for record in records {
            if !self.records.contains(record) {
                self.records.push(record.clone());
            }
        }
    }

    pub fn records(&self) -> &[Record] {
        &self.records
    }

    /// The records of type `type_code` named `name`. A name without a dot is
    /// compared with the first label only.
    fn records_for(&self, name: &str, type_code: u16) -> Vec<Record> {
        self.records
            .iter()
            .filter(|r| r.type_code() == type_code)
            .filter(|r| {
                let own = if name.contains('.') {
                    r.name.as_str()
                } else {
                    r.name.split('.').next().unwrap_or_default()
                };
                own.eq_ignore_ascii_case(name)
            })
            .cloned()
            .collect()
    }

    /// The answers and additional records for a question, if there are any
    /// answers. PTR answers bring the SRV and TXT records they point at, and
    /// the addresses of the hosts those name.
    pub fn respond_to(&self, question: &Question) -> Option<(Vec<Record>, Vec<Record>)> {
        let answers: Vec<Record> = if question.type_code == TYPE_ANY {
            // Grouped by type, in the order the types were first registered.
            let mut types: Vec<u16> = Vec::new();
            for record in &self.records {
                if !types.contains(&record.type_code()) {
                    types.push(record.type_code());
                }
            }
            types
                .into_iter()
                .flat_map(|t| self.records_for(&question.name, t))
                .collect()
        } else {
            self.records_for(&question.name, question.type_code)
        };
        if answers.is_empty() {
            return None;
        }
        let mut additionals: Vec<Record> = Vec::new();
        if question.type_code != TYPE_ANY {
            for answer in &answers {
                if let RecordData::Ptr(target) = &answer.data {
                    additionals.extend(self.records_for(target, TYPE_SRV));
                    additionals.extend(self.records_for(target, TYPE_TXT));
                }
            }
            let mut targets: Vec<String> = Vec::new();
            for record in &additionals {
                if let RecordData::Srv { target, .. } = &record.data {
                    if !targets.contains(target) {
                        targets.push(target.clone());
                    }
                }
            }
            for target in targets {
                additionals.extend(self.records_for(&target, TYPE_A));
                additionals.extend(self.records_for(&target, TYPE_AAAA));
            }
        }
        Some((answers, additionals))
    }
}

pub struct MdnsResponder {
    socket: Arc<UdpSocket>,
    /// Where announcements and answers go: the mDNS group.
    group: SocketAddr,
    /// Every published service's records, for the goodbye.
    records: Vec<Record>,
    tasks: Vec<JoinHandle<()>>,
}

async fn send(
    socket: &UdpSocket,
    group: SocketAddr,
    answers: &[Record],
    additionals: &[Record],
) -> std::io::Result<()> {
    socket
        .send_to(&encode_response(answers, additionals), group)
        .await
        .map(|_| ())
}

impl MdnsResponder {
    /// Starts advertising `services` as reachable at `addresses`, joining
    /// the mDNS group on each of `interfaces`.
    pub fn start(
        services: &[Service],
        addresses: &[std::net::IpAddr],
        interfaces: &[Ipv4Addr],
    ) -> std::io::Result<Self> {
        Self::start_on(
            PORT,
            SocketAddr::from((MULTICAST_ADDRESS, PORT)),
            services,
            addresses,
            interfaces,
        )
    }

    /// Like [`start`](Self::start), listening on `port` (0 for any free
    /// one) and sending to `group`.
    fn start_on(
        port: u16,
        group: SocketAddr,
        services: &[Service],
        addresses: &[std::net::IpAddr],
        interfaces: &[Ipv4Addr],
    ) -> std::io::Result<Self> {
        let socket = Arc::new(bind_reusable(port)?);
        for interface in interfaces {
            if let Err(e) = socket.join_multicast_v4(MULTICAST_ADDRESS, *interface) {
                log_warn!("Error while joining the mDNS group on {interface}: {e}");
            }
        }
        socket.set_multicast_ttl_v4(255)?;
        socket.set_multicast_loop_v4(true)?;

        let mut registry = Registry::default();
        let mut tasks = Vec::new();
        for service in services {
            let records = service.records(addresses);
            registry.register(&records);
            let (socket, name, type_) =
                (socket.clone(), service.name.clone(), service.type_.clone());
            tasks.push(tokio::spawn(async move {
                let mut delays = ANNOUNCE_DELAYS.iter();
                let mut published = false;
                loop {
                    match send(&socket, group, &records, &[]).await {
                        Ok(()) if !published => {
                            published = true;
                            log_info!("Bonjour service \"{name}\" with type \"{type_}\" started");
                        }
                        Ok(()) => {}
                        Err(e) => log_warn!("Error while starting Bonjour service \"{name}\" with type \"{type_}\" {e}"),
                    }
                    match delays.next() {
                        Some(seconds) => tokio::time::sleep(Duration::from_secs(*seconds)).await,
                        None => break,
                    }
                }
            }));
        }

        let records = registry.records().to_vec();
        let listener = socket.clone();
        tasks.push(tokio::spawn(async move {
            let mut buffer = [0u8; 4096];
            loop {
                let length = match listener.recv_from(&mut buffer).await {
                    Ok((length, _)) => length,
                    Err(e) => {
                        log_warn!("Error while receiving mDNS packets: {e}");
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        continue;
                    }
                };
                for question in parse_questions(&buffer[..length]).unwrap_or_default() {
                    if let Some((answers, additionals)) = registry.respond_to(&question) {
                        if let Err(e) = send(&listener, group, &answers, &additionals).await {
                            log_warn!("Error while responding to mDNS query: {e}");
                        }
                    }
                }
            }
        }));
        Ok(Self {
            socket,
            group,
            records,
            tasks,
        })
    }

    /// Stops advertising and tells the network that the services are gone.
    pub async fn stop(self) {
        for task in &self.tasks {
            task.abort();
        }
        let goodbye: Vec<Record> = self
            .records
            .into_iter()
            .map(|r| Record { ttl: 0, ..r })
            .collect();
        if !goodbye.is_empty() {
            let _ = send(&self.socket, self.group, &goodbye, &[]).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::IpAddr;

    fn service(name: &str, type_: &str) -> Service {
        Service {
            name: name.into(),
            type_: type_.into(),
            host: "valetudo-testrobot.local".into(),
            port: 80,
            txt: vec![
                ("id".into(), "TestRobot".into()),
                ("model".into(), "S5".into()),
            ],
        }
    }

    fn addresses() -> Vec<IpAddr> {
        vec![
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, 7)),
            IpAddr::V6("fe80::1".parse().unwrap()),
        ]
    }

    fn registry() -> Registry {
        let mut registry = Registry::default();
        registry.register(&service("Valetudo TestRobot Web", "http").records(&addresses()));
        registry.register(&service("Valetudo TestRobot", "valetudo").records(&addresses()));
        registry
    }

    /// A query with one question, the name written out label by label.
    fn query(name: &str, type_code: u16) -> Vec<u8> {
        let mut packet = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        encode_name(&mut packet, name);
        packet.extend_from_slice(&type_code.to_be_bytes());
        packet.extend_from_slice(&CLASS_IN.to_be_bytes());
        packet
    }

    #[test]
    fn a_service_has_ptr_srv_txt_and_address_records() {
        let records = service("Valetudo 1.5 Web", "http").records(&addresses());
        assert_eq!(
            records,
            vec![
                Record {
                    name: "_http._tcp.local".into(),
                    ttl: 28800,
                    data: RecordData::Ptr("Valetudo 1-5 Web._http._tcp.local".into())
                },
                Record {
                    name: "Valetudo 1-5 Web._http._tcp.local".into(),
                    ttl: 120,
                    data: RecordData::Srv {
                        port: 80,
                        target: "valetudo-testrobot.local".into()
                    }
                },
                Record {
                    name: "Valetudo 1-5 Web._http._tcp.local".into(),
                    ttl: 4500,
                    data: RecordData::Txt(vec!["id=TestRobot".into(), "model=S5".into()])
                },
                Record {
                    name: "valetudo-testrobot.local".into(),
                    ttl: 120,
                    data: RecordData::A(Ipv4Addr::new(192, 168, 1, 7))
                },
                Record {
                    name: "valetudo-testrobot.local".into(),
                    ttl: 120,
                    data: RecordData::Aaaa("fe80::1".parse().unwrap())
                },
            ]
        );
    }

    #[test]
    fn records_are_encoded_as_dns_resource_records() {
        let a = Record {
            name: "ab.local".into(),
            ttl: 120,
            data: RecordData::A(Ipv4Addr::new(10, 0, 0, 1)),
        };
        assert_eq!(
            encode_response(&[a], &[]),
            [
                0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 0, // header: one answer
                2, b'a', b'b', 5, b'l', b'o', b'c', b'a', b'l', 0, // name
                0, 1, 0, 1, // type A, class IN
                0, 0, 0, 120, // ttl
                0, 4, 10, 0, 0, 1 // address
            ]
        );
        let srv = Record {
            name: "x.local".into(),
            ttl: 1,
            data: RecordData::Srv {
                port: 8080,
                target: "h.local".into(),
            },
        };
        let txt = Record {
            name: "x.local".into(),
            ttl: 2,
            data: RecordData::Txt(vec!["a=1".into(), "bc=".into()]),
        };
        let packet = encode_response(&[], &[srv, txt]);
        assert_eq!(packet[..12], [0, 0, 0x84, 0, 0, 0, 0, 0, 0, 0, 0, 2]);
        let name = [1, b'x', 5, b'l', b'o', b'c', b'a', b'l', 0];
        let srv_data = [
            0, 0, 0, 0, 0x1f, 0x90, 1, b'h', 5, b'l', b'o', b'c', b'a', b'l', 0,
        ];
        let mut expected = name.to_vec();
        expected.extend([0, 33, 0, 1, 0, 0, 0, 1, 0, srv_data.len() as u8]);
        expected.extend(srv_data);
        expected.extend(name);
        expected.extend([0, 16, 0, 1, 0, 0, 0, 2, 0, 8]);
        expected.extend([3, b'a', b'=', b'1', 3, b'b', b'c', b'=']);
        assert_eq!(packet[12..], expected);
    }

    #[test]
    fn questions_are_parsed_even_when_compressed() {
        assert_eq!(
            parse_questions(&query("_http._tcp.local", TYPE_PTR)),
            Some(vec![Question {
                name: "_http._tcp.local".into(),
                type_code: TYPE_PTR
            }])
        );
        // Two questions; the second name points back into the first.
        let mut packet = vec![0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0];
        encode_name(&mut packet, "_http._tcp.local");
        packet.extend([0, 12, 0, 1]);
        packet.extend([
            9, b'_', b'v', b'a', b'l', b'e', b't', b'u', b'd', b'o', 0xc0, 18,
        ]);
        packet.extend([0, 255, 0, 1]);
        assert_eq!(
            parse_questions(&packet).unwrap()[1],
            Question {
                name: "_valetudo._tcp.local".into(),
                type_code: TYPE_ANY
            }
        );
        // Responses, truncated packets and pointer loops are not queries.
        assert_eq!(parse_questions(&encode_response(&[], &[])), None);
        assert_eq!(parse_questions(&packet[..20]), None);
        let looping = [0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0xc0, 12, 0, 1, 0, 1];
        assert_eq!(parse_questions(&looping), None);
        assert_eq!(parse_questions(&[]), None);
    }

    #[test]
    fn a_service_type_query_gets_everything_needed_to_connect() {
        let registry = registry();
        let question = Question {
            name: "_HTTP._tcp.local".into(),
            type_code: TYPE_PTR,
        };
        let (answers, additionals) = registry.respond_to(&question).unwrap();
        assert_eq!(answers.len(), 1);
        assert_eq!(
            answers[0].data,
            RecordData::Ptr("Valetudo TestRobot Web._http._tcp.local".into())
        );
        let types: Vec<u16> = additionals.iter().map(Record::type_code).collect();
        assert_eq!(types, [TYPE_SRV, TYPE_TXT, TYPE_A, TYPE_AAAA]);
    }

    #[test]
    fn other_queries_get_only_what_they_ask_for() {
        let registry = registry();
        // The host's addresses are registered once although two services use them.
        assert_eq!(registry.records().len(), 8);
        let ask = |name: &str, type_code| {
            registry.respond_to(&Question {
                name: name.into(),
                type_code,
            })
        };
        let (answers, additionals) = ask("valetudo-testrobot.local", TYPE_A).unwrap();
        assert_eq!(answers.len(), 1);
        assert!(additionals.is_empty());
        let (any, additionals) = ask("Valetudo TestRobot._valetudo._tcp.local", TYPE_ANY).unwrap();
        let types: Vec<u16> = any.iter().map(Record::type_code).collect();
        assert_eq!(types, [TYPE_SRV, TYPE_TXT]);
        assert!(additionals.is_empty());
        // A bare label matches the first label of a name.
        assert_eq!(ask("valetudo-testrobot", TYPE_AAAA).unwrap().0.len(), 1);
        assert_eq!(ask("_ipp._tcp.local", TYPE_PTR), None);
        assert_eq!(ask("someone-else.local", TYPE_A), None);
    }

    #[tokio::test]
    async fn services_are_announced_answered_for_and_withdrawn() {
        // A local socket plays the mDNS group, so nothing leaves the host.
        let group = UdpSocket::bind(("127.0.0.1", 0)).await.unwrap();
        let service = service("Valetudo TestRobot", "valetudo");
        let records = service.records(&addresses());
        let responder = MdnsResponder::start_on(
            0,
            group.local_addr().unwrap(),
            std::slice::from_ref(&service),
            &addresses(),
            &[],
        )
        .unwrap();
        let port = responder.socket.local_addr().unwrap().port();

        let mut buffer = [0u8; 2048];
        let mut next = async || {
            let received =
                tokio::time::timeout(Duration::from_secs(5), group.recv_from(&mut buffer));
            let (length, _) = received.await.unwrap().unwrap();
            buffer[..length].to_vec()
        };
        // The announcement carries all of the service's records.
        assert_eq!(next().await, encode_response(&records, &[]));

        let client = UdpSocket::bind(("127.0.0.1", 0)).await.unwrap();
        for packet in [
            query("_ipp._tcp.local", TYPE_PTR),
            encode_response(&records, &[]),
            query("_valetudo._tcp.local", TYPE_PTR),
        ] {
            client.send_to(&packet, ("127.0.0.1", port)).await.unwrap();
        }
        // Only the question about our service type is answered.
        assert_eq!(next().await, encode_response(&records[..1], &records[1..]));

        responder.stop().await;
        let goodbye: Vec<Record> = records
            .into_iter()
            .map(|r| Record { ttl: 0, ..r })
            .collect();
        assert_eq!(next().await, encode_response(&goodbye, &[]));
    }
}
