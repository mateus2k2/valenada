# Rust port of Valetudo for the Xiaomi S20+ (`xiaomi.vacuum.b108gl`) — implementation plan

_Supersedes the "Path A" sketch in [PORT_DECISION_BRIEF.md](PORT_DECISION_BRIEF.md). Builds on the RE in [rea-workspace/](rea-workspace/). Written to be executable by a later session with no prior context._

---

## 0. TL;DR — the decision

Build a single small static ARMv7 binary (`b108gl-local`) that runs **on the robot**, in place of the current `dummycloud.sh`, and exposes:

- a **local web UI** at `http://<robot>/` (status, control, later a map), and
- **MQTT** with Home Assistant autodiscovery.

**Control transport = LAN miio over loopback UDP `127.0.0.1:54321`** (the protocol python-miio speaks), using the robot's own device token. **Map = read `/data/hoslam/MAP_<id>` off disk.** This deletes the hardest piece of the brief entirely: there is **no cloud impersonation, no TLS, and no PSK** on the v1 path.

- **Fresh/never-bound robots work** — the token is generated locally at first boot, not by the cloud (see §11). The binary **reads + decrypts the token from the device at startup**; it is never hard-coded.
- **Do not write Rust until the Phase-0 on-device spikes pass** (§2). The one genuine unknown is whether this specific firmware forwards MIOT `get/set/action` over LAN. A ~10-minute test settles it.
- **Fallbacks if LAN is read-only/ECDH-gated:** (A) fake-cloud TLS with the `openssl` crate's PSK callback + `@SECLEVEL=0`; (B) ot_agent socket — ruled out for v1 (§4). Budget weeks for either.
- **Budget:** binary ~3–6 MB stripped, idle RSS ~8–12 MB (vs. Node's ~35–45 MB floor on ~74 MB free).
- **First browser demo** (status + battery + start/stop/pause/dock + fan/water) in ~1–2 sessions after M0.

---

## 1. Corrections to the brief (confirmed this session)

| Brief said | Reality |
|---|---|
| "PSK TLS is first-class in rustls (`DangerousServerConfig`)" | **False, twice.** rustls implements **no** TLS 1.2 PSK/RSA-PSK suites (they lack forward secrecy + are MAC-then-encrypt, both on rustls's permanent "non-features" list), and the named type doesn't exist. Fake-cloud would need the `openssl` crate. |
| Reuse Valetudo's Dummycloud | Valetudo's `Dummycloud` is a **UDP-8053 plaintext-AES** miio socket, **not** a TLS server; `MiioValetudoRobot` returns `501 "miio/tcp not implemented"` for the TLS cloud variant this robot uses. Only the MIOT **JSON payload** layer is reusable, not the transport. |
| zig already set up on WSL | `cargo`/`rustc`/`rustup`/`zig` are **not on PATH**; no Docker. Toolchain setup is step 0. |
| (adapter is a starting point) | The drafted `XiaomiB108glValetudoRobot.js` has **no status/battery polling** at all (no `pollState`/`parseAndUpdateState`), and several Dreame capability classes would ship **60×/100×-wrong** stats/consumables if reused verbatim (unit mismatches). The Rust port writes b108gl-specific parsers. |
| (map is ~500 LOC) | The React map **renderer is reusable as-is (0 LOC)** if the backend emits Valetudo `RawMapData` JSON. A useful v1 map needs **no** Cartographer pixel decode (§7). |

---

## 2. Phase 0 — on-device spikes (RUN BEFORE WRITING ANY RUST)

These are cheap, they settle every load-bearing unknown, and they gate the whole architecture. Run spikes 1–4 from a **real host on the robot's LAN segment (a Pi or the Home Assistant box), not WSL** — the only prior LAN probe timed out on WSL2 NAT. Token (hex) and IP are in the private connection sheet (kept local, not in this repo); robot IP `<ROBOT_IP>`, did `<DID>`.

### Spike 1 — THE FORK: does LAN forward MIOT control? (~10 min)
```sh
pip install python-miio
# a) handshake + generic info must answer:
miiocli device --ip <ROBOT_IP> --token <HEXTOKEN> info
# b) the decisive test — MIOT property read:
miiocli device --ip <ROBOT_IP> --token <HEXTOKEN> \
  raw-command get_properties '[{"did":"<DID>","siid":2,"piid":1},{"did":"<DID>","siid":3,"piid":1}]'
# c) a side-effect-safe action (locate = beep):
miiocli device --ip <ROBOT_IP> --token <HEXTOKEN> \
  raw-command action '{"did":"<DID>","siid":6,"aiid":6,"in":[]}'
```
- **`code:0` + real values, and the robot beeps → build the LAN path (primary architecture).**
- **(a) works but (b)/(c) return `unknown_method`/`-9999`/timeout → LAN is read-only or cloud-gated** → go to the fake-cloud fallback (§4).
- **Even (a) fails despite the correct token →** the device likely requires the **ECDH LAN handshake** (`handshake_ecdh`/`ecdh/public_key` were found in `miio_client`; this is an MSC security-chip device). Then either implement ECDH-miio (bigger) or fall back. Capture a packet with `tcpdump -X udp port 54321` to confirm classic `0x2131` vs ECDH framing.

### Spike 2 — map reality (on robot, SSH, during an active clean)
```sh
find /data /mnt /tmp -iname '*map*' -o -iname 'MAP_*' 2>/dev/null
# then watch for live updates while cleaning:
while :; do stat -c '%n %s %y' /data/hoslam/MAP_* 2>/dev/null; sleep 2; done
```
Settles: does the file update **live** (→ live map view) or only **at end-of-clean** (→ snapshot only)? Also read `vacuum-position` (7/4) over whatever channel works, and grep the FS for the current `map-obj-name` (7/1) — if that name resolves to a **local file**, disk-read works; if it's a **remote object URL**, blocking the cloud would break the map (a catch-22 to note).

### Spike 3 — fresh-robot / token is local (optional, DESTRUCTIVE — regenerates the token)
```sh
cat /etc/sysconfig/device/device.conf          # expect mac=, device_id=, mjac_*, and NO key=
# prove local, account-free generation:
service miiot stop
rm -rf /etc/sysconfig/miiot/* ; service miiot start ; sleep 5
ls -l /etc/sysconfig/miiot/                     # device.token reappears with no cloud involved
MAC=$(grep -m1 '^mac=' /etc/sysconfig/device/device.conf | cut -d= -f2)
cat /etc/sysconfig/miiot/device.token | openssl aes-128-cbc -d -k "$MAC" -base64 -iter 100 -pbkdf2
# => b108gltk=<new 16-char token>
```
Confirms §11 on your actual unit. Re-bind in Mi Home afterward only if you still use it.

### Spike 4 — socket map sanity (on robot, SSH)
```sh
ss -lunp 2>/dev/null | grep 54321         # LAN miio UDP server present
ss -ltnp 2>/dev/null | grep -E '54322|54323|33222'   # miio_client local TCP (ot_agent)
ss -tnp  2>/dev/null | grep ':443'        # single outbound cloud TLS
```

### Spike 5 — toolchain + hello binary (in WSL, independent of robot) == M0
Install the toolchain (§10), cross-build a hello-world to `arm-unknown-linux-gnueabihf.2.23`, tar-pipe it to `/data/valetudo/`, run it over SSH, confirm it logs. Proves the whole build+deploy loop before any app code.

**Decision gate:** Spike 1 picks the architecture. Everything below assumes Spike 1 passes (LAN path). If it doesn't, the capability/map/UI/build work is unchanged — only the transport module swaps to the fake-cloud fallback.

---

## 3. Architecture

```
                         ROBOT (122 MB RAM, ~74 free)
 ┌───────────────────────────────────────────────────────────────┐
 │  demo_rplidar (SLAM, OOM-protected -700, OBSERVE ONLY)         │
 │     └─ writes /data/hoslam/MAP_<id>  (bmap) ───────────┐       │
 │                                                        ▼       │
 │  miio_client (stock) ── UDP 0.0.0.0:54321 ◄──┐   b108gl-local │
 │     (holds token; relays to wifi_app_server) │   (our Rust)   │
 │                                              │   ┌──────────┐ │
 │                            loopback UDP ─────┴──►│ miio_lan │ │
 │                                                  │  + miot  │ │
 │                                                  ├──────────┤ │
 │                                        map.rs ──►│  state   │ │
 │                                                  │  cache   │ │
 │                                                  ├────┬─────┤ │
 │                                            http ◄┘    └► mqtt│ │
 │                                            :80          broker│
 └──────────────────────────────────────────────┼──────────┼───┘
                                        browser  ▼          ▼  Home Assistant
```

Three planes, one in-memory `RobotState` cache fanned out over a `tokio::watch`/`broadcast` channel:

- **Control/state** — `miio_lan` speaks miio to `127.0.0.1:54321`; `miot` holds the SIID/PIID tables; `state` polls on a timer and decodes into Valetudo-shaped attributes.
- **Presentation** — `http` (axum) serves a strict **subset of Valetudo's `/api/v2`** REST+SSE contract plus an embedded SPA; `mqtt` (rumqttc) publishes HA autodiscovery and subscribes to commands.
- **Map** — `map` watches `/data/hoslam`, parses bmap → emits Valetudo `RawMapData` JSON (v3).

Placement: one binary in `/data/valetudo/`, launched by the existing failsafe boot hook. Nothing touches the signed rootfs or the SLAM process.

---

## 4. Transport: primary + fallbacks

### Primary — LAN miio (recommended, gated on Spike 1)
Two unknowns total, both cheap: (1) does LAN forward MIOT (Spike 1); (2) classic-AES vs ECDH (Spike 1c/tcpdump). The entire wire format is already implemented in Valetudo's `Codec.js`/`MiioHeader.js` and is a near-line-for-line Rust port:

**miio LAN packet = 32-byte header + AES-128-CBC(JSON):**
| off | len | field |
|----|----|----|
| 0 | 2 | magic `0x2131` (BE) |
| 2 | 2 | length = payload + 32 (BE) |
| 4 | 4 | unknown (`0` data; `0xFFFFFFFF` hello) |
| 8 | 4 | device id (BE) |
| 12 | 4 | stamp = device epoch secs (BE) |
| 16 | 16 | `MD5(header[0:16] ‖ token ‖ ciphertext)` |
| 32 | … | `AES-128-CBC`(PKCS7) of the JSON |

Key schedule: `key = MD5(token)`, `iv = MD5(key ‖ token)`. **Handshake:** send 32 bytes all-`0xFF` (magic+len only); robot replies with its stamp; adopt it (120 s validity, re-handshake if stale). **App layer:** plain JSON `{"id":N,"method":"get_properties"|"set_properties"|"action","params":…}` by `siid/piid/aiid` — exactly `DreameMiotHelper`. Pure-Rust crates: `tokio` (UDP), `aes`, `cbc` (**pin the version — 0.1→0.2 renamed the trait**), `md-5`, `byteorder`, `serde_json`. ~1–2 MB, zero C.

### Fallback A — fake-cloud TLS (only if Spike 1 shows LAN unusable)
A PSK-TLS server on `127.0.0.1:443` that stock `miio_client` connects to (via the existing `connect_redirect.so` shim). **Two deep unknowns:** (1) the PSK key derivation from `device.token` is undocumented; (2) the MiCloudTcp/MIOT-over-TCP frame format was **never decompiled** (`SIID_PIID_DECOMP.txt` bodies are empty). Build with the **`openssl` crate**: `set_psk_server_callback` + `builder.set_cipher_list("@SECLEVEL=0:PSK-AES128-CBC-SHA:RSA-PSK-AES128-CBC-SHA")` + `set_security_level(0)`. **This `@SECLEVEL=0` + explicit-suite recipe is also the fix for your current shell dummycloud's "no shared cipher"** — OpenSSL's default security level silently drops the legacy PSK-CBC-SHA suites the client wants. De-risk the PSK/framing by *dynamic* capture (frida/gdb hook on `SSL_CTX_set_psk_client_callback` in `miio_client`), not static RE. Budget weeks; +2.5–5 MB (vendored openssl) or ~+0.3–0.6 MB (mbedtls, heavier toolchain).

### Fallback B — ot_agent socket (`127.0.0.1:54322`): OUT for v1
Token-free and TLS-free, **but**: `miio_client` is the *server* and `wifi_app_server` the *client*, so using it means **impersonating `miio_client`** (kill it, let the app reconnect to our server) over an **undocumented, OTA-fragile binary framing** that shares the same un-decompiled layout as Fallback A. Not a first-version transport.

---

## 5. Rust modules + crates

| file | responsibility | crates |
|---|---|---|
| `main.rs` | tokio **current-thread** (or 1–2 workers, 512 KB stacks); load config; spawn poll loop, HTTP, MQTT, (v3) map watcher; SIGTERM. | `tokio`, `anyhow` |
| `config.rs` | serde config from `/data/valetudo/config.json` over compiled defaults; **token read+decrypted from device at startup**, never logged. | `serde`, `serde_json` |
| `token.rs` | read `/etc/sysconfig/device/device.conf` (MAC) + `/etc/sysconfig/miiot/device.token`; AES-128-CBC decrypt (`-k MAC -iter 100 -pbkdf2`), strip `b108gltk=`. | `aes`, `cbc`, `pbkdf2`/`openssl`-free |
| `miio_lan.rs` | the transport (§4): 0x2131 framing, hello, AES-CBC, MD5, id correlation, retry/re-hello. `call(method, params) -> Value`. | `tokio`, `aes`, `cbc`, `md-5`, `byteorder`, `serde_json`, `thiserror` |
| `miot.rs` | b108gl SIID/PIID/AIID consts + typed enums with **b108gl-correct encodings** (do NOT reuse Dreame unit math). | `serde`, `serde_repr` |
| `state.rs` | `RobotState` cache + poll loop; status map; stats/consumable unit conversions; `watch`/`broadcast` fan-out. | `tokio`, `serde` |
| `http.rs` | axum: subset of `/api/v2` REST + SSE (`~5 s` keepalive) + embedded SPA; **stable `x-valetudo-commit-id` on every response**. | `axum`, `tower-http`, `rust-embed`, `serde_json` |
| `mqtt.rs` | rumqttc: HA autodiscovery + state publish + command subscribe. | `rumqttc`, `serde_json` |
| `map.rs` (v3) | watch `/data/hoslam`; parse bmap; emit `RawMapData` JSON. | `byteorder`, `serde_json`, `notify` (+`prost` for v2 Cartographer) |
| `ui/` | hand-written SPA embedded via rust-embed. | — |

```toml
[profile.release]
opt-level = "z"
lto = true
codegen-units = 1
panic = "abort"
strip = true
```
Logging: stdout is already captured to `/mnt/milog/` by the launcher, so a tiny `log`+`env_logger` (or `eprintln!`) is enough — skip `tracing` to save size.

---

## 6. Capability tiers (exact MIOT, with the unit traps)

**Status enum (2/1):** 1 Standby · 2 Charging · 3 ChargeResume · 4 Working · 5 Paused · 6 Returning · 7 Remote · 8 FullCharged · 9 Mapping · 10 Upgrading. Needs a **b108gl-specific** status map (Dreame's does not apply); derive `docked` from 2/8 + charging-state 3/2.

### v1 — minimal usable (all documented; the real work is the poll loop)
| feature | MIOT | Valetudo |
|---|---|---|
| status | prop 2/1 (+3/2, +2/2 fault) | StatusStateAttribute |
| battery | prop 3/1 | BatteryStateAttribute |
| start / resume | action 2/1 (resume may need 6/1 — verify) | BasicControl.start |
| stop | action 2/2 | BasicControl.stop |
| pause | action 2/6 (native pause DOES exist) | BasicControl.pause |
| return home | action 6/15 stop-and-gocharge (alt 3/1 — verify) | BasicControl.home |
| fan speed | prop 2/8 (1 Quiet…4 Max) | FanSpeedControl preset |
| water | prop 2/9 (0 Off…3) | WaterUsageControl preset |
| locate | action 6/6 find-vacuum | LocateCapability |
| op mode (cheap) | prop 2/3 (1 Sweep/2 Mop/3 Both/4 Sweep-then-Mop) | OperationModeControl |

### v2 — stats, consumables, zones, rooms
- **Current statistics — WATCH THE UNITS:** area `2/5` is **0.01 m²** → emit `raw×100` cm² (Dreame's `×10000` is 100× wrong); time `2/6` is **seconds** → `raw×1` (Dreame's `×60` is 60× wrong).
- **Consumables `8/9/10/11`:** life-level **piid 2 is a PERCENT** → emit percent (Dreame's `×60 MINUTES` is nonsense); left-time piid 1 is **days**; reset via `aiid 1`. (No sensor-life on b108gl.)
- **Zone cleaning** action `2/9` ← prop `2/10 zone-ids`; **room cleaning** action `2/13` ← prop `2/13 vacuum-room-ids`. **RE-gated:** the zone/room string payload formats are undocumented; ot_agent uses rect structs with coords `/5 mm`. The drafted `DreameZoneCleaning`/`MapSegmentation` wiring is invalid for b108gl — write custom encoders + a b108gl coordinate transform.

### v3 — map, restrictions, DND, timers, voice, carpet (mostly RE-gated)
Live map (service 7; §7); virtual walls `2/12` + no-go/no-mop `2/11` (string payloads, RE); DND `6/3` switch + `6/4` **uint32 packed start/end** (decode the packing); timers `6/5`+actions; voice pack service 14 (action + discrete params); carpet `2/20`/`2/21`/`6/6`; speaker volume `4/2`.

---

## 7. Map (reuse the renderer; parse bmap → `RawMapData`)

**Realistic path: parse bmap → emit Valetudo `RawMapData` JSON → reuse the React renderer unchanged (0 renderer LOC).** Verified byte-for-byte against the real `MAP_4`.

- **v1 map (no Cartographer decode):** the ~165 KB compressed occupancy grid can be **skipped**. The file tail is a room-polygon table (10 real rooms: Sala, Cozinha, Quarto Mateus…). Parse those polygons, **scanline-fill each into a Valetudo `segment` pixel layer** (+ a `floor` union), RLE-compress, add a `robot_position` entity from `vacuum-position` (7/4). ~700–800 LOC, one RE session to pin the tail float layout. Gotchas: Valetudo has **no vector "room" primitive** (rooms must be pixel segment layers) and **drops any map with zero layers**, so a bare dot+text won't render.
- **v2 map (full fidelity):** decode the Cartographer `ProbabilityGrid` submaps (protobuf, via `prost`) + pose-stitch → true floor/wall layers. The one real unknown; 3–6 RE sessions on `demo_rplidar`. Defer.
- **`RawMapData` essentials:** `metaData.version = 2`; `size`/`pixelSize` in **cm**; `layers[].compressedPixels` are RLE triplets `[xStart,y,count]` in **grid-cell indices**; `entities[].points` in **cm** (the classic two-coordinate-space trap). Standard route `GET /api/v2/robot/state/map` + `MapUpdated` SSE (full map each push).

---

## 8. Web UI (bespoke-minimal, Valetudo-subset, staged)

v1 = a hand-written single-page app embedded in the binary: status pill, battery, start/stop/pause/dock, fan/water selectors. **Keep every endpoint a strict subset of Valetudo's real `/api/v2` paths and JSON** so later React-renderer reuse is purely additive. Minimal v1 endpoints:

- `GET /api/v2/robot` · `GET /api/v2/robot/capabilities`
- `GET /api/v2/robot/state/attributes` (status+battery+presets in one) · `GET …/attributes/sse`
- `GET …/capabilities/FanSpeedControlCapability/presets` (+ Water, + OperationMode)
- `PUT …/capabilities/BasicControlCapability` `{action}` · `PUT …/{FanSpeed,WaterUsage}…/preset` `{name}`
- emit a **stable `x-valetudo-commit-id`** header or the stock client reload-loops.

Staging: bespoke (v1–v2, no/low map) → once `map.rs` emits `RawMapData`, graft either the full React bundle or just the self-contained `src/map/` renderer (~9.5k LOC) for the interactive map.

---

## 9. MQTT / Home Assistant

`rumqttc`, driven from the same `RobotState` channel. Default to **HA-native MQTT-Vacuum autodiscovery** (`homeassistant/vacuum/<id>/config`) — works in HA out of the box, matches the Path-2 skeleton in the private connection sheet (kept local, not in this repo). Optionally add Valetudo-schema topics later for community HA blueprints. Broker/credentials/topic-prefix in config.

---

## 10. Build & deploy

Run everything in **WSL Ubuntu** (matches the proven shim build; keeps the POSIX tar-pipe/dropbear deploy in one shell).

**Toolchain (primary):**
```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y && . "$HOME/.cargo/env"
rustup target add arm-unknown-linux-gnueabihf        # rustc still needs the std even under zigbuild
# zig 0.17.1 on PATH (reuse existing copy if found, else download from ziglang.org); verify: zig version
cargo install --locked cargo-zigbuild
```
**Fallback:** `cross` **pinned to an `ubuntu:16.04` base** (= glibc 2.23 exactly — the stock cross image overshoots and won't boot), once Docker is installed.

**Build:**
```sh
cargo zigbuild --release --target arm-unknown-linux-gnueabihf.2.23
```
- The `.2.23` pin makes zig link glibc-2.23 symbol stubs (essential once tokio pulls newer symbols). **Hard-float `gnueabihf` is mandatory** (verified from the shim's ELF: VFP registers, `GLIBC` dynamic). Keep glibc-**dynamic** (do not add `+crt-static`); matches the working shim and dodges NSS static-link pitfalls. (Alt: `armv7-unknown-linux-gnueabihf` + `-C target-cpu=cortex-a7` only if ever doing heavy in-binary work — not needed, this daemon is I/O-bound. musl-static is a viable alternative if a glibc symbol ever bites.)

**Embed the UI** with `rust-embed` (disk-reload in debug, compression in release) — assets sit in read-only `.rodata`, ~0 RSS cost.

**Deploy** into the existing failsafe chain `S99ulog → /mnt/ulog_debug/ulogdebug.conf → /data/valetudo/launch.sh`. Change **one line**: make `launch.sh` `exec /data/valetudo/b108gl-local` instead of node. No hook change (it already `exit 0`s and only checks `launch.sh` is `-x`). Install atomically: write `b108gl-local.new`, `chmod +x`, `mv` over the live name (atomic on ubifs). Push via the existing `installer/push_to_robot.sh` tar-pipe (dropbear has no scp; keep its ssh options and LF line-endings). Binary must tolerate double-launch (`SO_REUSEADDR`, exit clean if port bound). Config/state under `/data/valetudo/`; logs to `/mnt/milog/`.

---

## 11. Fresh robot / provisioning / token bootstrap (answer to "what about a robot that never connected an account?")

**It works with no Xiaomi account, ever** — confirmed from the firmware:

- The 16-byte token is **generated locally by `miio_client` at first boot** (`STATE_TOKEN_DONE`, before any WiFi/cloud), triggered by absence (`config.db has no token` → `generate_token`). It's stored in `config.db` (UnQLite) and mirrored, AES-encrypted (key = MAC), into `/data/etc/sysconfig/miiot/device.token`.
- The factory rootfs ships **no** token/did/key (`device.conf` = `vendor`+`model` only). The **DID comes from the MJAC hardware security chip**, not the cloud.
- The cloud **never mints** the token — it only *learns* it at bind and can optionally *rotate* it (`_internal.update_dtoken`, post-STA only).
- The token is **random** (not derivable from MAC/DID) → you must **read the persisted value off the device**; root gives you that directly.
- **WiFi is configurable locally with no account** (write `wifi.conf`/wpa_supplicant + `service miiot restart`). UDP 54321 **serves from boot, including SoftAP** mode (robot = `192.168.14.1`). `service miiot reset_wifi` = `rm -rf miiot/*` → local token regeneration.

**Design consequences (requirements):**
1. `token.rs` reads MAC + `device.token` and decrypts at **startup** — the token is **never** hard-coded. The binary is then reproducible on any rooted unit.
2. Document a one-time, account-free provisioning step (write WiFi creds locally, or use stock SoftAP/BLE which sends only WiFi creds; the account-bind step is separate and skippable).
3. _(INFERRED, not yet decompiled: the token is random via `/dev/urandom`/mbedtls-DRBG/MJAC — Spike 3 confirms local generation empirically; a Ghidra headless run on `generate_token` would upgrade this to CONFIRMED.)_

---

## 12. Milestones

| M | goal | exit criteria | est |
|---|---|---|---|
| **M0** | toolchain + hello binary on robot | cross-build `arm-unknown-linux-gnueabihf.2.23`, `<6 MB`, tar-pipe deploy, runs + logs to `/mnt/milog/` | 0.5–1 |
| **M1** | LAN transport proven | handshake + AES-CBC vs `127.0.0.1:54321`; `get_properties` returns status+battery; token read from device. **GO/NO-GO** | 1 |
| **M2** | control + state cache | set fan/water; actions start/stop/pause/home/locate read back; v1 poll loop + status map | 1 |
| **M3** | HTTP + bespoke UI — **FIRST DEMO** | `http://robot/` shows live status+battery, operates buttons + fan/water over SSE, no reload | 1 |
| **M4** | MQTT + HA autodiscovery; boot-hook wired | robot appears in HA; commands work; survives cold reboot | 1 |
| **M5** | stats + consumables + presets (v2) | b108gl-correct units; resets; op-mode + volume | 1 |
| **M6** | zones + rooms (RE-gated) | zone/room string payloads + coord transform RE'd; real cleans trigger | 1–2 |
| **M7** | live map (v3, long pole) | bmap → `RawMapData` (rooms+robot dot), renderer shows it | 2–4 |
| **M8** | restrictions, DND, timers, voice, carpet + hardening | per §6 v3; auto-restart; optional cloud-block toggle | ongoing |

First usable demo at **M3** (~1–2 sessions after M0).

---

## 13. Risk register (ranked)

| sev | risk | de-risk |
|---|---|---|
| **sinks** | LAN forwards no MIOT control (read-only/cloud-gated) and we're forced into the un-decompiled PSK/ot_agent paths | **Spike 1** (before any Rust) |
| **sinks** | LAN requires ECDH handshake, not classic token-AES (MSC device) | Spike 1 + `tcpdump udp 54321` |
| major | fake-cloud fallback = undocumented PSK derivation × un-decompiled frame format | dynamic capture (frida/gdb on `miio_client`); timebox 1 day, else out-of-scope for v1 |
| major | live map needs the push channel; disk gives only end-of-clean floor plan | Spike 2 |
| major | `map-obj-name` is a remote cloud URL → cloud-block breaks the map | Spike 2 (grep FS for the obj name) |
| major | Cartographer pixel decode (v2) is a multi-session RE unknown | ship v1 rooms-raster first; defer v2 |
| minor | Dreame unit math shipped verbatim → 60×/100× wrong stats | b108gl-specific parsers; assert against Mi Home values |
| minor | pause/resume/home action ambiguity (2/1 vs 6/1, 6/15 vs 3/1) | fire each live, observe status transitions, before wiring |
| minor | current stack may be wedging the cloud (dummycloud "no shared cipher" + connect shim loop) | during Spike 1, disable the `LD_PRELOAD` wrapper so `miio_client` isn't stuck |
| minor | openssl-sys cross-compile under zig (fallback only) | only if forced to fake-cloud; try `vendored` + `CFLAGS='-isystem /usr/include'` |

---

## 14. Open decisions for you

1. **Cloud posture.** LAN coexists with Mi Home and needs no cloud blocking — recommend leaving cloud reachable until local control is solid. Full-offline (hosts redirect) stops OTAs **and** Mi Home.
2. **MQTT schema.** HA-native autodiscovery (recommended, simplest) vs Valetudo-compatible (community blueprints) vs custom.
3. **UI strategy.** Bespoke-minimal for v1–v2 (recommended), then at M7 decide: full React bundle (zone/timer editors too) vs vendor only the `src/map/` renderer.
4. **Build flavor.** glibc-dynamic via zig `.2.23` (recommended, matches proven shim) vs musl-static.
5. **Retire the dummycloud + `connect_redirect.so` shim?** Not needed for LAN; keep dormant as the Fallback-A control path, or remove.
6. **Fallback acceptance.** If Spike 1 shows LAN is control-crippled, is the weeks-long fake-cloud PSK path acceptable, or do we drop any action that proves cloud-only?

---

## 15. Repo scaffold

```
b108gl-local/
├── Cargo.toml                 # profile.release as §5; deps per §5
├── .cargo/config.toml         # [target.arm-unknown-linux-gnueabihf] if using a sysroot fallback
├── src/
│   ├── main.rs  config.rs  token.rs
│   ├── miio_lan.rs  miot.rs  state.rs
│   ├── http.rs  mqtt.rs  map.rs
├── ui/dist/                   # built SPA, embedded via rust-embed
└── deploy/
    ├── launch.sh              # exec /data/valetudo/b108gl-local
    ├── install_on_robot.sh    # atomic .new → mv
    └── push_to_robot.sh       # tar-pipe (from installer/)
```

**Immediate next action:** run Spike 1 (needs you on the robot's LAN). M0 (toolchain + hello binary, Spike 5) can start in parallel and needs no robot decision.
