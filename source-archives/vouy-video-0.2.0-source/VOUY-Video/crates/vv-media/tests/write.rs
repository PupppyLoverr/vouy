mod common;

use common::*;
use std::path::Path;
use vv_core::{ColorMode, MediaKind, Rate};
use vv_frame::Frame;
use vv_media::*;

const SDR: ColorMode = ColorMode::Rec709;
const FILM: Rate = Rate { num: 30000, den: 1001 };

fn settings(video: Option<VideoCodec>, audio: Option<AudioCodec>) -> ExportSettings {
    ExportSettings { video, audio, speed: "veryfast".into(), quality: 14, keyframe_interval: 1.0, ..Default::default() }
}

/// Writes numbered pictures with a click in the sound at one second.
fn write(path: &Path, s: &ExportSettings, w: usize, h: usize, count: usize, rate: Rate) -> Vec<String> {
    let mut e = Encoder::create(path, s, w as u32, h as u32, rate, 48_000).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    for n in 0..count {
        if s.video.is_some() {
            e.video(&bars_frame(n, w, h)).unwrap();
        }
        let (a, b) = (rate.sample(n as i64, 48_000), rate.sample(n as i64 + 1, 48_000));
        let sound: Vec<f32> = (a..b).flat_map(|i| [if i == 48_000 { 0.9 } else { 0.0 }; 2]).collect();
        e.audio(&sound).unwrap();
    }
    let notes = e.notes().to_vec();
    e.finish().unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    notes
}

fn check_film(f: &Folder, name: &str, count: usize, w: u32, h: u32) {
    let mut r = VideoReader::open(&f.file(name), ReadOptions::default()).unwrap_or_else(|e| panic!("{name}: {e}"));
    let i = r.info().clone();
    assert_eq!((i.width, i.height), (w, h), "{name}");
    assert_eq!(i.rate.frames(i.duration), count as i64, "{name}: {i:?}");
    for n in (0..count).step_by(7).chain([count - 1, 3, 40]) {
        assert_eq!(number(&*r.frame(i.rate.seconds(n as i64), None, SDR).unwrap()), n, "{name}");
    }
}

fn check_click(f: &Folder, name: &str, slack: i64) {
    let mut r = AudioReader::open(&f.file(name), 48_000).unwrap_or_else(|e| panic!("{name}: {e}"));
    let mut s = vec![0.0; 100_000 * 2];
    r.read(0, &mut s).unwrap();
    let at = loudest(&s, 0, 100_000) as i64;
    assert!((at - 48_000).abs() <= slack, "{name}: click at {at}");
    assert!(s[at as usize * 2] > 0.3, "{name}: {}", s[at as usize * 2]);
}

#[test]
fn every_film_type() {
    use AudioCodec::*;
    use VideoCodec::*;
    let f = Folder::new("types");
    let count = 65;
    for (name, video, audio, profile, bits, codec, format) in [
        ("h264.mp4", H264, Aac, "", 8, "h264", "yuv420p"),
        ("h264-10.mp4", H264, Aac, "", 10, "h264", "yuv420p10le"),
        ("h264.mov", H264, Pcm24, "", 8, "h264", "yuv420p"),
        ("h264.mkv", H264, Flac, "", 8, "h264", "yuv420p"),
        ("h264.ts", H264, Aac, "", 8, "h264", "yuv420p"),
        ("h264.avi", H264, Pcm16, "", 8, "h264", "yuv420p"),
        ("h264.mxf", H264, Pcm24, "", 8, "h264", "yuv420p"),
        ("vp9.webm", Vp9, Opus, "", 8, "vp9", "yuv420p"),
        ("vp9-10.webm", Vp9, Opus, "", 10, "vp9", "yuv420p10le"),
        ("vp9.mp4", Vp9, Opus, "", 8, "vp9", "yuv420p"),
        ("proxy.mov", ProRes, Pcm16, "proxy", 10, "prores", "yuv422p10le"),
        ("lt.mov", ProRes, Pcm16, "lt", 10, "prores", "yuv422p10le"),
        ("standard.mov", ProRes, Pcm16, "standard", 10, "prores", "yuv422p10le"),
        ("hq.mov", ProRes, Pcm24, "hq", 10, "prores", "yuv422p10le"),
        ("4444.mov", ProRes, Pcm24, "4444", 10, "prores", "yuv444p12le"),
        ("prores.mxf", ProRes, Pcm24, "hq", 10, "prores", "yuv422p10le"),
        ("lb.mov", DnxHr, Pcm24, "lb", 8, "dnxhd", "yuv422p"),
        ("sq.mov", DnxHr, Pcm24, "sq", 8, "dnxhd", "yuv422p"),
        ("dhq.mxf", DnxHr, Pcm24, "hq", 8, "dnxhd", "yuv422p"),
        ("hqx.mov", DnxHr, Pcm24, "hqx", 10, "dnxhd", "yuv422p10le"),
        ("d444.mov", DnxHr, Pcm24, "444", 10, "dnxhd", "yuv444p10le"),
        ("ffv1.mkv", Ffv1, Flac, "", 8, "ffv1", "bgr0"),
        ("ffv1-10.mkv", Ffv1, Pcm16, "", 10, "ffv1", "gbrp10le"),
        ("ffv1.avi", Ffv1, Pcm16, "", 8, "ffv1", "bgr0"),
        ("mjpeg.mov", Mjpeg, Pcm16, "", 8, "mjpeg", "yuvj422p"),
        ("mjpeg.avi", Mjpeg, Pcm16, "", 8, "mjpeg", "yuvj422p"),
        ("png.mov", Png, Pcm16, "", 8, "png", "rgb24"),
        ("png16.mkv", Png, Aac, "", 10, "png", "rgb48be"),
    ] {
        let s = ExportSettings { profile: profile.into(), bit_depth: bits, ..settings(Some(video), Some(audio)) };
        let notes = write(&f.file(name), &s, 320, 180, count, FILM);
        assert!(notes.is_empty(), "{name}: {notes:?}");
        let p = ffprobe(
            &f,
            "-select_streams v -count_packets -show_entries stream=codec_name,pix_fmt,r_frame_rate,nb_read_packets,color_space,color_transfer,color_primaries,color_range",
            name,
        );
        assert!(p.contains(&format!("codec_name={codec}\n")) && p.contains(&format!("pix_fmt={format}\n")), "{name}: {p}");
        assert!(p.contains("r_frame_rate=30000/1001") && p.contains(&format!("nb_read_packets={count}\n")), "{name}: {p}");
        if !matches!(video, Ffv1 | Png | Mjpeg) && !name.ends_with("avi") {
            assert!(
                p.contains("color_space=bt709") && p.contains("color_transfer=bt709") && p.contains("color_primaries=bt709") && !p.contains("color_range=pc"),
                "{name}: {p}"
            );
        }
        check_film(&f, name, count, 320, 180);
        let slack = match name {
            "h264.ts" | "vp9.mp4" | "vp9.webm" | "vp9-10.webm" => 50,
            _ => 1,
        };
        check_click(&f, name, slack);
        assert!(!f.file(&format!("{name}.part")).exists());
    }
}

#[test]
fn every_sound_type() {
    use AudioCodec::*;
    let f = Folder::new("sounds");
    for (name, audio, codec) in [
        ("a.wav", Pcm16, "pcm_s16le"),
        ("b.wav", Pcm24, "pcm_s24le"),
        ("a.aif", Pcm16, "pcm_s16be"),
        ("a.mp3", Mp3, "mp3"),
        ("a.flac", Flac, "flac"),
        ("a.m4a", Aac, "aac"),
        ("a.ogg", Opus, "opus"),
        ("f.ogg", Flac, "flac"),
        ("a.opus", Opus, "opus"),
        ("a.mka", Aac, "aac"),
        ("a.mp4", Aac, "aac"),
    ] {
        write(&f.file(name), &settings(None, Some(audio)), 0, 0, 65, Rate::new(30, 1));
        assert!(ffprobe(&f, "-show_entries stream=codec_name", name).contains(&format!("codec_name={codec}\n")));
        let (kind, i) = probe(&f.file(name)).unwrap();
        assert_eq!(kind, MediaKind::Audio);
        assert!((i.duration - 65.0 / 30.0).abs() < 0.03, "{name}: {}", i.duration);
        check_click(&f, name, 1);
    }
    // The sound may arrive at another rate and in odd pieces.
    let e = Encoder::create(&f.file("r.m4a"), &settings(None, Some(Opus)), 0, 0, Rate::new(25, 1), 44_100).err().unwrap();
    assert!(e.to_string().contains("Opus"), "{e}");
    for (name, codec) in [("r.opus", Opus), ("r.wav", Pcm24), ("r.mp3", Mp3)] {
        let mut w = Encoder::create(&f.file(name), &settings(None, Some(codec)), 0, 0, Rate::new(25, 1), 44_100).unwrap();
        let all: Vec<f32> = (0..88_200).flat_map(|i| [if i == 44_100 { 0.9f32 } else { 0.0 }; 2]).collect();
        let (mut at, mut n) = (0, 2);
        while at < all.len() {
            let to = (at + n).min(all.len());
            w.audio(&all[at..to]).unwrap();
            (at, n) = (to, (n * 7 + 2) % 9000 & !1);
        }
        w.finish().unwrap();
        check_click(&f, name, 1);
    }
}

#[test]
fn colours_survive() {
    use VideoCodec::*;
    let f = Folder::new("exact");
    let colours =
        [[1.0, 1.0, 1.0], [0.0, 0.0, 0.0], [0.5, 0.5, 0.5], [0.85, 0.15, 0.15], [0.15, 0.8, 0.25], [0.1, 0.2, 0.85], [0.95, 0.8, 0.2], [0.75, 0.55, 0.45]];
    let picture = |alpha: bool| {
        Frame::from_fn(512, 128, |x, _| {
            let i = x / 64;
            let a = if alpha && i % 2 == 1 { 0.4 } else { 1.0 };
            [colours[i][0] * a, colours[i][1] * a, colours[i][2] * a, a]
        })
    };
    for (name, codec, profile, bits, alpha, by) in [
        ("a.mp4", H264, "", 8, false, 0.012),
        ("b.mp4", H264, "", 10, false, 0.006),
        ("a.webm", Vp9, "", 8, false, 0.012),
        ("t.webm", Vp9, "", 8, true, 0.014),
        ("a.mov", ProRes, "hq", 10, false, 0.006),
        ("t.mov", ProRes, "4444", 10, true, 0.006),
        ("x.mov", ProRes, "", 10, true, 0.006),
        ("d.mov", DnxHr, "hqx", 10, false, 0.006),
        ("a.mkv", Ffv1, "", 8, false, 0.0021),
        ("t.mkv", Ffv1, "", 8, true, 0.0045),
        ("u.mkv", Ffv1, "", 10, true, 0.0015),
        ("j.mov", Mjpeg, "", 8, false, 0.012),
        ("n_%03d.png", Png, "", 8, true, 0.0045),
        ("m_%03d.png", Png, "", 10, true, 0.0002),
        ("a.gif", Gif, "", 8, false, 0.0021),
    ] {
        let s = ExportSettings { profile: profile.into(), bit_depth: bits, keep_alpha: alpha, ..settings(Some(codec), None) };
        let p = picture(alpha);
        let mut e = Encoder::create(&f.file(name), &s, 512, 128, Rate::new(25, 1), 48_000).unwrap();
        for _ in 0..5 {
            e.video(&p).unwrap();
        }
        assert!(e.notes().is_empty(), "{name}: {:?}", e.notes());
        e.finish().unwrap();
        let first = name.replace("%03d", "002");
        let back = VideoReader::open(&f.file(&first), ReadOptions::default()).unwrap().frame(0.1, None, SDR).unwrap();
        for i in 0..8 {
            let (got, want) = (back.at(i * 64 + 32, 64), p.at(i * 64 + 32, 64));
            assert!(close(got, want, by), "{name} patch {i}: {got:?} instead of {want:?}");
        }
    }
}

#[test]
fn hdr_films() {
    use VideoCodec::*;
    let f = Folder::new("hdrout");
    // Dark, grey, white and a highlight at about 1000 nits, plus a strong green.
    let hot = (1000.0f32 / 203.0).powf(1.0 / 2.4);
    let levels = [[0.1, 0.1, 0.1], [0.5, 0.5, 0.5], [1.0, 1.0, 1.0], [hot, hot, hot], [0.2, 1.1, 0.1]];
    let p = Frame::from_fn(400, 120, |x, _| {
        let c = levels[x / 80];
        [c[0], c[1], c[2], 1.0]
    });
    for (name, codec, color, bits, trc) in [
        ("a.mp4", H264, ColorMode::Hdr10, 8, "smpte2084"),
        ("b.mp4", H264, ColorMode::Hlg, 10, "arib-std-b67"),
        ("a.webm", Vp9, ColorMode::Hdr10, 10, "smpte2084"),
        ("a.mov", ProRes, ColorMode::Hdr10, 10, "smpte2084"),
        ("h.mov", ProRes, ColorMode::Hlg, 10, "arib-std-b67"),
        ("d.mxf", DnxHr, ColorMode::Hdr10, 10, "smpte2084"),
        ("a.mkv", Ffv1, ColorMode::Hdr10, 10, "smpte2084"),
    ] {
        let s = ExportSettings { color, bit_depth: bits, ..settings(Some(codec), None) };
        let mut e = Encoder::create(&f.file(name), &s, 400, 120, Rate::new(24, 1), 48_000).unwrap();
        for _ in 0..10 {
            e.video(&p).unwrap();
        }
        assert_eq!(e.notes().len(), (bits == 8) as usize, "{:?}", e.notes());
        e.finish().unwrap();
        let i = probe(&f.file(name)).unwrap().1;
        assert_eq!((i.color_transfer.as_str(), i.color_primaries.as_str()), (trc, "bt2020"), "{name}");
        let back = VideoReader::open(&f.file(name), ReadOptions::default()).unwrap().frame(0.2, None, color).unwrap();
        for (i, want) in levels.iter().enumerate() {
            let got = back.at(i * 80 + 40, 60);
            assert!(close(got, [want[0], want[1], want[2], 1.0], 0.02), "{name} level {i}: {got:?} instead of {want:?}");
        }
    }
    let side = ffprobe(&f, "-show_streams -show_entries stream_side_data", "a.mp4");
    assert!(side.contains("max_luminance") && side.contains("max_content=1000") && side.contains("Mastering display"), "{side}");
    // The colour box must be there for players that do not look inside the picture stream.
    let raw = std::fs::read(f.file("a.mp4")).unwrap();
    for atom in ["colrnclx", "mdcv", "clli"] {
        assert!(raw.windows(atom.len()).any(|w| w == atom.as_bytes()), "{atom}");
    }
}

#[test]
fn extras() {
    let f = Folder::new("extras");
    for name in ["a.mp4", "a.mkv", "a.webm", "a.mov"] {
        let (v, a) = if name == "a.webm" { (VideoCodec::Vp9, AudioCodec::Opus) } else { (VideoCodec::H264, AudioCodec::Aac) };
        let s = ExportSettings {
            metadata: vec![("title".into(), "Über film".into()), ("artist".into(), "Somebody".into())],
            chapters: vec![(1.0, "Second".into()), (0.0, "First".into())],
            ..settings(Some(v), Some(a))
        };
        write(&f.file(name), &s, 160, 90, 60, Rate::new(30, 1));
        let p = ffprobe(&f, "-show_chapters -show_entries format_tags", name);
        assert!(p.contains("Über film") && p.contains("Somebody"), "{name}: {p}");
        assert!(
            p.contains("TAG:title=First") && p.contains("TAG:title=Second") && p.contains("start_time=1.000000") && p.contains("end_time=2.0"),
            "{name}: {p}"
        );
    }
    write(
        &f.file("a.mp3"),
        &ExportSettings {
            chapters: vec![(0.0, "One".into()), (1.0, "Two".into())],
            metadata: vec![("title".into(), "Song".into())],
            ..settings(None, Some(AudioCodec::Mp3))
        },
        0,
        0,
        60,
        Rate::new(30, 1),
    );
    let p = ffprobe(&f, "-show_chapters -show_entries format_tags", "a.mp3");
    assert!(p.contains("TAG:title=One") && p.contains("TAG:title=Two") && p.contains("Song") && p.contains("end_time=2.0"), "{p}");
    // The index comes first, so that playback can start before the whole file has arrived.
    let raw = std::fs::read(f.file("a.mp4")).unwrap();
    let place = |s: &[u8]| raw.windows(4).position(|w| w == s).unwrap();
    assert!(place(b"moov") < place(b"mdat"));
    // Odd sizes, keyframes and a chosen bit rate.
    let s = ExportSettings { video_bitrate: Some(400_000), ..settings(Some(VideoCodec::H264), None) };
    let notes = write(&f.file("odd.mp4"), &s, 161, 91, 90, Rate::new(30, 1));
    assert!(notes.len() == 1 && notes[0].contains("162 x 92"), "{notes:?}");
    check_film(&f, "odd.mp4", 90, 162, 92);
    let p = ffprobe(&f, "-select_streams v -show_entries packet=flags", "odd.mp4");
    let keys: Vec<usize> = p.lines().enumerate().filter(|(_, l)| l.contains("=K")).map(|(i, _)| i).collect();
    assert!(keys[0] == 0 && keys.windows(2).all(|k| k[1] - k[0] <= 30) && keys.last() >= Some(&60), "{keys:?}");
    // Asking for a graphics card where there is none must still give a film, and say so.
    let s = ExportSettings { hardware: true, ..settings(Some(VideoCodec::H264), None) };
    let mut e = Encoder::create(&f.file("hw.mp4"), &s, 320, 180, FILM, 48_000).unwrap();
    assert!(e.encoder_name() != "libx264" || e.notes().iter().any(|n| n.contains("software")), "{:?}", e.notes());
    e.video(&bars_frame(1, 320, 180)).unwrap();
    e.finish().unwrap();
    // A dropped encoder leaves nothing behind.
    let mut e = Encoder::create(&f.file("gone.mp4"), &s, 320, 180, FILM, 48_000).unwrap();
    e.video(&bars_frame(1, 320, 180)).unwrap();
    drop(e);
    assert!(!f.file("gone.mp4").exists() && !f.file("gone.mp4.part").exists());
}

#[test]
fn gif_loops() {
    let f = Folder::new("gif");
    let s = settings(Some(VideoCodec::Gif), Some(AudioCodec::Aac));
    let notes = write(&f.file("a.gif"), &s, 320, 180, 66, FILM);
    assert!(notes.len() == 1 && notes[0].contains("no sound"), "{notes:?}");
    let mut r = VideoReader::open(&f.file("a.gif"), ReadOptions::default()).unwrap();
    assert!((r.info().duration - 66.0 * 1001.0 / 30000.0).abs() < 0.011 && (r.info().rate.fps() - 30.0).abs() < 0.15, "{:?}", r.info());
    assert_eq!(probe(&f.file("a.gif")).unwrap().1.rate, r.info().rate);
    for n in [0, 5, 33, 65, 12] {
        assert_eq!(number(&*r.frame(FILM.seconds(n) + 0.012, None, SDR).unwrap()), n as usize);
    }
    // Moving see-through graphics leave no trail.
    let s = ExportSettings { keep_alpha: true, ..settings(Some(VideoCodec::Gif), None) };
    let mut e = Encoder::create(&f.file("t.gif"), &s, 100, 40, Rate::new(10, 1), 48_000).unwrap();
    for n in 0..8 {
        e.video(&Frame::from_fn(100, 40, |x, _| if x / 10 == n { [1.0, 0.5, 0.0, 1.0] } else { [0.0; 4] })).unwrap();
    }
    e.finish().unwrap();
    let mut r = VideoReader::open(&f.file("t.gif"), ReadOptions::default()).unwrap();
    for n in 0..8 {
        let p = r.frame(n as f64 / 10.0 + 0.01, None, SDR).unwrap();
        for x in 0..10 {
            assert_eq!(p.at(x * 10 + 5, 20)[3] > 0.5, x == n, "picture {n} at {x}");
        }
    }
}

#[test]
fn numbered_pictures() {
    let f = Folder::new("png");
    let notes = write(&f.file("s_%05d.png"), &settings(Some(VideoCodec::Png), Some(AudioCodec::Aac)), 320, 180, 12, Rate::new(24, 1));
    assert_eq!(notes.len(), 1);
    assert!(f.file("s_00001.png").exists() && f.file("s_00012.png").exists() && !f.file("s_00013.png").exists());
    let mut r = VideoReader::open(&f.file("s_%05d.png"), ReadOptions::default()).unwrap();
    // A folder of pictures has no rate of its own, so it is read at 25.
    assert_eq!(number(&*r.frame(7.5 / 25.0, None, SDR).unwrap()), 7);
}

#[test]
fn stills() {
    let f = Folder::new("stills");
    let p = Frame::from_fn(301, 77, |x, y| [x as f32 / 300.0, y as f32 / 76.0, 0.4, 1.0]);
    let see = Frame::from_fn(64, 64, |x, _| if x < 32 { [0.2, 0.1, 0.4, 0.5] } else { [0.0; 4] });
    for (name, by) in [("a.png", 0.0021), ("a.jpg", 0.03), ("a.jpeg", 0.03), ("a.tif", 0.0001), ("a.webp", 0.0021)] {
        write_image(&f.file(name), &p).unwrap();
        let q = read_image(&f.file(name), None, SDR).unwrap();
        assert_eq!(q.size(), (301, 77));
        for (x, y) in [(0, 0), (150, 40), (300, 76), (299, 3)] {
            assert!(close(p.at(x, y), q.at(x, y), by), "{name} {x} {y}: {:?} {:?}", p.at(x, y), q.at(x, y));
        }
        if !name.contains("jp") {
            write_image(&f.file(name), &see).unwrap();
            let q = read_image(&f.file(name), None, SDR).unwrap();
            assert!(close(q.at(5, 5), see.at(5, 5), 0.005) && q.at(60, 5)[3] == 0.0, "{name} {:?}", q.at(5, 5));
        }
    }
    let (small, large) = (encode_image(&p, "jpeg", 20).unwrap(), encode_image(&p, "jpg", 98).unwrap());
    assert!(small.starts_with(&[0xff, 0xd8]) && small.len() < large.len());
    assert!(encode_image(&p, "png", 1).unwrap().starts_with(b"\x89PNG"));
    assert!(encode_image(&p, "xyz", 1).is_err() && write_image(&f.file("nothing"), &p).is_err() && write_image(&f.file("missing/x.png"), &p).is_err());
}

#[test]
fn proxies() {
    let f = Folder::new("proxy");
    let (w, h) = (1280, 720);
    let data: Vec<u8> = (0..50).flat_map(|n| bars(n, w, h)).collect();
    let mut sound = clicks(&[48_000], 96_000);
    std::fs::write(f.file("s.raw"), &sound).unwrap();
    sound.clear();
    ffmpeg_fed(
        &f,
        "-f rawvideo -pix_fmt rgb24 -s 1280x720 -r 25 -i - -f s16le -ar 48000 -ac 2 -i s.raw -pix_fmt yuv420p -c:v libx264 -preset ultrafast -c:a aac -b:a 256k in.mp4",
        &data,
    );
    let seen = std::cell::RefCell::new(vec![]);
    make_proxy(&f.file("in.mp4"), &f.file("p.mp4"), 180, &|p| {
        seen.borrow_mut().push(p);
        true
    })
    .unwrap();
    assert!(seen.borrow().is_sorted() && seen.borrow().last() == Some(&1.0));
    check_film(&f, "p.mp4", 50, 320, 180);
    check_click(&f, "p.mp4", 1);
    let p = ffprobe(&f, "-select_streams v -show_entries packet=flags", "p.mp4");
    assert!(p.lines().filter(|l| l.contains("=K")).count() >= 4, "{p}");
    // Uneven times and a turned phone film stay as they are.
    ffmpeg(&f, "-i in.mp4 -vf select=not(eq(mod(n\\,7)\\,2))*not(eq(mod(n\\,7)\\,3)) -fps_mode passthrough -an v.mp4");
    ffmpeg(&f, "-display_rotation 90 -i v.mp4 -c copy t.mp4");
    make_proxy(&f.file("t.mp4"), &f.file("tp.mp4"), 180, &|_| true).unwrap();
    let mut a = VideoReader::open(&f.file("t.mp4"), ReadOptions::default()).unwrap();
    let mut b = VideoReader::open(&f.file("tp.mp4"), ReadOptions::default()).unwrap();
    assert_eq!((b.info().width, b.info().height), (180, 320));
    for n in 0..50 {
        let t = (n as f64 + 0.5) / 25.0;
        let (x, y) = (a.frame(t, Some((180, 320)), SDR).unwrap(), b.frame(t, None, SDR).unwrap());
        for i in 0..10 {
            let v = i * 32 + 16;
            assert!((x.at(90, v)[0] - y.at(90, v)[0]).abs() < 0.06, "{t} {i}");
        }
        assert!((a.timing(t).unwrap().0 - b.timing(t).unwrap().0).abs() < 1e-3);
    }
    // Transparency survives, and stopping leaves nothing behind.
    ffmpeg(&f, "-f lavfi -i color=red@0.5:s=640x360:r=25:d=0.4,format=yuva444p10le -c:v prores_ks -profile:v 4444 c.mov");
    make_proxy(&f.file("c.mov"), &f.file("cp.mp4"), 90, &|_| true).unwrap();
    let c = VideoReader::open(&f.file("cp.mp4"), ReadOptions::default()).unwrap().frame(0.2, None, SDR).unwrap();
    assert!(c.size() == (160, 90) && (c.at(80, 45)[3] - 0.5).abs() < 0.01, "{:?}", c.at(80, 45));
    assert!(matches!(make_proxy(&f.file("in.mp4"), &f.file("no.mp4"), 180, &|p| p < 0.3), Err(MediaError::Cancelled)));
    assert!(!f.file("no.mp4").exists() && !f.file("no.mp4.part").exists());
    assert!(make_proxy(&f.file("in.mp4"), &f.file("in.mp4"), 180, &|_| true).is_err());
}

#[test]
fn presets_can_all_be_written() {
    let f = Folder::new("presets");
    let all = export_presets();
    assert!(all.len() >= 16);
    let mut ids: Vec<_> = all.iter().map(|p| p.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), all.len());
    for id in ["web-1080", "web-4k", "vertical-1080", "square-1080", "prores-hq", "hdr10", "webm", "gif", "audio-wav"] {
        assert!(ids.contains(&id), "{id}");
    }
    for p in all {
        let name = if p.extension == "png" { format!("{}_%05d.png", p.id) } else { format!("{}.{}", p.id, p.extension) };
        let s = ExportSettings { speed: "ultrafast".into(), ..p.settings.clone() };
        let mut e = Encoder::create(&f.file(&name), &s, 320, 180, Rate::new(25, 1), 48_000).unwrap_or_else(|e| panic!("{}: {e}", p.id));
        for n in 0..4 {
            if s.video.is_some() {
                e.video(&bars_frame(n, 320, 180)).unwrap();
            }
            e.audio(&vec![0.1; 1920 * 2]).unwrap();
        }
        assert!(e.notes().is_empty(), "{}: {:?}", p.id, e.notes());
        e.finish().unwrap();
        let file = name.replace("%05d", "00001");
        ffmpeg(&f, &format!("-i {file} -f null -"));
    }
}

#[test]
fn a_light_copy_of_any_size_has_the_colours_of_the_film() {
    let f = Folder::new("sizes");
    for (n, (w, h)) in [(720, 306), (800, 332), (960, 540), (640, 360), (1280, 722)].into_iter().enumerate() {
        let (film, copy) = (f.file(&format!("a{n}.mp4")), f.file(&format!("b{n}.mp4")));
        ffmpeg(&f, &format!("-f lavfi -i color=0x3060c0:s={w}x{h}:r=25:d=0.12 -pix_fmt yuv420p -c:v libx264 -qp 4 a{n}.mp4"));
        make_proxy(&film, &copy, 540, &|_| true).unwrap();
        let x = VideoReader::open(&film, ReadOptions::default()).unwrap().frame(0.05, None, SDR).unwrap().at(10, 10);
        let y = VideoReader::open(&copy, ReadOptions::default()).unwrap().frame(0.05, None, SDR).unwrap();
        for row in 0..y.size().1 {
            let at = y.at(y.size().0 / 2, row);
            assert!(close(x, at, 0.02), "{w}x{h}, row {row}: {x:?} {at:?}");
        }
    }
}

/// Each channel cut by itself turns a hot orange yellow. Limited, it stays orange, and the codes stay in range.
#[test]
fn limited_levels_keep_the_hue_and_the_range() {
    let f = Folder::new("limit");
    let hot = [[1.8, 0.7, 0.1], [0.2, 0.4, 1.6], [1.5, 1.4, 1.3], [0.4, -0.3, 0.5]];
    let picture = Frame::from_fn(320, 180, |x, _| {
        let c: [f32; 3] = hot[x / 80];
        [c[0], c[1], c[2], 1.0]
    });
    for (name, video, bits) in [("h264.mp4", VideoCodec::H264, 8), ("h264-10.mp4", VideoCodec::H264, 10), ("hq.mov", VideoCodec::ProRes, 10)] {
        let mut seen = vec![];
        for limit in [false, true] {
            let name = format!("{limit}-{name}");
            let s = ExportSettings { bit_depth: bits, quality: 6, limit_levels: limit, ..settings(Some(video), None) };
            let mut e = Encoder::create(&f.file(&name), &s, 320, 180, Rate { num: 25, den: 1 }, 48_000).unwrap();
            (0..10).for_each(|_| e.video(&picture).unwrap());
            e.finish().unwrap();
            let mut r = VideoReader::open(&f.file(&name), ReadOptions::default()).unwrap();
            let p = r.frame(0.2, None, SDR).unwrap();
            seen.push([40, 120, 200, 280].map(|x| p.at(x, 90)));
            let raw = std::process::Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(f.file(&name)).args(["-f", "rawvideo", "-pix_fmt", "yuv444p16le", "-"]).output().expect("this test needs the ffmpeg program").stdout;
            let codes: Vec<f64> = raw.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]]) as f64 / 256.0).collect();
            let frame = 320 * 180;
            for (n, plane) in codes.chunks_exact(frame).enumerate().take(3) {
                let (lo, hi) = plane.iter().fold((f64::MAX, f64::MIN), |a, v| (a.0.min(*v), a.1.max(*v)));
                println!("{name} plane {n}: {lo:.1} to {hi:.1}");
                if limit {
                    let most = if n == 0 { 235.0 } else { 240.0 };
                    assert!(lo > 16.0 - 4.0 && hi < most + 4.0, "{name} plane {n}: {lo} to {hi}");
                }
            }
        }
        let share = |c: [f32; 4]| {
            let l = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
            (c[1] - l) / (c[0] - l)
        };
        let orange = share([1.8, 0.7, 0.1, 1.0]);
        assert!((share(seen[1][0]) - orange).abs() < 0.03, "{name}: {seen:?}");
        assert!((share(seen[0][0]) - orange).abs() > 0.05, "without it the hue moves: {seen:?}");
    }
}
