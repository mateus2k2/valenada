#!/bin/sh
# Valenada wrapper over the stock /usr/bin/miiot_server.sh.
#
# launch.sh bind-mounts this over the stock script (the rootfs is read-only
# squashfs, so we overlay it the same way the firmware overlays miiot_client.sh).
# The ONLY behaviour we change is `reset_wifi` — the action the two physical
# buttons trigger: instead of the stock flow (wipe /data/etc/sysconfig/miiot/*
# and bring up the Mi-Home "aw_ap001" provisioning AP), we enter Valenada's own
# clean setup hotspot (config preserved, re-provision from the web app). Every
# other subcommand passes straight through to the stock script unchanged.
if [ "$1" = "reset_wifi" ]; then
    logger -t valenada "two-button wifi reset -> Valenada setup hotspot" 2>/dev/null
    # Prefer the daemon (it owns AP mode + the auto-revert watchdog); fall back
    # to the standalone bring-up if the daemon is down.
    curl -s -m 6 -X PUT http://127.0.0.1:8080/api/v2/robot/wifi/apmode >/dev/null 2>&1 \
        || sh /data/rusttest/valenada-ap.sh
    exit 0
fi
exec /data/rusttest/miiot_server.orig.sh "$@"
