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

# Camera sensor boot-probe self-heal. The two GC0406 sensors occasionally lose an
# i2c-bus race during kernel init (dmesg: "arobot_i2c_wait_for_ ... i2c bus busy
# status:0x80000" then "gc0406 N-0021 ID_HIGH ... ret:-11"). When that happens the
# sensor subdev never registers, so /dev/video0|1 are NEVER created, SLAM cannot
# open/stream the cameras, and there are no camera frames in ANY mode (cleaning
# included). A LATE recovery does not work: reloading arobot_gc0406 / rebinding
# arobot-video after boot brings the pipeline up as VYUY and STREAMON fails EINVAL
# (plus the CMA pool is churned) — only a clean reboot rebuilds it correctly. So
# if the camera is missing on a fresh boot, reboot once to re-run the race. Guards:
#  - only within the boot window (uptime < 180s): never reboot on a mid-session
#    daemon restart, where a reboot would be disruptive;
#  - a persistent attempt counter capped at 2, reset to 0 on any healthy boot, so a
#    genuinely dead camera (or two unlucky boots in a row) can never loop the robot.
CAM_GUARD=/data/rusttest/.cam_heal_count
# /dev/video0 normally appears ~11s into boot; wait up to ~25s before judging it
# missing (exits immediately once present, so a healthy boot is not delayed).
i=0
while [ ! -e /dev/video0 ] && [ "$i" -lt 25 ]; do sleep 1; i=$((i + 1)); done
if [ -e /dev/video0 ]; then
    echo 0 > "$CAM_GUARD" 2>/dev/null
else
    UP=$(cut -d. -f1 /proc/uptime 2>/dev/null || echo 999)
    N=$(cat "$CAM_GUARD" 2>/dev/null || echo 0)
    [ "$N" -ge 0 ] 2>/dev/null || N=0
    if [ "$UP" -lt 180 ] 2>/dev/null && [ "$N" -lt 2 ]; then
        echo $((N + 1)) > "$CAM_GUARD" 2>/dev/null
        echo "[launch] camera sensor probe FAILED at boot (/dev/video0 missing) -> heal-reboot $((N + 1))/2"
        sync
        reboot
        exit 0
    else
        echo "[launch] camera /dev/video0 missing (uptime=${UP}s, attempts=$N) -> NOT rebooting (mid-session or retry cap); manual reboot may be needed"
    fi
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

# Make the two physical buttons' Wi-Fi reset enter Valenada's own clean setup
# hotspot instead of the stock wipe + Mi-Home "aw_ap001" flow. The rootfs is
# read-only squashfs, so we overlay a wrapper over /usr/bin/miiot_server.sh with
# a bind-mount (the same trick the firmware uses for miiot_client.sh). The stock
# script is kept on /data so the wrapper can pass every other subcommand through.
# Idempotent: bind-mounts don't survive a reboot, so re-apply each boot.
if [ -f /data/rusttest/miiot_server.sh ] && ! grep -q Valenada /usr/bin/miiot_server.sh 2>/dev/null; then
    [ -f /data/rusttest/miiot_server.orig.sh ] \
        || cp /usr/bin/miiot_server.sh /data/rusttest/miiot_server.orig.sh
    chmod +x /data/rusttest/miiot_server.sh /data/rusttest/miiot_server.orig.sh \
             /data/rusttest/valenada-ap.sh 2>/dev/null
    mount --bind /data/rusttest/miiot_server.sh /usr/bin/miiot_server.sh \
        && echo "[launch] wifi-reset intercept bound"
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
