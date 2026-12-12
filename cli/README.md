# cli/

Per-robot **rooting and image tooling** for Valenada. Pure Node (zero deps for
the core), with a per-model layout so other robots can be added without touching
the shared entry point.

Full background — why the root works, the flashing/hardware side, first boot —
is in the wiki: **[CLI](https://github.com/mateus2k2/valenada/wiki/CLI)** and
**[Rooting the S20+](https://github.com/mateus2k2/valenada/wiki/Rooting-the-S20-Plus)**.

## Layout

```
cli/
  bin/valenada.js      entry point — `valenada <model> <command> …`
  robots/
    b108gl/            Xiaomi Robot Vacuum S20+
      root.js          parse / build a rooted NAND dump (misc-partition injection)
      misc.js          misc-partition codec (CRC-16/BUYPASS, parse, repack, inject)
      misc_toolkit.py  original Python reference (byte-identical output)
      test.js          self-tests (CRC vectors, round-trip)
  tools/               shared, robot-agnostic host utilities
    flashing/          SNANDer restore script + NAND-recovery notes
    recon/             UART capture / loopback / diagnostics
    token/             per-device miio token extractor
```

Adding a robot = a new `robots/<model>/root.js` exporting `main(argv)`.

## Use

```sh
# inspect a stock dump (validates every misc mblock + record)
node bin/valenada.js b108gl parse stock_dump.bin

# produce the rooted image (self-checks before finishing)
node bin/valenada.js b108gl build stock_dump.bin rooted_dump.bin

# or install globally so `valenada` is on PATH
npm install -g .
valenada b108gl build stock_dump.bin rooted_dump.bin
```

`build` refuses to overwrite its output, re-parses the image it wrote, and aborts
if any CRC is wrong or the console record didn't land — so a bad image never
reaches your flasher. Then flash `rooted_dump.bin` back (erase-before-write) and
verify byte-for-byte — see [`tools/flashing/`](tools/flashing).

> ⚠️ Hardware root: you dump and reflash the NAND yourself with a programmer.
> Keep your stock dump — it's your only way back.
