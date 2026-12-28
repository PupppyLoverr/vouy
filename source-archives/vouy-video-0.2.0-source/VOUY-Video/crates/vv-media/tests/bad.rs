mod common;

use common::*;
use std::path::Path;
use vv_core::{ColorMode, Rate};
use vv_media::*;

/// Every way in must give an error or a usable result, never a crash or a hang.
fn poke(path: &Path) -> usize {
    let mut errors = 0;
    errors += probe(path).is_err() as usize;
    match VideoReader::open(path, ReadOptions::default()) {
        Ok(mut r) => {
            for t in [0.0, 0.7, 0.3, 1e9, f64::NAN] {
                errors += r.frame(t, Some((64, 64)), ColorMode::Rec709).is_err() as usize;
            }
        }
        Err(e) => {
            assert!(e.to_string().ends_with('.') && !e.to_string().contains(" @ 0x"), "{e}");
            errors += 1;
        }
    }
    match AudioReader::open(path, 48_000) {
        Ok(mut r) => {
            for at in [0, 40_000, 9000, i64::MAX / 4, -5] {
                errors += r.read(at, &mut [0.0; 2048]).is_err() as usize;
            }
        }
        Err(_) => errors += 1,
    }
    errors += read_peaks(path, 50, &|_| true).is_err() as usize;
    errors
}

#[test]
fn files_that_are_not_media() {
    let f = Folder::new("bad");
    std::fs::write(f.file("empty.mp4"), b"").unwrap();
    std::fs::write(f.file("text.mov"), "This is a letter, not a film. ".repeat(100)).unwrap();
    std::fs::write(f.file("noise.mkv"), (0..50_000u32).map(|i| (i.wrapping_mul(2654435761) >> 24) as u8).collect::<Vec<_>>()).unwrap();
    std::fs::write(f.file("list.m3u8"), "#EXTM3U\n#EXTINF:1,\nhttp://127.0.0.1:9/x.ts\n").unwrap();
    std::fs::create_dir(f.file("folder.mp4")).unwrap();
    for name in ["empty.mp4", "text.mov", "noise.mkv", "missing.mp4", "folder.mp4", "list.m3u8", "missing_%05d.png"] {
        let p = f.file(name);
        assert!(probe(&p).is_err() && VideoReader::open(&p, ReadOptions::default()).is_err() && AudioReader::open(&p, 48_000).is_err(), "{name}");
        assert!(read_image(&p, None, ColorMode::Rec709).is_err() && read_peaks(&p, 10, &|_| true).is_err(), "{name}");
        assert!(make_proxy(&p, &f.file("out.mp4"), 100, &|_| true).is_err(), "{name}");
        assert!(!f.file("out.mp4").exists() && !f.file("out.mp4.part").exists());
        let e = probe(&p).unwrap_err().to_string();
        assert!(e.contains(name) && e.len() < 600, "{e}");
        println!("{e}");
    }
    let missing = probe(&f.file("missing.mp4")).unwrap_err().to_string();
    assert!(missing.to_lowercase().contains("no such file"), "{missing}");
}

#[test]
fn damaged_and_cut_files() {
    let f = Folder::new("damaged");
    let feed = "-f lavfi -i testsrc2=s=320x180:r=25:d=1.5 -f lavfi -i sine=d=1.5";
    for (name, args) in [
        ("a.mp4", "-c:v libx264 -preset ultrafast -pix_fmt yuv420p -movflags +faststart"),
        ("a.mkv", "-c:v libx264 -preset ultrafast -pix_fmt yuv420p"),
        ("a.webm", "-c:v libvpx-vp9 -deadline realtime -cpu-used 8"),
        ("a.mov", "-c:v prores_ks"),
        ("a.ts", "-c:v mpeg2video"),
        ("a.mp3", "-vn"),
        ("a.flac", "-vn"),
        ("a.wav", "-vn"),
        ("a.gif", "-an"),
        ("a.png", "-an -frames:v 1"),
        ("a.jpg", "-an -frames:v 1"),
        ("a.webp", "-an -frames:v 1"),
    ] {
        ffmpeg(&f, &format!("{feed} {args} {name}"));
        assert!(poke(&f.file(name)) <= 4, "{name} is whole");
        let whole = std::fs::read(f.file(name)).unwrap();
        let hurt = f.file(&format!("hurt-{name}"));
        for part in [0.02, 0.3, 0.8] {
            std::fs::write(&hurt, &whole[..(whole.len() as f64 * part) as usize]).unwrap();
            poke(&hurt);
        }
        let mut seed = 5u32;
        for every in [4000usize, 300] {
            let mut b = whole.clone();
            let mut i = 0;
            while i < b.len() {
                seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
                b[i] = (seed >> 16) as u8;
                i += 1 + (seed >> 8) as usize % every;
            }
            std::fs::write(&hurt, &b).unwrap();
            poke(&hurt);
        }
    }
    // A cut film still plays up to the cut.
    numbered(&f, 100, "25", "-c:v libx264 -preset ultrafast -pix_fmt yuv420p -g 20 whole.mkv");
    let whole = std::fs::read(f.file("whole.mkv")).unwrap();
    std::fs::write(f.file("cut.mkv"), &whole[..whole.len() * 7 / 10]).unwrap();
    let mut r = VideoReader::open(&f.file("cut.mkv"), ReadOptions::default()).unwrap();
    assert_eq!(number(&*r.frame(30.0 / 25.0, None, ColorMode::Rec709).unwrap()), 30);
    let last = number(&*r.frame(99.0 / 25.0, None, ColorMode::Rec709).unwrap());
    assert!((50..=99).contains(&last), "{last}");
}

#[test]
fn exports_that_cannot_work() {
    let f = Folder::new("refuse");
    let make = |name: &str, s: &ExportSettings| Encoder::create(&f.file(name), s, 320, 180, Rate::new(25, 1), 48_000).err().map(|e| e.to_string());
    let base = ExportSettings::default();
    let video = |v| ExportSettings { video: Some(v), ..base.clone() };
    for (name, s, word) in [
        ("a.webm", base.clone(), "VP9"),
        ("a.wav", base.clone(), "sound only"),
        ("a.xyz", base.clone(), ".xyz"),
        ("plain", base.clone(), "ending"),
        ("a.png", video(VideoCodec::Png), "%05d"),
        ("a.mp4", video(VideoCodec::ProRes), "ProRes"),
        ("no/such/a.mp4", base.clone(), "folder"),
        ("a.mov", ExportSettings { profile: "ultra".into(), ..video(VideoCodec::ProRes) }, "profile"),
        ("a.gif", ExportSettings { color: ColorMode::Hdr10, ..video(VideoCodec::Gif) }, "HDR"),
        ("a.mp4", ExportSettings { video: None, audio: None, ..base.clone() }, "nothing"),
        ("a.mp3", ExportSettings { video: None, audio: Some(AudioCodec::Aac), ..base.clone() }, "MP3"),
    ] {
        let e = make(name, &s).unwrap_or_else(|| panic!("{name} was accepted"));
        assert!(e.contains(word), "{name}: {e}");
    }
    assert!(Encoder::create(&f.file("z.mp4"), &base, 0, 180, Rate::new(25, 1), 48_000).is_err());
    assert!(Encoder::create(&f.file("z.mp4"), &base, 320, 180, Rate { num: 0, den: 1 }, 48_000).is_err());
    let mut e = Encoder::create(&f.file("z.mp4"), &base, 320, 180, Rate::new(25, 1), 48_000).unwrap();
    assert!(e.video(&vv_frame::Frame::new(64, 64)).is_err());
    drop(e);
    let e = Encoder::create(&f.file("z.mp4"), &base, 320, 180, Rate::new(25, 1), 48_000).unwrap();
    assert!(e.finish().is_err());
    assert_eq!(std::fs::read_dir(&f.0).unwrap().count(), 0, "nothing is left behind");
    let about = about();
    assert!(about.iter().any(|(k, v)| k == "FFmpeg" && v.contains('8')) && about.iter().any(|(_, v)| v == "libx264"), "{about:?}");
}
