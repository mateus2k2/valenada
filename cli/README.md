# b108gl-root

A small Node CLI that turns a stock Xiaomi S20+ (`xiaomi.vacuum.b108gl`) NAND
dump into a **rooted** one. It injects a single `debug:console = "okay"` param
record into the writable `misc` partition, which makes the firmware open SSH (22)
and ADB (5555) on the LAN at every boot.

- No rootfs changes, no re-signing, no bootloader bypass.
- Reversible — reflash the stock `misc` to undo it.
- Pure Node, zero dependencies.

This is the whole root method in one tool. For the full story (why it works, the
hardware/flashing side, first boot), see the wiki:
[Rooting the S20+](https://github.com/mateus2k2/valenada/wiki/Rooting-the-S20-Plus).

> ⚠️ Hardware root. You still have to dump and reflash the NAND yourself with a
> programmer. Keep your stock dump — it's your only way back. Confirmed on SoC
> AM890, firmware `0208`; other revisions may differ.

## Use

```sh
# inspect a dump (validates every misc mblock + record)
node bin/b108gl-root.js parse stock_dump.bin

# produce the rooted image (self-checks before finishing)
node bin/b108gl-root.js build stock_dump.bin rooted_dump.bin
```

Or install it so `b108gl-root` is on your PATH:

```sh
npm install -g .
b108gl-root build stock_dump.bin rooted_dump.bin
```

`build` refuses to overwrite an existing output, re-parses the image it wrote,
and aborts if any CRC is wrong or the console record didn't land — so a bad
image never reaches your flasher. Then flash `rooted_dump.bin` back
(erase-before-write), read it back, and verify byte-for-byte — see
[`flashing/`](./flashing) for a SNANDer restore script that does exactly that.

## How it works

The `misc` partition (offset `0x100000`, 1 MiB) holds param records in two
families: **EA51** (signed — left untouched) and **DB32** (writable). The tool
adds one DB32 record, `owner="debug" key="console"`, value `"okay"`, to both
writable mblocks and recomputes the CRCs (CRC-16/BUYPASS). The one non-obvious
bit: the record `type` must be `1` — `type 0` hits a firmware memcpy bug and the
value never lands.

Byte layout and the reverse-engineering notes are in
[`misc_toolkit.py`](./misc_toolkit.py), the original Python reference this CLI is
a port of. Both produce identical images.

## Layout

```
cli/
  bin/b108gl-root.js   CLI entry (parse / build)
  lib/misc.js          misc-partition codec (CRC, parse, repack, inject)
  test/misc.test.js    self-tests (CRC vectors, round-trip)
  misc_toolkit.py      original Python reference (byte-identical output)
  flashing/            SNANDer restore script + NAND-recovery notes
```
