'use strict';
/*
 * Parse / author the Xiaomi AM890 "misc" partition param records.
 *
 * Port of misc_toolkit.py. Offsets and CRC confirmed by disassembling
 * debug_console: param_get_bymagic @0x12fe0, validator @0x12968,
 * CRC table builder @0x176c8. CRC = CRC-16/BUYPASS.
 */

const MISC_OFFSET = 0x100000; // misc partition start in a full 256 MiB dump
const MISC_SIZE = 0x100000; // 1 MiB
const MBLOCK_SIZE = 0x20000; // 128 KiB per mblock
const MBLOCK_MAGIC_EA51 = 0xea51869c; // static/signed family — never modify
const MBLOCK_MAGIC_DB32 = 0xdb327564; // dynamic/writable family
const MBLOCK_MAGICS = [MBLOCK_MAGIC_EA51, MBLOCK_MAGIC_DB32];
const RECORD_MAGIC_EA51 = 0xea512935;
const RECORD_MAGIC_DB32 = 0xdb322935;
const RECORD_MAGICS = [RECORD_MAGIC_EA51, RECORD_MAGIC_DB32];
const RECORD_HDR = 136;

// --- CRC-16/BUYPASS: poly 0x8005, non-reflected, init 0, xorout 0 ---
let _tbl = null;
function crcTable() {
  if (_tbl) return _tbl;
  _tbl = new Uint16Array(256);
  for (let i = 0; i < 256; i++) {
    let c = (i << 8) & 0xffff;
    for (let j = 0; j < 8; j++) {
      c = ((c << 1) ^ (c & 0x8000 ? 0x8005 : 0)) & 0xffff;
    }
    _tbl[i] = c;
  }
  return _tbl;
}

function crc16(data, init = 0) {
  const t = crcTable();
  let crc = init & 0xffff;
  for (let i = 0; i < data.length; i++) {
    crc = (t[((crc >> 8) ^ data[i]) & 0xff] ^ ((crc << 8) & 0xffff)) & 0xffff;
  }
  return crc;
}

/** Build one param record. `value` is a Buffer. */
function buildRecord(owner, key, value, opts = {}) {
  const {
    type = 1,
    version = 1,
    encrypted = false,
    magic = RECORD_MAGIC_EA51,
    field56 = 0,
  } = opts;
  const ownerB = Buffer.from(owner, 'ascii');
  const keyB = Buffer.from(key, 'ascii');
  if (ownerB.length > 16 || keyB.length > 16) {
    throw new Error('owner/key must be <= 16 bytes each');
  }
  const slotSize = RECORD_HDR + value.length;
  const rec = Buffer.alloc(slotSize);
  rec.writeUInt32LE(magic >>> 0, 0);
  ownerB.copy(rec, 8);
  keyB.copy(rec, 24);
  rec.writeUInt32LE(field56 >>> 0, 56);
  rec.writeUInt32LE(type >>> 0, 60); // MUST be 1 (type 0 triggers a firmware memcpy bug)
  rec.writeUInt32LE(version >>> 0, 64);
  rec.writeUInt32LE(value.length >>> 0, 68);
  value.copy(rec, RECORD_HDR);
  const crcLen = value.length + 128;
  let src;
  if (crcLen > slotSize - 8) {
    src = Buffer.concat([rec.subarray(8), Buffer.alloc(crcLen - (slotSize - 8))]).subarray(0, crcLen);
  } else {
    src = rec.subarray(8, 8 + crcLen);
  }
  rec.writeUInt32LE(crc16(src, encrypted ? 1 : 0), 4);
  return rec;
}

function parseRecordAt(mblock, off) {
  const magic = mblock.readUInt32LE(off);
  if (!RECORD_MAGICS.includes(magic)) return { record: null, slotSize: 0 };
  const hcrcStored = mblock.readUInt32LE(off + 4) & 0xffff;
  const owner = mblock.subarray(off + 8, off + 24).toString('latin1').replace(/\0+$/, '');
  const key = mblock.subarray(off + 24, off + 40).toString('latin1').replace(/\0+$/, '');
  const type = mblock.readUInt32LE(off + 60);
  const version = mblock.readUInt32LE(off + 64);
  const length = mblock.readUInt32LE(off + 68);
  const slotSize = RECORD_HDR + length;
  const crcLen = length + 128;
  const end = off + 8 + crcLen;
  let src;
  if (end > mblock.length) {
    src = Buffer.concat([mblock.subarray(off + 8), Buffer.alloc(end - mblock.length)]);
  } else {
    src = mblock.subarray(off + 8, end);
  }
  const c0 = crc16(src, 0);
  const c1 = crc16(src, 1);
  return {
    record: {
      offInMblock: off,
      magicHex: magic.toString(16).padStart(8, '0'),
      owner,
      key,
      type,
      version,
      length,
      value: mblock.subarray(off + RECORD_HDR, off + RECORD_HDR + length),
      slotSize,
      hcrcStored,
      hcrcOk: hcrcStored === c0 || hcrcStored === c1,
    },
    slotSize,
  };
}

function parseMblock(mblock, base = 0) {
  const magic = mblock.readUInt32LE(0);
  const innerCrcStored = mblock.readUInt32LE(4) & 0xffff;
  const recordsBytes = mblock.readUInt32LE(24);
  const dcrcStored = mblock.readUInt32LE(96) & 0xffff;
  const innerCrcCalc = crc16(mblock.subarray(8, 100), 0);
  const dcrcCalc =
    recordsBytes <= mblock.length - 100 ? crc16(mblock.subarray(100, 100 + recordsBytes), 0) : -1;
  const hdr = {
    base,
    magic,
    magicOk: MBLOCK_MAGICS.includes(magic),
    innerCrcStored,
    innerCrcCalc,
    innerCrcOk: innerCrcStored === innerCrcCalc,
    marker: mblock.readUInt16LE(12),
    recordsBytes,
    dcrcStored,
    dcrcCalc,
    dcrcOk: dcrcStored === dcrcCalc,
  };
  const recs = [];
  let off = 100;
  while (off < 100 + recordsBytes && off < mblock.length) {
    const { record, slotSize } = parseRecordAt(mblock, off);
    if (record === null) break;
    recs.push(record);
    off += slotSize;
  }
  return { hdr, recs };
}

function repackMblock(mblockBase, records) {
  const mb = Buffer.alloc(MBLOCK_SIZE, 0x00);
  mblockBase.subarray(0, 100).copy(mb, 0);
  const body = Buffer.concat(records);
  if (body.length > MBLOCK_SIZE - 100) throw new Error('records exceed mblock size');
  body.copy(mb, 100);
  mb.fill(0xff, 100 + body.length, MBLOCK_SIZE);
  mb.writeUInt32LE(body.length >>> 0, 24);
  mb.writeUInt32LE(crc16(mb.subarray(100, 100 + body.length), 0), 96); // dcrc FIRST
  mb.writeUInt32LE(crc16(mb.subarray(8, 100), 0), 4); // then inner_crc
  return mb;
}

/** Parse every non-empty mblock of a full dump's misc partition. */
function parseImage(dump) {
  const misc = dump.subarray(MISC_OFFSET, MISC_OFFSET + MISC_SIZE);
  const blocks = [];
  for (let i = 0, off = 0; off < MISC_SIZE; i++, off += MBLOCK_SIZE) {
    const mb = misc.subarray(off, off + MBLOCK_SIZE);
    if (mb[0] === 0xff && mb[1] === 0xff && mb[2] === 0xff && mb[3] === 0xff) continue;
    const { hdr, recs } = parseMblock(mb, MISC_OFFSET + off);
    blocks.push({ index: i, hdr, recs });
  }
  return blocks;
}

/**
 * Inject a `debug:console = "okay"` record into both writable DB32 mblocks,
 * leaving the signed EA51 mblocks untouched. Returns a new patched Buffer.
 */
function buildConsoleOkay(src, version = 1) {
  const d = Buffer.from(src); // copy
  const value = Buffer.alloc(64);
  value.write('okay', 4, 'ascii'); // [level u32 = 0]["okay" ...]
  const newRec = buildRecord('debug', 'console', value, {
    type: 1,
    version,
    magic: RECORD_MAGIC_DB32,
  });
  const touched = [];
  for (const mbI of [2, 3]) {
    const MB = MISC_OFFSET + mbI * MBLOCK_SIZE;
    const mbStock = d.subarray(MB, MB + MBLOCK_SIZE);
    const { hdr, recs } = parseMblock(mbStock, MB);
    if (hdr.magic !== MBLOCK_MAGIC_DB32) {
      throw new Error(`mblock ${mbI} @ 0x${MB.toString(16)} is not DB32 (magic 0x${hdr.magic.toString(16)})`);
    }
    const existing = [];
    let off = 100;
    for (const r of recs) {
      existing.push(Buffer.from(mbStock.subarray(off, off + r.slotSize)));
      off += r.slotSize;
    }
    repackMblock(mbStock, existing.concat([newRec])).copy(d, MB);
    touched.push({ index: mbI, base: MB, records: existing.length + 1 });
  }
  return { patched: d, touched };
}

module.exports = {
  MISC_OFFSET,
  MISC_SIZE,
  MBLOCK_SIZE,
  MBLOCK_MAGIC_EA51,
  MBLOCK_MAGIC_DB32,
  RECORD_MAGIC_DB32,
  crc16,
  buildRecord,
  parseRecordAt,
  parseMblock,
  repackMblock,
  parseImage,
  buildConsoleOkay,
};
