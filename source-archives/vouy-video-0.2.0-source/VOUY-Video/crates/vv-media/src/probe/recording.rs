//! What a recording says about itself: its timecode, its date and its tape.
//!
//! Read from the timecode track and dates of MOV and MP4 files, the header of MXF files, the `bext` and `iXML` parts of
//! broadcast sound files, and the XML that Sony cameras put beside a clip or inside it.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use vv_core::{MediaInfo, Rate, StartTime};

/// Descriptions longer than this are damage.
const LONGEST: u64 = 4 << 20;

#[derive(Debug, Default, PartialEq)]
struct Found {
    start: Option<StartTime>,
    recorded: Option<String>,
    reel: Option<String>,
}

/// Fills in what the file and the note beside it say. Damage only means that less is known.
pub fn describe(path: &Path, info: &mut MediaInfo) {
    let mut found = read(path).unwrap_or_default();
    if let Some(text) = beside(path) {
        let note = camera_note(&text, info.rate);
        found.start = found.start.or(note.start);
        // The note knows the time zone, a date inside the file often does not.
        found.recorded = note.recorded.or(found.recorded);
    }
    info.start = found.start.filter(|s| s.count >= 0 && s.rate.num > 0 && s.rate.den > 0 && s.seconds() < 200_000.0);
    info.recorded = found.recorded;
    info.reel = found.reel.map(|r| r.trim().chars().filter(|c| !c.is_control()).take(64).collect::<String>()).filter(|r| !r.is_empty());
}

fn read(path: &Path) -> Option<Found> {
    let mut f = Source { file: BufReader::new(File::open(path).ok()?), length: std::fs::metadata(path).ok()?.len() };
    let head = f.bytes(0, 16)?;
    match &head[..4] {
        b"RIFF" | b"RF64" | b"BW64" if &head[8..12] == b"WAVE" => sound(&mut f),
        _ if matches!(&head[4..8], b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free" | b"skip" | b"pnot") => movie(&mut f),
        _ => mxf(&mut f),
    }
}

struct Source {
    file: BufReader<File>,
    length: u64,
}

impl Source {
    fn bytes(&mut self, at: u64, n: u64) -> Option<Vec<u8>> {
        if n > LONGEST || at.checked_add(n)? > self.length {
            return None;
        }
        self.file.seek(SeekFrom::Start(at)).ok()?;
        let mut v = vec![0; n as usize];
        self.file.read_exact(&mut v).ok()?;
        Some(v)
    }

    /// As much as there is, up to `n`.
    fn up_to(&mut self, at: u64, n: u64) -> Vec<u8> {
        self.bytes(at, n.min(self.length.saturating_sub(at))).unwrap_or_default()
    }
}

fn be16(d: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(d.get(at..at + 2)?.try_into().ok()?))
}

fn be32(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(d.get(at..at + 4)?.try_into().ok()?))
}

fn be64(d: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(d.get(at..at + 8)?.try_into().ok()?))
}

fn le32(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
}

fn text(d: &[u8]) -> String {
    let end = d.iter().position(|b| *b == 0).unwrap_or(d.len());
    String::from_utf8_lossy(&d[..end]).trim().to_string()
}

// ---- MOV and MP4: ISO/IEC 14496-12 and the QuickTime File Format Specification

#[derive(Clone, Copy)]
struct Box4 {
    kind: [u8; 4],
    /// Where its content begins and ends.
    from: u64,
    to: u64,
}

fn boxes(f: &mut Source, from: u64, to: u64) -> Vec<Box4> {
    let (mut out, mut at) = (vec![], from);
    while at + 8 <= to && out.len() < 4096 {
        let Some(h) = f.bytes(at, 8) else { break };
        let (mut size, mut head) = (be32(&h, 0).unwrap_or(0) as u64, 8);
        if size == 1 {
            let Some(long) = f.bytes(at + 8, 8).and_then(|d| be64(&d, 0)) else { break };
            (size, head) = (long, 16);
        } else if size == 0 {
            size = to - at;
        }
        if size < head || at.checked_add(size).is_none_or(|end| end > to) {
            break;
        }
        out.push(Box4 { kind: h[4..8].try_into().unwrap(), from: at + head, to: at + size });
        at += size;
    }
    out
}

fn inside(f: &mut Source, b: Box4, path: &[&[u8; 4]]) -> Option<Box4> {
    path.iter().try_fold(b, |b, kind| boxes(f, b.from, b.to).into_iter().find(|x| x.kind == **kind))
}

fn content(f: &mut Source, b: Box4) -> Option<Vec<u8>> {
    f.bytes(b.from, b.to - b.from)
}

struct Clock {
    track: u32,
    start: StartTime,
    reel: Option<String>,
}

fn movie(f: &mut Source) -> Option<Found> {
    let top = boxes(f, 0, f.length);
    let moov = *top.iter().find(|b| &b.kind == b"moov")?;
    let parts = boxes(f, moov.from, moov.to);
    let (mut clocks, mut wanted, mut rate) = (vec![], None, None);
    for t in parts.iter().filter(|b| &b.kind == b"trak") {
        let Some(kind) = inside(f, *t, &[b"mdia", b"hdlr"]).and_then(|b| f.bytes(b.from, 12)).and_then(|d| d.get(8..12).map(<[u8]>::to_vec)) else { continue };
        match &kind[..] {
            b"tmcd" => clocks.extend(clock(f, *t)),
            b"vide" if wanted.is_none() => {
                let own = inside(f, *t, &[b"tref", b"tmcd"]).and_then(|b| f.bytes(b.from, 4));
                wanted = own.and_then(|d| be32(&d, 0));
                rate = picture_rate(f, *t);
            }
            _ => {}
        }
    }
    let i = clocks.iter().position(|c| Some(c.track) == wanted).or((!clocks.is_empty()).then_some(0));
    let clock = i.map(|i| clocks.swap_remove(i));
    let mut found = Found::default();
    if let Some(c) = clock {
        (found.start, found.reel) = (Some(c.start), c.reel);
    }
    let user = parts.iter().find(|b| &b.kind == b"udta").copied();
    let within = user.map(|u| boxes(f, u.from, u.to)).unwrap_or_default();
    let metas: Vec<Box4> = parts.iter().chain(&within).chain(&top).filter(|b| &b.kind == b"meta").copied().collect();
    let mut dates = vec![];
    for m in metas {
        let m = open_meta(f, m);
        dates.push(creation_key(f, m));
        if let Some(note) = inside(f, m, &[b"xml "]).and_then(|b| f.bytes((b.from + 4).min(b.to), b.to.saturating_sub(b.from + 4))) {
            let note = camera_note(&String::from_utf8_lossy(&note), rate.unwrap_or_default());
            found.start = found.start.or(note.start);
            dates.push(note.recorded);
        }
    }
    // The International text `©day`: a length, a language and the text.
    let day = within.iter().find(|b| &b.kind == b"\xa9day").and_then(|b| content(f, *b));
    dates.push(day.and_then(|d| date(&text(d.get(4..)?))).filter(|d| d.contains('T')));
    dates.push(parts.iter().find(|b| &b.kind == b"mvhd").and_then(|b| f.bytes(b.from, 12)).and_then(|d| made(&d)));
    found.recorded = dates.into_iter().flatten().next();
    Some(found)
}

/// Pictures per second of a track, from its first run of equal frames.
fn picture_rate(f: &mut Source, track: Box4) -> Option<Rate> {
    let scale = time_scale(f, track)?;
    let b = inside(f, track, &[b"mdia", b"minf", b"stbl", b"stts"])?;
    let step = be32(&f.bytes(b.from, 16)?, 12).filter(|s| *s > 0)?;
    Some(super::snap(scale, step))
}

fn time_scale(f: &mut Source, track: Box4) -> Option<u32> {
    let b = inside(f, track, &[b"mdia", b"mdhd"])?;
    let d = f.bytes(b.from, 24.min(b.to - b.from))?;
    be32(&d, if *d.first()? == 1 { 20 } else { 12 }).filter(|s| *s > 0)
}

fn clock(f: &mut Source, track: Box4) -> Option<Clock> {
    let head = inside(f, track, &[b"tkhd"]).and_then(|b| f.bytes(b.from, 24))?;
    let number = be32(&head, if head[0] == 1 { 20 } else { 12 })?;
    let table = inside(f, track, &[b"mdia", b"minf", b"stbl"])?;
    let kinds = inside(f, table, &[b"stsd"])?;
    let entry = boxes(f, kinds.from + 8, kinds.to).into_iter().find(|b| &b.kind == b"tmcd")?;
    // Six bytes of zero, a data reference, four bytes of zero, the flags, the time scale, the length of a frame, frames per second.
    let d = f.bytes(entry.from, 26)?;
    let (flags, scale, step) = (be32(&d, 12)?, be32(&d, 16)?, be32(&d, 20)?);
    if scale == 0 || step == 0 || scale / step > 1000 {
        return None;
    }
    let reel = boxes(f, entry.from + 26, entry.to).into_iter().find(|b| &b.kind == b"name").and_then(|b| content(f, b)).and_then(|d| {
        let n = be16(&d, 0)? as usize;
        Some(text(d.get(4..4 + n)?))
    });
    let near = inside(f, table, &[b"stco"]).and_then(|b| f.bytes(b.from, 12)).and_then(|d| be32(&d, 8)).map(u64::from);
    let far = inside(f, table, &[b"co64"]).and_then(|b| f.bytes(b.from, 16)).and_then(|d| be64(&d, 8));
    let first = be32(&f.bytes(near.or(far)?, 4)?, 0)? as i32 as i64;
    // An edit may begin inside the track.
    let skipped = inside(f, track, &[b"edts", b"elst"]).and_then(|b| content(f, b)).and_then(|d| media_time(&d)).unwrap_or(0);
    let skipped = skipped as i128 * scale as i128 / time_scale(f, track).unwrap_or(scale) as i128 / step as i128;
    let count = first.checked_add(i64::try_from(skipped).ok()?)?;
    Some(Clock { track: number, start: StartTime { count, rate: super::snap(scale, step), drop: flags & 1 != 0 }, reel })
}

/// The first moment an edit list plays, leaving out empty edits.
fn media_time(d: &[u8]) -> Option<i64> {
    let (wide, n) = (*d.first()? == 1, be32(d, 4)? as usize);
    (0..n.min(64)).find_map(|i| if wide { be64(d, 8 + i * 20 + 8).map(|v| v as i64) } else { be32(d, 8 + i * 12 + 4).map(|v| v as i32 as i64) }.filter(|t| *t >= 0))
}

/// MP4 gives `meta` a version of four bytes, QuickTime does not.
fn open_meta(f: &mut Source, b: Box4) -> Box4 {
    let plain = f.bytes(b.from, 8.min(b.to - b.from)).is_some_and(|d| d.get(4..8) == Some(b"hdlr"));
    if plain { b } else { Box4 { from: (b.from + 4).min(b.to), ..b } }
}

/// `com.apple.quicktime.creationdate`, which phones write with their time zone.
fn creation_key(f: &mut Source, meta: Box4) -> Option<String> {
    let keys = inside(f, meta, &[b"keys"]).and_then(|b| content(f, b))?;
    let (mut at, mut number) = (8, 1u32);
    while keys.get(at + 8..at + be32(&keys, at)? as usize)? != b"com.apple.quicktime.creationdate" {
        at += (be32(&keys, at)? as usize).max(8);
        number += 1;
    }
    let list = inside(f, meta, &[b"ilst"])?;
    let item = boxes(f, list.from, list.to).into_iter().find(|b| u32::from_be_bytes(b.kind) == number)?;
    let data = inside(f, item, &[b"data"]).and_then(|b| content(f, b))?;
    date(&text(data.get(8..)?))
}

/// The creation time of a movie, in seconds since 1904. Some programs count from 1970.
fn made(d: &[u8]) -> Option<String> {
    const FROM_1904: i64 = 2_082_844_800;
    let s = if *d.first()? == 1 { be64(d, 4)? as i64 } else { be32(d, 4)? as i64 };
    let unix = if s >= FROM_1904 { s - FROM_1904 } else { s };
    // Before 1990 there were no such files, so the clock was not set.
    (631_152_000..7_258_118_400).contains(&unix).then(|| moment(unix))
}

/// Seconds since 1970 as a date in UTC.
fn moment(unix: i64) -> String {
    let (days, s) = (unix.div_euclid(86400), unix.rem_euclid(86400));
    // Days are counted from 1 March of the year 0, so that a leap day comes last.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let year = yoe + era * 400 + (month <= 2) as i64;
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", s / 3600, s / 60 % 60, s % 60)
}

/// Puts a date into one form: `2026-03-14T09:26:53+01:00`, `…Z`, without an offset, or the day alone.
fn date(t: &str) -> Option<String> {
    let t = t.trim();
    let n = |a: usize, len: usize| t.get(a..a + len).filter(|x| x.bytes().all(|b| b.is_ascii_digit())).and_then(|x| x.parse::<u32>().ok());
    let (y, m, d) = (n(0, 4)?, n(5, 2)?, n(8, 2)?);
    if !(1990..2200).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let day = format!("{y:04}-{m:02}-{d:02}");
    let Some((h, min, s)) = n(11, 2).zip(n(14, 2)).zip(n(17, 2)).map(|((h, m), s)| (h, m, s)).filter(|t| t.0 < 24 && t.1 < 60 && t.2 < 61) else { return Some(day) };
    let zone = t[19..].trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let zone = match (zone.get(..1), zone.get(1..3), zone.get(zone.len().saturating_sub(2)..)) {
        (Some("Z"), ..) => "Z".to_string(),
        (Some(sign @ ("+" | "-")), Some(h), Some(m)) if zone.len() >= 5 && zone.is_ascii() => format!("{sign}{h}:{m}"),
        _ => String::new(),
    };
    Some(format!("{day}T{h:02}:{min:02}:{s:02}{zone}"))
}

// ---- Broadcast sound: EBU Tech 3285 and 3306, iXML

fn sound(f: &mut Source) -> Option<Found> {
    let mut found = Found::default();
    let (mut hz, mut count, mut long) = (0, None, None);
    let mut at = 12;
    for _ in 0..4096 {
        let Some(h) = f.bytes(at, 8) else { break };
        let kind: [u8; 4] = h[..4].try_into().unwrap();
        let mut size = le32(&h, 4)? as u64;
        match &kind {
            // Files over 4 GB give the real length of the sound here.
            b"ds64" => long = f.bytes(at + 8, 16).and_then(|d| Some(le32(&d, 8)? as u64 | (le32(&d, 12)? as u64) << 32)),
            b"data" if size == 0xffff_ffff => size = long?,
            b"fmt " => hz = le32(&f.bytes(at + 8, 16)?, 4)?,
            b"bext" => {
                let d = f.up_to(at + 8, size.min(602));
                if d.len() >= 346 {
                    // Dates may be written with any of - _ : space and full stop between their numbers.
                    let clean = |d: &[u8], c: char| text(d).chars().map(|x| if x.is_ascii_digit() { x } else { c }).collect::<String>();
                    found.recorded = date(&format!("{}T{}", clean(&d[320..330], '-'), clean(&d[330..338], ':')));
                    let samples = le32(&d, 338)? as u64 | (le32(&d, 342)? as u64) << 32;
                    // Programs that know no time write zero.
                    count = i64::try_from(samples).ok().filter(|s| *s > 0).or(count);
                }
            }
            b"iXML" => {
                let xml = String::from_utf8_lossy(&f.up_to(at + 8, size.min(LONGEST))).into_owned();
                found.reel = element(&xml, "TAPE").map(plain);
                let half = |name: &str| element(&xml, name).and_then(|t| t.trim().parse::<u32>().ok());
                if let (None, Some(high), Some(low)) = (count, half("TIMESTAMP_SAMPLES_SINCE_MIDNIGHT_HI"), half("TIMESTAMP_SAMPLES_SINCE_MIDNIGHT_LO")) {
                    count = Some(((high as i64) << 32) | low as i64).filter(|s| *s > 0);
                }
            }
            _ => {}
        }
        let Some(next) = size.checked_add(8 + (size & 1)).and_then(|n| at.checked_add(n)) else { break };
        at = next;
    }
    if hz > 0 {
        found.start = count.map(|count| StartTime { count, rate: Rate::new(hz, 1), drop: false });
    }
    Some(found)
}

// ---- MXF: SMPTE ST 377-1

/// Keys of the sets in the header start like this, then a number says which set it is.
const SET: [u8; 13] = [0x06, 0x0e, 0x2b, 0x34, 0x02, 0x53, 0x01, 0x01, 0x0d, 0x01, 0x01, 0x01, 0x01];
/// Header, body and footer partitions. The seventh byte is the version of the registry.
const PARTITION: [u8; 7] = [0x06, 0x0e, 0x2b, 0x34, 0x02, 0x05, 0x01];

#[derive(Default)]
struct Set {
    kind: u8,
    values: Vec<(u16, Vec<u8>)>,
}

impl Set {
    fn get(&self, tag: u16) -> Option<&[u8]> {
        self.values.iter().find(|v| v.0 == tag).map(|v| &v.1[..])
    }

    /// References to other sets: a count, their length, and the references.
    fn list(&self, tag: u16) -> Vec<&[u8]> {
        self.get(tag).and_then(|d| d.get(8..)).map(|d| d.chunks_exact(16).collect()).unwrap_or_default()
    }
}

fn mxf(f: &mut Source) -> Option<Found> {
    // A file may begin with up to 64 KB of something else.
    let head = f.up_to(0, 65536 + 16);
    let begin = head.windows(16).position(|w| w[..7] == PARTITION && w[8..14] == [0x0d, 0x01, 0x02, 0x01, 0x01, 0x02])?;
    let mut at = begin as u64;
    let mut sets: Vec<Set> = vec![];
    for n in 0..100_000 {
        let Some(h) = f.bytes(at, 17) else { break };
        let (size, head) = match h[16] {
            s if s < 0x80 => (s as u64, 17),
            s => {
                let k = (s & 0x7f) as u64;
                let Some(d) = f.bytes(at + 17, k).filter(|_| k <= 8) else { break };
                (d.iter().fold(0u64, |v, b| v << 8 | *b as u64), 17 + k)
            }
        };
        // The next partition or the first picture ends the header.
        if n > 0 && (h[..7] == PARTITION && h[8..14] == [0x0d, 0x01, 0x02, 0x01, 0x01, 0x03] || h[..8] == [0x06, 0x0e, 0x2b, 0x34, 0x01, 0x02, 0x01, 0x01]) {
            break;
        }
        if h[..13] == SET
            && let Some(d) = f.bytes(at + head, size.min(LONGEST))
        {
            let mut set = Set { kind: h[14], values: vec![] };
            let mut i = 0;
            while let (Some(tag), Some(len)) = (be16(&d, i), be16(&d, i + 2)) {
                let Some(v) = d.get(i + 4..i + 4 + len as usize) else { break };
                set.values.push((tag, v.to_vec()));
                i += 4 + len as usize;
            }
            sets.push(set);
        }
        let Some(next) = size.checked_add(head).and_then(|n| at.checked_add(n)) else { break };
        at = next;
    }
    let find = |id: &[u8]| sets.iter().find(|s| s.get(0x3c0a) == Some(id));
    let clock = |package: &Set| {
        package.list(0x4403).into_iter().filter_map(find).find_map(|track| {
            let rate = track.get(0x4b01).and_then(|d| Some((be32(d, 0)?, be32(d, 4)?))).filter(|r| r.0 > 0 && r.1 > 0)?;
            let sequence = find(track.get(0x4803)?)?;
            // A track may hold its one part without a sequence around it.
            let parts = if sequence.kind == 0x0f { sequence.list(0x1001).into_iter().filter_map(find).collect() } else { vec![sequence] };
            let c = parts.into_iter().find(|p| p.kind == 0x14)?;
            let base = be16(c.get(0x1502)?, 0)? as u32;
            // The numbers follow the rounded base. The track gives the exact rate.
            let rate = if (rate.0 as f64 / rate.1 as f64 - base as f64).abs() < 0.5 { Rate::new(rate.0, rate.1) } else { Rate::new(base, 1) };
            let count = be64(c.get(0x1501)?, 0)? as i64;
            Some(StartTime { count, rate: super::snap(rate.num, rate.den), drop: c.get(0x1503).is_some_and(|d| d.first() == Some(&1)) })
        })
    };
    // The material package is the clip as it should play. The file package describes what was recorded.
    let of = |kind: u8| sets.iter().filter(move |s| s.kind == kind);
    let start = of(0x36).find_map(clock).or_else(|| of(0x37).find_map(clock));
    let recorded = of(0x36).chain(of(0x37)).find_map(|p| {
        let d = p.get(0x4405).filter(|d| d.len() >= 7)?;
        date(&format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", be16(d, 0)?, d[2], d[3], d[4], d[5], d[6]))
    });
    Some(Found { start, recorded, reel: None })
}

// ---- The XML of Sony cameras

/// The note a camera writes beside a clip: `C0001M01.XML` for `C0001.MP4`.
fn beside(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    let names = [format!("{stem}M01.XML"), format!("{stem}M01.xml"), format!("{stem}.XML"), format!("{stem}.xml")];
    let file: PathBuf = names.into_iter().map(|n| path.with_file_name(n)).find(|p| p.is_file())?;
    if std::fs::metadata(&file).ok()?.len() > LONGEST {
        return None;
    }
    let text = String::from_utf8_lossy(&std::fs::read(file).ok()?).into_owned();
    text.contains("<NonRealTimeMeta").then_some(text)
}

/// Reads `NonRealTimeMeta`: the first change of its timecode table and the date with its time zone.
fn camera_note(xml: &str, picture: Rate) -> Found {
    let mut found = Found { recorded: open_tag(xml, "CreationDate").and_then(|t| attribute(t, "value")).and_then(|v| date(&v)), ..Default::default() };
    let table = open_tag(xml, "LtcChangeTable");
    let first = tags(xml, "LtcChange").find(|t| attribute(t, "frameCount").as_deref() == Some("0"));
    let base = table.and_then(|t| attribute(t, "tcFps")).and_then(|v| v.trim().parse::<u32>().ok()).filter(|b| (1..=240).contains(b));
    if let (Some(value), Some(base)) = (first.and_then(|t| attribute(t, "value")), base) {
        found.start = ltc(&value, base, picture);
    }
    found
}

/// Eight digits as they lie on tape: frames, seconds, minutes, hours. The frames carry the drop frame flag.
fn ltc(value: &str, base: u32, picture: Rate) -> Option<StartTime> {
    let raw = u32::from_str_radix(value.trim(), 16).ok().filter(|_| value.trim().len() == 8)?;
    let [f, s, m, h] = raw.to_be_bytes();
    let digits = |b: u8, mask: u8| {
        let b = b & mask;
        (b & 15 < 10).then_some(((b >> 4) * 10 + (b & 15)) as i64)
    };
    let (f, s, m, h, drop) = (digits(f, 0x3f)?, digits(s, 0x7f)?, digits(m, 0x7f)?, digits(h, 0x3f)?, f & 0x40 != 0);
    if f >= base as i64 || s > 59 || m > 59 || h > 23 {
        return None;
    }
    let slow = drop || picture.den == 1001;
    let rate = if slow { Rate::new(base * 1000, 1001) } else { Rate::new(base, 1) };
    let minutes = h * 60 + m;
    let left_out = if drop { base as i64 / 15 * (minutes - minutes / 10) } else { 0 };
    Some(StartTime { count: (minutes * 60 + s) * base as i64 + f - left_out, rate, drop })
}

/// Opening tags of one name, with or without a prefix. Enough for these notes, whose text holds no markup.
fn tags<'a>(xml: &'a str, name: &'a str) -> impl Iterator<Item = &'a str> {
    xml.split('<').skip(1).filter_map(move |t| {
        let t = t.split('>').next()?;
        let full = t.split(|c: char| c.is_whitespace() || c == '/').next()?;
        (full.rsplit(':').next() == Some(name)).then_some(t)
    })
}

fn open_tag<'a>(xml: &'a str, name: &'a str) -> Option<&'a str> {
    tags(xml, name).next()
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    tag.match_indices(name).find_map(|(i, _)| {
        let before = tag[..i].chars().next_back()?;
        let rest = tag[i + name.len()..].trim_start().strip_prefix('=')?.trim_start();
        let quote = rest.chars().next().filter(|q| matches!(q, '"' | '\''))?;
        before.is_whitespace().then(|| rest[1..].split(quote).next().map(|v| plain(v)))?
    })
}

fn element<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let from = xml.find(&format!("<{name}>"))? + name.len() + 2;
    let to = xml[from..].find(&format!("</{name}>"))? + from;
    Some(&xml[from..to])
}

fn plain(t: &str) -> String {
    t.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_take_one_form() {
        assert_eq!(moment(0), "1970-01-01T00:00:00Z");
        assert_eq!(moment(951_826_154), "2000-02-29T12:09:14Z");
        assert_eq!(moment(1_773_480_413), "2026-03-14T09:26:53Z");
        for (from, to) in [
            ("2026-03-14T09:26:53+0100", "2026-03-14T09:26:53+01:00"),
            ("2026-03-14T09:26:53-03:30", "2026-03-14T09:26:53-03:30"),
            ("2026-03-14 09:26:53.250Z", "2026-03-14T09:26:53Z"),
            ("2026:03:14 09:26:53", "2026-03-14T09:26:53"),
            ("2026-03-14", "2026-03-14"),
        ] {
            assert_eq!(date(from).as_deref(), Some(to));
        }
        for bad in ["", "0000-00-00T00:00:00", "1904-01-01T00:00:00Z", "2026-13-01", "yesterday", "2026-03-\u{e9}4"] {
            assert_eq!(date(bad), None, "{bad}");
        }
    }

    #[test]
    fn timecode_as_it_lies_on_tape() {
        let ntsc = Rate::new(60000, 1001);
        let t = ltc("07563412", 30, ntsc).unwrap();
        assert_eq!((t.count, t.rate, t.drop, t.text(ntsc).as_str()), ((12 * 3600 + 34 * 60 + 56) * 30 + 7, Rate::new(30000, 1001), false, "12:34:56:07"));
        let t = ltc("42000101", 30, ntsc).unwrap();
        assert_eq!((t.drop, t.text(ntsc).as_str()), (true, "01:01:00;02"));
        assert_eq!(t.count, Rate::new(30000, 1001).parse_timecode("01:01:00;02").unwrap());
        assert_eq!(ltc("24000010", 25, Rate::new(50, 1)).unwrap().text(Rate::new(50, 1)), "10:00:00:24");
        for bad in ["", "0756341", "075634120", "zz563412", "30000000", "0b000000", "00600000"] {
            assert_eq!(ltc(bad, 30, ntsc), None, "{bad}");
        }
    }
}
