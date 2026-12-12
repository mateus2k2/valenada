#!/bin/sh
# Trunk post_build hook: precompress the built text assets so the robot serves
# them without spending ARMv7 CPU compressing on every cold request. The backend
# (webserver/mod.rs) prefers a `.br`/`.gz` sibling the client accepts and serves
# it with Content-Encoding; the on-the-fly CompressionLayer then skips it.
#
# Runs in the staging dir Trunk is about to move to `dist`, so the generated
# files land in the embedded frontend. Release builds only; `trunk serve` and
# debug builds skip this entirely (nothing to gain, and keeps dev fast).
#
# Brotli (~25% smaller than gzip for the wasm) comes from the `brotli` CLI if
# present, else Python's `brotli` module; failing both, gzip-only.
set -eu

[ "${TRUNK_PROFILE:-}" = "release" ] || exit 0

dir="${TRUNK_STAGING_DIR:?TRUNK_STAGING_DIR is not set}"

brotli_mode=none
if command -v brotli >/dev/null 2>&1; then
    brotli_mode=cli
elif command -v python3 >/dev/null 2>&1 && python3 -I -c 'import brotli' 2>/dev/null; then
    brotli_mode=python
fi

make_br() {
    case "$brotli_mode" in
        cli) brotli -q 11 -f -o "$1.br" "$1" ;;
        python) python3 -I -c 'import sys,brotli
p=sys.argv[1]
open(p+".br","wb").write(brotli.compress(open(p,"rb").read(),quality=11))' "$1" ;;
    esac
}

for f in "$dir"/*.wasm "$dir"/*.js "$dir"/*.css "$dir"/*.html \
         "$dir"/*.json "$dir"/*.svg "$dir"/*.txt "$dir"/*.webmanifest; do
    [ -f "$f" ] || continue           # the glob is literal when nothing matches
    gzip -9 -k -f "$f"                # -> <f>.gz, keep the original
    make_br "$f"
done

[ "$brotli_mode" = none ] && \
    echo "compress-dist: no brotli (CLI or python module) — gzip only; install 'brotli' for ~25% smaller transfers" >&2

exit 0
