//! Films made of finished parts: every kind of file, against the same film made in one go. The system FFmpeg is the judge.

mod common;

use common::{Folder, bars_frame, ffprobe, number};
use std::path::Path;
use std::process::Command;
use vv_core::{ColorMode, Rate};
use vv_frame::Frame;
use vv_media::{AudioCodec, Encoder, ExportSettings, Packet, PartEncoder, ReadOptions, VideoCodec, VideoReader};

const W: usize = 320;
const H: usize = 180;
const COUNT: usize = 180;

/// The number of the picture as bars at the top, over a ground that drifts, with a hard change every 70 pictures.
fn draw(n: usize) -> Frame {
    let bars = bars_frame(n, W, H);
    let shot = (n / 70) as f32;
    Frame::from_fn(W, H, |x, y| {
        if y > H * 2 / 5 && y < H * 3 / 5 {
            return bars.at(x, y);
        }
        let (u, v) = (x as f32 + n as f32 * 1.7, y as f32 + n as f32 * 0.6);
        let rough = ((x * 7919 + y * 104_729) % 97) as f32 / 97.0 * 0.05;
        let k = 0.45 + 0.25 * (u * 0.06 + shot).sin() * (v * 0.08).cos() + rough;
        [k, (k * (0.6 + 0.2 * shot)).min(1.0), 1.0 - k, 1.0]
    })
}

fn click(n: i64) -> f32 {
    if (n % 48000) < 240 { 0.7 * (n as f32 * 0.3).sin() } else { 0.0 }
}

fn sound(rate: Rate, n: usize) -> Vec<f32> {
    (rate.sample(n as i64, 48000)..rate.sample(n as i64 + 1, 48000)).flat_map(|i| [click(i); 2]).collect()
}

/// Encodes the pictures `cuts[i]..cuts[i + 1]` one part at a time and joins them.
fn joined(path: &Path, s: &ExportSettings, rate: Rate, cuts: &[usize]) -> (Vec<Vec<Packet>>, Vec<u8>) {
    let mut out = vec![];
    let (mut heads, mut light) = (vec![], vec![]);
    for c in cuts.windows(2) {
        let mut p = PartEncoder::create(path, s, W as u32, H as u32, rate, None).unwrap();
        heads.push(p.head());
        for n in c[0]..c[1] {
            p.video(&draw(n)).unwrap();
        }
        let (list, bright) = p.finish().unwrap();
        assert!(list[0].key, "a part begins with a full picture");
        out.push(list);
        light.push(bright);
    }
    let mut e = Encoder::create(path, s, W as u32, H as u32, rate, 48000).unwrap();
    let head = e.head();
    assert!(heads.iter().all(|h| *h == head), "the parts and the film begin alike");
    light.iter().for_each(|l| e.brightest(*l));
    for (list, c) in out.iter().zip(cuts) {
        for (i, p) in list.iter().enumerate() {
            e.packet(p, *c as i64).unwrap();
            if s.audio.is_some() {
                e.audio(&sound(rate, c + i)).unwrap();
            }
        }
    }
    e.finish().unwrap();
    (out, head)
}

fn whole(path: &Path, s: &ExportSettings, rate: Rate) {
    let mut e = Encoder::create(path, s, W as u32, H as u32, rate, 48000).unwrap();
    for n in 0..COUNT {
        e.video(&draw(n)).unwrap();
        if s.audio.is_some() {
            e.audio(&sound(rate, n)).unwrap();
        }
    }
    e.finish().unwrap();
}

/// What the system FFmpeg says when it decodes everything. Nothing, when all is well.
fn complaints(f: &Folder, name: &str) -> String {
    let o = Command::new("ffmpeg").args(["-v", "warning", "-xerror", "-i", name, "-f", "null", "-"]).current_dir(&f.0).output().unwrap();
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn sums(f: &Folder, name: &str, stream: &str) -> String {
    let o = Command::new("ffmpeg").args(["-v", "error", "-i", name, "-map", stream, "-f", "framemd5", "-"]).current_dir(&f.0).output().unwrap();
    String::from_utf8_lossy(&o.stdout).lines().filter(|l| !l.starts_with('#')).collect::<Vec<_>>().join("\n")
}

/// Mean likeness to the drawn pictures, and that of every picture, by the ssim filter.
fn likeness(f: &Folder, name: &str, truth: &str) -> (f64, Vec<f64>) {
    let log = format!("{name}.ssim");
    let filter = format!("[0:v]format=yuv420p,settb=1/25,setpts=N[a];[1:v]format=yuv420p,settb=1/25,setpts=N[b];[a][b]ssim=stats_file={log}");
    let ok = Command::new("ffmpeg").args(["-v", "error", "-i", name, "-i", truth, "-lavfi", &filter, "-f", "null", "-"]).current_dir(&f.0).status().unwrap();
    assert!(ok.success());
    let text = std::fs::read_to_string(f.file(&log)).unwrap();
    let all: Vec<f64> = text.lines().filter_map(|l| l.split("All:").nth(1)?.split_whitespace().next()?.parse().ok()).collect();
    (all.iter().sum::<f64>() / all.len() as f64, all)
}

const CUTS: [usize; 6] = [0, 31, 70, 71, 140, COUNT];

#[test]
fn every_kind_of_film_can_be_joined() {
    use AudioCodec::*;
    use VideoCodec::*;
    let f = Folder::new("joined");
    let base = ExportSettings { speed: "medium".into(), quality: 20, ..Default::default() };
    let hdr = ExportSettings { color: ColorMode::Hdr10, bit_depth: 10, ..base.clone() };
    let clear = ExportSettings { keep_alpha: true, ..base.clone() };
    let whole_pictures = [ProRes, DnxHr, Ffv1, Mjpeg, Png];
    let ntsc = Rate::new(30000, 1001);
    let list = [
        ("h264.mp4", H264, Some(Aac), &base, Rate::new(25, 1)),
        ("h264-ntsc.mov", H264, Some(Pcm16), &base, ntsc),
        ("h264.mkv", H264, Some(Opus), &base, Rate::new(24, 1)),
        ("h264.ts", H264, Some(Aac), &base, Rate::new(25, 1)),
        ("h264.avi", H264, Some(Pcm16), &base, Rate::new(25, 1)),
        ("h264.mxf", H264, Some(Pcm16), &base, Rate::new(25, 1)),
        ("h264-hdr.mp4", H264, Some(Aac), &hdr, Rate::new(25, 1)),
        ("vp9.webm", Vp9, Some(Opus), &base, Rate::new(25, 1)),
        ("vp9.mp4", Vp9, Some(Aac), &base, ntsc),
        ("vp9-clear.webm", Vp9, None, &clear, Rate::new(25, 1)),
        ("prores.mov", ProRes, Some(Pcm24), &base, ntsc),
        ("dnxhr.mxf", DnxHr, Some(Pcm24), &base, Rate::new(25, 1)),
        ("dnxhr.mov", DnxHr, Some(Pcm24), &base, Rate::new(24000, 1001)),
        ("ffv1.mkv", Ffv1, Some(Flac), &base, Rate::new(25, 1)),
        ("ffv1.avi", Ffv1, Some(Pcm16), &base, Rate::new(25, 1)),
        ("mjpeg.mov", Mjpeg, Some(Pcm16), &base, Rate::new(25, 1)),
        ("png.mov", Png, Some(Pcm16), &base, Rate::new(25, 1)),
    ];
    // The pictures as they were drawn, without loss.
    whole(&f.file("truth.mkv"), &ExportSettings { video: Some(Ffv1), audio: None, ..base.clone() }, Rate::new(25, 1));
    println!("{:15} {:>9} {:>9}  {:>8} {:>8}  {:>8} {:>8}", "file", "one go", "parts", "ssim", "parts", "worst", "at joins");
    for (name, video, audio, s, rate) in list {
        let s = ExportSettings { video: Some(video), audio, ..s.clone() };
        let one = format!("one-{name}");
        whole(&f.file(&one), &s, rate);
        joined(&f.file(name), &s, rate, &CUTS);
        // The one-piece file is held to the same, so that a complaint about both is not blamed on the join.
        assert_eq!(complaints(&f, name).lines().count(), complaints(&f, &one).lines().count(), "{name}: {}", complaints(&f, name));
        let times = |file: &str| {
            let t = ffprobe(&f, "-select_streams v:0 -show_entries packet=pts_time", file);
            let mut v: Vec<String> = t.lines().filter(|l| l.starts_with("pts_time")).map(|l| l.to_string()).collect();
            v.sort_by(|a, b| a[9..].parse::<f64>().unwrap_or(-1.0).total_cmp(&b[9..].parse::<f64>().unwrap_or(-1.0)));
            v
        };
        assert_eq!(times(name).len(), COUNT, "{name}");
        assert_eq!(times(name), times(&one), "{name}: the pictures lie at the same times");
        let decoded = |file: &str| ffprobe(&f, "-select_streams v:0 -show_entries packet=dts_time", file);
        assert_eq!(decoded(name), decoded(&one), "{name}: and are decoded at the same times");
        if audio.is_some() {
            assert_eq!(sums(&f, name, "0:a"), sums(&f, &one, "0:a"), "{name}: the sound is the same, sample by sample and at the same times");
        }
        // Our own reader finds the right picture anywhere, also right at a join.
        let mut r = VideoReader::open(&f.file(name), ReadOptions::default()).unwrap();
        for n in [0, 30, 31, 69, 70, 71, 72, 139, 140, 141, 179, 5, 100] {
            assert_eq!(number(&r.frame(rate.seconds(n as i64) + 0.001, None, ColorMode::Rec709).unwrap()), n, "{name} at {n}");
        }
        if whole_pictures.contains(&video) {
            assert_eq!(sums(&f, name, "0:v"), sums(&f, &one, "0:v"), "{name}: every picture is the same");
            println!("{name:15} every picture and every sample equals the film made in one go");
            continue;
        }
        if s.color != ColorMode::Rec709 {
            println!("{name:15} fits together");
            continue;
        }
        let ((mean_one, _), (mean, all)) = (likeness(&f, &one, "truth.mkv"), likeness(&f, name, "truth.mkv"));
        let beside = |i: usize| CUTS[1..CUTS.len() - 1].iter().any(|c| i.abs_diff(*c) <= 1);
        let worst = |near: bool| all.iter().enumerate().filter(|(i, _)| beside(*i) == near).map(|x| *x.1).fold(1.0, f64::min);
        let size = |n: &str| std::fs::metadata(f.file(n)).unwrap().len();
        println!("{name:15} {:>9} {:>9}  {mean_one:.5} {mean:.5}  {:.5} {:.5}", size(&one), size(name), worst(false), worst(true));
        assert!(mean > mean_one - 0.002, "{name}: {mean} against {mean_one}");
        assert!(worst(true) > worst(false) - 0.004, "{name}: a picture at a join is worse than the others");
    }
}

/// x264 at "medium" is left out: with AVX-512 its analysis of what later pictures copy (mbtree) gives sizes that differ by a
/// percent or two from run to run, also for a film in one piece.
#[test]
fn parts_come_out_the_same_every_time() {
    let f = Folder::new("same");
    for (video, speed) in [(VideoCodec::H264, "ultrafast"), (VideoCodec::ProRes, "medium"), (VideoCodec::Ffv1, "medium")] {
        let s = ExportSettings { video: Some(video), audio: None, speed: speed.into(), ..Default::default() };
        let name = if video == VideoCodec::Ffv1 { ["a.mkv", "b.mkv"] } else { ["a.mov", "b.mov"] };
        let [a, b] = name.map(|n| joined(&f.file(n), &s, Rate::new(25, 1), &CUTS));
        assert!(a == b, "{video:?}");
        if video == VideoCodec::H264 {
            assert_eq!(std::fs::read(f.file(name[0])).unwrap(), std::fs::read(f.file(name[1])).unwrap());
            let other = PartEncoder::create(&f.file(name[0]), &ExportSettings { quality: 30, bit_depth: 10, ..s }, W as u32, H as u32, Rate::new(25, 1), None).unwrap();
            assert_ne!(other.head(), a.1, "other settings are told apart by the head");
        }
    }
}

/// HEVC is written by the system FFmpeg alone, because this program has no encoder for it. It shows that the way of
/// joining would hold for it as well: parts that begin with a full picture, copied one after the other.
#[test]
fn hevc_parts_join_without_encoding() {
    let f = Folder::new("hevc");
    let run = |args: &str| Command::new("ffmpeg").args(["-y", "-v", "error"]).args(args.split(' ')).current_dir(&f.0).output().unwrap();
    whole(&f.file("truth.mkv"), &ExportSettings { video: Some(VideoCodec::Ffv1), ..Default::default() }, Rate::new(25, 1));
    if !run("-i truth.mkv -frames:v 1 -c:v libx265 -x265-params log-level=error -an try.mp4").status.success() {
        return println!("The system FFmpeg has no HEVC encoder, so this was not tried.");
    }
    let mut list = String::new();
    for (i, c) in [0, 60, 125, COUNT].windows(2).enumerate() {
        let r = run(&format!("-i truth.mkv -vf trim=start_frame={}:end_frame={},setpts=PTS-STARTPTS -an -c:v libx265 -x265-params log-level=error:open-gop=0 -crf 20 -pix_fmt yuv420p {i}.mp4", c[0], c[1]));
        assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
        list += &format!("file '{i}.mp4'\n");
    }
    std::fs::write(f.file("list.txt"), list).unwrap();
    let r = run("-f concat -i list.txt -i truth.mkv -map 0:v -map 1:a -c:v copy -c:a aac film.mp4");
    assert!(r.status.success() && r.stderr.is_empty(), "{}", String::from_utf8_lossy(&r.stderr));
    assert_eq!(complaints(&f, "film.mp4"), "");
    let mut r = VideoReader::open(&f.file("film.mp4"), ReadOptions::default()).unwrap();
    for n in [0, 59, 60, 61, 124, 125, 126, 179] {
        assert_eq!(number(&r.frame(n as f64 / 25.0 + 0.001, None, ColorMode::Rec709).unwrap()), n);
    }
    println!("HEVC fits together, mean likeness {:.5}", likeness(&f, "film.mp4", "truth.mkv").0);
}
