//! S20+ map: decode the captured map-upload object and convert it to a
//! [`ValetudoMap`].
//!
//! During a clean the robot uploads a processed map object
//! `{"version":2,"data": base64(AES-128-CBC(zlib(JSON)))}` (captured to
//! `/data/rusttest/mapobj_*.bin`). The inner JSON is a room-segmented occupancy
//! raster (1 byte/cell = room grid_id; 0 = unknown/furniture, 1 = free) plus the
//! grid origin/resolution (mm), the dock pose and the room table. We decrypt it
//! (per-device key, fixed IV) and rebuild Valetudo's pixel layers + entities.
//! See the repo's map-format notes for the full reverse engineering.

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;
use valetudo_types::map::{
    entity_type, EntityClass, LayerType, MapEntity, MapLayer, MapSize, ValetudoMap,
};
use valetudo_types::MetaData;

const MAP_DIR: &str = "/data/rusttest";
/// Fixed IV (also the key-derivation salt in firmware); same on every unit.
const IV: &[u8; 16] = b"ABCDEF1234123412";

fn mapup_key() -> Option<[u8; 16]> {
    let raw = std::env::var("B108GL_MAPUP_KEY")
        .ok()
        .or_else(|| std::fs::read_to_string("/data/rusttest/mapup.key").ok())?;
    let hex: String = raw.chars().filter(char::is_ascii_hexdigit).collect();
    if hex.len() < 32 {
        return None;
    }
    let mut k = [0u8; 16];
    for i in 0..16 {
        k[i] = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(k)
}

/// Lenient standard-base64 decode (ignores non-alphabet bytes, padding optional).
fn b64_decode(s: &str) -> Vec<u8> {
    let mut t = [255u8; 256];
    for (i, c) in b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
        .iter()
        .enumerate()
    {
        t[*c as usize] = i as u8;
    }
    let (mut buf, mut bits) = (0u32, 0u32);
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    for &c in s.as_bytes() {
        let v = t[c as usize];
        if v == 255 {
            continue;
        }
        buf = (buf << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    out
}

fn aes_cbc_dec(data: &[u8], key: &[u8; 16], iv: &[u8; 16]) -> Vec<u8> {
    use cbc::cipher::generic_array::GenericArray;
    use cbc::cipher::{BlockDecryptMut, KeyIvInit};
    type Dec = cbc::Decryptor<aes::Aes128>;
    let mut dec = Dec::new(key.into(), iv.into());
    let n = data.len() / 16 * 16;
    let mut out = data[..n].to_vec();
    for chunk in out.chunks_mut(16) {
        dec.decrypt_block_mut(GenericArray::from_mut_slice(chunk));
    }
    out
}

fn inflate_zlib(data: &[u8]) -> Option<Vec<u8>> {
    miniz_oxide::inflate::decompress_to_vec_zlib(data).ok()
}

/// Decode a captured map object into its inner JSON.
pub fn decode_mapobj(raw: &[u8]) -> Option<Value> {
    let j: Value = serde_json::from_slice(raw).ok()?;
    let data = j.get("data")?.as_str()?;
    let ct = b64_decode(data);
    if ct.len() < 16 {
        return None;
    }
    let key = mapup_key()?;
    let pt = aes_cbc_dec(&ct, &key, IV);
    let inflated = inflate_zlib(&pt)?;
    serde_json::from_slice(&inflated).ok()
}

/// Newest captured map object (by mtime) that carries a raster (`map_data`).
pub fn load_latest(dir: &Path) -> Option<Value> {
    let mut files: Vec<(std::time::SystemTime, std::path::PathBuf)> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| {
            let n = e.file_name();
            let n = n.to_string_lossy();
            n.starts_with("mapobj_") && n.ends_with(".bin")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0)); // newest first
    for (_, path) in files {
        if let Some(j) = std::fs::read(&path).ok().and_then(|b| decode_mapobj(&b)) {
            if j.get("map_data").and_then(Value::as_str).is_some() {
                return Some(j);
            }
        }
    }
    None
}

/// mtime of the newest `mapobj_*.bin`, to skip re-decoding an unchanged map.
pub fn latest_mtime(dir: &Path) -> Option<std::time::SystemTime> {
    let mapobjs = std::fs::read_dir(dir).ok().into_iter().flatten().flatten().filter(|e| {
        let n = e.file_name();
        let n = n.to_string_lossy();
        n.starts_with("mapobj_") && n.ends_with(".bin")
    });
    // Also watch the local room-name overrides, so a rename re-renders the map.
    let names = std::fs::metadata(dir.join("roomnames.json")).ok();
    mapobjs
        .filter_map(|e| e.metadata().ok()?.modified().ok())
        .chain(names.and_then(|m| m.modified().ok()))
        .max()
}

pub fn map_dir() -> &'static Path {
    Path::new(MAP_DIR)
}

/// Parse a captured clean-path object into segments of Valetudo-cm points.
///
/// Unlike the map raster, the path object is `base64(zlib(records))` (no
/// `{"version","data":AES}` wrapper). Each 9-byte record is `[u8 type][i32-le
/// x_mm][i32-le y_mm]`, type 2 = pen-up move (start a segment), 3 = line-to.
/// Returns one flat `[x0,y0,x1,y1,…]` list (cm) per segment.
fn parse_path(raw: &[u8]) -> Option<Vec<Vec<i64>>> {
    // The map object is JSON; only the path object is raw base64.
    if raw.first().copied() == Some(b'{') {
        return None;
    }
    let text = std::str::from_utf8(raw).ok()?;
    let data = inflate_zlib(&b64_decode(text))?;
    if data.is_empty() || data.len() % 9 != 0 {
        return None;
    }
    let cm = |v: i32| (v as f64 / 10.0).round() as i64;
    let mut segments: Vec<Vec<i64>> = Vec::new();
    for rec in data.chunks_exact(9) {
        let t = rec[0];
        if t != 2 && t != 3 {
            return None; // not a path object
        }
        let x = cm(i32::from_le_bytes([rec[1], rec[2], rec[3], rec[4]]));
        let y = cm(i32::from_le_bytes([rec[5], rec[6], rec[7], rec[8]]));
        if t == 2 || segments.is_empty() {
            segments.push(Vec::new()); // pen-up: start a new polyline
        }
        let seg = segments.last_mut().unwrap();
        seg.push(x);
        seg.push(y);
    }
    Some(segments)
}

/// The newest captured clean-path object, as `path` map entities (one per
/// pen-up segment). Empty if none has been captured yet.
pub fn load_latest_path_entities(dir: &Path) -> Vec<MapEntity> {
    let mut files: Vec<(std::time::SystemTime, std::path::PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .filter(|(_, p)| p.extension().and_then(|e| e.to_str()) == Some("bin"))
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0)); // newest first
    for (_, p) in files {
        if let Some(segments) = std::fs::read(&p).ok().and_then(|b| parse_path(&b)) {
            let mut out = Vec::new();
            for seg in segments {
                if seg.len() >= 4 {
                    if let Ok(e) =
                        MapEntity::new(EntityClass::Path, entity_type::PATH, seg, MetaData::new())
                    {
                        out.push(e);
                    }
                }
            }
            if !out.is_empty() {
                return out;
            }
        }
    }
    Vec::new()
}

/// Local room-name overrides, keyed by grid_id (as a string). The robot's own
/// `room_name` is cloud-only and empty when running cloud-free, so renames are
/// kept here and applied by the map renderer. Reversible; no robot state.
pub fn room_name_overrides() -> HashMap<String, String> {
    std::fs::read_to_string(map_dir().join("roomnames.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<HashMap<String, String>>(&s).ok())
        .unwrap_or_default()
}

/// Store a local room name for `grid_id`.
pub fn set_room_name(grid_id: &str, name: &str) -> Result<(), String> {
    let mut m = room_name_overrides();
    m.insert(grid_id.to_string(), name.to_string());
    let data = serde_json::to_vec(&m).map_err(|e| e.to_string())?;
    std::fs::write(map_dir().join("roomnames.json"), data).map_err(|e| e.to_string())
}

/// Local saved-map name overrides, keyed by map id (as a string). Same idea as
/// room names: the robot's own `map_name` isn't editable when running
/// cloud-free, so a user rename is kept here and applied by `maps_list`.
/// Reversible; no robot state.
pub fn map_name_overrides() -> HashMap<String, String> {
    std::fs::read_to_string(map_dir().join("mapnames.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<HashMap<String, String>>(&s).ok())
        .unwrap_or_default()
}

/// Store a local display name for saved map `id`; an empty name clears the
/// override (reverting to the robot's own name).
pub fn set_map_name(id: i64, name: &str) -> Result<(), String> {
    let mut m = map_name_overrides();
    let name = name.trim();
    if name.is_empty() {
        m.remove(&id.to_string());
    } else {
        m.insert(id.to_string(), name.to_string());
    }
    let data = serde_json::to_vec(&m).map_err(|e| e.to_string())?;
    std::fs::write(map_dir().join("mapnames.json"), data).map_err(|e| e.to_string())
}

/// Resolve a Xiaomi map index (the id Valenada shows, e.g. 1/2) to the internal
/// SLAM map id (e.g. 6/7) by reading the firmware's maplist cache.
pub fn map_id_for_index(index: i64) -> Option<i64> {
    let s = std::fs::read_to_string("/data/mi_robot/maplist_config").ok()?;
    let j: Value = serde_json::from_str(&s).ok()?;
    for m in j.get("map_info")?.as_array()? {
        if m.get("index").and_then(Value::as_i64) == Some(index) {
            return m.get("map_id").and_then(Value::as_i64);
        }
    }
    None
}

/// Send the firmware's own "set map name" command to `demo_rplidar` (SLAM) over
/// the SysV message queue it listens on — replicates
/// `arobot_dev_slam_rp_cmd_set_map_name` in `wifi_app_server`. This renames the
/// map AUTHORITATIVELY: SLAM writes the name into `/data/hoslam/MAP_<id>`, so it
/// persists and is visible to the Xiaomi app. The maplist cache (what MIOT 7/5
/// serves) only regenerates on the next reboot/map-op, so callers also keep a
/// local override for instant display. `map_id` is the internal SLAM id (see
/// [`map_id_for_index`]). Queue: `ftok("/", 14)`; message `mtype 70`, `mtext` =
/// `{u32 cmd=76, u32 0, u32 map_id, char name[64]}`.
pub fn slam_set_map_name(map_id: i64, name: &str) -> Result<(), String> {
    #[repr(C)]
    struct Msg {
        mtype: libc::c_long,
        mtext: [u8; 76],
    }
    let path = std::ffi::CString::new("/").map_err(|e| e.to_string())?;
    unsafe {
        let key = libc::ftok(path.as_ptr(), 14);
        if key == -1 {
            return Err("ftok failed".into());
        }
        let q = libc::msgget(key, 0o666);
        if q == -1 {
            return Err("msgget failed (slam queue not present)".into());
        }
        let mut m = Msg {
            mtype: 70,
            mtext: [0u8; 76],
        };
        m.mtext[0..4].copy_from_slice(&76u32.to_le_bytes()); // cmd id
        m.mtext[8..12].copy_from_slice(&(map_id as u32).to_le_bytes());
        let nb = name.as_bytes();
        let n = nb.len().min(63);
        m.mtext[12..12 + n].copy_from_slice(&nb[..n]); // null-terminated by zero-init
        if libc::msgsnd(q, &m as *const _ as *const libc::c_void, 76, 0) == -1 {
            return Err("msgsnd failed".into());
        }
    }
    Ok(())
}

/// Convert a decoded map object into a [`ValetudoMap`]. `pose` is the live robot
/// pose `(x_mm, y_mm, angle_deg)`, if known.
pub fn to_valetudo_map(j: &Value, pose: Option<(f64, f64, f64)>) -> Option<ValetudoMap> {
    let f = |k: &str| j.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    let width = f("width") as usize;
    let height = f("height") as usize;
    let res_mm = f("resolution");
    if width == 0 || height == 0 || res_mm <= 0.0 {
        return None;
    }
    let raster = inflate_zlib(&b64_decode(j.get("map_data")?.as_str()?))?;
    if raster.len() < width * height {
        return None;
    }

    let pixel_size = (res_mm / 10.0).round().max(1.0) as i64; // cm per pixel
    let ox_cells = (f("origin_x") / res_mm).round() as i64;
    let oy_cells = (f("origin_y") / res_mm).round() as i64;

    // grid_id -> room_id, and room_id -> name
    let mut room_of: HashMap<u8, i64> = HashMap::new();
    if let Some(arr) = j.get("map_room_info").and_then(Value::as_array) {
        for r in arr {
            if let (Some(g), Some(rid)) = (
                r.get("grid_id").and_then(Value::as_i64),
                r.get("room_id").and_then(Value::as_i64),
            ) {
                room_of.insert(g as u8, rid);
            }
        }
    }
    let mut name_of: HashMap<i64, String> = HashMap::new();
    if let Some(arr) = j.get("room_attrs").and_then(Value::as_array) {
        for r in arr {
            if let Some(id) = r.get("id").and_then(Value::as_i64) {
                if let Some(n) = r.get("room_name").and_then(Value::as_str) {
                    if !n.is_empty() {
                        name_of.insert(id, n.to_string());
                    }
                }
            }
        }
    }

    // Local rename overrides (the robot's room_name is cloud-only and empty
    // when running cloud-free), keyed by grid_id. See `set_room_name`.
    let overrides = room_name_overrides();

    // gather pixels in Valetudo pixel coords (cell + origin offset, y-down)
    let mut floor: Vec<i64> = Vec::new();
    let mut segs: BTreeMap<u8, Vec<i64>> = BTreeMap::new();
    let (mut maxpx, mut maxpy) = (0i64, 0i64);
    for row in 0..height {
        let base = row * width;
        for col in 0..width {
            let v = raster[base + col];
            if v == 0 {
                continue; // unknown / furniture hole
            }
            let px = col as i64 + ox_cells;
            let py = row as i64 + oy_cells;
            maxpx = maxpx.max(px);
            maxpy = maxpy.max(py);
            if v >= 3 {
                segs.entry(v).or_default().extend([px, py]);
            } else {
                floor.extend([px, py]); // 1 = free, unsegmented
            }
        }
    }

    let mut layers: Vec<MapLayer> = Vec::new();
    if let Ok(l) = MapLayer::new(LayerType::Floor, &floor, MetaData::new()) {
        layers.push(l);
    }
    for (g, px) in segs {
        // The segment id is the grid_id (3..12) — that's what the room-sweep
        // action consumes. The name is keyed by the grid_id's room_id.
        let rid = room_of.get(&g).copied().unwrap_or(g as i64);
        let mut md = MetaData::new();
        md.insert("segmentId".into(), (g as i64).to_string().into());
        let name = overrides
            .get(&(g as i64).to_string())
            .cloned()
            .or_else(|| name_of.get(&rid).cloned());
        if let Some(n) = name {
            md.insert("name".into(), n.into());
        }
        if let Ok(l) = MapLayer::new(LayerType::Segment, &px, md) {
            layers.push(l);
        }
    }

    // entities (points in cm = world_mm / 10; origin cancels out)
    let mut entities = Vec::new();
    if j.get("have_pile").and_then(Value::as_i64) != Some(0) {
        entities.push(MapEntity::point(
            entity_type::CHARGER_LOCATION,
            (f("pile_x") / 10.0).round() as i64,
            (f("pile_y") / 10.0).round() as i64,
        ));
    }
    // Live robot pose when it is reporting one (while active); otherwise park the
    // robot marker on the dock, so it is always visible on the map.
    let robot = pose.or_else(|| {
        (j.get("have_pile").and_then(Value::as_i64) != Some(0))
            .then(|| (f("pile_x"), f("pile_y"), f("pile_yaw")))
    });
    if let Some((x, y, a)) = robot {
        let mut e = MapEntity::point(
            entity_type::ROBOT_POSITION,
            (x / 10.0).round() as i64,
            (y / 10.0).round() as i64,
        );
        // The firmware reports heading in milliradians; Valetudo wants degrees.
        let deg = (a / 1000.0).to_degrees().round() as i64;
        e.meta_data.insert("angle".into(), deg.rem_euclid(360).into());
        entities.push(e);
    }

    // The cleaning path (captured separately from the raster). Its points are
    // absolute world-mm → cm, the same frame as the charger/robot entities.
    entities.extend(load_latest_path_entities(map_dir()));

    let size = MapSize {
        x: (maxpx + 1) * pixel_size,
        y: (maxpy + 1) * pixel_size,
    };
    Some(ValetudoMap::new(
        MetaData::new(),
        size,
        pixel_size,
        layers,
        entities,
        uuid::Uuid::new_v4().to_string(),
    ))
}
