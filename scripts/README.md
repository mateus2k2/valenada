# scripts

Research and bring-up helpers from rooting and reverse-engineering the S20+.
These are dev tools — for the rooting tool itself, see [`../cli`](../cli).

## UART / serial recon

Finding and reading the robot's debug UART.

- `setup_env.sh` — create the local Python venv (pyserial, opencv) the rest use.
- `diag.py` — measure the real byte-rate at several bauds to tell a live UART from noise.
- `serial_listen.py` — decode and print a serial line while you probe pins.
- `capture.sh` / `bootcap.sh` — timed raw capture on `/dev/ttyUSB0`; boot or wake the SoC during the window.
- `loopback.sh` — sanity-check your USB-serial adapter (jumper its TX to RX first).

## Tokens

- `token_extractor/` — decrypt a Xiaomi cloud/miio token (Python; see `requirements.txt`). Only needed for the cloud-token control path, not for the local loopback daemon.

## Imaging

- `enhance.py` — CLAHE / flat-field enhancer used to read the flash chip's part markings and camera frames.

## `snander/` (gitignored)

Not in git — it holds the Windows flashing binaries (`SNANDer.exe`, `zadig.exe`),
personal NAND dumps, and an extracted copy of the stock rootfs (`build_mod/`,
plus `build_modified.sh`, an abandoned rootfs-modification root attempt — the
recommended method doesn't touch the rootfs). The useful, shareable parts (the
restore script and the recovery writeup) were moved to
[`../cli/flashing`](../cli/flashing).
