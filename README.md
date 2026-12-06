# Cloud-free Xiaomi Robot Vacuum S20+ (`xiaomi.vacuum.b108gl`)

Root, reverse-engineer, and **locally control** the Xiaomi Robot Vacuum S20+ with
**no Xiaomi cloud** — a from-scratch Rust daemon on the robot that serves a web UI,
speaks MQTT/Home Assistant, and renders the vacuum's own app-quality map, all on
your LAN.

> ⚠️ **Hardware hacking, at your own risk.** Rooting needs physical access to the
> SPI-NAND flash chip. You can brick the robot and your warranty is gone. Always
> keep a full stock dump. Confirmed on one retail unit (SoC Amicro AM890,
> `fwversion 0208`) — other board/firmware revisions may differ.

---

## What works

- ✅ **Root** — persistent SSH + ADB over the LAN, survives reboots *and* OTAs, fully
  reversible. No rootfs modification, no re-signing, no bootloader bypass.
  → [docs/root-process.md](docs/root-process.md)
- ✅ **Fully local control, no cloud** — the robot's own control app speaks plaintext
  MIOT JSON-RPC on loopback `:54322`. A small Rust daemon impersonates that interface
  (and the Xiaomi cloud/miio endpoints), so start/stop/return/clean-room/etc. all work
  offline. → [docs/cloud-free-setup.md](docs/cloud-free-setup.md)
- ✅ **Home Assistant integration** — the daemon bridges to your MQTT broker; HA sees a
  vacuum entity with live battery/state and controls.
- ✅ **App-quality map, rendered locally** — the processed map the robot would upload to
  the cloud is intercepted, decrypted and rendered in the web UI (rooms, furniture,
  dock, live robot pose). Room editor: per-room clean, merge, rename.
  → [docs/map-format.md](docs/map-format.md)
- 🚧 **Live camera** — work in progress (see [`b108gl-local/src/camera.rs`](b108gl-local/src/camera.rs),
  [`LOCAL_PROTOCOL_54322.md`](b108gl-local/LOCAL_PROTOCOL_54322.md)).
- ❌ **Cloud control is a dead end** on this model: the cloud link is mutual TLS whose
  server cert is verified against the **MJAC hardware security chip**, so pinning can't
  be beaten. Local control sidesteps it entirely.

---

## Repository layout

```
.
├── README.md                     ← you are here
├── b108gl-local/                 ← the Rust local-control daemon (runs ON the robot)
│   ├── src/                      ← codec, framing, jpeg, camera, mqtt, http server, daemon
│   ├── examples/
│   └── LOCAL_PROTOCOL_54322.md   ← the loopback MIOT protocol notes
├── scripts/                      ← host-side capture / diagnostics (serial, loopback, …)
├── token_extractor/              ← extract the per-device miio token (host utility)
└── docs/
    ├── root-process.md           ← how the root works + tools + process photos
    ├── cloud-free-setup.md       ← architecture + replicate it on YOUR robot
    ├── map-format.md             ← the map-upload reverse engineering
    ├── architecture.md           ← how the daemon is put together
    ├── images/                   ← teardown / flashing photos
    └── notes/                    ← raw research notes (firmware analysis, findings, port plans)
```

> **Not in git** (local only / gitignored): cloned third-party repos, pulled vendor
> firmware binaries (`robot_bins/`), serial captures (`logs/`), the Xiaomi APK, and a
> private connection sheet holding this unit's device token and IP. The daemon reads all
> per-device secrets (token, AES keys) from env vars / files on the robot at runtime —
> none are committed.

---

## Quick start

1. **Root the robot** — follow [docs/root-process.md](docs/root-process.md). You end up
   with `ssh root@<robot-ip>`.
2. **Build the daemon** — Rust, cross-compiled to ARMv7 (glibc 2.23). See
   [docs/architecture.md](docs/architecture.md) and `b108gl-local/`.
3. **Deploy & run it on the robot**, point `B108GL_MQTT` at your broker, add the Xiaomi
   MQTT vacuum to Home Assistant. Full walkthrough in
   [docs/cloud-free-setup.md](docs/cloud-free-setup.md).

---

## Hardware

- **SoC:** Amicro AM890 (ARMv7, Linux 4.19, BusyBox/Buildroot), ~122 MB RAM.
- **Flash:** GigaDevice **GD5F2GM7UE** SPI-NAND, WSON-8, 3.3 V, 256 MiB.
- **SLAM:** line-laser Cartographer variant (`demo_rplidar`).
- **Programmer:** CH341A (slow) or CH347 (fast, 3.3 V-native) + SNANDer + Zadig (Windows).

## Legal & safety

Personal interoperability / right-to-repair research on **my own device**. No Xiaomi
code is redistributed here; vendor firmware binaries and the Xiaomi app are gitignored.
Don't rebuild/re-sign the rootfs squashfs (bootloader rejects it → brick). Keep your
stock dump. MIT license for the original code in this repo (`b108gl-local/`, scripts).
