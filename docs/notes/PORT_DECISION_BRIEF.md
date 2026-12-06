Written for: a later Claude Code session evaluating implementation paths.

# Local control for xiaomi.vacuum.b108gl — Rust port vs. slim Node build

## 1. What this project is

The user owns a Xiaomi Robot Vacuum S20+ (model `xiaomi.vacuum.b108gl`) and wants
**local control** of it — no dependency on Xiaomi's cloud. The intended UX:

- A **native web UI** reachable at `http://<robot-ip>/` for map view, start/stop,
  zone editing, timers.
- **MQTT** published alongside so Home Assistant can also control it and run
  automations ("start when I leave home", "pause if the doorbell rings").

Both surfaces are first-class. The user runs Home Assistant and also wants to be
able to just open a browser.

[Valetudo](https://valetudo.cloud/) is the prior art that does exactly this for
other Xiaomi/Dreame/Roborock vacuums. The question this brief addresses is
**which implementation path to take for the b108gl**, given that:

- The stock Valetudo prebuilt binary runs out of memory on this hardware.
- The b108gl is a brand-new (2026) model with no existing Valetudo adapter.
- The MIOT spec for this device is publicly documented (see §5).

## 2. Target hardware (what the code has to fit inside)

| Resource         | Value                                                       |
|------------------|-------------------------------------------------------------|
| SoC              | Amicro AM8868, ARMv7 (armhf, VFPv3, NEON), 3 cores          |
| Total RAM        | 122 MB                                                      |
| Free RAM at idle | ~74 MB after kernel + stock daemons                         |
| Root fs          | Read-only squashfs, 20.8 MB                                 |
| `/data` (ubifs)  | 52 MB total, ~49 MB free                                    |
| `/mnt` (ubifs)   | 89.5 MB total, ~88 MB free after we truncated old logs      |
| Kernel glibc     | 2.23 (so Node >= 18 is unusable; max is Node 14)            |
| Kernel libstdc++ | up to GLIBCXX_3.4.22                                        |
| SSH              | dropbear (rooted, persistent host key, passwordless `root`) |
| Cross-compiler   | zig 0.17.1 on the host WSL (targets `arm-linux-gnueabihf.2.23`) |

Memory is the dominant constraint. The upstream `valetudo-armv7-lowmem` binary
OOMs during the Mock adapter boot — pkg-bundled Node alone takes ~45 MB RSS,
leaving almost nothing for the app.

## 3. Current state of work on the device (what's already there)

The user has already stood up most of the surrounding infrastructure. This
briefing is purely about the **compute core**, not the OS integration.

What's installed and **survives reboot**:

- Persistent SSH host key in `/data/etc/dropbear/`.
- Persistent root-shell flag `/data/etc/sysconfig/sysmode` (keeps SSH up).
- Boot hook at `/mnt/ulog_debug/ulogdebug.conf` — sourced by `S99ulog` with
  root privileges. Failsafe (never blocks boot).
- Overlay hosts file `/data/etc/hosts` — bind-mounted over `/etc/hosts` at
  boot. Redirects known cloud hostnames + blocks OTA domains.
- A shell **Dummycloud** at `/data/valetudo/dummycloud.sh` using `openssl
  s_server` on ports 443 and 8053. Logs to `/mnt/milog/dummycloud.log`.
- An **`LD_PRELOAD` shim** at `/data/valetudo/connect_redirect.so` — 3.3 KB,
  armhf, built with zig, glibc-2.23 targeted. Overrides `connect()` to
  redirect any TCP:443 attempt bound for public IPs to 127.0.0.1:443.
- A wrapper at `/data/valetudo/miiot_client_wrapped.sh` that applies the
  `LD_PRELOAD` to the Xiaomi IoT client before launching it.
- Boot hook bind-mounts the wrapper over `/usr/bin/miiot_client.sh` so the
  wrapping is applied every boot.

**Verified end-to-end after a cold reboot:**
- SSH comes back with the same host key (no `known_hosts` churn).
- `/etc/hosts` overlay active.
- Dummycloud listening on :443 and :8053.
- The Xiaomi IoT client process starts under the wrapper and `LD_PRELOAD` is
  set in its environment.
- The client immediately tries to reach ~8 public cloud IPs on :443. Every
  attempt is redirected by the shim to 127.0.0.1:443 and hits the Dummycloud.
- Current log excerpt:
  ```
  REDIRECT fd=11 8.222.136.97:443 -> 127.0.0.1:443
  REDIRECT fd=12 47.84.135.213:443 -> 127.0.0.1:443
  REDIRECT fd=12 47.245.92.151:443 -> 127.0.0.1:443
  REDIRECT fd=12 8.219.12.128:443 -> 127.0.0.1:443
  ```

**What's NOT done yet — the open blocker:** the TLS handshake fails with "no
shared cipher". The IoT client requests PSK-based cipher suites (`PSK-*`,
`RSA-PSK-*`), and the Dummycloud is offering RSA/ECDHE certificate-based
suites. The device's PSK material is derived from `/etc/sysconfig/miiot/device.token`
(base64 of a `Salted__`-prefixed blob). Resolving this is one of the first
things the chosen compute core needs to handle.

## 4. The two paths to pick between

### Path A — Rust port, scoped tight

A new program written from scratch, keeping only the capabilities the b108gl
actually has. Hand-written against the public MIOT spec (§5).

Rough shape:

```
b108gl-local/
├── src/
│   ├── main.rs         — tokio runtime, config, signal handling
│   ├── tls.rs          — rustls or openssl crate with PSK support
│   ├── miot.rs         — SIID/PIID/AIID dispatch per the spec
│   ├── state.rs        — in-memory device state cache
│   ├── mqtt.rs         — rumqttc + HA auto-discovery payloads
│   ├── http.rs         — axum REST + SSE + static-file handler
│   ├── map.rs          — on-wire map frame parser + render
│   └── ui/             — bundled static SPA (any framework, embedded)
└── Cargo.toml
```

Build toolchain: `cargo zigbuild --target arm-unknown-linux-gnueabihf.2.23`
(zig 0.17.1 is already set up on the user's WSL, same one that built the
`connect_redirect.so` shim).

Expected binary size: **2-5 MB stripped**.
Expected RSS at idle: **~5-10 MB**.

LOC estimate: 3000-5000 lines of Rust across the whole thing, including a
minimal SPA frontend. Maybe half of that for the first demo (TLS + MIOT +
HTTP control, no map yet).

**Pros**
- 10× headroom on RAM. Robot stays responsive.
- Single static binary — no runtime, no `node_modules`.
- PSK TLS is first-class in `rustls` (`rustls::server::danger::DangerousServerConfig`
  or the `openssl` crate's PSK callback — both work).
- Fast iteration on the actual b108gl schema; no translation layer through
  Valetudo's generic capability abstractions.
- Compile-time guarantees on the protocol parser.

**Cons**
- Reimplementing even a slice of Valetudo's UI is real work. The current
  Valetudo frontend is a ~2 MB React SPA with map rendering, zone editor,
  timer scheduler, consumables view, segment editor, dust bin heuristics,
  firmware updater, voice-pack installer, OOBE wizard. A full port is weeks.
- Loses the ecosystem: no auto-updates against upstream Valetudo, no Home
  Assistant blueprint library that's keyed to Valetudo's topic schema.
- The map format on this device is non-trivial. The on-wire frame layout is
  documented in `rea-workspace/SIID_PIID_MAP.md` and a per-frame record
  layout notes file exists; still ~500 LOC to parse + render.
- Any future robot model wouldn't benefit — the code would be b108gl-only.

**Milestones if this path is picked**
1. Scaffold Cargo project, static binary builds cleanly with
   `cargo zigbuild`, boots on robot, logs start.
2. TLS listener accepts PSK handshake from the real IoT client. Validate
   by watching logs on both sides.
3. MIOT JSON dispatcher — parse an incoming request, look up the SIID/PIID
   in the spec table, forward or synthesize a response.
4. State cache + status reporting over HTTP. Minimal UI: status + 4 buttons.
5. MQTT publisher with Home Assistant MQTT discovery autoconfig.
6. Map frame parser + canvas-based map view.
7. Zone editor, timers, consumables, persistent map store.
8. Polish, error paths, config schema, update channel.

Realistic cadence: 1-2 months of focused work for feature parity with
Valetudo's b108gl needs. First usable demo (buttons + status + MQTT) in
1-2 sessions.

### Path B — slim Node build of Valetudo

Take the upstream Valetudo codebase, strip everything that isn't needed for
b108gl, build against Node 14 (the newest line that matches glibc 2.23) with
aggressive memory flags, and ship.

```
Valetudo/
├── backend/lib/robots/
│   └── dreame/
│       └── XiaomiB108glValetudoRobot.js   (already drafted — rea-workspace/Valetudo/...)
├── ... everything else trimmed ...
└── package.json (deps pinned to Node-14-compatible versions)
```

Steps:
1. Fork Valetudo, remove all non-Dreame robot families (keep DreameValetudoRobot
   base class and its capabilities; drop Roborock, Viomi, 3irobotix, Midea, Mock).
2. Pin to Node 14. Downgrade any top-level deps that require newer Node.
3. Build a custom `pkg` config targeting `node14-linux-armv7`.
4. Set `--max-old-space-size=48` and other V8 tuning flags.
5. Validate on-device.

**Pros**
- Keeps 95% of Valetudo's UI and functionality for free.
- Retains the Valetudo MQTT topic schema — Home Assistant blueprints work.
- Auto-updater, timer scheduler, zone editor, dust bin, voice pack UI — all
  come along.
- The b108gl adapter we drafted (`XiaomiB108glValetudoRobot.js`, SIID/PIID/AIID
  from the spec) plugs in directly.
- If a second Xiaomi vacuum is ever rooted, it's a 1-file adapter addition.

**Cons**
- Node 14 is EOL (April 2023). Security updates don't come. On-device-only is
  fine but we lose a safety net.
- V8 heap + Node libuv worker pool is the dominant RAM cost. Even trimmed, it's
  ~35-45 MB RSS floor. On a device with ~74 MB free, that's uncomfortable — one
  memory spike away from OOM.
- `pkg`'s bootstrap on armhf is slow (we saw ~45 seconds just to get past the
  logger init on the UPX variant; non-UPX is better but still noticeable).
- Still have to solve the PSK-TLS piece separately — upstream Valetudo's
  Dummycloud is written for Dreame/Roborock PSK flows, which may or may not
  match Xiaomi's. May need its own adapter extension.
- Dependency chain is big (~1500 npm packages); any one becoming Node-14-
  incompatible blocks a rebuild.

**Milestones if this path is picked**
1. Fork + strip, keep Dreame + Mock + common. Verify tests pass.
2. Pin Node 14, resolve dep incompatibilities.
3. `pkg` build for `node14-linux-armv7`. Verify startup on-device.
4. Plug in the b108gl adapter and MIOT services table.
5. Verify PSK TLS in Valetudo's Dummycloud; patch if needed.
6. End-to-end smoke test: boot → UI serves → MQTT publishes → HA receives.

Realistic cadence: 1-2 weeks, most of it fighting Node 14 dep pinning.

## 5. Reference material already gathered

Everything below is in the user's workspace at
`C:\Users\mateu\Downloads\PROGRAMACAO\Projetos\Aspirador\rea-workspace\`:

- **`SIID_PIID_MAP.md`** — the authoritative MIOT schema for xiaomi.vacuum.b108gl.
  Pulled from the public spec page at
  <https://home.miot-spec.com/en/spec/xiaomi.vacuum.b108gl>. Covers 11 services:
  vacuum (SIID 2), battery (3), alarm (4), physical-controls-locked (5),
  vacuum-extend (6, where DND lives), vacuum-map (7, with map-notify event),
  brush-cleaner main/side/mop (8, 9, 11), filter (10), language (14). Every
  PIID has type + access flags + value enum. Every AIID has in/out param
  references. The compute core should treat this file as the source of truth
  and generate its dispatcher from it.

- **`Valetudo/backend/lib/robots/dreame/XiaomiB108glValetudoRobot.js`** — a
  drafted Valetudo adapter populated from the same spec, wiring 9 capabilities
  (BasicControl, FanSpeed, WaterUsage, Locate, SpeakerVolume, ConsumableMonitoring,
  ZoneCleaning, MapSegmentation, CurrentStatistics). Node 14 syntax-checked.
  Directly usable in path B; translatable to Rust structs for path A.

- **`shim/connect_redirect.c`** + **`shim/connect_redirect.so`** — the working
  LD_PRELOAD shim and its source. Useful as reference for how the on-device
  cross-compile targeting works (zig invocation in the comments).

- **`dummycloud/`** — the shell-based dummycloud, its openssl cert, and the
  `ulogdebug.conf` boot hook. Either path inherits this install footprint;
  the new compute core just replaces `dummycloud.sh`.

- **`installer/push_to_robot.sh`** and **`installer/install_on_robot.sh`** —
  the host-side and on-device install scripts. Key-based SSH push via
  tar-pipe (dropbear has no scp). Either path uses the same deploy flow.

- **Memory files** at `C:\Users\mateu\.claude\projects\...\memory\`:
  - `s20plus-robot-state.md` — current on-robot layout, what's installed,
    verified safeguards. **Read this first.**
  - `s20plus-local-control.md` — the three paths originally scoped
    (pre-this-brief).
  - `s20plus-root-mechanism.md` — the `sysmode` / `dconsole` flag chain
    that keeps SSH open.

## 6. Decision criteria the next session should apply

Rank these in whatever order makes sense; they're not all equal:

1. **Will the chosen path fit in 74 MB RAM headroom with margin for load spikes?**
   Node 14 + trimmed Valetudo is borderline. Rust is comfortable.

2. **How long until the user has a working UI + MQTT?**
   Slim Node: 1-2 weeks to first demo. Rust: 1-2 sessions for buttons + status,
   but weeks for the full map + zone editor UI parity.

3. **How much ongoing maintenance?**
   Node 14 is EOL — security drift accumulates. Rust is self-contained; fewer
   external moving parts, but 100% of the maintenance is on us.

4. **Does the user value Home Assistant integration polish?**
   If yes, Valetudo's existing MQTT schema matches HA's Valetudo blueprints
   out of the box. A Rust port would either match that schema (easy, do that)
   or invent a new one (don't).

5. **How much does the map view matter day-one?**
   If the user wants to see the robot's live position and the floor plan on
   open: slim Node gives this for free. Rust port would need a few extra
   sessions.

6. **Is this a one-off (just this robot) or a platform (more models later)?**
   One-off → Rust is fine. Platform → slim Valetudo keeps the ecosystem.

My bet, if I had to pick blind: **slim Node first for parity, then plan a
Rust rewrite if memory pressure or Node-14 EOL becomes painful**. But the
user's priorities should drive the call, not a default preference.

## 7. Open questions the next session should answer first

- Can we complete the PSK handshake against the real device? We have the
  encrypted `device.token`; we need to figure out the derivation path. If
  this turns into weeks of protocol work, both paths are blocked on the
  same thing and the Rust-vs-Node question is secondary.
- Does `valetudo-armv7-lowmem` stabilize if we aggressively lower V8 heap
  (`--max-old-space-size=32`, `--max-semi-space-size=4`), kill unused robot
  families, and kill non-essential stock services on the robot before
  launch? That's maybe a day of experimentation and would de-risk path B.
- Are there any Node 14 armv7l builds that bundle smaller than the stock
  22 MB tarball? If we can get Node binary to ~8 MB + Valetudo code to ~15
  MB, path B becomes much more attractive.

The next session should pick one path, commit to a milestone, and ship the
first demo.
