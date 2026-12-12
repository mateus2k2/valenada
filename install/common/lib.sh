# Shared install helpers, sourced by install.sh and each robot's robot.sh.
# Transport is adb-over-network by default (reliable on these robots); ssh works
# too once a key is installed. Override with TRANSPORT=ssh.

: "${TRANSPORT:=adb}"

log()  { printf '[install] %s\n' "$*"; }
warn() { printf '[install] WARN: %s\n' "$*" >&2; }
die()  { printf '[install] ERROR: %s\n' "$*" >&2; exit 1; }

# Connect the transport to $HOST. For adb this also verifies a root shell.
host_connect() {
    [ -n "${HOST:-}" ] || die "HOST not set"
    case "$TRANSPORT" in
        adb)
            adb connect "$HOST:5555" >/dev/null 2>&1 || true
            local id
            id="$(adb -s "$HOST:5555" shell id 2>/dev/null | tr -d '\r')"
            case "$id" in
                *uid=0*) log "connected (adb, root) to $HOST" ;;
                *) die "no root adb shell on $HOST (is it rooted + adb on :5555?)" ;;
            esac
            ;;
        ssh)
            ssh -o ConnectTimeout=8 "root@$HOST" true || die "ssh root@$HOST failed"
            log "connected (ssh) to $HOST"
            ;;
        *) die "unknown TRANSPORT: $TRANSPORT" ;;
    esac
}

# Run a shell command on the robot.
rsh() {
    case "$TRANSPORT" in
        adb) MSYS_NO_PATHCONV=1 adb -s "$HOST:5555" shell "$@" ;;
        ssh) ssh "root@$HOST" "$@" ;;
    esac
}

# Push a local file to a robot path: rpush <local> <remote>
rpush() {
    [ -f "$1" ] || die "missing file to push: $1"
    case "$TRANSPORT" in
        adb) MSYS_NO_PATHCONV=1 adb -s "$HOST:5555" push "$1" "$2" >/dev/null ;;
        ssh) scp -q "$1" "root@$HOST:$2" ;;
    esac
    log "pushed $(basename "$1") -> $2"
}
