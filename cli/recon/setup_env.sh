#!/usr/bin/env bash
set -e
cd "/mnt/c/Users/mateu/Downloads/PROGRAMACAO/Projetos/Aspirador"
python3 -m venv .venv
./.venv/bin/pip install --quiet --upgrade pip pyserial
echo "--- installed ---"
./.venv/bin/python -c "import serial; print('pyserial', serial.__version__)"
