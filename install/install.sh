#!/usr/bin/env bash
# Valenada installer — deploy + configure the daemon on a ROOTED robot.
#
#   install.sh <model> <build-dir> [robot-ip]
#
# <model>      a folder under robots/ (e.g. b108gl)
# <build-dir>  directory holding the built artifacts (at least ./valetudo)
# [robot-ip]   defaults to $HOST or the model's default
#
# Env: TRANSPORT=adb|ssh (default adb), SSH_PUBKEY=/path/to/id.pub (installed for
# persistent SSH login).
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

usage() {
    echo "Usage: $0 <model> <build-dir> [robot-ip]" >&2
    echo "  models: $(ls "$HERE/robots" 2>/dev/null | tr '\n' ' ')" >&2
    exit 1
}

[ $# -ge 2 ] || usage
MODEL="$1"
BUILD="$2"
HOST="${3:-${HOST:-}}"

ROBOT_DIR="$HERE/robots/$MODEL"
[ -d "$ROBOT_DIR" ] || { echo "unknown model: $MODEL" >&2; usage; }
[ -n "$HOST" ] || { echo "no robot-ip given (pass it or set HOST=)" >&2; exit 1; }

export HOST TRANSPORT
# shellcheck source=common/lib.sh
source "$HERE/common/lib.sh"
# shellcheck source=robots/b108gl/robot.sh
source "$ROBOT_DIR/robot.sh"

install_robot "$BUILD"
