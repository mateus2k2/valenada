# S20+ (B108GL) Firmware Analysis — NAND dump

Dump: full 256 MB of the GD5F2GM7UE SPI NAND (SNANDer + CH341A @ 3.3 V), verified as valid.
Extracted with `ubi_reader` + `PySquashfsImage` (pure-python, gzip squashfs).

## Confirmed identity (from firmware strings)
- **MiIO model:** `xiaomi.vacuum.b108gl` (`vendor=xiaomi`)
- **SoC:** Amicro **AM890**, board `arobot` / `AM890_B108GL_buildroot` (ARM, armv7)
- **Build system:** Buildroot; BusyBox userland; **firmware version `0170`**

## Flash / MTD layout
```
spi0.0:
  1m  boot    (ro)   SPL + U-Boot
  1m  misc
  1m  pstore
  1m  factory (ro)   calibration / SN / keys
  1m  rp1     (ro)
  1m  rp2     (ro)
  6m  system1 (ro)   kernel slot A (FIT)
  6m  system2 (ro)   kernel slot B (FIT)
  32m rootfs1 (ro)   squashfs A  (gzip, sqfs 4.0)
  32m rootfs2 (ro)   squashfs B
  64M data           UBIFS (writable)  -> holds /etc/sysconfig, /data/etc/passwd,shadow
  -   log            UBIFS
```
A/B (dual-slot) layout for OTA. rootfs is **squashfs mounted read-only via ubiblock**:
`ubi.block=0,rootfs root=/dev/ubiblock0_0 ro` — **no dm-verity on the rootfs.**

## Shell / auth situation
- `/etc/passwd`: `root:x:0:0:root:/mnt/milog/:/bin/sh`
- `/etc/shadow`: **`root::::::::` → root has NO password**
- `/etc/inittab`: getty on the console — `console::respawn:/sbin/getty -L console 0 vt100`
- Kernel console: **`console=ttyS1,115200`** (SoC UART1). *This is NOT the always-on 115200 console found at header pin L6 — that one is the motor-control MCU.* ttyS1 is a separate SoC UART whose pins we have not located yet.

## The master gate: "dconsole"
A single flag controls the debug surface. `/etc/init.d/S03env` sets `DCONSOLE=1` when **either**:
1. `/etc/fwversion` is an **odd** number — here it's **0170 (even)**, so this path is OFF; or
2. `/usr/bin/debug_console -m 0` reports `dconsole status: okay`.

`debug_console` reads/writes the flag via an MTD partition (`/proc/mtd`); it has `-c/--console` to **set console status** (`1 = okay`, `0 = disabled`).

When the flag is set, it cascades to:
- **Serial Linux console on ttyS1** (otherwise silenced — explains why our SoC UART pins were silent even during a confirmed boot),
- **Dropbear SSH** — `S50dropbear` exits unless `/etc/sysconfig/sysmode` exists **or** `DCONSOLE=1`,
- **USB ADB** — `usbd.sh` starts adb under the same condition.

`/etc/sysconfig` is a symlink to **`/data/etc/sysconfig`** (writable data partition). Factory mode = file `sysmode` containing `mi_factory` (or `mi_running`).

## Paths to root (given we have NAND read/write)
1. **Modify rootfs squashfs + reflash** (rootfs is NOT verity-checked):
   - set `/etc/fwversion` to an odd value (e.g. `0171`) → `DCONSOLE=1` → SSH + ADB + serial console all enable; or
   - patch `S03env` to always `export DCONSOLE=1`; or add root `authorized_keys` / set a root password (dropbear denies blank-password login by default).
2. **Enable the dconsole flag in flash** (flip the byte `debug_console` checks in the `misc`/`factory` MTD region) → unlocks all three debug surfaces without touching rootfs.
3. **Write `/data/etc/sysconfig/sysmode = mi_factory`** in the `data` UBIFS volume → factory mode → dropbear + adb.
4. **Serial:** once dconsole is enabled, find ttyS1 TX/RX on the board → getty login, root has no password.

## Open questions / next steps
- Is `system1/2` (kernel FIT) **signature-verified** by U-Boot, and is U-Boot itself locked by SoC secure boot? (`Secure boot`/`rsa2048` strings present but enforcement unconfirmed.) rootfs itself is not verified.
- Exact location/format of the dconsole flag in the `misc`/`factory` partition.
- Does dropbear, once up, listen on the WiFi LAN (reachable for SSH)?
- Cloud hosts (for Valetudo redirect): `*.api.xiaomi.com`, `*.fds.api.xiaomi.com`.
