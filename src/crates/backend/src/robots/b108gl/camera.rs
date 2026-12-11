//! Non-disruptive camera tap for the S20+ GC0406 fisheye cameras, plus support
//! for an on-demand "active" mode.
//!
//! The `arobot-video` driver DMAs both cameras' V4L2 capture buffers into a
//! fixed CMA reserved region (`0x12400000`, 4 MiB). `/dev/mem` can read that
//! region (kernel 4.19 has no STRICT_DEVMEM block on it), so we read the SAME
//! frames whatever process is driving capture — WITHOUT opening the V4L2 device.
//!
//! - PASSIVE: while SLAM (`demo_rplidar`) navigates it streams the cameras, so
//!   the tap shows live frames with zero disruption.
//! - IDLE: docked, SLAM parks the cameras (no DMA) -> frames are frozen.
//! - ACTIVE: the daemon pauses SLAM and runs `vkeep` to keep the cameras
//!   streaming, so the tap goes live on demand (see daemon.rs orchestration).
//!
//! We don't hard-code buffer offsets: the two cameras have different widths
//! (front 680, side 800), so we scan the whole region and pick the most
//! coherent frame of the requested width. This is robust to whoever (SLAM or
//! vkeep) allocated the buffers and in what order.

use super::jpeg;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

const REGION_BASE: u64 = 0x1240_0000;
const REGION_LEN: usize = 0x40_0000;

pub struct Cam {
    pub w: usize,
    pub h: usize,
}

/// Camera descriptor by index (0 = front 680x380, 1 = side 800x480).
pub fn cam(n: u8) -> Option<Cam> {
    match n {
        0 => Some(Cam { w: 680, h: 380 }),
        1 => Some(Cam { w: 800, h: 480 }),
        _ => None,
    }
}

pub fn open_mem() -> std::io::Result<File> {
    File::open("/dev/mem")
}

/// Where `vserve` publishes clean, aligned frames in active mode.
pub fn shm_path(n: u8) -> String {
    format!("/dev/shm/cam{n}.gray")
}

/// Read a clean published frame if vserve is running (active mode). Returns the
/// raw luma (w*h); None when the file is absent/short (passive mode).
fn read_shm(c: &Cam, n: u8) -> Option<Vec<u8>> {
    let data = std::fs::read(shm_path(n)).ok()?;
    let frame = c.w * c.h;
    if data.len() >= frame {
        Some(data[..frame].to_vec())
    } else {
        None
    }
}

/// Read `buf.len()` bytes from physical REGION_BASE + `off`.
fn read_region(f: &mut File, off: usize, buf: &mut [u8]) -> std::io::Result<()> {
    f.seek(SeekFrom::Start(REGION_BASE + off as u64))?;
    f.read_exact(buf)
}

/// V4L2 page alignment. The capture driver (videobuf2-dma-contig) puts every
/// GREY frame in its own PAGE-aligned buffer within the CMA pool — confirmed by
/// VIDIOC_QUERYBUF: cam1 buffers pitch 0x5e000, cam0 0x40000, both multiples of
/// this. So every real frame starts on a 4 KiB boundary, and a read taken at a
/// page boundary that is a buffer start spans exactly one whole frame (the next
/// buffer starts past the 384000-byte frame). Reading at a NON-buffer offset
/// splices two captures -> a sharp interior discontinuity we detect and reject.
const PAGE: usize = 0x1000;

/// Mean |row - next_row| over the frame at `base`, sampling every 16th column.
/// Low means the data is spatially coherent AT THIS width; data read at the wrong
/// width (the other camera's frame) shears and reads notably higher.
fn row_seam(data: &[u8], base: usize, w: usize, h: usize) -> f64 {
    let cstep = 16usize;
    let (mut s, mut n) = (0u64, 0u64);
    let mut y = 0usize;
    while y + 1 < h {
        let r0 = base + y * w;
        let r1 = base + (y + 1) * w;
        let mut x = 0usize;
        while x < w {
            s += (data[r0 + x] as i64 - data[r1 + x] as i64).unsigned_abs();
            n += 1;
            x += cstep;
        }
        y += 1;
    }
    s as f64 / n.max(1) as f64
}

/// Variance of sampled pixels — a near-black parked/cleared buffer scores ~1, a
/// real captured frame hundreds. Rejects empty buffers.
fn frame_var(data: &[u8], base: usize, w: usize, h: usize) -> f64 {
    let cstep = 16usize;
    let (mut sum, mut ssq, mut n) = (0u64, 0u64, 0u64);
    let mut y = 0usize;
    while y < h {
        let r = base + y * w;
        let mut x = 0usize;
        while x < w {
            let a = data[r + x] as u64;
            sum += a;
            ssq += a * a;
            n += 1;
            x += cstep;
        }
        y += 1;
    }
    let n = n.max(1) as f64;
    (ssq as f64 / n - (sum as f64 / n).powi(2)).max(0.0)
}

/// Largest ABRUPT brightness step between the 8-row band just above and just
/// below any interior row. A DMA splice (two different captures joined at a buffer
/// seam) is a persistent level shift -> high; the thin structured-light laser line
/// averages out across the band -> low; a whole frame, even one with a GRADUAL
/// top-to-bottom brightness gradient, -> low (adjacent 8-row bands differ little).
/// This is what tells a torn splice apart from a legit bright line or gradient,
/// which plain row-seam/edge metrics cannot. Called only for the few real-frame
/// candidates, so the per-call Vec is cheap.
fn splice_step(data: &[u8], base: usize, w: usize, h: usize) -> f64 {
    const K: usize = 8;
    if h < 2 * K + 1 {
        return 0.0;
    }
    let cstep = 16usize;
    let mut cs = vec![0f64; h + 1]; // prefix sum of per-row mean brightness
    for y in 0..h {
        let r = base + y * w;
        let (mut s, mut n) = (0u64, 0u64);
        let mut x = 0usize;
        while x < w {
            s += data[r + x] as u64;
            n += 1;
            x += cstep;
        }
        cs[y + 1] = cs[y] + s as f64 / n.max(1) as f64;
    }
    let mut best = 0f64;
    let mut rr = K;
    while rr + K <= h {
        let up = (cs[rr] - cs[rr - K]) / K as f64;
        let lo = (cs[rr + K] - cs[rr]) / K as f64;
        let d = (up - lo).abs();
        if d > best {
            best = d;
        }
        rr += 1;
    }
    best
}

/// Pick a whole, correctly-sized frame for camera `c`. The capture driver puts
/// every GREY frame in its own PAGE-aligned vb2-dma-contig buffer (pitch 0x5e000
/// for cam1, 0x40000 for cam0), and BOTH cameras share this one CMA pool, so the
/// region holds whole frames of two widths on 4 KiB boundaries. We scan page
/// boundaries and keep a candidate only if it (a) holds real content (variance
/// above the near-black floor), (b) is coherent at THIS width AND more coherent
/// here than at the other camera's width — rejecting the other camera's frames
/// read at the wrong width (the sheared/striped artefact). Among the survivors we
/// take the smallest splice step: a whole buffer, not two frames joined at a seam.
/// Returns `(base, found)`; `found == false` means no whole frame is present
/// (cameras parked while docked, or every buffer mid-DMA) so the caller should
/// keep showing the last good frame.
const VAR_MIN: f64 = 40.0; // above the near-black parked-buffer floor (~1)
const COH_MAX: f64 = 3.0; // own row-seam of a coherent image (shear/noise reads higher)
const SPLICE_OK: f64 = 15.0; // below this the frame is whole; above it is spliced

/// Evaluate one candidate offset: Some(splice_step) if it is a real,
/// correctly-sized, coherent frame for `c` (passes the variance + wrong-width
/// tests); None otherwise. `ow/oh` is the other camera's geometry.
fn eval_candidate(data: &[u8], c: &Cam, ow: usize, oh: usize, b: usize) -> Option<f64> {
    let need = (c.w * c.h).max(ow * oh);
    if b + need > data.len() {
        return None;
    }
    if frame_var(data, b, c.w, c.h) < VAR_MIN {
        return None;
    }
    let own = row_seam(data, b, c.w, c.h);
    if own >= COH_MAX || own >= row_seam(data, b, ow, oh) {
        return None;
    }
    Some(splice_step(data, b, c.w, c.h))
}

/// Pick the least-spliced real frame among a set of candidate offsets.
fn pick_among<I: Iterator<Item = usize>>(data: &[u8], c: &Cam, cands: I) -> (usize, bool) {
    let (ow, oh) = if c.w >= 800 { (680usize, 380usize) } else { (800usize, 480usize) };
    let mut best: Option<(f64, usize)> = None;
    for b in cands {
        if let Some(sp) = eval_candidate(data, c, ow, oh, b) {
            if best.map_or(true, |(bs, _)| sp < bs) {
                best = Some((sp, b));
            }
        }
    }
    match best {
        Some((sp, base)) => (base, sp <= SPLICE_OK),
        None => (0, false),
    }
}

/// Full page-aligned scan — the fallback when the DMA register isn't live
/// (cameras parked while docked). Used by snapshots and host tests too.
fn pick_buffer(data: &[u8], c: &Cam) -> (usize, bool) {
    let (ow, oh) = if c.w >= 800 { (680usize, 380usize) } else { (800usize, 480usize) };
    let need = (c.w * c.h).max(ow * oh);
    if data.len() < need {
        return (0, false);
    }
    pick_among(data, c, (0..=data.len() - need).step_by(PAGE))
}

/// The r8-video capture controller's "current DMA buffer" register holds the
/// physical address of the buffer being filled right now (offset +0x10;
/// cam0 @ 0x40056010, cam1 @ 0x40064010). Reading it (busybox `devmem` uses
/// mmap, which /dev/mem allows for MMIO even though read() is blocked) lets us
/// grab just the live ring instead of scanning the whole region. Returns the
/// buffer's offset within our CMA region, or None when idle/parked (reg reads 0).
fn dma_cur_offset(n: u8) -> Option<usize> {
    let addr = if n == 0 { "0x40056010" } else { "0x40064010" };
    let out = std::process::Command::new("/sbin/devmem").arg(addr).output().ok()?;
    let txt = String::from_utf8_lossy(&out.stdout);
    let hex = txt.trim().trim_start_matches("0x").trim_start_matches("0X");
    let v = u64::from_str_radix(hex, 16).ok()?;
    if v >= REGION_BASE && v < REGION_BASE + REGION_LEN as u64 {
        Some((v - REGION_BASE) as usize)
    } else {
        None
    }
}

/// Candidate offsets around the live DMA buffer: the current buffer and its ring
/// neighbours (±3 buffers at the camera's pitch). The just-completed buffer is in
/// there; `pick_among` selects the cleanest. This is the whole speed win — a
/// handful of candidates instead of ~930 page-aligned positions.
fn dma_ring(c: &Cam, n: u8) -> Option<Vec<usize>> {
    let off = dma_cur_offset(n)?;
    let pitch = if c.w >= 800 { 0x5e000i64 } else { 0x40000i64 };
    Some(
        (-3..=3)
            .filter_map(|k| {
                let o = off as i64 + k * pitch;
                if o >= 0 {
                    Some(o as usize)
                } else {
                    None
                }
            })
            .collect(),
    )
}

/// Locate the freshest coherent frame within an already-read region and copy
/// its raw luma out. (Pure function — host-testable against a /dev/mem dump.)
pub fn extract_luma(data: &[u8], c: &Cam) -> Vec<u8> {
    let frame = c.w * c.h;
    if data.len() < frame {
        let mut v = data.to_vec();
        v.resize(frame, 0);
        return v;
    }
    let base = pick_buffer(data, c).0.min(data.len() - frame);
    data[base..base + frame].to_vec() // base 0 when none found: a dark frame, not noise
}

/// Read the whole region, locate the freshest coherent frame, return its luma.
pub fn grab_luma(f: &mut File, c: &Cam) -> std::io::Result<Vec<u8>> {
    let mut data = vec![0u8; REGION_LEN];
    read_region(f, 0, &mut data)?;
    Ok(extract_luma(&data, c))
}

/// Per-frame auto contrast-stretch. These sensors run very dark, so raw frames
/// look near-black; map the [0.5%, 99.5%] range onto [0,255].
pub fn auto_stretch(luma: &mut [u8]) {
    if luma.is_empty() {
        return;
    }
    let mut hist = [0u32; 256];
    for &b in luma.iter() {
        hist[b as usize] += 1;
    }
    let total = luma.len() as u32;
    let tail = (total / 200).max(1); // 0.5 %
    let (mut acc, mut lo, mut hi) = (0u32, 0u8, 255u8);
    for i in 0..256 {
        acc += hist[i];
        if acc >= tail {
            lo = i as u8;
            break;
        }
    }
    acc = 0;
    for i in (0..256).rev() {
        acc += hist[i];
        if acc >= tail {
            hi = i as u8;
            break;
        }
    }
    if hi <= lo {
        return;
    }
    let span = (hi - lo) as i32;
    for b in luma.iter_mut() {
        *b = (((*b as i32 - lo as i32) * 255 / span).clamp(0, 255)) as u8;
    }
}

/// Box-average downscale by integer factor `s` (1 = no-op). Cheap way to trade
/// resolution for a much faster encode + smaller frames on the weak CPU.
fn downscale(luma: &[u8], w: usize, h: usize, s: usize) -> (Vec<u8>, usize, usize) {
    if s <= 1 || w < s || h < s {
        return (luma.to_vec(), w, h);
    }
    let (nw, nh) = (w / s, h / s);
    let mut out = vec![0u8; nw * nh];
    let area = (s * s) as u32;
    for y in 0..nh {
        for x in 0..nw {
            let mut acc = 0u32;
            for dy in 0..s {
                let row = (y * s + dy) * w + x * s;
                for dx in 0..s {
                    acc += luma[row + dx] as u32;
                }
            }
            out[y * nw + x] = (acc / area) as u8;
        }
    }
    (out, nw, nh)
}

/// Gamma brighten for dim scenes: out = 255*(in/255)^(g/100). g<100 brightens
/// (lifts shadows/midtones); g==100 is a no-op. Applied after the stretch.
fn apply_gamma(luma: &mut [u8], g_percent: u8) {
    if g_percent == 100 {
        return;
    }
    let gamma = (g_percent as f32 / 100.0).clamp(0.2, 3.0);
    let mut lut = [0u8; 256];
    for (i, v) in lut.iter_mut().enumerate() {
        *v = ((i as f32 / 255.0).powf(gamma) * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    for b in luma.iter_mut() {
        *b = lut[*b as usize];
    }
}

/// luma -> (optional downscale) -> (optional stretch) -> (optional gamma) -> JPEG.
fn finish(luma: Vec<u8>, w: usize, h: usize, quality: u8, enhance: bool, scale: u8, gamma: u8) -> Vec<u8> {
    let (mut lu, ww, hh) = downscale(&luma, w, h, scale as usize);
    if enhance {
        auto_stretch(&mut lu);
    }
    apply_gamma(&mut lu, gamma);
    jpeg::encode_gray(&lu, ww, hh, quality)
}

/// Grab one frame and JPEG-encode it.
pub fn grab_jpeg(f: &mut File, c: &Cam, quality: u8, enhance: bool, scale: u8, gamma: u8) -> std::io::Result<Vec<u8>> {
    let luma = grab_luma(f, c)?;
    Ok(finish(luma, c.w, c.h, quality, enhance, scale, gamma))
}

/// Per-stream state. We keep the last *complete* frame so that, on the rare
/// instant when every ring buffer is mid-DMA (no coherent frame to locate), we
/// re-show it instead of a torn one.
pub struct Tracker {
    last_good: Option<Vec<u8>>,
    n: u32,
}
impl Tracker {
    pub fn new() -> Tracker {
        Tracker { last_good: None, n: 0 }
    }
}
impl Default for Tracker {
    fn default() -> Self {
        Tracker::new()
    }
}

/// Streaming grab. The camera DMAs into a *ring* of buffers, cycling to a new
/// one every frame, so a cached offset goes stale (frozen/old frame) or lands on
/// the buffer being written right now (horizontal tear). We therefore re-scan the
/// whole region every frame and take the freshest *complete* frame (lowest seam).
/// Only when no coherent frame exists this instant (seam over TORN_SEAM) do we
/// re-show the last good one, so a transient all-busy moment never shows a tear.
pub fn grab_jpeg_stream(
    f: &mut File,
    c: &Cam,
    n: u8,
    quality: u8,
    enhance: bool,
    scale: u8,
    gamma: u8,
    tk: &mut Tracker,
) -> std::io::Result<Vec<u8>> {
    // Clean published frame (active mode) wins over the /dev/mem tap.
    if let Some(luma) = read_shm(c, n) {
        return Ok(finish(luma, c.w, c.h, quality, enhance, scale, gamma));
    }
    let frame = c.w * c.h;
    let mut data = vec![0u8; REGION_LEN];
    read_region(f, 0, &mut data)?;
    // Fast path: the controller's DMA register points at the live buffer, so we
    // only evaluate its ring neighbours (streaming). Fallback: full scan (parked).
    let (base, found) = match dma_ring(c, n) {
        Some(cands) => pick_among(&data, c, cands.into_iter()),
        None => pick_buffer(&data, c),
    };
    let base = base.min(REGION_LEN.saturating_sub(frame));
    let luma = if found || tk.last_good.is_none() {
        let fr = data[base..base + frame].to_vec();
        tk.last_good = Some(fr.clone());
        fr
    } else {
        // No whole frame present this instant (cameras parked / all mid-DMA) —
        // re-show the last good one instead of a torn or empty frame.
        tk.last_good.clone().unwrap()
    };
    tk.n = tk.n.wrapping_add(1);
    Ok(finish(luma, c.w, c.h, quality, enhance, scale, gamma))
}

/// One-shot snapshot (opens /dev/mem itself).
pub fn snapshot(n: u8, quality: u8, enhance: bool, scale: u8, gamma: u8) -> std::io::Result<Vec<u8>> {
    let c = cam(n).ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "no such camera")
    })?;
    if let Some(luma) = read_shm(&c, n) {
        return Ok(finish(luma, c.w, c.h, quality, enhance, scale, gamma));
    }
    let mut f = open_mem()?;
    grab_jpeg(&mut f, &c, quality, enhance, scale, gamma)
}
