//! Measures reading and writing speed. `cargo run --release -p vv-media --example speed -- film.mp4 [folder]`

use std::path::Path;
use std::time::Instant;
use vv_core::ColorMode::Rec709;
use vv_media::*;

/// Processor time of the whole program so far, in seconds. Only Linux tells.
fn busy() -> f64 {
    let s = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let fields: Vec<f64> = s.rsplit(')').next().unwrap_or("").split_whitespace().filter_map(|f| f.parse().ok()).collect();
    fields.get(10).zip(fields.get(11)).map_or(0.0, |(a, b)| (a + b) / 100.0)
}

fn read(path: &Path, max: Option<(usize, usize)>, frames: i64) -> String {
    let mut r = VideoReader::open(path, ReadOptions::default()).expect("open");
    let rate = r.info().rate;
    let (t, c) = (Instant::now(), busy());
    for n in 0..frames {
        r.frame(rate.seconds(n), max, Rec709).expect("frame");
    }
    format!("{:.0} fps, {:.1} ms of processor time each", frames as f64 / t.elapsed().as_secs_f64(), (busy() - c) * 1e3 / frames as f64)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("give a film");
    let path = Path::new(&path);
    let folder = args.next();
    let (_, info) = probe(path).expect("probe");
    let (w, h) = (info.width as usize, info.height as usize);
    let frames = info.rate.frames(info.duration).min(480);
    println!("{w} x {h}, {:.3} fps, {}, {}", info.rate.fps(), info.video_codec, info.pixel_format);
    println!("half size: {}", read(path, Some((w / 2, h / 2)), frames));
    println!("full size: {}", read(path, None, frames));

    let mut r = VideoReader::open(path, ReadOptions::default()).expect("open");
    let mut seed = 7u64;
    let mut times: Vec<f64> = (0..40)
        .map(|_| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let t = Instant::now();
            r.frame((seed >> 33) as f64 / (1u64 << 31) as f64 * info.duration, Some((w / 2, h / 2)), Rec709).expect("jump");
            t.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    times.sort_by(f64::total_cmp);
    println!("random jumps: middle {:.0} ms, slowest {:.0} ms", times[20], times[39]);

    let last = info.rate.frames(info.duration) - 1;
    let count = last.min(60);
    let t = Instant::now();
    for n in (last - count..=last).rev() {
        r.frame(info.rate.seconds(n), Some((w / 2, h / 2)), Rec709).expect("back");
    }
    println!("stepping back: {:.0} fps", count as f64 / t.elapsed().as_secs_f64());

    if info.has_audio {
        let mut a = AudioReader::open(path, 48_000).expect("sound");
        let mut buf = vec![0.0f32; 9600];
        let t = Instant::now();
        let mut at = 0;
        while at < a.len() {
            a.read(at, &mut buf).expect("read");
            at += 4800;
        }
        println!("sound: {:.0} times real time", a.len() as f64 / 48_000.0 / t.elapsed().as_secs_f64());
    }

    let Some(folder) = folder else { return };
    let pictures: Vec<_> = (0..24).map(|n| r.frame(info.rate.seconds(n), None, Rec709).expect("frame")).collect();
    use VideoCodec::*;
    for (codec, ext) in [(H264, "mp4"), (ProRes, "mov"), (DnxHr, "mxf"), (Ffv1, "mkv"), (Vp9, "webm"), (Gif, "gif")] {
        let out = Path::new(&folder).join(format!("speed.{ext}"));
        let settings = ExportSettings { video: Some(codec), audio: None, ..Default::default() };
        let n = if matches!(codec, Vp9 | Gif) { 24 } else { 144 };
        let mut e = Encoder::create(&out, &settings, w as u32, h as u32, info.rate, 48_000).expect("create");
        let (t, c) = (Instant::now(), busy());
        for i in 0..n {
            e.video(&pictures[i % pictures.len()]).expect("video");
        }
        e.finish().expect("finish");
        println!("write {}: {:.0} fps, {:.0} ms of processor time each", codec.name(), n as f64 / t.elapsed().as_secs_f64(), (busy() - c) * 1e3 / n as f64);
        let _ = std::fs::remove_file(out);
    }
}
