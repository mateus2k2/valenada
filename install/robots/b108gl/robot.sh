# b108gl (Xiaomi Robot Vacuum S20+) — install definition.
#
# Deploys Valenada onto an already-ROOTED robot (root = the misc-partition
# debug-console injection; see cli/robots/b108gl). Assumes a root adb/ssh shell.
# Idempotent: re-running updates the payload and restarts the daemon.

B108GL_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

# Artifacts expected in the build dir passed to install.sh.
B108GL_ARTIFACTS="valetudo r8frame.ko vkeep"   # r8frame.ko/vkeep optional (camera)

install_robot() {
    local build="$1"
    [ -d "$build" ] || die "build dir not found: $build"
    [ -f "$build/valetudo" ] || die "no 'valetudo' binary in $build (build it first)"

    host_connect

    log "preparing directories"
    rsh 'mkdir -p /data/rusttest /data/valetudo /data/etc/dropbear /data/etc/sysconfig'

    log "deploying payload"
    # Daemon (atomic swap so a running instance is never half-written).
    rpush "$build/valetudo" /data/rusttest/valetudo.new
    rsh 'mv /data/rusttest/valetudo.new /data/rusttest/valetudo && chmod +x /data/rusttest/valetudo'
    # Optional camera bits.
    [ -f "$build/r8frame.ko" ] && rpush "$build/r8frame.ko" /data/rusttest/r8frame.ko
    [ -f "$build/vkeep" ]      && { rpush "$build/vkeep" /data/rusttest/vkeep; rsh 'chmod +x /data/rusttest/vkeep'; }

    # Launcher + boot hook.
    rpush "$B108GL_DIR/files/launch.sh" /data/valetudo/launch.sh
    rsh 'chmod +x /data/valetudo/launch.sh'
    rpush "$B108GL_DIR/files/boot-hook.sh" /mnt/ulog_debug/ulogdebug.conf
    rsh 'chmod +x /mnt/ulog_debug/ulogdebug.conf'

    # Config: install only if absent, so re-installs keep the user's settings.
    if [ "$(rsh 'test -f /data/rusttest/valetudo-ha.json && echo y' | tr -d '\r')" != "y" ]; then
        rpush "$B108GL_DIR/files/valetudo-ha.json.example" /data/rusttest/valetudo-ha.json
        log "installed default config (edit /data/rusttest/valetudo-ha.json for MQTT/HA)"
    else
        log "keeping existing /data/rusttest/valetudo-ha.json"
    fi

    # SSH: install the operator's public key for persistent login.
    if [ -n "${SSH_PUBKEY:-}" ] && [ -f "$SSH_PUBKEY" ]; then
        rpush "$SSH_PUBKEY" /data/rusttest/authorized_keys
        rsh 'mkdir -p /mnt/milog/.ssh && cp /data/rusttest/authorized_keys /mnt/milog/.ssh/authorized_keys && chmod 700 /mnt/milog/.ssh && chmod 600 /mnt/milog/.ssh/authorized_keys'
        log "installed SSH authorized_keys"
    else
        warn "SSH_PUBKEY not set — skipping SSH key (set SSH_PUBKEY=/path/to/id.pub)"
    fi

    # Cloud/OTA block + persistent dropbear key (best-effort).
    rsh 'if [ ! -f /data/etc/hosts ]; then
            { for h in ot.io.mi.com ott.io.mi.com api.io.mi.com; do echo "127.0.0.1 $h"; done; } > /data/etc/hosts
         fi
         if [ ! -f /data/etc/dropbear/dropbear_ed25519_host_key ] && [ -x /usr/bin/dropbearkey ]; then
            dropbearkey -t ed25519 -f /data/etc/dropbear/dropbear_ed25519_host_key >/dev/null 2>&1
         fi'

    log "restarting daemon"
    rsh 'killall -9 valetudo 2>/dev/null; sleep 2; sh /data/valetudo/launch.sh >/dev/null 2>&1 &'
    sleep 4
    local pid
    pid="$(rsh 'pidof valetudo' | tr -d '\r')"
    [ -n "$pid" ] && log "valetudo running (pid $pid)" || warn "valetudo not running — check /mnt/milog/valetudo.log"
    log "done. Web UI: http://$HOST:8080/"
}
