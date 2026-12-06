# Daemon architecture

`b108gl-local` is a single Rust binary that runs **on the robot**. It's deliberately
small and dependency-light — the device has ~122 MB RAM and the stock prebuilt Valetudo
OOMs on it, which is why this is a from-scratch reimplementation scoped to just this
model.

## Entry points

```
b108gl-local            # self-test: miio codec encode→decode→checksum round-trip
b108gl-local daemon     # production: MIOT on 127.0.0.1:54322 / :54323 + HTTP on :80
```

The daemon binds the two **loopback** MIOT sockets the control app uses (after the stock
`miio_client` relay is out of the way) and serves the web UI/API on `:80`
(`B108GL_HTTP` overrides the bind).

## Modules (`b108gl-local/src/`)

| Module | Responsibility |
|---|---|
| `main.rs` | arg parsing, self-test, daemon launch |
| `codec.rs` | miio `0x2131` packet crypto — `key = md5(token)`, `iv = md5(key‖token)`, AES-128-CBC, checksum, token handshake |
| `framing.rs` | length-delimited framing for the loopback JSON-RPC stream |
| `daemon.rs` | the core: MIOT request handling, property/state model, HTTP UI + API (`/map`, `/api/*`), MQTT bridge wiring, cloud map-upload emulation, map decrypt + render, room editor |
| `mqtt.rs` | MQTT client + Home-Assistant-shaped discovery/state/command topics |
| `jpeg.rs`, `camera.rs` | live-camera decode/stream (work in progress) |

Per-device secrets (token, map AES keys, device id) and paths are read from **environment
variables / files at runtime** — see the env table in
[cloud-free-setup.md](cloud-free-setup.md#step-by-step). Nothing device-specific is
compiled in.

## Building

Cross-compiled from WSL to the robot's ARMv7 + **glibc 2.23** target with
`cargo-zigbuild` (zig supplies the old-glibc sysroot):

```sh
# PATH must include ~/.cargo/bin and your zig install
export CARGO_TARGET_DIR=~/.cache/b108gl-target
cargo zigbuild --release --target arm-unknown-linux-gnueabihf.2.23
# artifact: $CARGO_TARGET_DIR/arm-unknown-linux-gnueabihf/release/b108gl-local  (~3.8 MB)
```

Release profile is tuned for size (`opt-level="z"`, LTO, 1 codegen unit, `panic=abort`,
stripped) — see [`Cargo.toml`](../b108gl-local/Cargo.toml). Dependencies are all pure-Rust
so they cross-compile cleanly: `md-5`, `aes`, `cbc`, `serde_json`, `miniz_oxide` (zlib).

## Deploy

Copy the binary to writable UBIFS (e.g. `/data/rusttest/b108gl-local`), **never** the
read-only signed rootfs. Start with `b108gl-local daemon`, hook it from a boot script,
and redirect logs somewhere under `/mnt`. Full procedure in
[cloud-free-setup.md](cloud-free-setup.md).

## The loopback protocol

The plaintext MIOT JSON-RPC seen on `127.0.0.1:54322` is documented in
[`b108gl-local/LOCAL_PROTOCOL_54322.md`](../b108gl-local/LOCAL_PROTOCOL_54322.md).
