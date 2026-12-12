# flashing

Writing a (rooted) NAND image back with SNANDer and a CH341A/CH347. Use these
after building the rooted image with the [CLI](../README.md).

- **`restore-nand.ps1`** — writes a full image in 1 MiB verified pieces (erase →
  write → read back), skipping pieces that already match and recovering from the
  CH341A's frequent link drops. Run it from the folder that has `SNANDer.exe`.
- **`detect-loop.ps1`** — polls SNANDer once a second while you seat the chip
  clip, so you can tell when the NAND is actually detected.
- **`NAND-recovery-report.md`** — what goes wrong flashing this chip (ECC errors
  from writing without erasing first, 5 V-vs-3.3 V link instability) and how to
  recover a wedged programmer.

You supply `SNANDer.exe` (the Droid-MAX fork, ≥ 1.7.9) and Zadig yourself — see
the [wiki](https://github.com/mateus2k2/valenada/wiki/Rooting-the-S20-Plus).
