#!/usr/bin/env node
// Valenada CLI — per-robot rooting / image tooling.
//
//   valenada <model> <command> [args...]
//
// Each supported robot is a folder under cli/robots/<model>/ exporting a
// root.js with a `main(argv)` entry (e.g. `parse`, `build`). Example:
//
//   valenada b108gl build stock_dump.bin rooted_dump.bin
//   valenada b108gl parse dump.bin
//
// Adding a robot = drop in cli/robots/<model>/root.js — nothing here changes.

'use strict';
const fs = require('fs');
const path = require('path');

const robotsDir = path.join(__dirname, '..', 'robots');

function listModels() {
  try {
    return fs
      .readdirSync(robotsDir)
      .filter((d) => fs.existsSync(path.join(robotsDir, d, 'root.js')));
  } catch {
    return [];
  }
}

function usage() {
  process.stdout.write(
    'valenada — per-robot rooting / image tooling\n\n' +
      'Usage:\n  valenada <model> <command> [args...]\n\n' +
      `Models: ${listModels().join(', ') || '(none found)'}\n` +
      'Run  valenada <model> --help  for a model\'s commands.\n'
  );
}

const [model, ...rest] = process.argv.slice(2);

if (!model || ['-h', '--help', 'help'].includes(model)) {
  usage();
  process.exit(0);
}

const entry = path.join(robotsDir, model, 'root.js');
if (!fs.existsSync(entry)) {
  process.stderr.write(`unknown model: ${model}\n\n`);
  usage();
  process.exit(1);
}

require(entry).main(rest);
