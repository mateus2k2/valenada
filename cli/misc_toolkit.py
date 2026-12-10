#!/usr/bin/env python3
"""
misc_toolkit.py — parse/author Xiaomi AM890 "misc" partition param records.

Reverse-engineered from /usr/bin/debug_console (ARM, stripped). All checks and
offsets below were confirmed by disassembling `param_get_bymagic` at virtual
address 0x12fe0 and the scan/validate helper at 0x12968 in that binary.

CRC algorithm: CRC-16 non-reflected, poly 0x8005, init=0, xorout=0
("CRC-16/BUYPASS"). Table-build code at vaddr 0x176c8.

MBLOCK LAYOUT (one per 128 KiB NAND erase block in the `misc` partition)

    mblock[0:4]    u32  MAGIC          = 0xea51869c         (bytes 9c 86 51 ea)
    mblock[4:8]    u32  inner_crc       = CRC-16 of mblock[8:100]   (low 16 bits)
    mblock[8:12]   u32  f08             = 0x240 in stock; meaning unclear
    mblock[12:14]  u16  marker          = 0x55AA
    mblock[14:24]  10B  reserved/zero
    mblock[24:28]  u32  records_bytes   = total size in bytes of the records
                                           area (sum of all record slot sizes)
    mblock[28:96]  68B  reserved/zero
    mblock[96:100] u32  dcrc            = CRC-16 (init=0) of mblock[100:100+records_bytes]
    mblock[100:...]      records (packed, each slot = 136 + value_length bytes)

RECORD LAYOUT (variable size: 136 + value_length bytes)

    rec[0:4]    u32  MAGIC          = 0xea512935 (also accepted: 0xdb322935)
                                     bytes: 35 29 51 ea   OR   35 29 32 db
    rec[4:8]    u32  hcrc            = CRC-16 (init=encrypted?1:0) of
                                       rec[8 : 8 + value_length + 128]
    rec[8:24]   char owner[16]       zero-padded
    rec[24:40]  char key[16]         zero-padded
    rec[40:60]  20B  reserved/zero
    rec[60:64]  u32  type            (1 = BINARY)
    rec[64:68]  u32  version         (firmware reads as a monotonic counter;
                                       also used as crc_len = version? NO — the
                                       crc length is value_length+128, not
                                       version-based. Clarified by re-check.)
    rec[68:72]  u32  length          = value byte count
    rec[72:136] 64B  reserved/zero
    rec[136:136+length]  value
    rec[136+length : slot_end]        implicit zero padding to slot boundary

Slot stride = 136 + length  (see loop at 0x12b74 in debug_console).
"""
import os, struct, sys

MISC_OFFSET   = 0x100000     # misc partition start in a full 256 MiB dump
MISC_SIZE     = 0x100000     # 1 MiB
MBLOCK_SIZE   = 0x20000      # 128 KiB per mblock
MBLOCK_MAGIC  = 0xea51869c                        # EA51 "static" family
MBLOCK_MAGIC_DB32 = 0xdb327564                    # DB32 "dynamic/writable" family
MBLOCK_MAGICS = (MBLOCK_MAGIC, MBLOCK_MAGIC_DB32)
RECORD_MAGIC_EA51 = 0xea512935
RECORD_MAGIC_DB32 = 0xdb322935
RECORD_MAGICS = (RECORD_MAGIC_EA51, RECORD_MAGIC_DB32)
RECORD_HDR    = 136          # bytes before `value` starts in a record

# --- CRC-16/BUYPASS (poly 0x8005, non-reflected, init 0, xorout 0) ---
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
    tbl = _tbl()
    crc = init
    for b in data:
        crc = (tbl[((crc >> 8) ^ b) & 0xFF] ^ ((crc << 8) & 0xFFFF)) & 0xFFFF
    return crc


# ----------------------------------------------------------------------
# Record
# ----------------------------------------------------------------------

def build_record(owner, key, value, type_=1, version=1, encrypted=False, magic=RECORD_MAGIC_EA51, field56=0):
    """Build a record. Slot size = 136 + len(value). `magic` picks which family
    (EA51 for static read-only params, DB32 for dynamic/writable params).
    `field56` is the u32 at record+56 — stock ab-boot:param has 0x2d there,
    stock rsa-am:rsa-key has 0. Possibly a param-type id."""
    owner_b = owner.encode("ascii"); key_b = key.encode("ascii")
    if len(owner_b) > 16 or len(key_b) > 16:
        raise ValueError("owner/key must be <= 16 bytes each")
    if len(value) > 0x10000:
        raise ValueError("value too large (sanity cap)")
    slot_size = RECORD_HDR + len(value)
    rec = bytearray(slot_size)
    # magic
    struct.pack_into("<I", rec, 0, magic)
    # fields
    rec[8:8 + len(owner_b)]   = owner_b
    rec[24:24 + len(key_b)]   = key_b
    struct.pack_into("<I", rec, 56, field56)
    struct.pack_into("<I", rec, 60, type_)
    struct.pack_into("<I", rec, 64, version)
    struct.pack_into("<I", rec, 68, len(value))
    rec[RECORD_HDR:RECORD_HDR + len(value)] = value
    # hcrc over rec[8 : 8 + length + 128], with hcrc field stored at rec[4..8]
    crc_len = len(value) + 128
    if crc_len > slot_size - 8:
        # pad input with zeros if it runs past the end of the slot
        src = bytes(rec[8:]) + b"\x00" * (crc_len - (slot_size - 8))
        src = src[:crc_len]
    else:
        src = bytes(rec[8:8 + crc_len])
    init = 1 if encrypted else 0
    hcrc = crc16(src, init=init)
    struct.pack_into("<I", rec, 4, hcrc)
    return bytes(rec)


def parse_record_at(mblock, off):
    """Parse one record starting at `off` within an mblock. Returns (record_dict, slot_size)."""
    magic = struct.unpack("<I", mblock[off:off + 4])[0]
    if magic not in RECORD_MAGICS:
        return None, 0
    hcrc_stored = struct.unpack("<I", mblock[off + 4:off + 8])[0] & 0xFFFF
    owner = mblock[off + 8:off + 24].rstrip(b"\x00").decode("latin1", "replace")
    key   = mblock[off + 24:off + 40].rstrip(b"\x00").decode("latin1", "replace")
    type_   = struct.unpack("<I", mblock[off + 60:off + 64])[0]
    version = struct.unpack("<I", mblock[off + 64:off + 68])[0]
    length  = struct.unpack("<I", mblock[off + 68:off + 72])[0]
    slot_size = RECORD_HDR + length
    value = mblock[off + RECORD_HDR:off + RECORD_HDR + length]
    # verify hcrc
    crc_len = length + 128
    end = off + 8 + crc_len
    if end > len(mblock):
        src = mblock[off + 8:] + b"\x00" * (end - len(mblock))
    else:
        src = mblock[off + 8:end]
    hcrc_calc0 = crc16(src, init=0)
    hcrc_calc1 = crc16(src, init=1)
    return {
        "off_in_mblock": off,
        "magic_hex":     f"{magic:08x}",
        "owner":         owner,
        "key":           key,
        "type":          type_,
        "version":       version,
        "length":        length,
        "value":         value,
        "slot_size":     slot_size,
        "hcrc_stored":   hcrc_stored,
        "hcrc_calc":     hcrc_calc0,
        "hcrc_calc_enc": hcrc_calc1,
        "hcrc_ok":       hcrc_stored in (hcrc_calc0, hcrc_calc1),
    }, slot_size


# ----------------------------------------------------------------------
# Mblock
# ----------------------------------------------------------------------

def parse_mblock(mblock, base=0):
    assert len(mblock) >= 0x60
    magic = struct.unpack("<I", mblock[0:4])[0]
    inner_crc_stored = struct.unpack("<I", mblock[4:8])[0] & 0xFFFF
    f08    = struct.unpack("<I", mblock[8:12])[0]
    marker = struct.unpack("<H", mblock[12:14])[0]
    records_bytes = struct.unpack("<I", mblock[24:28])[0]
    dcrc_stored = struct.unpack("<I", mblock[96:100])[0] & 0xFFFF
    # verify crcs
    inner_crc_calc = crc16(mblock[8:100], init=0)
    dcrc_calc = crc16(mblock[100:100 + records_bytes], init=0) if records_bytes <= len(mblock) - 100 else -1
    hdr = {
        "base":              base,
        "magic":             magic,
        "magic_ok":          magic in MBLOCK_MAGICS,
        "inner_crc_stored":  inner_crc_stored,
        "inner_crc_calc":    inner_crc_calc,
        "inner_crc_ok":      inner_crc_stored == inner_crc_calc,
        "f08":               f08,
        "marker":            marker,
        "marker_ok":         marker == 0x55AA,
        "records_bytes":     records_bytes,
        "dcrc_stored":       dcrc_stored,
        "dcrc_calc":         dcrc_calc,
        "dcrc_ok":           dcrc_stored == dcrc_calc,
    }
    recs = []
    off = 100
    while off < 100 + records_bytes and off < len(mblock):
        rec, slot = parse_record_at(mblock, off)
        if rec is None:
            break
        recs.append(rec)
        off += slot
    return hdr, recs


def repack_mblock(mblock_base, records):
    """Produce a 128 KiB mblock containing the given records (each is already a
    record bytes object produced by build_record). The result preserves
    mblock_base's static fields (magic, f08, marker, reserved) and updates:
      - records_bytes (mblock[+24])
      - inner_crc    (mblock[+4])
      - dcrc         (mblock[+96])
    plus of course the records area (mblock[+100..]).
    """
    mb = bytearray(MBLOCK_SIZE)
    # Copy stock header first
    mb[:100] = mblock_base[:100]
    # Build records area
    body = b"".join(records)
    if len(body) > MBLOCK_SIZE - 100:
        raise ValueError("records exceed mblock size")
    mb[100:100 + len(body)] = body
    # Fill tail with 0xFF (matches stock / erased NAND)
    for i in range(100 + len(body), MBLOCK_SIZE):
        mb[i] = 0xFF
    # Update records_bytes
    struct.pack_into("<I", mb, 24, len(body))
    # IMPORTANT: compute dcrc FIRST (mb[96:100] is INSIDE inner_crc's span mb[8:100]).
    struct.pack_into("<I", mb, 96, crc16(bytes(mb[100:100 + len(body)]), init=0))
    # Now recompute inner_crc (covers mblock[8:100] with its final content).
    struct.pack_into("<I", mb, 4, crc16(bytes(mb[8:100]), init=0))
    return bytes(mb)


# ----------------------------------------------------------------------
# CLI
# ----------------------------------------------------------------------

def _print_hdr(h):
    print(f"  magic         = 0x{h['magic']:08x}  {'OK' if h['magic_ok'] else 'BAD'}")
    print(f"  inner_crc     = st 0x{h['inner_crc_stored']:04x}  calc 0x{h['inner_crc_calc']:04x}  {'OK' if h['inner_crc_ok'] else 'BAD'}")
    print(f"  f08           = 0x{h['f08']:x}")
    print(f"  marker        = 0x{h['marker']:04x}  {'OK' if h['marker_ok'] else 'BAD'}")
    print(f"  records_bytes = 0x{h['records_bytes']:x}  ({h['records_bytes']})")
    print(f"  dcrc          = st 0x{h['dcrc_stored']:04x}  calc 0x{h['dcrc_calc']:04x}  {'OK' if h['dcrc_ok'] else 'BAD'}")

def _print_rec(r, base):
    print(f"  @0x{base + r['off_in_mblock']:x}  magic=0x{r['magic_hex']}  owner={r['owner']!r}  key={r['key']!r}")
    print(f"     type={r['type']}  version={r['version']}  length={r['length']}  slot={r['slot_size']}")
    print(f"     hcrc st=0x{r['hcrc_stored']:04x}  calc0=0x{r['hcrc_calc']:04x}  calc_enc=0x{r['hcrc_calc_enc']:04x}  {'OK' if r['hcrc_ok'] else 'BAD'}")

def cmd_parse(path):
    d = open(path, "rb").read()
    print(f"[+] {path}: {len(d)} bytes")
    misc = d[MISC_OFFSET:MISC_OFFSET + MISC_SIZE]
    for i, off in enumerate(range(0, MISC_SIZE, MBLOCK_SIZE)):
        mb = misc[off:off + MBLOCK_SIZE]
        if mb[:4] == b"\xff" * 4:
            continue
        hdr, recs = parse_mblock(mb, base=MISC_OFFSET + off)
        print(f"\n=== mblock {i} @ 0x{hdr['base']:x} ===")
        _print_hdr(hdr)
        print(f"  records: {len(recs)}")
        for r in recs:
            _print_rec(r, hdr['base'])

def cmd_build_console_okay(src_path, dst_path, version=1):
    """Add a debug:console='okay' record to the DB32 ("dynamic/writable")
    mblock pair at 0x140000 and 0x160000, alongside the existing ab-boot:param
    record U-Boot touches each boot.

    The EA51 mblock pair (0x100000, 0x120000) is left completely untouched —
    try4's log called those "static mblock" when we modified them. That family
    holds the signed rsa-am:rsa-key, which must not be moved or re-packed.
    """
    d = bytearray(open(src_path, "rb").read())
    # From disassembly of debug_console main() READ path at vaddr 0x11220:
    #   r3 = sp + 72 (buffer)   sp[0] = 64 (buffer size)
    #   bl 0x11b64  (param read: owner="debug", key="console", 0, buf, 64)
    # Then mode-0 prints:
    #   [+72] as u32 → "dconsole level :%c"   (low byte = log level, 0-8)
    #   [+76] as char* → "dconsole status:%s"
    # Mode-1 WRITE writes the same 64-byte buffer:
    #   [+72..75] = level u32
    #   [+76..79] = "okay" (bytes 'o','k','a','y')
    #   [+80..135] = zeros (memset 16B at +76, so null terminator is at +80)
    # So the stored value is 64 bytes: [level u32][status string zero-padded].
    value = bytearray(64)
    # level = 0 (default log level)  →  value[0..3] = 00 00 00 00
    # status string "okay" at offset 4..7, null terminator at 8
    value[4:8] = b"okay"
    # 0x12d38 disasm shows type=0 → memcpy with len=0 (r2 never set), so the
    # value never lands in the output buffer; only type!=0 actually copies.
    # Switch to type=1. Our 64-byte value is 16-byte aligned, so no AES
    # alignment errors like try4.
    new_rec = build_record(
        owner="debug",
        key="console",
        value=bytes(value),
        type_=1,
        version=version,
        magic=RECORD_MAGIC_DB32,
    )
    # U-Boot updates ab-boot:param (in mblocks 2/3) every boot — NAND erase
    # before write means mblocks 2/3 get fully rewritten. If we put our record
    # there, it gets erased next boot. Put it in mblocks 4 and 5 (unused in
    # stock), as DB32-family twins. These get initialized from a template
    # copied off the existing DB32 header in mblock 2 (magic, f08, marker etc).
    # Target DB32 mblocks 2 and 3 (where U-Boot's param_get_bymagic actually
    # looks, per the "find no [debug:console]param" pattern in try12). The
    # readback after try11 proved U-Boot preserves other records when it
    # rewrites ab-boot:param, so adding debug:console alongside is safe.
    MB2 = MISC_OFFSET + 2 * MBLOCK_SIZE        # 0x140000
    MB3 = MISC_OFFSET + 3 * MBLOCK_SIZE        # 0x160000
    for mb_i, MB in enumerate([MB2, MB3], start=2):
        mb_stock = bytes(d[MB:MB + MBLOCK_SIZE])
        hdr, recs = parse_mblock(mb_stock, base=MB)
        assert hdr['magic'] == MBLOCK_MAGIC_DB32
        # keep every existing record (notably ab-boot:param), add our new one
        existing = []
        off = 100
        for r in recs:
            existing.append(bytes(mb_stock[off:off + r['slot_size']]))
            off += r['slot_size']
        new_mb = repack_mblock(mb_stock, existing + [new_rec])
        d[MB:MB + MBLOCK_SIZE] = new_mb
        print(f"[+] rebuilt DB32 mblock {mb_i} @ 0x{MB:x} ({len(existing)+1} records)")
    open(dst_path, "wb").write(bytes(d))
    print(f"[+] wrote {dst_path}")
    print()
    cmd_parse(dst_path)


if __name__ == "__main__":
    if len(sys.argv) < 2:
        print(__doc__); sys.exit(1)
    cmd = sys.argv[1]
    if cmd == "parse":
        cmd_parse(sys.argv[2])
    elif cmd == "build-console-okay":
        src = sys.argv[2]; dst = sys.argv[3]
        version = int(sys.argv[4], 0) if len(sys.argv) > 4 else 1
        cmd_build_console_okay(src, dst, version)
    else:
        print("unknown command:", cmd); sys.exit(1)
