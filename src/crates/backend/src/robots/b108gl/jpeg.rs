//! Minimal baseline (sequential DCT, Huffman) JPEG encoder for 8-bit GRAYSCALE.
//!
//! Zero dependencies, pure `std` — in the spirit of the rest of this daemon
//! (which already hand-rolls lz4/amgz). Single component (Y), standard Annex-K
//! luminance quant + Huffman tables. Used to serve the robot's GC0406 camera
//! frames (read straight from the /dev/mem DMA ring) as MJPEG to a browser.
//!
//! `encode_gray(luma, w, h, quality)` -> a complete JFIF JPEG byte stream.

// Natural-order (row-major) standard luminance quantization table (Annex K.1).
const STD_LUM_Q: [u8; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, //
    12, 12, 14, 19, 26, 58, 60, 55, //
    14, 13, 16, 24, 40, 57, 69, 56, //
    14, 17, 22, 29, 51, 87, 80, 62, //
    18, 22, 37, 56, 68, 109, 103, 77, //
    24, 35, 55, 64, 81, 104, 113, 92, //
    49, 64, 78, 87, 103, 121, 120, 101, //
    72, 92, 95, 98, 112, 100, 103, 99,
];

// zigzag[k] = natural index of the k-th coefficient in zigzag scan order.
const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, //
    17, 24, 32, 25, 18, 11, 4, 5, //
    12, 19, 26, 33, 40, 48, 41, 34, //
    27, 20, 13, 6, 7, 14, 21, 28, //
    35, 42, 49, 56, 57, 50, 43, 36, //
    29, 22, 15, 23, 30, 37, 44, 51, //
    58, 59, 52, 45, 38, 31, 39, 46, //
    53, 60, 61, 54, 47, 55, 62, 63,
];

// Standard luminance DC Huffman (Annex K.3.3.1): code-length counts + symbols.
const DC_BITS: [u8; 16] = [0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0];
const DC_VALS: [u8; 12] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];

// Standard luminance AC Huffman.
const AC_BITS: [u8; 16] = [0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 0x7d];
const AC_VALS: [u8; 162] = [
    0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07,
    0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08, 0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0,
    0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28,
    0x29, 0x2a, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49,
    0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69,
    0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89,
    0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7,
    0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5,
    0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2,
    0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8,
    0xf9, 0xfa,
];

/// (code, length) per symbol value, built canonically from BITS/VALS.
struct Huff {
    code: [u16; 256],
    size: [u8; 256],
}

impl Huff {
    fn new(bits: &[u8; 16], vals: &[u8]) -> Huff {
        let mut code = [0u16; 256];
        let mut size = [0u8; 256];
        let mut k = 0usize;
        let mut c: u16 = 0;
        for len in 1..=16u8 {
            for _ in 0..bits[(len - 1) as usize] {
                let v = vals[k] as usize;
                code[v] = c;
                size[v] = len;
                c += 1;
                k += 1;
            }
            c <<= 1;
        }
        Huff { code, size }
    }
}

struct BitWriter {
    out: Vec<u8>,
    acc: u32,
    nbits: u32,
}

impl BitWriter {
    fn new(cap: usize) -> BitWriter {
        BitWriter { out: Vec::with_capacity(cap), acc: 0, nbits: 0 }
    }
    /// Append the low `len` bits of `val` (MSB-first), with 0xFF byte-stuffing.
    fn put(&mut self, val: u16, len: u8) {
        if len == 0 {
            return;
        }
        self.acc |= (val as u32 & ((1u32 << len) - 1)) << (32 - self.nbits - len as u32);
        self.nbits += len as u32;
        while self.nbits >= 8 {
            let b = (self.acc >> 24) as u8;
            self.out.push(b);
            if b == 0xFF {
                self.out.push(0x00);
            }
            self.acc <<= 8;
            self.nbits -= 8;
        }
    }
    /// Pad the final partial byte with 1-bits (JPEG spec).
    fn flush(&mut self) {
        if self.nbits > 0 {
            self.put(0xFF, (8 - self.nbits % 8) as u8);
        }
    }
}

/// Category = number of significant bits needed to represent |v| (0 for v==0).
#[inline]
fn category(v: i32) -> u8 {
    let a = v.unsigned_abs();
    (32 - a.leading_zeros()) as u8
}

/// The `len` amplitude bits JPEG stores for a signed coefficient `v`.
#[inline]
fn amp_bits(v: i32, len: u8) -> u16 {
    let vv = if v < 0 { v - 1 } else { v };
    (vv & ((1i32 << len) - 1)) as u16
}

fn scaled_qtable(quality: u8) -> [u8; 64] {
    let q = quality.clamp(1, 100) as i32;
    let scale = if q < 50 { 5000 / q } else { 200 - 2 * q };
    let mut out = [0u8; 64];
    for i in 0..64 {
        let v = (STD_LUM_Q[i] as i32 * scale + 50) / 100;
        out[i] = v.clamp(1, 255) as u8;
    }
    out
}

/// AAN (Arai-Agui-Nakajima) post-scale factors; folded into the quant divisors.
const AAN_SCALE: [f32; 8] = [
    1.0,
    1.387_039_8,
    1.306_563_0,
    1.175_875_6,
    1.0,
    0.785_695_0,
    0.541_196_1,
    0.275_899_38,
];

/// In-place float AAN fast forward DCT on one 8-point line of `d`, stride `s`.
/// ~6 multiplies instead of 64 — the whole speed win. Outputs are AAN-scaled;
/// the scale is divided out by the precomputed quant divisors.
#[inline]
fn fdct_1d(d: &mut [f32; 64], o: usize, s: usize) {
    let (d0, d1, d2, d3, d4, d5, d6, d7) = (
        d[o], d[o + s], d[o + 2 * s], d[o + 3 * s],
        d[o + 4 * s], d[o + 5 * s], d[o + 6 * s], d[o + 7 * s],
    );
    let tmp0 = d0 + d7;
    let tmp7 = d0 - d7;
    let tmp1 = d1 + d6;
    let tmp6 = d1 - d6;
    let tmp2 = d2 + d5;
    let tmp5 = d2 - d5;
    let tmp3 = d3 + d4;
    let tmp4 = d3 - d4;

    let tmp10 = tmp0 + tmp3;
    let tmp13 = tmp0 - tmp3;
    let tmp11 = tmp1 + tmp2;
    let tmp12 = tmp1 - tmp2;

    d[o] = tmp10 + tmp11;
    d[o + 4 * s] = tmp10 - tmp11;
    let z1 = (tmp12 + tmp13) * 0.707_106_77;
    d[o + 2 * s] = tmp13 + z1;
    d[o + 6 * s] = tmp13 - z1;

    let tmp10 = tmp4 + tmp5;
    let tmp11 = tmp5 + tmp6;
    let tmp12 = tmp6 + tmp7;
    let z5 = (tmp10 - tmp12) * 0.382_683_43;
    let z2 = 0.541_196_1 * tmp10 + z5;
    let z4 = 1.306_563_0 * tmp12 + z5;
    let z3 = tmp11 * 0.707_106_77;
    let z11 = tmp7 + z3;
    let z13 = tmp7 - z3;

    d[o + 5 * s] = z13 + z2;
    d[o + 3 * s] = z13 - z2;
    d[o + s] = z11 + z4;
    d[o + 7 * s] = z11 - z4;
}

/// Encode an 8-bit grayscale buffer (`luma`, row-major, w*h bytes) to a JPEG.
pub fn encode_gray(luma: &[u8], w: usize, h: usize, quality: u8) -> Vec<u8> {
    let qt = scaled_qtable(quality);
    // Reciprocal quant divisors with the AAN scale + 2D 1/8 normalisation folded
    // in: coeff = round(aan_out * recip).
    let mut recip = [0f32; 64];
    for u in 0..8 {
        for v in 0..8 {
            recip[u * 8 + v] = 1.0 / (qt[u * 8 + v] as f32 * AAN_SCALE[u] * AAN_SCALE[v] * 8.0);
        }
    }
    let dc = Huff::new(&DC_BITS, &DC_VALS);
    let ac = Huff::new(&AC_BITS, &AC_VALS);

    let mut out: Vec<u8> = Vec::with_capacity(w * h / 4 + 1024);

    // ---- headers ----
    out.extend_from_slice(&[0xFF, 0xD8]); // SOI
    // APP0 JFIF
    out.extend_from_slice(&[
        0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0x01, 0x00, 0x00, 0x01, 0x00,
        0x01, 0x00, 0x00,
    ]);
    // DQT (table 0, in zigzag order)
    out.extend_from_slice(&[0xFF, 0xDB, 0x00, 0x43, 0x00]);
    for k in 0..64 {
        out.push(qt[ZIGZAG[k]]);
    }
    // SOF0 baseline, 8-bit, 1 component
    out.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x0B, 0x08]);
    out.push((h >> 8) as u8);
    out.push((h & 0xff) as u8);
    out.push((w >> 8) as u8);
    out.push((w & 0xff) as u8);
    out.extend_from_slice(&[0x01, 0x01, 0x11, 0x00]); // 1 comp: id1, 1x1 sampling, qtable0
    // DHT DC
    out.extend_from_slice(&[0xFF, 0xC4]);
    let dc_len = 2 + 1 + 16 + DC_VALS.len();
    out.push((dc_len >> 8) as u8);
    out.push((dc_len & 0xff) as u8);
    out.push(0x00); // class 0 (DC), table 0
    out.extend_from_slice(&DC_BITS);
    out.extend_from_slice(&DC_VALS);
    // DHT AC
    out.extend_from_slice(&[0xFF, 0xC4]);
    let ac_len = 2 + 1 + 16 + AC_VALS.len();
    out.push((ac_len >> 8) as u8);
    out.push((ac_len & 0xff) as u8);
    out.push(0x10); // class 1 (AC), table 0
    out.extend_from_slice(&AC_BITS);
    out.extend_from_slice(&AC_VALS);
    // SOS
    out.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3F, 0x00]);

    // ---- entropy-coded segment ----
    let mut bw = BitWriter::new(w * h / 4 + 256);
    bw.out = std::mem::take(&mut out); // continue writing into the same buffer
    let mut prev_dc = 0i32;
    let mut block = [0f32; 64];
    let mut coeff = [0i32; 64];

    let bw_blocks = (w + 7) / 8;
    let bh_blocks = (h + 7) / 8;
    for by in 0..bh_blocks {
        for bx in 0..bw_blocks {
            // gather 8x8 with edge clamp, level-shift by 128
            for yy in 0..8 {
                let sy = (by * 8 + yy).min(h - 1);
                for xx in 0..8 {
                    let sx = (bx * 8 + xx).min(w - 1);
                    block[yy * 8 + xx] = luma[sy * w + sx] as f32 - 128.0;
                }
            }
            // AAN fast DCT: rows then columns, in place.
            for r in 0..8 {
                fdct_1d(&mut block, r * 8, 1);
            }
            for cc in 0..8 {
                fdct_1d(&mut block, cc, 8);
            }
            // Quantize (natural order).
            for i in 0..64 {
                coeff[i] = (block[i] * recip[i]).round() as i32;
            }
            // DC (differential)
            let diff = coeff[0] - prev_dc;
            prev_dc = coeff[0];
            let cat = category(diff);
            bw.put(dc.code[cat as usize], dc.size[cat as usize]);
            bw.put(amp_bits(diff, cat), cat);
            // AC (zigzag, run-length)
            let mut run = 0u8;
            for k in 1..64 {
                let c = coeff[ZIGZAG[k]];
                if c == 0 {
                    run += 1;
                } else {
                    while run > 15 {
                        bw.put(ac.code[0xF0], ac.size[0xF0]); // ZRL
                        run -= 16;
                    }
                    let cat = category(c);
                    let sym = ((run as usize) << 4) | cat as usize;
                    bw.put(ac.code[sym], ac.size[sym]);
                    bw.put(amp_bits(c, cat), cat);
                    run = 0;
                }
            }
            if run > 0 {
                bw.put(ac.code[0x00], ac.size[0x00]); // EOB
            }
        }
    }
    bw.flush();
    let mut out = bw.out;
    out.extend_from_slice(&[0xFF, 0xD9]); // EOI
    out
}
