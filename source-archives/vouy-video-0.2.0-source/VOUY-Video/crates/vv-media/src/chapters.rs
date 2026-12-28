//! Gives the last chapter in an MP4, MOV or MP3 file its length.
//!
//! FFmpeg writes the chapter track together with the header, when the length of the film is not known
//! yet, and FFmpeg 8.0 crashes when chapters arrive at the end instead. So the last chapter is written
//! one millisecond long and stretched in the finished file. Only numbers change, never the size.

use std::fs::{File, OpenOptions};
use std::io::{Read, Result, Seek, SeekFrom, Write};
use std::ops::Range;
use std::path::Path;

fn word(d: &[u8], at: usize) -> Option<u64> {
    Some(u32::from_be_bytes(d.get(at..at + 4)?.try_into().ok()?) as u64)
}

/// Contents of the first box called `name`, and where to go on.
fn find(d: &[u8], within: Range<usize>, name: &[u8; 4]) -> Option<Range<usize>> {
    let mut at = within.start;
    while at + 8 <= within.end {
        let (size, head) = match word(d, at)? {
            1 => ((word(d, at + 8)? << 32 | word(d, at + 12)?) as usize, 16),
            n => (n as usize, 8),
        };
        if size < head || at + size > within.end {
            return None;
        }
        if d.get(at + 4..at + 8)? == name {
            return Some(at + head..at + size);
        }
        at += size;
    }
    None
}

/// Adds to a 32 or 64 bit number.
fn add(d: &mut [u8], at: usize, wide: bool, more: u64) -> Option<()> {
    if wide {
        let v = u64::from_be_bytes(d.get(at..at + 8)?.try_into().ok()?) + more;
        d[at..at + 8].copy_from_slice(&v.to_be_bytes());
    } else {
        let v = u32::try_from(word(d, at)? + more).ok()?;
        d[at..at + 4].copy_from_slice(&v.to_be_bytes());
    }
    Some(())
}

fn patch(d: &mut [u8], start: f64, end: f64) -> Option<()> {
    let mut from = 0;
    let (track, media) = loop {
        let t = find(d, from..d.len(), b"trak")?;
        from = t.end;
        let m = find(d, t.clone(), b"mdia")?;
        let h = find(d, m.clone(), b"hdlr")?;
        if d.get(h.start + 8..h.start + 12)? == b"text" {
            break (t, m);
        }
    };
    let mdhd = find(d, media.clone(), b"mdhd")?.start;
    let wide = d[mdhd] == 1;
    let scale = word(d, mdhd + if wide { 20 } else { 12 })?;
    let stbl = find(d, find(d, media, b"minf")?, b"stbl")?;
    let stts = find(d, stbl, b"stts")?.start;
    let entry = stts + 8 + (word(d, stts + 4)?.checked_sub(1)? as usize) * 8;
    if word(d, entry)? != 1 {
        return None;
    }
    let long = (((end - start) * scale as f64).round() as u64).checked_sub(word(d, entry + 4)?)?;
    add(d, entry + 4, false, long)?;
    add(d, mdhd + if wide { 24 } else { 16 }, wide, long)?;
    // The track header and edit list count in the film's clock, which FFmpeg gives this track too.
    let tkhd = find(d, track.clone(), b"tkhd")?.start;
    let wide = d[tkhd] == 1;
    add(d, tkhd + if wide { 28 } else { 20 }, wide, long)?;
    if let Some(elst) = find(d, track, b"edts").and_then(|e| find(d, e, b"elst")).map(|e| e.start) {
        let wide = d[elst] == 1;
        let last = elst + 8 + (word(d, elst + 4)?.checked_sub(1)? as usize) * if wide { 20 } else { 12 };
        add(d, last, wide, long)?;
    }
    Some(())
}

/// The same for the tag at the start of an MP3 file.
pub fn stretch_id3(path: &Path, end: f64) -> Result<()> {
    let mut f = OpenOptions::new().read(true).write(true).open(path)?;
    let mut head = [0u8; 10];
    f.read_exact(&mut head)?;
    if &head[..3] != b"ID3" {
        return Ok(());
    }
    // Seven bits in each byte.
    let size = head[6..].iter().fold(0usize, |n, b| n << 7 | (*b & 0x7f) as usize);
    let mut d = vec![0u8; size];
    f.read_exact(&mut d)?;
    let Some(at) = d.windows(4).rposition(|w| w == b"CHAP") else { return Ok(()) };
    let Some(name) = d.get(at + 10..).and_then(|r| r.iter().position(|b| *b == 0)) else { return Ok(()) };
    let place = at + 10 + name + 1 + 4;
    if place + 4 <= size {
        f.seek(SeekFrom::Start(10 + place as u64))?;
        f.write_all(&((end * 1000.0).round() as u32).to_be_bytes())?;
    }
    Ok(())
}

/// `start` is where the last chapter begins and `end` where the film stops, in seconds.
pub fn stretch(path: &Path, start: f64, end: f64) -> Result<()> {
    if end <= start {
        return Ok(());
    }
    let mut f: File = OpenOptions::new().read(true).write(true).open(path)?;
    let total = f.seek(SeekFrom::End(0))?;
    let mut at = 0u64;
    let mut head = [0u8; 16];
    while at + 16 <= total {
        f.seek(SeekFrom::Start(at))?;
        f.read_exact(&mut head)?;
        let (size, skip) = match word(&head, 0) {
            Some(1) => (u64::from_be_bytes(head[8..16].try_into().unwrap_or_default()), 16),
            Some(0) => (total - at, 8),
            n => (n.unwrap_or(0), 8),
        };
        if size < skip || at + size > total {
            return Ok(());
        }
        if &head[4..8] == b"moov" {
            f.seek(SeekFrom::Start(at + skip))?;
            let mut d = vec![0u8; (size - skip) as usize];
            f.read_exact(&mut d)?;
            // A chapter that keeps its short length still starts at the right place.
            if patch(&mut d, start, end).is_some() {
                f.seek(SeekFrom::Start(at + skip))?;
                f.write_all(&d)?;
            }
            return Ok(());
        }
        at += size;
    }
    Ok(())
}
