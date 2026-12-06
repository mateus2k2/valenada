# Xiaomi `b108gl` Local `:54322` JSON‑RPC — Unified Implementation Spec

Merged from the 5 static-analysis reports (handshake / micloudtcp / framing / signing / methods) plus the live-capture note. Confidence tags: **[C]** confirmed by disasm in ≥1 report, **[X]** confirmed by live capture, **[I]** inferred/recommended, **[?]** genuinely uncertain — verify on robot. Where two reports conflicted I give the resolution and the reasoning.

Goal: a program (`b108gl-local`) that **binds `127.0.0.1:54322`, impersonates `miio_client`, and drives the robot** (the `wifi_app_server`/`libsweep_iot.so` `MiCloudTcp` app).

---

## 0. Prerequisite / the one real blocker to starting

Stock `miio_client` owns `:54322`. You must stop it first (`miiot_server.sh do_stop`, kill `miio_client` + helper) or your `bind()` fails — the stock daemon logs `"ot_agent_listenfd fail, maybe another miio_client is already running"`. Bind on `127.0.0.1` (loopback), `SO_REUSEADDR`. The app is a **client that connects out to us**, so we must be listening before it (re)connects. **[C]**

---

## 1. TRANSPORT & FRAMING

### 1.1 Topology (who connects to whom)
- **We are the SERVER**: `listen()` on `127.0.0.1:54322`. The robot app (`wifi_app_server`, via `libsweep_iot.so` `MiCloudTcp`, a `uv::TcpClient`) is the **client** and connects out to us. **[C][X]**
- **Direction of control** (after untangling the stock cloud relay): **we → app** = `get_properties` / `set_properties` / `action` (drive) + answers to the app's `local.query_*` polls + `_internal.hellores`. **app → we** = per-command `result` replies, unsolicited `properties_changed` / `event_occured`, and the `local.query_*` / `_internal.hello` polls. **[C]**
- **`:54323`** = Bluetooth provisioning channel (the stock second listener is used by `miio_bt`; tag `bt_server_init`). **Not needed for control.** Optional: bind it too (to fully displace `miio_client`), accept, brace-scan, and ignore everything. Same framing as `:54322`. The capture note that "wifi_app_server also listens :54323" is statically `miio_client`'s own second listener. **[C]**

### 1.2 Framing — NO delimiter, NO length prefix, NO `0x2131`, NO TLS, NO newline
Messages are **individual compact JSON objects written as their exact UTF‑8 bytes** (`strlen`, nothing appended). Boundaries are recovered by **balanced-brace matching**. Corroborated independently by the server scanner, both send paths, and the shipped `miio_recv_line`/`miio_send_line` tools. **[C — VERY HIGH]**

**OUTBOUND (us → app): one object per `write()`.**
- Serialize each message compact (equivalent to `cJSON_PrintUnformatted`), `write()` exactly those bytes. **No `\n`, no `\0`, no length, no header.**
- **Send exactly one object per write; never batch two objects in one write/segment.** Flush immediately. (Loopback delivers each small write as one read, which is what the app's single-`cJSON_Parse` receiver needs.)
- **Every message you send to the app MUST begin with `{"id":…}`** — the app's receiver locates the object with `strstr(buf,"{\"id\"")`. The sole exception is `{"method":"_internal.hellores"}` (no `id`), which is consumed by the lower `_internal` layer, not by `MiCloudTcp`, and is proven to work verbatim. **[C]**

**INBOUND (app → us): accumulate + brace-scan** (replicate the stock scanner `0x41cf2`). Do **not** assume one object per `recv()`:
```
per-connection byte buffer (growable; do NOT hardcode 4096 — telemetry can be larger)
on each recv(): append bytes, then loop:
  i = index of first '{' (skip/also tolerate any junk before it); if none -> wait for more
  depth=0; in_string=false; esc handled
  for j from i:
    if j == end          -> incomplete, keep tail, wait for more
    c = buf[j]
    if in_string:
        if c=='\\'  -> skip next char (escape)
        elif c=='"' -> in_string=false
    else:
        if c=='"'   -> in_string=true
        elif c=='{' -> depth++
        elif c=='}' -> if (--depth)==0 -> emit buf[i..j] as one object; remove; continue loop
```
This is the stock server behavior and is robust to TCP split/coalesce.

### 1.3 CONFLICT RESOLVED — can the app handle back-to-back objects?
`framing` report: the app's `recv_iot_message` does a **single `cJSON_Parse`** and does **not** iterate concatenated objects (second would be dropped). `micloudtcp` report: it "splits on `}{`". These conflict. **Resolution: it doesn't matter — send one object per write and the conflict is moot.** Both readings agree one-object-per-write is accepted; the detailed framing-focused disasm favors "single parse, no iteration," so batching is unsafe. **Never batch outbound.** For inbound we brace-scan regardless, so whatever the app does is handled. **[I — safe superset]**

### 1.4 `id` selection for commands we originate
The app routes an inbound object by `id`: if `id` matches a request **the app** previously sent us (still pending in its response map), it's handed to that request's callback instead of the command dispatcher. The app's own ids are large `rand()` 32‑bit values (e.g. `1688593274`). **Use a small monotonic counter (1,2,3,…) for our commands** — effectively never collides, always routes to the command path. **[C/I]**

---

## 2. HANDSHAKE — exact ordered messages + minimal responses

Single connection (handle every accepted connection identically with the §1.2 router). Empirically the app sends `_internal.hello` first, then `local.query_status`, then `local.query_time`/`local.query_did`. **[X]**

| # | App → us (inbound) | We → app (reply) | Required? |
|---|---|---|---|
| 1 | `{"method":"_internal.hello"}` (28 bytes) | `{"method":"_internal.hellores"}` (31 bytes) | **YES** [C] |
| 2 | `{"method":"_internal.helper_ready"}` (may not appear) | *(no reply — log only)* | n/a [C] |
| 3 | `{"id":R,"method":"local.query_status","params":""}` | `{"id":R,"method":"local.status","params":"cloud_connected"}` | **YES** — drives the app's "online/engaged" state [C] |
| 4 | `{"id":R,"method":"local.query_time","params":""}` | `{"id":R,"method":"local.time","params":<unix_seconds>}` | recommended [C/?] |
| 5 | `{"id":R,"method":"local.query_did","params":""}` | `{"id":R,"method":"local.did","params":<did>}` | recommended; **param shape [?]** |

Rules:
- **Always reply `{"method":"_internal.hellores"}` to every `_internal.hello`.** (Stock code has a race-filter that can drop a hello, but "always answer" is the safe superset.) The hellores literal is `{"method":"_internal.hellores"}` with **no `id`, no `params`** — send verbatim. **[C]**
- **Echo the request's integer `id`** in every `local.*` answer. `local.query_status` **requires** an integer `id` or stock rejects it; the app always supplies one. **[C]**
- `params:"cloud_connected"` puts the app into the fully-connected state (sets internal state, triggers its time/did queries, `set_connect_net(1)`). Valid words the app accepts: `wifi_ap_mode, wifi_connecting, wifi_connected, wifi_failed, cloud_connected, cloud_retry, internet_failed`. Use **`cloud_connected`**. **[C]**
- `_internal.*` provisioning (`req_didkeymac`/`res_didkeymac`, `update_dtoken`/`token_updated`, `request_ot_config`/`res_ot_config`, wifi_*): **only exercised on an unbound/uncredentialed robot. An already-bound robot does not need them. Ignore any `_internal.*` you don't model** (stock logs-and-ignores unknowns). No crypto. **[C]**
- `_sync.gen_tmp_url_v3` / `_sync.get_devicelog_url` / `_sync.gen_presigned_url_v3` (app may send to get cloud upload URLs): **ignore or reply with an error** → app simply skips the cloud upload. Not needed for control. **[C]**
- Optional keepalive: stock re-emits `hellores` periodically (~every 50 ticks). Replying to each incoming hello is sufficient; unsolicited periodic `hellores` is a harmless belt-and-suspenders. **[I]**

### `local.did` / `local.time` param shapes — the one handshake uncertainty
- `local.time`: stock template is `{"id":%d,"method":"local.time","params":%d}` → **params = a bare unix-seconds number**; the app calls `settimeofday`. Send current epoch seconds. Clear enough. **[C]**
- `local.did`: stock template is `{"id":%d,"method":"local.did","params":%lld}` → **params = a bare number (the device id)**. BUT the app-side `do_handle_did` also derives an AES key and writes the did to `/data/etc/sysconfig/miiot/device.uid` — `micloudtcp` reports the params "may carry key material" (sub-shape not fully decoded). **[?]** For read-only control you likely don't need a valid did at all (see §4). First try the numeric form; if the app misbehaves, this is the first thing to decode on the live robot.

---

## 3. CONTROL — MIOT get / set / action

All three are **methods we SEND to the app**; the app executes and returns a `result` with the **same `id`**. The app's dispatcher (`do_other_msg_func`) is a flat `strcmp` chain with **no auth/state/order gate** — it reads only `method`, `id`, `params`. **[C]**

Field types: `did` = **string**; `siid`/`piid`/`aiid`/`eiid`/`code` = **int**; `value` = typed JSON (number/bool/string per property); `in`/`out`/`arguments` = arrays.

App validity check on each element (`parser_params_siid_piid`): **`siid ∈ {1..14} or 99`, `piid > 0`** — else the element gets a nonzero `code` and no `value`. **[C]**

### (a) get_properties  — READ
**Send** (`params` = **array**):
```json
{"id":1,"method":"get_properties","params":[{"did":"0","siid":3,"piid":1},{"did":"0","siid":2,"piid":1}]}
```
- `did` in the request is **ignored** for get (can be any string placeholder, or omitted); only `siid`/`piid` are read.

**App replies** (`result` = **array**, same length & order as request):
```json
{"id":1,"result":[{"did":"<devid>","siid":3,"piid":1,"code":0,"value":<v>},{"did":"<devid>","siid":2,"piid":1,"code":0,"value":<v>}]}
```
- Per item: `did` is the device's real id (from app state, not your request). `code:0` = ok. **`value` is OMITTED when `code != 0`** (unreadable). **[C]**

### (b) set_properties — WRITE
**Send** (`params` = **array**):
```json
{"id":2,"method":"set_properties","params":[{"did":"0","siid":S,"piid":P,"value":<v>}]}
```
- `value`'s JSON type must match the property's native type. Element skipped if `value` missing or siid/piid invalid. `did` ignored (as for get).

**App replies** (`result` = **array**; set items have **NO `value`**):
```json
{"id":2,"result":[{"did":"<devid>","siid":S,"piid":P,"code":C}]}
```
- `code:0` = ok. Empty `params` → `{"id":2,"result":[]}`. `siid==99` writes are **deferred** (reply `code:0` sent first, actuation happens after). **[C]**

### (c) action — INVOKE
**Send** (`params` = **object**, not array):
```json
{"id":3,"method":"action","params":{"did":"<devid>","siid":S,"aiid":A,"in":[]}}
```
- `in` = input-args array (`[]` if none). **`did` IS used here**: the *first* `action` carrying a `did` binds the app's device identity (`setDeviceID`) if not already set — so supply a real/consistent did string once you know it; before that, reads still work (see §4).

**App replies** (`result` = **object**):
```json
{"id":3,"result":{"out":[ ... ],"code":0}}
```
- `code:0` = ok (constant on success); `out` = action output array (empty array if none). `siid`/`aiid`/`did` **may** also appear in `result` (lower-confidence). Only `code` need be checked. **[C / siid-aiid-did echo: ?]**

### Unsolicited pushes (app → us) — consume, do NOT reply
```json
{"id":<rand>,"method":"properties_changed","params":[{"did":"<devid>","siid":S,"piid":P,"value":<v>}, ...]}
{"id":<rand>,"method":"event_occured","params":{"did":"<devid>","siid":S,"eiid":E,"arguments":[{"piid":P,"value":<v>}, ...]}}
```
- Fresh `rand()` id, no response callback → **no ack/reply expected**. This is your live state stream (battery %, status, faults, position, etc.). **[C]**

### siid/piid/aiid numbers
The firmware names confirm the control surface exists (`do_vacuum_action`, `do_set_fan_level`, `do_sweep_start_room`, `do_battery_action`, …) but **the numeric spec is NOT in these binaries** — take siid/piid/aiid from the provided Valetudo adapter: `backend/lib/robots/dreame/DreameMiotServices.js` and `XiaomiB108glValetudoRobot.js`. Valetudo's wire shapes match this binary exactly (`DreameMiotHelper.js`). **[C]**

---

## 4. SIGNING / AUTH — GO / NO‑GO

### VERDICT: **GO. No local authentication of any kind.**
An unauthenticated impostor bound to `:54322` can issue `get/set/action` with **no signature, token, challenge, nonce, or MJAC**. Decisive evidence: **[C — very high]**
- The component that *executes* commands (the app, `MiCloudTcp`) verifies **nothing** inbound beyond "JSON has a `method`." `recv_iot_message` → `do_other_msg_func` contains **no decrypt, no HMAC, no signature/MAC compare, no `memcmp` against a secret, no auth/state flag.** It pulls `id`+`params` and calls the handler. Actuation (`set_property` → `register_icloud_*_callback` → `do_vacuum_action` etc.) is real and unguarded.
- The component that *has* crypto (`miio_client`) is a **blind relay** for the command verbs (it doesn't even contain the strings `get_properties`/`set_properties`/`action`). All MSC/PSK signing, `didkeymac`, `bind`, pincode, MJAC machinery is **device↔cloud attestation / provisioning only**, and we replace `miio_client` entirely, bypassing the cloud. `_internal.hello`→`hellores` carries no token.

### Blockers — none are cryptographic; the practical ones:
1. **Port ownership** — stop stock `miio_client` first (§0).
2. **Fresh `id`** — use ids not pending in the app's response map so commands hit the command path, not a response callback (§1.4). (Routing detail, not a barrier.)
3. **Liveness/engagement caveat [?, medium]** — statically there is **no** ordering gate (a command at any time is dispatched), but it's unconfirmed whether the app needs to *believe it's connected* before it acts. Mitigation is trivial and recommended: complete the handshake and answer `local.query_status` → `cloud_connected`. This is the only soft risk; verify on the live robot.
4. You generally **do not need a valid `did`/key** to *read* (`did` is ignored for get/set; the response did comes from the app's own state). You only bind device identity via the first `action` with a `did`.

**MJAC/secure-chip is irrelevant to local control.** Do not go down the cert-pinning/MJAC path.

---

## 5. METHOD CATALOG

Dir = direction relative to our server. "Reply" = what we must send.

| Method | Dir | Shape (abridged) | Our action / reply | Conf |
|---|---|---|---|---|
| `_internal.hello` | app→us | `{"method":...}` (no id) | reply `{"method":"_internal.hellores"}` | C/X |
| `_internal.hellores` | us→app | `{"method":...}` (no id) | (our reply) | C |
| `_internal.helper_ready` | app→us | no id | no reply (log) | C |
| `_internal.*` (provisioning: req_didkeymac, update_dtoken, request_ot_config, wifi_*, reboot, info…) | both | various | **ignore** (unbound-robot only) | C |
| `local.query_status` | app→us | `{"id":R,...,"params":""}` | reply `local.status` `params:"cloud_connected"` | C |
| `local.status` | us→app | `{"id":R,"method":"local.status","params":"<word>"[,"oob_capability":U]}` | (our reply; use plain form) | C |
| `local.query_time` | app→us | `{"id":R,...}` | reply `{"id":R,"method":"local.time","params":<unixsec>}` | C |
| `local.query_did` | app→us | `{"id":R,...}` | reply `{"id":R,"method":"local.did","params":<did>}` | C / shape ? |
| `local.query_country/prov_status/qr_code` etc. | app→us | — | stub/ignore (not needed) | M |
| `local.bind` | us→app | `{"method":"local.bind","result":"ok","reason":0}` (no id) | only for binding flow; not needed for control | C |
| **`get_properties`** | **us→app** | `{"id":N,"method":"get_properties","params":[{did,siid,piid}…]}` | app returns `{"id":N,"result":[{did,siid,piid,code,value}…]}` | C |
| **`set_properties`** | **us→app** | `{"id":N,...,"params":[{did,siid,piid,value}…]}` | app returns `{"id":N,"result":[{did,siid,piid,code}…]}` (no value) | C |
| **`action`** | **us→app** | `{"id":N,...,"params":{did,siid,aiid,in:[…]}}` | app returns `{"id":N,"result":{out:[…],code}}` | C |
| `properties_changed` | app→us | `{"id":rand,...,"params":[{did,siid,piid,value}…]}` | consume, **no reply** (state stream) | C |
| `event_occured` | app→us | `{"id":rand,...,"params":{did,siid,eiid,arguments:[{piid,value}…]}}` | consume, **no reply** | C |
| `_sync.gen_tmp_url_v3` / `get_devicelog_url` / `gen_presigned_url_v3` | app→us | request | ignore/error (app skips cloud upload) | C |
| `miIO.ota/get_ota_state/get_ota_progress/set_auto_upgrade/reboot/restore`, `set_dlog_switch`, `async_device_feedback_log` | us→app | — | not needed for basic control | C |

Out of scope entirely (cloud-side / stock-internal, never on our socket): `_otc.*`, `_async.*`, `user.*`, cloud `miIO.*`, legacy `props`/`event.%s`.

---

## 6. OPEN QUESTIONS — verify empirically on the live robot

1. **[?] Liveness gate** — does the app require `local.status:"cloud_connected"` (or a `did`/`time` answer) before it will service `get_properties`? Statically ungated; confirm a bare post-handshake `get_properties` elicits a `result`. (Primary risk.)
2. **[?] `local.did` params sub-shape** — bare number (miio_client template `%lld`) vs. object carrying key material (`do_handle_did` derives an AES key + writes `device.uid`). Capture the app's `local.query_did` and try the numeric form; decode the real shape only if reads/actions misbehave.
3. **[?] Whether `local.query_did`/`local.query_time` must be answered at all** for read-only control (likely not).
4. **[?] Who emits `_internal.hello`** and whether it's on the same connection as `local.*`/MIOT or a parallel helper connection — doesn't change our code (same router per connection) but determines whether to expect 1 or 2 connections from the `wifi_app_server` process. Confirm by connection-counting.
5. **[?] Concatenated-object handling by the app** — we avoid it (one object per write); confirm no need to batch.
6. **[?] Does the app ack `properties_changed`/`event_occured`?** Assumed no; confirm nothing stalls if we stay silent.
7. **[?] `action` result** — does `out`/`result` echo `siid`/`aiid`/`did`? (We only need `code`.)
8. **Numbers** — confirm battery = siid 3/piid 1 and status = siid 2/piid 1 against `DreameMiotServices.js` for this exact model, and read the status enum's meaning.

---

## 7. CONCRETE FIRST TEST — handshake, then READ-ONLY battery + status

READ-only: no `set_properties`, no `action`, no movement — bumper-safe. Exact bytes to `write()` (one object per write, no trailing newline). `R#` = echo the integer `id` from the corresponding inbound request.

**Setup:** stop stock `miio_client`; `bind`/`listen` `127.0.0.1:54322`; `accept()`.

**Step 1 — reply to hello.** Inbound `{"method":"_internal.hello"}` (28 B). Send (31 B):
```
{"method":"_internal.hellores"}
```

**Step 2 — reply to status poll.** Inbound `{"id":R1,"method":"local.query_status","params":""}`. Send (echo `R1`):
```
{"id":R1,"method":"local.status","params":"cloud_connected"}
```

**Step 3 — (if they arrive) satisfy time/did.** These may follow immediately after Step 2.
Inbound `{"id":R2,"method":"local.query_time","params":""}` → send (`<epoch>` = current unix seconds):
```
{"id":R2,"method":"local.time","params":<epoch>}
```
Inbound `{"id":R3,"method":"local.query_did","params":""}` → send (numeric did; placeholder `0` acceptable for a read test — see OQ#2):
```
{"id":R3,"method":"local.did","params":0}
```
(If the app ignores an unanswered did/time, that's fine for a read — proceed regardless.)

**Step 4 — the read.** Send one `get_properties` with both props (id `1`, our monotonic counter; `did` placeholder is ignored for get):
```
{"id":1,"method":"get_properties","params":[{"did":"0","siid":3,"piid":1},{"did":"0","siid":2,"piid":1}]}
```
(Equivalently split into two calls id `1` and id `2` to isolate each prop.)

**Step 5 — read the reply**, matched by `id":1`, brace-scanned off the socket. Expect:
```
{"id":1,"result":[{"did":"<devid>","siid":3,"piid":1,"code":0,"value":<battery 0-100>},{"did":"<devid>","siid":2,"piid":1,"code":0,"value":<status enum>}]}
```
Success criteria: a `result` array of length 2 arrives with `code:0` and a numeric `value` for each. `code:0` + sane battery (0–100) = **end-to-end local read proven**. A per-item nonzero `code` with no `value` = that siid/piid is wrong for this model (re-check against `DreameMiotServices.js`), not a protocol failure. No reply at all = investigate the liveness gate (OQ#1) — re-confirm Step 2 was answered with `cloud_connected`.

After this passes, the same socket + fresh ids drive `set_properties`/`action`, and `properties_changed`/`event_occured` give you the live state feed to layer Valetudo/MQTT on top.