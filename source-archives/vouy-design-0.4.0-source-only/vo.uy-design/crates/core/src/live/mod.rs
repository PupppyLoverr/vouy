//! Working on one design together over the local network. Nothing runs until a person starts it, and
//! there is no server: one computer is the host, the others connect to it.
//!
//! The host holds the design. Guests send theirs when it changed, the host merges that with its own
//! (see [`crate::merge`]) and answers with the result. Where two changes do not go together, the host's
//! stays and the guest is told, and gets its own version back to keep.

mod session;
#[cfg(test)]
mod tests;
mod wire;

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};

use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};
use vds_doc::Document;

pub use session::{Event, Guest, Host};

use crate::file;

/// The largest design that can be shared.
pub const MAX_SHARED: usize = 64 * 1024 * 1024;
const PREFIX: &str = "vouy-live";
const LETTERS: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

/// Only addresses of this computer and of local networks.
pub fn is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => a.is_loopback() || a.is_private() || a.is_link_local(),
        IpAddr::V6(a) => match a.to_ipv4_mapped() {
            Some(v4) => is_local(IpAddr::V4(v4)),
            None => a.is_loopback() || (a.segments()[0] & 0xfe00) == 0xfc00 || (a.segments()[0] & 0xffc0) == 0xfe80,
        },
    }
}

/// The address of this computer on its network, or the one only it can reach when there is none.
/// Connecting a UDP socket sends nothing.
pub fn local_address() -> IpAddr {
    let found = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).and_then(|s| {
        s.connect((Ipv4Addr::new(10, 255, 255, 255), 9))?;
        s.local_addr()
    });
    found.ok().map(|a| a.ip()).filter(|ip| is_local(*ip) && !ip.is_unspecified()).unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST))
}

/// `vouy-live:ADDRESS:SECRET`
fn invite(at: SocketAddr, secret: &[u8; wire::SECRET]) -> String {
    let mut bits = u128::from_be_bytes(*secret);
    let code: String = (0..26)
        .map(|_| {
            let letter = LETTERS[(bits & 31) as usize] as char;
            bits >>= 5;
            letter
        })
        .collect();
    format!("{PREFIX}:{at}:{code}")
}

fn read_invite(text: &str) -> Result<(SocketAddr, [u8; wire::SECRET]), String> {
    let wrong = || "This is not an invite code.".to_string();
    let rest = text.trim().strip_prefix(PREFIX).and_then(|r| r.strip_prefix(':')).ok_or_else(wrong)?;
    let (at, code) = rest.rsplit_once(':').ok_or_else(wrong)?;
    let at: SocketAddr = at.parse().map_err(|_| wrong())?;
    if !is_local(at.ip()) {
        return Err("The invite code points outside the local network.".into());
    }
    if code.len() != 26 {
        return Err(wrong());
    }
    let mut bits = 0u128;
    for (i, c) in code.to_ascii_uppercase().bytes().enumerate() {
        let value = LETTERS.iter().position(|l| *l == c).ok_or_else(wrong)? as u128;
        if i == 25 && value > 7 {
            return Err(wrong());
        }
        bits |= value << (5 * i);
    }
    Ok((at, bits.to_be_bytes()))
}

/// The design as it is sent: the bytes of a file, compressed.
fn pack(doc: &Document) -> Result<Vec<u8>, String> {
    let bytes = file::encode(doc).map_err(|e| e.to_string())?;
    if bytes.len() > MAX_SHARED {
        return Err("This design is too large to share. The limit is 64 MB.".into());
    }
    let mut out = DeflateEncoder::new(Vec::new(), Compression::fast());
    out.write_all(&bytes).map_err(|e| e.to_string())?;
    out.finish().map_err(|e| e.to_string())
}

/// A design from outside is checked like a file that is opened.
fn unpack(packed: &[u8]) -> Result<Document, String> {
    let mut bytes = Vec::new();
    DeflateDecoder::new(packed).take(MAX_SHARED as u64 + 1).read_to_end(&mut bytes).map_err(|_| "The design that arrived is damaged.".to_string())?;
    if bytes.len() > MAX_SHARED {
        return Err("The design that arrived is too large.".into());
    }
    file::decode(&bytes).map_err(|e| e.to_string())
}
