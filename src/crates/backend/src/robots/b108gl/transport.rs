//! MIOT loopback transport for the Xiaomi Robot Vacuum S20+ (`xiaomi.vacuum.b108gl`).
//!
//! On this robot the control app (`wifi_app_server`) speaks plaintext MIOT
//! JSON-RPC over loopback TCP `127.0.0.1:54322` (and `:54323`); `miio_client` is
//! just a cloud relay. We take that socket (killing `miio_client`), answer the
//! handshake, then drive the robot with `get_properties` / `set_properties` /
//! `action` and keep live state from `properties_changed` / `event_occured`.
//!
//! Ported from the standalone `b108gl-local` daemon (proven on hardware; see its
//! `LOCAL_PROTOCOL_54322.md`). The loopback runs on blocking std threads; async
//! callers reach it through [`Transport`] via `spawn_blocking`.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const BINDS: &[&str] = &["127.0.0.1:54322", "127.0.0.1:54323"];

fn epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn pkey(siid: i64, piid: i64) -> u64 {
    ((siid as u64) << 16) | (piid as u64 & 0xffff)
}

/// How long a just-set property is trusted over the poll cache. The robot
/// takes a moment to reflect a `set_properties` in its `get_properties`
/// answers; until it does, an in-flight poll reply still carries the OLD value
/// and would otherwise clobber what the user just chose (the "mode snaps back"
/// bug). 6 s comfortably covers the apply lag.
const SET_LATCH_SECS: u64 = 6;

struct Shared {
    props: HashMap<u64, Value>,
    /// Properties we set recently: key -> (value we set, epoch-secs it expires).
    /// `prop()` returns this over the poll cache until it expires.
    set_latch: HashMap<u64, (Value, u64)>,
    did: Option<String>,
    updated: u64,
    control: Option<TcpStream>,
    control_peer: Option<String>,
    next_id: i64,
    pending: HashMap<i64, mpsc::Sender<Value>>,
    /// Our own web-server port, used to hand the app a `/mapup` upload URL.
    http_port: u16,
}

type State = Arc<Mutex<Shared>>;

/// Async-facing handle to the loopback. Clone-cheap (`Arc`).
#[derive(Clone)]
pub struct Transport {
    state: State,
}

impl Transport {
    pub fn new(http_port: u16) -> Self {
        Self {
            state: Arc::new(Mutex::new(Shared {
                props: HashMap::new(),
                set_latch: HashMap::new(),
                did: None,
                updated: 0,
                control: None,
                control_peer: None,
                next_id: 1,
                pending: HashMap::new(),
                http_port,
            })),
        }
    }

    /// Spawn the loopback listeners and a light read-only poller. Idempotent-ish:
    /// call once at startup.
    pub fn start(&self) {
        for b in BINDS {
            let b = b.to_string();
            let st = self.state.clone();
            std::thread::spawn(move || miot_listen(&b, st));
        }
        let st = self.state.clone();
        std::thread::spawn(move || poller(st));
    }

    pub fn connected(&self) -> bool {
        self.state.lock().unwrap().control.is_some()
    }

    pub fn did(&self) -> Option<String> {
        self.state.lock().unwrap().did.clone()
    }

    /// A cached property value as an integer, if present.
    pub fn prop_i64(&self, siid: i64, piid: i64) -> Option<i64> {
        self.prop(siid, piid).as_ref().and_then(Value::as_i64)
    }

    /// A cached property value, if present. A property we set within the last
    /// `SET_LATCH_SECS` reports the value we set, shielding it from a stale
    /// in-flight poll reply that still carries the pre-set value.
    pub fn prop(&self, siid: i64, piid: i64) -> Option<Value> {
        let mut st = self.state.lock().unwrap();
        let key = pkey(siid, piid);
        if let Some((want, exp)) = st.set_latch.get(&key) {
            if epoch() < *exp {
                return Some(want.clone());
            }
            st.set_latch.remove(&key);
        }
        st.props.get(&key).cloned()
    }

    async fn command(&self, method: &'static str, params: Value) -> Result<Value, String> {
        let state = self.state.clone();
        tokio::task::spawn_blocking(move || {
            command_sync(&state, method, params, Duration::from_secs(4))
        })
        .await
        .map_err(|e| e.to_string())?
    }

    pub async fn get_properties(&self, props: &[(i64, i64)]) -> Result<Value, String> {
        let params = Value::Array(
            props
                .iter()
                .map(|(s, p)| json!({ "did": "0", "siid": s, "piid": p }))
                .collect(),
        );
        self.command("get_properties", params).await
    }

    pub async fn set_property(&self, siid: i64, piid: i64, value: Value) -> Result<Value, String> {
        let r = self
            .command(
                "set_properties",
                json!([{ "did": "0", "siid": siid, "piid": piid, "value": value.clone() }]),
            )
            .await;
        if r.is_ok() {
            self.latch_set(siid, piid, value);
        }
        r
    }

    /// Trust a value we just set over the poll cache for a short while.
    fn latch_set(&self, siid: i64, piid: i64, value: Value) {
        self.state
            .lock()
            .unwrap()
            .set_latch
            .insert(pkey(siid, piid), (value, epoch() + SET_LATCH_SECS));
    }

    /// Like `set_property` but with a long timeout and a logged reply, for the
    /// slow map-mutating properties (forbidden zones / virtual walls).
    pub async fn set_property_slow(
        &self,
        siid: i64,
        piid: i64,
        value: Value,
    ) -> Result<Value, String> {
        let state = self.state.clone();
        let params = json!([{ "did": "0", "siid": siid, "piid": piid, "value": value.clone() }]);
        let r = tokio::task::spawn_blocking(move || {
            command_sync(&state, "set_properties", params, Duration::from_secs(25))
        })
        .await
        .map_err(|e| e.to_string())?;
        crate::log_info!("[b108gl] set_slow siid{siid}/piid{piid} -> {r:?}");
        if r.is_ok() {
            self.latch_set(siid, piid, value);
        }
        r
    }

    pub async fn action(&self, siid: i64, aiid: i64, args: Value) -> Result<Value, String> {
        let did = self.did().unwrap_or_else(|| "0".into());
        self.command(
            "action",
            json!({ "did": did, "siid": siid, "aiid": aiid, "in": args }),
        )
        .await
    }

    /// Like `action` but with a long timeout and a logged reply, for slow
    /// map-mutating actions (room split).
    pub async fn action_slow(&self, siid: i64, aiid: i64, args: Value) -> Result<Value, String> {
        let did = self.did().unwrap_or_else(|| "0".into());
        let state = self.state.clone();
        let params = json!({ "did": did, "siid": siid, "aiid": aiid, "in": args });
        let r = tokio::task::spawn_blocking(move || {
            command_sync(&state, "action", params, Duration::from_secs(25))
        })
        .await
        .map_err(|e| e.to_string())?;
        crate::log_info!("[b108gl] action_slow siid{siid}/aiid{aiid} -> {r:?}");
        r
    }
}

impl Default for Transport {
    fn default() -> Self {
        Self::new(8080)
    }
}

// --- the blocking loopback (ported from b108gl-local) ---

fn stop_stock_miio() {
    let _ = std::process::Command::new("killall")
        .arg("-9")
        .arg("miio_client")
        .status();
}

fn miot_listen(bind: &str, state: State) {
    let listener = loop {
        stop_stock_miio();
        std::thread::sleep(Duration::from_millis(300));
        match TcpListener::bind(bind) {
            Ok(l) => break l,
            Err(e) => {
                crate::log_info!("[b108gl] bind {bind} failed ({e}); retrying");
                std::thread::sleep(Duration::from_millis(700));
            }
        }
    };
    crate::log_info!("[b108gl] MIOT listening on {bind}");
    for c in listener.incoming() {
        if let Ok(s) = c {
            let peer = s.peer_addr().map(|a| a.to_string()).unwrap_or_default();
            let st = state.clone();
            std::thread::spawn(move || miot_conn(s, peer, st));
        }
    }
}

fn poller(state: State) {
    let fast: &[(i64, i64)] = &[(2, 1), (2, 4), (3, 1), (3, 2)];
    loop {
        std::thread::sleep(Duration::from_secs(5));
        if state.lock().unwrap().control.is_some() {
            let params = Value::Array(
                fast.iter()
                    .map(|(s, p)| json!({ "did": "0", "siid": s, "piid": p }))
                    .collect(),
            );
            let _ = command_sync(&state, "get_properties", params, Duration::from_secs(4));
        }
    }
}

fn write_obj(w: &mut TcpStream, msg: &str) {
    let _ = w.write_all(msg.as_bytes());
    let _ = w.flush();
}

/// Pull one top-level JSON object off the front of `buf` (brace-depth,
/// string/escape aware), skipping leading whitespace/NUL delimiters.
fn next_json(buf: &mut Vec<u8>) -> Option<Vec<u8>> {
    let mut start = 0;
    while start < buf.len() && matches!(buf[start], b' ' | b'\n' | b'\r' | b'\t' | 0) {
        start += 1;
    }
    if start > 0 {
        buf.drain(0..start);
    }
    if buf.is_empty() || buf[0] != b'{' {
        return None;
    }
    let (mut depth, mut instr, mut esc) = (0i32, false, false);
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

fn miot_conn(mut s: TcpStream, peer: String, state: State) {
    let mut w = match s.try_clone() {
        Ok(w) => w,
        Err(_) => return,
    };
    s.set_read_timeout(Some(Duration::from_secs(600))).ok();
    let mut buf: Vec<u8> = Vec::with_capacity(8192);
    let mut tmp = [0u8; 16384];
    let mut is_control = false;
    loop {
        match s.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                while let Some(obj) = next_json(&mut buf) {
                    route(&obj, &mut w, &peer, &mut is_control, &s, &state);
                }
            }
            Err(ref e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(_) => break,
        }
    }
    if is_control {
        let mut st = state.lock().unwrap();
        if st.control_peer.as_deref() == Some(peer.as_str()) {
            st.control = None;
            st.control_peer = None;
        }
    }
}

fn mark_control(sock: &TcpStream, peer: &str, is_control: &mut bool, state: &State) {
    if *is_control {
        return;
    }
    if let Ok(clone) = sock.try_clone() {
        let mut st = state.lock().unwrap();
        st.control = Some(clone);
        st.control_peer = Some(peer.to_string());
        *is_control = true;
        crate::log_info!("[b108gl] control connection = {peer}");
    }
}

fn route(
    obj: &[u8],
    w: &mut TcpStream,
    peer: &str,
    is_control: &mut bool,
    sock: &TcpStream,
    state: &State,
) {
    let v: Value = match serde_json::from_slice(obj) {
        Ok(v) => v,
        Err(_) => return,
    };

    // A reply to one of OUR commands?
    if v.get("result").is_some() || v.get("error").is_some() {
        if let Some(arr) = v.get("result").and_then(|r| r.as_array()) {
            absorb_props(arr, state);
        }
        if let Some(id) = v.get("id").and_then(Value::as_i64) {
            let tx = state.lock().unwrap().pending.remove(&id);
            if let Some(tx) = tx {
                let _ = tx.send(v);
            }
        }
        return;
    }

    let method = v.get("method").and_then(Value::as_str).unwrap_or("");
    let r = v.get("id").and_then(Value::as_i64);
    match method {
        "_internal.hello" => write_obj(w, r#"{"method":"_internal.hellores"}"#),
        "local.query_status" => {
            if let Some(r) = r {
                write_obj(
                    w,
                    &format!(r#"{{"id":{r},"method":"local.status","params":"cloud_connected"}}"#),
                );
            }
            mark_control(sock, peer, is_control, state);
        }
        "local.query_time" => {
            if let Some(r) = r {
                write_obj(
                    w,
                    &format!(r#"{{"id":{r},"method":"local.time","params":{}}}"#, epoch()),
                );
            }
        }
        "local.query_did" => {
            if let Some(r) = r {
                write_obj(w, &format!(r#"{{"id":{r},"method":"local.did","params":0}}"#));
            }
        }
        "properties_changed" => {
            if let Some(arr) = v.get("params").and_then(|p| p.as_array()) {
                absorb_props(arr, state);
            }
            mark_control(sock, peer, is_control, state);
        }
        "event_occured" => {
            mark_control(sock, peer, is_control, state);
        }
        // Cloud-object (FDS) sync. Reply fast so MiCloudTcp never busy-waits
        // (the anti-stall that keeps cleaning from quitting). For the map-upload
        // calls we hand the app OUR OWN url so the processed map (rooms + grid, the
        // app-quality data) is PUT to us and captured at `/mapup`; everything else
        // gets a fast error. Response shape mirrors Valetudo's cloud emulation and
        // libsweep's parser (each element needs url+obj_name+expires_time, no
        // null-check; urls[] length == #indexes, same order, echoed id).
        m if m.starts_with("_sync.") => {
            if let Some(r) = r {
                if m.contains("gen_tmp_url")
                    || m.contains("presigned_url")
                    || m.contains("batch_gen_room_up_url")
                {
                    let exp = epoch() + 900;
                    let params = v.get("params");
                    let key = params
                        .and_then(|p| p.get("suffix"))
                        .and_then(|x| x.as_str())
                        .unwrap_or("urls")
                        .to_string();
                    let port = state.lock().unwrap().http_port;
                    let base =
                        format!("http://127.0.0.1:{port}/mapup?ts={exp}&suffix={key}&Expires={exp}");
                    let idxs = || -> Vec<i64> {
                        params
                            .and_then(|p| p.get("indexes"))
                            .and_then(|x| x.as_array())
                            .map(|a| a.iter().filter_map(|e| e.as_i64()).collect())
                            .unwrap_or_else(|| vec![0, 1])
                    };
                    let body = if m.contains("batch_gen_room_up_url") {
                        let items: Vec<String> = idxs()
                            .iter()
                            .map(|i| format!(r#""{base}&index={i}&method={m}""#))
                            .collect();
                        format!(r#"{{"id":{r},"result":[{}]}}"#, items.join(","))
                    } else if m.contains("presigned") {
                        let inner = format!(
                            r#"{{"url":"{base}&method={m}","ok":true,"expires_time":{exp},"obj_name":"mo{exp}","method":"PUT","pwd":"helloworld"}}"#
                        );
                        format!(r#"{{"id":{r},"result":{{"ok":true,"{key}":{inner}}}}}"#)
                    } else {
                        let items: Vec<String> = idxs()
                            .iter()
                            .map(|i| format!(
                                r#"{{"url":"{base}&index={i}&method={m}","obj_name":"mo{exp}/{i}","method":"PUT","expires_time":{exp}}}"#
                            ))
                            .collect();
                        format!(
                            r#"{{"id":{r},"result":{{"ok":true,"{key}":[{}]}}}}"#,
                            items.join(",")
                        )
                    };
                    write_obj(w, &body);
                } else {
                    write_obj(
                        w,
                        &format!(r#"{{"id":{r},"error":{{"code":-1,"message":"local: no cloud"}}}}"#),
                    );
                }
            }
        }
        // Never leave an id-bearing request unanswered (would stall MiCloudTcp).
        _ => {
            if !method.starts_with("_internal.") {
                if let Some(r) = r {
                    write_obj(w, &format!(r#"{{"id":{r},"result":["ok"]}}"#));
                }
            }
        }
    }
}

fn absorb_props(arr: &[Value], state: &State) {
    let mut st = state.lock().unwrap();
    let mut touched = false;
    for it in arr {
        if let (Some(s), Some(p)) = (
            it.get("siid").and_then(Value::as_i64),
            it.get("piid").and_then(Value::as_i64),
        ) {
            if let Some(val) = it.get("value") {
                st.props.insert(pkey(s, p), val.clone());
                touched = true;
            }
        }
        if st.did.is_none() {
            if let Some(d) = it.get("did").and_then(Value::as_str) {
                if d != "0" && !d.is_empty() {
                    st.did = Some(d.to_string());
                }
            }
        }
    }
    if touched {
        st.updated = epoch();
    }
}

fn command_sync(
    state: &State,
    method: &str,
    params: Value,
    timeout: Duration,
) -> Result<Value, String> {
    let (tx, rx) = mpsc::channel();
    let (id, mut control) = {
        let mut st = state.lock().unwrap();
        let control = st.control.as_ref().and_then(|c| c.try_clone().ok());
        let id = st.next_id;
        st.next_id += 1;
        if control.is_some() {
            st.pending.insert(id, tx);
        }
        (id, control)
    };
    let Some(control) = control.as_mut() else {
        return Err("robot control connection not established".into());
    };
    let msg = json!({ "id": id, "method": method, "params": params });
    write_obj(control, &msg.to_string());
    match rx.recv_timeout(timeout) {
        Ok(v) => Ok(v),
        Err(_) => {
            state.lock().unwrap().pending.remove(&id);
            Err(format!("timeout waiting for {method} reply"))
        }
    }
}
