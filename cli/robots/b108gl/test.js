'use strict';
// Self-contained tests — no NAND dump needed. Run: node test/misc.test.js
const assert = require('assert');
const m = require('../lib/misc');

let pass = 0;
function t(name, fn) {
  try {
    fn();
    pass++;
    console.log('ok   - ' + name);
  } catch (e) {
    console.error('FAIL - ' + name + '\n       ' + e.message);
    process.exitCode = 1;
  }
}

// CRC-16/BUYPASS check value for "123456789" is 0xFEE8.
t('crc16 check vector', () => {
  assert.strictEqual(m.crc16(Buffer.from('123456789', 'ascii')), 0xfee8);
});

t('buildRecord round-trips and validates', () => {
  const val = Buffer.alloc(64);
  val.write('okay', 4);
  const rec = m.buildRecord('debug', 'console', val, {
    type: 1,
    version: 1,
    magic: m.RECORD_MAGIC_DB32,
  });
  const { record, slotSize } = m.parseRecordAt(rec, 0);
  assert.strictEqual(slotSize, 136 + 64);
  assert.strictEqual(record.owner, 'debug');
  assert.strictEqual(record.key, 'console');
  assert.strictEqual(record.type, 1);
  assert.ok(record.hcrcOk, 'record hcrc should validate');
  assert.ok(record.value.includes(Buffer.from('okay')), 'value carries "okay"');
});

t('repackMblock produces valid CRCs', () => {
  const base = Buffer.alloc(m.MBLOCK_SIZE);
  base.writeUInt32LE(m.MBLOCK_MAGIC_DB32 >>> 0, 0);
  base.writeUInt16LE(0x55aa, 12);
  const rec = m.buildRecord('ab-boot', 'param', Buffer.alloc(32), {
    type: 0,
    magic: m.RECORD_MAGIC_DB32,
  });
  const mb = m.repackMblock(base, [rec]);
  const { hdr, recs } = m.parseMblock(mb, 0x140000);
  assert.ok(hdr.magicOk && hdr.innerCrcOk && hdr.dcrcOk, 'mblock CRCs valid');
  assert.strictEqual(recs.length, 1);
  assert.ok(recs[0].hcrcOk);
});

t('buildConsoleOkay injects into both DB32 mblocks only', () => {
  const dump = Buffer.alloc(m.MISC_OFFSET + m.MISC_SIZE);
  const mkBlock = (i, magic, recs) => {
    const base = Buffer.alloc(m.MBLOCK_SIZE);
    base.writeUInt32LE(magic >>> 0, 0);
    base.writeUInt16LE(0x55aa, 12);
    m.repackMblock(base, recs).copy(dump, m.MISC_OFFSET + i * m.MBLOCK_SIZE);
  };
  // Two signed EA51 blocks (left untouched) and two writable DB32 blocks.
  mkBlock(0, m.MBLOCK_MAGIC_EA51, []);
  mkBlock(1, m.MBLOCK_MAGIC_EA51, []);
  const paramRec = m.buildRecord('ab-boot', 'param', Buffer.alloc(32), {
    type: 0,
    magic: m.RECORD_MAGIC_DB32,
  });
  mkBlock(2, m.MBLOCK_MAGIC_DB32, [paramRec]);
  mkBlock(3, m.MBLOCK_MAGIC_DB32, [paramRec]);

  const before = Buffer.from(dump);
  const { patched, touched } = m.buildConsoleOkay(dump);
  assert.strictEqual(touched.length, 2);

  // EA51 blocks (0,1) must be byte-identical; DB32 blocks (2,3) must change.
  const blk = (buf, i) => buf.subarray(m.MISC_OFFSET + i * m.MBLOCK_SIZE, m.MISC_OFFSET + (i + 1) * m.MBLOCK_SIZE);
  assert.ok(blk(before, 0).equals(blk(patched, 0)), 'EA51 block 0 untouched');
  assert.ok(blk(before, 1).equals(blk(patched, 1)), 'EA51 block 1 untouched');
  assert.ok(!blk(before, 2).equals(blk(patched, 2)), 'DB32 block 2 changed');

  let found = false;
  let allOk = true;
  for (const b of m.parseImage(patched)) {
    if (!b.hdr.innerCrcOk || !b.hdr.dcrcOk) allOk = false;
    for (const r of b.recs) {
      if (!r.hcrcOk) allOk = false;
      if (r.owner === 'debug' && r.key === 'console') found = true;
    }
  }
  assert.ok(found, 'debug:console present after patch');
  assert.ok(allOk, 'every mblock + record CRC valid after patch');
});

console.log(`\n${pass} passed`);
