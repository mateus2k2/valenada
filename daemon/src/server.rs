//! Fake-cloud TLS server. The robot's `miio_client` (mbedtls) is redirected to
//! `127.0.0.1:443` by `connect_redirect.so` + `/etc/hosts`; we terminate that
//! TLS with a permissive OpenSSL context (the robot's own self-signed cert,
//! `ALL:eNULL:@SECLEVEL=0`) and speak classic miio `0x2131` JSON-RPC.
//!
//! v1 is intentionally PASSIVE: it logs every decoded packet and answers only
//! the housekeeping the robot needs to stay connected (time-sync, keep-alive,
//! `_otc.info`). It never sends a command, so the robot does not move.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use openssl::provider::Provider;
use openssl::ssl::{Ssl, SslContext, SslFiletype, SslMethod, SslStream, SslVerifyMode, SslVersion};
use serde_json::{json, Value};

use crate::codec::MiioCodec;
use crate::framing::read_packet;

fn epoch_secs() -> u32 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as u32)
        .unwrap_or(0)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{:02x}", x)).collect()
}

fn to_io<E: std::fmt::Display>(e: E) -> std::io::Error {
    std::io::Error::other(e.to_string())
}

/// Build the permissive server SSL context once and accept forever.
pub fn run(token: [u8; 16], cert: &str, key: &str, bind: &str) -> std::io::Result<()> {
    // OpenSSL 3 moved legacy ciphers (3DES/RC4/SEED/IDEA/DES) the robot's
    // mbedtls may offer into the "legacy" provider. Loading any provider
    // explicitly disables the implicit default, so load both and keep them
    // alive for the whole process (forget the handles).
    match Provider::try_load(None, "legacy", true) {
        Ok(p) => {
            std::mem::forget(p);
            eprintln!("[b108gl] legacy provider loaded");
        }
        Err(e) => eprintln!("[b108gl] legacy provider NOT loaded: {e}"),
    }
    match Provider::try_load(None, "default", true) {
        Ok(p) => std::mem::forget(p),
        Err(e) => eprintln!("[b108gl] default provider NOT loaded: {e}"),
    }

    let mut cb = SslContext::builder(SslMethod::tls_server()).map_err(to_io)?;
    cb.set_certificate_file(cert, SslFiletype::PEM).map_err(to_io)?;
    cb.set_private_key_file(key, SslFiletype::PEM).map_err(to_io)?;
    cb.check_private_key().map_err(to_io)?;
    cb.set_verify(SslVerifyMode::NONE);
    // @SECLEVEL=0 drops OpenSSL 3's security floor so the robot's legacy
    // ciphers negotiate — exactly what the proven `openssl s_server` used.
    cb.set_cipher_list("ALL:eNULL:@SECLEVEL=0").map_err(to_io)?;
    let _ = cb.set_min_proto_version(Some(SslVersion::TLS1));
    let ctx = cb.build();

    let listener = TcpListener::bind(bind)?;
    eprintln!("[b108gl] fake-cloud listening on {bind} (cert={cert}, token={})", hex(&token));

    for conn in listener.incoming() {
        match conn {
            Ok(tcp) => {
                let peer = tcp
                    .peer_addr()
                    .map(|a| a.to_string())
                    .unwrap_or_else(|_| "?".into());
                let ctx = ctx.clone();
                thread::spawn(move || {
                    if let Err(e) = handle_conn(ctx, token, tcp, &peer) {
                        eprintln!("[conn {peer}] ended: {e}");
                    }
                });
            }
            Err(e) => eprintln!("[accept] error: {e}"),
        }
    }
    Ok(())
}

fn handle_conn(ctx: SslContext, token: [u8; 16], tcp: TcpStream, peer: &str) -> std::io::Result<()> {
    eprintln!("[conn {peer}] TCP connect");
    let ssl = Ssl::new(&ctx).map_err(to_io)?;
    let mut stream = SslStream::new(ssl, tcp).map_err(to_io)?;
    if let Err(e) = stream.accept() {
        eprintln!("[conn {peer}] TLS handshake FAILED: {e}");
        return Err(to_io(e));
    }
    {
        let s = stream.ssl();
        eprintln!(
            "[conn {peer}] TLS up: proto={} cipher={}",
            s.version_str(),
            s.current_cipher().map(|c| c.name()).unwrap_or("?")
        );
    }

    let mut codec = MiioCodec::new(token);
    let mut device_id: u32 = 0xffffffff;
    let mut stamp_base: u32 = 0;
    let mut stamp_at = Instant::now();

    loop {
        let pkt = match read_packet(&mut stream)? {
            Some(p) => p,
            None => {
                eprintln!("[conn {peer}] closed");
                break;
            }
        };

        let dec = match codec.decode(&pkt) {
            Some(d) => d,
            None => {
                eprintln!("[conn {peer}] <<< UNFRAMED {}B {}", pkt.len(), hex(&pkt[..pkt.len().min(16)]));
                continue;
            }
        };

        if let Some(nt) = dec.new_token {
            eprintln!("[conn {peer}] device offered token {} — adopting", hex(&nt));
            codec.set_token(nt);
        }
        if dec.device_id != 0xffffffff {
            device_id = dec.device_id;
        }
        if dec.stamp != 0 {
            stamp_base = dec.stamp;
            stamp_at = Instant::now();
        }

        match &dec.payload {
            Some(payload) => {
                let text = String::from_utf8_lossy(payload);
                eprintln!(
                    "[conn {peer}] <<< did={:#010x} stamp={} csum={} {}",
                    dec.device_id, dec.stamp, dec.checksum_ok, text
                );
                if !dec.checksum_ok {
                    eprintln!("[conn {peer}] !! checksum mismatch — wrong token? (decoded anyway above only if csum ok)");
                }
                if let Ok(v) = serde_json::from_slice::<Value>(payload) {
                    if let Some(resp) = build_response(&v) {
                        let stamp = stamp_base.wrapping_add(stamp_at.elapsed().as_secs() as u32);
                        let body = serde_json::to_vec(&resp).unwrap_or_default();
                        let out = codec.encode(Some(&body), device_id, stamp);
                        stream.write_all(&out)?;
                        eprintln!("[conn {peer}] >>> {resp}");
                    }
                }
            }
            None => {
                if dec.stamp == 0 {
                    let now = epoch_secs();
                    let resp = MiioCodec::header_only(0xffffffff, now, 0xffffffff);
                    stream.write_all(&resp)?;
                    eprintln!("[conn {peer}] >>> time-sync ts={now}");
                } else {
                    stream.write_all(&pkt)?;
                    eprintln!("[conn {peer}] <<>> keep-alive echo stamp={}", dec.stamp);
                }
            }
        }
    }
    Ok(())
}

/// Plaintext capture mode: listen on `bind` and hex-dump everything received,
/// to learn the robot app's local IPC protocol (wifi_app_server <-> miio_client
/// on :54322) without TLS. Sends nothing.
pub fn capture(bind: &str) -> std::io::Result<()> {
    let l = TcpListener::bind(bind)?;
    eprintln!("[cap] listening on {bind}");
    for c in l.incoming() {
        match c {
            Ok(s) => {
                let peer = s.peer_addr().map(|a| a.to_string()).unwrap_or_default();
                std::thread::spawn(move || cap_conn(s, &peer));
            }
            Err(e) => eprintln!("[cap] accept err {e}"),
        }
    }
    Ok(())
}

fn cap_conn(mut s: TcpStream, peer: &str) {
    eprintln!("[cap {peer}] CONNECT");
    let mut buf = vec![0u8; 8192];
    loop {
        match s.read(&mut buf) {
            Ok(0) => {
                eprintln!("[cap {peer}] CLOSE");
                break;
            }
            Ok(n) => {
                eprintln!("[cap {peer}] <<< {n} bytes:");
                eprint!("{}", hexdump(&buf[..n.min(512)]));
            }
            Err(e) => {
                eprintln!("[cap {peer}] ERR {e}");
                break;
            }
        }
    }
}

fn hexdump(b: &[u8]) -> String {
    let mut o = String::new();
    for ch in b.chunks(16) {
        for x in ch {
            o.push_str(&format!("{:02x} ", x));
        }
        for _ in 0..(16 - ch.len()) {
            o.push_str("   ");
        }
        o.push(' ');
        for x in ch {
            o.push(if *x >= 0x20 && *x < 0x7f { *x as char } else { '.' });
        }
        o.push('\n');
    }
    o
}

/// Impersonate miio_client's LOCAL interface: bind :54322 (+:54323) and speak
/// the plaintext JSON-RPC the robot app (wifi_app_server / MiCloudTcp) expects.
/// Logs everything, acks the handshake, and once probes a READ-ONLY
/// get_properties to prove control. Response framing/handshake shapes are
/// best-guess here and refined against the live robot + static RE.
pub fn serve_local(binds: &[&str]) -> std::io::Result<()> {
    let mut handles = Vec::new();
    for b in binds {
        let b = b.to_string();
        handles.push(std::thread::spawn(move || match TcpListener::bind(&b) {
            Ok(l) => {
                eprintln!("[local] listening on {b}");
                for c in l.incoming() {
                    match c {
                        Ok(s) => {
                            let peer = s.peer_addr().map(|a| a.to_string()).unwrap_or_default();
                            let tag = format!("{b}<-{peer}");
                            std::thread::spawn(move || local_conn(s, &tag));
                        }
                        Err(e) => eprintln!("[local {b}] accept err {e}"),
                    }
                }
            }
            Err(e) => eprintln!("[local] bind {b} FAILED: {e}"),
        }));
    }
    for h in handles {
        let _ = h.join();
    }
    Ok(())
}

/// Connect to the REAL miio_client as a client and log exactly what it replies
/// to `_internal.hello` and `local.query_status`, so we learn the correct
/// server-side responses to impersonate.
pub fn client_probe(addr: &str) -> std::io::Result<()> {
    let delim = local_delim();
    let mut s = TcpStream::connect(addr)?;
    eprintln!("[cp] connected to {addr}");
    let mut rd = s.try_clone()?;
    std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        loop {
            match rd.read(&mut buf) {
                Ok(0) => {
                    eprintln!("[cp] server CLOSED");
                    break;
                }
                Ok(n) => eprintln!("[cp] <<< {}", String::from_utf8_lossy(&buf[..n])),
                Err(e) => {
                    eprintln!("[cp] read err {e}");
                    break;
                }
            }
        }
    });
    send_local(&mut s, r#"{"method":"_internal.hello"}"#, &delim, "cp");
    std::thread::sleep(std::time::Duration::from_millis(1500));
    send_local(&mut s, r#"{"id":1,"method":"local.query_status","params":""}"#, &delim, "cp");
    std::thread::sleep(std::time::Duration::from_secs(6));
    Ok(())
}

fn local_delim() -> Vec<u8> {
    match std::env::var("B108GL_DELIM").unwrap_or_default().as_str() {
        "n" | "lf" => vec![b'\n'],
        "0" | "nul" => vec![0],
        "crlf" => vec![b'\r', b'\n'],
        _ => vec![],
    }
}

fn send_local(w: &mut TcpStream, msg: &str, delim: &[u8], tag: &str) {
    let mut out = msg.as_bytes().to_vec();
    out.extend_from_slice(delim);
    let _ = w.write_all(&out);
    let _ = w.flush();
    eprintln!("[local {tag}] >>> {msg}");
}

fn local_conn(mut s: TcpStream, tag: &str) {
    eprintln!("[local {tag}] CONNECT");
    let delim = local_delim();
    let probe = std::env::var("B108GL_PROBE").map(|v| v != "0").unwrap_or(true);
    let mut w = match s.try_clone() {
        Ok(w) => w,
        Err(e) => {
            eprintln!("[local {tag}] clone err {e}");
            return;
        }
    };
    s.set_read_timeout(Some(std::time::Duration::from_millis(400))).ok();
    let mut rbuf: Vec<u8> = Vec::new();
    let mut tmp = [0u8; 16384];
    let mut is_control = false;
    let mut control_since: Option<std::time::Instant> = None;
    let mut probed = false;
    // Optional one-shot raw JSON command (get/set/action) sent after the snapshot,
    // for safe bring-up testing without rebuilding. e.g.
    // B108GL_CMD='{"id":5,"method":"set_properties","params":[{"did":"0","siid":2,"piid":8,"value":1}]}'
    let cmd = std::env::var("B108GL_CMD").ok();
    let mut cmd_sent = false;
    loop {
        match s.read(&mut tmp) {
            Ok(0) => {
                eprintln!("[local {tag}] CLOSE");
                break;
            }
            Ok(n) => {
                rbuf.extend_from_slice(&tmp[..n]);
                while let Some(obj) = split_json(&mut rbuf) {
                    route_local(&obj, &mut w, &mut is_control, tag, &delim);
                    if is_control && control_since.is_none() {
                        control_since = Some(std::time::Instant::now());
                    }
                }
            }
            Err(ref e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(e) => {
                eprintln!("[local {tag}] ERR {e}");
                break;
            }
        }
        // Once this connection is the MIOT/control channel and the handshake has
        // settled, fire one READ-ONLY get_properties snapshot (bumper-safe).
        if probe && !probed {
            if let Some(t) = control_since {
                if t.elapsed() > std::time::Duration::from_millis(700) {
                    probed = true;
                    eprintln!("[local {tag}] (READ-ONLY get_properties snapshot)");
                    send_local(&mut w, &get_props_snapshot(1), &delim, tag);
                }
            }
        }
        if let Some(ref c) = cmd {
            if probed && !cmd_sent {
                if let Some(t) = control_since {
                    if t.elapsed() > std::time::Duration::from_millis(1600) {
                        cmd_sent = true;
                        eprintln!("[local {tag}] (sending B108GL_CMD)");
                        send_local(&mut w, c, &delim, tag);
                    }
                }
            }
        }
    }
}

/// Read-only MIOT snapshot of common properties (status, fault, modes, battery,
/// charging, mop). Pure reads — no movement. siid/piid from the Valetudo adapter.
fn get_props_snapshot(id: i64) -> String {
    let props = [
        (2, 1), (2, 2), (2, 3), (2, 8), (2, 9),
        (3, 1), (3, 2),
        (6, 1), (6, 9),
    ];
    let items: Vec<String> = props
        .iter()
        .map(|(s, p)| format!(r#"{{"did":"0","siid":{s},"piid":{p}}}"#))
        .collect();
    format!(
        r#"{{"id":{id},"method":"get_properties","params":[{}]}}"#,
        items.join(",")
    )
}

/// Route one inbound JSON object per the :54322 protocol spec.
fn route_local(obj: &[u8], w: &mut TcpStream, is_control: &mut bool, tag: &str, delim: &[u8]) {
    let text = String::from_utf8_lossy(obj);
    eprintln!("[local {tag}] <<< {text}");
    let v: Value = match serde_json::from_slice(obj) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("[local {tag}] !parse {e}");
            return;
        }
    };
    // A reply to one of OUR commands (get/set/action)?
    if v.get("result").is_some() || v.get("error").is_some() {
        eprintln!("[local {tag}] (^ RESULT for id={:?})", v.get("id"));
        return;
    }
    let method = v.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let r = v.get("id").and_then(|x| x.as_i64());
    match method {
        "_internal.hello" => send_local(w, r#"{"method":"_internal.hellores"}"#, delim, tag),
        "local.query_status" => {
            if let Some(r) = r {
                send_local(
                    w,
                    &format!(r#"{{"id":{r},"method":"local.status","params":"cloud_connected"}}"#),
                    delim,
                    tag,
                );
            }
            *is_control = true;
        }
        "local.query_time" => {
            if let Some(r) = r {
                let ep = epoch_secs();
                send_local(
                    w,
                    &format!(r#"{{"id":{r},"method":"local.time","params":{ep}}}"#),
                    delim,
                    tag,
                );
            }
        }
        "local.query_did" => {
            if let Some(r) = r {
                send_local(
                    w,
                    &format!(r#"{{"id":{r},"method":"local.did","params":0}}"#),
                    delim,
                    tag,
                );
            }
        }
        "properties_changed" | "event_occured" => {
            *is_control = true;
            eprintln!("[local {tag}] (STATE PUSH '{method}' — no reply)");
        }
        m if m.starts_with("_internal.") => eprintln!("[local {tag}] (ignore {m})"),
        m if m.starts_with("local.") => eprintln!("[local {tag}] (stub/ignore {m})"),
        _ => eprintln!("[local {tag}] (unhandled '{method}')"),
    }
}

/// Pull one complete top-level JSON object off the front of `buf` (brace-depth,
/// string/escape aware), skipping any leading whitespace/NUL delimiters.
fn split_json(buf: &mut Vec<u8>) -> Option<Vec<u8>> {
    let mut start = 0;
    while start < buf.len() {
        let c = buf[start];
        if c == b' ' || c == b'\n' || c == b'\r' || c == b'\t' || c == 0 {
            start += 1;
        } else {
            break;
        }
    }
    if start > 0 {
        buf.drain(0..start);
    }
    if buf.is_empty() || buf[0] != b'{' {
        return None;
    }
    let mut depth = 0i32;
    let mut instr = false;
    let mut esc = false;
    for i in 0..buf.len() {
        let c = buf[i];
        if instr {
            if esc {
                esc = false;
            } else if c == b'\\' {
                esc = true;
            } else if c == b'"' {
                instr = false;
            }
        } else if c == b'"' {
            instr = true;
        } else if c == b'{' {
            depth += 1;
        } else if c == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some(buf.drain(0..=i).collect());
            }
        }
    }
    None
}

/// Minimal cloud housekeeping — mirrors Valetudo `Dummycloud.js`. Returns a
/// response to send, or `None` to stay passive (just log). Never issues a
/// command to the robot.
fn build_response(v: &Value) -> Option<Value> {
    let method = v.get("method")?.as_str()?;
    let id = v.get("id").cloned().unwrap_or(json!(1));
    match method {
        "_otc.info" => Some(json!({
            "id": id,
            "result": {
                "otc_list": [ { "ip": "110.43.0.83", "port": 443 } ],
                "otc_test": {
                    "list": [ { "ip": "110.43.0.83", "port": 443 } ],
                    "interval": 1800,
                    "firsttest": 1193
                }
            }
        })),
        "_async.stat" | "_otc.ncinfo" | "_otc.ncstat" => Some(json!({ "id": id, "result": "ok" })),
        // Everything else: stay passive and just log it (we are capturing).
        _ => None,
    }
}
