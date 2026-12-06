# S20+ Root Project — Status Report

_Last updated: 2026-12-02_

## Goal

Root the **Xiaomi Robot Vacuum S20+** (retail model B108GL, MiIO `xiaomi.vacuum.b108gl`, SoC Amicro **AM890**, 128 MiB DRAM, 256 MB GD5F2GM7UE SPI NAND) so we can eventually run **Valetudo** or a lighter MQTT bridge for local / Home Assistant control.

## What we did

### 1. Hardware — direct NAND access
- Desoldered the WSON-8 NAND, wired it into a CH341A programmer socket (3.3 V).
- Used **SNANDer v1.7.9** on Windows (WinUSB driver via Zadig) for raw read/write of the 256 MB NAND, including the 128-byte OOB per 2048-byte page.
- Dumped the full NAND three times (`dump1.bin`, `dump2.bin`, `dump3.bin`) — all three SHA-256 identical (`9F8AA8B2…C3C3`). Flash read path is trustworthy.
- Diagnosed an intermittent failure as a **bare copper wire on WSON pins 7+8 → 3.3 V shorting adjacent CLK/MOSI** under socket pressure (yellow LED blinked on press even with no software running). Fixing the hand-wiring made the link stable.

### 2. Firmware analysis (offline, from the dump)
- Extracted the full tree with `ubi_reader` + `PySquashfsImage` (pure-python).
- Confirmed layout — Buildroot + BusyBox userland, A/B dual slots:
  ```
  boot 1M | misc 1M | pstore 1M | factory 1M (ro) | rp1/rp2 1M (ro)
  system1/2 6M each (kernel FIT) | rootfs1/2 32M each (squashfs ro, no dm-verity)
  data 64M (UBIFS, rw)  log UBIFS
  ```
- Found the debug gate — **`DCONSOLE=1`** enables all three debug surfaces at once:
  **serial Linux console on `ttyS1`** (pins **PG10/PG11**, 115200 8N1), **dropbear SSH**, and **USB ADB**.
- Enabled by either: (a) `/etc/fwversion` odd (this unit is `0170`, even), or (b) `/usr/bin/debug_console -m 0` reports `dconsole status: okay` (flag lives in the `misc` MTD partition).
- `/etc/shadow` has **root with no password**; `/data/etc/shadow` bind-mounts over `/etc/shadow` at boot (so edits to the rootfs shadow alone are cosmetic — the data copy wins).

### 3. First root attempt — modified rootfs (FAILED)
- Built `dump_modified.bin` with both rootfs slots rebuilt from scratch: `S03env` patched so `need_dconsole=1`, root password `valetudo` appended via `chpasswd` **after** the `/data/etc/shadow` bind-mount so it applies to the active shadow.
- Flashed via a bespoke chunked erase→write→read-back tool, [`tools/snander/restore-nand.ps1`](tools/snander/restore-nand.ps1), after plain `SNANDer -w` repeatedly failed (ECC walls — it may not erase first, and the unstable link didn't help).
- Flash verified byte-for-byte in two passes.
- **Result: the robot did not boot** — red main-PCB LED + white blinking daughter-PCB LED, no WiFi, no voice prompts.
- Reverted the rootfs region (0x1200000–0x5200000) to stock with `restore-nand.ps1 -OnePass -StartMiB 18 -EndMiB 82` (added `-EndMiB` this session to bound the write region).
- **Stock firmware boots normally, connects to WiFi, voice prompts OK.**

### 4. What that result proved
- **Hardware rework is sound.** Heat during desolder/resolder and pad scraping did **not** damage the board or the NAND.
- **Flash tooling is sound.** Byte-for-byte verification both directions, in and back out.
- **The modified rootfs is what failed.** By elimination, not the hardware and not the write path.
- Leading cause: the squashfs rebuild **dropped the per-partition 320-byte signature footers** (magic `05 B0 80 A7`) that the stock images carry. The bootloader almost certainly verifies the rootfs signature and rejected ours.
- **Re-signing a modified rootfs is not possible** without Xiaomi's private key. So the next attempt must avoid modifying the signed rootfs entirely.

## Where things stand now

Robot is back on **bit-identical stock firmware** and fully working. We have a full, verified dump of the original NAND and extracted firmware tree. All tooling (SNANDer, CH341A, `restore-nand.ps1`, `uart-monitor.py`) is in place and proven.

## Next approach — modify only UNSIGNED partitions

The gate (`DCONSOLE`) and the live config live **outside** the signed rootfs:

- `misc` partition — holds the `dconsole` flag that `debug_console` reads; **not signature-checked**. Flipping that one flag unlocks serial console + dropbear + ADB on the untouched stock rootfs.
- `data` UBIFS partition (`/data/etc/sysconfig`, `/data/etc/shadow`) — writable at runtime, bind-mounted over `/etc` entries. Dropping an `authorized_keys`, `sysmode = mi_factory`, or a root password here takes effect on a stock system.

### The `misc` partition is NOT a flat byte

Reversing `/usr/bin/debug_console` and hexdumping `misc` in the dump shows it's a structured parameter store ("mblocks"):

- Each **mblock** is one 128 KiB NAND erase block.
- Params are stored as records of the form `[hcrc16][magic 0xea51][length][owner (12B)][key (16B)][type][version][value][dcrc16]`.
- Each record has a **header CRC-16 and a data CRC-16** — flipping a byte invalidates both; `debug_console` prints `param crc error` and skips the record.
- This unit's `misc` currently has only `rsa-am:rsa-key` and `ab-boot`. **There is no `console:…` param yet** — it would be created the first time `debug_console -c 1` runs.

So enabling dconsole offline means **authoring a new param record** (owner `console`, key likely `status` with value `okay`, plus maybe `level`) with valid CRCs and inserting it into the free space of an mblock — not a byte flip.

### Currently in progress — `misc` record format reversed (mostly)

Reverse-engineering progress (via disassembling `/usr/bin/debug_console` with `arm-linux-gnueabi-objdump`):

- **CRC algorithm identified**: CRC-16, polynomial **0x8005**, non-reflected, init 0, xorout 0 (a.k.a. CRC-16/BUYPASS). Table-building code lives at `debug_console` virtual address `0x176c8`. A CRC-32 lookup table also exists in `.rodata` but its function is **dead code** — no callers.
- **Record layout** (412 bytes per slot, verified byte-for-byte against both mirror copies of the stock `rsa-am:rsa-key` record):
  ```
  rec[0:4]    u32  total_crc   = CRC-16 over rec[4..412]   (low 16 bits)
  rec[4:6]    u16  hcrc_u16    = STILL UNKNOWN (observed 0x2935)
  rec[6:8]    u16  magic       = 0xea51
  rec[8:12]   u32  data_crc    = CRC-16 over rec[12..412]  (low 16 bits)
  rec[12:28]  char owner[16]
  rec[28:44]  char key[16]
  rec[44:64]  reserved (zeros)
  rec[64:68]  u32  type        (1 = BINARY)
  rec[68:72]  u32  version
  rec[72:76]  u32  length      (value byte count)
  rec[76:140] reserved (zeros)
  rec[140:140+length]  value
  rec[...:412]         padding to end of slot
  ```
- **Mblock header layout** (96 bytes at the start of each 128 KiB mblock, verified):
  ```
  mblk[0:2]   u16  hdr_crc_u16  = STILL UNKNOWN (observed 0x869c)
  mblk[2:4]   u16  magic        = 0xea51
  mblk[4:8]   u32  inner_crc    = CRC-16 over mblk[8..100]  (low 16 bits)
  mblk[8:12]  u32  ?            (0x240 in stock)
  mblk[12:14] u16  marker       = 0x55AA
  ...fields through mblk[0x60], then records start at mblk[0x60].
  ```
- **Tool**: [`tools/snander/misc_toolkit.py`](tools/snander/misc_toolkit.py) — `parse_record`, `parse_mblock`, `build_record`, and CLI `parse` subcommand. Validates both stock records cleanly (`total_crc OK`, `dcrc OK`, `magic OK`, `type=1 version=270 length=272`).

**Two fields still unsolved** (`hcrc_u16` at rec[4:6] and `hdr_crc_u16` at mblk[0:2]). Not standard CRC-16 under any common variant (tried 0x1021/0x8005/0x3D65/0xA001 × {reflected, non-reflected} × common init values × many spans) and not a simple sum / xor / djb2 / fnv1a of owner+key. Probably either a different CRC with a non-obvious seed, or a sequence/generation counter the firmware stamps at write time. Two ways to pin them down:
1. **Empirical test-write**: build a crafted record with these fields set to 0 (or 0xFFFF), inject into a copy of `dump1.bin`, reflash only the `misc` region (1 MB, 2 minutes), boot → if `debug_console -m 0` reports `dconsole status:okay`, we won. If not, bisect the field values.
2. **Deeper disassembly**: trace the callers of the CRC-16 function in `param_get_bymagic` / `misc_param_set` to see exactly which bytes get hashed with what length, and whether an init seed comes from elsewhere.

### Next concrete step

Write a `build-console-okay` subcommand in `misc_toolkit.py` that produces an injected image: takes `dump1.bin`, appends a new `console:okay` param record into a free slot of an mblock, updates the mblock's `f08` field + `inner_crc`, leaves the two unknown CRC fields at `0x0000` for a first trial. Then flash via `restore-nand.ps1 -StartMiB 1 -EndMiB 2` (1 MB window ≈ 2 min). If dconsole stays off, iterate on the unknowns.

### Open questions to confirm along the way

- Is the `misc` CRC really CRC-16, and which variant? (In progress.)
- Exact owner/key/type bytes for the `console` param — from `debug_console` symbols or small test writes (reversible: we can put back `misc` from `dump1.bin` at any time).
- Does the kernel FIT in `system1/2` enforce signature verification, and is U-Boot itself locked by SoC secure boot? (Strings `rsa2048` + "Secure boot" are present, enforcement unconfirmed.) **If `misc` writes are honored, we never touch anything signed, so this stops mattering for root.**

### Fallback paths if `misc` cracking takes too long

- **UART boot-log capture** on PG10/PG11 with [`tools/snander/uart-monitor.py`](tools/snander/uart-monitor.py) + FTDI via admin `usbipd`. Not strictly needed — stock boots — but it'll reveal what U-Boot enforces and any `misc` parse errors we introduce.
- **`data` partition write** — drop `sysmode` or `authorized_keys` into the UBIFS data partition. UBIFS is log-structured and harder to author offline than a flat MTD, but it's an option if `misc` resists.

## Artifacts on disk

- `tools/snander/dump1.bin` — stock NAND image, 256 MB, verified bit-identical to a live dump three times.
- `tools/snander/dump_modified.bin` — the failed modified image; kept for reference.
- `tools/snander/restore-nand.ps1` — chunked, verified, resumable flash tool. Supports `-StartMiB`, `-EndMiB`, `-OnePass`, `-VerifyOnly`.
- `tools/snander/extract/rootfs_a/` — full extracted stock rootfs (incl. `usr/bin/debug_console`).
- `tools/snander/NAND-recovery-report.md` — write-up of the flash recovery run.
- `tools/snander/uart-monitor.py` — pure-stdlib Linux/WSL serial monitor, auto-reconnect, logs to `uart-boot.log`.
- `FIRMWARE_ANALYSIS.md` — structural analysis of the stock firmware.
- Memory: [`s20plus-root-mechanism`](~/.claude/projects/.../memory/s20plus-root-mechanism.md), [`s20plus-flash-tooling`](~/.claude/projects/.../memory/s20plus-flash-tooling.md).
