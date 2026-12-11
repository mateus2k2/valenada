# valetudo-rs

A Rust port of [Valetudo](https://github.com/Hypfer/Valetudo) (Apache-2.0): the backend that runs on
the robot and the web frontend it serves. The original lives in `../Valetudo` and is the reference
for behaviour; see `NOTICE`.

## Layout

| Path | What |
|---|---|
| `crates/types` | Data model shared by backend and frontend: state attributes, map. `serde` only, builds for wasm. |
| `crates/backend` | The `valetudo` binary: config, logger, robot core, capabilities, robots, web server. |
| `crates/frontend` | The web UI (Leptos, wasm32, built with `trunk`). Not a workspace member. |
| `ref/` | Side-by-side comparison of the original and the port over HTTP. |

Backend modules (`crates/backend/src`):

- `config.rs`, `logger.rs`, `tools.rs`, `events.rs`, `event_handlers.rs`: the original's
  `Configuration`, `Logger`, `Tools`, `ValetudoEventStore` and event handlers.
- `core/mod.rs`: `RobotCore` (state, attribute subscribers, update events, capability registry) and
  the `ValetudoRobot` trait a robot implements.
- `core/capabilities/<kind>.rs`: one file per kind of capability, holding the trait a robot
  implements, its HTTP routes and a `register` function. The original's `Capability` class and its
  `CapabilityRouter` are merged into that one file.
- `robots/`: implementations and the factory. `robots/mock` is the in-memory robot.
- `webserver/`: routers for `/api/v2/*`, SSE hubs, auth, static files. `webserver/http.rs` has the
  helpers that answer the way Express does (`json`, `send_status`, `JsonBody`).
- Services around the robot, each with its router in `webserver/<name>_router.rs`: `ntp.rs` (SNTP
  client), `scheduler/` (timers), `updater/`, `network_advertisement.rs` with `ssdp.rs` and
  `mdns.rs`, `phoenix.rs` (restart in place), `network_connection_stabilizer.rs`,
  `valetudo_helper.rs`. `services.rs` bundles them for the web server. `mqtt/` is the MQTT interface
  (Homie device tree in `handles/`, `capabilities/`, `status/`; Home Assistant autodiscovery in
  `homeassistant/`; the `rumqttc` connection in `client.rs`, TLS behind the cargo feature `mqtt-tls`). `linux_tools.rs` reads host
  facts from procfs/sysfs; `zoo_ids.rs` generates the human readable system id.

## Conventions

- Behaviour follows the original, including status codes, bodies and JSON key order. Where the port
  differs on purpose, it is listed under "Known differences".
- Where the original throws, return `Err`; no `unwrap`/`expect`/`panic!` on paths the original can
  fail on. A state that cannot happen gets a `// INFALLIBLE: <why>` comment.
- No `unsafe`. Silence a lint with `#[expect(lint, reason = "...")]`, not `#[allow]`.
- Every module has unit tests for the logic it holds.
- Unported pieces are marked `TODO(port)`.

## Build, test, run

Everything runs in WSL (Linux); the binary targets Linux only.

```sh
cargo build && cargo test
cargo clippy --all-targets -- -D warnings

# Run with the mock robot on port 18081
VALETUDO_CONFIG_PATH=ref/rust/config.json ./target/debug/valetudo
```

Environment: `VALETUDO_CONFIG_PATH`, `VALETUDO_LOG_PATH`, `VALETUDO_HUMAN_READABLE_SYSTEM_ID` as in
the original, plus `VALETUDO_FRONTEND_PATH` (directory with the built frontend).

### One binary for the robot

The cargo feature `embedded-frontend` compiles `crates/frontend/dist` into the backend, so the
robot needs a single file. `VALETUDO_FRONTEND_PATH` still wins when it is set.

```sh
export PATH=$HOME/.cargo/bin:$HOME/zig:$PATH
(cd crates/frontend && trunk build --release)          # writes crates/frontend/dist
CARGO_TARGET_DIR=$PWD/target/cross cargo zigbuild --release \
  --target arm-unknown-linux-gnueabihf.2.23 -p valetudo --features embedded-frontend
# -> target/cross/arm-unknown-linux-gnueabihf/release/valetudo
```

Measured 2026-12-10: 5,137,544 bytes for ARM with the frontend embedded (the frontend's wasm is
2,234,952 bytes of that, 831,897 gzipped on the wire).

### State of verification

The comparison results below were measured before MQTT and the second half of the frontend pages
were added. Those two parts build, lint clean and pass their unit tests, but have not been
compared with the original: MQTT has never talked to a broker (`ref/agent-mqtt/` holds an
untested harness for that), and several frontend pages were never opened in a browser (see the
status table in `crates/frontend/README.md`).

## Comparing with the original

`ref/compare.mjs` sends each request of a request file to both servers and reports every
difference in status, content type and body (ids, nonces and timestamps are masked).
`ref/run-compare.sh` starts the original (port 18480) and the port (18481) from fresh configs,
runs one request file and stops both again:

```sh
# once, in ../Valetudo: npm ci && npm run build_openapi_schema && (cd backend && npm run pre_build)
cargo build
for f in requests requests-capabilities requests-services requests-validation; do
  bash ref/run-compare.sh "$PWD/ref/$f.json" | tail -1
done
```

| Request file | Covers | Result |
|---|---|---|
| `ref/requests.json` | robot info and state, basic routes, valetudo config, events | 55/56 |
| `ref/requests-capabilities.json` | every capability the mock robot registers | 203/204 |
| `ref/requests-services.json` | system, NTP client, timers, updater, network advertisement, SSDP | 82/82 |
| `ref/requests-validation.json` | request-body validation on all 63 PUT/POST operations | 1291/1291 |

The two misses are known differences: the 404 page, and the mock robot's position after manual
control (see below). `ref/validation/` holds the scripts that derive the embedded validation spec
and its test fixture from the original's OpenAPI schema. Add requests for every route you port.

## Known differences

- The `X-cQ` response header is not sent, and unknown URLs get one plain 404 page instead of the
  original's rotating novelty pages.
- The mock robot keeps map positions as whole numbers; the original's mock stores fractions after
  manual-control moves (its real robots only ever report whole numbers).
- The config file is checked for value types against the defaults, not against the full JSON schema.
- `GET /api/v2/system/runtime/info` keeps the original's shape, with what a native binary has:
  `execArgv` is empty and `versions` holds only `valetudo`. There is no JavaScript heap to report
  at startup, and no forced garbage collection.
- Rebirth ("phoenix") is always possible: the process replaces itself with `exec`. The memory
  watchdog that triggers it (process larger than a third of system memory, embedded only) looks
  every 5 seconds instead of every 250 ms.
- The NTP client reads the server's transmit timestamp. The original's library reads the seconds
  of the receive timestamp and takes the transmit seconds for the fraction, so offsets can differ
  by under a second. The clock is set with `date -u -s` and UTC time, not `date -s` and local time;
  the instant is the same.
- The updater's check whether the binary and the download directory are writable looks at owner
  and mode bits instead of asking the kernel (`access(2)`), so a read-only file system is only
  noticed when the update is applied. The binary to replace is `argv[0]`, as in the original.
- The updater still points at the original's GitHub releases, which hold the Node.js builds: an
  update would replace this binary with one of those. It needs its own release feed before it is
  enabled on a robot. Building without the cargo feature `updater` leaves the HTTPS client out;
  every check then ends in a download error.
- mDNS is answered over IPv4 only (as in the original), and group membership is refreshed when
  the host's addresses change (checked every 30 seconds) rather than every 5 seconds.
- MQTT: publishes that the broker had not acknowledged when a connection broke are not sent again
  by the client; the controller publishes everything anew once it is reconnected. A failed
  shutdown during a configuration change does not block later changes (the original keeps its
  lock forever). The comparison against the original with a real broker
  (`ref/agent-mqtt/compare-mqtt.mjs`) has been written but not yet run to agreement.

## Binary size

The release profile optimizes for size. The updater's HTTPS client (`ureq`, `rustls` with `ring`,
Mozilla's root certificates) accounts for about 1.15 MB of the x86-64 release binary: 3,067,920
bytes with the `updater` feature, 1,916,088 without (`cargo build --release --no-default-features`).





The rewrite is finished as far as the cheap checks go: everything builds, lints clean and passes its unit tests. It is all in rust-port/, and the README there has the build commands.

What exists
Backend: core, all 52 capabilities, mock robot, timers, NTP, updater, system info, network advertisement, request validation and MQTT. 272 unit tests pass and clippy is clean.
Frontend: every page of the original is written. Its status table reads 46 done, 4 partial, 1 todo (the easter eggs, left out on purpose). 200 host tests pass and clippy is clean for wasm and host.
Single binary: a new cargo feature, embedded-frontend, compiles the frontend into the backend. The ARM release build with it is 5.1 MB, of which the frontend's wasm is 2.2 MB (832 KB gzipped on the wire).
Smoke test: I started the embedded build on the host with the mock robot. It served the page, the wasm, the stylesheet and the API routes I tried, including the new MQTT status route, with no errors logged.
Not validated
MQTT has never talked to a broker or been compared with the original's topics and payloads. An untested harness for that is in ref/agent-mqtt/.
Backend comparison against the original (1,631 of 1,633 requests matching) was measured before MQTT was wired in and not re-run.
Frontend pages from the second round were partly checked in a browser before the stop, and some never: provisioning, camera, spectator map, high-resolution manual control, the obstacle dialog. Nothing was checked at phone width.
The ARM binary has not run on the robot.
Known gaps
Camera page does not decode the video stream; the original uses a JS library for that.
AI Assistant uses a small responder written for the port rather than the original's bundled library.
April Fools "Activation" row is not ported.
Timer "execute now" on a segment-cleanup timer left the mock robot's status at "docked"; not investigated.
Updater still points at upstream's GitHub releases, which are Node builds. Do not enable it on the robot until it has its own release feed.
Still to do
S20+ robot implementation: only the mock robot exists, so the port cannot drive your vacuum yet. This needs your daemon's code, which is outside this folder, so I did not start it.
Proper validation, when you want it: re-run ref/run-compare.sh, finish the MQTT broker comparison, and do a browser pass over the pages listed above.
The agents' test builds are still on disk (crates/frontend/dist-a to dist-d and several directories under target/). They are safe to delete; I left them in place.