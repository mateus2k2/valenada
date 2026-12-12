# install/

On-robot installer: deploys and configures Valenada on an **already-rooted**
robot (root is done first with the tools in [`../cli`](../cli)).

It codifies everything the daemon needs to run and survive reboots: the binary,
the camera kernel module, the launcher, the boot hook, the cloud/OTA block, a
persistent SSH host key, and your SSH login key.

## Layout

```
install/
  install.sh            # entry point: install.sh <model> <build-dir> [robot-ip]
  common/lib.sh         # shared transport helpers (adb / ssh)
  robots/
    b108gl/             # Xiaomi Robot Vacuum S20+
      robot.sh          # the model's install steps
      files/
        launch.sh             # /data/valetudo/launch.sh (boot launcher)
        boot-hook.sh          # /mnt/ulog_debug/ulogdebug.conf (sourced at boot)
        valetudo-ha.json.example   # default config (no secrets)
```

Each robot model is a folder under `robots/` providing an `install_robot
<build-dir>` function; `common/lib.sh` provides the shared adb/ssh helpers. To
support a new model, add `robots/<model>/` — nothing else needs to change.

## Usage

Build the artifacts first (see the repo README / wiki for the WSL cross-build),
then point the installer at the directory holding them:

```sh
# build-dir must contain ./valetudo ; ./r8frame.ko and ./vkeep are optional (camera)
SSH_PUBKEY=~/.ssh/id_ed25519.pub \
  ./install.sh b108gl /path/to/build-dir 192.168.1.50
```

- Re-running is safe: it swaps the binary atomically, keeps an existing
  `valetudo-ha.json`, and restarts the daemon.
- `TRANSPORT=ssh` uses ssh/scp instead of adb once a key is installed.
- Edit `/data/rusttest/valetudo-ha.json` on the robot to enable MQTT / Home
  Assistant, then restart (`killall valetudo; sh /data/valetudo/launch.sh &`).

After install, the web UI is at `http://<robot-ip>:8080/`.

## What it changes on the robot

| Path | Purpose |
|---|---|
| `/data/rusttest/valetudo` | the daemon |
| `/data/rusttest/r8frame.ko`, `vkeep` | camera frame-done hook + streamer |
| `/data/rusttest/valetudo-ha.json` | config (kept on re-install) |
| `/data/valetudo/launch.sh` | boot launcher |
| `/mnt/ulog_debug/ulogdebug.conf` | boot hook (sourced by stock `S99ulog`) |
| `/data/etc/hosts` | Xiaomi cloud/OTA block |
| `/data/etc/dropbear/*` | persistent SSH host key |
| `/mnt/milog/.ssh/authorized_keys` | your SSH public key |

The signed rootfs squashfs is never modified; everything lives on the writable
`/data` and `/mnt` partitions and is reversible.
