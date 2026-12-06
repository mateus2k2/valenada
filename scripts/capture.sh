#!/usr/bin/env bash
# capture.sh <baud> <seconds>   -- timed read-only capture on /dev/ttyUSB0
cd "/mnt/c/Users/mateu/Downloads/PROGRAMACAO/Projetos/Aspirador"
BAUD="${1:-115200}"
SECS="${2:-20}"
echo "=== capturing /dev/ttyUSB0 @ ${BAUD} baud for ${SECS}s -- POWER-CYCLE THE ROBOT NOW ==="
timeout "${SECS}" ./.venv/bin/python serial_listen.py --port /dev/ttyUSB0 --baud "${BAUD}" --seconds "${SECS}"
echo ""
echo "=== capture window closed ==="
