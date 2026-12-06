# Rooting the Xiaomi Robot Vacuum S20+ (`xiaomi.vacuum.b108gl`)

> 📓 Companion recon dossier (early teardown / firmware notes), published as a gist:
> <https://gist.github.com/breakneck-git/98b8c7abf4f74cddd9303271674e48b9>
> Photos from the teardown and flashing are in [the gallery below](#photos-from-the-process).

**Method: `misc`-partition debug-console injection.** No rootfs modification, no
re-signing, no bootloader bypass. Opens **SSH (22)** and **ADB (5555)** on the LAN
at every boot, survives reboots *and* firmware OTAs, and is fully reversible by
reflashing the stock `misc` partition.

> ⚠️ This is a **hardware** root: you need read/write access to the SPI‑NAND chip.
> It is **not** a remote/software exploit. Your warranty is gone, you can brick the
> robot, and you proceed entirely at your own risk. **Always keep a full stock dump.**
> Confirmed on one retail unit (SoC Amicro AM890, `fwversion 0208`). Other board
> revisions / firmware versions may differ — verify before writing.

---

## TL;DR

1. **Open the robot, access the SPI‑NAND** (GD5F2GM7UE, WSON‑8, 3.3 V) with a clip or by desoldering.
2. **Dump** the full 256 MiB NAND (CH341A/CH347 + SNANDer). **Keep this file safe — it is your restore image.**
3. **Patch** the dump: inject a `debug:console = "okay"` param record into the `misc` partition's writable mblocks (this is the one step the AI agent / the included script does).
4. **Reflash** the patched image (or just the 1 MiB `misc` partition).
5. **Boot.** `adb connect <robot-ip>:5555 && adb shell` gives a **root shell** (no password). Install your SSH public key for persistent SSH.

---

## Why this works (the root gate)

On this firmware, a single flag — **`DCONSOLE`** — gates all shell access.
`/etc/init.d/S03env` sets `DCONSOLE=1` when **either**:

- `/etc/fwversion` is an **odd** number (dev builds), **or**
- `debug_console -m 0` prints `dconsole status: okay`.

When `DCONSOLE=1`, three things start at boot:

- **dropbear** (SSH, `:22`) — `S50dropbear` otherwise exits early,
- **ADB** (`:5555`) via `usbd.sh`, and
- a serial Linux console on `ttyS1`.

`root` has a **blank password** (`root:::…` in `/etc/shadow`) and shell `/bin/sh`.
ADB gives a root shell directly; dropbear refuses blank‑password logins, so for SSH
you install an `authorized_keys` once you're in over ADB.

The `dconsole` status lives in the **`misc`** NAND partition as a *param record*.
We add a `debug:console = "okay"` record there. No signed data is touched, so no
re-signing is needed — which is the whole trick (rebuilding/re‑signing the squashfs
rootfs fails bootloader signature checks and **bricks** boot; don't do that).

### `misc` partition param format (reverse‑engineered from `debug_console`)

- `misc` lives at NAND offset **`0x100000`**, size **`0x100000`** (1 MiB) = four **128 KiB "mblocks"**.
- Two mblock families:
  - **EA51** (`magic 0xea51869c`) — *static/signed*, holds the RSA key. **Never touch.** (mblocks 0,1 @ `0x100000`, `0x120000`)
  - **DB32** (`magic 0xdb327564`) — *dynamic/writable*, holds `ab-boot:param` (U‑Boot rewrites it each boot) and is where we add `debug:console`. (mblocks 2,3 @ `0x140000`, `0x160000`)
- CRC everywhere is **CRC‑16/BUYPASS** (poly `0x8005`, non‑reflected, init 0).
- **Gotcha that cost several bricked attempts:** the record **`type` must be `1`**, not `0`.
  With `type=0` the firmware hits a bug (`memcpy` with `len=0`, register not reloaded) and the
  value never lands — `debug_console` won't report `okay`.
- Add the record to **both** DB32 mblocks (2 **and** 3); U‑Boot preserves the other records when it
  rewrites `ab-boot:param`, so co‑existing is safe.

Exact byte layout is documented in the script below (mblock header, record header,
CRC spans). It was derived by disassembling `param_get_bymagic` (`0x12fe0`) and the
validator (`0x12968`) in `debug_console`.

---

## Hardware & flashing notes

- Chip: **GD5F2GM7UE**, WSON‑8 8×6 mm, **3.3 V** SPI NAND, 256 MiB. **Never apply 5 V.**
- Programmer: **CH341A** works but is *slow* (full read ≈ 82 min, ~53 KB/s) — a **CH347** is the cheap, fast, 3.3 V‑native upgrade.
- Software: **SNANDer** (Droid‑MAX fork ≥ v1.7.9 — it knows GD5F2GM7UE). On Windows, bind the CH341 to WinUSB with **Zadig**.
- WSON→SPI wiring: `CS, MISO, MOSI, CLK, GND`, and **`WP#`, `HOLD#`, `VCC` all tied to 3.3 V**.
- Read: `SNANDer -r stock_dump.bin`. Write: erase‑before‑write, then verify by reading back (plain `-w` can hit ECC walls — write in chunks and read back to confirm byte‑for‑byte).

---

## Paste‑into‑an‑AI‑agent prompt

> Copy everything in the block below into your coding agent, attach your `stock_dump.bin`
> (the full 256 MiB NAND read), and it will produce `rooted_dump.bin`.

```text
You are patching a full 256 MiB SPI-NAND dump of a Xiaomi AM890 robot vacuum
(model xiaomi.vacuum.b108gl / Roborock-style "S20+"). GOAL: produce a patched
dump that enables the debug console (which opens SSH:22 + ADB:5555 at boot) by
injecting ONE param record into the writable "misc" partition. Do NOT touch the
signed rootfs, the bootloader, or the EA51 mblocks. Output the full patched image.

MISC PARTITION
  offset 0x100000, size 0x100000 (1 MiB) = four 128 KiB "mblocks" at
  0x100000, 0x120000, 0x140000, 0x160000.

MBLOCK HEADER (little-endian)
  [0:4]   u32 magic   0xea51869c = EA51 (static/signed; DO NOT MODIFY)
                      0xdb327564 = DB32 (dynamic/writable; patch these)
  [4:8]   u32 inner_crc = CRC16(mblock[8:100])
  [8:12]  u32 f08 (copy from stock)
  [12:14] u16 marker = 0x55AA
  [24:28] u32 records_bytes = total bytes of the records area
  [96:100]u32 dcrc = CRC16(mblock[100:100+records_bytes])
  [100:]  packed records

RECORD (slot size = 136 + length)
  [0:4]    u32 magic  0xdb322935 for DB32 records
  [4:8]    u32 hcrc = CRC16(rec[8 : 8 + length + 128], init=0)
  [8:24]   char owner[16] (ascii, zero-padded)
  [24:40]  char key[16]
  [56:60]  u32 field56 (0 is fine for a new record)
  [60:64]  u32 type   -- MUST BE 1 (type 0 triggers a firmware memcpy bug)
  [64:68]  u32 version (use 1)
  [68:72]  u32 length = len(value)
  [136:136+length] value

CRC = CRC-16/BUYPASS: poly 0x8005, non-reflected, init 0, xorout 0.

TRANSFORMATION
  Into BOTH DB32 mblocks (index 2 @0x140000 and index 3 @0x160000):
    - keep every existing record (especially owner="boot"/key="param"),
    - ADD a record: owner="debug", key="console", type=1, version=1,
      length=64, value = bytes([0,0,0,0]) + b"okay" + zeros to 64 bytes
      (i.e. value[0:4]=level u32=0, value[4:8]="okay", rest 0),
    - recompute records_bytes, dcrc, inner_crc (dcrc FIRST — it sits inside
      inner_crc's span), and the record hcrc.
  Leave EA51 mblocks (0x100000, 0x120000) byte-for-byte unchanged.
  Verify by re-parsing: all CRCs must validate and debug:console must appear.

You may run the reference tool `misc_toolkit.py` (below) as:
    python3 misc_toolkit.py build-console-okay stock_dump.bin rooted_dump.bin
then `python3 misc_toolkit.py parse rooted_dump.bin` and confirm the new
debug/console record shows hcrc OK and the mblock CRCs are OK.
```

---

## Reference tool: `misc_toolkit.py`

Self-contained, pure-stdlib Python 3. `build-console-okay` does the patch;
`parse` dumps/validates every mblock and record. (This is the exact script used
to produce the working image.)

```python
#!/usr/bin/env python3
"""
misc_toolkit.py - parse/author Xiaomi AM890 "misc" partition param records.
Offsets/CRC confirmed by disassembling debug_console: param_get_bymagic @0x12fe0,
validator @0x12968, CRC table builder @0x176c8. CRC = CRC-16/BUYPASS.
"""
import os, struct, sys

MISC_OFFSET   = 0x100000     # misc partition start in a full 256 MiB dump
MISC_SIZE     = 0x100000     # 1 MiB
MBLOCK_SIZE   = 0x20000      # 128 KiB per mblock
MBLOCK_MAGIC       = 0xea51869c   # EA51 "static/signed" family (do not modify)
MBLOCK_MAGIC_DB32  = 0xdb327564   # DB32 "dynamic/writable" family
MBLOCK_MAGICS = (MBLOCK_MAGIC, MBLOCK_MAGIC_DB32)
RECORD_MAGIC_EA51  = 0xea512935
RECORD_MAGIC_DB32  = 0xdb322935
RECORD_MAGICS = (RECORD_MAGIC_EA51, RECORD_MAGIC_DB32)
RECORD_HDR    = 136

_TBL = []
def _tbl():
    if _TBL: return _TBL
    for i in range(256):
        c = i << 8
        for _ in range(8):
            c = ((c << 1) ^ (0x8005 if c & 0x8000 else 0)) & 0xFFFF
        _TBL.append(c)
    return _TBL

def crc16(data, init=0):
    tbl = _tbl(); crc = init
    for b in data:
        crc = (tbl[((crc >> 8) ^ b) & 0xFF] ^ ((crc << 8) & 0xFFFF)) & 0xFFFF
    return crc

def build_record(owner, key, value, type_=1, version=1, encrypted=False,
                 magic=RECORD_MAGIC_EA51, field56=0):
    owner_b = owner.encode("ascii"); key_b = key.encode("ascii")
    if len(owner_b) > 16 or len(key_b) > 16:
        raise ValueError("owner/key must be <= 16 bytes each")
    slot_size = RECORD_HDR + len(value)
    rec = bytearray(slot_size)
    struct.pack_into("<I", rec, 0, magic)
    rec[8:8 + len(owner_b)] = owner_b
    rec[24:24 + len(key_b)] = key_b
    struct.pack_into("<I", rec, 56, field56)
    struct.pack_into("<I", rec, 60, type_)       # MUST be 1
    struct.pack_into("<I", rec, 64, version)
    struct.pack_into("<I", rec, 68, len(value))
    rec[RECORD_HDR:RECORD_HDR + len(value)] = value
    crc_len = len(value) + 128
    if crc_len > slot_size - 8:
        src = (bytes(rec[8:]) + b"\x00" * (crc_len - (slot_size - 8)))[:crc_len]
    else:
        src = bytes(rec[8:8 + crc_len])
    struct.pack_into("<I", rec, 4, crc16(src, init=1 if encrypted else 0))
    return bytes(rec)

def parse_record_at(mblock, off):
    magic = struct.unpack("<I", mblock[off:off + 4])[0]
    if magic not in RECORD_MAGICS: return None, 0
    hcrc_stored = struct.unpack("<I", mblock[off + 4:off + 8])[0] & 0xFFFF
    owner = mblock[off + 8:off + 24].rstrip(b"\x00").decode("latin1", "replace")
    key   = mblock[off + 24:off + 40].rstrip(b"\x00").decode("latin1", "replace")
    type_   = struct.unpack("<I", mblock[off + 60:off + 64])[0]
    version = struct.unpack("<I", mblock[off + 64:off + 68])[0]
    length  = struct.unpack("<I", mblock[off + 68:off + 72])[0]
    slot_size = RECORD_HDR + length
    crc_len = length + 128; end = off + 8 + crc_len
    src = (mblock[off + 8:] + b"\x00" * (end - len(mblock))) if end > len(mblock) else mblock[off + 8:end]
    c0, c1 = crc16(src, 0), crc16(src, 1)
    return {"off_in_mblock": off, "magic_hex": f"{magic:08x}", "owner": owner, "key": key,
            "type": type_, "version": version, "length": length,
            "value": mblock[off + RECORD_HDR:off + RECORD_HDR + length],
            "slot_size": slot_size, "hcrc_stored": hcrc_stored,
            "hcrc_calc": c0, "hcrc_calc_enc": c1, "hcrc_ok": hcrc_stored in (c0, c1)}, slot_size

def parse_mblock(mblock, base=0):
    magic = struct.unpack("<I", mblock[0:4])[0]
    inner_crc_stored = struct.unpack("<I", mblock[4:8])[0] & 0xFFFF
    records_bytes = struct.unpack("<I", mblock[24:28])[0]
    dcrc_stored = struct.unpack("<I", mblock[96:100])[0] & 0xFFFF
    inner_crc_calc = crc16(mblock[8:100], 0)
    dcrc_calc = crc16(mblock[100:100 + records_bytes], 0) if records_bytes <= len(mblock) - 100 else -1
    hdr = {"base": base, "magic": magic, "magic_ok": magic in MBLOCK_MAGICS,
           "inner_crc_stored": inner_crc_stored, "inner_crc_calc": inner_crc_calc,
           "inner_crc_ok": inner_crc_stored == inner_crc_calc,
           "marker": struct.unpack("<H", mblock[12:14])[0],
           "records_bytes": records_bytes, "dcrc_stored": dcrc_stored,
           "dcrc_calc": dcrc_calc, "dcrc_ok": dcrc_stored == dcrc_calc}
    recs = []; off = 100
    while off < 100 + records_bytes and off < len(mblock):
        rec, slot = parse_record_at(mblock, off)
        if rec is None: break
        recs.append(rec); off += slot
    return hdr, recs

def repack_mblock(mblock_base, records):
    mb = bytearray(MBLOCK_SIZE)
    mb[:100] = mblock_base[:100]
    body = b"".join(records)
    if len(body) > MBLOCK_SIZE - 100: raise ValueError("records exceed mblock size")
    mb[100:100 + len(body)] = body
    for i in range(100 + len(body), MBLOCK_SIZE): mb[i] = 0xFF
    struct.pack_into("<I", mb, 24, len(body))
    struct.pack_into("<I", mb, 96, crc16(bytes(mb[100:100 + len(body)]), 0))  # dcrc FIRST
    struct.pack_into("<I", mb, 4, crc16(bytes(mb[8:100]), 0))                 # then inner_crc
    return bytes(mb)

def cmd_parse(path):
    d = open(path, "rb").read()
    misc = d[MISC_OFFSET:MISC_OFFSET + MISC_SIZE]
    for i, off in enumerate(range(0, MISC_SIZE, MBLOCK_SIZE)):
        mb = misc[off:off + MBLOCK_SIZE]
        if mb[:4] == b"\xff" * 4: continue
        hdr, recs = parse_mblock(mb, base=MISC_OFFSET + off)
        print(f"\n=== mblock {i} @ 0x{hdr['base']:x} magic=0x{hdr['magic']:08x} "
              f"inner_crc={'OK' if hdr['inner_crc_ok'] else 'BAD'} "
              f"dcrc={'OK' if hdr['dcrc_ok'] else 'BAD'} recs={len(recs)} ===")
        for r in recs:
            print(f"  owner={r['owner']!r} key={r['key']!r} type={r['type']} "
                  f"len={r['length']} hcrc={'OK' if r['hcrc_ok'] else 'BAD'}")

def cmd_build_console_okay(src_path, dst_path, version=1):
    d = bytearray(open(src_path, "rb").read())
    value = bytearray(64); value[4:8] = b"okay"        # [level u32=0]["okay"...]
    new_rec = build_record("debug", "console", bytes(value), type_=1,
                           version=version, magic=RECORD_MAGIC_DB32)
    for mb_i, MB in ((2, MISC_OFFSET + 2 * MBLOCK_SIZE), (3, MISC_OFFSET + 3 * MBLOCK_SIZE)):
        mb_stock = bytes(d[MB:MB + MBLOCK_SIZE])
        hdr, recs = parse_mblock(mb_stock, base=MB)
        assert hdr["magic"] == MBLOCK_MAGIC_DB32, f"mblock {mb_i} is not DB32"
        existing, off = [], 100
        for r in recs:
            existing.append(bytes(mb_stock[off:off + r["slot_size"]])); off += r["slot_size"]
        d[MB:MB + MBLOCK_SIZE] = repack_mblock(mb_stock, existing + [new_rec])
        print(f"[+] rebuilt DB32 mblock {mb_i} @ 0x{MB:x} ({len(existing)+1} records)")
    open(dst_path, "wb").write(bytes(d))
    print(f"[+] wrote {dst_path}"); cmd_parse(dst_path)

if __name__ == "__main__":
    if len(sys.argv) < 2: print(__doc__); sys.exit(1)
    if sys.argv[1] == "parse":
        cmd_parse(sys.argv[2])
    elif sys.argv[1] == "build-console-okay":
        cmd_build_console_okay(sys.argv[2], sys.argv[3],
                               int(sys.argv[4], 0) if len(sys.argv) > 4 else 1)
    else:
        print("unknown command:", sys.argv[1]); sys.exit(1)
```

---

## Flash back & first boot

1. Write `rooted_dump.bin` back to the NAND (full image, or just the 1 MiB `misc`
   partition at `0x100000`). **Erase before write; read back and verify byte‑for‑byte.**
2. Reassemble, power on. The robot boots normally; dropbear + adbd now start.
3. Find the robot's IP (your router's DHCP leases, or over ADB).
4. Get a root shell over ADB and install your SSH key for persistent access:

```sh
adb connect <robot-ip>:5555
adb shell
# now root@AROBOT:
mkdir -p /mnt/milog/.ssh
echo 'ssh-ed25519 AAAA...your-own-public-key... you@host' >> /mnt/milog/.ssh/authorized_keys
chmod 700 /mnt/milog/.ssh
chmod 600 /mnt/milog/.ssh/authorized_keys
```

`/mnt/milog` is root's HOME (per `/etc/passwd`) and is UBIFS‑backed, so the key
**persists across reboots and firmware updates**. Then just `ssh root@<robot-ip>`.

> **Don't lock yourself out / don't brick:** keep your stock dump; this patch is
> reverted by reflashing the stock `misc`. Do **not** rebuild or re‑sign the rootfs
> squashfs (it drops the per‑partition signature footers and the bootloader rejects
> it). Everything you install should live under `/data` or `/mnt` (writable UBIFS),
> never the read‑only signed rootfs.

---

## Photos from the process

My own photos from tearing the robot down and dumping/reflashing the NAND. The
full set is in [`images/intenro/`](images/intenro/) and
[`images/desmonstar/`](images/desmonstar/).

### Teardown & board access

![Robot opened up](images/desmonstar/0.jpg)
![Mainboard](images/desmonstar/1.jpg)
![Board detail](images/desmonstar/2.jpg)
![Board detail](images/desmonstar/4.jpg)
![Board overview](images/intenro/board-overview.jpg)

### SPI-NAND (GD5F2GM7UE) dump & reflash

![Chip / clip wiring](images/intenro/IMG_20261102_152559033_HDR.jpg)
![Programming setup](images/intenro/IMG_20261102_152730561_HDR.jpg)
![Reflash](images/setup/IMG_20261201_204955069_HDR.jpg)

More images on the exact tools used are in [`images/setup/`](images/setup/).

Flash-chip datasheet: [`DS-00820-GD5F2GM7UE-Rev1.5.pdf`](images/DS-00820-GD5F2GM7UE-Rev1.5.pdf) (GigaDevice).

### Debug / UART connector pinout

I still haven't found a UART console on this board, but the UBOOT gnd and tx pins is as follows. I used a separed serial to USB-C adapter board, but I am preaty sure the CH341A can be used for this as well. Following this image as reference, L5 is GND and R3 is TX from the robot, connect to RX on your USB adapter. The other pins are not used for this purpose, but I am sure the SoC UART and USB is in there somewhere.
![Debug connector pinout](images/intenro/IMG_20261102_154214583_HDR-copy.jpg)

---

## Where this project is so far

- ✅ **Rooted** via the `misc` injection above — SSH + ADB on the LAN, key‑auth, persistent.
- ✅ **Full firmware dumped & analyzed** (Buildroot + BusyBox, A/B dual‑slot, squashfs rootfs, UBIFS `/data`).
- 🎯 **Goal:** fully local control (Valetudo‑style web UI + MQTT / Home Assistant), **no Xiaomi cloud**.
- ✅ Stock prebuilt `valetudo-armv7-lowmem` OOMs on this 122 MB‑RAM device → building a **from‑scratch Rust reimplementation** scoped to just this model. Toolchain + **build → deploy → run on the robot is proven** (~3.8 MB binary, glibc 2.23/ARMv7).
- ❌ **Cloud control is a dead end here:** the robot's cloud link is mutual TLS whose server cert is verified against the **MJAC hardware security chip** (not a swappable CA) — cert pinning can't be beaten without the chip.
- ✅ **Local control path found & PROVEN:** the robot's own control app speaks **plaintext MIOT JSON‑RPC on loopback `:54322`** (`miio_client` is just a relay). Impersonating that interface, we sent a `get_properties` and got back **live property values from the robot** — no cloud, no TLS, no MJAC, no firmware patching.
- 🔜 **Next:** full local control server (`get/set/action` by siid/piid) → map to Valetudo's state model → web UI + MQTT/Home Assistant.
