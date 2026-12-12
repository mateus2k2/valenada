#!/bin/sh
# Launch the Rust Valetudo port (local control + embedded web UI + MQTT/HA) at
# boot. Invoked by /mnt/ulog_debug/ulogdebug.conf boot hook (section E) via
# setsid. Failsafe: always exits 0, never blocks boot. Does NOT touch
# dropbear/sysmode (those stay in the hook) so SSH is never at risk here.
#
# Rollback to the old b108gl-local daemon:
#   killall valetudo; sh /data/rusttest/launch_new.sh
exec >> /mnt/milog/valetudo_boot.log 2>&1
echo "[launch] $(date) valetudo port"

# Restore the SSH authorized_keys. Root's HOME is /mnt/milog (per /etc/passwd),
# which is the log partition and is NOT preserved across reboots, so dropbear
# loses the key. Re-install it from the persistent copy on /data every boot.
# (dropbear reads authorized_keys at each login, so timing vs its start is moot.)
if [ -f /data/rusttest/authorized_keys ]; then
    mkdir -p /mnt/milog/.ssh && chmod 700 /mnt/milog/.ssh
    cp /data/rusttest/authorized_keys /mnt/milog/.ssh/authorized_keys
    chmod 600 /mnt/milog/.ssh/authorized_keys
    echo "[launch] ssh authorized_keys restored"
fi

# Load the camera frame-done hook kernel module (r8frame). It inline-patches the
# r8-video buffer-done call site and exports /dev/r8frame for event-driven frame
# grabs. Idempotent, and it sanity-checks the patch site: on any firmware change
# it refuses with -EINVAL (insmod fails cleanly), so this can never loop boot.
if [ -f /data/rusttest/r8frame.ko ] && ! lsmod | grep -q "^r8frame "; then
    insmod /data/rusttest/r8frame.ko 2>/dev/null && echo "[launch] r8frame hook loaded"
fi

# Idempotency: don't double-launch.
if pidof valetudo >/dev/null 2>&1; then
    echo "[launch] valetudo already running"
    exit 0
fi

# Self-heal the camera/SLAM state before (re)starting the daemon. Viewing the
# live camera runs vkeep, which STOPS SLAM (navigation) to own the V4L2 devices.
# If the daemon died or the robot rebooted while the camera was active, vkeep can
# be left orphaned and SLAM stopped — the robot then ignores ALL input, even the
# physical button. We only get here when no valetudo is running, so it is safe to
# reconcile: kill any stray vkeep and bring SLAM back if it is down.
killall vkeep 2>/dev/null && echo "[launch] killed orphan vkeep"
if ! pidof demo_rplidar >/dev/null 2>&1; then
    daemon -C ctl -s hoslam -c start >/dev/null 2>&1 && echo "[launch] restarted SLAM (hoslam was down)"
fi

# Keep the Xiaomi cloud + OTA blocked via the hosts redirect (harmless if set).
if [ -f /data/etc/hosts ] && ! grep -q ot.io.mi.com /etc/hosts 2>/dev/null; then
    mount --bind /data/etc/hosts /etc/hosts && echo "[launch] hosts bound"
fi

if [ -x /data/rusttest/valetudo ]; then
    VALETUDO_CONFIG_PATH=/data/rusttest/valetudo-ha.json \
    VALETUDO_LOG_PATH=/mnt/milog/valetudo.log \
    setsid /data/rusttest/valetudo >> /mnt/milog/valetudo.out 2>&1 &
    echo "[launch] valetudo launched pid=$!"
else
    echo "[launch] ERROR: /data/rusttest/valetudo missing (run rollback: launch_new.sh)"
    [ -x /data/rusttest/b108gl-local ] && sh /data/rusttest/launch_new.sh
fi
exit 0
