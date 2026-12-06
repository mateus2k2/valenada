//! miio `0x2131` packet codec.
//!
//! Ported faithfully from Valetudo's `Codec.js`, `MiioHeader.js` and `Stamp.js`.
//! This module is pure crypto + byte layout — no I/O and no JSON parsing (the
//! caller decides what to do with the decrypted payload). That keeps it unit
//! testable on the host with no robot and no TLS.
//!
//! Packet layout (all multi-byte fields big-endian):
//! ```text
//!   0  2   magic            = 0x2131
//!   2  2   length           = 32 + payload_len
//!   4  4   unknown          = 0 for data packets, 0xffffffff for hello/time-sync
//!   8  4   device id
//!  12  4   stamp (seconds)
//!  16 16   md5(header[0..16] || token || encrypted_payload)   (0xff*16 on hello)
//!  32  N   AES-128-CBC(payload), key = md5(token), iv = md5(key || token)
//! ```
//!
//! On this robot (xiaomi.vacuum.b108gl) these packets are *length-framed over a
//! TLS byte stream* to :443 rather than sent as UDP datagrams; the length field
//! at offset 2 is what makes stream framing possible. See `framing` (TODO).

use aes::Aes128;
use cbc::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use md5::{Digest, Md5};

pub const MAGIC: [u8; 2] = [0x21, 0x31];
pub const HEADER_LEN: usize = 32;

type Aes128CbcEnc = cbc::Encryptor<Aes128>;
type Aes128CbcDec = cbc::Decryptor<Aes128>;

/// `md5` over the concatenation of `parts`.
fn md5(parts: &[&[u8]]) -> [u8; 16] {
    let mut h = Md5::new();
    for p in parts {
        h.update(p);
    }
    let digest = h.finalize();
    let mut out = [0u8; 16];
    out.copy_from_slice(&digest);
    out
}

/// The result of decoding one inbound packet.
#[derive(Debug, Clone)]
pub struct DecodedPacket {
    pub device_id: u32,
    pub stamp: u32,
    /// Decrypted payload (one trailing NUL stripped, matching the firmware
    /// convention). `None` for empty packets (hello / keep-alive / time-sync).
    pub payload: Option<Vec<u8>>,
    /// A token the device offered during an empty-packet handshake, if the
    /// checksum did not match the current token and the field looks like a real
    /// token (not all-0x00 / all-0xff). Matches `Codec.js` token-learning.
    pub new_token: Option<[u8; 16]>,
    /// Whether the md5 checksum validated against the current token.
    pub checksum_ok: bool,
}

/// Holds the token and its derived AES key/IV. Stateless with respect to the
/// stamp (the caller tracks that — see `MiioSocket.js` behaviour).
#[derive(Clone)]
pub struct MiioCodec {
    token: [u8; 16],
    key: [u8; 16],
    iv: [u8; 16],
}

impl MiioCodec {
    pub fn new(token: [u8; 16]) -> Self {
        let mut c = MiioCodec {
            token: [0; 16],
            key: [0; 16],
            iv: [0; 16],
        };
        c.set_token(token);
        c
    }

    pub fn token(&self) -> [u8; 16] {
        self.token
    }

    /// key = md5(token); iv = md5(key || token).
    pub fn set_token(&mut self, token: [u8; 16]) {
        self.key = md5(&[&token]);
        self.iv = md5(&[&self.key, &token]);
        self.token = token;
    }

    /// Decode a complete packet (header + payload). Returns `None` only if the
    /// buffer is too short or the magic is wrong.
    pub fn decode(&mut self, pkt: &[u8]) -> Option<DecodedPacket> {
        if pkt.len() < HEADER_LEN || pkt[0] != MAGIC[0] || pkt[1] != MAGIC[1] {
            return None;
        }

        let device_id = u32::from_be_bytes([pkt[8], pkt[9], pkt[10], pkt[11]]);
        let stamp = u32::from_be_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]);
        let encrypted = &pkt[HEADER_LEN..];

        let calculated = md5(&[&pkt[0..16], &self.token, encrypted]);
        let checksum_from_header = &pkt[16..32];
        let checksum_ok = checksum_from_header == calculated;

        let mut payload = None;
        let mut new_token = None;

        if checksum_ok {
            if !encrypted.is_empty() {
                if let Ok(mut pt) = Aes128CbcDec::new((&self.key).into(), (&self.iv).into())
                    .decrypt_padded_vec_mut::<Pkcs7>(encrypted)
                {
                    if pt.last() == Some(&0) {
                        pt.pop();
                    }
                    payload = Some(pt);
                }
            }
        } else if encrypted.is_empty() {
            // Empty packet + bad checksum => the device may be handing us a token.
            let mut t = [0u8; 16];
            t.copy_from_slice(checksum_from_header);
            if t != [0xff; 16] && t != [0x00; 16] && t != self.token {
                new_token = Some(t);
            }
        }

        Some(DecodedPacket {
            device_id,
            stamp,
            payload,
            new_token,
            checksum_ok,
        })
    }

    /// Encode a data packet: `unknown = 0`, real md5 checksum over the token.
    /// `payload` is the plaintext (typically UTF-8 JSON). Pass `None` for an
    /// empty data packet.
    pub fn encode(&self, payload: Option<&[u8]>, device_id: u32, stamp: u32) -> Vec<u8> {
        let encrypted = match payload {
            Some(p) => Aes128CbcEnc::new((&self.key).into(), (&self.iv).into())
                .encrypt_padded_vec_mut::<Pkcs7>(p),
            None => Vec::new(),
        };

        let mut header = [0xffu8; HEADER_LEN];
        header[0] = MAGIC[0];
        header[1] = MAGIC[1];
        let total = (encrypted.len() + HEADER_LEN) as u16;
        header[2..4].copy_from_slice(&total.to_be_bytes());
        header[4..8].copy_from_slice(&0u32.to_be_bytes()); // unknown = 0 for data
        header[8..12].copy_from_slice(&device_id.to_be_bytes());
        header[12..16].copy_from_slice(&stamp.to_be_bytes());

        let checksum = md5(&[&header[0..16], &self.token, &encrypted]);
        header[16..32].copy_from_slice(&checksum);

        let mut out = Vec::with_capacity(HEADER_LEN + encrypted.len());
        out.extend_from_slice(&header);
        out.extend_from_slice(&encrypted);
        out
    }

    /// Build a bare 32-byte header with no payload and no checksum (the
    /// `[16..32]` field stays `0xff`). This is what `MiioSocket.js` sends for a
    /// time-sync reply (`unknown = 0xffffffff`) and the hello handshake.
    pub fn header_only(device_id: u32, stamp: u32, unknown: u32) -> [u8; HEADER_LEN] {
        let mut header = [0xffu8; HEADER_LEN];
        header[0] = MAGIC[0];
        header[1] = MAGIC[1];
        header[2..4].copy_from_slice(&(HEADER_LEN as u16).to_be_bytes());
        header[4..8].copy_from_slice(&unknown.to_be_bytes());
        header[8..12].copy_from_slice(&device_id.to_be_bytes());
        header[12..16].copy_from_slice(&stamp.to_be_bytes());
        header
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Arbitrary test vector — the codec tests check key/iv derivation and
    // round-trip only, so any 16-byte token works. No real credentials here.
    const TOKEN: [u8; 16] = [
        0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee,
        0xff,
    ];
    const DID: u32 = 0x1234_5678;

    #[test]
    fn key_iv_derivation() {
        let c = MiioCodec::new(TOKEN);
        // key = md5(token); iv = md5(key || token). Recompute independently.
        let key = md5(&[&TOKEN]);
        let iv = md5(&[&key, &TOKEN]);
        assert_eq!(c.key, key);
        assert_eq!(c.iv, iv);
    }

    #[test]
    fn roundtrip_data_packet() {
        let mut c = MiioCodec::new(TOKEN);
        let payload = br#"{"id":1,"method":"props","params":{"battery":95}}"#;
        let pkt = c.encode(Some(payload), DID, 12345);

        // Header sanity.
        assert_eq!(&pkt[0..2], &MAGIC);
        assert_eq!(
            u16::from_be_bytes([pkt[2], pkt[3]]) as usize,
            pkt.len(),
            "length field must equal total packet length"
        );
        assert_eq!(u32::from_be_bytes([pkt[8], pkt[9], pkt[10], pkt[11]]), DID);
        assert_eq!(u32::from_be_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]), 12345);

        let decoded = c.decode(&pkt).expect("decodes");
        assert!(decoded.checksum_ok, "checksum must validate");
        assert_eq!(decoded.device_id, DID);
        assert_eq!(decoded.stamp, 12345);
        assert_eq!(decoded.payload.as_deref(), Some(&payload[..]));
        assert!(decoded.new_token.is_none());
    }

    #[test]
    fn wrong_token_fails_checksum() {
        let c_enc = MiioCodec::new(TOKEN);
        let pkt = c_enc.encode(Some(b"{}"), DID, 1);
        let mut c_dec = MiioCodec::new([0x11; 16]);
        let decoded = c_dec.decode(&pkt).expect("still parses header");
        assert!(!decoded.checksum_ok);
        assert!(decoded.payload.is_none());
    }

    #[test]
    fn handshake_token_learning() {
        // Empty packet whose checksum field carries a plausible token.
        let mut c = MiioCodec::new([0x00; 16]); // current token all-zero
        let offered = [0x42u8; 16];
        let mut pkt = MiioCodec::header_only(DID, 0, 0xffffffff);
        pkt[16..32].copy_from_slice(&offered);
        let decoded = c.decode(&pkt).expect("decodes");
        assert!(!decoded.checksum_ok);
        assert_eq!(decoded.new_token, Some(offered));
    }

    #[test]
    fn header_only_layout() {
        let h = MiioCodec::header_only(DID, 777, 0xffffffff);
        assert_eq!(&h[0..2], &MAGIC);
        assert_eq!(u16::from_be_bytes([h[2], h[3]]), HEADER_LEN as u16);
        assert_eq!(u32::from_be_bytes([h[4], h[5], h[6], h[7]]), 0xffffffff);
        assert_eq!(&h[16..32], &[0xff; 16]); // no checksum
    }

    fn to_hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{:02x}", x)).collect()
    }

    /// Independent known-answer test: key/iv/ciphertext must match OpenSSL +
    /// Python computing the same miio derivation (scratchpad/oracle.sh). This
    /// proves the crypto is spec-correct, not merely self-consistent.
    #[test]
    fn kat_against_openssl_oracle() {
        let c = MiioCodec::new(TOKEN);
        assert_eq!(to_hex(&c.key), "6e8311168ee16d6aa1aa48c64145003c");
        assert_eq!(to_hex(&c.iv), "6f434fa9acd75da73e5fb999f641cda2");
        let pt = br#"{"id":1,"method":"props","params":{"battery":95}}"#;
        let pkt = c.encode(Some(pt), DID, 0);
        assert_eq!(
            to_hex(&pkt[HEADER_LEN..]),
            "a5516ec6151955dc2bb2d43e7c84c18392d1df54f368fbaea91c2633854848f7e1ff3b1171175eb4f55298ea2e6eee351b3e270d0a74f23a84238e625c4759bf"
        );
    }
}
