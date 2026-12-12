# Valenada — cloud-free robot vacuums

Root, reverse-engineer, and **locally control** robot vacuums with **no vendor
cloud** — a from-scratch Rust reimplementation of Valetudo that runs on the robot,
serves a web UI, speaks MQTT/Home Assistant, and renders the vacuum's own
app-quality map, all on your LAN.

Valenada is built **per robot model**: a shared daemon and web UI, with each
supported vacuum plugging in its own transport, capabilities, map format and
root/install recipe. The first supported model is the **Xiaomi Robot Vacuum
S20+** (`xiaomi.vacuum.b108gl`); the structure is designed so more models can be
added without disturbing the ones already working.

> ⚠️ **Hardware hacking, at your own risk.** Rooting typically needs physical
> access to the robot's flash chip. You can brick the robot and void your
> warranty. Always keep a full stock dump. Everything here is confirmed only on
> the specific units listed under [Supported robots](#supported-robots) — other
> board/firmware revisions may differ.

**📖 All documentation lives in the
[Wiki](https://github.com/mateus2k2/valenada/wiki).**

---

## What it does

These are the capabilities the platform provides; how far each one is implemented
depends on the model (see [Supported robots](#supported-robots)).

- ✅ **Root** — persistent SSH + ADB over the LAN that survives reboots *and*
  OTAs, and is fully reversible, without modifying or re-signing the rootfs.
  (Exact mechanism is model-specific.)
  → [Rooting](https://github.com/mateus2k2/valenada/wiki/Rooting-the-S20-Plus)
- ✅ **Fully local control, no cloud** — the daemon impersonates the robot's own
  control interface and the vendor cloud endpoints, so
  start/stop/return/clean-room/zones/go-to all work offline.
  → [Local Control](https://github.com/mateus2k2/valenada/wiki/MIOT-and-Local-Control)
- ✅ **Home Assistant** — bridges to your MQTT broker; HA sees a vacuum entity
  with live battery/state and controls.
- ✅ **App-quality map, rendered locally** — the processed map the robot would
  upload to the cloud is intercepted, decrypted and rendered (rooms, furniture,
  dock, live pose). Room editor, zones, go-to, timers, multi-map.
  → [Map Format](https://github.com/mateus2k2/valenada/wiki/Map-Format)
- ✅ **Live camera** (where the hardware has one) — MJPEG stream via a custom
  kernel module that hooks the capture driver's frame-done callback.
  → [Camera](https://github.com/mateus2k2/valenada/wiki/Camera)

---

## Repository layout

```
.
├── README.md
├── src/            ← the Valenada daemon (Rust, runs ON the robot)
│   └── crates/
│       ├── backend/     ← transport, per-robot capabilities, web server, MQTT, map
│       ├── frontend/    ← the web UI (Leptos/WASM)
│       └── types/       ← shared Valetudo-compatible types
├── cli/            ← host-side rooting + image tooling, organised per robot model
│   ├── bin/             ← the `valenada` dispatcher (`valenada <model> <cmd>`)
│   ├── robots/<model>/  ← model-specific root/image builder (e.g. b108gl)
│   └── tools/           ← shared flashing, recon (UART), token-extraction utilities
└── install/        ← on-robot installer, per model
    ├── install.sh       ← `install.sh <model> <build-dir> <robot-ip>`
    ├── common/          ← shared adb/ssh deploy helpers
    └── robots/<model>/  ← deploy steps + system files (launcher, boot hook, config)
```

The structure is **per robot model** throughout. Adding a vacuum means dropping in:

- a capabilities implementation in `src/crates/backend/` (its transport, map
  decode, and the features it supports),
- a `cli/robots/<model>/` root/image builder,
- an `install/robots/<model>/` deploy recipe,

all without touching the models already supported. Reverse-engineering artifacts
and model-specific build tooling (kernel modules, streamers) are kept **outside
this repo**; their build steps are documented in the
[Reverse Engineering](https://github.com/mateus2k2/valenada/wiki/Reverse-Engineering)
and [Camera](https://github.com/mateus2k2/valenada/wiki/Camera) wiki pages.

> **Not in git** (gitignored): build outputs (`src/target`), kernel-module
> byproducts, pulled vendor firmware binaries, vendor apps, and anything holding
> a specific unit's device token / keys / IP. All per-device secrets are read
> from the robot at runtime — none are committed.

---

## Quick start

Steps are the same shape for every model; substitute the model id (`b108gl` for
the S20+) and follow that model's wiki page for the specifics.

1. **Root the robot** — dump the flash, patch it with the CLI, reflash, e.g.
   `valenada b108gl build <stock_dump.bin> <rooted_dump.bin>`. See the
   [Rooting](https://github.com/mateus2k2/valenada/wiki/Rooting-the-S20-Plus)
   page and [`cli/`](cli). You end up with `adb`/`ssh root@<robot-ip>`.
2. **Build the daemon** — Rust cross-compiled for the robot + the WASM frontend.
   See [Architecture](https://github.com/mateus2k2/valenada/wiki/Architecture).
3. **Install it** — `install/install.sh <model> <build-dir> <robot-ip>` deploys
   the binary, any kernel module, boot hook and config. See [`install/`](install)
   and [Installer](https://github.com/mateus2k2/valenada/wiki/Installer).
4. Open `http://<robot-ip>:8080/`, point the config at your MQTT broker, add the
   MQTT vacuum to Home Assistant.

---

## Supported robots

| Model | ID | Status | Notes |
|-------|----|--------|-------|
| Xiaomi Robot Vacuum S20+ | `xiaomi.vacuum.b108gl` | ✅ working | Root, local control, map, camera, HA. See below. |

Want another model? The per-model layout above is the extension point — open an
issue describing the robot (SoC, flash chip, firmware) to start.

### Xiaomi S20+ (`b108gl`) hardware

- **SoC:** Amicro AM890 (ARMv7, Linux 4.19, BusyBox/Buildroot), ~122 MB RAM.
- **Flash:** GigaDevice **GD5F2GM7UE** SPI-NAND, WSON-8, 3.3 V, 256 MiB.
- **SLAM:** line-laser Cartographer variant (`demo_rplidar`).
- **Programmer:** CH341A (slow) or CH347 (fast, 3.3 V-native) + SNANDer + Zadig.
- **Cloud control is a dead end** on this model: the cloud link is mutual TLS
  whose server cert is verified against the MJAC hardware security chip, so
  pinning can't be beaten. Local control sidesteps it entirely.

## Legal & safety

Personal interoperability / right-to-repair research on my own devices. No vendor
code is redistributed here; vendor firmware binaries and apps are gitignored.
Don't rebuild/re-sign a signed rootfs (the bootloader will reject it → brick).
Keep your stock dump. MIT license for this repo's original code.
