#!/bin/sh
# Valenada boot hook for the Xiaomi S20+ (b108gl).
#
# Installed as /mnt/ulog_debug/ulogdebug.conf, which the stock init
# (/etc/init.d/S99ulog) sources late in boot. Everything here is best-effort and
# non-fatal: it must never block or break boot. It does NOT touch dropbear/SSH
# enablement (that comes from the misc-partition root) — it only restores
# persistence that the stock firmware wipes across reboots, blocks the cloud,
# and launches the Valenada daemon.
{
echo "[valenada-hook] $(date) boot hook"

# --- Persistent dropbear host key -----------------------------------------
# Root's HOME (/mnt/milog) and /var/run are not preserved across reboots, so
# dropbear regenerates its host key every boot (SSH host-key warnings). Keep a
# copy on /data and restore it before dropbear needs it.
if [ -f /data/etc/dropbear/dropbear_ed25519_host_key ]; then
    if ! cmp -s /data/etc/dropbear/dropbear_ed25519_host_key \
                /var/run/dropbear/dropbear_ed25519_host_key 2>/dev/null; then
        mkdir -p /var/run/dropbear
        cp -af /data/etc/dropbear/dropbear_* /var/run/dropbear/ 2>/dev/null
        chmod 600 /var/run/dropbear/dropbear_ed25519_host_key 2>/dev/null
        start-stop-daemon -K -q -p /var/run/dropbear.pid 2>/dev/null
        sleep 1
        /etc/init.d/S50dropbear start >/dev/null 2>&1 &
        echo "[valenada-hook] dropbear host key restored"
    fi
fi

# --- Block Xiaomi cloud + OTA ----------------------------------------------
# A hosts overlay on /data/etc/hosts redirects the Xiaomi cloud/OTA endpoints to
# localhost so the robot never phones home and cannot be remotely downgraded.
if [ -f /data/etc/hosts ] && ! grep -q "ot.io.mi.com" /etc/hosts 2>/dev/null; then
    mount --bind /data/etc/hosts /etc/hosts && echo "[valenada-hook] hosts bound"
fi

# --- Launch Valenada --------------------------------------------------------
if [ -x /data/valetudo/launch.sh ]; then
    setsid /data/valetudo/launch.sh < /dev/null > /dev/null 2>&1 &
    echo "[valenada-hook] launcher spawned pid=$!"
fi

echo "[valenada-hook] done"
} >> /mnt/milog/valetudo_boot.log 2>&1

true
