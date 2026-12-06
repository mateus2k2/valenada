//! Framing miio `0x2131` packets off a byte stream (TLS). Unlike the UDP
//! transport Valetudo uses, the cloud channel on this robot is a TCP/TLS stream,
//! so packets must be delimited by the length field at header offset 2.

use std::io::{self, Read};

use crate::codec::{HEADER_LEN, MAGIC};

/// Read exactly one miio packet (header + payload) from `r`.
/// Returns `Ok(None)` on a clean EOF at a packet boundary.
pub fn read_packet<R: Read>(r: &mut R) -> io::Result<Option<Vec<u8>>> {
    let mut head4 = [0u8; 4];
    if !read_fill_or_eof(r, &mut head4)? {
        return Ok(None);
    }
    if head4[0] != MAGIC[0] || head4[1] != MAGIC[1] {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("bad miio magic {:02x}{:02x}", head4[0], head4[1]),
        ));
    }
    let total = u16::from_be_bytes([head4[2], head4[3]]) as usize;
    if total < HEADER_LEN {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("impossible miio length {total}"),
        ));
    }
    let mut pkt = vec![0u8; total];
    pkt[..4].copy_from_slice(&head4);
    r.read_exact(&mut pkt[4..])?;
    Ok(Some(pkt))
}

/// Fill `buf` fully. Returns Ok(false) if EOF occurs before the first byte,
/// Err(UnexpectedEof) if EOF occurs mid-buffer.
fn read_fill_or_eof<R: Read>(r: &mut R, buf: &mut [u8]) -> io::Result<bool> {
    let mut filled = 0;
    while filled < buf.len() {
        match r.read(&mut buf[filled..]) {
            Ok(0) => {
                if filled == 0 {
                    return Ok(false);
                }
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "eof mid-header"));
            }
            Ok(n) => filled += n,
            Err(ref e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(true)
}
