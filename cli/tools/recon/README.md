# recon

Tools for finding and reading the robot's debug UART while rooting — useful
before you have a shell, to confirm the SoC is booting and locate the console
pins. The shell scripts all `cd` to this folder first, so run them from
anywhere; the venv and `logs/` are created here.

## Setup

```sh
./setup_env.sh        # creates ./.venv with pyserial (for the serial scripts)
pip install opencv-python numpy   # only if you also use enhance.py
```

`setup_env.sh` installs only pyserial. `enhance.py` additionally needs OpenCV
(`cv2`) and NumPy — install those yourself if you need it.

## Scripts

- `diag.py` — measure the real byte-rate at several bauds; a live UART scales with baud, noise doesn't.
- `serial_listen.py` — decode and print a serial line while probing pins (`--port --baud --seconds`).
- `uart-monitor.py` — keep reconnecting to a USB-serial adapter and print everything at 115200 (watch a boot log).
- `capture.sh [baud] [secs]` — timed read-only capture on `/dev/ttyUSB0` (defaults 115200 / 20s); power-cycle the robot during the window.
- `bootcap.sh [baud] [secs] [label]` — raw capture to `logs/<label>_<baud>.bin` plus a readable-strings + printable-ratio summary; boot/wake the SoC during the window.
- `loopback.sh` — sanity-check your adapter (jumper its TX to RX; prints OK/FAIL).
- `enhance.py` — CLAHE / flat-field enhancer for reading the flash chip's part markings.

All of these assume the adapter enumerates as `/dev/ttyUSB0` (edit the scripts if yours differs).
