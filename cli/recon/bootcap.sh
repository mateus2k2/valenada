#!/usr/bin/env bash
# bootcap.sh <baud> <seconds> <label>
# Raw capture + readable-text extraction. Boot/wake the SoC during the window.
cd "/mnt/c/Users/mateu/Downloads/PROGRAMACAO/Projetos/Aspirador"
BAUD="${1:-115200}"; SECS="${2:-20}"; LABEL="${3:-cap}"
OUT="logs/${LABEL}_${BAUD}.bin"
mkdir -p logs
echo "=== RAW capture @ ${BAUD} baud for ${SECS}s -> ${OUT}"
echo "=== PRESS THE POWER/CLEAN BUTTON NOW to boot the SoC ==="
timeout "${SECS}" ./.venv/bin/python - "$OUT" "$BAUD" "$SECS" <<'PY'
import sys, time, serial
out, baud, secs = sys.argv[1], int(sys.argv[2]), float(sys.argv[3])
ser = serial.Serial('/dev/ttyUSB0', baud, timeout=0.2)
n=0
with open(out,'wb') as f:
    end=time.time()+secs
    while time.time()<end:
        c=ser.read(8192)
        if c: f.write(c); n+=len(c)
ser.close()
print(f"captured {n} bytes")
PY
echo "--- readable strings (6+ chars) ---"
strings -n 6 "$OUT" | head -80
echo "--- byte summary ---"
./.venv/bin/python - "$OUT" <<'PY'
import sys,collections
d=open(sys.argv[1],'rb').read()
if not d: print("EMPTY (silent)"); sys.exit()
pr=sum(1 for b in d if 9<=b<=13 or 32<=b<=126)/len(d)
top=collections.Counter(d).most_common(3)
print(f"{len(d)} bytes, printable={pr:.0%}, top={[(hex(v),f'{c*100//len(d)}%') for v,c in top]}")
PY
