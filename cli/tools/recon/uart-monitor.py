#!/usr/bin/env python3
"""
uart-monitor.py - keep waiting for a USB-serial adapter and print everything it
receives at 115200 8N1. Built for watching a robot boot log on UART1 (ttyS1,
pins PG10/PG11, 3.3 V).

- Auto-finds /dev/ttyUSB* or /dev/ttyACM* (pass a device as arg 1 to force one).
- Reconnects by itself if the adapter is unplugged/replugged or appears later.
- Streams raw bytes to the screen AND appends them to uart-boot.log next to this
  file, so you can paste the captured boot log afterwards.

Pure Python stdlib (Linux/WSL only) - no pip install needed.

Run in a WSL terminal:
    python3 uart-monitor.py
    python3 uart-monitor.py /dev/ttyUSB0      # force a specific device
    python3 uart-monitor.py /dev/ttyUSB0 9600 # force device + baud

Wiring (read-only is safe): robot TX -> adapter RX, robot GND -> adapter GND.
Leave the adapter's TX disconnected unless you want to type into a shell.
Ctrl+C to quit.
"""
import os, sys, time, glob, termios, select, errno, datetime

LOG = os.path.join(os.path.dirname(os.path.abspath(__file__)), "uart-boot.log")

BAUDS = {
    1200: termios.B1200, 2400: termios.B2400, 4800: termios.B4800,
    9600: termios.B9600, 19200: termios.B19200, 38400: termios.B38400,
    57600: termios.B57600, 115200: termios.B115200, 230400: termios.B230400,
}

def find_port(preferred):
    if preferred:
        return preferred if os.path.exists(preferred) else None
    ports = sorted(glob.glob("/dev/ttyUSB*") + glob.glob("/dev/ttyACM*"))
    return ports[0] if ports else None

def configure(fd, baud):
    a = termios.tcgetattr(fd)
    a[0] = termios.IGNPAR                                  # iflag: ignore parity, no xlate
    a[1] = 0                                               # oflag: raw
    a[2] = termios.CS8 | termios.CREAD | termios.CLOCAL    # cflag: 8N1, receiver on, no modem ctl
    a[3] = 0                                               # lflag: no echo/canonical/signals
    a[4] = baud                                            # ispeed
    a[5] = baud                                            # ospeed
    a[6][termios.VMIN] = 0
    a[6][termios.VTIME] = 0
    termios.tcsetattr(fd, termios.TCSANOW, a)

def main():
    preferred = sys.argv[1] if len(sys.argv) > 1 else None
    rate = int(sys.argv[2]) if len(sys.argv) > 2 else 115200
    baud = BAUDS.get(rate, termios.B115200)

    out = sys.stdout
    out.write(f"\n=== uart-monitor  {rate} 8N1  (log -> {LOG}) ===\n")
    out.write("Wiring: robot TX -> adapter RX, GND -> GND.  Probe the TX pad, then power on the robot.\n")
    out.write("Waiting for a serial device...  (Ctrl+C to quit)\n")
    out.flush()

    log = open(LOG, "ab", buffering=0)
    log.write(("\n=== session %s  (%d 8N1) ===\n"
               % (datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S"), rate)).encode())

    said_waiting = True
    while True:
        dev = find_port(preferred)
        if not dev:
            if not said_waiting:
                out.write("[no /dev/ttyUSB*|ttyACM* - is it attached to WSL via usbipd?]\n"); out.flush()
                said_waiting = True
            time.sleep(0.5)
            continue
        try:
            fd = os.open(dev, os.O_RDWR | os.O_NOCTTY | os.O_NONBLOCK)
            configure(fd, baud)
        except OSError as e:
            if e.errno == errno.EACCES:
                out.write(f"[{dev}: permission denied - run with sudo or join the dialout group]\n"); out.flush()
                time.sleep(2)
            else:
                time.sleep(0.5)
            continue

        out.write(f"\n[connected: {dev}]\n"); out.flush()
        said_waiting = False
        try:
            while True:
                r, _, _ = select.select([fd], [], [], 1.0)
                if not r:
                    continue
                try:
                    data = os.read(fd, 4096)
                except OSError as e:
                    if e.errno in (errno.EAGAIN, errno.EWOULDBLOCK):
                        continue
                    break          # unplugged / I/O error -> reconnect
                if not data:
                    break
                out.buffer.write(data); out.buffer.flush()
                log.write(data)
        finally:
            try: os.close(fd)
            except OSError: pass
        out.write(f"\n[disconnected: {dev} - waiting again]\n"); out.flush()
        time.sleep(0.5)

if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        sys.stdout.write("\n[stopped]\n")
