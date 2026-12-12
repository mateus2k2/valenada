# Valenada — cloud-free Xiaomi Robot Vacuum S20+

Root, reverse-engineer, and **locally control** the Xiaomi Robot Vacuum S20+
(`xiaomi.vacuum.b108gl`) with **no Xiaomi cloud** — a from-scratch Rust
reimplementation of Valetudo that runs on the robot, serves a web UI, speaks
MQTT/Home Assistant, and renders the vacuum's own app-quality map, all on your LAN.

> ⚠️ **Hardware hacking, at your own risk.** Rooting needs physical access to the
> SPI-NAND flash chip. You can brick the robot and your warranty is gone. Always
> keep a full stock dump. Confirmed on one retail unit (SoC Amicro AM890,
> `fwversion 0208`) — other board/firmware revisions may differ.

**📖 All documentation lives in the
[Wiki](https://github.com/mateus2k2/valenada/wiki).**

---

## What works

- ✅ **Root** — persistent SSH + ADB over the LAN, survives reboots *and* OTAs,
  fully reversible. No rootfs modification, no re-signing, no bootloader bypass.
  → [Rooting the S20+](https://github.com/mateus2k2/valenada/wiki/Rooting-the-S20-Plus)
- ✅ **Fully local control, no cloud** — the daemon impersonates the robot's own
  MIOT control interface (loopback `:54322`) and the Xiaomi cloud endpoints, so
  start/stop/return/clean-room/zones/go-to all work offline.
  → [MIOT and Local Control](https://github.com/mateus2k2/valenada/wiki/MIOT-and-Local-Control)
- ✅ **Home Assistant** — bridges to your MQTT broker; HA sees a vacuum entity
  with live battery/state and controls.
- ✅ **App-quality map, rendered locally** — the processed map the robot would
  upload to the cloud is intercepted, decrypted and rendered (rooms, furniture,
  dock, live pose). Room editor, zones, go-to, timers, multi-map.
  → [Map Format](https://github.com/mateus2k2/valenada/wiki/Map-Format)
- ✅ **Live camera** — MJPEG stream via a custom `r8frame` kernel module that
  hooks the capture driver's frame-done callback and delivers frames directly.
  → [Camera](https://github.com/mateus2k2/valenada/wiki/Camera)
- ❌ **Cloud control is a dead end** on this model: the cloud link is mutual TLS
  whose server cert is verified against the MJAC hardware security chip, so
  pinning can't be beaten. Local control sidesteps it entirely.

---

## Repository layout

```
.
├── README.md
├── src/            ← the Valenada daemon (Rust, runs ON the robot)
│   └── crates/
│       ├── backend/     ← MIOT transport, robot/capabilities, web server, MQTT, map
│       ├── frontend/    ← the web UI (Leptos/WASM)
│       └── types/       ← shared Valetudo-compatible types
├── cli/            ← host-side rooting + image tooling (produces a rooted NAND
│   │                 image you reflash), organised per robot model
│   ├── bin/             ← the `valenada` dispatcher (`valenada <model> <cmd>`)
│   ├── robots/<model>/  ← model-specific root/image builder (e.g. b108gl)
│   └── tools/           ← shared flashing, recon (UART), token-extraction utilities
└── install/        ← on-robot installer, per model
    ├── install.sh       ← `install.sh <model> <build-dir> <robot-ip>`
    ├── common/          ← shared adb/ssh deploy helpers
    └── robots/<model>/  ← deploy steps + system files (launcher, boot hook, config)
```

The structure is **per robot model** throughout: adding a second vacuum means a
new `cli/robots/<model>/` and `install/robots/<model>/`, leaving `b108gl`
untouched. Reverse-engineering artifacts, the `r8frame` kernel-module source and
the `vkeep` camera streamer are kept **outside this repo** (build tooling, not the
daemon); their build steps are documented in the
[Camera](https://github.com/mateus2k2/valenada/wiki/Camera) and
[Reverse Engineering](https://github.com/mateus2k2/valenada/wiki/Reverse-Engineering)
wiki pages.

> **Not in git** (gitignored): build outputs (`src/target`), kernel-module
> byproducts, pulled vendor firmware binaries, the Xiaomi APK, and anything
> holding this unit's device token / keys / IP. All per-device secrets are read
> from the robot at runtime — none are committed.

---

## Quick start

1. **Root the robot** — dump the NAND, patch it with the CLI, reflash:
   `valenada b108gl build <stock_dump.bin> <rooted_dump.bin>`. See
   [Rooting the S20+](https://github.com/mateus2k2/valenada/wiki/Rooting-the-S20-Plus)
   and [`cli/`](cli). You end up with `adb`/`ssh root@<robot-ip>`.
2. **Build the daemon** — Rust cross-compiled to ARMv7 (glibc 2.23) + the WASM
   frontend. See
   [Architecture](https://github.com/mateus2k2/valenada/wiki/Architecture).
3. **Install it** — `install/install.sh b108gl <build-dir> <robot-ip>` deploys
   the binary, camera module, boot hook and config. See [`install/`](install)
   and [Installer](https://github.com/mateus2k2/valenada/wiki/Installer).
4. Open `http://<robot-ip>:8080/`, point the config at your MQTT broker, add the
   MQTT vacuum to Home Assistant.

---

## Hardware

- **SoC:** Amicro AM890 (ARMv7, Linux 4.19, BusyBox/Buildroot), ~122 MB RAM.
- **Flash:** GigaDevice **GD5F2GM7UE** SPI-NAND, WSON-8, 3.3 V, 256 MiB.
- **SLAM:** line-laser Cartographer variant (`demo_rplidar`).
- **Programmer:** CH341A (slow) or CH347 (fast, 3.3 V-native) + SNANDer + Zadig.

## Legal & safety

Personal interoperability / right-to-repair research on my own device. No Xiaomi
code is redistributed here; vendor firmware binaries and the Xiaomi app are
gitignored. Don't rebuild/re-sign the rootfs squashfs (bootloader rejects it →
brick). Keep your stock dump. MIT license for this repo's original code.
