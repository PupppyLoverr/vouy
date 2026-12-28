//! Draws every effect on a test picture and times it.
//!
//! `effects_sheet <picture or video> <output folder> [sheet|time|only=<kind>,<kind>] [size=1920x1080] [scale=1] [at=<seconds>]`
//!
//! Needs the ffmpeg command for reading and writing pictures.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Instant;
use vv_core::registry::{self, Def};
use vv_core::{ColorMode, MediaItem, Param, ParamMap, Value};
use vv_frame::Frame;
use vv_render::effects::{self, EffectContext};
use vv_render::{Lut, Params, Sources};

const FPS: f64 = 24.0;
/// Frames read on each side of the shown one.
const SPAN: usize = 14;

struct Files {
    lut: Arc<Lut>,
    path: Arc<vv_render::track::CameraPath>,
    mask: Option<Arc<Frame>>,
}

impl Sources for Files {
    fn picture(&self, media: &MediaItem, _: f64, max: (usize, usize), _: ColorMode) -> Option<Arc<Frame>> {
        read(&media.path, 0.0, 1, max.0, max.1).pop().map(Arc::new)
    }
    fn lut(&self, _: &str) -> Option<Arc<Lut>> {
        Some(self.lut.clone())
    }
    fn stabilization(&self, _: &MediaItem) -> Option<Arc<vv_render::track::CameraPath>> {
        Some(self.path.clone())
    }
    fn subject(&self, _: &MediaItem, _: f64, _: (usize, usize)) -> Option<Arc<Frame>> {
        self.mask.clone()
    }
}

fn read(path: &str, at: f64, count: usize, w: usize, h: usize) -> Vec<Frame> {
    let still = matches!(Path::new(path).extension().and_then(|e| e.to_str()), Some("png" | "jpg" | "jpeg"));
    let mut c = Command::new("ffmpeg");
    c.args(["-v", "error"]);
    if !still {
        c.args(["-ss", &at.to_string()]);
    }
    let filter = format!("scale={w}:{h}:force_original_aspect_ratio=increase:flags=lanczos,crop={w}:{h},format=rgba");
    c.args(["-i", path, "-vf", &filter, "-frames:v", &count.to_string(), "-f", "rawvideo", "-"]);
    let out = c.output().expect("ffmpeg is needed to read pictures");
    out.stdout.chunks_exact(w * h * 4).map(|d| Frame::from_rgba8(w, h, d)).collect()
}

fn write(path: &Path, f: &Frame, filter: &str) {
    let mut c = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-s",
            &format!("{}x{}", f.width(), f.height()),
            "-i",
            "-",
            "-vf",
            filter,
            "-frames:v",
            "1",
            "-update",
            "1",
        ])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .expect("ffmpeg is needed to write pictures");
    c.stdin.take().unwrap().write_all(&f.to_rgba8()).unwrap();
    c.wait().unwrap();
}

fn noise(x: usize, y: usize, k: u32) -> f32 {
    let mut v = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77) ^ k.wrapping_mul(0xc2b2_ae3d);
    v = (v ^ (v >> 15)).wrapping_mul(0x2c1b_3c6d);
    v = (v ^ (v >> 12)).wrapping_mul(0x297a_2d39);
    (v ^ (v >> 15)) as f32 / u32::MAX as f32 - 0.5
}

/// Processor time used so far by all threads, in milliseconds. Linux only, 0 elsewhere.
fn busy() -> f64 {
    let Ok(dir) = std::fs::read_dir("/proc/self/task") else { return 0.0 };
    let one = |p: std::path::PathBuf| std::fs::read_to_string(p.join("schedstat")).ok()?.split_whitespace().next()?.parse::<f64>().ok();
    dir.flatten().filter_map(|d| one(d.path())).sum::<f64>() / 1e6
}

/// A photo cut to a flower shape, for effects that work on edges.
fn cutout(f: &Frame) -> Frame {
    let (w, h) = f.size();
    Frame::from_fn(w, h, |x, y| {
        let (dx, dy) = ((x as f32 + 0.5 - w as f32 / 2.0) / h as f32, (y as f32 + 0.5 - h as f32 * 0.45) / h as f32);
        let r = 0.24 + 0.05 * (dy.atan2(dx) * 7.0).cos();
        let a = ((r - dx.hypot(dy)) * h as f32 * 0.7 + 0.5).clamp(0.0, 1.0);
        f.at(x, y).map(|v| v * a)
    })
}

/// The cut shape with fine hairs in front of an uneven, noisy green screen, with spill and camera colour resolution.
fn green(f: &Frame) -> Frame {
    let (w, h) = f.size();
    let s = h as f32;
    let raw = Frame::from_fn(w, h, |x, y| {
        let (dx, dy) = ((x as f32 + 0.5 - w as f32 / 2.0) / s, (y as f32 + 0.5 - h as f32 * 0.5) / s);
        let turn = dy.atan2(dx);
        let r = dx.hypot(dy);
        let body = ((0.26 + 0.03 * (turn * 5.0).cos() - r) * s * 0.5 + 0.5).clamp(0.0, 1.0);
        let i = (turn * 60.0).floor();
        let long = 0.30 + 0.14 * (noise(i as usize + 9000, 3, 1) + 0.5);
        let width = 0.9 / s * (1.0 - r / long).max(0.0) * 3.0;
        let hair = if r < long { ((width - ((turn * 60.0 - i - 0.5) / 60.0 * r).abs()) * s + 0.5).clamp(0.0, 1.0) * 0.85 } else { 0.0 };
        let a = body.max(hair);
        let shade = 0.72 + 0.28 * (1.0 - (x as f32 / w as f32 - 0.4).abs() * 1.4) - 0.10 * (dy * 1.5);
        let screen = [0.05 * shade, 0.69 * shade, 0.25 * shade];
        let p = if body > 0.0 { f.at(x, y) } else { [0.22, 0.13, 0.08, 1.0] };
        // Light from the screen lands on the subject near its rim.
        let spill = 0.12 * ((r - 0.16) * 9.0).clamp(0.0, 1.0);
        let c: [f32; 3] = std::array::from_fn(|i| (p[i] + screen[i] * spill) * a + screen[i] * (1.0 - a) + noise(x, y, i as u32) * 0.02);
        [c[0].max(0.0), c[1].max(0.0), c[2].max(0.0), 1.0]
    });
    // Colour at half size, as cameras store it.
    let low = raw.resized(w / 2, h / 2);
    Frame::from_fn(w, h, |x, y| {
        let l = |p: [f32; 4]| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
        let (p, q) = (raw.at(x, y), low.sample((x as f32 + 0.5) * 0.5, (y as f32 + 0.5) * 0.5));
        let d = l(p) - l(q);
        [(q[0] + d).max(0.0), (q[1] + d).max(0.0), (q[2] + d).max(0.0), 1.0]
    })
}

/// Settings that show what an effect does, where the defaults leave the picture alone.
fn settings(kind: &str) -> Vec<(&'static str, Value)> {
    let v = |x: f64| Value::Num(x);
    let l = |x: &[f64]| Value::Vec(x.to_vec());
    match kind {
        "color" => {
            vec![("exposure", v(0.4)), ("contrast", v(30.0)), ("highlights", v(-50.0)), ("shadows", v(40.0)), ("temperature", v(25.0)), ("vibrance", v(40.0))]
        }
        "wheels" => vec![("lift", l(&[-0.03, 0.0, 0.05, 0.0])), ("gamma", l(&[0.05, 0.0, -0.05, 0.05])), ("gain", l(&[0.12, 0.03, -0.12, 0.05]))],
        "curves" => vec![("master", l(&[0.0, 0.03, 0.25, 0.18, 0.75, 0.84, 1.0, 0.98])), ("blue", l(&[0.0, 0.10, 0.5, 0.48, 1.0, 0.88]))],
        "hue_curves" => {
            vec![("hue_sat", l(&[0.0, 0.9, 0.12, 0.8, 0.35, 0.1, 0.7, 0.2, 1.0, 0.9])), ("hue_hue", l(&[0.0, 0.5, 0.1, 0.53, 0.6, 0.45, 1.0, 0.5]))]
        }
        "qualifier" => vec![("target", "#e08030".into()), ("hue", v(-150.0)), ("saturation", v(20.0))],
        "lut" => vec![("look", "test".into())],
        "tonemap" => vec![("exposure", v(1.5))],
        "lens_correct" => vec![("k1", v(-0.25)), ("zoom", v(12.0))],
        "stabilize" => vec![("smoothness", v(60.0)), ("zoom", v(8.0))],
        "denoise" => vec![("temporal", v(40.0))],
        "corner_pin" => {
            vec![("top_left", l(&[0.12, 0.08])), ("top_right", l(&[0.92, 0.2])), ("bottom_right", l(&[0.85, 0.78])), ("bottom_left", l(&[0.05, 0.95]))]
        }
        "shake" => vec![("blur", v(0.6)), ("amount", v(24.0))],
        "punch_zoom" => vec![("amount", v(20.0))],
        "matte_choke" => vec![("amount", v(12.0)), ("feather", v(8.0))],
        "remove_background" => vec![("output", "blur".into())],
        "luma_key" => vec![("high", v(0.45))],
        "strobe" => vec![("mode", "invert".into()), ("duty", v(0.0))],
        "halftone" => vec![("mode", "cmyk".into())],
        "pixelate" => vec![("shape", "hex".into())],
        "chromatic" => vec![("amount", v(16.0))],
        "lens_blur" => vec![("highlights", v(2.0)), ("blades", v(6.0))],
        "bulge" => vec![("amount", v(0.9))],
        "echo" => vec![("gap", v(3.0))],
        _ => vec![],
    }
}

fn map_for(def: &'static Def, extra: &[(&'static str, Value)]) -> ParamMap {
    let mut m = def.defaults();
    for (k, v) in extra {
        let p = def.param(k).unwrap_or_else(|| panic!("{} has no {k}", def.kind));
        m.insert(k.to_string(), Param::from(p.check(v.clone()).unwrap()));
    }
    m
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [source, out, rest @ ..] = &args[..] else {
        eprintln!(
            "effects_sheet <picture or video> <output folder> [sheet|time|only=<kinds>] [size=1920x1080] [scale=1] [at=<seconds>] [set=<key>:<json>;...] [mask=<picture of the subject in white>]"
        );
        std::process::exit(2);
    };
    let opt = |k: &str| rest.iter().find_map(|a| a.strip_prefix(k)?.strip_prefix('=')).map(str::to_string);
    let (w, h) = opt("size").and_then(|s| s.split_once('x').map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap()))).unwrap_or((1920, 1080));
    let scale: f32 = opt("scale").map_or(1.0, |s| s.parse().unwrap());
    let at: f64 = opt("at").map_or(2.0, |s| s.parse().unwrap());
    let only: Option<Vec<String>> = opt("only").map(|s| s.split(',').map(str::to_string).collect());
    let timed = rest.iter().any(|a| a == "time");
    let set: Vec<(String, Value)> = opt("set").map_or(vec![], |s| {
        s.split(';').filter_map(|p| p.split_once(':')).map(|(k, v)| (k.to_string(), serde_json::from_str(v).unwrap_or(Value::Text(v.into())))).collect()
    });
    std::fs::create_dir_all(out).unwrap();

    let mut shots: Vec<Arc<Frame>> = read(source, at, SPAN * 2 + 1, w, h).into_iter().map(Arc::new).collect();
    if shots.len() == 1 {
        // A still becomes a slow pan, so effects over time have something to work with.
        let big = read(source, 0.0, 1, w * 5 / 4, h * 5 / 4).pop().unwrap();
        shots = (0..SPAN * 2 + 1)
            .map(|i| Arc::new(Frame::from_fn(w, h, |x, y| big.at((x + w / 8 - SPAN * w / 320 + i * w / 320).min(big.width() - 1), y + h / 8))))
            .collect();
    }
    let middle = shots.len() / 2;
    let cut = Arc::new(cutout(&shots[middle]));
    let screen = Arc::new(green(&shots[middle]));
    let grainy = |i: usize| {
        let f = &shots[i];
        Arc::new(Frame::from_fn(w, h, |x, y| {
            let p = f.at(x, y);
            let all = noise(x, y, i as u32 * 7) * 0.06;
            let c = |k: u32| noise(x / 3, y / 3, i as u32 * 7 + k) * 0.08 + all;
            [(p[0] + c(1)).max(0.0), (p[1] + c(2)).max(0.0), (p[2] + c(3)).max(0.0), p[3]]
        }))
    };
    let noisy: Vec<Option<Arc<Frame>>> = (0..shots.len()).map(|i| (i.abs_diff(middle) <= 2).then(|| grainy(i))).collect();
    let lut = {
        let n = 17;
        let f = |i: usize| i as f32 / (n - 1) as f32;
        let data = (0..n * n * n).map(|i| [f(i % n), f(i / n % n), f(i / n / n)]).map(|[r, g, b]| {
            let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let s = |v: f32| v * v * (3.0 - 2.0 * v) * 0.6 + v * 0.4;
            [s(r) * 0.95 + 0.05 * y, s(g) * 0.92 + 0.02 + 0.02 * y, s(b) * 0.75 + 0.10 * (1.0 - y) + 0.06]
        });
        Arc::new(Lut { title: "test".into(), size: n, three_d: true, min: [0.0; 3], max: [1.0; 3], data: data.collect() })
    };
    let path = vv_render::track::CameraPath {
        fps: FPS,
        steps: (0..200)
            .map(|i| [((i * 37) % 11) as f32 * 0.002 - 0.01, ((i * 53) % 13) as f32 * 0.001 - 0.006, ((i * 29) % 7) as f32 * 0.002 - 0.006, 1.0])
            .collect(),
    };
    let mask = opt("mask").and_then(|m| read(&m, 0.0, 1, 256, 144).pop()).map(|mut m| {
        m.map(|p| [p[1]; 4]);
        Arc::new(m)
    });
    let files = Files { lut, path: Arc::new(path), mask };
    let plate = Path::new(out).join("plate.png");
    let item: MediaItem = serde_json::from_value(serde_json::json!({ "id": 1, "name": "shot", "path": source, "kind": "video", "info": {} })).unwrap();

    let mut cells: Vec<(String, Frame)> = vec![];
    let mut table: Vec<(&str, f64, f64, f64)> = vec![];
    for def in registry::EFFECTS.iter() {
        if only.as_ref().is_some_and(|o| !o.iter().any(|k| k == def.kind)) {
            continue;
        }
        let shaped = matches!(def.kind, "drop_shadow" | "outline" | "reflection" | "matte_choke");
        let keyed = matches!(def.kind, "chroma_key" | "luma_key" | "difference_key" | "remove_background" | "corner_pin" | "globe");
        let other = |f: f64| -> Option<Arc<Frame>> {
            let i = usize::try_from(f.round() as i64).ok()?;
            match def.kind {
                "denoise" => noisy.get(i)?.clone(),
                _ if shaped => Some(cut.clone()),
                _ => shots.get(i).cloned(),
            }
        };
        let mut extra = settings(def.kind);
        extra.extend(set.iter().filter_map(|(k, v)| def.param(k).map(|p| (p.key, v.clone()))));
        if def.kind == "match" {
            let mut warm = (*shots[middle]).clone();
            warm.map(|p| [p[0] * 1.05, p[1] * 0.85, p[2] * 0.6 + 0.05, p[3]]);
            extra.push(("data", effects::match_data(&shots[middle], &warm).into()));
        }
        if def.kind == "difference_key" {
            let g = Frame::from_fn(w, h, |x, y| {
                let shade = 0.72 + 0.28 * (1.0 - (x as f32 / w as f32 - 0.4).abs() * 1.4) - 0.10 * ((y as f32 + 0.5 - h as f32 * 0.5) / h as f32 * 1.5);
                [0.05 * shade, 0.69 * shade, 0.25 * shade, 1.0]
            });
            write(&plate, &g, "null");
            extra.push(("plate", plate.to_string_lossy().to_string().into()));
        }
        let map = map_for(def, &extra);
        let params = Params::new(def, &map, middle as f64, FPS);
        let input = match def.kind {
            "chroma_key" | "difference_key" => screen.clone(),
            "denoise" => grainy(middle),
            _ if shaped => cut.clone(),
            _ => shots[middle].clone(),
        };
        let cx = EffectContext {
            params,
            scale,
            seconds: middle as f64 / FPS,
            frame: middle as f64,
            fps: FPS,
            seed: 7,
            hdr: false,
            draft: false,
            margin: 0,
            sources: &files,
            media: Some((&item, 3.0)),
            other: &other,
            backdrop: None,
        };
        let mut times = vec![];
        let mut work = vec![];
        let mut result = None;
        for _ in 0..if timed { 9 } else { 1 } {
            let f = (*input).clone();
            let (t, b) = (Instant::now(), busy());
            let r = effects::apply(def.kind, f, &cx);
            times.push(t.elapsed().as_secs_f64() * 1000.0);
            work.push(busy() - b);
            result = Some(r);
        }
        times.sort_by(f64::total_cmp);
        work.sort_by(f64::total_cmp);
        table.push((def.kind, times[0], times[times.len() / 2], work[0] / rayon::current_num_threads() as f64));
        if timed {
            continue;
        }
        let mut f = result.unwrap();
        if shaped || keyed {
            // Shows transparency over a plain soft background.
            let mut back = Frame::from_fn(w, h, |x, y| {
                let k = 0.35 + 0.35 * (x as f32 / w as f32) - 0.15 * (y as f32 / h as f32);
                [k * 0.9, k * 0.95, k * 1.1, 1.0]
            });
            back.over(&f);
            f = back;
        }
        if only.is_some() {
            write(&Path::new(out).join(format!("{}.png", def.kind)), &f, "null");
        }
        cells.push((def.kind.to_string(), f.resized(480, 480 * h / w)));
    }
    if timed {
        table.sort_by(|a, b| b.3.total_cmp(&a.3));
        // The last column is the processor time shared over the threads: what the effect takes when nothing else runs.
        println!("{:<20} {:>9} {:>9} {:>9}   {w}x{h}, {} threads", "effect", "best ms", "median", "work", rayon::current_num_threads());
        for (k, a, b, c) in &table {
            println!("{k:<20} {a:>9.1} {b:>9.1} {c:>9.1}");
        }
        return;
    }
    if only.is_none() {
        let (cols, ch) = (5, 480 * h / w + 26);
        for (n, page) in cells.chunks(25).enumerate() {
            let sheet = Frame::from_fn(cols * 480, page.len().div_ceil(cols) * ch, |x, y| {
                let (i, v) = (y / ch * cols + x / 480, y % ch);
                match page.get(i) {
                    Some((_, f)) if v >= 26 => f.clamped((x % 480) as i64, v as i64 - 26),
                    _ => [0.08, 0.08, 0.08, 1.0],
                }
            });
            let labels: Vec<String> = page
                .iter()
                .enumerate()
                .map(|(i, (k, _))| format!("drawtext=text='{}':x={}:y={}:fontsize=17:fontcolor=white", k, i % cols * 480 + 6, i / cols * ch + 5))
                .collect();
            write(&Path::new(out).join(format!("sheet-{}.png", n + 1)), &sheet, &labels.join(","));
        }
    }
}
