//! Pictures and sounds for the demo films. All of them are drawn and synthesised here or come from the built-in
//! library, so nothing is fetched. They are kept in a folder of the system's temporary files between starts,
//! because making half an hour of film takes longer than opening the window should. A file is made again when
//! what is wanted of it has changed.

use std::f32::consts::TAU;
use std::path::{Path, PathBuf};

use vv_core::Rate;
use vv_engine::frame::Frame;
use vv_engine::media_io::{Encoder, ExportSettings, VideoCodec, write_image};

/// How a picture is drawn: what it shows, three colours and a number that makes two of a kind differ.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub kind: Kind,
    pub a: u32,
    pub b: u32,
    pub c: u32,
    pub seed: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Sky `a` to `b` over hills in `c`.
    Land,
    /// A bird in `c` on a branch, before leaves out of focus in `a` and `b`.
    Bird,
    /// Water from `a` down to `b` with fish in `c`.
    Water,
    /// Black with stars and a sun in `b`, or with seed above 4 the edge of a planet in `c`.
    Space,
    /// Evening sky `a` to `b` over houses with windows in `c`.
    City,
    /// Three heaps in `a`, `b` and `c`.
    Heaps,
    /// A wall in `a` with arches in `b` under a sky in `c`.
    Wall,
    /// Rows of a field from `a` to `b`, with haze in `c`.
    Rows,
    /// Paper in `a` with lines in `b`.
    Paper,
    /// A dune in `c` under a sky from `a` to `b`.
    Dune,
}

pub const fn look(kind: Kind, a: u32, b: u32, c: u32, seed: u32) -> Look {
    Look { kind, a, b, c, seed }
}

/// One file to make.
#[derive(Clone, Debug, PartialEq)]
pub enum Want {
    /// A film of one drawn picture that does not move.
    Film { look: Look, seconds: f64, rate: Rate, size: (usize, usize) },
    Still { look: Look, size: (usize, usize) },
    Sound { voice: Voice, seconds: f64, seed: u32 },
    /// A sound or a piece of music of the built-in library, by its id.
    Library(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Voice {
    Speech,
    Music,
    /// The air of a place.
    Place,
}

/// Where the files are kept. The number changes when the way pictures are drawn or sounds are made changes.
pub fn folder() -> PathBuf {
    std::env::temp_dir().join("vouy-video-demo-media-3")
}

/// Makes the files that are not there yet and returns all of them in the order asked. Library sounds keep the
/// file names the library gives them.
pub fn make(dir: &Path, wants: &[(String, Want)]) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("The demo files could not be written to {}: {e}", dir.display()))?;
    // What each file was made from the last time, one line for each.
    let list = dir.join(".made");
    let listed = std::fs::read_to_string(&list).unwrap_or_default();
    let before: std::collections::BTreeMap<&str, &str> = listed.lines().filter_map(|l| l.split_once('\t')).collect();
    let now: Vec<String> = wants.iter().map(|(_, want)| format!("{want:?}")).collect();
    let workers = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 4);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out = std::sync::Mutex::new(vec![Ok(PathBuf::new()); wants.len()]);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some((name, want)) = wants.get(i) else { break };
                    let made = one(dir, name, want, before.get(name.as_str()).is_some_and(|was| *was == now[i]));
                    out.lock().unwrap_or_else(|e| e.into_inner())[i] = made;
                }
            });
        }
    });
    let out: Vec<PathBuf> = out.into_inner().unwrap_or_else(|e| e.into_inner()).into_iter().collect::<Result<_, _>>()?;
    // Another film may keep files of its own in the same folder, so their lines stay.
    let mut all: std::collections::BTreeMap<&str, &str> = before;
    all.extend(wants.iter().zip(&now).filter(|(w, _)| !w.0.is_empty()).map(|(w, now)| (w.0.as_str(), now.as_str())));
    let made: String = all.iter().map(|(name, from)| format!("{name}\t{from}\n")).collect();
    if made != listed {
        std::fs::write(&list, made).ok();
    }
    Ok(out)
}

/// One file. `same` says that the file of this name was made from the same wish.
fn one(dir: &Path, name: &str, want: &Want, same: bool) -> Result<PathBuf, String> {
    if let Want::Library(id) = want {
        return vv_engine::library::write(id, dir).map_err(|e| e.to_string());
    }
    let path = dir.join(name);
    if same && path.exists() {
        return Ok(path);
    }
    // Written under another name first, so that nobody who makes the same film reads half a file.
    static NUMBER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let part = dir.join(format!(".{}-{}-{name}", std::process::id(), NUMBER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let made = match want {
        Want::Film { look, seconds, rate, size } => film(&part, *look, *seconds, *rate, *size),
        Want::Still { look, size } => write_image(&part, &paint(*look, size.0, size.1)).map_err(|e| e.to_string()),
        Want::Sound { voice, seconds, seed } => vv_engine::write_wav(&part, &sound(*voice, *seconds, *seed), 1, SOUND_RATE).map_err(|e| e.to_string()),
        Want::Library(_) => Ok(()),
    };
    match made.and_then(|()| std::fs::rename(&part, &path).map_err(|e| e.to_string())) {
        Ok(()) => Ok(path),
        Err(e) => {
            std::fs::remove_file(&part).ok();
            Err(format!("{name} could not be made: {e}"))
        }
    }
}

fn film(path: &Path, look: Look, seconds: f64, rate: Rate, size: (usize, usize)) -> Result<(), String> {
    let frame = paint(look, size.0, size.1);
    let settings =
        ExportSettings { video: Some(VideoCodec::H264), audio: None, quality: 26, speed: "ultrafast".into(), hardware: false, keyframe_interval: 2.0, ..Default::default() };
    let mut e = Encoder::create(path, &settings, size.0 as u32, size.1 as u32, rate, 48_000).map_err(|e| e.to_string())?;
    for _ in 0..rate.frames(seconds) {
        e.video(&frame).map_err(|e| e.to_string())?;
    }
    e.finish().map_err(|e| e.to_string())
}

fn rgb(hex: u32) -> [f32; 3] {
    [(hex >> 16 & 255) as f32 / 255., (hex >> 8 & 255) as f32 / 255., (hex & 255) as f32 / 255.]
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0., 1.);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn shade(a: [f32; 3], by: f32) -> [f32; 3] {
    [(a[0] * by).min(1.), (a[1] * by).min(1.), (a[2] * by).min(1.)]
}

/// A number from 0 to 1 that looks like chance and is the same every time.
fn chance(x: f32, y: f32, s: f32) -> f32 {
    ((x * 127.1 + y * 311.7 + s * 74.7).sin() * 43_758.547).fract().abs()
}

/// 1 inside an ellipse, 0 outside, soft over `edge`.
fn blob(u: f32, v: f32, at: (f32, f32), r: (f32, f32), edge: f32) -> f32 {
    let d = ((u - at.0) / r.0).hypot((v - at.1) / r.1);
    ((1. - d) / edge.max(0.001)).clamp(0., 1.)
}

pub fn paint(l: Look, w: usize, h: usize) -> Frame {
    let wide = w as f32 / h as f32;
    Frame::from_fn(w, h, |x, y| {
        let c = colour(l, x as f32 / w as f32, y as f32 / h as f32, wide);
        [c[0], c[1], c[2], 1.]
    })
}

/// The colour at a place, `u` across and `v` down, both from 0 to 1. `wide` is width by height.
fn colour(l: Look, u: f32, v: f32, wide: f32) -> [f32; 3] {
    let (a, b, c, s) = (rgb(l.a), rgb(l.b), rgb(l.c), l.seed as f32);
    // Across, in the measure of the height, so that round things stay round in a tall picture.
    let x = (u - 0.5) * wide;
    match l.kind {
        Kind::Land => {
            let horizon = 0.5 + (s * 0.37).sin() * 0.08;
            let mut p = mix(a, b, v / horizon);
            let sun = (x - 0.35 * (s * 0.9).sin()).hypot(v - horizon * 0.7);
            p = mix(p, [1., 0.94, 0.84], (1. - sun / 0.06).clamp(0., 1.).powf(0.35) * 0.8 + (1. - sun / 0.5).clamp(0., 1.) * 0.2);
            for (k, depth) in [(0., 0.55), (1., 0.25), (2., 0.)] {
                let f = s + k * 2.3;
                let ridge = horizon + (k - 1.) * 0.13 - 0.05 * ((u * 5. + f).sin() + 0.5 * (u * 13. + f * 1.7).sin() + 0.2 * (u * 37. + f).sin());
                if v > ridge {
                    p = mix(c, b, depth);
                }
            }
            p
        }
        Kind::Bird => {
            let leaves = 0.5 + 0.5 * ((u * 3.1 + s).sin() * (v * 2.3 + s * 1.3).cos());
            let mut p = mix(a, b, leaves);
            for i in 0..7 {
                let at = (chance(i as f32, 1., s) - 0.5, chance(i as f32, 2., s) * 0.8);
                p = mix(p, shade(b, 1.5), blob(x, v, (at.0 * wide, at.1), (0.07, 0.07), 0.5) * 0.35);
            }
            let side = if l.seed % 2 == 0 { 1. } else { -1. };
            let branch = v - (0.8 - 0.1 * x * side + 0.015 * (x * 9. + s).sin());
            if branch.abs() < 0.02 {
                p = mix([0.25, 0.19, 0.15], [0.42, 0.34, 0.27], 0.5 + branch * 20.);
            }
            let at = 0.08 * (s * 1.7).sin();
            p = mix(p, c, blob(x, v, (at, 0.55), (0.13, 0.25), 0.12));
            p = mix(p, [0.93, 0.91, 0.87], blob(x, v, (at + 0.035 * side, 0.57), (0.07, 0.17), 0.3));
            p = mix(p, [0.9, 0.88, 0.84], blob(x, v, (at + 0.02 * side, 0.3), (0.062, 0.07), 0.15));
            p = mix(p, c, blob(x, v, (at + 0.01 * side, 0.3), (0.07, 0.022), 0.3));
            p = mix(p, [0.2, 0.2, 0.22], blob(x, v, (at + 0.085 * side, 0.315), (0.035, 0.014), 0.3));
            mix(p, [0.95, 0.75, 0.1], blob(x, v, (at + 0.03 * side, 0.295), (0.011, 0.011), 0.3))
        }
        Kind::Water => {
            let mut p = mix(a, b, v);
            p = mix(p, shade(a, 1.6), ((u * 11. + v * 3. + s).sin().max(0.) * (1. - v)) * 0.25);
            for i in 0..10 {
                let at = ((chance(i as f32, 3., s) - 0.5) * wide, 0.15 + chance(i as f32, 4., s) * 0.7);
                let long = 0.05 + chance(i as f32, 5., s) * 0.05;
                p = mix(p, c, blob(x, v, at, (long, long * 0.26), 0.35) * 0.85);
                p = mix(p, c, blob(x, v, (at.0 - long * 1.05, at.1), (long * 0.3, long * 0.3), 0.4) * 0.8);
            }
            p
        }
        Kind::Space => {
            let star = chance((u * 400.).floor(), (v * 400. / wide).floor(), s);
            let mut p = if star > 0.997 { [0.8, 0.85, 1.] } else { a };
            if l.seed > 4 {
                let d = (x - 0.25).hypot(v - 1.35);
                let lit = (1. - (d - 0.9).abs() / 0.012).clamp(0., 1.);
                if d < 0.9 {
                    let land = chance((u * 9. + s).floor(), (v * 9.).floor(), s);
                    p = mix(shade(c, 0.5), mix(c, [0.9, 0.95, 1.], (land - 0.7) * 3.), (0.9 - d) * 6.);
                }
                mix(p, [0.55, 0.75, 1.], lit)
            } else {
                let d = (x + 0.2 * (s * 2.1).sin()).hypot(v - 0.5);
                let r = 0.02 + 0.025 * s;
                mix(mix(p, b, (1. - d / (r * 5.)).clamp(0., 1.).powi(2) * 0.7), [1., 0.96, 0.85], (1. - (d - r) / 0.01).clamp(0., 1.))
            }
        }
        Kind::City => {
            let mut p = mix(a, b, v * 1.3);
            let column = (u * 22.).floor();
            let high = 0.25 + chance(column, 7., s) * 0.5;
            if v > 1. - high {
                p = [0.035, 0.04, 0.06];
                let (row, cell) = ((v * 60.).floor(), (u * 22. * 5.).floor());
                if chance(cell, row, s) > 0.62 && (u * 22. * 5.).fract() < 0.6 && (v * 60.).fract() < 0.55 {
                    p = mix(c, [1., 0.9, 0.6], chance(row, cell, s + 1.));
                }
            }
            p
        }
        Kind::Heaps => {
            let grain = chance((u * 300.).floor(), (v * 300. / wide).floor(), s);
            let mut p = shade(mix(a, b, 0.5), 0.18);
            for (i, heap) in [a, b, c, a, c].into_iter().enumerate() {
                let at = ((chance(i as f32, 8., s) - 0.5) * wide * 0.9, 0.55 + chance(i as f32, 9., s) * 0.5);
                let d = blob(x, v, at, (0.38, 0.34), 0.5);
                p = mix(p, shade(heap, 0.55 + grain * 0.75), (d * 4.).min(1.));
            }
            p
        }
        Kind::Wall => {
            let mut p = if v < 0.18 + 0.06 * (u * 3. + s).sin() { c } else { shade(a, 0.8 + 0.25 * chance((u * 60.).floor(), (v * 34.).floor(), s)) };
            for floor in 0..2 {
                let (cell, base) = ((u * 5. + s * 0.3).fract() - 0.5, 0.52 + floor as f32 * 0.36);
                let arch = (cell / 0.3).hypot(((v - base).min(0.)) / 0.2);
                if arch < 1. && v < base + 0.1 && v > 0.2 {
                    p = mix(b, shade(b, 0.4), arch);
                }
            }
            p
        }
        Kind::Rows => {
            let row = (v * 16. + (u * 4. + s).sin() * 1.4 + (u * 11.).sin() * 0.3).fract();
            let p = mix(a, b, (row - 0.5).abs() * 2.);
            mix(mix(p, c, (0.45 - v).max(0.) * 2.2), shade(a, 0.6), ((v - 0.75) * 2.).max(0.))
        }
        Kind::Paper => {
            let mut p = shade(a, 0.94 + 0.06 * chance((u * 200.).floor(), (v * 200.).floor(), s));
            let line = (v * 9. + (u * 5. + s).sin() * 1.2 + (u * 13. + s).cos() * 0.4).fract();
            if line < 0.05 || (x - 0.2 * (v * 4. + s).sin()).abs() < 0.006 {
                p = b;
            }
            if u < 0.03 || u > 0.97 || v < 0.05 || v > 0.95 {
                p = shade(a, 0.7);
            }
            p
        }
        Kind::Dune => {
            let mut p = mix(a, b, v * 1.6);
            let top = 0.3 + 0.3 * ((x + 0.15 * (s * 1.3).sin()) * 1.9).powi(2).min(1.2) + 0.02 * (u * 7. + s).sin();
            if v > top {
                let lit = x + (v - top) * 0.9 < 0.1 * (s).sin();
                p = shade(c, if lit { 1.08 - (v - top) * 0.3 } else { 0.62 });
                p = shade(p, 0.96 + 0.08 * chance((u * 240.).floor(), (v * 240.).floor(), s));
            }
            p
        }
    }
}

pub const SOUND_RATE: u32 = 8_000;

/// One channel of sound that looks right as a wave: words with gaps, music that swells, the air of a place. They
/// are quiet enough that a voice, a piece of music and two airs together stay under full level.
pub fn sound(voice: Voice, seconds: f64, seed: u32) -> Vec<f32> {
    let (rate, s) = (SOUND_RATE as f32, seed as f32);
    let mut noise = seed.wrapping_mul(2_654_435_761).max(1);
    let mut low = 0.;
    (0..(seconds * SOUND_RATE as f64) as usize)
        .map(|i| {
            let t = i as f32 / rate;
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let n = (noise >> 16) as f32 / 32_768. - 1.;
            let ends = (t * 12.).min(1.) * ((seconds as f32 - t) * 6.).clamp(0., 1.);
            match voice {
                Voice::Speech => {
                    let word = ((t * 4.3 + s).sin() * (t * 1.1 + s * 0.7).sin()).abs().powf(0.6);
                    ((t * (150. + 30. * (t * 2.3 + s).sin()) * TAU).sin() * 0.22 + n * 0.08) * word * ends
                }
                Voice::Music => {
                    let note = [110., 130.8, 164.8, 146.8][((t * 0.25 + s) as usize) % 4];
                    let swell = 0.45 + 0.35 * (t * 0.11 + s).sin() + 0.2 * (t * 0.7).sin();
                    ((t * note * TAU).sin() * 0.14 + (t * note * 1.5 * TAU).sin() * 0.09 + (t * 55. * TAU).sin() * 0.07) * swell * (t * 0.5).min(1.) * ((seconds as f32 - t) * 0.3).clamp(0., 1.)
                }
                Voice::Place => {
                    low += (n - low) * (0.04 + 0.03 * (s * 1.9).sin().abs());
                    low * (1.6 + 1.1 * (t * 0.23 + s).sin() + 0.5 * (t * 1.7 + s).sin()) * 0.2 * ends
                }
            }
        })
        .collect()
}
