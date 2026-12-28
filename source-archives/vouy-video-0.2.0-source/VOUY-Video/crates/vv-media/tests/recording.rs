//! The timecode, the date and the tape a recording carries, read from files made by the ffmpeg program and from hand-made ones.

mod common;

use common::*;
use vv_core::{MediaInfo, Rate, StartTime};
use vv_media::probe;

fn info(f: &Folder, name: &str) -> MediaInfo {
    probe(&f.file(name)).unwrap_or_else(|e| panic!("{name}: {e}")).1
}

/// Frames from zero, counted by hand: every number, less the ones that drop frame leaves out.
fn count(text: &str, base: i64) -> i64 {
    let v: Vec<i64> = text.split([':', ';']).map(|p| p.parse().unwrap()).collect();
    let minutes = v[0] * 60 + v[1];
    let left_out = if text.contains(';') { base / 15 * (minutes - minutes / 10) } else { 0 };
    (minutes * 60 + v[2]) * base + v[3] - left_out
}

const SOURCE: &str = "-f lavfi -i color=c=gray:s=320x180:d=0.4";

#[test]
fn a_timecode_track_is_read() {
    let f = Folder::new("clock");
    for (rate, base, exact, tc) in [
        ("24000/1001", 24, Rate::new(24000, 1001), "01:00:00:00"),
        ("25", 25, Rate::new(25, 1), "10:11:12:13"),
        ("30000/1001", 30, Rate::new(30000, 1001), "10:11:12;13"),
        ("30000/1001", 30, Rate::new(30000, 1001), "10:11:12:13"),
        ("30", 30, Rate::new(30, 1), "23:59:59:29"),
        ("50", 50, Rate::new(50, 1), "00:00:01:49"),
        ("60000/1001", 60, Rate::new(60000, 1001), "14:29:00;04"),
    ] {
        for (ext, codec) in [("mov", "-c:v mjpeg"), ("mp4", "-c:v libx264 -preset ultrafast"), ("mxf", "-c:v mpeg2video -b:v 4M")] {
            // MXF knows only the rates of television.
            if ext == "mxf" && exact == Rate::new(30, 1) {
                continue;
            }
            let name = format!("a.{ext}");
            ffmpeg(&f, &format!("{SOURCE}:r={rate} {codec} -timecode {tc} {name}"));
            let i = info(&f, &name);
            let want = StartTime { count: count(tc, base), rate: exact, drop: tc.contains(';') };
            assert_eq!(i.start, Some(want), "{ext} at {rate}, {tc}");
            assert_eq!(want.text(i.rate), tc, "{ext} at {rate}");
        }
    }
    ffmpeg(&f, &format!("{SOURCE}:r=25 -c:v libx264 none.mp4"));
    assert_eq!(info(&f, "none.mp4").start, None);
}

#[test]
fn a_date_and_a_reel_are_read() {
    let f = Folder::new("dates");
    ffmpeg(&f, &format!("{SOURCE}:r=25 -c:v mjpeg -metadata creation_time=2026-03-14T09:26:53Z -metadata:s:v reel_name=A001C002 -timecode 01:00:00:00 a.mov"));
    let i = info(&f, "a.mov");
    assert_eq!((i.recorded.as_deref(), i.reel.as_deref()), (Some("2026-03-14T09:26:53Z"), Some("A001C002")));
    ffmpeg(&f, &format!("{SOURCE}:r=25 -c:v mpeg2video -metadata creation_time=2026-03-14T09:26:53Z a.mxf"));
    assert_eq!(info(&f, "a.mxf").recorded.as_deref(), Some("2026-03-14T09:26:53Z"));
    // A phone writes the time where it was, with the zone, in a table of names and values.
    ffmpeg(&f, &format!("{SOURCE}:r=25 -c:v mjpeg -movflags use_metadata_tags -metadata com.apple.quicktime.creationdate=2026-03-14T10:26:53+0100 -metadata creation_time=2026-03-14T09:26:53Z phone.mov"));
    assert_eq!(info(&f, "phone.mov").recorded.as_deref(), Some("2026-03-14T10:26:53+01:00"));
    ffmpeg(&f, &format!("{SOURCE}:r=25 -c:v mjpeg -fflags +bitexact none.mov"));
    assert_eq!(info(&f, "none.mov").recorded, None);
}

#[test]
fn a_broadcast_sound_file_tells_when_it_began() {
    let f = Folder::new("sound");
    let hours = |h: i64, hz: i64| h * 3600 * hz + 1234;
    for (hz, samples, more, name) in [(48000, hours(10, 48000), "", "a.wav"), (44100, hours(13, 44100), "", "b.wav"), (96000, hours(23, 96000), "-rf64 always", "c.wav")] {
        ffmpeg(
            &f,
            &format!(
                "-f lavfi -i sine=r={hz}:d=0.5 -write_bext 1 {more} -metadata time_reference={samples} -metadata origination_date=2026-03-14 -metadata origination_time=09:26:53 {name}"
            ),
        );
        let i = info(&f, name);
        let start = StartTime { count: samples, rate: Rate::new(hz as u32, 1), drop: false };
        assert_eq!(i.start, Some(start), "{name}");
        assert_eq!(i.recorded.as_deref(), Some("2026-03-14T09:26:53"), "{name}");
    }
    assert_eq!(info(&f, "a.wav").start.unwrap().text(Rate::new(25, 1)), "10:00:00:00");
    // The notes of a sound recorder come after the sound.
    let mut d = std::fs::read(f.file("a.wav")).unwrap();
    let note = b"<?xml version=\"1.0\"?><BWFXML><TAPE>DAY 1 &amp; 2</TAPE><SPEED><TIMECODE_RATE>25/1</TIMECODE_RATE></SPEED></BWFXML>";
    d.extend(b"iXML");
    d.extend((note.len() as u32).to_le_bytes());
    d.extend(note);
    d.extend(vec![0; note.len() % 2]);
    let size = d.len() as u32 - 8;
    d[4..8].copy_from_slice(&size.to_le_bytes());
    std::fs::write(f.file("d.wav"), d).unwrap();
    let i = info(&f, "d.wav");
    assert_eq!((i.reel.as_deref(), i.start.unwrap().count), (Some("DAY 1 & 2"), hours(10, 48000)));
    ffmpeg(&f, "-f lavfi -i sine=d=0.2 none.wav");
    assert_eq!((info(&f, "none.wav").start, info(&f, "none.wav").recorded), (None, None));
}

fn camera_note(value: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<NonRealTimeMeta xmlns="urn:schemas-professionalDisc:nonRealTimeMeta:ver.2.00" lastUpdate="2026-03-14T10:26:53+01:00">
	<Duration value="250"/>
	<LtcChangeTable tcFps="30" halfStep="true">
		<LtcChange frameCount="0" value="{value}" status="increment"/>
		<LtcChange frameCount="249" value="00000000" status="end"/>
	</LtcChangeTable>
	<CreationDate value="2026-03-14T10:26:53+01:00"/>
</NonRealTimeMeta>"#
    )
}

/// Sony cameras write a note beside the clip, and the same note into it.
#[test]
fn the_note_of_a_camera_is_read_beside_a_clip_and_inside_it() {
    let f = Folder::new("camera");
    let make = |name: &str| ffmpeg(&f, &format!("{SOURCE}:r=60000/1001 -c:v libx264 -preset ultrafast {name}"));
    make("C0001.MP4");
    std::fs::write(f.file("C0001M01.XML"), camera_note("42000101")).unwrap();
    let want = StartTime { count: count("01:01:00;02", 30), rate: Rate::new(30000, 1001), drop: true };
    let i = info(&f, "C0001.MP4");
    assert_eq!((i.start, i.recorded.as_deref()), (Some(want), Some("2026-03-14T10:26:53+01:00")));
    make("C0002.MP4");
    let xml = camera_note("07563412");
    let part = |kind: &[u8; 4], d: &[u8]| [&(d.len() as u32 + 8).to_be_bytes()[..], kind, d].concat();
    let handler = part(b"hdlr", &[&[0; 8][..], b"nrtm", &[0; 13]].concat());
    let meta = part(b"meta", &[&[0; 4][..], &handler, &part(b"xml ", &[&[0; 4][..], xml.as_bytes()].concat())].concat());
    let mut d = std::fs::read(f.file("C0002.MP4")).unwrap();
    d.extend(meta);
    std::fs::write(f.file("C0002.MP4"), d).unwrap();
    let i = info(&f, "C0002.MP4");
    assert_eq!(i.start.unwrap().text(i.rate), "12:34:56:07");
    assert_eq!(i.recorded.as_deref(), Some("2026-03-14T10:26:53+01:00"));
    // Some other XML with the name of the clip is left alone.
    make("C0003.MP4");
    std::fs::write(f.file("C0003.XML"), "<fcpxml version=\"1.10\"/>").unwrap();
    assert_eq!(info(&f, "C0003.MP4").start, None);
}

/// Damage may hide what a recording says, and must not stop the import or the app.
#[test]
fn damaged_descriptions_do_no_harm() {
    let f = Folder::new("damaged");
    ffmpeg(&f, &format!("{SOURCE}:r=25 -c:v mjpeg -timecode 10:11:12:13 a.mov"));
    ffmpeg(&f, &format!("{SOURCE}:r=25 -c:v mpeg2video -timecode 10:11:12:13 a.mxf"));
    ffmpeg(&f, "-f lavfi -i sine=d=0.1 -write_bext 1 -metadata time_reference=48000 a.wav");
    let mut seed = 7u32;
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as usize % n
    };
    for name in ["a.mov", "a.mxf", "a.wav"] {
        let whole = std::fs::read(f.file(name)).unwrap();
        for i in 0..60 {
            let mut d = whole.clone();
            if i % 3 == 0 {
                d.truncate(next(d.len()));
            }
            // The descriptions lie at the start of MXF and WAV files and at the end of the MOV file.
            let area = d.len().min(6000);
            let from = if name == "a.mov" { d.len() - area } else { 0 };
            for _ in 0..=i % 7 {
                if area > 0 {
                    d[from + next(area)] = [0, 0xff, 0x7f, next(256) as u8][next(4)];
                }
            }
            let bad = format!("bad.{}", &name[2..]);
            std::fs::write(f.file(&bad), d).unwrap();
            let _ = probe(&f.file(&bad));
        }
    }
}

/// Sizes and times that no camera writes: a box without content, lengths as large as a number can be, an edit list out of reach.
#[test]
fn impossible_sizes_do_no_harm() {
    let f = Folder::new("impossible");
    ffmpeg(&f, &format!("{SOURCE}:r=25 -c:v mjpeg -timecode 10:11:12:13 a.mov"));
    ffmpeg(&f, &format!("{SOURCE}:r=25 -c:v mpeg2video -timecode 10:11:12:13 a.mxf"));
    ffmpeg(&f, "-f lavfi -i sine=d=0.1 -rf64 always a.wav");
    let read = |name: &str| std::fs::read(f.file(name)).unwrap();
    let all = |d: &[u8], what: &[u8]| d.windows(what.len()).enumerate().filter(|w| w.1 == what).map(|w| w.0).collect::<Vec<_>>();
    let check = |name: &str, d: &[u8]| {
        std::fs::write(f.file(name), d).unwrap();
        let _ = probe(&f.file(name));
    };

    let whole = read("a.mov");
    let heads = all(&whole, b"mdhd");
    assert_eq!(heads.len(), 2);
    for at in &heads {
        // The box ends where it begins, and what was in it is free space.
        let mut d = whole.clone();
        let size = u32::from_be_bytes(d[at - 4..*at].try_into().unwrap());
        d[at - 4..*at].copy_from_slice(&8u32.to_be_bytes());
        d[at + 4..at + 8].copy_from_slice(&(size - 8).to_be_bytes());
        d[at + 8..at + 12].copy_from_slice(b"free");
        check("empty.mov", &d);
    }
    let at = *all(&whole, b"elst").last().unwrap();
    let mut d = whole.clone();
    // The wide form with the largest time in it.
    d[at + 4] = 1;
    d[at + 8..at + 12].copy_from_slice(&1u32.to_be_bytes());
    let end = (at + 28).min(d.len());
    d[at + 12..end].fill(0x7f);
    check("far.mov", &d);

    let whole = read("a.mxf");
    let set = [0x06, 0x0e, 0x2b, 0x34, 0x02, 0x53, 0x01, 0x01, 0x0d, 0x01, 0x01, 0x01, 0x01];
    for at in all(&whole, &set) {
        let mut d = whole.clone();
        d[at + 16] = 0x88;
        d[at + 17..at + 25].fill(0xff);
        check("long.mxf", &d);
    }

    let whole = read("a.wav");
    let at = all(&whole, b"ds64")[0];
    let mut d = whole.clone();
    d[at + 16..at + 24].fill(0xff);
    let at = all(&whole, b"data")[0];
    d[at + 4..at + 8].fill(0xff);
    check("long.wav", &d);
}
