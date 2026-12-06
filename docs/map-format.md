# Map reverse engineering

How the project gets the **app-quality** map locally: intercept the processed map the
robot would upload to the cloud, decrypt it, and render it. This is what makes the local
web UI's map look like the Xiaomi app's instead of a rough occupancy grid.

> Per-device AES keys are **not** in this repo. The values below are structural
> (formats, offsets, the shared IV constant); your device's keys you obtain yourself
> (see [Getting the keys](#getting-the-keys)).

---

## Two map sources

| | On-disk `bmap` (`/data/hoslam/MAP_*`) | Cloud map-upload object |
|---|---|---|
| When | persisted per saved map | produced during a clean |
| Room polygons | **plaintext** → used for `/map` | included |
| Occupancy / grid | **AES-ECB**, per-device runtime key | included (full raster) |
| Quality | raw | **app-quality** (segmented rooms, furniture) |

The upload object is the good one, so the daemon captures it.

---

## Capturing the upload (cloud emulation)

During a clean the control app uploads the processed map to Xiaomi's cloud storage via a
two-call dance, which the daemon answers itself:

1. App → `_sync.gen_tmp_url_v3` `{indexes:[0,1]}` and `_sync.gen_presigned_url_v3`
   `{suffix:"bin"}` — "give me an upload URL."
2. Daemon responds with a **Valetudo-shaped** result pointing at *its own* HTTP handler:
   ```
   result = { ok: true, <suffix||"urls">: [ { url, obj_name, method:"PUT",
              expires_time, pwd:"helloworld" } ] }
   ```
   (The `batch_gen_room_up_url` variant returns a bare array.) The URL is
   `http://127.0.0.1/mapup?...&suffix=&index=&method=PUT`.
3. App → **HTTP PUT** the map bytes to that URL. The daemon's `/mapup` handler saves the
   body to `/data/rusttest/mapobj_<suffix>_<index>.bin`.

The first version of the response was rejected because it returned a bare `result:[...]`
array — the robot kept re-requesting. Wrapping it under a key (per Valetudo's
`MiioValetudoRobot.onIncomingCloudMessage`) fixed it. Emulating this also stops the clean
from **stalling** when the real cloud is blocked.

---

## Map-object format

```
{ "version": 2, "data": base64( AES-128-CBC( zlib( JSON ) ) ) }
```

Decrypt pipeline:

```
raw   = base64_decode(data)
plain = zlib_inflate( AES_128_CBC_decrypt(raw, key, iv) )
json  = parse(plain)
```

- **IV** = the ASCII string `"ABCDEF1234123412"` (16 bytes). This is a shared firmware
  constant (also the salt in the key derivation), the same on every unit.
- **key** = per-device (see below).

Decoded JSON (the fields the renderer uses):

| field | meaning |
|---|---|
| `map_id` | which saved map this is |
| `width`, `height` | grid size in cells |
| `resolution` | mm per cell |
| `origin_x`, `origin_y` | grid origin, **mm** |
| `have_pile`, `pile_x`, `pile_y`, `pile_yaw` | dock pose, **mm** |
| `map_data` | `base64(zlib(raster))`; raster = **1 byte/cell = room id** (`grid_id` 3–12); `0` = unknown/furniture hole, `1` = free |
| `map_room_info[]` | `{grid_id, room_id, color}` |
| `room_attrs[]` | `{id, room_name, fan_level, water_level, clean_mode, clean_times, mop_mode, on}` |

### Frame conventions (these cost real debugging)

- **Everything spatial is in millimetres** — origin, resolution, dock, *and* live robot
  pose (`siid7`/`piid4`). Divide by 1000 for metres. (Proven mid-clean: pose `[4030,880]`
  = 4.03 m, 0.88 m.)
- The raster is **Y-down**: data-row 0 is drawn at the display *top*. Overlays (dock,
  robot) are placed by `(col, row)` directly, with `row = (world_y − origin_y) / res` and
  **no** Y flip. Getting this wrong puts the dock on the wrong wall.

---

## Getting the keys

The AES keys are derived inside the firmware, not stored in any config. Brute-forcing
failed (tried ~50 derivations). What worked is a **process-memory grab**: a static ptrace
helper breaks on the firmware's map-encrypt function and reads the key straight out of
RAM.

- `libsweep_iot.so` : `MiCloudTcp::encrypt_aes_msg` @ `+0x2ad18` — breakpoint here; the
  16-byte key is in the register/stack dump at entry.
- `upload_encrypt_msg` @ `0x2afcc` = `zlib → encrypt_aes_msg → base64`.
- `get_vacuum_aes_key_info` @ `0x2a5d8` = derives the key from the hardcoded
  `"ABCDEF1234123412"` + device id via MD5 + model.
- Build the grabber with musl-static (`zig cc -target arm-linux-musleabihf -static`);
  glibc-dynamic segfaults on this target. `ptrace_scope` is unrestricted on the robot.

Your key will differ from mine. Put it in `/data/rusttest/mapup.key` (or `B108GL_MAPUP_KEY`)
and the on-disk `bmap` key in `/data/rusttest/map.key` (or `B108GL_MAP_KEY`).

---

## Rendering

The daemon's `/api/appmap` finds the newest captured `mapobj_*.bin` whose decoded
`map_id` matches the active map, decodes it, and returns `{map_id, w, h, res_m, ox_m,
oy_m, pile, rooms, room_attrs, cells(base64 raster)}`. The `/map` page rasterises it
(room id → HSV palette, `0` = dark furniture, `1` = light), labels rooms at their
centroids, draws the dock and the live robot pose, and hosts the room editor (clean /
merge / rename).
