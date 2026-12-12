#!/bin/sh
# Release build of the frontend, smallest wasm we can get.
#
# If a nightly toolchain with rust-src is available, rebuild std for the wasm
# target with panic=immediate-abort (-Z build-std), which drops a chunk of
# panic/formatting machinery from the binary (~4% smaller, ~26 KB off the
# brotli'd wasm). Otherwise fall back to a plain stable release build, so this
# always produces a dist/ and never forces anyone onto nightly.
#
# The flags are passed via the environment, scoped to this one invocation only,
# so `cargo test` in this crate (which runs on the host) is unaffected — a
# global `.cargo/config.toml [unstable] build-std` would break it.
#
# Usage: ./build-wasm.sh   (extra args are forwarded to `trunk build`)
set -eu
cd "$(dirname "$0")"

if rustup run nightly rustc --version >/dev/null 2>&1 \
   && rustup component list --toolchain nightly --installed 2>/dev/null | grep -q '^rust-src'; then
    echo "build-wasm: nightly + rust-src found -> build-std + immediate-abort" >&2
    RUSTUP_TOOLCHAIN=nightly \
    CARGO_UNSTABLE_BUILD_STD="std,panic_abort" \
    RUSTFLAGS="${RUSTFLAGS:-} -Zunstable-options -Cpanic=immediate-abort" \
    exec trunk build --release "$@"
else
    echo "build-wasm: nightly/rust-src not found -> plain stable release build" >&2
    echo "           (install with: rustup toolchain install nightly --component rust-src --target wasm32-unknown-unknown)" >&2
    exec trunk build --release "$@"
fi
