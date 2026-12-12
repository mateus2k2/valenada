#!/usr/bin/env node
'use strict';
/*
 * b108gl-root — produce a rooted Xiaomi S20+ (xiaomi.vacuum.b108gl) NAND image
 * by injecting a debug-console param into the writable "misc" partition. This
 * opens SSH (22) and ADB (5555) on the LAN at boot. Reversible by reflashing
 * the stock misc. Does NOT touch the signed rootfs, bootloader, or EA51 blocks.
 */

const fs = require('fs');
const path = require('path');
const misc = require('./misc');

const EXPECTED_SIZE = 256 * 1024 * 1024; // full 256 MiB dump

function die(msg) {
  process.stderr.write(`error: ${msg}\n`);
  process.exit(1);
}

function readDump(file) {
  if (!fs.existsSync(file)) die(`no such file: ${file}`);
  const buf = fs.readFileSync(file);
  if (buf.length < misc.MISC_OFFSET + misc.MISC_SIZE) {
    die(`file too small (${buf.length} bytes) — need at least a full misc partition`);
  }
  if (buf.length !== EXPECTED_SIZE) {
    process.stderr.write(
      `warning: dump is ${buf.length} bytes, not the expected ${EXPECTED_SIZE} (256 MiB). ` +
        `Continuing — the misc partition at 0x${misc.MISC_OFFSET.toString(16)} is what matters.\n`
    );
  }
  return buf;
}

function ok(b) {
  return b ? 'OK' : 'BAD';
}

function printParse(dump) {
  const blocks = misc.parseImage(dump);
  if (blocks.length === 0) {
    process.stdout.write('no non-empty mblocks found in the misc partition\n');
    return blocks;
  }
  for (const { index, hdr, recs } of blocks) {
    const fam = hdr.magic === misc.MBLOCK_MAGIC_EA51 ? 'EA51' : hdr.magic === misc.MBLOCK_MAGIC_DB32 ? 'DB32' : '????';
    process.stdout.write(
      `\n=== mblock ${index} @ 0x${hdr.base.toString(16)} ${fam} ` +
        `inner_crc=${ok(hdr.innerCrcOk)} dcrc=${ok(hdr.dcrcOk)} recs=${recs.length} ===\n`
    );
    for (const r of recs) {
      process.stdout.write(
        `  owner=${JSON.stringify(r.owner)} key=${JSON.stringify(r.key)} ` +
          `type=${r.type} len=${r.length} hcrc=${ok(r.hcrcOk)}\n`
      );
    }
  }
  return blocks;
}

function hasConsoleOkay(blocks) {
  for (const { recs } of blocks) {
    for (const r of recs) {
      if (r.owner === 'debug' && r.key === 'console' && r.hcrcOk && r.value.includes(Buffer.from('okay'))) {
        return true;
      }
    }
  }
  return false;
}

function allCrcsOk(blocks) {
  return blocks.every((b) => b.hdr.innerCrcOk && b.hdr.dcrcOk && b.recs.every((r) => r.hcrcOk));
}

function cmdParse(args) {
  if (!args[0]) die('usage: valenada b108gl parse <dump.bin>');
  printParse(readDump(args[0]));
}

function cmdBuild(args) {
  const [srcPath, dstPath, versionArg] = args;
  if (!srcPath || !dstPath) die('usage: valenada b108gl build <stock_dump.bin> <rooted_dump.bin> [version]');
  if (fs.existsSync(dstPath)) die(`refusing to overwrite existing ${dstPath} (delete it first)`);
  const version = versionArg ? parseInt(versionArg, 10) : 1;
  const src = readDump(srcPath);

  const before = misc.parseImage(src);
  if (hasConsoleOkay(before)) {
    process.stderr.write('note: the source already has a debug:console record — writing a fresh copy anyway.\n');
  }

  const { patched, touched } = misc.buildConsoleOkay(src, version);
  for (const t of touched) {
    process.stdout.write(`[+] rebuilt DB32 mblock ${t.index} @ 0x${t.base.toString(16)} (${t.records} records)\n`);
  }
  fs.writeFileSync(dstPath, patched);
  process.stdout.write(`[+] wrote ${dstPath} (${patched.length} bytes)\n`);

  // Re-parse the output and self-check.
  const after = printParse(patched);
  const crcs = allCrcsOk(after);
  const console_ = hasConsoleOkay(after);
  process.stdout.write(`\nself-check: all CRCs ${ok(crcs)}, debug:console present ${console_ ? 'yes' : 'NO'}\n`);
  if (!crcs || !console_) die('output failed self-check — do NOT flash this image');
  process.stdout.write('\nDone. Flash this back (erase-before-write), read it back, and verify byte-for-byte.\n');
}

function usage() {
  process.stdout.write(
    `valenada b108gl — root a Xiaomi S20+ (xiaomi.vacuum.b108gl) NAND dump\n\n` +
      `Usage:\n` +
      `  valenada b108gl build <stock_dump.bin> <rooted_dump.bin> [version]\n` +
      `      Inject debug:console="okay" into the misc partition and write the\n` +
      `      rooted image. Self-checks the result before finishing.\n\n` +
      `  valenada b108gl parse <dump.bin>\n` +
      `      Dump and validate every misc mblock + record (CRC checks).\n\n` +
      `Always keep your stock dump. This patch is reverted by reflashing the\n` +
      `stock misc partition. Never rebuild/re-sign the rootfs.\n`
  );
}

function main(argv) {
  const [cmd, ...rest] = argv;
  switch (cmd) {
    case 'build':
    case 'build-console-okay':
      return cmdBuild(rest);
    case 'parse':
      return cmdParse(rest);
    case undefined:
    case '-h':
    case '--help':
    case 'help':
      return usage();
    default:
      die(`unknown command: ${cmd} (try --help)`);
  }
}

if (require.main === module) main(process.argv.slice(2));

module.exports = { main };
