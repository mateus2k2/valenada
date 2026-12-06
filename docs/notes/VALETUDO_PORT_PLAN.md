# Valetudo port plan for `xiaomi.vacuum.b108gl` (S20+)

_Written for: anyone picking this up. Builds on [VALETUDO_MQTT_ANALYSIS.md](VALETUDO_MQTT_ANALYSIS.md) — read that first for the robot baseline._

## Tooling set up in this project

| Tool | Location | Purpose |
|---|---|---|
| **Robot binaries (fw 0208)** | `rea-workspace/binaries_0208/usr/bin/` | Reverse-engineering targets pulled live from the robot |
| **Valetudo clone** | `rea-workspace/Valetudo/` | Reference adapters, Dummycloud code, capabilities |
| **REA** | `rea/` (v7.0.0, MCP) | Reverse-engineering MCP server (Ghidra/Hopper/IDA bridge) |
| **Project `.mcp.json`** | `.mcp.json` at project root | Claude Code auto-loads REA MCP for this folder |
| **Ghidra** | `rea-workspace/ghidra/` | Native decompiler backing REA |

## The Valetudo architecture (summary of what we need to match)

```
                       ┌─────────────────────────┐
                       │  Valetudo (Node.js)     │
                       │                         │
                       │  ┌───────────────────┐  │
                       │  │ Dummycloud :8053  │◄─┼── robot's miio_client sends here
                       │  │ (UDP, spoofed)    │  │  (believes it's talking to cloud)
                       │  └───────────────────┘  │
                       │  ┌───────────────────┐  │
                       │  │ FDS mock :8079    │  │   (map upload target)
                       │  └───────────────────┘  │
                       │  ┌───────────────────┐  │
                       │  │ Web UI :80        │  │   (user-facing)
                       │  └───────────────────┘  │
                       │                         │
                       │  Model-specific adapter │
                       │  (RoborockGen4, Dreame…)│
                       └─────────────────────────┘
```

**Key point: Valetudo does NOT replace `miio_client`.** It just MITMs the cloud channel by spoofing Xiaomi's cloud at `127.0.0.1:8053`. The redirect is done via `/etc/hosts` pinning `ott.io.mi.com → 127.0.0.1`.

So the port has three deliverables:
1. **Node.js armhf running in `/data/`** on the robot (not on the signed rootfs).
2. **A `XiaomiVacuumB108glValetudoRobot.js` adapter** that knows our robot's miio method set.
3. **DNS/hosts redirect of Xiaomi cloud to localhost** (`/data/etc/hosts` bind-mounted over `/etc/hosts`).

## What we DON'T know yet and need to find out (RE targets)

| Unknown | Where to look | Tool |
|---|---|---|
| Does `miio_client` use classic miio (`get_prop`, `app_start`) or MIOT (`siid/piid/aiid`)? | strings + decompile `miio_client` | Ghidra / REA |
| Exact vacuum-specific methods (`app_start` args? `app_segment_clean`? `app_goto_target`?) | strings in `miio_client` + `wifi_app_server` | Ghidra / REA |
| How `wifi_app_server` receives commands from `miio_client` | IPC inspection: Unix socket? shared mem? | strace + Ghidra |
| Map file format (SLAM map lives in `/data/mi_robot/` — what encoding?) | `demo_rplidar` and its output files | binary analysis |
| How to spoof TLS for the cloud link | miio_client cert pinning — strings for `.pem`/`.crt` | Ghidra |
| What hostnames does `miio_client` resolve on boot? | strings inside miio_client + /etc | Ghidra + ssh |

## Where our robot likely sits in Valetudo's taxonomy

Looking at the adapter inventory and our firmware strings:

- **Not MIOT**: our miio_client exposes `miIO.config_router`, `miIO.config_tz`, `get_prop` — the classic miio surface. **MIOT would have `get_properties`/`set_properties`/`action` calls**. We don't see those.
- **Classic miio = Roborock-style**. The closest reference adapters are `backend/lib/robots/roborock/RoborockV1ValetudoRobot.js` (the original Roborock Gen1) and `RoborockGen4ValetudoRobot.js`.
- Our model string `xiaomi.vacuum.b108gl` does NOT appear in Valetudo at all. It's unlisted silicon (**Amicro AM8868** SoC — not Allwinner, not MediaTek, not NXP) with an **RPLidar** SLAM sensor (the `rp*` naming everywhere).
- Our adapter is probably **90% derivative of `RoborockV1ValetudoRobot.js`** plus a model-specific `app_start` / `app_charge` / `app_zoned_clean` / `app_segment_clean` method map pulled from `miio_client` strings.

## Step-by-step port plan

### Phase 1 — Reverse-engineer the method surface (2–4 days with REA)

1. Open `rea-workspace/binaries_0208/usr/bin/miio_client` in Ghidra (via REA).
2. Enumerate all string literals matching `app_*`, `get_prop`, `set_*` (likely entry points to vacuum commands).
3. Trace the method dispatcher — find where incoming miio JSON `{"method": "..."}` is routed. This gives us the full method table.
4. For each method: find its implementation, read what fields it expects in `params`, what it returns.
5. Also enumerate `wifi_app_server` strings — some commands are handled there (not in `miio_client`).
6. Produce `MIIO_METHOD_MAP.md` listing every method, args, and return type.

### Phase 2 — Reverse-engineer the map format (2–3 days)

1. From the robot, grab a cleaning-session map file from `/data/mi_robot/` or `/mnt/milog/` once a cleaning job has finished.
2. Open `demo_rplidar` in Ghidra. Find `fwrite`/`write` calls that write map pixel data.
3. Determine encoding: raw pixel bitmap? gzip'd? custom tiled? Look at existing `RoborockMapParser.js` and `DreameMapParser.js` for shape matches.
4. Prototype a `B108glMapParser.js` module.

### Phase 3 — Build the Valetudo adapter (1 week)

1. Copy `backend/lib/robots/roborock/RoborockV1ValetudoRobot.js` as `XiaomiB108glValetudoRobot.js`. Rename class.
2. Add `IMPLEMENTATION_AUTO_DETECTION_HANDLER` returning `deviceConf.model === "xiaomi.vacuum.b108gl"`.
3. Register the minimum set of capabilities first:
   - `BasicControlCapability` (start / pause / stop / home)
   - `FanSpeedControlCapability`
   - `BatteryCapability`
   - `StatusStateAttribute`
   - `CurrentStatisticsCapability`
4. Wire each capability's miio method names to what we found in Phase 1. Example skeleton:
   ```js
   this.registerCapability(new BasicControlCapability({
       robot: this,
       methods: {
           start: "app_start",
           pause: "app_pause",
           stop: "app_stop",
           home: "app_charge",
       }
   }));
   ```
5. Register `B108glMapParser` as this robot's map parser.
6. Boot Valetudo on a laptop (NOT the robot yet), point it at the robot IP, test one capability at a time against real hardware.

### Phase 4 — Get Node.js on-device (1–2 days)

1. Download a static Node.js armhf build (e.g. `node-v20.x-linux-armv7l.tar.xz` from nodejs.org, or build with buildroot).
2. Verify size vs `/data` free space (49 MB available; Node binary is ~45 MB stripped — tight but fits).
3. Install to `/data/node/bin/node`.
4. Install Valetudo bundle (built npm tarball) to `/data/valetudo/`.
5. Write a daemon.d entry at `/data/etc/daemon.d/R80valetudo` (hooked via S03env customization).

### Phase 5 — Cloud redirect (30 min)

1. Create `/data/etc/hosts`:
   ```
   127.0.0.1 ott.io.mi.com ot.io.mi.com api.io.mi.com
   127.0.0.1 de.api.io.mi.com sg.api.io.mi.com ru.api.io.mi.com
   127.0.0.1 i.api.io.mi.com resolver.msa.api.io.mi.com
   ```
2. Add to S03env-hooked script (or a startup script we add in `/data/`):
   ```sh
   mount --bind /data/etc/hosts /etc/hosts
   ```
3. Confirm `getent hosts ott.io.mi.com` resolves to 127.0.0.1 after reboot.

### Phase 6 — Iterate and validate (open-ended)

Everything beyond start/stop is incremental. Test each capability; if the robot ignores a command, go back to Ghidra and find the right method name/arg shape. Fan speed presets, cleaning zones, go-to-target, segment cleaning, consumables monitor — each is a known pattern from other adapters, just needs model-specific method wiring.

---

## Known constraints and workarounds

| Constraint | Workaround |
|---|---|
| Rootfs is signed squashfs — can't modify `/usr/bin/miio_client` | Dummycloud approach: just intercept the cloud link, don't replace the binary |
| Rootfs at 20.8 MB is 100% full | Everything goes in `/data` (49 MB free) or `/mnt` (73 MB) |
| No Node.js on-device | Install static armhf Node in `/data/node/` |
| `demo_rplidar` is OOM-protected and kernel-managed | Don't replace; Valetudo reads its output, doesn't control it |
| TLS cert pinning in miio_client (if present) might reject our localhost cert | Fallback: block TCP 443 outbound to Xiaomi domains at router; let the miio UDP on 54321 handle local control |
| 122 MB RAM, ~77 MB available, Valetudo wants ~50 MB | Fits, but no headroom for any other on-device services |
| Dropbear regenerates host keys each boot | Already-documented workaround in [VALETUDO_MQTT_ANALYSIS.md](VALETUDO_MQTT_ANALYSIS.md) |

---

## Immediate next actions (today, in parallel)

1. **Ghidra download** → in progress (543 MB, running in background). Unzip to `rea-workspace/ghidra/` once done.
2. **Restart Claude Code in this project folder** so it picks up `.mcp.json` and loads REA.
3. **Ask Claude (in a fresh session)**: _"Open `rea-workspace/binaries_0208/usr/bin/miio_client` in Ghidra via REA and list every string that starts with `app_` or looks like a miio method name. Also enumerate the method dispatcher."_
4. In parallel on the robot: grab a sample cleaning-session data dump:
   ```sh
   ssh robot 'tar -c /data/mi_robot /mnt/milog/hoslam* 2>/dev/null' > rea-workspace/robot_data_dump.tar
   ```
   Then parse offline to find map-like binary files.

---

## Risk assessment

| Risk | Probability | Impact | Mitigation |
|---|---|---|---|
| miio_client has TLS cert pinning | Medium | Blocks dummycloud redirect | Fall back to pure UDP miio protocol — doesn't need cert spoofing |
| Model-specific method set is radically different from Roborock/Dreame | Low | Longer RE phase | We already have shell on the robot; try methods interactively to cut RE time |
| Node.js 45 MB blows the `/data` budget | Medium | Can't install | Use `node-chakracore` or write a minimal custom miio proxy in Lua/C |
| OTA pushes new firmware that breaks everything | Low (we can block cloud) | Have to redo work | Block OTA via hosts redirect |
| Mi Home app stops working | Medium (expected with cloud redirect) | Lose Mi Home control | Keep a "switch-back" script in `/data` to disable the hosts redirect |

Full LAN control via `python-miio` (from Path 1 in the companion doc) will continue working regardless of Valetudo progress, so you always have a working-robot fallback.
