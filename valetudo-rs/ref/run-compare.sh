#!/usr/bin/env bash
# Starts the original (18480) and the port (18481) from fresh configs, compares one
# request file (default: requests-services.json) and stops both. Needs node and a debug build.
set -u
here="$(cd "$(dirname "$0")" && pwd)/run"; mkdir -p "$here"
root="$(cd "$(dirname "$0")/.." && pwd)"
source ~/.nvm/nvm.sh

mkdir -p "$here/original" "$here/rust"
for side in original:18480 rust:18481; do
    node -e '
        const fs = require("fs");
        const [base, out, port] = process.argv.slice(1);
        const config = JSON.parse(fs.readFileSync(base, "utf8"));
        config.webserver.port = parseInt(port, 10);
        const timer = (id, action, pre_actions) => ({__class: "ValetudoTimer", metaData: {}, id, enabled: false,
            label: "Seed", dow: [1], hour: 9, minute: 0, action, pre_actions});
        config.timers = {
            "11111111-1111-4111-8111-111111111111": timer("11111111-1111-4111-8111-111111111111",
                {type: "full_cleanup", params: {}}, []),
            "22222222-2222-4222-8222-222222222222": timer("22222222-2222-4222-8222-222222222222",
                {type: "segment_cleanup", params: {segment_ids: ["1", "2"], iterations: 2, custom_order: true}}, []),
            "33333333-3333-4333-8333-333333333333": timer("33333333-3333-4333-8333-333333333333",
                {type: "full_cleanup", params: {}}, [{type: "fan_speed_control", params: {value: "max"}}]),
        };
        fs.writeFileSync(out, JSON.stringify(config, null, 2));
    ' "$root/ref/original/config.json" "$here/${side%%:*}/config.json" "${side##*:}"
done

export VALETUDO_HUMAN_READABLE_SYSTEM_ID=TestRobot
(cd "$root/../Valetudo/backend" && VALETUDO_CONFIG_PATH="$here/original/config.json" \
    VALETUDO_LOG_PATH="$here/original/valetudo.log" exec node index.js) >"$here/original/stdout.log" 2>&1 &
original=$!
(VALETUDO_CONFIG_PATH="$here/rust/config.json" VALETUDO_LOG_PATH="$here/rust/valetudo.log" \
    exec "$root/target/debug/valetudo") >"$here/rust/stdout.log" 2>&1 &
port=$!
trap 'kill $original $port 2>/dev/null' EXIT

for url in http://127.0.0.1:18480 http://127.0.0.1:18481; do
    for _ in $(seq 1 240); do
        curl -s -o /dev/null "$url/api/v2/valetudo" && break
        sleep 0.5
    done
done

ORIGINAL=http://127.0.0.1:18480 PORT=http://127.0.0.1:18481 node "$root/ref/compare.mjs" "${1:-$root/ref/requests-services.json}"
