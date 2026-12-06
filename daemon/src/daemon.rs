//! Production daemon for the Xiaomi S20+ (xiaomi.vacuum.b108gl).
//!
//! Impersonates `miio_client` on the loopback control ports (`:54322`, `:54323`),
//! speaking the plaintext MIOT JSON-RPC the robot app (`wifi_app_server` /
//! `libsweep_iot` `MiCloudTcp`) expects. Maintains a live state model from the
//! `properties_changed` / `event_occured` stream (plus `get_properties`), and
//! exposes a small HTTP API + web UI on `:80`.
//!
//! Protocol per b108gl-local/LOCAL_PROTOCOL_54322.md (confirmed on hardware):
//!   - raw compact JSON, one object per write(), brace-scan inbound
//!   - every message WE send begins with `{"id":` EXCEPT `_internal.hellores`
//!   - no auth of any kind
//!
//! Nothing moves unless an HTTP control request asks it to.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn pkey(siid: i64, piid: i64) -> u64 {
    ((siid as u64) << 16) | (piid as u64 & 0xffff)
}

struct Shared {
    /// (siid,piid) -> last seen value
    props: HashMap<u64, Value>,
    did: Option<String>,
    updated: u64,
    /// writer clone of the current MIOT control connection
    control: Option<TcpStream>,
    control_peer: Option<String>,
    next_id: i64,
    /// id -> response channel for in-flight commands we originated
    pending: HashMap<i64, mpsc::Sender<Value>>,
    events: Vec<Value>, // recent event_occured (capped)
}

type State = Arc<Mutex<Shared>>;

pub fn run(miot_binds: &[&str], http_bind: &str) -> std::io::Result<()> {
    let state: State = Arc::new(Mutex::new(Shared {
        props: HashMap::new(),
        did: None,
        updated: 0,
        control: None,
        control_peer: None,
        next_id: 1,
        pending: HashMap::new(),
        events: Vec::new(),
    }));

    for b in miot_binds {
        let b = b.to_string();
        let st = state.clone();
        std::thread::spawn(move || miot_listen(&b, st));
    }

    {
        let st = state.clone();
        std::thread::spawn(move || poller(st));
    }

    if let Ok(addr) = std::env::var("B108GL_MQTT") {
        let user = std::env::var("B108GL_MQTT_USER").ok();
        let pass = std::env::var("B108GL_MQTT_PASS").ok();
        let prefix = std::env::var("B108GL_MQTT_PREFIX").unwrap_or_else(|_| "b108gl".to_string());
        eprintln!("[daemon] MQTT bridge enabled -> {addr}");
        let st = state.clone();
        std::thread::spawn(move || mqtt_bridge(st, addr, user, pass, prefix));
    }

    eprintln!("[daemon] HTTP UI/API on {http_bind}");
    http_serve(http_bind, state)
}

/// Fast-changing readable properties, polled every cycle.
const FAST_PROPS: &[(i64, i64)] = &[
    (2, 1), (2, 2), (2, 3), (2, 5), (2, 6), (2, 8), (2, 9),
    (3, 1), (3, 2), (6, 1), (6, 9), (7, 1), (7, 4),
];
/// Full readable MIOT-spec surface, polled less often (settings/consumables/etc.).
const ALL_PROPS: &[(i64, i64)] = &[
    (2, 1), (2, 2), (2, 3), (2, 4), (2, 5), (2, 6), (2, 7), (2, 8), (2, 9),
    (2, 10), (2, 11), (2, 12), (2, 13), (2, 16), (2, 17), (2, 18), (2, 19), (2, 20), (2, 21),
    (3, 1), (3, 2), (3, 3),
    (4, 1), (4, 2),
    (5, 1), (5, 2),
    (6, 1), (6, 2), (6, 3), (6, 4), (6, 5), (6, 6), (6, 7), (6, 8), (6, 9), (6, 10), (6, 11), (6, 13),
    (7, 1), (7, 2), (7, 3), (7, 4), (7, 5), (7, 6), (7, 9),
    (8, 1), (8, 2), (9, 1), (9, 2), (10, 1), (10, 2), (11, 1), (11, 2),
];

fn props_value(ps: &[(i64, i64)]) -> Value {
    Value::Array(
        ps.iter()
            .map(|(s, p)| json!({ "did": "0", "siid": s, "piid": p }))
            .collect(),
    )
}

/// Poll reads only — side-effect-free, no movement. Fast set every 5s; the full
/// spec surface every ~20s, in small batches to respect the channel's per-call limit.
fn poller(state: State) {
    let fast = props_value(FAST_PROPS);
    let full: Vec<Value> = ALL_PROPS.chunks(12).map(props_value).collect();
    let mut cycle: u32 = 0;
    loop {
        std::thread::sleep(Duration::from_secs(5));
        let connected = state.lock().unwrap().control.is_some();
        if connected {
            let _ = command(&state, "get_properties", fast.clone(), Duration::from_secs(4));
            if cycle % 4 == 0 {
                for b in &full {
                    let _ = command(&state, "get_properties", b.clone(), Duration::from_secs(4));
                }
            }
        }
        cycle = cycle.wrapping_add(1);
    }
}

// ---------------------------------------------------------------------------
// MIOT side
// ---------------------------------------------------------------------------

fn stop_stock_miio() {
    // We need to own :54322. The stock miio_client (and its helper respawner)
    // otherwise holds it. One kill per bind attempt wins the race.
    let _ = std::process::Command::new("killall")
        .arg("-9")
        .arg("miio_client")
        .status();
}

fn miot_listen(bind: &str, state: State) {
    // Bind with retry, killing stock miio_client each attempt (it respawns).
    let listener = loop {
        stop_stock_miio();
        std::thread::sleep(Duration::from_millis(300));
        match TcpListener::bind(bind) {
            Ok(l) => break l,
            Err(e) => {
                eprintln!("[daemon] bind {bind} failed ({e}); retrying");
                std::thread::sleep(Duration::from_millis(700));
            }
        }
    };
    eprintln!("[daemon] MIOT listening on {bind}");
    for c in listener.incoming() {
        match c {
            Ok(s) => {
                let peer = s.peer_addr().map(|a| a.to_string()).unwrap_or_default();
                let st = state.clone();
                std::thread::spawn(move || miot_conn(s, peer, st));
            }
            Err(e) => eprintln!("[daemon] accept {bind}: {e}"),
        }
    }
}

fn write_obj(w: &mut TcpStream, msg: &str) {
    // one object per write(), no delimiter
    let _ = w.write_all(msg.as_bytes());
    let _ = w.flush();
}

/// Pull one complete top-level JSON object off the front of `buf` (brace-depth,
/// string/escape aware), skipping leading whitespace/NUL delimiters.
fn next_json(buf: &mut Vec<u8>) -> Option<Vec<u8>> {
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
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                continue
            }
            Err(_) => break,
        }
    }
    // If this was the control connection, clear it.
    if is_control {
        let mut st = state.lock().unwrap();
        if st.control_peer.as_deref() == Some(peer.as_str()) {
            st.control = None;
            st.control_peer = None;
            eprintln!("[daemon] control connection {peer} closed");
        }
    }
}

/// Register this connection as the MIOT control channel (the one we push
/// get/set/action onto).
fn mark_control(sock: &TcpStream, peer: &str, is_control: &mut bool, state: &State) {
    if *is_control {
        return;
    }
    if let Ok(clone) = sock.try_clone() {
        let mut st = state.lock().unwrap();
        st.control = Some(clone);
        st.control_peer = Some(peer.to_string());
        *is_control = true;
        eprintln!("[daemon] control connection = {peer}");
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

    // Reply to one of OUR commands (get/set/action)?
    if v.get("result").is_some() || v.get("error").is_some() {
        eprintln!(
            "[daemon] <<< result id={:?} items={}",
            v.get("id"),
            v.get("result").and_then(|r| r.as_array()).map(|a| a.len()).unwrap_or(0)
        );
        if let Some(arr) = v.get("result").and_then(|r| r.as_array()) {
            absorb_props(arr, state); // keep state fresh from command results
        }
        if let Some(id) = v.get("id").and_then(|x| x.as_i64()) {
            let tx = {
                let mut st = state.lock().unwrap();
                st.pending.remove(&id)
            };
            if let Some(tx) = tx {
                let _ = tx.send(v);
            }
        }
        return;
    }

    let method = v.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let r = v.get("id").and_then(|x| x.as_i64());
    if method != "_internal.hello" {
        let n = v.get("params").and_then(|p| p.as_array()).map(|a| a.len());
        eprintln!("[daemon] <<< {peer} {method} id={r:?} params_items={n:?}");
    }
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
            let mut st = state.lock().unwrap();
            st.events.push(v.clone());
            let len = st.events.len();
            if len > 50 {
                st.events.drain(0..len - 50);
            }
        }
        // Cloud-object (FDS) sync. The robot resolves a saved map's obj_name into
        // a download URL via these _sync.* calls (gen_tmp_url_v3 / gen_presigned_url
        // / get_devicelog_url). Our old catch-all DROPPED them, so MiCloudTcp busy-
        // waited for seconds and app_server concluded "no cloud map" -> report map
        // num=0 -> SLAM local_map_reset -> empty clean, and the is_cloud_ready
        // reconcile then deleted MAP_*. Reply immediately so it never stalls.
        // (Tier 1: fast error = app_server skips the cloud step like true stock.)
        // Full request is logged so we can capture the exact shape for Tier 2
        // (serving the saved map back over our own HTTP /fds endpoint).
        m if m.starts_with("_sync.") => {
            eprintln!("[daemon] <<< SYNC method={m} id={r:?} full={v}");
            if let Some(r) = r {
                // Tier 2: EMULATE the cloud upload target. During cleaning the robot
                // uploads the PROCESSED map object (live occupancy + rooms, the exact
                // data the app renders) via gen_tmp_url_v3 / gen_presigned_url_v3 ->
                // PUT. We hand it OUR OWN url so it uploads to us (captured at /mapup).
                if m.contains("gen_tmp_url") || m.contains("presigned_url") || m.contains("batch_gen_room_up_url") {
                    // Response shape mirrors Valetudo's cloud emulation (MiioValetudoRobot):
                    //   result = { ok:true, <key>: [ {url,obj_name,method,expires_time}, ... ] }
                    // where <key> = params.suffix (else "urls"); presigned returns one object;
                    // batch_gen_room_up_url returns a bare array of url strings.
                    let exp = epoch() + 900;
                    let params = v.get("params");
                    let key = params
                        .and_then(|p| p.get("suffix"))
                        .and_then(|x| x.as_str())
                        .unwrap_or("urls")
                        .to_string();
                    let base = format!("http://127.0.0.1/mapup?ts={exp}&suffix={key}&Expires={exp}");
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
                        format!(r#"{{"id":{r},"result":{{"ok":true,"{key}":[{}]}}}}"#, items.join(","))
                    };
                    eprintln!("[daemon] >>> MAPURL {body}");
                    write_obj(w, &body);
                } else {
                    write_obj(
                        w,
                        &format!(r#"{{"id":{r},"error":{{"code":-1,"message":"local: no cloud"}}}}"#),
                    );
                }
            }
        }
        // Generic safety net: never leave an id-bearing request unanswered, or
        // MiCloudTcp stalls waiting for a matching reply. Log the full message so
        // we can model it later; ack unmodeled requests; keep ignoring reply-less
        // notifications (_internal.* / properties_changed / event_occured).
        _ => {
            if !method.starts_with("_internal.")
                && method != "properties_changed"
                && method != "event_occured"
            {
                eprintln!("[daemon] <<< UNMODELED method={method} id={r:?} full={v}");
                if let Some(r) = r {
                    write_obj(w, &format!(r#"{{"id":{r},"result":["ok"]}}"#));
                }
            }
        }
    }
}

/// Update the shared prop map from an array of {siid,piid,value[,did]} items.
fn absorb_props(arr: &[Value], state: &State) {
    let mut st = state.lock().unwrap();
    let mut touched = false;
    for it in arr {
        let siid = it.get("siid").and_then(|x| x.as_i64());
        let piid = it.get("piid").and_then(|x| x.as_i64());
        if let (Some(s), Some(p)) = (siid, piid) {
            if let Some(val) = it.get("value") {
                st.props.insert(pkey(s, p), val.clone());
                touched = true;
            }
        }
        if st.did.is_none() {
            if let Some(d) = it.get("did").and_then(|x| x.as_str()) {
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

/// Send a command to the robot on the control connection and wait for its reply.
fn command(state: &State, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
    let (tx, rx) = mpsc::channel();
    {
        let mut st = state.lock().unwrap();
        let id = st.next_id;
        st.next_id += 1;
        let msg = json!({"id": id, "method": method, "params": params});
        let bytes = serde_json::to_vec(&msg).map_err(|e| e.to_string())?;
        let mut w = match st.control.as_ref() {
            Some(c) => c.try_clone().map_err(|e| e.to_string())?,
            None => return Err("robot not connected yet".into()),
        };
        st.pending.insert(id, tx);
        if let Err(e) = w.write_all(&bytes).and_then(|_| w.flush()) {
            st.pending.remove(&id);
            return Err(e.to_string());
        }
        eprintln!("[daemon] >>> {}", String::from_utf8_lossy(&bytes));
    }
    rx.recv_timeout(timeout)
        .map_err(|_| "timeout waiting for robot".to_string())
}

// ---------------------------------------------------------------------------
// State derivation
// ---------------------------------------------------------------------------

fn status_name(n: i64) -> &'static str {
    match n {
        1 => "standby",
        2 => "charging",
        3 => "charge-resume",
        4 => "cleaning",
        5 => "paused",
        6 => "returning",
        7 => "remote",
        8 => "full-charged",
        9 => "mapping",
        10 => "upgrading",
        _ => "unknown",
    }
}

/// Fault (siid 2 / piid 2) is a bitmask. Bit order taken from the firmware's
/// fault-flag table in wifi_app_server (definition order). Confirmed against the
/// live robot: bit3 (lds) matched the spoken "laser sensor" prompt, bit13
/// (front_board) the unseated bumper, bit18 (host_trapped) the "stuck" behaviour.
const FAULT_BITS: &[&str] = &[
    "Firmware coredump",                                                    // 0 coredump
    "Firmware upgrade fault",                                               // 1 upgrade
    "Wi-Fi fault",                                                          // 2 wifi
    "Laser distance sensor (LDS/lidar) fault - clean/unblock the lidar turret", // 3 lds
    "Side-view (edge) sensor fault",                                        // 4 edge_sensor
    "Downward (cliff) sensor fault",                                        // 5 look_down
    "IMU (gyro) fault",                                                     // 6 imu
    "Drive wheel fault",                                                    // 7 wheel
    "Fan fault",                                                            // 8 fan
    "Main (rolling) brush fault",                                           // 9 main_brush
    "Side (edge) brush fault",                                             // 10 edge_brush
    "Mop fault",                                                           // 11 mop
    "Water pump fault",                                                    // 12 water_pump
    "Front bumper (collision plate) fault - reseat the bumper",           // 13 front_board
    "Laser (LDS) board fault",                                            // 14 lds_board
    "Battery fault",                                                      // 15 battary
    "Charging fault",                                                    // 16 charge
    "Real-time clock fault",                                             // 17 rtc
    "Robot trapped / stuck - can't make progress",                      // 18 host_trapped
];

fn decode_fault(v: u32) -> Vec<String> {
    let mut out = Vec::new();
    for (i, msg) in FAULT_BITS.iter().enumerate() {
        if v & (1u32 << i) != 0 {
            out.push((*msg).to_string());
        }
    }
    let known: u32 = (1u32 << FAULT_BITS.len()) - 1;
    if v & !known != 0 {
        out.push(format!("Other firmware flags 0x{:x}", v & !known));
    }
    out
}

/// Known composite fault values -> a single primary, actionable message.
/// Bit order confirmed by RE of wifi_app_server's fault-name table (validated:
/// lds/lds_board/front_board/host_trapped). 0x4E20A was observed to toggle
/// atomically (0x4E20A <-> 0), i.e. one failure mode, not independent faults;
/// the robot voices it as the laser (LDS) sensor ("clean it").
const KNOWN_FAULTS: &[(u32, &str)] = &[
    (0x4E20A, "Laser distance sensor (LDS) failure - the robot is blind and cannot navigate. Clean/unblock the spinning lidar turret (also reseat the front bumper)."),
];

fn fault_summary(v: u32) -> Option<&'static str> {
    KNOWN_FAULTS.iter().find(|(c, _)| *c == v).map(|(_, m)| *m)
}

fn get_prop(st: &Shared, s: i64, p: i64) -> Option<Value> {
    st.props.get(&pkey(s, p)).cloned()
}

fn as_i(v: &Option<Value>) -> Option<i64> {
    v.as_ref().and_then(|x| x.as_i64())
}

fn state_json(state: &State) -> Value {
    let st = state.lock().unwrap();
    let status = as_i(&get_prop(&st, 2, 1));
    let position = get_prop(&st, 7, 4).and_then(|v| {
        // value is a JSON string like {"position":[x,y,ang]}
        v.as_str()
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .and_then(|o| o.get("position").cloned())
    });
    let area = as_i(&get_prop(&st, 2, 5));
    let fault = as_i(&get_prop(&st, 2, 2));
    let raw: HashMap<String, Value> = st
        .props
        .iter()
        .map(|(k, v)| (format!("{}/{}", *k >> 16, *k & 0xffff), v.clone()))
        .collect();
    json!({
        "connected": st.control.is_some(),
        "control_peer": st.control_peer,
        "updated": st.updated,
        "age_s": epoch().saturating_sub(st.updated),
        "did": st.did,
        "status": { "raw": status, "name": status.map(status_name) },
        "fault": fault,
        "fault_flags": fault.filter(|v| *v != 0).map(|v| decode_fault(v as u32)),
        "fault_text": fault.filter(|v| *v != 0).map(|v| {
            fault_summary(v as u32)
                .map(|s| s.to_string())
                .unwrap_or_else(|| decode_fault(v as u32).join("; "))
        }),
        "battery": as_i(&get_prop(&st, 3, 1)),
        "charging": as_i(&get_prop(&st, 3, 2)),
        "fan": as_i(&get_prop(&st, 2, 8)),
        "water": as_i(&get_prop(&st, 2, 9)),
        "mop_type": as_i(&get_prop(&st, 2, 3)),
        "clean_area_m2": area.map(|a| a as f64 * 0.01),
        "clean_time_s": as_i(&get_prop(&st, 2, 6)),
        "map_obj": get_prop(&st, 7, 1),
        "position": position,
        "props": raw,
    })
}

/// Path of the ACTIVE map: the newest `/data/hoslam/MAP_<n>` by mtime, so new maps
/// and map switches are followed automatically. Override with B108GL_MAP; the
/// directory is B108GL_MAP_DIR (default /data/hoslam).
fn map_path() -> String {
    if let Ok(p) = std::env::var("B108GL_MAP") {
        return p;
    }
    let dir = std::env::var("B108GL_MAP_DIR").unwrap_or_else(|_| "/data/hoslam".into());
    let best = std::fs::read_dir(&dir).ok().into_iter().flatten().flatten().filter_map(|e| {
        let fname = e.file_name();
        let name = fname.to_str()?;
        if !(name.starts_with("MAP_") && name.len() > 4 && name[4..].bytes().all(|b| b.is_ascii_digit())) {
            return None;
        }
        let mt = e.metadata().and_then(|m| m.modified()).ok()?;
        Some((mt, e.path().to_string_lossy().into_owned()))
    }).max_by_key(|(t, _)| *t);
    best.map(|(_, p)| p).unwrap_or_else(|| format!("{}/MAP_4", dir))
}

/// Parse room-segmentation records (name + polygon in metres) from the bmap file.
/// The occupancy grid is AES-encrypted, but the room metadata tail is plaintext:
/// a length-prefixed name, then an i32 point count and count*(f32 x, f32 y).
fn parse_rooms(data: &[u8]) -> Vec<(String, Vec<(f32, f32)>)> {
    let n = data.len();
    let mut out: Vec<(String, Vec<(f32, f32)>)> = Vec::new();
    let mut i = 0usize;
    while i + 2 < n {
        let l = data[i] as usize;
        if (3..=40).contains(&l) && i + 1 + l + 1 <= n {
            let nb = &data[i + 1..i + 1 + l];
            if nb[0].is_ascii_alphabetic()
                && nb.iter().all(|&c| (0x20..0x7f).contains(&c))
                && data[i + 1 + l] == 0
            {
                let name_end = i + 1 + l;
                let scan_end = (name_end + 160).min(n.saturating_sub(4));
                let mut p = name_end;
                let mut found: Option<usize> = None;
                while p <= scan_end {
                    let cnt =
                        u32::from_le_bytes([data[p], data[p + 1], data[p + 2], data[p + 3]]) as usize;
                    if (3..=4000).contains(&cnt) && p + 4 + cnt * 8 <= n {
                        let mut ok = true;
                        for k in 0..cnt.min(10) {
                            let o = p + 4 + k * 8;
                            let x = f32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]);
                            let y = f32::from_le_bytes([data[o + 4], data[o + 5], data[o + 6], data[o + 7]]);
                            if !(x > -80.0 && x < 80.0 && y > -80.0 && y < 80.0) {
                                ok = false;
                                break;
                            }
                        }
                        if ok {
                            found = Some(p);
                            break;
                        }
                    }
                    p += 1;
                }
                if let Some(cp) = found {
                    let cnt =
                        u32::from_le_bytes([data[cp], data[cp + 1], data[cp + 2], data[cp + 3]]) as usize;
                    let mut pts = Vec::with_capacity(cnt);
                    for k in 0..cnt {
                        let o = cp + 4 + k * 8;
                        let x = f32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]);
                        let y = f32::from_le_bytes([data[o + 4], data[o + 5], data[o + 6], data[o + 7]]);
                        pts.push((x, y));
                    }
                    out.push((String::from_utf8_lossy(nb).trim().to_string(), pts));
                    i = cp + 4 + cnt * 8;
                    continue;
                }
            }
        }
        i += 1;
    }
    // keep the largest polygon per unique name, sorted for stable colours
    let mut best: std::collections::BTreeMap<String, Vec<(f32, f32)>> =
        std::collections::BTreeMap::new();
    for (name, pts) in out {
        let e = best.entry(name).or_default();
        if pts.len() > e.len() {
            *e = pts;
        }
    }
    best.into_iter().collect()
}

/// Decrypt the whole AES-ECB body of a map file, from the dynamically-found
/// encrypted-body start. In the result, offset 0 is the magic 0x55aaaa55.
fn decrypt_map_body(data: &[u8], key: &[u8; 16]) -> Option<Vec<u8>> {
    use aes::cipher::generic_array::GenericArray;
    use aes::cipher::{BlockDecrypt, KeyInit};
    use aes::Aes128;
    let (start, _) = map4_decrypt_header(data, key)?;
    let cipher = Aes128::new(GenericArray::from_slice(key));
    let body = &data[start..];
    let mut out = Vec::with_capacity(body.len());
    for b in 0..(body.len() / 16) {
        let s = b * 16;
        let mut blk = GenericArray::clone_from_slice(&body[s..s + 16]);
        cipher.decrypt_block(&mut blk);
        out.extend_from_slice(&blk);
    }
    Some(out)
}

/// Parse room polygons from a DECRYPTED bmap body. After the GRID chunk comes a
/// room table: u32 count, then fixed 276-byte records
/// [id u32, type u32=1, colour i32=-1, reserved u32, npts u32] + 32*(f32 x,f32 y),
/// of which only the first `npts` points are valid (the slot array is always 32).
/// Coordinates are world metres in the map's own origin=(0,0) frame.
fn parse_rooms_bmap(dec: &[u8]) -> Vec<(u32, Vec<(f32, f32)>)> {
    let g = match dec.windows(4).position(|w| w == b"GRID") {
        Some(g) => g,
        None => return Vec::new(),
    };
    if g + 12 > dec.len() {
        return Vec::new();
    }
    let glen = u32::from_le_bytes([dec[g + 8], dec[g + 9], dec[g + 10], dec[g + 11]]) as usize;
    let after = g + 12 + glen;
    if after + 12 > dec.len() {
        return Vec::new();
    }
    let count =
        u32::from_le_bytes([dec[after + 8], dec[after + 9], dec[after + 10], dec[after + 11]])
            as usize;
    if !(1..=256).contains(&count) {
        return Vec::new();
    }
    const SLOTS: usize = 32;
    const STRIDE: usize = 20 + SLOTS * 8;
    let mut out = Vec::with_capacity(count);
    let mut o = after + 12;
    for _ in 0..count {
        if o + STRIDE > dec.len() {
            break;
        }
        let id = u32::from_le_bytes([dec[o], dec[o + 1], dec[o + 2], dec[o + 3]]);
        let npts = u32::from_le_bytes([dec[o + 16], dec[o + 17], dec[o + 18], dec[o + 19]]) as usize;
        if (3..=SLOTS).contains(&npts) {
            let base = o + 20;
            let pts = (0..npts).map(|k| (f32le(dec, base + k * 8), f32le(dec, base + k * 8 + 4))).collect();
            out.push((id, pts));
        }
        o += STRIDE;
    }
    out
}

/// Rooms + frame for the active map: decrypted-bmap room table first, falling
/// back to the plaintext named-tail parser. Returns (rooms, origin, resolution).
fn extract_rooms(data: &[u8]) -> (Vec<(u32, String, Vec<(f32, f32)>)>, [f64; 2], f64) {
    if let Some(key) = map_key() {
        if let Some(dec) = decrypt_map_body(data, &key) {
            let res = if dec.len() > 12 { f32le(&dec, 8) as f64 } else { 0.05 };
            let origin = if dec.len() > 0x24 {
                [f32le(&dec, 0x1c) as f64, f32le(&dec, 0x20) as f64]
            } else {
                [0.0, 0.0]
            };
            let rs = parse_rooms_bmap(&dec);
            if !rs.is_empty() {
                let v = rs
                    .into_iter()
                    .map(|(id, pts)| (id, format!("Room {}", id + 1), pts))
                    .collect();
                return (v, origin, res);
            }
        }
    }
    let v = parse_rooms(data)
        .into_iter()
        .enumerate()
        .map(|(i, (n, pts))| (i as u32, n, pts))
        .collect();
    (v, [0.0, 0.0], 0.05)
}

// --- Tier-2: decode the captured cloud map object (the exact map the app renders).
// Flow: {"version":2,"data": base64(AES-128-CBC(zlib(JSON), key, iv="ABCDEF1234123412"))}
// JSON carries width/height/resolution/origin/pile + map_data = base64(zlib(raster)).
// The raster is one byte/cell = the ROOM ID it belongs to (0=unknown/furniture-hole).
fn mapup_key() -> Option<[u8; 16]> {
    let raw = std::env::var("B108GL_MAPUP_KEY")
        .ok()
        .or_else(|| std::fs::read_to_string("/data/rusttest/mapup.key").ok())?;
    let hex: String = raw.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() < 32 {
        return None;
    }
    let mut k = [0u8; 16];
    for i in 0..16 {
        k[i] = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(k)
}

fn b64_decode(s: &str) -> Vec<u8> {
    let mut t = [255u8; 256];
    for (i, c) in b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
        .iter()
        .enumerate()
    {
        t[*c as usize] = i as u8;
    }
    let (mut buf, mut bits) = (0u32, 0u32);
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    for &c in s.as_bytes() {
        let v = t[c as usize];
        if v == 255 {
            continue;
        }
        buf = (buf << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    out
}

fn aes_cbc_dec(data: &[u8], key: &[u8; 16], iv: &[u8; 16]) -> Vec<u8> {
    use cbc::cipher::generic_array::GenericArray;
    use cbc::cipher::{BlockDecryptMut, KeyIvInit};
    type Dec = cbc::Decryptor<aes::Aes128>;
    let mut dec = Dec::new(key.into(), iv.into());
    let n = data.len() / 16 * 16;
    let mut out = data[..n].to_vec();
    for chunk in out.chunks_mut(16) {
        dec.decrypt_block_mut(GenericArray::from_mut_slice(chunk));
    }
    out
}

fn inflate_zlib(data: &[u8]) -> Option<Vec<u8>> {
    miniz_oxide::inflate::decompress_to_vec_zlib(data).ok()
}

/// Decode a captured map object into its inner JSON.
fn decode_mapobj(raw: &[u8]) -> Option<Value> {
    let j: Value = serde_json::from_slice(raw).ok()?;
    let data = j.get("data")?.as_str()?;
    let ct = b64_decode(data);
    if ct.len() < 16 {
        return None;
    }
    let key = mapup_key()?;
    let pt = aes_cbc_dec(&ct, &key, b"ABCDEF1234123412");
    let inflated = inflate_zlib(&pt)?;
    serde_json::from_slice(&inflated).ok()
}

/// GET /api/appmap — the live app map: room-segmented occupancy raster + dock + frame,
/// decoded from the newest captured upload (`/data/rusttest/mapobj_*.bin`) that carries
/// `map_data`. This is byte-for-byte what the native app renders.
/// Local per-map room-name overrides (cloud-free; the map object's room_name is empty
/// without the cloud). Stored at /data/rusttest/roomnames.json = {"<map_id>":{"<room_id>":"name"}}.
fn room_names(map_id: i64) -> serde_json::Map<String, Value> {
    std::fs::read_to_string("/data/rusttest/roomnames.json")
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.get(&map_id.to_string()).and_then(|m| m.as_object()).cloned())
        .unwrap_or_default()
}
fn set_room_name(map_id: i64, room_id: i64, name: &str) -> bool {
    let path = "/data/rusttest/roomnames.json";
    let mut root: Value = std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| json!({}));
    let mk = map_id.to_string();
    if !root.get(&mk).map_or(false, |m| m.is_object()) {
        root[&mk] = json!({});
    }
    root[&mk][room_id.to_string()] = json!(name);
    std::fs::write(path, serde_json::to_vec(&root).unwrap_or_default()).is_ok()
}

fn appmap_json(state: &State, t: Duration) -> (String, String, String) {
    let active = active_map_id(state, t);
    let dir = "/data/rusttest";
    let mut cands: Vec<(std::time::SystemTime, std::path::PathBuf)> = std::fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let nm = p.file_name()?.to_str()?.to_string();
            if nm.starts_with("mapobj_") && nm.ends_with(".bin") {
                let mt = e.metadata().and_then(|m| m.modified()).ok()?;
                Some((mt, p))
            } else {
                None
            }
        })
        .collect();
    cands.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, p) in cands {
        let raw = match std::fs::read(&p) {
            Ok(r) => r,
            Err(_) => continue,
        };
        if let Some(j) = decode_mapobj(&raw) {
            // only serve the object for the map the robot currently has loaded
            if active.is_some() && j.get("map_id").and_then(|x| x.as_i64()) != active {
                continue;
            }
            if let Some(md) = j.get("map_data").and_then(|x| x.as_str()) {
                let raster = inflate_zlib(&b64_decode(md)).unwrap_or_default();
                let f = |k: &str| j.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0);
                let map_id = j.get("map_id").and_then(|x| x.as_i64()).unwrap_or(-1);
                let names = room_names(map_id);
                let rooms: Vec<Value> = j
                    .get("map_room_info")
                    .and_then(|x| x.as_array())
                    .map(|arr| {
                        arr.iter()
                            .map(|r| {
                                let mut o = r.clone();
                                let rid = r.get("room_id").and_then(|x| x.as_i64()).unwrap_or(0);
                                if let Some(n) = names.get(&rid.to_string()).and_then(|x| x.as_str()) {
                                    o["name"] = json!(n);
                                }
                                o
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                return ok_json(json!({
                    "ok": true,
                    "map_id": map_id,
                    "w": f("width"), "h": f("height"),
                    "res_m": f("resolution") / 1000.0,
                    "ox_m": f("origin_x") / 1000.0, "oy_m": f("origin_y") / 1000.0,
                    "pile": [f("pile_x") / 1000.0, f("pile_y") / 1000.0, f("pile_yaw")],
                    "rooms": rooms,
                    "room_attrs": j.get("room_attrs").cloned().unwrap_or(json!([])),
                    "cells": b64(&raster),
                    "source": p.to_string_lossy()
                }));
            }
        }
    }
    err_json("no decoded app-map yet - clean the active map once to capture one")
}

fn rooms_json(state: &State, t: Duration) -> (String, String, String) {
    let path = active_map_path(state, t);
    let data = match std::fs::read(&path) {
        Ok(d) => d,
        Err(e) => return err_json(&format!("read {}: {}", path, e)),
    };
    let (rooms, origin, res) = extract_rooms(&data);
    let arr: Vec<Value> = rooms
        .iter()
        .map(|(id, name, pts)| {
            let p: Vec<Value> = pts.iter().map(|(x, y)| json!([*x as f64, *y as f64])).collect();
            json!({ "id": id, "name": name, "points": p })
        })
        .collect();
    ok_json(json!({
        "ok": true, "source": path, "origin": origin, "res": res,
        "count": arr.len(), "rooms": arr
    }))
}

// ---------------------------------------------------------------------------
// Occupancy grid (walls) — decoded live from the SLAM debug dumps.
// demo_rplidar writes the fully-DECRYPTED grid to /mnt/milog/hoslam_log/p1 as an
// `amgz`/LZ4-wrapped 8-bit PGM, plus a `map.extra` (origin/resolution). We decode
// it here, so the real walls render with NO AES key needed. World (x,y) metres ->
// pixel: col = ox + x/res, row = oy - y/res.
// ---------------------------------------------------------------------------

fn milog_dir() -> String {
    std::env::var("B108GL_MILOG").unwrap_or_else(|_| "/mnt/milog/hoslam_log/p1".into())
}

/// Newest file in `dir` whose name contains `needle`, by mtime.
/// Parse a milog filename's leading `YYYYMMDD-HHMMSS` into pseudo-seconds — monotonic
/// enough to tell dumps of the SAME capture session apart from older ones.
fn fname_ts(name: &str) -> Option<i64> {
    let p = |a: usize, b: usize| name.get(a..b).and_then(|s| s.parse::<i64>().ok());
    if name.as_bytes().get(8) != Some(&b'-') {
        return None;
    }
    let (y, mon, day) = (p(0, 4)?, p(4, 6)?, p(6, 8)?);
    let (hh, mm, ss) = (p(9, 11)?, p(11, 13)?, p(13, 15)?);
    Some((((y * 13 + mon) * 32 + day) * 24 + hh) * 3600 + mm * 60 + ss)
}

/// File containing `needle` whose filename timestamp is closest to `ref_ts` (i.e. from
/// the same capture session). Falls back to newest-by-mtime when `ref_ts` is None.
fn nearest_with(dir: &str, needle: &str, ref_ts: Option<i64>) -> Option<std::path::PathBuf> {
    let rt = match ref_ts {
        Some(t) => t,
        None => return newest_with(dir, needle),
    };
    let mut best: Option<(i64, std::path::PathBuf)> = None;
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if let Some(nm) = p.file_name().and_then(|n| n.to_str()) {
            if nm.contains(needle) {
                if let Some(ts) = fname_ts(nm) {
                    let d = (ts - rt).abs();
                    if best.as_ref().map_or(true, |(bd, _)| d < *bd) {
                        best = Some((d, p));
                    }
                }
            }
        }
    }
    best.map(|(_, p)| p)
}

fn newest_with(dir: &str, needle: &str) -> Option<std::path::PathBuf> {
    let mut best: Option<(std::time::SystemTime, std::path::PathBuf)> = None;
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        let hit = p.file_name().and_then(|n| n.to_str()).map_or(false, |n| n.contains(needle));
        if !hit {
            continue;
        }
        if let Ok(mt) = e.metadata().and_then(|m| m.modified()) {
            if best.as_ref().map_or(true, |(b, _)| mt > *b) {
                best = Some((mt, p));
            }
        }
    }
    best.map(|(_, p)| p)
}

/// Decompress one LZ4 block (token nibbles, 0xFF length runs, 2-byte LE match
/// offset, minmatch 4) until `src` is consumed.
fn lz4_block(src: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(src.len() * 3 + 64);
    let (mut i, n) = (0usize, src.len());
    while i < n {
        let tok = src[i] as usize;
        i += 1;
        let mut lit = tok >> 4;
        if lit == 15 {
            while i < n {
                let b = src[i] as usize;
                i += 1;
                lit += b;
                if b != 255 {
                    break;
                }
            }
        }
        if i + lit > n {
            out.extend_from_slice(&src[i..n]);
            break;
        }
        out.extend_from_slice(&src[i..i + lit]);
        i += lit;
        if i + 2 > n {
            break;
        }
        let off = src[i] as usize | ((src[i + 1] as usize) << 8);
        i += 2;
        if off == 0 || off > out.len() {
            break;
        }
        let mut ml = tok & 0xf;
        if ml == 15 {
            while i < n {
                let b = src[i] as usize;
                i += 1;
                ml += b;
                if b != 255 {
                    break;
                }
            }
        }
        ml += 4;
        let mut s = out.len() - off;
        for _ in 0..ml {
            let b = out[s];
            out.push(b);
            s += 1;
        }
    }
    out
}

/// Decode an `amgz` stream: records of `"amgz" + u32 LE len + u32 field3 + LZ4 block`.
fn amgz_decode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + 12 <= data.len() {
        if &data[i..i + 4] != b"amgz" {
            i += 1;
            continue;
        }
        let clen = u32::from_le_bytes([data[i + 4], data[i + 5], data[i + 6], data[i + 7]]) as usize;
        let start = i + 12;
        let end = start.saturating_add(clen).min(data.len());
        if end <= start {
            break;
        }
        out.extend_from_slice(&lz4_block(&data[start..end]));
        i = end;
    }
    out
}

fn f32le(b: &[u8], o: usize) -> f32 {
    f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// Parse a binary PGM (P5): returns (w, h, one byte/cell).
fn parse_pgm(buf: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let start = if buf.starts_with(b"P5") {
        0
    } else {
        buf.windows(2).position(|w| w == b"P5")?
    };
    let b = &buf[start..];
    let nl = b.iter().position(|&c| c == b'\n')?;
    let hdr = std::str::from_utf8(&b[..nl]).ok()?;
    let mut it = hdr.split_whitespace();
    if it.next()? != "P5" {
        return None;
    }
    let w: usize = it.next()?.parse().ok()?;
    let h: usize = it.next()?.parse().ok()?;
    let ds = nl + 1;
    let want = w.checked_mul(h)?;
    if w == 0 || h == 0 || want > 4_000_000 || ds > b.len() {
        return None;
    }
    let avail = b.len() - ds;
    let take = want.min(avail);
    let mut cells = b[ds..ds + take].to_vec();
    cells.resize(want, 0x80);
    Some((w, h, cells))
}

/// Latest `map_cut=(Wf,Hf)->(Wp,Hp):L,R,T,B` crop offsets (left, top).
fn parse_map_cut(log: &[u8]) -> Option<(i64, i64)> {
    let needle = b"map_cut=(";
    let mut last = None;
    let mut from = 0usize;
    while from + needle.len() <= log.len() {
        match log[from..].windows(needle.len()).position(|w| w == needle) {
            Some(rel) => {
                let s = from + rel;
                let win_end = (s + 96).min(log.len());
                if let Some(cp) = log[s..win_end].windows(2).position(|w| w == b"):") {
                    let ns = s + cp + 2;
                    let mut e = ns;
                    while e < log.len() && (log[e].is_ascii_digit() || log[e] == b',') {
                        e += 1;
                    }
                    if let Ok(t) = std::str::from_utf8(&log[ns..e]) {
                        let nums: Vec<i64> = t.split(',').filter_map(|x| x.parse().ok()).collect();
                        if nums.len() >= 3 {
                            last = Some((nums[0], nums[2]));
                        }
                    }
                }
                from = s + needle.len();
            }
            None => break,
        }
    }
    last
}

fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity((data.len() + 2) / 3 * 4);
    for c in data.chunks(3) {
        let n = ((c[0] as u32) << 16)
            | ((*c.get(1).unwrap_or(&0) as u32) << 8)
            | (*c.get(2).unwrap_or(&0) as u32);
        s.push(T[(n >> 18 & 63) as usize] as char);
        s.push(T[(n >> 12 & 63) as usize] as char);
        s.push(if c.len() > 1 { T[(n >> 6 & 63) as usize] as char } else { '=' });
        s.push(if c.len() > 2 { T[(n & 63) as usize] as char } else { '=' });
    }
    s
}

/// Persistent cache for the decoded grid (the milog .pgm dump is cleared on
/// reboot, so once we have decoded a map we keep it in /data).
fn grid_cache_path() -> String {
    std::env::var("B108GL_GRID_CACHE").unwrap_or_else(|_| "/data/rusttest/grid.cache".into())
}

fn write_grid_cache(w: usize, h: usize, res: f32, ox: f32, oy: f32, aligned: bool, cells: &[u8]) {
    let mut v = Vec::with_capacity(25 + cells.len());
    v.extend_from_slice(b"GC02");
    v.extend_from_slice(&(w as u32).to_le_bytes());
    v.extend_from_slice(&(h as u32).to_le_bytes());
    v.extend_from_slice(&res.to_le_bytes());
    v.extend_from_slice(&ox.to_le_bytes());
    v.extend_from_slice(&oy.to_le_bytes());
    v.push(aligned as u8);
    v.extend_from_slice(cells);
    let p = grid_cache_path();
    let tmp = format!("{}.tmp", p);
    if std::fs::write(&tmp, &v).is_ok() {
        let _ = std::fs::rename(&tmp, &p);
    }
}

fn read_grid_cache() -> Option<(usize, usize, f32, f32, f32, bool, Vec<u8>)> {
    let v = std::fs::read(grid_cache_path()).ok()?;
    if v.len() < 25 || &v[0..4] != b"GC02" {
        return None;
    }
    let w = u32::from_le_bytes([v[4], v[5], v[6], v[7]]) as usize;
    let h = u32::from_le_bytes([v[8], v[9], v[10], v[11]]) as usize;
    let want = w.checked_mul(h)?;
    if 25 + want > v.len() {
        return None;
    }
    Some((
        w,
        h,
        f32le(&v, 12),
        f32le(&v, 16),
        f32le(&v, 20),
        v[24] != 0,
        v[25..25 + want].to_vec(),
    ))
}

fn grid_response(
    w: usize,
    h: usize,
    res: f32,
    ox: f32,
    oy: f32,
    aligned: bool,
    cells: &[u8],
) -> (String, String, String) {
    ok_json(json!({
        "ok": true, "w": w, "h": h, "res": res as f64,
        "ox": ox as f64, "oy": oy as f64, "aligned": aligned, "cells": b64(cells)
    }))
}

/// GET /api/grid.json — the occupancy grid + world transform, for the ACTIVE map.
/// Pairs the PGM raster with the `map.extra` of the SAME capture session (so a stale
/// raster is never mis-framed), and tags the capture to the active map. When no fresh
/// capture exists it serves the last cached grid; the /map page geometry-gates it, so a
/// grid that belongs to a different map is simply not composited.
fn occupancy_json(state: &State, t: Duration) -> (String, String, String) {
    let dir = milog_dir();
    let active = active_map_id(state, t);
    // The active map's own extra (tagged `_<id>`) anchors the frame + the session.
    let extra_path = active
        .and_then(|id| newest_with(&dir, &format!("_{}.map.extra.0.0", id)))
        .or_else(|| newest_with(&dir, "map.extra.0.0"));
    let ref_ts = extra_path
        .as_ref()
        .and_then(|p| p.file_name().and_then(|n| n.to_str()))
        .and_then(fname_ts);
    let pgm_path = nearest_with(&dir, ".pgm", ref_ts);
    let pgm_ts = pgm_path
        .as_ref()
        .and_then(|p| p.file_name().and_then(|n| n.to_str()))
        .and_then(fname_ts);
    let session_ok = matches!((ref_ts, pgm_ts), (Some(a), Some(b)) if (a - b).abs() <= 7200);
    if session_ok {
        if let Some(raw) = pgm_path.and_then(|p| std::fs::read(&p).ok()) {
            let pgm = amgz_decode(&raw);
            if let Some((w, h, cells)) = parse_pgm(&pgm) {
                let (res, px0, py0) = extra_path
                    .as_ref()
                    .and_then(|p| std::fs::read(p).ok())
                    .map(|r2| {
                        let d = amgz_decode(&r2);
                        if d.len() >= 192 {
                            (f32le(&d, 156), f32le(&d, 184), f32le(&d, 188))
                        } else {
                            (0.05, f32::NAN, f32::NAN)
                        }
                    })
                    .unwrap_or((0.05, f32::NAN, f32::NAN));
                let (cl, ct) = nearest_with(&dir, "debug.1.0", ref_ts)
                    .and_then(|p| std::fs::read(&p).ok())
                    .and_then(|l| parse_map_cut(&l))
                    .unwrap_or((0, 0));
                if px0.is_finite() && py0.is_finite() {
                    let (ox, oy) = (px0 - cl as f32, py0 - ct as f32);
                    write_grid_cache(w, h, res, ox, oy, true, &cells);
                    return grid_response(w, h, res, ox, oy, true, &cells);
                }
            }
        }
    }
    if let Some((w, h, res, ox, oy, aligned, cells)) = read_grid_cache() {
        return grid_response(w, h, res, ox, oy, aligned, &cells);
    }
    err_json("no occupancy grid for the active map yet - clean this map once to generate it")
}

// ---------------------------------------------------------------------------
// MAP_4 authoritative decrypt (AES-128-ECB) — validates the persistent map and
// reads its metadata using the device key (captured live via keygrab; stored at
// B108GL_MAP_KEY or /data/rusttest/map.key). The wall raster still comes from the
// cached PGM, because MAP_4's GRID chunk is Cartographer's SLAM-internal grid.
// ---------------------------------------------------------------------------

fn map_key() -> Option<[u8; 16]> {
    let raw = std::env::var("B108GL_MAP_KEY")
        .ok()
        .or_else(|| std::fs::read_to_string("/data/rusttest/map.key").ok())?;
    let hex: String = raw.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() < 32 {
        return None;
    }
    let mut k = [0u8; 16];
    for i in 0..16 {
        k[i] = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(k)
}

/// Map name for a map_id, from maplist_config (falls back to the first entry).
fn active_map_name(map_id: Option<i64>) -> Option<String> {
    let s = std::fs::read_to_string("/data/mi_robot/maplist_config").ok()?;
    let v: Value = serde_json::from_str(&s).ok()?;
    let infos = v.get("map_info")?.as_array()?;
    for m in infos {
        if map_id.is_none() || m.get("map_id").and_then(|x| x.as_i64()) == map_id {
            if let Some(n) = m.get("map_name").and_then(|x| x.as_str()) {
                return Some(n.to_string());
            }
        }
    }
    None
}

/// Find the AES-encrypted body start DYNAMICALLY: the offset whose first decrypted
/// block carries magic 0x55AAAA55. Robust to header-size changes between maps (name
/// length, metadata), so it works for any map/version. Returns (start, header bytes).
fn map4_decrypt_header(data: &[u8], key: &[u8; 16]) -> Option<(usize, Vec<u8>)> {
    use aes::cipher::generic_array::GenericArray;
    use aes::cipher::{BlockDecrypt, KeyInit};
    use aes::Aes128;
    const MAGIC: [u8; 4] = [0x55, 0xaa, 0xaa, 0x55];
    let cipher = Aes128::new(GenericArray::from_slice(key));
    let scan_end = data.len().min(0x1200).saturating_sub(16);
    let mut off = 0x100usize;
    while off <= scan_end {
        let mut blk = GenericArray::clone_from_slice(&data[off..off + 16]);
        cipher.decrypt_block(&mut blk);
        if blk[0..4] == MAGIC {
            let mut out = Vec::with_capacity(64);
            let mut b = 0usize;
            while b < 4 && off + b * 16 + 16 <= data.len() {
                let s = off + b * 16;
                let mut bb = GenericArray::clone_from_slice(&data[s..s + 16]);
                cipher.decrypt_block(&mut bb);
                out.extend_from_slice(&bb);
                b += 1;
            }
            return Some((off, out));
        }
        off += 4;
    }
    None
}

/// GET /api/map4 — follow the active map, decrypt + validate it, report metadata.
fn map4_json(state: &State, t: Duration) -> (String, String, String) {
    let path = active_map_path(state, t);
    let data = match std::fs::read(&path) {
        Ok(d) => d,
        Err(e) => return err_json(&format!("read {}: {}", path, e)),
    };
    let key = match map_key() {
        Some(k) => k,
        None => return err_json("MAP key unavailable (set B108GL_MAP_KEY or /data/rusttest/map.key)"),
    };
    let map_id = path.rsplit("MAP_").next().and_then(|s| s.parse::<i64>().ok());
    let rooms = extract_rooms(&data).0.len();
    match map4_decrypt_header(&data, &key) {
        Some((start, dec)) if dec.len() >= 0x38 => {
            let has_grid = dec.get(0x2c..0x30) == Some(&b"GRID"[..]);
            let grid_bytes = if has_grid {
                u32::from_le_bytes([dec[0x34], dec[0x35], dec[0x36], dec[0x37]])
            } else {
                0
            };
            ok_json(json!({
                "ok": true, "authenticated": true, "magic": "0x55aaaa55",
                "map_file": path, "map_id": map_id, "name": active_map_name(map_id),
                "enc_start": format!("0x{:x}", start),
                "resolution": f32le(&dec, 8) as f64,
                "origin": [f32le(&dec, 0x1c) as f64, f32le(&dec, 0x20) as f64],
                "grid_chunk": has_grid, "grid_bytes": grid_bytes, "rooms": rooms
            }))
        }
        _ => ok_json(json!({
            "ok": true, "authenticated": false, "map_file": path, "map_id": map_id,
            "name": active_map_name(map_id), "rooms": rooms,
            "note": "map body did not decrypt to magic 0x55aaaa55 - wrong key or new format"
        })),
    }
}

/// GET /api/maps — all maps from maplist_config + which one is active.
/// map_id -> xiaomi index (the maplist_config `index` field). All siid7 map
/// actions address maps by this index, not the AMicro map_id.
fn xiaomi_index_for_map_id(map_id: i64) -> Option<i64> {
    let s = std::fs::read_to_string("/data/mi_robot/maplist_config").ok()?;
    let v: Value = serde_json::from_str(&s).ok()?;
    v.get("map_info")?
        .as_array()?
        .iter()
        .find(|e| e.get("map_id").and_then(|x| x.as_i64()) == Some(map_id))
        .and_then(|e| e.get("index").and_then(|x| x.as_i64()))
}

/// Inverse of xiaomi_index_for_map_id: the AMicro map_id for a maplist `index`.
fn map_id_for_index(idx: i64) -> Option<i64> {
    let s = std::fs::read_to_string("/data/mi_robot/maplist_config").ok()?;
    let v: Value = serde_json::from_str(&s).ok()?;
    v.get("map_info")?
        .as_array()?
        .iter()
        .find(|e| e.get("index").and_then(|x| x.as_i64()) == Some(idx))
        .and_then(|e| e.get("map_id").and_then(|x| x.as_i64()))
}

/// Path of the map the ROBOT currently has loaded: siid7/piid6 (permanent-map-id =
/// active xiaomi index) -> maplist map_id -> /data/hoslam/MAP_<id>. This keeps the
/// render and the live pose in the SAME frame for multimap (the maps have different
/// coordinate frames). Falls back to newest-by-mtime when the robot can't be queried.
/// The AMicro map_id the robot currently has loaded (siid7/piid6 index -> maplist).
fn active_map_id(state: &State, t: Duration) -> Option<i64> {
    let v = command(
        state,
        "get_properties",
        json!([{ "did": "0", "siid": 7, "piid": 6 }]),
        t,
    )
    .ok()?;
    let idx = v.get("result")?.get(0)?.get("value")?.as_i64()?;
    map_id_for_index(idx)
}

fn active_map_path(state: &State, t: Duration) -> String {
    let dir = std::env::var("B108GL_MAP_DIR").unwrap_or_else(|_| "/data/hoslam".into());
    if let Some(mid) = active_map_id(state, t) {
        let p = format!("{}/MAP_{}", dir, mid);
        if std::path::Path::new(&p).exists() {
            return p;
        }
    }
    map_path()
}

/// LOCAL MAP REGISTRATION (cloud-free multimap). The firmware can hold several
/// maps, but a map built without the cloud gets no `obj_name` and is therefore
/// never written into /data/mi_robot/maplist_config — so it has no xiaomi index
/// and the index-based siid7 actions can't reach it. This adds a maplist row for
/// every on-disk /data/hoslam/MAP_<id> that is missing one: next free index + a
/// LOCAL obj_name (uid/did/<map_id>, no upload). The reconcile keeps these rows
/// because their map_id is in SLAM's live map set. Atomic write.
fn register_orphan_maps() -> (String, String, String) {
    let path = "/data/mi_robot/maplist_config";
    let mut root: Value = std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .unwrap_or_else(|| json!({ "ProtocolVersion": "1.0", "map_info": [] }));
    let mut list: Vec<Value> = root
        .get("map_info")
        .and_then(|m| m.as_array())
        .cloned()
        .unwrap_or_default();
    let mut have_ids: Vec<i64> = list
        .iter()
        .filter_map(|e| e.get("map_id").and_then(|x| x.as_i64()))
        .collect();
    let mut max_idx: i64 = list
        .iter()
        .filter_map(|e| e.get("index").and_then(|x| x.as_i64()))
        .max()
        .unwrap_or(0);
    // uid/did template from an existing obj_name, else device.uid + known did.
    let (uid, did) = list
        .iter()
        .find_map(|e| e.get("obj_name").and_then(|x| x.as_str()))
        .and_then(|o| {
            let mut it = o.split('/');
            let u = it.next()?.to_string();
            let d = it.next()?.to_string();
            if u.is_empty() || d.is_empty() { None } else { Some((u, d)) }
        })
        .unwrap_or_else(|| {
            let uid = std::fs::read_to_string("/data/etc/sysconfig/miiot/device.uid")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "0".into());
            let did = std::env::var("B108GL_DID").unwrap_or_else(|_| "0".into());
            (uid, did)
        });
    let dir = std::env::var("B108GL_MAP_DIR").unwrap_or_else(|_| "/data/hoslam".into());
    let mut ids: Vec<i64> = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    if n.starts_with("MAP_")
                        && n.len() > 4
                        && n[4..].bytes().all(|b| b.is_ascii_digit())
                    {
                        n[4..].parse::<i64>().ok()
                    } else {
                        None
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    ids.sort();
    ids.dedup();
    let mut added: Vec<i64> = Vec::new();
    for id in ids {
        if !have_ids.contains(&id) {
            max_idx += 1;
            list.push(json!({
                "index": max_idx,
                "map_id": id,
                "obj_name": format!("{}/{}/{}", uid, did, id),
                "map_name": ""
            }));
            have_ids.push(id);
            added.push(id);
        }
    }
    if added.is_empty() {
        return ok_json(json!({ "ok": true, "added": [], "map_info": list }));
    }
    if let Some(obj) = root.as_object_mut() {
        obj.insert("map_info".into(), json!(list));
    }
    let body = match serde_json::to_string(&root) {
        Ok(b) => b,
        Err(e) => return err_json(&e.to_string()),
    };
    let tmp = format!("{}.tmp", path);
    if let Err(e) = std::fs::write(&tmp, &body) {
        return err_json(&format!("write {tmp}: {e}"));
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        return err_json(&format!("rename maplist: {e}"));
    }
    ok_json(json!({ "ok": true, "added": added, "map_info": root.get("map_info") }))
}

fn maps_list_json(state: &State) -> (String, String, String) {
    // Active map = robot's current permanent-map INDEX (siid7/piid6), mapped back
    // to a map_id via maplist. (mtime is unreliable: cloud-block => 1969 clock.)
    let active_idx = command(
        state,
        "get_properties",
        json!([{ "did": "0", "siid": 7, "piid": 6 }]),
        Duration::from_secs(3),
    )
    .ok()
    .and_then(|v| {
        v.get("result")
            .and_then(|r| r.as_array())
            .and_then(|a| a.first())
            .and_then(|e| e.get("value"))
            .and_then(|x| x.as_i64())
    });
    let active = map_path();
    let active_id = active.rsplit("MAP_").next().and_then(|s| s.parse::<i64>().ok());
    // maplist_config holds cloud-sync metadata (obj_name, map_name) but only for
    // maps that got a cloud obj_name; the robot can hold several maps on disk that
    // aren't in it. So enumerate the REAL files /data/hoslam/MAP_<id> and merge the
    // maplist metadata where present.
    let meta = std::fs::read_to_string("/data/mi_robot/maplist_config")
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.get("map_info").and_then(|m| m.as_array()).cloned())
        .unwrap_or_default();
    let dir = std::env::var("B108GL_MAP_DIR").unwrap_or_else(|_| "/data/hoslam".into());
    let mut ids: Vec<i64> = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    if n.starts_with("MAP_")
                        && n.len() > 4
                        && n[4..].bytes().all(|b| b.is_ascii_digit())
                    {
                        n[4..].parse::<i64>().ok()
                    } else {
                        None
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    ids.sort();
    ids.dedup();
    let maps: Vec<Value> = ids
        .iter()
        .map(|&id| {
            let m = meta
                .iter()
                .find(|e| e.get("map_id").and_then(|x| x.as_i64()) == Some(id));
            let idx = m.and_then(|e| e.get("index").and_then(|x| x.as_i64()));
            let active = match (idx, active_idx) {
                (Some(i), Some(a)) => i == a,          // precise: robot's active index
                _ => Some(id) == active_id,            // fallback: newest-by-mtime
            };
            json!({
                "map_id": id,
                "index": idx,
                "map_file": format!("{}/MAP_{}", dir, id),
                "map_name": m.and_then(|e| e.get("map_name").cloned()).unwrap_or(json!("")),
                "obj_name": m.and_then(|e| e.get("obj_name").cloned()).unwrap_or(json!(null)),
                "registered": m.is_some(),
                "active": active,
            })
        })
        .collect();
    ok_json(json!({ "ok": true, "active_map": active, "active_id": active_id, "maps": maps }))
}

// ---------------------------------------------------------------------------
// WiFi configuration — scan / status / set, with a backup + auto-revert safety
// net. Works on the current LAN and in the robot's AP mode (192.168.14.1; the
// daemon binds 0.0.0.0:80). Uses wpa_cli + wpa_supplicant.conf.
// ---------------------------------------------------------------------------

fn urldecode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    let h = |c: u8| (c as char).to_digit(16);
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => match (h(b[i + 1]), h(b[i + 2])) {
                (Some(hi), Some(lo)) => {
                    out.push((hi * 16 + lo) as u8);
                    i += 3;
                }
                _ => {
                    out.push(b[i]);
                    i += 1;
                }
            },
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn wifi_iface() -> String {
    std::env::var("B108GL_WIFI_IFACE").unwrap_or_else(|_| "wlan0".into())
}
fn wpa_conf_path() -> String {
    std::env::var("B108GL_WPA_CONF").unwrap_or_else(|_| "/etc/sysconfig/miiot/wpa_supplicant.conf".into())
}

fn wpa_cli(args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("wpa_cli")
        .arg("-i")
        .arg(wifi_iface())
        .args(args)
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn wifi_connected() -> bool {
    let s = wpa_cli(&["status"]).unwrap_or_default();
    s.contains("wpa_state=COMPLETED") && s.contains("ip_address=")
}

fn wifi_status_json() -> (String, String, String) {
    let s = wpa_cli(&["status"]).unwrap_or_default();
    let mut m: HashMap<String, String> = HashMap::new();
    for line in s.lines() {
        if let Some((k, v)) = line.split_once('=') {
            m.insert(k.to_string(), v.to_string());
        }
    }
    ok_json(json!({
        "ok": true, "iface": wifi_iface(),
        "state": m.get("wpa_state"), "ssid": m.get("ssid"),
        "ip": m.get("ip_address"), "freq": m.get("freq")
    }))
}

fn wifi_scan_json() -> (String, String, String) {
    wpa_cli(&["scan"]);
    std::thread::sleep(Duration::from_millis(2500));
    let res = wpa_cli(&["scan_results"]).unwrap_or_default();
    let mut best: HashMap<String, (i64, bool)> = HashMap::new();
    for line in res.lines().skip(1) {
        let c: Vec<&str> = line.split('\t').collect();
        if c.len() < 5 {
            continue;
        }
        let ssid = c[4].trim();
        if ssid.is_empty() {
            continue;
        }
        let sig: i64 = c[2].parse().unwrap_or(-100);
        let secure = c[3].contains("WPA") || c[3].contains("WEP") || c[3].contains("PSK");
        let e = best.entry(ssid.to_string()).or_insert((-999, secure));
        if sig > e.0 {
            *e = (sig, secure);
        }
    }
    let mut nets: Vec<Value> = best
        .into_iter()
        .map(|(ssid, (sig, sec))| json!({ "ssid": ssid, "signal": sig, "secure": sec }))
        .collect();
    nets.sort_by(|a, b| b["signal"].as_i64().cmp(&a["signal"].as_i64()));
    ok_json(json!({ "ok": true, "networks": nets }))
}

fn wifi_set(ssid: &str, psk: &str) -> Result<(), String> {
    if ssid.is_empty() {
        return Err("empty ssid".into());
    }
    let conf = wpa_conf_path();
    let cur = std::fs::read_to_string(&conf).map_err(|e| format!("read {}: {}", conf, e))?;
    std::fs::write(format!("{}.bak", conf), &cur).map_err(|e| format!("backup: {}", e))?;
    let header = match cur.find("network={") {
        Some(i) => cur[..i].trim_end().to_string(),
        None => cur.trim_end().to_string(),
    };
    let header = if header.contains("ctrl_interface") {
        header
    } else {
        "ctrl_interface=/var/run/wpa_supplicant\nupdate_config=1".to_string()
    };
    let ss = ssid.replace(['"', '\n', '\r'], "");
    let pk = psk.replace(['"', '\n', '\r'], "");
    let block = if pk.is_empty() {
        format!("network={{\n\tssid=\"{}\"\n\tkey_mgmt=NONE\n\tscan_ssid=1\n}}\n", ss)
    } else {
        format!("network={{\n\tssid=\"{}\"\n\tpsk=\"{}\"\n\tscan_ssid=1\n}}\n", ss, pk)
    };
    std::fs::write(&conf, format!("{}\n\n{}", header, block))
        .map_err(|e| format!("write {}: {}", conf, e))?;
    wpa_cli(&["reconfigure"]);
    Ok(())
}

fn wifi_revert() -> bool {
    let conf = wpa_conf_path();
    if let Ok(bak) = std::fs::read_to_string(format!("{}.bak", conf)) {
        if std::fs::write(&conf, bak).is_ok() {
            wpa_cli(&["reconfigure"]);
            return true;
        }
    }
    false
}

fn wifi_set_json(p: &HashMap<String, String>) -> (String, String, String) {
    let ssid = p.get("ssid").map(|s| urldecode(s)).unwrap_or_default();
    let psk = p.get("psk").map(|s| urldecode(s)).unwrap_or_default();
    if ssid.is_empty() {
        return err_json("need ssid");
    }
    match wifi_set(&ssid, &psk) {
        Ok(()) => {
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(28));
                if !wifi_connected() {
                    wifi_revert();
                }
            });
            ok_json(json!({
                "ok": true, "applied": true, "ssid": ssid,
                "note": "reconnecting; auto-reverts to the previous network in ~28s if this fails"
            }))
        }
        Err(e) => err_json(&e),
    }
}

// ---------------------------------------------------------------------------
// HTTP side
// ---------------------------------------------------------------------------

fn http_serve(bind: &str, state: State) -> std::io::Result<()> {
    let l = TcpListener::bind(bind)?;
    for c in l.incoming() {
        if let Ok(s) = c {
            let st = state.clone();
            std::thread::spawn(move || http_conn(s, st));
        }
    }
    Ok(())
}

fn http_conn(mut s: TcpStream, state: State) {
    s.set_read_timeout(Some(Duration::from_secs(10))).ok();
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    // read until end of headers
    let start = Instant::now();
    loop {
        match s.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() > 32768 {
                    break;
                }
            }
            Err(_) => break,
        }
        if start.elapsed() > Duration::from_secs(10) {
            break;
        }
    }
    let req = String::from_utf8_lossy(&buf);
    let line = req.lines().next().unwrap_or("");
    let mut it = line.split_whitespace();
    let _method = it.next().unwrap_or("");
    let target = it.next().unwrap_or("/");
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p, q),
        None => (target, ""),
    };
    let params = parse_query(query);

    // Binary camera endpoints take over the socket (raw JPEG / MJPEG multipart).
    if path == "/api/camera/stream" {
        camera_stream(&mut s, &params);
        return;
    }
    if path == "/api/camera/frame" {
        camera_snapshot(&mut s, &params);
        return;
    }

    // Tier-2 map-object capture: the robot PUTs its processed map here (see the
    // gen_tmp_url_v3 emulation). Read the whole body and save it for decoding.
    if path == "/mapup" {
        let cl = req
            .lines()
            .find(|l| l.to_ascii_lowercase().starts_with("content-length:"))
            .and_then(|l| l.split(':').nth(1))
            .and_then(|vv| vv.trim().parse::<usize>().ok())
            .unwrap_or(0);
        let hdr_end = buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4).unwrap_or(buf.len());
        let mut body: Vec<u8> = buf.get(hdr_end..).map(|s| s.to_vec()).unwrap_or_default();
        loop {
            if cl > 0 && body.len() >= cl {
                break;
            }
            if start.elapsed() > Duration::from_secs(30) {
                break;
            }
            match s.read(&mut tmp) {
                Ok(0) => break,
                Ok(n) => body.extend_from_slice(&tmp[..n]),
                Err(_) => break,
            }
        }
        let idx = params.get("index").map(|x| x.as_str()).unwrap_or("");
        let suf = params.get("suffix").map(|x| x.as_str()).unwrap_or("bin");
        let tag = if idx.is_empty() { suf.to_string() } else { format!("{suf}_{idx}") };
        let dest = format!("/data/rusttest/mapobj_{}.bin", tag.replace('/', "_"));
        let _ = std::fs::write(&dest, &body);
        eprintln!("[daemon] MAPUP tag={tag} saved {} bytes (cl={cl}) head={:02x?}", body.len(), &body[..body.len().min(16)]);
        let _ = s.write_all(b"HTTP/1.1 200 OK\r\nETag: \"ok\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        let _ = s.flush();
        return;
    }

    // Audio upload: POST an mp3/wav body here and the robot plays it out its
    // speaker (mp3 -> volume-aware mi_play.sh/madplay; wav -> aplay). Playback is
    // backgrounded so the request returns at once.
    if path == "/api/audio/play" {
        let cl = req
            .lines()
            .find(|l| l.to_ascii_lowercase().starts_with("content-length:"))
            .and_then(|l| l.split(':').nth(1))
            .and_then(|vv| vv.trim().parse::<usize>().ok())
            .unwrap_or(0);
        let hdr_end = buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4).unwrap_or(buf.len());
        let mut body: Vec<u8> = buf.get(hdr_end..).map(|s| s.to_vec()).unwrap_or_default();
        while (cl == 0 || body.len() < cl) && start.elapsed() < Duration::from_secs(30) {
            match s.read(&mut tmp) {
                Ok(0) => break,
                Ok(n) => body.extend_from_slice(&tmp[..n]),
                Err(_) => break,
            }
        }
        let is_wav = body.len() >= 12 && &body[0..4] == b"RIFF";
        let (ext, play_cmd): (&str, &str) = if is_wav {
            ("wav", "aplay /tmp/b108gl_play.wav")
        } else {
            ("mp3", "mi_play.sh play_audio /tmp/b108gl_play.mp3")
        };
        let dest = format!("/tmp/b108gl_play.{ext}");
        let ok = !body.is_empty() && std::fs::write(&dest, &body).is_ok();
        run_sh("killall madplay aplay 2>/dev/null; true"); // stop any current clip
        if ok {
            let _ = std::process::Command::new("sh")
                .arg("-c")
                .arg(play_cmd)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
        }
        let okj = format!("{{\"ok\":{},\"bytes\":{},\"fmt\":\"{}\"}}", ok, body.len(), ext);
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            okj.len()
        );
        let _ = s.write_all(resp.as_bytes());
        let _ = s.write_all(okj.as_bytes());
        let _ = s.flush();
        return;
    }

    let (status, ctype, body) = handle_http(path, &params, &state);
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = s.write_all(resp.as_bytes());
    let _ = s.write_all(body.as_bytes());
    let _ = s.flush();
}

/// True while one stream owns "active" mode (SLAM paused, vkeep driving).
static CAM_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Active mode is WATCHDOG-SAFE: it stops SLAM via the supervisor's control
/// socket (`daemon -C ctl -s hoslam -c stop`), so the supervisor keeps running
/// and feeding the 16s hardware watchdog (`/dev/watchdog0`). It NEVER
/// `kill -STOP`s the supervisor — that froze the watchdog feeder and rebooted
/// the robot at ~16s.
const ACTIVE_ENABLED: bool = true;

fn run_sh(cmd: &str) -> String {
    std::process::Command::new("sh")
        .arg("-c")
        .arg(cmd)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}


/// Holds an acquired active-capture session; restores SLAM on drop (loop exit).
struct ActiveGuard {
    vserve: Option<std::process::Child>,
    watchdog: Option<std::process::Child>,
}

impl ActiveGuard {
    /// Watchdog-SAFE acquire: stop SLAM via the supervisor control socket (the
    /// supervisor keeps running + feeding the watchdog), then run vserve to
    /// publish clean frames to /dev/shm. None if another stream already owns it.
    fn acquire(hold_secs: u64, laser: bool) -> Option<ActiveGuard> {
        if CAM_ACTIVE.swap(true, Ordering::SeqCst) {
            return None; // already active; caller reads the published frames
        }
        // Crash-proof backstop: restart SLAM + kill vserve after hold+20s no
        // matter what (survives a daemon abort; cancelled on a clean stop).
        let watchdog = std::process::Command::new("sh")
            .arg("-c")
            .arg(format!(
                "sleep {}; killall vserve 2>/dev/null; /bin/laser off 2>/dev/null; pidof demo_rplidar >/dev/null || daemon -C ctl -s hoslam -c start -t 5",
                hold_secs + 20
            ))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .ok();
        // Stop SLAM cleanly THROUGH the supervisor — never freeze the supervisor.
        let _ = run_sh("daemon -C ctl -s hoslam -c stop -t 5");
        std::thread::sleep(Duration::from_millis(500));
        // Flash the structured-light laser on so its stripe lights the scene.
        if laser {
            let _ = run_sh("/bin/laser on");
        }
        let vserve = std::process::Command::new("/data/rusttest/vserve")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .ok();
        std::thread::sleep(Duration::from_millis(1200)); // AE settle + first publish
        Some(ActiveGuard { vserve, watchdog })
    }
}

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        let _ = run_sh("killall vserve"); // SIGTERM -> STREAMOFF + unlink /dev/shm
        if let Some(mut c) = self.vserve.take() {
            let _ = c.wait();
        }
        let _ = run_sh("/bin/laser off"); // (hoslam start also turns it off)
        let _ = run_sh("daemon -C ctl -s hoslam -c start -t 5"); // SLAM back
        if let Some(mut w) = self.watchdog.take() {
            let _ = w.kill(); // cancel backstop
            let _ = w.wait();
        }
        CAM_ACTIVE.store(false, Ordering::SeqCst);
    }
}

/// One JPEG snapshot: `/api/camera/frame?cam=0|1&q=10..95`.
fn camera_snapshot(s: &mut TcpStream, p: &HashMap<String, String>) {
    let n = qi(p, "cam").unwrap_or(1).clamp(0, 1) as u8;
    let q = qi(p, "q").unwrap_or(70).clamp(10, 95) as u8;
    let eq = qi(p, "eq").unwrap_or(1) != 0;
    let sc = qi(p, "scale").unwrap_or(1).clamp(1, 4) as u8;
    let g = qi(p, "g").unwrap_or(100).clamp(20, 200) as u8;
    match crate::camera::snapshot(n, q, eq, sc, g) {
        Ok(jpg) => {
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
                jpg.len()
            );
            let _ = s.write_all(hdr.as_bytes());
            let _ = s.write_all(&jpg);
            let _ = s.flush();
        }
        Err(e) => {
            let body = format!("camera error: {e}");
            let hdr = format!(
                "HTTP/1.1 500 Internal Server Error\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(hdr.as_bytes());
            let _ = s.write_all(body.as_bytes());
        }
    }
}

/// MJPEG stream: `/api/camera/stream?cam=0|1&q=10..95&fps=1..20`.
/// multipart/x-mixed-replace — renders directly in an <img> tag.
fn camera_stream(s: &mut TcpStream, p: &HashMap<String, String>) {
    let n = qi(p, "cam").unwrap_or(1).clamp(0, 1) as u8;
    let q = qi(p, "q").unwrap_or(55).clamp(10, 95) as u8;
    let fps = qi(p, "fps").unwrap_or(7).clamp(1, 20) as u64;
    let eq = qi(p, "eq").unwrap_or(1) != 0;
    let sc = qi(p, "scale").unwrap_or(2).clamp(1, 4) as u8;
    let active = qi(p, "active").unwrap_or(0) != 0;
    let hold = qi(p, "secs").unwrap_or(60).clamp(10, 180) as u64;
    let g = qi(p, "g").unwrap_or(100).clamp(20, 200) as u8;
    let laser = qi(p, "laser").unwrap_or(1) != 0;
    let c = match crate::camera::cam(n) {
        Some(c) => c,
        None => {
            let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n");
            return;
        }
    };
    let mut f = match crate::camera::open_mem() {
        Ok(f) => f,
        Err(e) => {
            let body = format!("open /dev/mem: {e}");
            let hdr = format!(
                "HTTP/1.1 500 Internal Server Error\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(hdr.as_bytes());
            let _ = s.write_all(body.as_bytes());
            return;
        }
    };
    // Don't let a stalled client block forever on write.
    s.set_write_timeout(Some(Duration::from_secs(5))).ok();
    let boundary = "b108glframe";
    let hdr = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: multipart/x-mixed-replace; boundary={boundary}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n"
    );
    if s.write_all(hdr.as_bytes()).is_err() {
        return;
    }
    // Active mode: pause SLAM + run vkeep so docked/idle buffers go live.
    // `guard` restores SLAM when it drops (loop exit); None means another
    // stream already owns active mode and we just read the live /dev/mem.
    let guard = if active && ACTIVE_ENABLED { ActiveGuard::acquire(hold, laser) } else { None };
    let own_active = guard.is_some();
    let active_deadline = Instant::now() + Duration::from_secs(hold);
    let delay = Duration::from_millis(1000 / fps.max(1));
    let mut tk = crate::camera::Tracker::new();
    loop {
        if own_active && Instant::now() >= active_deadline {
            break;
        }
        let t0 = Instant::now();
        let jpg = match crate::camera::grab_jpeg_stream(&mut f, &c, n, q, eq, sc, g, &mut tk) {
            Ok(j) => j,
            Err(_) => break,
        };
        let part = format!(
            "--{boundary}\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n",
            jpg.len()
        );
        if s.write_all(part.as_bytes()).is_err() {
            break;
        }
        if s.write_all(&jpg).is_err() {
            break;
        }
        if s.write_all(b"\r\n").is_err() {
            break;
        }
        if s.flush().is_err() {
            break;
        }
        let el = t0.elapsed();
        if el < delay {
            std::thread::sleep(delay - el);
        }
    }
}

fn parse_query(q: &str) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for kv in q.split('&') {
        if kv.is_empty() {
            continue;
        }
        if let Some((k, v)) = kv.split_once('=') {
            m.insert(k.to_string(), v.to_string());
        } else {
            m.insert(kv.to_string(), String::new());
        }
    }
    m
}

fn qi(p: &HashMap<String, String>, k: &str) -> Option<i64> {
    p.get(k).and_then(|v| v.parse::<i64>().ok())
}

/// Parse a `value=` query param into a typed JSON value (int / bool / string).
fn parse_value(s: &str) -> Value {
    if let Ok(i) = s.parse::<i64>() {
        return json!(i);
    }
    match s {
        "true" => return json!(true),
        "false" => return json!(false),
        _ => {}
    }
    json!(s)
}

fn ok_json(v: Value) -> (String, String, String) {
    (
        "200 OK".into(),
        "application/json".into(),
        serde_json::to_string(&v).unwrap_or_else(|_| "{}".into()),
    )
}

fn err_json(msg: &str) -> (String, String, String) {
    (
        "200 OK".into(),
        "application/json".into(),
        json!({ "ok": false, "error": msg }).to_string(),
    )
}

/// Read up to the last `n` bytes of a (possibly large, constantly-rewritten) file.
fn tail_bytes(path: &str, n: u64) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(n))).ok()?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

/// Live sensor snapshot parsed from the SLAM log (bumper, cliff, avoid, cliff-IR,
/// wheel duty/current, battery). Powers the /debug page. Pure read of rp_log's tail.
fn sensors_json() -> (String, String, String) {
    fn ts(line: &str) -> String {
        match line.find('T') {
            Some(i) if line.len() >= i + 9 => line[i + 1..i + 9].to_string(),
            _ => String::new(),
        }
    }
    fn after_i(line: &str, key: &str) -> Option<i64> {
        let i = line.find(key)? + key.len();
        let rest = &line[i..];
        let b = rest.as_bytes();
        let mut e = 0;
        while e < b.len() && ((b[e] == b'-' && e == 0) || b[e].is_ascii_digit()) {
            e += 1;
        }
        if e == 0 { None } else { rest[..e].parse::<i64>().ok() }
    }
    fn after_hex(line: &str, key: &str) -> Option<i64> {
        let i = line.find(key)? + key.len();
        let rest = &line[i..];
        let e = rest.find(|c: char| !c.is_ascii_hexdigit()).unwrap_or(rest.len());
        if e == 0 { None } else { i64::from_str_radix(&rest[..e], 16).ok() }
    }
    let path = std::env::var("B108GL_RPLOG").unwrap_or_else(|_| "/mnt/milog/rp_log".into());
    let data = tail_bytes(&path, 65536).unwrap_or_default();
    let lines: Vec<&str> = data.lines().collect();

    let mut bumps: Vec<Value> = Vec::new();
    for line in &lines {
        if let Some(i) = line.find("p-bump:") {
            let v = line[i + 7..].split_whitespace().next().unwrap_or("").to_string();
            if !v.is_empty() {
                bumps.push(json!({ "time": ts(line), "v": v }));
            }
        }
    }
    let n = bumps.len();
    if n > 14 {
        bumps = bumps.split_off(n - 14);
    }
    let last_bump = bumps.last().cloned();

    let (mut cliff, mut avoid, mut ir0, mut ir1) = (None, None, None, None);
    let (mut duty, mut curr, mut bms, mut rstate) = (None, None, None, None);
    for line in lines.iter().rev() {
        if cliff.is_none() && line.contains("==cliff on=") {
            cliff = after_i(line, "==cliff on=");
        }
        if avoid.is_none() && line.contains("avoid:") {
            avoid = after_i(line, "avoid:");
        }
        if ir0.is_none() && line.contains("IR0:") {
            ir0 = after_hex(line, "IR0:");
        }
        if ir1.is_none() && line.contains("IR1:") {
            ir1 = after_hex(line, "IR1:");
        }
        if duty.is_none() && line.contains("==Duty:") {
            duty = Some(json!({
                "lwheel": after_i(line, "lwheel:"), "rwheel": after_i(line, "rwheel:"),
                "fan": after_i(line, "fan:"), "roll": after_i(line, "roll:"),
                "side": after_i(line, "side:"), "pump": after_i(line, "pump:"),
                "lmop": after_i(line, "lmop:"), "rmop": after_i(line, "rmop:"),
                "time": ts(line),
            }));
        }
        if curr.is_none() && line.contains("==Curr:") {
            curr = Some(json!({
                "lwheel": after_i(line, "lwheel:"), "rwheel": after_i(line, "rwheel:"),
                "side": after_i(line, "side:"), "roll": after_i(line, "roll:"),
            }));
        }
        if bms.is_none() && line.contains("[BMS]") && line.contains(" mv:") {
            bms = Some(json!({
                "mv": after_i(line, " mv:"), "ma": after_i(line, " ma:"),
                "soc": after_i(line, "soc:"), "temp": after_i(line, "temp:"),
                "time": ts(line),
            }));
        }
        if rstate.is_none() {
            if let Some(i) = line.find("Robot: ROBOT_STATE_") {
                let s = line[i + 7..]
                    .split(|c: char| c == ',' || c.is_whitespace())
                    .next()
                    .unwrap_or("")
                    .to_string();
                rstate = Some(s);
            }
        }
        if cliff.is_some() && avoid.is_some() && ir0.is_some() && ir1.is_some()
            && duty.is_some() && curr.is_some() && bms.is_some() && rstate.is_some()
        {
            break;
        }
    }
    ok_json(json!({
        "ok": true,
        "state": rstate,
        "bump": { "last": last_bump, "events": bumps },
        "cliff": cliff,
        "avoid": avoid,
        "ir0": ir0,
        "ir1": ir1,
        "duty": duty,
        "curr": curr,
        "bms": bms,
    }))
}

fn handle_http(
    path: &str,
    p: &HashMap<String, String>,
    state: &State,
) -> (String, String, String) {
    let t = Duration::from_secs(4);
    match path {
        "/" => ("200 OK".into(), "text/html; charset=utf-8".into(), UI.into()),
        "/map" => ("200 OK".into(), "text/html; charset=utf-8".into(), MAP_UI.into()),
        "/control" => ("200 OK".into(), "text/html; charset=utf-8".into(), CONTROL_UI.into()),
        "/wifi" => ("200 OK".into(), "text/html; charset=utf-8".into(), WIFI_UI.into()),
        "/camera" => ("200 OK".into(), "text/html; charset=utf-8".into(), CAMERA_UI.into()),
        "/audio" => ("200 OK".into(), "text/html; charset=utf-8".into(), AUDIO_UI.into()),
        "/api/audio/volume" => {
            // ?level=N sets the speaker volume; always returns the current level.
            if let Some(n) = qi(p, "level") {
                run_sh(&format!("mi_play.sh set_volume {}", n.clamp(0, 100)));
            }
            let cur = run_sh("mi_play.sh get_volume");
            let lvl: i64 = cur.trim().lines().last().and_then(|x| x.trim().parse().ok()).unwrap_or(70);
            ok_json(json!({ "level": lvl }))
        }
        "/api/audio/stop" => {
            run_sh("killall madplay aplay 2>/dev/null; true");
            ok_json(json!({ "ok": true }))
        }
        "/api/audio/beep" => {
            // play the stock power-on chime (quick end-to-end speaker test)
            let _ = std::process::Command::new("sh")
                .arg("-c")
                .arg("mi_play.sh play_audio /audio_files/10.mp3")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
            ok_json(json!({ "ok": true }))
        }
        "/api/state" => ok_json(state_json(state)),
        "/api/sensors" => sensors_json(),
        "/debug" => ("200 OK".into(), "text/html; charset=utf-8".into(), DEBUG_UI.into()),
        "/api/map" => rooms_json(state, t),
        "/api/appmap" => appmap_json(state, t),
        "/api/grid.json" | "/api/grid" => occupancy_json(state, t),
        "/api/map4" => map4_json(state, t),
        "/api/maps" => maps_list_json(state),
        "/api/laser" => {
            // Toggle the structured-light laser live (only safe while we own the
            // cameras in active mode; otherwise it would fight SLAM).
            if !CAM_ACTIVE.load(Ordering::SeqCst) {
                err_json("laser toggle only works in Live (active) mode")
            } else {
                let on = qi(p, "on").unwrap_or(1) != 0;
                run_sh(if on { "/bin/laser on" } else { "/bin/laser off" });
                ok_json(json!({ "ok": true, "laser": on }))
            }
        }
        "/api/wifi/status" => wifi_status_json(),
        "/api/wifi/scan" => wifi_scan_json(),
        "/api/wifi/set" => wifi_set_json(p),
        "/api/wifi/revert" => {
            if wifi_revert() {
                ok_json(json!({ "ok": true, "reverted": true }))
            } else {
                err_json("no backup to revert")
            }
        }
        "/api/spec" => ("200 OK".into(), "application/json".into(), SPEC.into()),

        "/api/get" => {
            let (s, pi) = match (qi(p, "siid"), qi(p, "piid")) {
                (Some(a), Some(b)) => (a, b),
                _ => return err_json("need siid & piid"),
            };
            match command(
                state,
                "get_properties",
                json!([{ "did": "0", "siid": s, "piid": pi }]),
                t,
            ) {
                Ok(v) => ok_json(v),
                Err(e) => err_json(&e),
            }
        }
        "/api/set" => {
            let (s, pi) = match (qi(p, "siid"), qi(p, "piid")) {
                (Some(a), Some(b)) => (a, b),
                _ => return err_json("need siid & piid"),
            };
            let val = match p.get("value") {
                Some(v) => parse_value(v),
                None => return err_json("need value"),
            };
            match command(
                state,
                "set_properties",
                json!([{ "did": "0", "siid": s, "piid": pi, "value": val }]),
                t,
            ) {
                Ok(v) => ok_json(v),
                Err(e) => err_json(&e),
            }
        }
        "/api/action" => {
            let (s, a) = match (qi(p, "siid"), qi(p, "aiid")) {
                (Some(a), Some(b)) => (a, b),
                _ => return err_json("need siid & aiid"),
            };
            // Optional MIOT action params: &in=<json-array>, e.g. in=[4] or in=["..."].
            let inv = match p.get("in") {
                Some(s) if !s.is_empty() => {
                    serde_json::from_str::<Value>(s).unwrap_or_else(|_| json!([]))
                }
                _ => json!([]),
            };
            let did = {
                let st = state.lock().unwrap();
                st.did.clone().unwrap_or_else(|| "0".into())
            };
            do_action(state, &did, s, a, inv, t)
        }

        // Friendly, no-movement settings
        "/api/fan" => match qi(p, "level") {
            Some(n) => set_shortcut(state, 2, 8, json!(n), t),
            None => err_json("need level 1-4"),
        },
        "/api/water" => match qi(p, "level") {
            Some(n) => set_shortcut(state, 2, 9, json!(n), t),
            None => err_json("need level 0-3"),
        },

        // Actions (movement / sound) — only when the user clicks
        "/api/locate" => action_shortcut(state, 6, 6, t), // beep, no movement
        "/api/charge" => action_shortcut(state, 3, 1, t),
        "/api/home" => action_shortcut(state, 6, 15, t),
        "/api/start" => start_clean(state, t),
        "/api/pause" => action_shortcut(state, 2, 6, t),
        "/api/stop" => action_shortcut(state, 2, 2, t),

        // --- Map management (multimap + new-map creation) ---
        // Build a NEW map: robot explores the house, room-segments, and saves it
        // (adds a new MAP_<id> + maplist_config row; firmware cap is 4 maps).
        "/api/map/new" | "/api/map/build" => action_shortcut(state, 2, 14, t), // start-build-map
        // Register orphan on-disk maps (built cloud-free, no obj_name) into maplist
        // so they get an index and become addressable by select/clean/rename/delete.
        "/api/map/register" => register_orphan_maps(),
        // Switch which stored map is active/permanent (so cleans use it).
        // NOTE: siid7 map actions address maps by the XIAOMI INDEX (maplist
        // `index` field), NOT the AMicro map_id, and each `in` element must be a
        // {"value":..} object. So we translate the user's map_id -> index and wrap.
        "/api/map/select" => match qi(p, "id") {
            Some(id) => match xiaomi_index_for_map_id(id) {
                Some(idx) => action_in(state, 7, 3, json!([{ "piid": 1, "value": idx }]), t),
                None => err_json("map_id not registered in maplist (no xiaomi index)"),
            },
            None => err_json("need id (map_id)"),
        },
        // Delete a stored map by map_id.
        "/api/map/delete" => match qi(p, "id") {
            Some(id) => match xiaomi_index_for_map_id(id) {
                Some(idx) => action_in(state, 7, 2, json!([{ "piid": 1, "value": idx }]), t),
                None => err_json("map_id not registered in maplist"),
            },
            None => err_json("need id (map_id)"),
        },
        // Rename a stored map. set-map-name value is a JSON STRING
        // {"map_id":<index>,"map_name":"<name>"} (map_id there is the index).
        "/api/map/rename" => match (qi(p, "id"), p.get("name")) {
            (Some(id), Some(name)) => match xiaomi_index_for_map_id(id) {
                Some(idx) => {
                    let inner = json!({ "map_id": idx, "map_name": name }).to_string();
                    action_in(state, 7, 6, json!([{ "piid": 1, "value": inner }]), t)
                }
                None => err_json("map_id not registered in maplist"),
            },
            _ => err_json("need id (map_id) & name"),
        },
        // Clean a SPECIFIC stored map: switch to it (by index), then clean.
        "/api/map/clean" => match qi(p, "id") {
            Some(id) => match xiaomi_index_for_map_id(id) {
                Some(idx) => {
                    let _ = action_in(state, 7, 3, json!([{ "piid": 1, "value": idx }]), t);
                    start_clean(state, t)
                }
                None => err_json("map_id not registered in maplist"),
            },
            None => err_json("need id (map_id)"),
        },

        // --- Room editor (room ids are the appmap grid_id/room_id, 3..12) ---
        // Clean only the given rooms: set sweep-type=room (siid2/piid4=8) then
        // start-room-sweep (siid2/aiid13, value = {"room":[ids]}).
        "/api/room/clean" => {
            let ids: Vec<i64> = p
                .get("ids")
                .map(|s| s.split(',').filter_map(|x| x.trim().parse().ok()).collect())
                .unwrap_or_default();
            if ids.is_empty() {
                err_json("need ids=<room ids, comma-separated>")
            } else {
                let list = ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
                let _ = set_shortcut(state, 2, 4, json!(8), t); // sweep-type = room
                action_in(
                    state,
                    2,
                    13,
                    json!([{ "piid": 1, "value": format!("{{\"room\":[{}]}}", list) }]),
                    t,
                )
            }
        }
        // Merge the given rooms into one (siid2/aiid12). DESTRUCTIVE to the segmentation.
        "/api/room/merge" => {
            let ids: Vec<i64> = p
                .get("ids")
                .map(|s| s.split(',').filter_map(|x| x.trim().parse().ok()).collect())
                .unwrap_or_default();
            if ids.len() < 2 {
                err_json("need >=2 ids to merge")
            } else {
                let list = ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
                action_in(
                    state,
                    2,
                    12,
                    json!([{ "piid": 1, "value": format!("{{\"merge_roomids\":[{}]}}", list) }]),
                    t,
                )
            }
        }
        // Rename a room: stored LOCALLY (the map object's room_name is cloud-only/empty).
        "/api/room/rename" => match (qi(p, "id"), p.get("name")) {
            (Some(id), Some(name)) => {
                let mid = active_map_id(state, t).unwrap_or(-1);
                if set_room_name(mid, id, name) {
                    ok_json(json!({ "ok": true, "map_id": mid, "room_id": id, "name": name }))
                } else {
                    err_json("failed to write room name")
                }
            }
            _ => err_json("need id (room id) & name"),
        },

        _ => ("404 Not Found".into(), "text/plain".into(), "not found".into()),
    }
}

fn set_shortcut(
    state: &State,
    s: i64,
    pi: i64,
    val: Value,
    t: Duration,
) -> (String, String, String) {
    match command(
        state,
        "set_properties",
        json!([{ "did": "0", "siid": s, "piid": pi, "value": val }]),
        t,
    ) {
        Ok(v) => ok_json(v),
        Err(e) => err_json(&e),
    }
}

fn action_shortcut(state: &State, s: i64, a: i64, t: Duration) -> (String, String, String) {
    let did = {
        let st = state.lock().unwrap();
        st.did.clone().unwrap_or_else(|| "0".into())
    };
    do_action(state, &did, s, a, json!([]), t)
}

/// Like action_shortcut but with MIOT action input params.
fn action_in(state: &State, s: i64, a: i64, inv: Value, t: Duration) -> (String, String, String) {
    let did = {
        let st = state.lock().unwrap();
        st.did.clone().unwrap_or_else(|| "0".into())
    };
    do_action(state, &did, s, a, inv, t)
}

/// Robust "clean the saved map": force sweep-type=1 (whole-house) FIRST so a
/// leftover build-map (sweep-type=5, e.g. after /api/map/new) can't turn this
/// into a remap that wipes the saved map, then start-sweep. SLAM cleans whatever
/// permanent map is currently loaded (set via /api/map/select for multimap).
fn start_clean(state: &State, t: Duration) -> (String, String, String) {
    let _ = command(
        state,
        "set_properties",
        json!([{ "did": "0", "siid": 2, "piid": 4, "value": 1 }]),
        t,
    );
    action_shortcut(state, 2, 1, t)
}

fn do_action(
    state: &State,
    did: &str,
    s: i64,
    a: i64,
    inv: Value,
    t: Duration,
) -> (String, String, String) {
    match command(
        state,
        "action",
        json!({ "did": did, "siid": s, "aiid": a, "in": inv }),
        t,
    ) {
        Ok(v) => ok_json(v),
        Err(e) => err_json(&e),
    }
}

/// Full xiaomi.vacuum.b108gl MIOT spec (services -> props/actions), consumed by /control.
const SPEC: &str = r#"{"services":[
{"s":2,"name":"Vacuum","props":[
{"p":1,"name":"status","a":"r","e":{"1":"standby","2":"charging","3":"charge-resume","4":"cleaning","5":"paused","6":"returning","7":"remote","8":"full-charged","9":"mapping","10":"upgrading"}},
{"p":2,"name":"fault","a":"r"},
{"p":3,"name":"sweep-mop-type","a":"rw","e":{"1":"sweep","2":"mop","3":"sweep+mop","4":"sweep-then-mop"}},
{"p":4,"name":"sweep-type","a":"rw","e":{"1":"whole-house","4":"zone","5":"build-map","6":"recharge","7":"remote","8":"room","9":"custom"}},
{"p":5,"name":"cleaning-area","a":"r","u":"0.01m2"},
{"p":6,"name":"cleaning-time","a":"r","u":"s"},
{"p":7,"name":"clean-times","a":"rw","e":{"1":"once","2":"twice"}},
{"p":8,"name":"suction-level","a":"rw","e":{"1":"quiet","2":"standard","3":"strong","4":"super"}},
{"p":9,"name":"mop-water-output","a":"rw","e":{"0":"off","1":"low","2":"med","3":"high"}},
{"p":10,"name":"zone-ids","a":"r","t":"string"},
{"p":11,"name":"restricted-areas","a":"rw","t":"string"},
{"p":12,"name":"virtual-walls","a":"rw","t":"string"},
{"p":13,"name":"vacuum-room-ids","a":"r","t":"string"},
{"p":16,"name":"mode","a":"rw","e":{"1":"quiet","2":"standard","3":"super"}},
{"p":17,"name":"edge-tail-sweep","a":"rw","t":"bool"},
{"p":18,"name":"edge-sweep-freq","a":"rw","e":{"1":"every-7-tasks","2":"every-task"}},
{"p":19,"name":"notice","a":"r","t":"string"},
{"p":20,"name":"carpet-clean-method","a":"rw","e":{"0":"adaptive","1":"avoid","2":"cross"}},
{"p":21,"name":"carpet-discriminate","a":"rw","t":"bool"}
],"acts":[
{"a":1,"name":"start-sweep"},{"a":2,"name":"stop-sweeping"},{"a":3,"name":"start-only-sweep"},{"a":4,"name":"start-mop"},{"a":5,"name":"start-sweep-mop"},{"a":6,"name":"pause-sweeping"},{"a":7,"name":"get-zone-configs"},{"a":8,"name":"get-room-configs"},{"a":9,"name":"set-zone","in":"id-string"},{"a":10,"name":"set-room-clean-configs","in":"name-string"},{"a":11,"name":"split-room","in":"points-string"},{"a":12,"name":"merge-rooms","in":"points-string"},{"a":13,"name":"start-room-sweep","in":"room-ids-string"},{"a":14,"name":"start-build-map"}
]},
{"s":3,"name":"Battery","props":[
{"p":1,"name":"battery-level","a":"r","u":"%"},
{"p":2,"name":"charge-state","a":"r","e":{"1":"charging","2":"not-charging","3":"not-chargeable"}},
{"p":3,"name":"voltage","a":"r","u":"mV"}
],"acts":[{"a":1,"name":"start-charge"}]},
{"s":4,"name":"Alarm / Volume","props":[
{"p":1,"name":"alarm","a":"rw","t":"bool"},
{"p":2,"name":"volume","a":"rw","u":"%","min":0,"max":100}
],"acts":[]},
{"s":5,"name":"Child lock","props":[
{"p":1,"name":"child-lock","a":"rw","t":"bool"},
{"p":2,"name":"child-lock-state","a":"r","t":"bool"}
],"acts":[]},
{"s":6,"name":"Vacuum extend","props":[
{"p":1,"name":"hop-status","a":"r","t":"bool"},
{"p":2,"name":"firmware-version","a":"r","t":"string"},
{"p":3,"name":"dnd-switch","a":"rw","t":"bool"},
{"p":4,"name":"dnd-time","a":"rw","t":"uint"},
{"p":5,"name":"order-clean","a":"r","t":"string"},
{"p":6,"name":"carpet-boost","a":"rw","t":"bool"},
{"p":7,"name":"carpet-avoidance","a":"r","t":"bool"},
{"p":8,"name":"carpet-display","a":"r","t":"bool"},
{"p":9,"name":"status-extend","a":"r","e":{"0":"null","1":"sleeping","2":"positioning"}},
{"p":10,"name":"room-info","a":"r","t":"string"},
{"p":11,"name":"sweep-break-switch","a":"rw","t":"bool"},
{"p":13,"name":"fault-index","a":"r","t":"string"}
],"acts":[
{"a":1,"name":"continue-sweep"},{"a":2,"name":"remote-control(enter)"},{"a":3,"name":"add-order-clean","in":"params"},{"a":4,"name":"edit-order-clean","in":"params"},{"a":5,"name":"delete-order-clean","in":"params"},{"a":6,"name":"find-vacuum"},{"a":7,"name":"start-custom-sweep"},{"a":8,"name":"try-listen"},{"a":9,"name":"remote-up"},{"a":10,"name":"remote-left"},{"a":11,"name":"remote-right"},{"a":12,"name":"remote-down"},{"a":13,"name":"remote-stop"},{"a":14,"name":"remote-exit"},{"a":15,"name":"stop-and-gocharge"},{"a":16,"name":"get-system-info","in":"params"},{"a":17,"name":"upload-log"}
]},
{"s":7,"name":"Map","props":[
{"p":1,"name":"map-obj-name","a":"r","t":"string"},
{"p":2,"name":"trajectory-obj-name","a":"r","t":"string"},
{"p":3,"name":"clean-record","a":"r","t":"string"},
{"p":4,"name":"vacuum-position","a":"r","t":"string"},
{"p":5,"name":"permanent-map","a":"r","t":"string"},
{"p":6,"name":"permanent-map-id","a":"r","min":0,"max":10},
{"p":9,"name":"map-control-switch","a":"rw","t":"bool"}
],"acts":[
{"a":1,"name":"clean-permanent-map"},{"a":2,"name":"delete-permanent-map","in":"id"},{"a":3,"name":"set-permanent-map","in":"id"},{"a":4,"name":"save-permanent-map","in":"params"},{"a":5,"name":"auto-room-partition","in":"params"},{"a":6,"name":"set-map-name","in":"params"},{"a":7,"name":"clean-history"},{"a":8,"name":"set-map-control","in":"params"},{"a":9,"name":"get-one-history-map","in":"params"}
]},
{"s":8,"name":"Main brush","props":[{"p":1,"name":"brush-left-time","a":"r","u":"day"},{"p":2,"name":"brush-life","a":"r","u":"%"}],"acts":[{"a":1,"name":"reset-brush-life"}]},
{"s":9,"name":"Side brush","props":[{"p":1,"name":"brush-left-time","a":"r","u":"day"},{"p":2,"name":"brush-life","a":"r","u":"%"}],"acts":[{"a":1,"name":"reset-brush-life"}]},
{"s":10,"name":"Filter","props":[{"p":1,"name":"filter-left-time","a":"r","u":"day"},{"p":2,"name":"filter-life","a":"r","u":"%"}],"acts":[{"a":1,"name":"reset-filter-life"}]},
{"s":11,"name":"Mop cloth","props":[{"p":1,"name":"mop-left-time","a":"r","u":"day"},{"p":2,"name":"mop-life","a":"r","u":"%"}],"acts":[{"a":1,"name":"reset-mop-life"}]},
{"s":14,"name":"Voice","props":[{"p":3,"name":"download-status","a":"r","e":{"0":"standby","1":"downloading","2":"downloaded","3":"dl-failed","4":"installed","5":"install-failed"}},{"p":4,"name":"download-progress","a":"r","u":"%"}],"acts":[{"a":1,"name":"download-voice","in":"params"},{"a":2,"name":"get-download-status","in":"params"}]}
]}"#;

const CONTROL_UI: &str = r##"<!doctype html><html><head><meta charset=utf-8>
<meta name=viewport content="width=device-width,initial-scale=1">
<title>b108gl control</title>
<style>
body{margin:0;background:#0f1827;color:#e6edf3;font-family:system-ui,sans-serif;font-size:14px}
header{position:sticky;top:0;padding:10px 14px;background:#161b22;border-bottom:1px solid #30363d;display:flex;gap:12px;align-items:center;flex-wrap:wrap;z-index:9}
header b{font-weight:600}
.dot{width:9px;height:9px;border-radius:50%;display:inline-block;background:#f85149}
a{color:#58a6ff;text-decoration:none}
.wrap{padding:12px;max-width:1000px;margin:auto}
section{background:#161b22;border:1px solid #30363d;border-radius:10px;padding:10px 12px;margin:10px 0}
h3{margin:0 0 8px;font-size:12px;color:#8b949e;text-transform:uppercase;letter-spacing:.05em}
.grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(230px,1fr));gap:8px}
.row{display:flex;justify-content:space-between;align-items:center;gap:8px;background:#0d1117;border:1px solid #21262d;border-radius:8px;padding:6px 9px}
.row .k{color:#8b949e;font-size:12px}
.row .v{font-weight:600}
button{background:#21262d;color:#e6edf3;border:1px solid #30363d;border-radius:8px;padding:8px 11px;margin:3px;cursor:pointer}
button:hover{background:#30363d}
select,input{background:#0d1117;color:#e6edf3;border:1px solid #30363d;border-radius:6px;padding:5px}
input{width:120px}
.move button{border-color:#8a5}
.danger{color:#f85149}
.pad{display:grid;grid-template-columns:repeat(3,70px);gap:6px;justify-content:center}
.pad button{height:48px;font-size:18px}
#last{font-size:12px;color:#8b949e;white-space:pre-wrap;word-break:break-all}
#faultbanner{display:none;background:#5a1d1d;border:1px solid #f85149;color:#ffd7d5;border-radius:8px;padding:10px 12px;margin:10px 0;line-height:1.5}
</style></head><body>
<header><span id=dot class=dot></span><b>b108gl</b> <span id=hstatus style="color:#8b949e"></span>
<span style="margin-left:auto"></span><a href="/">simple</a> <a href="/map">map</a> <a href="/camera">camera</a> <a href="/audio">audio</a></header>
<div class=wrap>
<div id=faultbanner></div>
<section><h3>Quick controls</h3>
<div class=move>
<button onclick="act(2,1)">Start</button>
<button onclick="act(2,6)">Pause</button>
<button onclick="act(2,2)">Stop</button>
<button onclick="act(6,15)">Dock</button>
<button onclick="act(3,1)">Charge</button>
<button onclick="act(6,6)">Locate</button>
</div>
<div style="margin-top:6px">Fan
<select onchange="setp(2,8,this.value)"><option>-</option><option value=1>quiet</option><option value=2>standard</option><option value=3>strong</option><option value=4>super</option></select>
&nbsp; Water
<select onchange="setp(2,9,this.value)"><option>-</option><option value=0>off</option><option value=1>low</option><option value=2>med</option><option value=3>high</option></select>
</div></section>

<section class=move><h3 class=danger>Manual drive (robot moves) — press & hold</h3>
<div style="font-size:12px;color:#8b949e;margin-bottom:6px">Tip: tap <b>remote-control(enter)</b> in Vacuum-extend actions first, then hold a direction. Release = stop.</div>
<div class=pad>
<span></span><button id=mu>&#9650;</button><span></span>
<button id=ml>&#9664;</button><button onclick="act(6,13)">STOP</button><button id=mr>&#9654;</button>
<span></span><button id=md>&#9660;</button><span></span>
</div>
<div style="text-align:center"><button onclick="act(6,2)">enter remote</button><button onclick="act(6,14)">exit remote</button></div>
</section>

<div id=services></div>

<section><h3>Last command</h3><div id=last>-</div></section>
</div>
<script>
let SPEC=null,STATE=null;
function pv(s,p){return STATE&&STATE.props?STATE.props[s+'/'+p]:undefined;}
function enumLabel(pr,v){if(v===undefined||v===null)return '-';var k=String(v);if(pr.e&&pr.e[k]!==undefined)return pr.e[k]+' ('+v+')';return (typeof v==='object')?JSON.stringify(v):String(v);}
function last(t){document.getElementById('last').textContent=t;}
async function go(u){last(u);try{let r=await fetch(u);let j=await r.json();last(u+'\n'+JSON.stringify(j).slice(0,300));setTimeout(tick,500);}catch(e){last(u+' ERR '+e);}}
function act(s,a,inv){let u='/api/action?siid='+s+'&aiid='+a;if(inv!==undefined&&inv!==null&&inv!==''){u+='&in='+encodeURIComponent((typeof inv==='string'&&inv[0]!=='[')?JSON.stringify([inv]):(typeof inv==='string'?inv:JSON.stringify(inv)));}go(u);}
function setp(s,p,v){if(v==='-'||v==='')return;go('/api/set?siid='+s+'&piid='+p+'&value='+encodeURIComponent(v));}
function esc(t){return (t+'').replace(/[&<>"]/g,function(c){return({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;'})[c];});}
function ctrl(sv,pr){ // writable control for prop
 var s=sv,p=pr.p,id='c_'+s+'_'+p;
 if(pr.e){var o='<option value="-">set…</option>';for(var k in pr.e)o+='<option value="'+k+'">'+esc(pr.e[k])+'</option>';return '<select onchange="setp('+s+','+p+',this.value)">'+o+'</select>';}
 if(pr.t==='bool')return '<select onchange="setp('+s+','+p+',this.value)"><option value="-">set…</option><option value=1>on</option><option value=0>off</option></select>';
 return '<input id="'+id+'" placeholder="value"><button onclick="setp('+s+','+p+',document.getElementById(\''+id+'\').value)">set</button>';
}
function render(){
 var h='';
 SPEC.services.forEach(function(sv){
  h+='<section><h3>'+esc(sv.name)+' (siid '+sv.s+')</h3><div class=grid>';
  sv.props.forEach(function(pr){
   var w=(pr.a&&pr.a.indexOf('w')>=0);
   h+='<div class=row><div><div class=k>'+esc(pr.name)+' '+sv.s+'/'+pr.p+(pr.u?(' ['+esc(pr.u)+']'):'')+'</div><div class=v id="val_'+sv.s+'_'+pr.p+'">-</div></div>'+(w?('<div>'+ctrl(sv.s,pr)+'</div>'):'')+'</div>';
  });
  h+='</div>';
  if(sv.acts&&sv.acts.length){h+='<div style="margin-top:8px">';
   sv.acts.forEach(function(ac){
    if(ac['in']){var id='a_'+sv.s+'_'+ac.a;h+='<span style="white-space:nowrap"><input id="'+id+'" placeholder="'+esc(ac['in'])+'" style="width:90px"><button onclick="act('+sv.s+','+ac.a+',document.getElementById(\''+id+'\').value)">'+esc(ac.name)+'</button></span> ';}
    else h+='<button onclick="act('+sv.s+','+ac.a+')">'+esc(ac.name)+'</button> ';
   });
   h+='</div>';}
  h+='</section>';
 });
 document.getElementById('services').innerHTML=h;
}
function paint(){
 if(!SPEC||!STATE)return;
 document.getElementById('dot').style.background=STATE.connected?'#3fb950':'#f85149';
 var st=pv(2,1),bat=pv(3,1);
 document.getElementById('hstatus').textContent=(STATE.status&&STATE.status.name||'?')+(bat!=null?(' · '+bat+'%'):'')+(STATE.did?(' · did '+STATE.did):'');
 var fb=document.getElementById('faultbanner');
 if(STATE.fault&&STATE.fault!==0){fb.style.display='block';var ft=STATE.fault_text?esc(STATE.fault_text):'';var ff=(STATE.fault_flags||[]).map(esc).join(' &middot; ');fb.innerHTML='<b>&#9888; Fault '+pv(2,2)+'</b><br>'+ft+(ff?('<div style="margin-top:5px;font-size:12px;opacity:.75">raw flags: '+ff+'</div>'):'');}else{fb.style.display='none';}
 SPEC.services.forEach(function(sv){sv.props.forEach(function(pr){var el=document.getElementById('val_'+sv.s+'_'+pr.p);if(el)el.textContent=enumLabel(pr,pv(sv.s,pr.p));});});
}
async function tick(){try{STATE=await (await fetch('/api/state')).json();paint();}catch(e){document.getElementById('dot').style.background='#f85149';}}
function hold(id,dir){var b=document.getElementById(id);if(!b)return;b.addEventListener('pointerdown',function(e){e.preventDefault();act(6,dir);});['pointerup','pointerleave','pointercancel'].forEach(function(ev){b.addEventListener(ev,function(){act(6,13);});});}
(async function(){SPEC=await (await fetch('/api/spec')).json();render();hold('mu',9);hold('ml',10);hold('mr',11);hold('md',12);await tick();setInterval(tick,2500);})();
</script></body></html>"##;

const WIFI_UI: &str = r##"<!doctype html><html><head><meta charset=utf-8>
<meta name=viewport content="width=device-width,initial-scale=1">
<title>b108gl wifi</title>
<style>
body{font-family:system-ui,sans-serif;margin:0;background:#101418;color:#e6edf3}
header{padding:12px 16px;background:#161b22;border-bottom:1px solid #30363d;font-weight:600}
.wrap{padding:16px;max-width:560px;margin:auto}
.card{background:#161b22;border:1px solid #30363d;border-radius:10px;padding:14px;margin-bottom:14px}
.net{display:flex;justify-content:space-between;padding:9px 10px;border:1px solid #30363d;border-radius:8px;margin:5px 0;cursor:pointer}
.net:hover{background:#21262d}.net.sel{border-color:#58a6ff;background:#1b2530}
input,button{font-size:15px;border-radius:8px}
input{width:100%;background:#0d1117;color:#e6edf3;border:1px solid #30363d;padding:9px;box-sizing:border-box;margin:8px 0}
button{background:#238636;color:#fff;border:none;cursor:pointer;padding:10px 16px}
button.sec{background:#21262d;color:#e6edf3;border:1px solid #30363d}
.muted{color:#8b949e;font-size:13px}.warn{color:#d29922}
a{color:#58a6ff;text-decoration:none}
</style></head><body>
<header>&#128246; WiFi setup <span style="float:right;font-weight:400"><a href="/">&larr; home</a></span></header>
<div class=wrap>
<div class=card><b>Current</b><div id=stat class=muted>loading&hellip;</div></div>
<div class=card>
<div style="display:flex;justify-content:space-between;align-items:center"><b>Networks</b><button class=sec onclick=scan()>Scan</button></div>
<div id=nets class=muted>tap Scan to list nearby networks</div>
<input id=ssid placeholder="Network name (SSID)">
<input id=psk type=password placeholder="Password (leave blank for open)">
<button onclick=connect()>Connect</button>
<div id=msg class=muted style="margin-top:10px"></div>
<div class=muted style="margin-top:8px">If the new network fails to connect, the robot auto-reverts to the previous one in ~28s. <a href="#" onclick="rev();return false">Revert now</a></div>
</div></div>
<script>
let NETS=[];
function esc(t){return(t+'').replace(/[&<>"]/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;'}[c]));}
async function stat(){try{const j=await(await fetch('/api/wifi/status')).json();
 document.getElementById('stat').innerHTML=j.ssid?('Connected to <b>'+esc(j.ssid)+'</b> &middot; '+(j.ip||'no ip yet')+' &middot; '+(j.state||'')):('Not connected ('+(j.state||'?')+')');}catch(e){document.getElementById('stat').textContent='status unavailable';}}
async function scan(){document.getElementById('nets').textContent='scanning…';
 try{const j=await(await fetch('/api/wifi/scan')).json();NETS=j.networks||[];
 document.getElementById('nets').innerHTML=NETS.length?NETS.map((w,i)=>'<div class=net onclick="pick('+i+')"><span>'+(w.secure?'&#128274; ':'')+esc(w.ssid)+'</span><span class=muted>'+w.signal+' dBm</span></div>').join(''):'none found';}catch(e){document.getElementById('nets').textContent='scan failed';}}
function pick(i){const w=NETS[i];document.querySelectorAll('.net').forEach((x,j)=>x.classList.toggle('sel',j===i));document.getElementById('ssid').value=w.ssid;document.getElementById('psk').focus();}
async function connect(){const ssid=document.getElementById('ssid').value.trim(),psk=document.getElementById('psk').value;
 if(!ssid){document.getElementById('msg').textContent='enter a network name';return;}
 document.getElementById('msg').innerHTML='<span class=warn>Applying &mdash; you may lose this page while the robot reconnects. Rejoin on the new network, then reopen this page.</span>';
 try{const j=await(await fetch('/api/wifi/set?ssid='+encodeURIComponent(ssid)+'&psk='+encodeURIComponent(psk))).json();
 if(j.ok)document.getElementById('msg').innerHTML='<span class=warn>'+(j.note||'applied')+'</span>';else document.getElementById('msg').textContent='error: '+(j.error||'');}catch(e){document.getElementById('msg').innerHTML='<span class=warn>sent &mdash; the robot is switching networks now</span>';}}
async function rev(){try{const j=await(await fetch('/api/wifi/revert')).json();document.getElementById('msg').textContent=j.ok?'reverted to the previous network':(j.error||'revert failed');}catch(e){}}
stat();setInterval(stat,5000);
</script></body></html>"##;

const AUDIO_UI: &str = r##"<!doctype html><html><head><meta charset=utf-8>
<meta name=viewport content="width=device-width,initial-scale=1">
<title>b108gl audio</title>
<style>
body{font-family:system-ui,sans-serif;margin:0;background:#101418;color:#e6edf3}
header{padding:12px 16px;background:#161b22;border-bottom:1px solid #30363d;font-weight:600}
.wrap{padding:16px;max-width:900px;margin:auto}
.card{background:#161b22;border:1px solid #30363d;border-radius:10px;padding:14px;margin-bottom:14px}
.row{display:flex;gap:8px;flex-wrap:wrap;align-items:center}
button{background:#21262d;color:#e6edf3;border:1px solid #30363d;border-radius:8px;cursor:pointer;padding:8px 14px;font-size:14px}
button:disabled{opacity:.5}
input[type=range]{background:#0d1117;border:1px solid #30363d;border-radius:8px}
.muted{color:#8b949e;font-size:13px}
a{color:#58a6ff;text-decoration:none}
label{font-size:13px;color:#8b949e}
</style></head><body>
<header>&#128266; Audio <span style="float:right;font-weight:400"><a href="/">&larr; home</a></span></header>
<div class=wrap>
 <div class=card>
  <div class=row><label>Volume</label><input type=range id=vol min=0 max=100 style="flex:1"><b id=volv>--</b></div>
 </div>
 <div class=card>
  <div style="font-weight:600;margin-bottom:6px">Record or upload a sound</div>
  <div class=muted style="margin-bottom:10px">Record from your mic (needs the <b>https</b> address + mic permission), or pick an <b>MP3</b>/<b>WAV</b> file &mdash; it plays out the robot's speaker.</div>
  <div class=row>
   <button id=recb onclick=rec()>&#127908; Record</button>
   <input type=file id=f accept="audio/mpeg,audio/wav,audio/x-wav,.mp3,.wav">
   <button id=playb onclick=play()>&#9654; Play file on robot</button>
   <button onclick=stop()>&#9632; Stop</button>
   <button onclick=beep()>Test chime</button>
  </div>
  <audio id=prev controls style="display:none;margin-top:10px;width:100%"></audio>
  <div class=row style="margin-top:8px"><button id=sendrec onclick="postBlob(lastWav,'recording')" style="display:none">&#9654; Play recording on robot again</button></div>
  <div id=msg class=muted style="margin-top:10px"></div>
 </div>
 <div class=muted>MP3 plays at the robot's voice volume (slider above); WAV &amp; mic recordings play at their own level. Recordings are captured mono 16&nbsp;kHz, auto-play on the robot, and stay as a local preview you can replay.</div>
</div>
<script>
function E(i){return document.getElementById(i)}
var lastWav=null, recording=false, mediaStream, audioCtx, proc, srcNode, gain, chunks;
async function loadVol(){try{var j=await(await fetch('/api/audio/volume')).json();E('vol').value=j.level;E('volv').textContent=j.level;}catch(e){}}
E('vol').oninput=function(){E('volv').textContent=this.value;};
E('vol').onchange=async function(){await fetch('/api/audio/volume?level='+this.value);};
function secure(){return window.isSecureContext && navigator.mediaDevices && navigator.mediaDevices.getUserMedia;}
if(!secure()){E('recb').disabled=true;E('recb').title='Open this page over https to record from the mic';}
async function rec(){
 if(recording){stopRec();return;}
 if(!secure()){E('msg').textContent='Recording needs the https address + mic permission.';return;}
 try{mediaStream=await navigator.mediaDevices.getUserMedia({audio:true});}
 catch(e){E('msg').textContent='Mic blocked: '+e;return;}
 audioCtx=new (window.AudioContext||window.webkitAudioContext)();
 if(audioCtx.state==='suspended'){try{await audioCtx.resume();}catch(e){}}
 srcNode=audioCtx.createMediaStreamSource(mediaStream);
 proc=audioCtx.createScriptProcessor(4096,1,1);
 gain=audioCtx.createGain(); gain.gain.value=0; // mute local monitoring (no feedback)
 chunks=[];
 proc.onaudioprocess=function(e){chunks.push(new Float32Array(e.inputBuffer.getChannelData(0)));};
 srcNode.connect(proc); proc.connect(gain); gain.connect(audioCtx.destination);
 recording=true; E('recb').textContent='⏹ Stop recording'; E('recb').classList.add('on'); E('msg').textContent='Recording…';
}
function stopRec(){
 recording=false; E('recb').textContent='🎤 Record'; E('recb').classList.remove('on');
 try{proc.disconnect();srcNode.disconnect();gain.disconnect();mediaStream.getTracks().forEach(function(t){t.stop();});}catch(e){}
 var len=0; chunks.forEach(function(c){len+=c.length;});
 var all=new Float32Array(len), o=0; chunks.forEach(function(c){all.set(c,o);o+=c.length;});
 var sr=audioCtx.sampleRate; try{audioCtx.close();}catch(e){}
 var ds=downsample(all,sr,16000);
 if(ds.length<160){E('msg').textContent='Too short — hold Record a moment longer.';return;}
 lastWav=encodeWav(ds,16000);
 E('prev').src=URL.createObjectURL(lastWav); E('prev').style.display='block'; E('sendrec').style.display='inline-block';
 postBlob(lastWav,'recording');
}
function downsample(buf,inR,outR){
 if(outR>=inR) return buf;
 var r=inR/outR, n=Math.round(buf.length/r), out=new Float32Array(n);
 for(var i=0;i<n;i++){var idx=i*r,a=Math.floor(idx),b=Math.min(a+1,buf.length-1),f=idx-a;out[i]=buf[a]*(1-f)+buf[b]*f;}
 return out;
}
function encodeWav(s,rate){
 var ab=new ArrayBuffer(44+s.length*2), v=new DataView(ab);
 function wr(o,t){for(var i=0;i<t.length;i++)v.setUint8(o+i,t.charCodeAt(i));}
 wr(0,'RIFF');v.setUint32(4,36+s.length*2,true);wr(8,'WAVE');wr(12,'fmt ');
 v.setUint32(16,16,true);v.setUint16(20,1,true);v.setUint16(22,1,true);
 v.setUint32(24,rate,true);v.setUint32(28,rate*2,true);v.setUint16(32,2,true);v.setUint16(34,16,true);
 wr(36,'data');v.setUint32(40,s.length*2,true);
 var o=44;for(var i=0;i<s.length;i++){var x=Math.max(-1,Math.min(1,s[i]));v.setInt16(o,x<0?x*0x8000:x*0x7fff,true);o+=2;}
 return new Blob([ab],{type:'audio/wav'});
}
async function postBlob(blob,label){
 if(!blob){E('msg').textContent='Nothing recorded yet.';return;}
 E('msg').textContent='Uploading '+label+' ('+Math.round(blob.size/1024)+' KB)…';
 try{var j=await(await fetch('/api/audio/play',{method:'POST',body:blob})).json();
  E('msg').textContent=j.ok?('▶ Playing '+label+' on the robot.'):'Failed (empty or write error).';}
 catch(e){E('msg').textContent='Error: '+e;}
}
async function play(){
 var file=E('f').files[0]; if(!file){E('msg').textContent='Pick a file first.';return;}
 E('playb').disabled=true; await postBlob(file,file.name); E('playb').disabled=false;
}
async function stop(){await fetch('/api/audio/stop');E('msg').textContent='Stopped.';}
async function beep(){await fetch('/api/audio/beep');E('msg').textContent='Playing test chime.';}
loadVol();
</script>
</body></html>"##;

const CAMERA_UI: &str = r##"<!doctype html><html><head><meta charset=utf-8>
<meta name=viewport content="width=device-width,initial-scale=1">
<title>b108gl camera</title>
<style>
body{font-family:system-ui,sans-serif;margin:0;background:#101418;color:#e6edf3}
header{padding:12px 16px;background:#161b22;border-bottom:1px solid #30363d;font-weight:600}
.wrap{padding:16px;max-width:900px;margin:auto}
.card{background:#161b22;border:1px solid #30363d;border-radius:10px;padding:14px;margin-bottom:14px}
.row{display:flex;gap:8px;flex-wrap:wrap;align-items:center}
button{background:#21262d;color:#e6edf3;border:1px solid #30363d;border-radius:8px;cursor:pointer;padding:8px 14px;font-size:14px}
button.on{background:#238636;border-color:#238636;color:#fff}
input[type=range]{background:#0d1117;border:1px solid #30363d;border-radius:8px}
select{background:#0d1117;color:#e6edf3;border:1px solid #30363d;border-radius:8px;padding:5px}
.view{background:#000;border:1px solid #30363d;border-radius:10px;overflow:hidden;line-height:0;text-align:center;min-height:120px}
.view img{max-width:100%;height:auto}
.muted{color:#8b949e;font-size:13px}.warn{color:#d29922}
a{color:#58a6ff;text-decoration:none}
label{font-size:13px;color:#8b949e}
</style></head><body>
<header>&#128247; Camera <span style="float:right;font-weight:400"><a href="/">&larr; home</a></span></header>
<div class=wrap>
<div class=card>
<div class=row>
<button id=c1 class=on onclick="setCam(1)">Side</button>
<button id=c0 onclick="setCam(0)">Front</button>
<span style="width:10px"></span>
<button id=play class=on onclick="toggle()">&#10073;&#10073; Pause</button>
<button onclick="snap()">&#128190; Snapshot</button>
<button id=eqb class=on onclick="toggleEq()">&#9728; Enhance</button>
<button id=live onclick="toggleLive()">&#128308; Live (docked)</button>
<button id=laserb class=on onclick="toggleLaser()">&#10024; Laser</button>
<span style="margin-left:auto"></span>
<label>Quality <span id=ql>55</span></label><input id=q type=range min=15 max=90 value=55 oninput="ql.textContent=this.value">
<label>FPS <span id=fl>7</span></label><input id=f type=range min=1 max=15 value=7 oninput="fl.textContent=this.value">
<label>Bright</label><input id=br type=range min=10 max=160 value=70 oninput="setBright(this.value)">
<label>Res</label><select id=sc onchange="apply()"><option value=2 selected>Half</option><option value=1>Full</option><option value=4>Quarter</option></select>
<button onclick="apply()">Apply</button>
</div>
<div class=muted style="margin-top:8px" id=note></div>
</div>
<div class=view><img id=v alt="camera"></div>
<div class=muted style="margin-top:10px">Frames are read from the camera DMA buffers in RAM. In <b>passive</b> mode nothing is interrupted, but the picture only updates while the robot is <b>navigating/cleaning</b> (docked &amp; idle the cameras are parked, so you see the last frame or noise). Use <b>&#128308; Live (docked)</b> to briefly pause SLAM and force both cameras to capture while parked &mdash; it auto-resumes navigation after ~60s. <a href="/api/camera/frame?cam=1" target=_blank>open a raw snapshot</a></div>
</div>
<script>
let cam=1, playing=true, eq=true, live=false, laser=true;
const v=document.getElementById('v');
function url(){return '/api/camera/stream?cam='+cam+'&q='+document.getElementById('q').value+'&fps='+document.getElementById('f').value+'&eq='+(eq?1:0)+'&scale='+document.getElementById('sc').value+'&g=60&active='+(live?1:0)+'&laser='+(laser?1:0)+'&t='+Date.now();}
function setBright(val){v.style.filter='brightness('+(val/50)+') contrast(1.12)';}
function toggleEq(){eq=!eq;document.getElementById('eqb').classList.toggle('on',eq);if(playing)start();}
function toggleLive(){live=!live;document.getElementById('live').classList.toggle('on',live);if(playing)start();else sync();}
function toggleLaser(){laser=!laser;document.getElementById('laserb').classList.toggle('on',laser);fetch('/api/laser?on='+(laser?1:0)).catch(function(){});}
function start(){v.src=url();playing=true;sync();}
function stop(){v.src='';playing=false;sync();}
function toggle(){if(playing)stop();else start();}
function apply(){if(playing)start();}
function setCam(n){cam=n;document.getElementById('c0').classList.toggle('on',n===0);document.getElementById('c1').classList.toggle('on',n===1);if(playing)start();else sync();}
function snap(){window.open('/api/camera/frame?cam='+cam+'&q=85&eq='+(eq?1:0)+'&g=60','_blank');}
function sync(){const b=document.getElementById('play');b.classList.toggle('on',playing);b.innerHTML=playing?'&#10073;&#10073; Pause':'&#9654; Play';
 var n=document.getElementById('note');
 if(!playing){n.textContent='Paused';return;}
 n.innerHTML=live?'<span class=warn>&#128308; LIVE &mdash; navigation paused (safely, via the service manager) so both cameras capture clean frames now; auto-resumes in ~60s, or toggle Live off.</span>':('Streaming '+(cam?'side':'front')+' camera (passive &mdash; updates only while the robot is navigating/cleaning)');}
v.onerror=function(){if(playing)document.getElementById('note').innerHTML='<span class=warn>stream error &mdash; check the daemon can read /dev/mem (root)</span>';};
start();
setBright(document.getElementById('br').value);
</script></body></html>"##;

const MAP_UI: &str = r##"<!doctype html><html><head><meta charset=utf-8>
<meta name=viewport content="width=device-width,initial-scale=1">
<title>b108gl map</title>
<style>
body{margin:0;background:#0b1220;color:#e6edf3;font-family:system-ui,sans-serif}
header{padding:10px 14px;background:#161b22;border-bottom:1px solid #30363d;font-weight:600;display:flex;justify-content:space-between;align-items:center}
#wrap{padding:10px}
#stage{position:relative;width:100%;max-height:84vh;aspect-ratio:var(--ar,2/1);background:#0b1220;border:1px solid #30363d;border-radius:8px;overflow:hidden}
#grid{position:absolute;inset:0;width:100%;height:100%;image-rendering:pixelated;object-fit:contain}
#ov{position:absolute;inset:0;width:100%;height:100%}
.sub{padding:6px 14px 16px;font-size:12px;color:#8b949e}
a{color:#58a6ff;text-decoration:none}
</style></head><body>
<header><span>&#128506; <select id=mapsel style="background:#21262d;color:#e6edf3;border:1px solid #30363d;border-radius:6px;padding:3px 7px;font-size:14px;font-weight:600;cursor:pointer"></select></span><span id=st style="font-weight:400;color:#8b949e">&hellip;</span></header>
<style>#tb button{background:#21262d;color:#e6edf3;border:1px solid #30363d;border-radius:6px;padding:5px 10px;font-size:13px;cursor:pointer}#tb button:disabled{opacity:.4;cursor:default}#tb button:hover:not(:disabled){background:#30363d}#ov{cursor:pointer}</style>
<div id=tb style="display:none;padding:7px 14px;background:#161b22;border-bottom:1px solid #30363d;font-size:13px;gap:6px;align-items:center;flex-wrap:wrap"><span id=seltxt style="color:#8b949e">tap rooms to select</span><span style="flex:1"></span><button id=bClean>&#9660; Clean</button> <button id=bMerge>&#8862; Merge</button> <button id=bRename>&#9998; Rename</button> <button id=bClear>&#10005; Clear</button></div>
<div id=wrap><div id=stage><svg id=ov preserveAspectRatio="xMidYMid meet"></svg></div></div>
<div class=sub id=leg>Occupancy grid decoded live from the robot &middot; rooms + position overlaid &middot; <a href="/">&larr; controls</a></div>
<script>
const PAL=['#e3b53a','#5590e0','#33bda8','#e68560','#a888e0','#e070a8','#4bb86e','#e0693a','#4aa0d8','#c0b038'];
let ROOMS=null,OCC=null,MAP4=null,APP=null,BB=null,SEL=new Set(),CELLS='';const SC=70,PAD=30;
function esc(t){return(t+'').replace(/[&<>]/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;'}[c]));}
const RX=x=>(x-BB.x0)*SC+PAD, RY=y=>(BB.y1-y)*SC+PAD;
async function loadRooms(){try{const j=await (await fetch('/api/map')).json();if(j.ok&&j.rooms)ROOMS=j.rooms;}catch(e){}}
async function loadMap4(){try{MAP4=await (await fetch('/api/map4')).json();}catch(e){}}
async function loadMaps(){try{const j=await (await fetch('/api/maps')).json();const sel=document.getElementById('mapsel');if(!sel)return;if(!j.ok||!j.maps||!j.maps.length){sel.style.display='none';return;}const act=(MAP4&&MAP4.ok&&MAP4.map_id!=null)?MAP4.map_id:j.active_id;sel.innerHTML=j.maps.map(function(m){const nm=m.map_name||('Map '+m.map_id);return '<option value="'+m.map_id+'"'+(m.map_id==act?' selected':'')+'>'+esc(nm)+'</option>';}).join('');sel.onchange=async function(){sel.disabled=true;await fetch('/api/map/select?id='+sel.value);setTimeout(function(){location.reload();},1600);};}catch(e){}}
async function loadAppmap(){try{const j=await (await fetch('/api/appmap')).json();if(j.ok&&j.cells)APP=j;}catch(e){}}
function hsv(h){h=((h%1)+1)%1;const i=Math.floor(h*6),f=h*6-i,s=0.55,v=0.88,p=v*(1-s),q=v*(1-f*s),t=v*(1-(1-f)*s);let r,g,b;switch(i%6){case 0:r=v;g=t;b=p;break;case 1:r=q;g=v;b=p;break;case 2:r=p;g=v;b=t;break;case 3:r=p;g=q;b=v;break;case 4:r=t;g=p;b=v;break;default:r=v;g=p;b=q;}return[(r*255)|0,(g*255)|0,(b*255)|0];}
// Render the LIVE app map object: room-segmented occupancy raster (cell value = room id,
// 0 = unknown/furniture-hole, 1 = free) + dock, in the map's own metres frame.
function buildAppBase(ov){
 const w=APP.w|0,h=APP.h|0,res=APP.res_m,ox=APP.ox_m,oy=APP.oy_m;
 const cells=atob(APP.cells),cv=document.createElement('canvas');cv.width=w;cv.height=h;
 const ctx=cv.getContext('2d'),img=ctx.createImageData(w,h),D=img.data;
 const sx={},sy={},sn={};
 for(let i=0;i<w*h;i++){const vv=cells.charCodeAt(i);let r,g,b;
  if(vv===0){r=14;g=20;b=32;}
  else if(vv===1){r=200;g=208;b=220;}
  else{const c=hsv((vv-3)*0.13);r=c[0];g=c[1];b=c[2];sx[vv]=(sx[vv]||0)+(i%w);sy[vv]=(sy[vv]||0)+((i/w)|0);sn[vv]=(sn[vv]||0)+1;}
  D[i*4]=r;D[i*4+1]=g;D[i*4+2]=b;D[i*4+3]=255;}
 ctx.putImageData(img,0,0);const url=cv.toDataURL('image/png');
 BB={x0:ox,x1:ox+w*res,y0:oy,y1:oy+h*res};
 const Wd=(BB.x1-BB.x0)*SC+2*PAD,Hd=(BB.y1-BB.y0)*SC+2*PAD;
 ov.setAttribute('viewBox','0 0 '+Wd.toFixed(0)+' '+Hd.toFixed(0));
 document.getElementById('stage').style.setProperty('--ar',Wd.toFixed(0)+'/'+Hd.toFixed(0));
 let s='<image href="'+url+'" x="'+RX(ox).toFixed(1)+'" y="'+RY(oy+h*res).toFixed(1)+'" width="'+(w*res*SC).toFixed(1)+'" height="'+(h*res*SC).toFixed(1)+'" preserveAspectRatio="none" style="image-rendering:pixelated"/>';
 for(const v in sn){const col=sx[v]/sn[v],row=sy[v]/sn[v],wx=ox+col*res,wy=oy+(h-row)*res;
  s+='<text x="'+RX(wx).toFixed(1)+'" y="'+RY(wy).toFixed(1)+'" fill="#fff" font-size="14" font-weight="700" text-anchor="middle" dominant-baseline="middle" paint-order="stroke" stroke="#0b1220" stroke-width="3" stroke-linejoin="round">'+esc(roomName(+v))+'</text>';}
 if(APP.pile&&APP.pile.length>=2)s+='<circle cx="'+RX(APP.pile[0]).toFixed(1)+'" cy="'+(PAD+(APP.pile[1]-oy)*SC).toFixed(1)+'" r="8" fill="none" stroke="#fde047" stroke-width="3"/>';
 CELLS=cells;s+='<g id="sel"></g><g id="live"></g>';ov.innerHTML=s;
 document.getElementById('tb').style.display='flex';updateSel();
 document.getElementById('leg').innerHTML='<b>map '+(APP.map_id!=null?APP.map_id:'?')+'</b> &middot; '+Object.keys(sn).length+' rooms &middot; <b style="color:#3fb950">live app map &#10003;</b> &middot; tap a room to clean / rename / merge &middot; <a href="/">&larr; controls</a>';
}
// Decode the occupancy PGM into a furniture/wall raster (free=light, wall/obstacle=dark, unknown=clear).
async function loadGrid(){try{const j=await (await fetch('/api/grid.json')).json();
 if(!j.ok||!j.aligned||!j.cells)return;
 const bin=atob(j.cells),n=bin.length,w=j.w,h=j.h;
 const cv=document.createElement('canvas');cv.width=w;cv.height=h;
 const ctx=cv.getContext('2d'),img=ctx.createImageData(w,h),D=img.data;
 for(let i=0;i<n;i++){const v=bin.charCodeAt(i);let r,g,b,a=255;
  if(v<70){r=22;g=26;b=36;}                 // wall / obstacle = furniture footprint
  else if(v>=110&&v<=160){a=0;r=g=b=0;}     // unknown -> transparent
  else{r=206;g=214;b=226;}                  // free / scanned
  D[i*4]=r;D[i*4+1]=g;D[i*4+2]=b;D[i*4+3]=a;}
 ctx.putImageData(img,0,0);
 OCC={w,h,res:j.res,ox:j.ox,oy:j.oy,url:cv.toDataURL('image/png')};
}catch(e){}}
// occupancy world rectangle (metres): col->x=(col-ox)*res, row->y=(oy-row)*res
function occRect(){const o=OCC;return{x0:(0-o.ox)*o.res,x1:(o.w-o.ox)*o.res,y0:(o.oy-o.h)*o.res,y1:o.oy*o.res};}
function roomsInside(r){let inside=0,tot=0;ROOMS.forEach(m=>m.points.forEach(p=>{tot++;if(p[0]>=r.x0&&p[0]<=r.x1&&p[1]>=r.y0&&p[1]<=r.y1)inside++;}));return tot?inside/tot:0;}
function buildBase(){
 const ov=document.getElementById('ov');
 const _tb=document.getElementById('tb');if(_tb)_tb.style.display='none';
 if(APP&&APP.cells){buildAppBase(ov);return;}
 if(!ROOMS||!ROOMS.length){ov.innerHTML='<g id="live"></g>';return;}
 let xs=[],ys=[];ROOMS.forEach(m=>m.points.forEach(p=>{xs.push(p[0]);ys.push(p[1]);}));
 let bx0=Math.min.apply(0,xs),bx1=Math.max.apply(0,xs),by0=Math.min.apply(0,ys),by1=Math.max.apply(0,ys);
 // gate: only composite the occupancy if it actually aligns with THIS map's rooms
 let useOcc=false,R=null;
 if(OCC){R=occRect();if(roomsInside(R)>=0.9)useOcc=true;}
 if(useOcc){bx0=Math.min(bx0,R.x0);bx1=Math.max(bx1,R.x1);by0=Math.min(by0,R.y0);by1=Math.max(by1,R.y1);}
 BB={x0:bx0,x1:bx1,y0:by0,y1:by1};
 const W=(BB.x1-BB.x0)*SC+2*PAD,H=(BB.y1-BB.y0)*SC+2*PAD;
 ov.setAttribute('viewBox','0 0 '+W.toFixed(0)+' '+H.toFixed(0));
 document.getElementById('stage').style.setProperty('--ar',W.toFixed(0)+'/'+H.toFixed(0));
 let s='';
 if(useOcc){const x=RX(R.x0),y=RY(R.y1),iw=(R.x1-R.x0)*SC,ih=(R.y1-R.y0)*SC;
  s+='<image href="'+OCC.url+'" x="'+x.toFixed(1)+'" y="'+y.toFixed(1)+'" width="'+iw.toFixed(1)+'" height="'+ih.toFixed(1)+'" preserveAspectRatio="none" style="image-rendering:pixelated"/>';}
 const fo=useOcc?0.5:0.85;
 ROOMS.forEach((m,i)=>{const c=PAL[(m.id!=null?m.id:i)%PAL.length];
  const pts=m.points.map(p=>RX(p[0]).toFixed(1)+','+RY(p[1]).toFixed(1)).join(' ');
  s+='<polygon points="'+pts+'" fill="'+c+'" fill-opacity="'+fo+'" stroke="#0b1220" stroke-width="2.5" stroke-linejoin="round"/>';});
 ROOMS.forEach((m,i)=>{const cx=m.points.reduce((a,p)=>a+RX(p[0]),0)/m.points.length,cy=m.points.reduce((a,p)=>a+RY(p[1]),0)/m.points.length;
  s+='<text x="'+cx.toFixed(1)+'" y="'+cy.toFixed(1)+'" fill="#fff" font-size="16" font-weight="700" text-anchor="middle" dominant-baseline="middle" paint-order="stroke" stroke="#0b1220" stroke-width="3.5" stroke-linejoin="round">'+esc(m.name)+'</text>';});
 s+='<g id="live"></g>';
 ov.innerHTML=s;
 const nm=(MAP4&&MAP4.ok)?(MAP4.name?esc(MAP4.name):('map '+(MAP4.map_id!=null?MAP4.map_id:'?'))):'map';
 const note=useOcc?'<b style="color:#3fb950">furniture composite &#10003;</b>':(OCC?'occupancy from a different capture &middot; clean this map to refresh':'no occupancy yet &middot; clean this map once');
 document.getElementById('leg').innerHTML='<b>'+nm+'</b> &middot; '+ROOMS.length+' rooms &middot; '+note+' &middot; <a href="/">&larr; controls</a>';
}
// --- room editor: tap-to-select + clean / rename / merge ---
function roomName(g){if(APP&&APP.rooms){const r=APP.rooms.find(x=>x.grid_id==g||x.room_id==g);if(r&&r.name)return r.name;}return 'Room '+(g-2);}
function cellAt(e){if(!APP||!APP.cells)return null;const ov=document.getElementById('ov'),m=ov.getScreenCTM();if(!m)return null;const pt=ov.createSVGPoint();pt.x=e.clientX;pt.y=e.clientY;const sp=pt.matrixTransform(m.inverse());const res=APP.res_m,w=APP.w|0,h=APP.h|0,col=Math.floor((sp.x-PAD)/(res*SC)),row=Math.floor((sp.y-PAD)/(res*SC));if(col<0||col>=w||row<0||row>=h)return null;return CELLS.charCodeAt(row*w+col);}
function onMapClick(e){const v=cellAt(e);if(v==null||v<3)return;if(SEL.has(v))SEL.delete(v);else SEL.add(v);updateSel();}
function updateSel(){const sel=document.getElementById('sel');if(sel&&APP){if(SEL.size){const w=APP.w|0,h=APP.h|0,cv=document.createElement('canvas');cv.width=w;cv.height=h;const ctx=cv.getContext('2d'),img=ctx.createImageData(w,h),D=img.data;for(let i=0;i<w*h;i++){if(SEL.has(CELLS.charCodeAt(i))){D[i*4]=255;D[i*4+1]=255;D[i*4+2]=255;D[i*4+3]=120;}}ctx.putImageData(img,0,0);sel.innerHTML='<image href="'+cv.toDataURL('image/png')+'" x="'+PAD+'" y="'+PAD+'" width="'+(w*APP.res_m*SC).toFixed(1)+'" height="'+(h*APP.res_m*SC).toFixed(1)+'" preserveAspectRatio="none" style="image-rendering:pixelated"/>';}else sel.innerHTML='';}
 const ids=[...SEL];const st=document.getElementById('seltxt');if(st)st.textContent=ids.length?('selected: '+ids.map(roomName).join(', ')):'tap rooms to select';
 const dis=function(id,c){const b=document.getElementById(id);if(b)b.disabled=!c;};dis('bClean',ids.length);dis('bMerge',ids.length>=2);dis('bRename',ids.length==1);dis('bClear',ids.length);}
async function doClean(){if(!SEL.size)return;if(!confirm('Clean '+[...SEL].map(roomName).join(', ')+'? The robot will undock.'))return;await fetch('/api/room/clean?ids='+[...SEL].join(','));}
async function doMerge(){if(SEL.size<2)return;if(!confirm('Merge '+[...SEL].map(roomName).join(' + ')+' into ONE room? This changes the map.'))return;await fetch('/api/room/merge?ids='+[...SEL].join(','));SEL.clear();updateSel();setTimeout(function(){location.reload();},2000);}
async function doRename(){if(SEL.size!=1)return;const g=[...SEL][0];const nm=prompt('Name for '+roomName(g)+':',roomName(g));if(nm==null)return;await fetch('/api/room/rename?id='+g+'&name='+encodeURIComponent(nm));SEL.clear();await loadAppmap();buildBase();}
function drawPose(pos){const live=document.getElementById('live');if(!live||!BB)return;
 if(!(pos&&pos.length>=2)){live.innerHTML='';return;}
 const px=pos[0]/1000,py=pos[1]/1000;// siid7/piid4 is in mm: [4030,880] mid-clean=4.03m,0.88m; docked pose ~= pile(dock)
 if(px<BB.x0-1||px>BB.x1+1||py<BB.y0-1||py>BB.y1+1){live.innerHTML='';return;}
 // the appmap raster is y-DOWN (data row 0 = min y at top); its overlays must not use the y-up RY flip.
 const ap=!!(APP&&APP.cells),rx=RX(px),ry=ap?(PAD+(py-APP.oy_m)*SC):RY(py),a=((pos[2]||0)/10)*Math.PI/180;
 const hx=rx+Math.cos(a)*24,hy=ry+(ap?1:-1)*Math.sin(a)*24;
 live.innerHTML='<line x1="'+rx.toFixed(1)+'" y1="'+ry.toFixed(1)+'" x2="'+hx.toFixed(1)+'" y2="'+hy.toFixed(1)+'" stroke="#fff" stroke-width="4" stroke-linecap="round"/><circle cx="'+rx.toFixed(1)+'" cy="'+ry.toFixed(1)+'" r="11" fill="#22c55e" stroke="#fff" stroke-width="3"/>';
}
async function tick(){try{const st=await (await fetch('/api/state')).json();
 document.getElementById('st').textContent=((st.status&&st.status.name)||'?')+(st.battery!=null?(' · '+st.battery+'%'):'');
 drawPose(st.position);}catch(e){}}
(async()=>{await loadRooms();await loadAppmap();await loadGrid();await loadMap4();await loadMaps();buildBase();
 const ov=document.getElementById('ov');if(ov)ov.addEventListener('click',onMapClick);
 const w=function(id,fn){const b=document.getElementById(id);if(b)b.onclick=fn;};
 w('bClean',doClean);w('bMerge',doMerge);w('bRename',doRename);w('bClear',function(){SEL.clear();updateSel();});
 await tick();setInterval(tick,2000);})();
</script></body></html>"##;

const DEBUG_UI: &str = r##"<!doctype html><html><head><meta charset=utf-8>
<meta name=viewport content="width=device-width,initial-scale=1">
<title>b108gl sensors</title>
<style>
body{margin:0;background:#0d1117;color:#c9d1d9;font:14px/1.4 system-ui,-apple-system,sans-serif}
header{padding:10px 14px;background:#161b22;border-bottom:1px solid #30363d;font-weight:600}
header a{color:#58a6ff;text-decoration:none;font-weight:400;float:right}
.wrap{padding:14px;max-width:780px;margin:0 auto}
.grid{display:grid;grid-template-columns:1fr 1fr;gap:10px}
.card{background:#161b22;border:1px solid #30363d;border-radius:10px;padding:12px}
.card h2{margin:0 0 6px;font-size:11px;color:#8b949e;font-weight:600;text-transform:uppercase;letter-spacing:.05em}
.big{font-size:28px;font-weight:700}
.on{color:#f85149}.off{color:#3fb950}
.bar{height:9px;background:#30363d;border-radius:5px;overflow:hidden;margin:4px 0 8px}
.bar>i{display:block;height:100%;width:0;background:#3fb950;transition:width .2s}
#bumpcard{transition:background .08s,border-color .08s}
.flash{background:#f85149!important;border-color:#ff7b72!important;color:#fff}
.evt{font-family:ui-monospace,Menlo,monospace;font-size:12px;max-height:150px;overflow:auto}
.row{display:flex;justify-content:space-between;padding:2px 0;border-bottom:1px solid #21262d}
.muted{color:#8b949e}
</style></head><body>
<header>&#129520; Live sensors <span id=st class=muted style="font-weight:400">connecting&hellip;</span><a href="/">&larr; home</a></header>
<div class=wrap>
<div class=grid>
 <div class=card id=bumpcard><h2>Front bumper</h2><div class=big id=bump>&mdash;</div><div class=muted id=bumpt>waiting for hits</div></div>
 <div class=card><h2>Cliff / Avoid</h2><div class=big><span id=cliff>?</span></div><div style="margin-top:6px"><span id=avoid style="font-weight:700">?</span> <span class=muted>obstacle-avoid</span></div></div>
 <div class=card><h2>Cliff IR (high=floor seen, low=looks like edge)</h2>IR0 <b id=ir0v>?</b><div class=bar><i id=ir0b></i></div>IR1 <b id=ir1v>?</b><div class=bar><i id=ir1b></i></div></div>
 <div class=card><h2>Wheels (duty)</h2>L <b id=lw style="font-size:20px">?</b> &nbsp; R <b id=rw style="font-size:20px">?</b><div class=muted id=brushes style="margin-top:8px">&hellip;</div></div>
 <div class=card><h2>Battery</h2><div class=big><span id=soc>?</span>%</div><div class=muted id=bms>&hellip;</div></div>
 <div class=card><h2>Robot state</h2><div id=state style="font-size:15px;font-weight:600;word-break:break-all">?</div></div>
</div>
<div class=card style="margin-top:10px"><h2>Recent bumper events (newest first)</h2><div class=evt id=evts><span class=muted>none yet</span></div></div>
<div class=muted style="margin-top:10px;font-size:12px">Updates ~2&times;/sec from the robot's SLAM log. Bumper & cliff only log on change; wheels/IR/battery refresh continuously while it's active. Start a clean (home &rarr; controls) and watch.</div>
</div>
<script>
var lastKey="";
function ind(el,v,on,off){el.textContent=(v===1||v===true)?on:(v===0?off:"?");el.className="big "+((v===1)?"on":"off");el.style.fontSize="22px";}
async function tick(){
 try{
  var j=await (await fetch('/api/sensors?t='+Date.now())).json();
  document.getElementById('st').textContent='live';
  var ev=(j.bump&&j.bump.events)||[];
  var last=ev.length?ev[ev.length-1]:(j.bump&&j.bump.last);
  document.getElementById('bump').textContent=last?last.v:'—';
  document.getElementById('bumpt').textContent=last?('last hit @ '+last.time):'no hits logged in buffer';
  var key=last?(last.time+'|'+last.v+'|'+ev.length):'';
  if(key&&key!==lastKey){lastKey=key;var c=document.getElementById('bumpcard');c.classList.add('flash');setTimeout(function(){c.classList.remove('flash');},160);}
  ind(document.getElementById('cliff'),j.cliff,'CLIFF','clear');
  ind(document.getElementById('avoid'),j.avoid,'AVOID','clear');
  function setir(v,vid,bid){var e=document.getElementById(vid),b=document.getElementById(bid);e.textContent=(v==null?'?':v);var w=Math.max(0,Math.min(100,(v||0)/255*100));b.style.width=w+'%';b.style.background=(v!=null&&v<90)?'#f85149':(v!=null&&v<130?'#d29922':'#3fb950');}
  setir(j.ir0,'ir0v','ir0b');setir(j.ir1,'ir1v','ir1b');
  var d=j.duty||{};
  document.getElementById('lw').textContent=(d.lwheel==null?'?':d.lwheel);
  document.getElementById('rw').textContent=(d.rwheel==null?'?':d.rwheel);
  document.getElementById('brushes').textContent='fan '+(d.fan||0)+' · roll '+(d.roll||0)+' · side '+(d.side||0)+' · mop '+(d.lmop||0)+'/'+(d.rmop||0)+' · pump '+(d.pump||0);
  var m=j.bms||{};
  document.getElementById('soc').textContent=(m.soc==null?'?':m.soc);
  document.getElementById('bms').textContent=((m.mv||0)/1000).toFixed(2)+' V · '+(m.ma||0)+' mA load · '+(m.temp||0)+'°C';
  document.getElementById('state').textContent=j.state||'?';
  document.getElementById('evts').innerHTML=ev.length?ev.slice().reverse().map(function(e){return '<div class=row><span class=muted>'+e.time+'</span><span>'+e.v+'</span></div>';}).join(''):'<span class=muted>none yet</span>';
 }catch(e){document.getElementById('st').textContent='disconnected';}
}
setInterval(tick,450);tick();
</script></body></html>"##;

const UI: &str = r#"<!doctype html><html><head><meta charset=utf-8>
<meta name=viewport content="width=device-width,initial-scale=1">
<title>b108gl-local</title>
<style>
body{font-family:system-ui,sans-serif;margin:0;background:#101418;color:#e6edf3}
header{padding:12px 16px;background:#161b22;border-bottom:1px solid #30363d;font-weight:600}
.wrap{padding:16px;max-width:760px;margin:auto}
.tiles{display:grid;grid-template-columns:repeat(auto-fit,minmax(130px,1fr));gap:10px}
.tile{background:#161b22;border:1px solid #30363d;border-radius:10px;padding:12px}
.tile .k{font-size:12px;color:#8b949e}.tile .v{font-size:20px;font-weight:600;margin-top:4px}
.row{margin-top:18px}.row h3{margin:0 0 8px;font-size:13px;color:#8b949e;text-transform:uppercase;letter-spacing:.04em}
button{background:#21262d;color:#e6edf3;border:1px solid #30363d;border-radius:8px;padding:9px 12px;margin:3px;cursor:pointer;font-size:14px}
button:hover{background:#30363d}
.move button{border-color:#8a5}.danger{color:#f85149}
pre{background:#0d1117;border:1px solid #30363d;border-radius:8px;padding:10px;overflow:auto;font-size:12px;max-height:40vh}
.dot{display:inline-block;width:9px;height:9px;border-radius:50%;margin-right:6px}
</style></head><body>
<header><span id=cdot class=dot></span>b108gl-local <span id=did style="color:#8b949e;font-weight:400"></span><span style="float:right;font-weight:400"><a href=/control style="color:#58a6ff;text-decoration:none">&#9881; Full control</a> &nbsp; <a href=/map style="color:#58a6ff;text-decoration:none">&#128506; Map</a> &nbsp; <a href=/wifi style="color:#58a6ff;text-decoration:none">&#128246; WiFi</a> &nbsp; <a href=/debug style="color:#58a6ff;text-decoration:none">&#129520; Sensors</a></span></header>
<div class=wrap>
<div class=tiles id=tiles></div>
<div class=row><h3>Fan</h3><div>
<button onclick=cmd('/api/fan?level=1')>Quiet</button>
<button onclick=cmd('/api/fan?level=2')>Standard</button>
<button onclick=cmd('/api/fan?level=3')>Strong</button>
<button onclick=cmd('/api/fan?level=4')>Max</button></div></div>
<div class=row><h3>Water</h3><div>
<button onclick=cmd('/api/water?level=0')>Off</button>
<button onclick=cmd('/api/water?level=1')>Low</button>
<button onclick=cmd('/api/water?level=2')>Med</button>
<button onclick=cmd('/api/water?level=3')>High</button></div></div>
<div class=row><h3>Safe</h3><div>
<button onclick=cmd('/api/locate')>Locate (beep)</button>
<button onclick=refresh()>Refresh</button></div></div>
<div class="row move"><h3 class=danger>Movement — robot will drive</h3><div>
<button onclick=cmd('/api/start')>Start</button>
<button onclick=cmd('/api/pause')>Pause</button>
<button onclick=cmd('/api/stop')>Stop</button>
<button onclick=cmd('/api/home')>Dock</button>
<button onclick=cmd('/api/charge')>Charge</button></div></div>
<div class=row><h3>State</h3><pre id=raw></pre></div>
<div class=row><h3>Last command</h3><pre id=last>-</pre></div>
</div>
<script>
async function refresh(){
 try{let r=await fetch('/api/state');let s=await r.json();render(s);}catch(e){document.getElementById('cdot').style.background='#f85149';}
}
function render(s){
 document.getElementById('cdot').style.background=s.connected?'#3fb950':'#f85149';
 document.getElementById('did').textContent=s.did?('did '+s.did):'';
 let pos=s.position?('['+s.position.join(', ')+']'):'-';
 let tiles=[['Status',(s.status&&s.status.name)||'-'],['Battery',(s.battery!=null?s.battery+'%':'-')],
  ['Charging',s.charging==1?'yes':'no'],['Fault',s.fault],['Fan',s.fan],['Water',s.water],
  ['Area m2',s.clean_area_m2],['Time s',s.clean_time_s],['Position',pos],['Updated',s.age_s+'s ago']];
 document.getElementById('tiles').innerHTML=tiles.map(t=>`<div class=tile><div class=k>${t[0]}</div><div class=v>${t[1]==null?'-':t[1]}</div></div>`).join('');
 document.getElementById('raw').textContent=JSON.stringify(s.props,null,1);
}
async function cmd(u){
 document.getElementById('last').textContent=u+' ...';
 try{let r=await fetch(u);let j=await r.json();document.getElementById('last').textContent=u+'\n'+JSON.stringify(j);}
 catch(e){document.getElementById('last').textContent=u+' ERROR '+e;}
 setTimeout(refresh,600);
}
refresh();setInterval(refresh,2000);
</script></body></html>"#;

// ---------------------------------------------------------------------------
// MQTT / Home Assistant bridge (HA MQTT Vacuum, schema=state)
// ---------------------------------------------------------------------------

fn mqtt_action(state: &State, did: &str, siid: i64, aiid: i64) {
    let _ = command(
        state,
        "action",
        json!({ "did": did, "siid": siid, "aiid": aiid, "in": [] }),
        Duration::from_secs(4),
    );
}

fn ha_state_payload(state: &State) -> String {
    let st = state.lock().unwrap();
    let status = get_prop(&st, 2, 1).and_then(|v| v.as_i64());
    let fault = get_prop(&st, 2, 2).and_then(|v| v.as_i64()).unwrap_or(0);
    let battery = get_prop(&st, 3, 1).and_then(|v| v.as_i64());
    let fan = get_prop(&st, 2, 8).and_then(|v| v.as_i64());
    let hastate = if fault != 0 {
        "error"
    } else {
        match status {
            Some(1) | Some(7) => "idle",
            Some(2) | Some(3) | Some(8) => "docked",
            Some(4) | Some(9) => "cleaning",
            Some(5) => "paused",
            Some(6) => "returning",
            _ => "idle",
        }
    };
    let fanname = match fan {
        Some(1) => "quiet",
        Some(2) => "standard",
        Some(3) => "strong",
        Some(4) => "max",
        _ => "standard",
    };
    json!({ "state": hastate, "battery_level": battery, "fan_speed": fanname }).to_string()
}

fn ha_discovery(did: &str, base: &str) -> String {
    json!({
        "name": "S20+",
        "schema": "state",
        "unique_id": format!("b108gl_{did}"),
        "supported_features": ["start","pause","stop","return_home","status","locate","fan_speed"],
        "command_topic": format!("{base}/command"),
        "state_topic": format!("{base}/state"),
        "set_fan_speed_topic": format!("{base}/set_fan_speed"),
        "fan_speed_list": ["quiet","standard","strong","max"],
        "json_attributes_topic": format!("{base}/attrs"),
        "availability_topic": format!("{base}/avail"),
        "device": {
            "identifiers": [format!("b108gl_{did}")],
            "name": "Xiaomi Robot Vacuum S20+",
            "manufacturer": "Xiaomi",
            "model": "xiaomi.vacuum.b108gl"
        }
    })
    .to_string()
}

fn ha_discovery_battery(did: &str, base: &str) -> String {
    json!({
        "name": "Battery",
        "unique_id": format!("b108gl_{did}_battery"),
        "state_topic": format!("{base}/state"),
        "value_template": "{{ value_json.battery_level }}",
        "device_class": "battery",
        "unit_of_measurement": "%",
        "state_class": "measurement",
        "entity_category": "diagnostic",
        "availability_topic": format!("{base}/avail"),
        "device": {
            "identifiers": [format!("b108gl_{did}")],
            "name": "Xiaomi Robot Vacuum S20+",
            "manufacturer": "Xiaomi",
            "model": "xiaomi.vacuum.b108gl"
        }
    })
    .to_string()
}

fn handle_ha_command(state: &State, topic: &str, payload: &str, did: &str) {
    eprintln!("[mqtt] cmd {topic} = {payload}");
    if topic.ends_with("/command") {
        match payload {
            "start" => mqtt_action(state, did, 2, 1),
            "pause" => mqtt_action(state, did, 2, 6),
            "stop" => mqtt_action(state, did, 2, 2),
            "return_to_base" => mqtt_action(state, did, 6, 15),
            "locate" => mqtt_action(state, did, 6, 6),
            _ => {}
        }
    } else if topic.ends_with("/set_fan_speed") {
        let v = match payload {
            "quiet" => 1,
            "standard" => 2,
            "strong" => 3,
            "max" => 4,
            _ => return,
        };
        let _ = command(
            state,
            "set_properties",
            json!([{ "did": "0", "siid": 2, "piid": 8, "value": v }]),
            Duration::from_secs(4),
        );
    }
}

fn mqtt_bridge(
    state: State,
    addr: String,
    user: Option<String>,
    pass: Option<String>,
    prefix: String,
) {
    loop {
        // Topics/uid depend on the device id; wait until we've learned it.
        let did = loop {
            if let Some(d) = state.lock().unwrap().did.clone() {
                break d;
            }
            std::thread::sleep(Duration::from_secs(2));
        };
        let base = format!("{prefix}/{did}");
        let client_id = format!("b108gl-{did}");
        match crate::mqtt::Mqtt::connect(&addr, &client_id, user.as_deref(), pass.as_deref(), 30) {
            Ok(mut m) => {
                eprintln!("[mqtt] connected to {addr} (base {base})");
                let _ = m.publish(
                    &format!("homeassistant/vacuum/b108gl_{did}/config"),
                    ha_discovery(&did, &base).as_bytes(),
                    true,
                );
                let _ = m.publish(
                    &format!("homeassistant/sensor/b108gl_{did}_battery/config"),
                    ha_discovery_battery(&did, &base).as_bytes(),
                    true,
                );
                let _ = m.publish(&format!("{base}/avail"), b"online", true);
                let _ = m.subscribe(&format!("{base}/command"));
                let _ = m.subscribe(&format!("{base}/set_fan_speed"));
                m.set_read_timeout(Some(Duration::from_millis(1000)));
                let mut last = Instant::now()
                    .checked_sub(Duration::from_secs(10))
                    .unwrap_or_else(Instant::now);
                loop {
                    match m.read() {
                        Ok(crate::mqtt::Incoming::Publish { topic, payload }) => {
                            handle_ha_command(&state, &topic, &String::from_utf8_lossy(&payload), &did);
                            last = Instant::now()
                                .checked_sub(Duration::from_secs(10))
                                .unwrap_or_else(Instant::now);
                        }
                        Ok(_) => {}
                        Err(e) => {
                            eprintln!("[mqtt] read error: {e}");
                            break;
                        }
                    }
                    if last.elapsed() >= Duration::from_secs(5) {
                        last = Instant::now();
                        let _ = m.publish(&format!("{base}/state"), ha_state_payload(&state).as_bytes(), false);
                        let _ = m.publish(
                            &format!("{base}/attrs"),
                            state_json(&state).to_string().as_bytes(),
                            false,
                        );
                        if m.ping().is_err() {
                            break;
                        }
                    }
                }
            }
            Err(e) => eprintln!("[mqtt] connect {addr} failed: {e}"),
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}
