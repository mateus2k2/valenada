//! Minimal MQTT 3.1.1 client (QoS 0), dependency-free — enough to bridge the
//! robot to Home Assistant over a LAN broker (plaintext). No TLS (v1).

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

pub enum Incoming {
    Publish { topic: String, payload: Vec<u8> },
    Other,
    None, // read timed out, nothing available
}

pub struct Mqtt {
    s: TcpStream,
    pid: u16,
}

fn enc_len(mut n: usize, out: &mut Vec<u8>) {
    loop {
        let mut b = (n & 0x7f) as u8;
        n >>= 7;
        if n > 0 {
            b |= 0x80;
        }
        out.push(b);
        if n == 0 {
            break;
        }
    }
}

fn push_str(out: &mut Vec<u8>, s: &[u8]) {
    out.push((s.len() >> 8) as u8);
    out.push((s.len() & 0xff) as u8);
    out.extend_from_slice(s);
}

impl Mqtt {
    pub fn connect(
        addr: &str,
        client_id: &str,
        user: Option<&str>,
        pass: Option<&str>,
        keepalive: u16,
    ) -> io::Result<Mqtt> {
        let mut s = TcpStream::connect(addr)?;
        s.set_nodelay(true).ok();
        let mut vh = Vec::new();
        push_str(&mut vh, b"MQTT");
        vh.push(4); // protocol level 3.1.1
        let mut flags = 0x02u8; // clean session
        if user.is_some() {
            flags |= 0x80;
        }
        if pass.is_some() {
            flags |= 0x40;
        }
        vh.push(flags);
        vh.push((keepalive >> 8) as u8);
        vh.push((keepalive & 0xff) as u8);
        push_str(&mut vh, client_id.as_bytes());
        if let Some(u) = user {
            push_str(&mut vh, u.as_bytes());
        }
        if let Some(p) = pass {
            push_str(&mut vh, p.as_bytes());
        }
        let mut pkt = vec![0x10u8];
        enc_len(vh.len(), &mut pkt);
        pkt.extend_from_slice(&vh);
        s.write_all(&pkt)?;

        // CONNACK
        let mut hdr = [0u8; 2];
        s.read_exact(&mut hdr)?;
        if hdr[0] != 0x20 {
            return Err(io::Error::other("no CONNACK"));
        }
        let mut body = vec![0u8; hdr[1] as usize];
        s.read_exact(&mut body)?;
        if body.len() >= 2 && body[1] != 0 {
            return Err(io::Error::other(format!("CONNACK rc={}", body[1])));
        }
        Ok(Mqtt { s, pid: 1 })
    }

    pub fn publish(&mut self, topic: &str, payload: &[u8], retain: bool) -> io::Result<()> {
        let mut vh = Vec::new();
        push_str(&mut vh, topic.as_bytes());
        vh.extend_from_slice(payload); // QoS 0 → no packet id
        let mut pkt = vec![0x30u8 | if retain { 1 } else { 0 }];
        enc_len(vh.len(), &mut pkt);
        pkt.extend_from_slice(&vh);
        self.s.write_all(&pkt)
    }

    pub fn subscribe(&mut self, topic: &str) -> io::Result<()> {
        let mut vh = Vec::new();
        let pid = self.pid;
        self.pid = self.pid.wrapping_add(1).max(1);
        vh.push((pid >> 8) as u8);
        vh.push((pid & 0xff) as u8);
        push_str(&mut vh, topic.as_bytes());
        vh.push(0); // QoS 0
        let mut pkt = vec![0x82u8];
        enc_len(vh.len(), &mut pkt);
        pkt.extend_from_slice(&vh);
        self.s.write_all(&pkt)
    }

    pub fn ping(&mut self) -> io::Result<()> {
        self.s.write_all(&[0xc0, 0x00])
    }

    pub fn set_read_timeout(&self, d: Option<Duration>) {
        let _ = self.s.set_read_timeout(d);
    }

    /// Read one control packet. `Incoming::None` means the read timed out.
    pub fn read(&mut self) -> io::Result<Incoming> {
        let mut b0 = [0u8; 1];
        match self.s.read(&mut b0) {
            Ok(0) => return Err(io::Error::other("broker closed")),
            Ok(_) => {}
            Err(ref e)
                if e.kind() == io::ErrorKind::WouldBlock || e.kind() == io::ErrorKind::TimedOut =>
            {
                return Ok(Incoming::None)
            }
            Err(e) => return Err(e),
        }
        let mut mult = 1usize;
        let mut rem = 0usize;
        loop {
            let mut bb = [0u8; 1];
            self.s.read_exact(&mut bb)?;
            rem += (bb[0] & 0x7f) as usize * mult;
            if bb[0] & 0x80 == 0 {
                break;
            }
            mult *= 128;
            if mult > 128 * 128 * 128 {
                return Err(io::Error::other("bad remaining length"));
            }
        }
        let mut body = vec![0u8; rem];
        if rem > 0 {
            self.s.read_exact(&mut body)?;
        }
        if b0[0] >> 4 == 3 {
            // PUBLISH
            if body.len() < 2 {
                return Ok(Incoming::Other);
            }
            let tlen = ((body[0] as usize) << 8) | (body[1] as usize);
            if body.len() < 2 + tlen {
                return Ok(Incoming::Other);
            }
            let topic = String::from_utf8_lossy(&body[2..2 + tlen]).to_string();
            let qos = (b0[0] >> 1) & 0x3;
            let mut off = 2 + tlen;
            if qos > 0 {
                off += 2; // packet id (we don't ack QoS1 in v1; subscribe at QoS0 avoids this)
            }
            let payload = body.get(off..).unwrap_or(&[]).to_vec();
            return Ok(Incoming::Publish { topic, payload });
        }
        Ok(Incoming::Other)
    }
}
