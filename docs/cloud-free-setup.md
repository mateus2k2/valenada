# Cloud-free local control — how it works, and how to do it on your own robot

This is the "no Xiaomi cloud" half of the project: once the robot is
[rooted](root-process.md), a small Rust daemon running **on the robot** gives you a
local web UI, Home Assistant control over MQTT, and the real app-quality map — with the
Xiaomi cloud fully blocked.

---

## Why not just MITM the cloud?

The robot's cloud link is **mutual TLS**, and the server certificate is validated against
the **MJAC hardware security chip** on the board — not a swappable CA store. You cannot
present your own cert, so a classic DNS-redirect + fake-cloud (dummycloud / HttpDNS)
approach **cannot work** on this model. That path was tried and abandoned.

**The way in is local.** On the robot, `miio_client` is only a *relay*: the actual
control app (`wifi_app_server`) speaks **plaintext MIOT JSON-RPC over loopback TCP
`127.0.0.1:54322`** (and `:54323`). Nothing on that socket is encrypted, pinned, or
cloud-dependent. If you own that socket, you own the robot.

---

## Architecture

```
          ┌─────────────────────────── the robot (rooted) ───────────────────────────┐
          │                                                                           │
  Home    │   ┌───────────────┐   loopback MIOT JSON-RPC    ┌──────────────────────┐  │
  Assistant│  │ wifi_app_server│◀──── 127.0.0.1:54322 ─────▶│  b108gl-local daemon │  │
    ▲      │  │  (control app) │     (plaintext, no TLS)    │  (this repo)         │  │
    │      │  └───────┬───────┘                             │                      │  │
    │ MQTT │          │ map upload (_sync.gen_*_url_v3)     │  • :54322/:54323     │  │
    └──────┼──────────┼─────────────────────────────────┐  │  • HTTP UI/API :80   │  │
   broker  │          ▼                                  │  │  • MQTT bridge       │  │
          │   HTTP PUT to a URL the daemon handed it ───▶├─▶│  • map decrypt+render│  │
          │                                              │  │  • cloud emulation   │  │
          │   /etc/hosts  *.mi.com → 127.0.0.1  (blocks real cloud)                 │  │
          └───────────────────────────────────────────────────────────────────────────┘
```

The daemon:

1. **Takes the loopback control socket.** It kills the stock `miio_client` and binds
   `127.0.0.1:54322`/`:54323` itself, so every `get_properties` / `set_properties` /
   `action` the app emits is handled locally.
2. **Serves an HTTP UI/API** on `:80` (override with `B108GL_HTTP`) — status, start/stop/
   dock, room clean/merge/rename, and the live map.
3. **Bridges to MQTT** (set `B108GL_MQTT`) in the shape Home Assistant's MQTT-vacuum
   expects, so HA shows a vacuum entity with live battery/state and controls.
4. **Blocks the cloud** via an `/etc/hosts` bind-mount pointing all `*.mi.com` and
   `fds.api.xiaomi.com` at `127.0.0.1`.
5. **Emulates the cloud map-upload** so cleaning never stalls waiting on the cloud, and
   the processed map is captured locally. During a clean the app calls
   `_sync.gen_tmp_url_v3` / `_sync.gen_presigned_url_v3` to get an upload URL; the daemon
   answers with its own URL and receives the HTTP PUT, then decrypts and renders it. See
   [map-format.md](map-format.md).

---

## What you need

| Thing | Why | Notes |
|---|---|---|
| A **rooted** S20+ with SSH | everything runs on-device | [root-process.md](root-process.md) |
| An **MQTT broker** | HA ↔ robot bridge | Mosquitto is fine; on your LAN |
| **Home Assistant** | the UI most people want | optional — the daemon has its own web UI too |
| Your **device token** | only if you *also* want LAN `python-miio` | extract with [`token_extractor/`](../token_extractor/); local control does **not** need it |
| The **map AES keys** | to decrypt/render the map | per-device, see [map-format.md](map-format.md) |
| A Rust toolchain + `cargo-zigbuild` | build the ARMv7 daemon | [architecture.md](architecture.md) |

---

## Step by step

1. **Root the robot** and confirm `ssh root@<robot-ip>` works.

2. **Build the daemon** for the robot (ARMv7, glibc 2.23). See
   [architecture.md](architecture.md#building) for the exact `cargo-zigbuild` invocation.
   You get a ~3.8 MB static-ish binary.

3. **Deploy it.** Copy the binary somewhere on writable UBIFS (never the signed rootfs) —
   I use `/data/rusttest/b108gl-local` — and start it with `b108gl-local daemon`. Logs go
   to wherever you redirect stdout (I use `/mnt/milog/`).

4. **Make it start at boot.** Hook it from a boot script under `/mnt` or `/data` (my unit
   uses the debug-log init hook). Keep a safeguard: never let a bad launch lock you out of
   SSH — test interactively first.

5. **Configure it** with environment variables (set them in your launch script):

   | Env var | Purpose | Example / default |
   |---|---|---|
   | `B108GL_HTTP` | HTTP UI/API bind | `0.0.0.0:80` |
   | `B108GL_MQTT` | broker address | `192.168.x.y:1883` |
   | `B108GL_MQTT_USER` / `_PASS` | broker auth | — |
   | `B108GL_MQTT_PREFIX` | MQTT topic prefix | `b108gl` |
   | `B108GL_DID` | your device id (fallback) | from your token extraction |
   | `B108GL_MAP_DIR` | where `MAP_*` live | `/data/hoslam` |
   | `B108GL_MAP_KEY` | map (bmap) AES key | per-device, or `/data/rusttest/map.key` |
   | `B108GL_MAPUP_KEY` | map-upload AES key | per-device, or `/data/rusttest/mapup.key` |

   **All per-device secrets are read at runtime** — nothing is baked into the binary.

6. **Block the cloud.** Bind-mount an `/etc/hosts` that sends `*.mi.com` and
   `fds.api.xiaomi.com` to `127.0.0.1`. (Bind-mount because the rootfs is read-only.)

7. **Set the operating mode.** The robot must be in `mi_running` mode to actually move —
   `/data/etc/sysconfig/sysmode` = `mi_running`. (If it reverts, a boot hook can re-assert
   it.)

8. **Add it to Home Assistant.** Point HA's MQTT integration at the same broker; the
   daemon publishes discovery/state on `B108GL_MQTT_PREFIX`. Gotcha: HA's MQTT-vacuum
   battery is reported via a *separate* topic — make sure that's wired or battery shows
   unknown.

---

## Getting the map keys

The map blobs are AES-encrypted with **per-device** keys. There are two:

- the **bmap** key (for the room polygons + occupancy grid on disk), and
- the **map-upload** key (for the processed map object the app PUTs during a clean).

Both are derived inside the firmware and not in any config file. The reliable way to get
them is a **process-memory grab**: a tiny ptrace helper breaks on the firmware's
`encrypt_aes_msg` and dumps the key out of `wifi_app_server`'s memory. The method,
offsets, and the full decrypt pipeline are in [map-format.md](map-format.md). Your keys
will be different from mine — treat them as device secrets and keep them local.

---

## Reversibility

Everything here lives under `/data` or `/mnt` (writable UBIFS) or as bind-mounts in RAM.
Nothing touches the signed rootfs. To go back to stock: stop the daemon, remove the
`/etc/hosts` bind-mount and the boot hook, and (if you want to undo root) reflash the
stock `misc` partition. Keep your stock NAND dump.
