#!/usr/bin/env python3
"""Serial listener for UART hunting on the robot debug header.

Usage:
  python serial_listen.py --port /dev/ttyUSB0 --baud 115200
  python serial_listen.py --port /dev/ttyUSB0 --sweep      # try common bauds

Listens read-only (we never transmit), shows decoded text plus a stats line
so we can tell: readable log (found TX) vs garbage (wrong baud) vs silence.
"""
import argparse
import sys
import time

import serial

COMMON_BAUDS = [115200, 1500000, 921600, 57600, 38400, 250000, 9600, 460800]


def printable_ratio(data: bytes) -> float:
    if not data:
        return 0.0
    ok = sum(1 for b in data if 9 <= b <= 13 or 32 <= b <= 126)
    return ok / len(data)


def listen(port: str, baud: float, seconds: float, quiet: bool = False) -> bytes:
    with serial.Serial(port, baud, timeout=0.2) as ser:
        buf = bytearray()
        end = time.time() + seconds
        while time.time() < end:
            chunk = ser.read(4096)
            if chunk:
                buf.extend(chunk)
                if not quiet:
                    sys.stdout.write(chunk.decode("utf-8", errors="replace"))
                    sys.stdout.flush()
        return bytes(buf)


def sweep(port: str, seconds: float) -> None:
    print(f"[sweep] power-cycle the robot now; trying bauds on {port}\n")
    best = (0.0, None, b"")
    for baud in COMMON_BAUDS:
        print(f"\n===== trying {baud} baud for {seconds:.0f}s =====")
        try:
            data = listen(port, baud, seconds, quiet=True)
        except serial.SerialException as e:
            print(f"  error: {e}")
            continue
        ratio = printable_ratio(data)
        print(f"  got {len(data)} bytes, printable={ratio:.0%}")
        if data:
            preview = data[:200].decode("utf-8", errors="replace").replace("\r", "")
            print(f"  preview: {preview!r}")
        if ratio * len(data) > best[0] * len(best[2]) or (data and best[1] is None):
            best = (ratio, baud, data)
    print("\n================ SWEEP RESULT ================")
    if best[1] is None:
        print("No data on any baud. This pin is probably NOT TX. Move RX to the next pin.")
    else:
        print(f"Best candidate: {best[1]} baud (printable {best[0]:.0%}).")
        if best[0] > 0.8:
            print(">>> Looks like a real boot log. That pin is the robot TX.")
        elif best[2]:
            print(">>> Bytes seen but not clean text. Could be TX at an odd baud, or noise.")


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", default="/dev/ttyUSB0")
    ap.add_argument("--baud", type=int, default=115200)
    ap.add_argument("--sweep", action="store_true")
    ap.add_argument("--seconds", type=float, default=8.0)
    args = ap.parse_args()

    if args.sweep:
        sweep(args.port, args.seconds)
    else:
        print(f"[listen] {args.port} @ {args.baud} baud. Power-cycle the robot. Ctrl+C to stop.\n")
        try:
            while True:
                listen(args.port, args.baud, 3600)
        except KeyboardInterrupt:
            print("\n[stopped]")


if __name__ == "__main__":
    main()
