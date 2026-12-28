mod common;

use common::*;
use vv_core::{ColorMode, MediaKind};
use vv_media::*;

const SDR: ColorMode = ColorMode::Rec709;

fn open(f: &Folder, name: &str) -> VideoReader {
    VideoReader::open(&f.file(name), ReadOptions::default()).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn rgb(c: [f32; 4]) -> [i32; 4] {
    c.map(|v| (v * 255.0).round() as i32)
}

#[test]
fn every_picture_is_found_in_any_order() {
    let f = Folder::new("order");
    let long = "-pix_fmt yuv420p -c:v libx264 -preset veryfast -bf 3 -g 48";
    for (name, rate, args) in [
        ("a.mp4", "24000/1001", long.to_string()),
        ("ms.mkv", "24000/1001", long.to_string()),
        ("open.mp4", "30000/1001", format!("{long} -x264-params open-gop=1:b-pyramid=normal:ref=4")),
        ("stream.ts", "25", long.to_string()),
        ("sixty.mov", "60", format!("{long} -movflags +frag_keyframe")),
        ("b.webm", "30", "-c:v libvpx-vp9 -deadline realtime -cpu-used 8 -g 40 -b:v 300k".into()),
        ("c.mov", "24", "-c:v prores_ks -profile:v 0".into()),
        ("d.avi", "25", "-c:v mpeg4 -bf 2 -g 30 -q:v 3".into()),
        ("h.avi", "24", format!("{long} -x264-params open-gop=0")),
        ("e.mxf", "25", "-c:v mpeg2video -bf 2 -g 15 -b:v 8M".into()),
        ("f.gif", "20", String::new()),
        ("g.mkv", "24", "-c:v libx264 -preset ultrafast -g 500 -output_ts_offset 7.5".into()),
    ] {
        let count = 130;
        numbered(&f, count, rate, &format!("{args} {name}"));
        let mut r = open(&f, name);
        let i = r.info().clone();
        assert_eq!((i.width, i.height), (160, 96), "{name}");
        assert_eq!(i.rate.frames(i.duration), count as i64, "{name} {i:?}");
        let check = |r: &mut VideoReader, n: usize, at: f64, how: &str| {
            let got = number(&*r.frame(at, None, SDR).unwrap());
            assert!(got == n, "{name}: {how} at {at} gave {got}, not {n}");
        };
        for n in 0..count {
            check(&mut r, n, i.rate.seconds(n as i64), "forward");
        }
        check(&mut r, count - 1, 1000.0, "past the end");
        for n in (0..count).rev() {
            check(&mut r, n, i.rate.seconds(n as i64), "back");
        }
        let mut seed = 11usize;
        for _ in 0..40 {
            seed = seed.wrapping_mul(1103515245).wrapping_add(12345) & 0x7fff_ffff;
            let n = (seed >> 8) % count;
            check(&mut r, n, (n as f64 + 0.5) / i.rate.fps(), "jump");
        }
        check(&mut r, 0, -3.0, "before the start");
        // A new reader that jumps first.
        check(&mut open(&f, name), 97, i.rate.seconds(97), "first jump");
        let k = number(&*r.keyframe(i.rate.seconds(100), Some((80, 48)), SDR).unwrap());
        assert!(k <= 100, "{name}: keyframe {k}");
    }
}

#[test]
fn uneven_times() {
    let f = Folder::new("vfr");
    // Keeps pictures 0 3 4 9 10 11 12 13, 20 23 24 29 ... at their own times.
    let kept = |n: usize| matches!(n % 20, 0 | 3 | 4 | 9..=13);
    for (name, args) in
        [("v.mp4", "-c:v libx264 -preset veryfast -bf 3 -g 30 -video_track_timescale 30000"), ("v.mkv", "-c:v libx264 -preset veryfast -bf 3 -g 30")]
    {
        let pick = "eq(mod(n\\,20)\\,0)+eq(mod(n\\,20)\\,3)+eq(mod(n\\,20)\\,4)+between(mod(n\\,20)\\,9\\,13)";
        numbered(&f, 200, "30", &format!("-vf select={pick} -fps_mode passthrough -pix_fmt yuv420p {args} {name}"));
        let mut r = open(&f, name);
        let want = |n: usize| (0..=n).rev().find(|n| kept(*n)).unwrap();
        for n in (0..190).chain((0..190).rev()).chain((0..60).map(|i| i * 67 % 190)) {
            let got = number(&*r.frame((n as f64 + 0.3) / 30.0, None, SDR).unwrap());
            assert_eq!(got, want(n), "{name} at {n}");
        }
        let (start, long) = r.timing(14.5 / 30.0).unwrap();
        assert!((start - 13.0 / 30.0).abs() < 0.001 && (long - 7.0 / 30.0).abs() < 0.0011, "{start} {long}");
    }
}

/// Compares with what FFmpeg makes of the same file. It spreads colour at edges differently, so only the whole is compared.
fn same_as_ffmpeg(f: &Folder, name: &str, by: f32) {
    let (_, i) = probe(&f.file(name)).unwrap();
    ffmpeg(f, &format!("-i {name} -frames:v 1 -vf scale=in_range=auto:out_range=pc,format=rgb24 -f rawvideo ref.raw"));
    let raw = std::fs::read(f.file("ref.raw")).unwrap();
    let mut r = open(f, name);
    let p = r.frame(0.0, None, SDR).unwrap();
    assert_eq!((p.width() as u32, p.height() as u32), (i.width, i.height));
    assert_eq!(raw.len(), p.width() * p.height() * 3, "{name}: size");
    let (mut sum, mut n) = (0.0f64, 0);
    for y in 0..p.height() {
        for x in 0..p.width() {
            let q = p.at(x, y);
            for c in 0..3 {
                sum += (q[c] * 255.0 - raw[(y * p.width() + x) * 3 + c] as f32).abs() as f64;
                n += 1;
            }
        }
    }
    let mean = (sum / n as f64) as f32;
    assert!(mean < by, "{name}: differs from ffmpeg by {mean}");
}

#[test]
fn turned_and_mirrored() {
    let f = Folder::new("turn");
    ffmpeg(
        &f,
        "-f lavfi -i testsrc=s=160x96:r=25:d=0.4 -pix_fmt yuv420p -c:v libx264 -preset veryfast -qp 4 -colorspace bt709 -color_trc bt709 -color_primaries bt709 flat.mp4",
    );
    for turn in [90, 180, 270] {
        let name = format!("t{turn}.mp4");
        ffmpeg(&f, &format!("-display_rotation {turn} -i flat.mp4 -c copy {name}"));
        let (_, i) = probe(&f.file(&name)).unwrap();
        assert_eq!((i.width, i.height), if turn == 180 { (160, 96) } else { (96, 160) }, "{name}");
        assert_ne!(i.rotation, 0);
        same_as_ffmpeg(&f, &name, 6.0);
        let small = open(&f, &name).frame(0.0, Some((40, 40)), SDR).unwrap();
        assert_eq!(small.size(), if turn == 180 { (40, 24) } else { (24, 40) });
    }
    ffmpeg(&f, "-display_hflip -i flat.mp4 -c copy m.mp4");
    same_as_ffmpeg(&f, "m.mp4", 6.0);
}

const PATCHES: [[u8; 3]; 8] = [[255, 255, 255], [0, 0, 0], [128, 128, 128], [220, 40, 40], [40, 200, 60], [30, 50, 210], [240, 200, 60], [190, 140, 120]];

fn patches(alpha: bool) -> Vec<u8> {
    let mut v = vec![];
    for _ in 0..64 {
        for x in 0..256 {
            v.extend(PATCHES[x / 32]);
            if alpha {
                v.push(if x / 32 % 2 == 0 { 255 } else { 102 });
            }
        }
    }
    v
}

fn check_patches(f: &Folder, name: &str, max: Option<(usize, usize)>, by: i32, alpha: bool) {
    let p = open(f, name).frame(0.0, max, SDR).unwrap_or_else(|e| panic!("{name}: {e}"));
    for (i, c) in PATCHES.iter().enumerate() {
        let got = p.at((i * 32 + 16) * p.width() / 256, p.height() / 2);
        let a = if alpha && i % 2 == 1 { 0.4 } else { 1.0 };
        let want = [c[0] as f32 / 255.0 * a, c[1] as f32 / 255.0 * a, c[2] as f32 / 255.0 * a, a];
        let (got, want) = (rgb(got), rgb(want));
        assert!(got.iter().zip(&want).all(|(a, b)| (a - b).abs() <= by), "{name} {max:?} patch {i}: {got:?} instead of {want:?}");
    }
}

#[test]
fn colours_are_exact() {
    let f = Folder::new("colour");
    let feed = "-f rawvideo -pix_fmt rgb24 -s 256x64 -r 25 -i -";
    for (matrix, tag) in [("bt601", "smpte170m"), ("bt709", "bt709"), ("bt2020", "bt2020nc")] {
        for (range, format) in [
            ("tv", "yuv420p"),
            ("pc", "yuv420p"),
            ("tv", "yuv422p10le"),
            ("pc", "yuv444p10le"),
            ("tv", "yuv444p12le"),
            ("tv", "yuv420p16le"),
            ("pc", "yuv444p"),
            ("tv", "yuv411p"),
            ("tv", "yuv440p"),
        ] {
            let name = format!("{matrix}-{range}-{format}.mkv");
            ffmpeg_fed(
                &f,
                &format!(
                    "{feed} -vf scale=out_color_matrix={matrix}:out_range={range}:flags=accurate_rnd+full_chroma_int+bitexact,format={format} -c:v ffv1 -colorspace {tag} -color_primaries bt709 -color_trc bt709 -color_range {range} {name}"
                ),
                &patches(false),
            );
            for max in [None, Some((128, 32)), Some((90, 90))] {
                check_patches(&f, &name, max, 2, false);
            }
        }
    }
    for (name, args) in [
        ("n.nut", "-vf scale=out_color_matrix=bt601:out_range=tv,format=nv12 -c:v rawvideo"),
        ("gbr.mkv", "-pix_fmt gbrp10le -c:v ffv1"),
        ("p.png", ""),
        ("p48.png", "-pix_fmt rgb48be"),
        ("t.tiff", ""),
        ("b.bmp", ""),
        ("pal.gif", "-vf split[a][b];[a]palettegen=reserve_transparent=0[p];[b][p]paletteuse"),
        ("j.jpg", "-q:v 1 -pix_fmt yuvj444p"),
        ("j2.jpg", "-q:v 1 -pix_fmt yuvj420p"),
        ("w.webp", "-lossless 1"),
        (
            "a.avif",
            "-c:v libaom-av1 -still-picture 1 -crf 2 -cpu-used 8 -vf scale=out_color_matrix=bt709,format=yuv444p -colorspace bt709 -color_primaries bt709 -color_trc bt709",
        ),
    ] {
        ffmpeg_fed(&f, &format!("{feed} {args} {name}"), &patches(false));
        for max in [None, Some((128, 32))] {
            check_patches(&f, name, max, if name.ends_with("jpg") { 3 } else { 2 }, false);
        }
    }
}

#[test]
fn transparency() {
    let f = Folder::new("alpha");
    let feed = "-f rawvideo -pix_fmt rgba -s 256x64 -r 25 -i -";
    for (name, args, by) in [
        ("a.png", "", 1),
        ("a16.png", "-pix_fmt rgba64be", 1),
        ("a.webp", "-lossless 1", 1),
        ("q.mov", "-c:v qtrle", 1),
        (
            "p.mov",
            "-c:v prores_ks -profile:v 4444 -pix_fmt yuva444p10le -vf scale=out_color_matrix=bt709 -colorspace bt709 -color_primaries bt709 -color_trc bt709",
            3,
        ),
        ("g.mkv", "-c:v ffv1 -pix_fmt gbrap10le", 1),
        (
            "v.webm",
            "-c:v libvpx-vp9 -pix_fmt yuva420p -crf 4 -b:v 0 -auto-alt-ref 0 -vf scale=out_color_matrix=bt709 -colorspace bt709 -color_primaries bt709 -color_trc bt709",
            4,
        ),
        ("v8.webm", "-c:v libvpx -pix_fmt yuva420p -crf 4 -b:v 9M -auto-alt-ref 0 -vf scale=out_color_matrix=bt601", 5),
    ] {
        ffmpeg_fed(&f, &format!("{feed} {args} {name}"), &patches(true));
        assert!(probe(&f.file(name)).unwrap().1.has_alpha, "{name}");
        for max in [None, Some((128, 32))] {
            check_patches(&f, name, max, by, true);
        }
    }
    // GIF pixels are either there or not.
    let half: Vec<u8> = (0..64 * 64).flat_map(|i| if i % 64 < 32 { [255, 0, 0, 255] } else { [0, 0, 0, 0] }).collect();
    ffmpeg_fed(&f, "-f rawvideo -pix_fmt rgba -s 64x64 -r 10 -i - -vf split[a][b];[a]palettegen[p];[b][p]paletteuse h.gif", &half);
    let p = open(&f, "h.gif").frame(0.0, None, SDR).unwrap();
    let (there, gone) = (rgb(p.at(8, 8)), rgb(p.at(50, 8)));
    assert!(there[0] > 250 && there[3] == 255 && gone == [0; 4], "{there:?} {gone:?}");
}

#[test]
fn high_dynamic_range() {
    let f = Folder::new("hdr");
    // Grey levels as 10-bit codes: black, 203 nits and 1000 nits in PQ, then 75 % HLG, which is reference white too.
    let tag = |trc| format!("-colorspace bt2020nc -color_primaries bt2020 -color_trc {trc} -color_range tv");
    let level = |v: f64| (64.0 + 876.0 * v).round() as i32;
    for (name, trc, code, want) in [("w.mkv", "smpte2084", 0.5807, 1.0), ("k.mkv", "smpte2084", 0.7518, 1.0f32), ("h.mkv", "arib-std-b67", 0.75, 1.0)] {
        ffmpeg(
            &f,
            &format!("-f lavfi -i color=black:s=64x64:r=25:d=0.1,format=yuv420p10le,geq=lum={}:cb=512:cr=512 -c:v ffv1 {} {name}", level(code), tag(trc)),
        );
        let mode = if trc == "smpte2084" { ColorMode::Hdr10 } else { ColorMode::Hlg };
        let v = open(&f, name).frame(0.0, None, mode).unwrap().at(9, 9);
        if name == "k.mkv" {
            // Working values use gamma 2.4 above white as well.
            let want = (1000.0f32 / 203.0).powf(1.0 / 2.4);
            assert!((v[1] - want).abs() < 0.02, "{name} {v:?} {want}");
        } else {
            assert!((v[0] - want).abs() < 0.01 && (v[2] - want).abs() < 0.01, "{name} {v:?}");
        }
        let s = open(&f, name).frame(0.0, None, SDR).unwrap().at(9, 9);
        assert!(s[0] > 0.7 && s[0] <= 1.0 && (s[0] - s[2]).abs() < 0.01, "{name} in SDR {s:?}");
    }
    let bright = open(&f, "k.mkv").frame(0.0, None, SDR).unwrap().at(9, 9)[0];
    let white = open(&f, "w.mkv").frame(0.0, None, SDR).unwrap().at(9, 9)[0];
    assert!(bright > white, "{bright} {white}");
    // Ordinary film inside HDR keeps its white, and grey stays grey.
    ffmpeg_fed(&f, "-f rawvideo -pix_fmt rgb24 -s 256x64 -r 25 -i - p.png", &patches(false));
    let p = open(&f, "p.png").frame(0.0, None, ColorMode::Hdr10).unwrap();
    assert!(close(p.at(16, 9), [1.0; 4], 0.01) && close(p.at(80, 9), [0.502, 0.502, 0.502, 1.0], 0.01), "{:?}", p.at(80, 9));
    let (red, was) = (p.at(112, 9), PATCHES[3].map(|v| v as f32 / 255.0));
    assert!(red[0] < was[0] && red[1] > was[1], "red moves inwards in Rec.2020: {red:?}");
}

#[test]
fn sound_positions() {
    let f = Folder::new("clicks");
    let at = [2000usize, 30_000, 61_234, 100_001, 143_000];
    let len = 150_000;
    let mut wrong = vec![];
    for rate in [48_000u32, 44_100] {
        let feed = format!("-f s16le -ar {rate} -ac 2 -i -");
        for (name, args) in [
            ("a.wav", ""),
            ("a.flac", ""),
            ("a.mp4", "-c:a aac -b:a 256k"),
            ("a.m4a", "-c:a aac -b:a 256k"),
            ("a.mkv", "-c:a aac -b:a 256k"),
            ("a.mp3", "-b:a 320k"),
            ("a.ogg", "-c:a libvorbis -q:a 8"),
            ("p.mov", "-c:a pcm_s24le"),
            ("a.opus", "-c:a libopus -b:a 256k"),
            ("o.webm", "-c:a libopus -b:a 256k"),
            ("a.aac", "-c:a aac -b:a 256k"),
        ] {
            if rate != 48_000 && args.contains("opus") {
                continue;
            }
            ffmpeg_fed(&f, &format!("{feed} {args} {name}"), &clicks(&at, len));
            // Raw AAC has no place to say how long the encoder's lead-in is.
            let late = if name == "a.aac" { 1024 } else { 0 };
            for out in [rate, 48_000, 96_000] {
                let scale = out as f64 / rate as f64;
                let mut r = AudioReader::open(&f.file(name), out).unwrap();
                let total = ((len as f64 * scale).round() as i64, r.len());
                // MP4 rounds its lengths to milliseconds. The others here do not store where the last block ends.
                let slack = if ["a.aac", "a.mkv", "o.webm"].contains(&name) { 3000.0 } else { rate as f64 / 1000.0 + 1.5 } * scale;
                if (total.0 - total.1).abs() as f64 > slack {
                    wrong.push(format!("{name} {rate} to {out}: length {total:?}"));
                }
                let mut all = vec![9.0f32; (total.0 as usize + 5000) * 2];
                r.read(0, &mut all).unwrap();
                for a in at {
                    let want = ((a + late) as f64 * scale).round() as i64;
                    let got = loudest(&all, (want - 900).max(0) as usize, want as usize + 900) as i64;
                    if (got - want).abs() > scale.ceil() as i64 || all[got as usize * 2] < 0.3 {
                        wrong.push(format!("{name} {rate} to {out}: click at {got}, not {want}, level {}", all[got as usize * 2]));
                    }
                }
                if let Some(i) = all[(total.0.max(total.1) as usize + 100) * 2..].iter().position(|v| *v != 0.0) {
                    wrong.push(format!("{name} {rate} to {out}: sound {i} after the end"));
                }
                // Any place read on its own gives the same samples.
                for from in [140_000i64, 61_000, -700, 99_990, 5, total.1 - 300] {
                    let mut part = vec![9.0f32; 3000 * 2];
                    r.read(from, &mut part).unwrap();
                    let want = |i: usize| all.get(usize::try_from((from + i as i64) * 2).unwrap_or(usize::MAX)).copied().unwrap_or(0.0);
                    if let Some(i) = (0..3000).find(|i| (part[i * 2] - want(*i)).abs() > 2e-3) {
                        wrong.push(format!("{name} {rate} to {out}: read at {from}, sample {i}: {} not {}", part[i * 2], want(i)));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn sound_channels() {
    let f = Folder::new("channels");
    ffmpeg(&f, "-f lavfi -i sine=f=440:r=48000:d=0.5 -ac 1 mono.wav");
    let mut r = AudioReader::open(&f.file("mono.wav"), 48_000).unwrap();
    let mut s = vec![0.0; 4800];
    r.read(4000, &mut s).unwrap();
    assert!(s.as_chunks::<2>().0.iter().all(|p| p[0] == p[1]));
    let peak = s.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!((peak - 0.125).abs() < 0.01, "mono keeps its level: {peak}");
    ffmpeg(&f, "-f lavfi -i aevalsrc='0|0|sin(2000*t)*0.5|0|0|0:c=5.1:s=48000:d=0.5' -c:a pcm_f32le five.wav");
    let mut r = AudioReader::open(&f.file("five.wav"), 48_000).unwrap();
    r.read(4000, &mut s).unwrap();
    let peak = s.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(s.as_chunks::<2>().0.iter().all(|p| (p[0] - p[1]).abs() < 1e-5) && peak > 0.1 && peak < 0.5, "centre goes to both sides: {peak}");
}

/// Float files can hold numbers that no filter gets over.
#[test]
fn broken_samples_are_silent() {
    let f = Folder::new("broken");
    let mut v = vec![0.25f32; 96_000];
    (v[1000], v[2001], v[3000], v[4000]) = (f32::NAN, f32::INFINITY, -1e30, 1.75);
    let bytes: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
    ffmpeg_fed(&f, "-f f32le -ar 48000 -ac 2 -i - -c:a pcm_f32le broken.wav", &bytes);
    let mut s = vec![0.0; 96_000];
    AudioReader::open(&f.file("broken.wav"), 48_000).unwrap().read(0, &mut s).unwrap();
    (v[1000], v[2001], v[3000]) = (0.0, 0.0, -1000.0);
    assert!(s == v, "all other samples stay, also those over full scale");
}

#[test]
fn details() {
    let f = Folder::new("probe");
    ffmpeg(
        &f,
        "-f lavfi -i testsrc2=s=320x180:r=24000/1001:d=2 -f lavfi -i sine=r=44100:d=2 -pix_fmt yuv420p10le -c:v libx264 -preset ultrafast -colorspace bt2020nc -color_primaries bt2020 -color_trc smpte2084 -c:a aac -ac 2 x.mp4",
    );
    let (kind, i) = probe(&f.file("x.mp4")).unwrap();
    assert_eq!(kind, MediaKind::Video);
    assert_eq!((i.width, i.height, i.rate.num, i.rate.den, i.rotation), (320, 180, 24000, 1001, 0));
    assert_eq!((i.video_codec.as_str(), i.audio_codec.as_str(), i.pixel_format.as_str()), ("h264", "aac", "yuv420p10le"));
    assert_eq!((i.color_transfer.as_str(), i.color_primaries.as_str(), i.color_space.as_str()), ("smpte2084", "bt2020", "bt2020nc"));
    assert!(
        (i.duration - 2.0).abs() < 0.06 && i.has_audio && i.sample_rate == 44100 && i.channels == 2 && i.bit_rate > 1000 && !i.full_range && !i.has_alpha,
        "{i:?}"
    );
    assert_eq!(i.size_bytes, std::fs::metadata(f.file("x.mp4")).unwrap().len());

    ffmpeg(&f, "-f lavfi -i color=red:s=64x64:d=0.1 -frames:v 1 c.jpg");
    ffmpeg(&f, "-f lavfi -i sine=r=48000:d=1.5 -i c.jpg -map 0 -map 1 -c:v copy -disposition:v attached_pic cover.mp3");
    let (kind, i) = probe(&f.file("cover.mp3")).unwrap();
    assert_eq!(kind, MediaKind::Audio, "{i:?}");
    assert!(!i.has_video && (i.duration - 1.5).abs() < 0.03, "{i:?}");
    ffmpeg(&f, "-f lavfi -i testsrc=s=300x200:d=0.1 -frames:v 1 s.jpg");
    let (kind, i) = probe(&f.file("s.jpg")).unwrap();
    assert_eq!((kind, i.width, i.height), (MediaKind::Image, 300, 200));
    assert!(!i.has_audio && open(&f, "s.jpg").frame(55.0, Some((150, 150)), SDR).unwrap().size() == (150, 100));
    // Pixels that are not square are stretched to the right shape.
    ffmpeg(&f, "-f lavfi -i testsrc=s=720x576:r=25:d=0.2 -vf setsar=64/45 -c:v mpeg2video sar.mpg");
    let i = probe(&f.file("sar.mpg")).unwrap().1;
    assert_eq!((i.width, i.height), (1024, 576), "{i:?}");
    assert_eq!(open(&f, "sar.mpg").frame(0.0, None, SDR).unwrap().size(), (1024, 576));
}

#[test]
fn peaks() {
    let f = Folder::new("peaks");
    ffmpeg_fed(&f, "-f s16le -ar 44100 -ac 2 -i - a.wav", &clicks(&[4410, 44_100 + 22_050], 44_100 * 2 + 100));
    let p = read_peaks(&f.file("a.wav"), 100, &|_| true).unwrap();
    assert_eq!((p.per_second, p.values.len()), (100, 201));
    let loud: Vec<usize> = p.values.iter().enumerate().filter(|(_, v)| v[1] > 0.5).map(|(i, _)| i).collect();
    assert_eq!(loud, [10, 150]);
    assert!(matches!(read_peaks(&f.file("a.wav"), 100, &|p| p < 0.4), Err(MediaError::Cancelled)));
}
