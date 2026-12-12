#!/bin/bash
# Configure a 4.19.123 ARM tree to match the robot's vermagic
#   "4.19.123 SMP preempt mod_unload ARMv7 p2v8"
# then build r8frame.ko against it. Run from the r8frame/ dir.
set -e

KB="$HOME/kbuild"
KDIR="$KB/linux-4.19.123"
MOD="$(cd "$(dirname "$0")" && pwd)"
export ARCH=arm
export CROSS_COMPILE=arm-linux-gnueabi-

cd "$KB"
if [ ! -d "$KDIR" ]; then
  echo "== extracting =="
  tar xf linux-4.19.123.tar.xz
fi
cd "$KDIR"

echo "== base config (multi_v7_defconfig) =="
make ARCH=arm multi_v7_defconfig >/dev/null

echo "== force vermagic knobs =="
./scripts/config \
  --enable MODULES \
  --disable MODVERSIONS \
  --enable MODULE_UNLOAD \
  --enable SMP \
  --enable PREEMPT --disable PREEMPT_VOLUNTARY \
  --enable ARM_PATCH_PHYS_VIRT \
  --enable CPU_V7
make ARCH=arm olddefconfig >/dev/null

echo "== modules_prepare (HOSTCC fallback aware) =="
# 4.19 dislikes gcc>=10 as HOSTCC; try the newest old gcc we have.
HOSTCC_TRY=""
for g in gcc-9 gcc-10 gcc-11 gcc-8 gcc-7; do
  command -v "$g" >/dev/null && { HOSTCC_TRY="$g"; break; }
done
if [ -n "$HOSTCC_TRY" ]; then
  echo "   using HOSTCC=$HOSTCC_TRY"
  make ARCH=arm CROSS_COMPILE="$CROSS_COMPILE" HOSTCC="$HOSTCC_TRY" modules_prepare
else
  make ARCH=arm CROSS_COMPILE="$CROSS_COMPILE" modules_prepare
fi

echo "== build module =="
make -C "$KDIR" M="$MOD" ARCH=arm CROSS_COMPILE="$CROSS_COMPILE" modules

echo "== result =="
ls -la "$MOD"/r8frame.ko
modinfo "$MOD"/r8frame.ko 2>/dev/null | grep -iE "vermagic|depends" || true
