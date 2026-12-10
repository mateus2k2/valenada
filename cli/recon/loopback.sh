#!/usr/bin/env bash
# loopback.sh -- proves adapter TX->RX path works. Jumper adapter TX to adapter RX first.
cd "/mnt/c/Users/mateu/Downloads/PROGRAMACAO/Projetos/Aspirador"
./.venv/bin/python - <<'PY'
import serial, time
s = serial.Serial('/dev/ttyUSB0', 115200, timeout=1)
msg = b"LOOPBACK_TEST_123\n"
s.reset_input_buffer()
s.write(msg)
time.sleep(0.3)
got = s.read(64)
s.close()
print("sent:", msg)
print("recv:", got)
print("RESULT:", "OK - toolchain works, problem is on robot side" if msg.strip() in got else "FAIL - no echo (check TX-RX jumper, or adapter issue)")
PY
