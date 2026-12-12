#!/usr/bin/env python3
"""Raw UART diagnostic: measure true byte-rate and content at several bauds.

Reads RAW bytes (no decoding), ~3s per baud, caps memory, and reports:
 - bytes/sec (scales with baud for a real UART; constant => noise/non-UART)
 - printable ASCII ratio
 - top byte values (0x00/0xFF dominance => floating/noise)
 - a short readable preview if any
"""
import collections
import sys
import time

import serial

BAUDS = [115200, 230400, 460800, 921600, 1500000, 2000000, 3000000]
SECONDS = 3.0
CAP = 400_000  # stop reading after this many bytes per baud


def test(port: str, baud: int):
    try:
        ser = serial.Serial(port, baud, timeout=0.2)
    except Exception as e:  # noqa: BLE001
        return f"{baud:>8}: open error: {e}"
    buf = bytearray()
    end = time.time() + SECONDS
    t0 = time.time()
    while time.time() < end and len(buf) < CAP:
        chunk = ser.read(8192)
        if chunk:
            buf.extend(chunk)
    dt = time.time() - t0
    ser.close()
    n = len(buf)
    rate = n / dt if dt else 0
    if n == 0:
        return f"{baud:>8}: SILENT (0 bytes)"
    printable = sum(1 for b in buf if 9 <= b <= 13 or 32 <= b <= 126)
    pr = printable / n
    hist = collections.Counter(buf).most_common(3)
    histstr = " ".join(f"0x{v:02x}:{c*100//n}%" for v, c in hist)
    # readable preview
    txt = bytes(b if (9 <= b <= 13 or 32 <= b <= 126) else 0x2e for b in buf[:400])
    preview = txt.decode("ascii", "replace").replace("\r", "")
    hint = ""
    if pr > 0.85:
        hint = "  <== LOOKS LIKE TEXT (real console at this baud)"
    elif hist[0][1] / n > 0.4:
        hint = "  (dominated by one byte -> floating/noise/non-UART)"
    return (f"{baud:>8}: {n:>7} bytes  {rate:>8.0f} B/s  printable={pr:5.0%}  "
            f"top[{histstr}]{hint}\n            preview: {preview[:120]!r}")


def main():
    port = sys.argv[1] if len(sys.argv) > 1 else "/dev/ttyUSB0"
    print(f"# raw diagnostic on {port}\n# real UART: B/s roughly = baud/10. constant B/s across bauds => not a clean UART\n")
    for b in BAUDS:
        print(test(port, b))
        sys.stdout.flush()


if __name__ == "__main__":
    main()
