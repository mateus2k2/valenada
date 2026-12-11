//! A self-contained "debug sensors" page (served at `/debug/sensors`, JSON at
//! `/api/debug/sensors`), ported from the old `b108gl-local` daemon. It parses
//! the tail of the robot's SLAM log (`/mnt/milog/rp_log`, override with
//! `B108GL_RPLOG`) for live motor duty/current, bumper, cliff, IR, and battery
//! telemetry. Read-only; nothing here moves the robot.

use axum::response::Html;
use axum::Json;
use serde_json::{json, Value};

fn tail_bytes(path: &str, n: u64) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(n))).ok()?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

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
    (e != 0).then(|| rest[..e].parse().ok()).flatten()
}
fn after_hex(line: &str, key: &str) -> Option<i64> {
    let i = line.find(key)? + key.len();
    let rest = &line[i..];
    let e = rest.find(|c: char| !c.is_ascii_hexdigit()).unwrap_or(rest.len());
    (e != 0).then(|| i64::from_str_radix(&rest[..e], 16).ok()).flatten()
}

/// Live sensor snapshot from the SLAM log tail.
pub fn sensors_json() -> Value {
    let path = std::env::var("B108GL_RPLOG").unwrap_or_else(|_| "/mnt/milog/rp_log".into());
    let data = tail_bytes(&path, 65536).unwrap_or_default();
    let lines: Vec<&str> = data.lines().collect();

    let mut bumps: Vec<Value> = Vec::new();
    for line in &lines {
        if let Some(i) = line.find("p-bump:") {
            let v = line[i + 7..].split_whitespace().next().unwrap_or("");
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
                rstate = Some(
                    line[i + 7..]
                        .split(|c: char| c == ',' || c.is_whitespace())
                        .next()
                        .unwrap_or("")
                        .to_string(),
                );
            }
        }
        if cliff.is_some() && avoid.is_some() && ir0.is_some() && ir1.is_some()
            && duty.is_some() && curr.is_some() && bms.is_some() && rstate.is_some()
        {
            break;
        }
    }
    json!({
        "ok": true, "state": rstate,
        "bump": { "last": last_bump, "events": bumps },
        "cliff": cliff, "avoid": avoid, "ir0": ir0, "ir1": ir1,
        "duty": duty, "curr": curr, "bms": bms,
    })
}

pub async fn sensors_api() -> Json<Value> {
    Json(sensors_json())
}

pub async fn sensors_page() -> Html<&'static str> {
    Html(PAGE)
}

const PAGE: &str = r##"<!doctype html><html><head><meta charset=utf-8>
<meta name=viewport content="width=device-width,initial-scale=1"><title>Valenada - Debug Sensors</title>
<style>
 body{margin:0;background:#111417;color:#e6e6e6;font:14px/1.4 system-ui,sans-serif}
 header{padding:14px 18px;font-size:18px;border-bottom:1px solid #222;display:flex;justify-content:space-between}
 .grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(240px,1fr));gap:12px;padding:16px}
 .card{background:#191d21;border:1px solid #23282d;border-radius:10px;padding:12px 14px}
 h2{margin:0 0 8px;font-size:13px;color:#9aa4ad;font-weight:600;text-transform:uppercase;letter-spacing:.04em}
 .row{display:flex;justify-content:space-between;padding:2px 0}
 .k{color:#8b949e}.v{font-variant-numeric:tabular-nums}
 .big{font-size:22px;font-weight:600}
 .muted{color:#6b747c;font-size:12px;padding:0 18px 18px}
 .ev{font-size:12px;color:#aeb6bd;max-height:120px;overflow:auto}
</style></head><body>
<header><span>Valenada — Debug Sensors</span><span id=st class=muted></span></header>
<div class=grid>
 <div class=card><h2>Robot state</h2><div class=big id=state>—</div></div>
 <div class=card><h2>Wheels</h2>
   <div class=row><span class=k>L duty / curr</span><span class=v id=lw>— / —</span></div>
   <div class=row><span class=k>R duty / curr</span><span class=v id=rw>— / —</span></div></div>
 <div class=card><h2>Brushes & pump (duty)</h2>
   <div class=row><span class=k>Fan</span><span class=v id=fan>—</span></div>
   <div class=row><span class=k>Roll / Side</span><span class=v id=rs>— / —</span></div>
   <div class=row><span class=k>Mop L/R</span><span class=v id=mop>— / —</span></div>
   <div class=row><span class=k>Pump</span><span class=v id=pump>—</span></div></div>
 <div class=card><h2>Cliff / avoid / IR</h2>
   <div class=row><span class=k>Cliff</span><span class=v id=cliff>—</span></div>
   <div class=row><span class=k>Avoid</span><span class=v id=avoid>—</span></div>
   <div class=row><span class=k>IR0 / IR1</span><span class=v id=ir>— / —</span></div></div>
 <div class=card><h2>Battery (BMS)</h2>
   <div class=row><span class=k>Voltage</span><span class=v id=mv>—</span></div>
   <div class=row><span class=k>Current</span><span class=v id=ma>—</span></div>
   <div class=row><span class=k>SoC / Temp</span><span class=v id=soc>— / —</span></div></div>
 <div class=card><h2>Bumper</h2>
   <div class=row><span class=k>Last</span><span class=v id=blast>—</span></div>
   <div class=ev id=bev></div></div>
</div>
<div class=muted>Updates ~2&times;/sec from the robot's SLAM log. Bumper &amp; cliff only log on change; wheels/IR/battery refresh while the robot is active — start a clean and watch.</div>
<script>
function g(id){return document.getElementById(id)}
function n(x){return (x===null||x===undefined)?'—':x}
async function tick(){
 try{
  const d=await (await fetch('/api/debug/sensors')).json();
  g('st').textContent='updated '+new Date().toLocaleTimeString();
  g('state').textContent=n(d.state);
  const du=d.duty||{},cu=d.curr||{},b=d.bms||{};
  g('lw').textContent=n(du.lwheel)+' / '+n(cu.lwheel);
  g('rw').textContent=n(du.rwheel)+' / '+n(cu.rwheel);
  g('fan').textContent=n(du.fan);
  g('rs').textContent=n(du.roll)+' / '+n(du.side);
  g('mop').textContent=n(du.lmop)+' / '+n(du.rmop);
  g('pump').textContent=n(du.pump);
  g('cliff').textContent=n(d.cliff);
  g('avoid').textContent=n(d.avoid);
  g('ir').textContent=(d.ir0==null?'—':'0x'+d.ir0.toString(16))+' / '+(d.ir1==null?'—':'0x'+d.ir1.toString(16));
  g('mv').textContent=d.bms?n(b.mv)+' mV':'—';
  g('ma').textContent=d.bms?n(b.ma)+' mA':'—';
  g('soc').textContent=n(b.soc)+(b.soc!=null?'%':'')+' / '+n(b.temp);
  const lb=d.bump&&d.bump.last;g('blast').textContent=lb?(lb.v+' @ '+lb.time):'—';
  g('bev').innerHTML=((d.bump&&d.bump.events)||[]).slice().reverse().map(e=>e.time+'  '+e.v).join('<br>');
 }catch(e){g('st').textContent='error: '+e}
}
tick();setInterval(tick,500);
</script></body></html>"##;
