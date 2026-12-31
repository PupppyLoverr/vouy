use std::time::{Duration, Instant};

use super::tint;
use crate::safe::Dice;

fn png_head(w: u32, h: u32) -> Vec<u8> {
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
    out.extend(w.to_be_bytes());
    out.extend(h.to_be_bytes());
    out.extend([8, 6, 0, 0, 0]);
    let crc = crc(&out[12..]);
    out.extend(crc.to_be_bytes());
    out.extend([0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82]);
    out
}

fn crc(bytes: &[u8]) -> u32 {
    let mut c = 0xffff_ffffu32;
    for b in bytes {
        c ^= u32::from(*b);
        for _ in 0..8 {
            c = if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

#[test]
fn pictures_with_odd_bytes_never_break_the_tint() {
    let started = Instant::now();
    let mut d = Dice::new(9);
    for _ in 0..400 {
        let mut bytes: Vec<u8> = (0..d.below(300)).map(|_| d.next() as u8).collect();
        let head: &[u8] = match d.below(3) {
            0 => &[0x89, b'P', b'N', b'G'],
            1 => &[0xff, 0xd8, 0xff, 0xe0],
            _ => &[],
        };
        bytes.splice(0..0, head.iter().copied());
        if let Some(px) = tint::pixels(&bytes) {
            let _ = tint::colour(&px);
        }
    }
    let t = Instant::now();
    assert!(tint::pixels(&png_head(60_000, 60_000)).is_none());
    assert!(t.elapsed() < Duration::from_millis(300), "{:?}", t.elapsed());
    assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
}
