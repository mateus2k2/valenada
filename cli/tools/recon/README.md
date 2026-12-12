# recon

Tools for finding and reading the robot's debug UART while rooting — useful
before you have a shell, to confirm the SoC is booting and locate the console
pins.

- `setup_env.sh` — create the Python venv (pyserial, opencv) these use.
- `diag.py` — measure the real byte-rate at several bauds; a live UART scales with baud, noise doesn't.
- `serial_listen.py` — decode and print a serial line while probing pins.
- `uart-monitor.py` — keep reconnecting to a USB-serial adapter and print everything at 115200 (watch a boot log).
- `capture.sh` / `bootcap.sh` — timed raw capture on `/dev/ttyUSB0`; boot or wake the SoC during the window.
- `loopback.sh` — sanity-check your adapter (jumper its TX to RX).
- `enhance.py` — CLAHE / flat-field enhancer for reading the flash chip's part markings.

Some scripts have a hardcoded path to the old repo root — adjust if you move them.
