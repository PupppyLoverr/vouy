//! Checks that hold for every effect, and closer checks for the ones where numbers can tell right from wrong.

use std::sync::Arc;
use vv_core::registry::{self, Def, ParamKind};
use vv_core::{ColorMode, MediaItem, Param, ParamMap, Value};
use vv_frame::Frame;
use vv_render::effects::{self, EffectContext, apply, apply_all, margin, match_data};
use vv_render::track::CameraPath;
use vv_render::{Lut, Params, Sources};

const W: usize = 72;
const H: usize = 48;
const FPS: f64 = 24.0;

#[derive(Default)]
struct Files {
    lut: Option<Arc<Lut>>,
    path: Option<Arc<CameraPath>>,
    subject: Option<Arc<Frame>>,
    plate: Option<Arc<Frame>>,
}

impl Sources for Files {
    fn picture(&self, _: &MediaItem, _: f64, _: (usize, usize), _: ColorMode) -> Option<Arc<Frame>> {
        self.plate.clone()
    }
    fn lut(&self, _: &str) -> Option<Arc<Lut>> {
        self.lut.clone()
    }
    fn subject(&self, _: &MediaItem, _: f64, _: (usize, usize)) -> Option<Arc<Frame>> {
        self.subject.clone()
    }
    fn stabilization(&self, _: &MediaItem) -> Option<Arc<CameraPath>> {
        self.path.clone()
    }
}

fn item() -> MediaItem {
    serde_json::from_value(serde_json::json!({ "id": 1, "name": "shot", "path": "shot.mp4", "kind": "video", "info": {} })).unwrap()
}

fn def(kind: &str) -> &'static Def {
    registry::EFFECTS.iter().find(|d| d.kind == kind).unwrap_or_else(|| panic!("no effect {kind}"))
}

fn values(d: &'static Def, set: &[(&str, Value)]) -> ParamMap {
    let mut m = d.defaults();
    // Nobody picked a seed unless the test says so.
    m.remove("seed");
    for (k, v) in set {
        let p = d.param(k).unwrap_or_else(|| panic!("{} has no {k}", d.kind));
        m.insert(k.to_string(), Param::from(p.check(v.clone()).unwrap()));
    }
    m
}

/// How a test runs an effect.
struct Run<'a> {
    set: Vec<(&'a str, Value)>,
    files: Files,
    scale: f32,
    margin: usize,
    frame: f64,
    hdr: bool,
    seed: u32,
    others: Option<&'a (dyn Fn(f64) -> Option<Arc<Frame>> + Sync)>,
}

impl Default for Run<'_> {
    fn default() -> Self {
        Run { set: vec![], files: Files::default(), scale: 1.0, margin: 0, frame: 30.0, hdr: false, seed: 3, others: None }
    }
}

fn set<'a>(set: &[(&'a str, Value)]) -> Run<'a> {
    Run { set: set.to_vec(), ..Default::default() }
}

impl Run<'_> {
    fn go(&self, kind: &str, input: &Frame) -> Frame {
        let d = def(kind);
        let map = values(d, &self.set);
        let item = item();
        let same = Arc::new(input.clone());
        let still = |_: f64| Some(same.clone());
        let cx = EffectContext {
            params: Params::new(d, &map, self.frame, FPS),
            scale: self.scale,
            seconds: self.frame / FPS,
            frame: self.frame,
            fps: FPS,
            seed: self.seed,
            hdr: self.hdr,
            draft: false,
            margin: self.margin,
            sources: &self.files,
            media: Some((&item, self.frame / FPS)),
            other: self.others.unwrap_or(&still),
            backdrop: None,
        };
        apply(kind, input.clone(), &cx)
    }
}

fn n(v: f64) -> Value {
    Value::Num(v)
}

fn l(v: &[f64]) -> Value {
    Value::Vec(v.to_vec())
}

fn noise(x: usize, y: usize, k: u32) -> f32 {
    let mut v = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77) ^ k.wrapping_mul(0xc2b2_ae3d);
    v = (v ^ (v >> 15)).wrapping_mul(0x2c1b_3c6d);
    v = (v ^ (v >> 12)).wrapping_mul(0x297a_2d39);
    (v ^ (v >> 15)) as f32 / u32::MAX as f32
}

/// Soft shapes and hard edges in colour.
fn scene(w: usize, h: usize) -> Frame {
    Frame::from_fn(w, h, |x, y| {
        let (u, v) = ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
        let ball = (0.25 - (u - 0.35).hypot(v - 0.45)) * 12.0;
        let k = ball.clamp(0.0, 1.0);
        let base = [0.15 + 0.6 * u, 0.25 + 0.3 * v, 0.6 - 0.4 * u];
        let bar = if (0.7..0.8).contains(&u) { 0.95 } else { 0.0 };
        [(base[0] * (1.0 - k) + 0.9 * k).max(bar), (base[1] * (1.0 - k) + 0.35 * k).max(bar), (base[2] * (1.0 - k) + 0.1 * k).max(bar), 1.0]
    })
}

/// The scene inside a soft disc, clear around it.
fn cutout(w: usize, h: usize) -> Frame {
    let s = scene(w, h);
    Frame::from_fn(w, h, |x, y| {
        let a = ((0.32 - ((x as f32 + 0.5) / w as f32 - 0.5).hypot(((y as f32 + 0.5) / h as f32 - 0.5) * h as f32 / w as f32)) * w as f32 * 0.5 + 0.5)
            .clamp(0.0, 1.0);
        s.at(x, y).map(|v| v * a)
    })
}

/// Colours far outside the usual range, and every kind of alpha.
fn wild(w: usize, h: usize) -> Frame {
    Frame::from_fn(w, h, |x, y| {
        let a = match (x / 7 + y / 5) % 4 {
            0 => 0.0,
            1 => 1.0,
            2 => noise(x, y, 5),
            _ => 1e-4,
        };
        let top = if x % 11 == 0 { 40.0 } else { 1.2 };
        [noise(x, y, 1) * top * a, noise(x, y, 2) * top * a, noise(x, y, 3) * a, a]
    })
}

fn gap(a: &Frame, b: &Frame) -> f32 {
    assert_eq!(a.size(), b.size());
    a.pixels().iter().zip(b.pixels()).flat_map(|(a, b)| (0..4).map(move |i| (a[i] - b[i]).abs())).fold(0.0, f32::max)
}

fn mean_gap(a: &Frame, b: &Frame) -> f32 {
    a.pixels().iter().zip(b.pixels()).flat_map(|(a, b)| (0..4).map(move |i| (a[i] - b[i]).abs())).sum::<f32>() / (a.pixels().len() * 4) as f32
}

fn sound(f: &Frame, what: &str) {
    assert_eq!(f.size(), (W, H), "{what} changed the size");
    for (i, p) in f.pixels().iter().enumerate() {
        assert!(p.iter().all(|v| v.is_finite()), "{what}: {p:?} at {} {}", i % W, i / W);
        assert!((-1e-5..=1.0001).contains(&p[3]), "{what}: alpha {} at {} {}", p[3], i % W, i / W);
        assert!(p[..3].iter().all(|v| *v >= -1.0), "{what}: {p:?} is far below black");
    }
}

/// Settings where an effect should leave the picture alone. Empty means the defaults do that already.
fn neutral(kind: &str) -> Option<Vec<(&'static str, Value)>> {
    Some(match kind {
        "color" | "wheels" | "curves" | "hue_curves" | "qualifier" | "match" | "stabilize" | "lens_correct" | "corner_pin" => vec![],
        "lut" | "difference_key" => vec![],
        "tint" | "mono" | "invert" | "posterize" | "edges" | "emboss" => vec![("mix", n(0.0))],
        "gaussian_blur" | "lens_blur" | "tilt_shift" => vec![("radius", n(0.0))],
        "directional_blur" => vec![("length", n(0.0))],
        "radial_blur" | "sharpen" | "deflicker" | "vignette" | "film_grain" | "turbulence" | "heat_haze" | "bulge" | "punch_zoom" | "fisheye" | "chromatic"
        | "matte_choke" => vec![("amount", n(0.0))],
        "denoise" => vec![("luma", n(0.0)), ("chroma", n(0.0))],
        "glow" | "light_rays" | "lens_flare" | "light_leak" => vec![("intensity", n(0.0))],
        "fog" => vec![("density", n(0.0))],
        "spotlight" => vec![("dim", n(0.0)), ("gain", n(0.0))],
        "drop_shadow" => vec![("color", "#00000000".into())],
        "outline" => vec![("width", n(0.0))],
        "old_film" => ["dust", "scratches", "flicker", "weave", "fade"].map(|k| (k, n(0.0))).to_vec(),
        "vhs" => ["amount", "tracking", "bleed", "scanlines"].map(|k| (k, n(0.0))).to_vec(),
        "crt" => ["curve", "scanlines", "mask", "glow"].map(|k| (k, n(0.0))).to_vec(),
        "pixelate" => vec![("size", n(1.0))],
        "repeat" => vec![("x", n(1.0)), ("y", n(1.0))],
        "reflection" => vec![("opacity", n(0.0))],
        "glitch" => vec![("amount", n(0.0)), ("split", n(0.0))],
        "wave" | "ripple" => vec![("height", n(0.0))],
        "twirl" => vec![("angle", n(0.0))],
        "shake" => vec![("amount", n(0.0)), ("rotation", n(0.0))],
        "luma_key" => vec![("high", n(0.0))],
        "echo" => vec![("decay", n(0.0))],
        "strobe" => vec![("duty", n(1.0))],
        "posterize_time" => vec![("fps", n(60.0))],
        // These always draw something new.
        "threshold" | "tonemap" | "halftone" | "cartoon" | "ascii" | "globe" | "kaleidoscope" | "mirror" | "chroma_key" | "remove_background" => return None,
        _ => panic!("say what leaves {kind} neutral"),
    })
}

#[test]
fn neutral_settings_change_nothing() {
    for d in registry::EFFECTS.iter() {
        let Some(s) = neutral(d.kind) else { continue };
        for input in [scene(W, H), cutout(W, H)] {
            let out = set(&s).go(d.kind, &input);
            assert!(gap(&out, &input) < 2e-4, "{} changed the picture by {}", d.kind, gap(&out, &input));
        }
    }
}

/// Every interesting value of one param.
fn ends(p: &registry::ParamDef) -> Vec<Value> {
    match &p.kind {
        ParamKind::Number { min, max, .. } => vec![n(*min), n(*max), n(min + (max - min) * 0.5), n(0.0f64.clamp(*min, *max))],
        ParamKind::Bool { default } => vec![Value::Bool(!default)],
        ParamKind::Choice { options, .. } => options.iter().map(|o| (*o).into()).collect(),
        ParamKind::Color { .. } => vec!["#ffffff".into(), "#000000".into(), "#80808000".into(), "#ff00ff80".into()],
        ParamKind::Point { .. } => vec![l(&[0.0, 0.0]), l(&[1.0, 1.0]), l(&[-4.0, 7.0])],
        ParamKind::Curve { .. } => vec![l(&[0.0, 1.0, 1.0, 0.0]), l(&[0.0, 0.0, 0.5, 1.0, 0.5001, 0.0, 1.0, 1.0]), l(&[0.3, 0.7, 0.3, 0.2])],
        ParamKind::Text { .. } => vec!["".into(), "{broken".into(), "{\"fps\":24,\"steps\":[[0,0,0,1],[9,9,9,0]]}".into()],
        _ => vec![],
    }
}

fn files() -> Files {
    let lut = Lut {
        title: String::new(),
        size: 2,
        three_d: true,
        min: [0.0; 3],
        max: [1.0; 3],
        data: (0..8).map(|i| [(i & 1) as f32, (i >> 1 & 1) as f32 * 0.5, (i >> 2) as f32]).collect(),
    };
    Files {
        lut: Some(Arc::new(lut)),
        path: Some(Arc::new(CameraPath {
            fps: 24.0,
            steps: (0..60).map(|i| [noise(i, 0, 1) * 0.1, noise(i, 0, 2) * 0.1, noise(i, 0, 3) * 0.2, 1.0 + noise(i, 0, 4) * 0.1]).collect(),
        })),
        subject: Some(Arc::new(cutout(W / 3, H / 3))),
        plate: Some(Arc::new(scene(W, H))),
    }
}

#[test]
fn extremes_stay_sound() {
    let inputs = [(scene(W, H), "scene"), (wild(W, H), "wild"), (Frame::new(W, H), "empty")];
    for d in registry::EFFECTS.iter() {
        let mut cases: Vec<Vec<(&str, Value)>> = vec![vec![]];
        for p in &d.params {
            cases.extend(ends(p).into_iter().map(|v| vec![(p.key, v)]));
        }
        // Everything at its lowest and at its highest together.
        for i in 0..2 {
            cases.push(d.params.iter().filter_map(|p| ends(p).get(i).cloned().map(|v| (p.key, v))).collect());
        }
        for case in cases {
            for (input, name) in &inputs {
                for (margin, hdr, frame) in [(0, false, 30.0), (9, true, 0.0)] {
                    let run = Run { set: case.clone(), files: files(), margin, hdr, frame, ..Default::default() };
                    sound(&run.go(d.kind, input), &format!("{} on {name} with {case:?}, margin {margin}", d.kind));
                }
            }
        }
    }
}

#[test]
fn threads_do_not_matter() {
    let pool = |n| rayon::ThreadPoolBuilder::new().num_threads(n).build().unwrap();
    let (one, many) = (pool(1), pool(5));
    for d in registry::EFFECTS.iter() {
        let input = if d.kind == "outline" { cutout(W, H) } else { scene(W, H) };
        let run = Run { files: files(), ..Default::default() };
        let a = one.install(|| run.go(d.kind, &input));
        let b = many.install(|| run.go(d.kind, &input));
        assert!(gap(&a, &b) == 0.0, "{} depends on the number of threads", d.kind);
    }
}

#[test]
fn mix_and_unknown_kinds() {
    let input = scene(W, H);
    for d in registry::EFFECTS.iter().filter(|d| d.param("mix").is_some()) {
        let run = |mix: f64| Run { set: vec![("mix", n(mix))], files: files(), ..Default::default() }.go(d.kind, &input);
        let (none, half, full) = (run(0.0), run(50.0), run(100.0));
        assert_eq!(gap(&none, &input), 0.0, "{}", d.kind);
        let want = Frame::from_fn(W, H, |x, y| std::array::from_fn(|i| (input.at(x, y)[i] + full.at(x, y)[i]) * 0.5));
        assert!(gap(&half, &want) < 1e-4, "{} mixes wrongly by {}", d.kind, gap(&half, &want));
    }
    let map = ParamMap::default();
    let cx = EffectContext {
        params: Params::new(def("color"), &map, 0.0, FPS),
        scale: 1.0,
        seconds: 0.0,
        frame: 0.0,
        fps: FPS,
        seed: 1,
        hdr: false,
        draft: false,
        margin: 0,
        sources: &Files::default(),
        media: None,
        other: &|_| None,
        backdrop: None,
    };
    assert_eq!(gap(&apply("no such thing", input.clone(), &cx), &input), 0.0);
}

/// A half size preview must look like the full export.
#[test]
fn half_size_looks_the_same() {
    let (w, h) = (640, 360);
    let (big, small) = (scene(w, h), scene(w / 2, h / 2));
    let (big_cut, small_cut) = (cutout(w, h), cutout(w / 2, h / 2));
    for d in registry::EFFECTS.iter() {
        let shaped = matches!(d.kind, "drop_shadow" | "outline" | "reflection" | "matte_choke" | "gaussian_blur");
        // Edge detectors see hard computer edges twice as steep at full size. Those are compared by eye.
        let limit = match d.kind {
            "ascii" | "halftone" => 0.09,
            "edges" | "emboss" | "cartoon" | "vhs" | "old_film" | "glitch" => 0.03,
            // Grain is drawn anew for each size. Only its strength can be compared, further down.
            "film_grain" => 0.03,
            _ => 0.012,
        };
        let extra: Vec<(&str, Value)> = match d.kind {
            "matte_choke" => vec![("amount", n(8.0))],
            "gaussian_blur" => vec![("repeat_edges", Value::Bool(false))],
            _ => vec![],
        };
        let run = |scale: f32, input: &Frame| Run { set: extra.clone(), files: files(), scale, ..Default::default() }.go(d.kind, input);
        let a = run(1.0, if shaped { &big_cut } else { &big }).resized(w / 2, h / 2);
        let b = run(0.5, if shaped { &small_cut } else { &small });
        assert!(mean_gap(&a, &b) < limit, "{} differs by {} between sizes", d.kind, mean_gap(&a, &b));
    }
    for size in [0.8, 1.5, 4.0] {
        let grey = |w, h| Frame::filled(w, h, [0.4, 0.4, 0.4, 1.0]);
        let run = |scale: f32, input: Frame| Run { set: vec![("size", n(size)), ("amount", n(60.0))], scale, ..Default::default() }.go("film_grain", &input);
        let spread = |f: &Frame| (f.pixels().iter().map(|p| (p[1] - 0.4).powi(2)).sum::<f32>() / f.pixels().len() as f32).sqrt();
        let (a, b) = (spread(&run(1.0, grey(w, h)).resized(w / 2, h / 2)), spread(&run(0.5, grey(w / 2, h / 2))));
        assert!((a / b - 1.0).abs() < 0.25, "grain of size {size}: {a} and {b}");
    }
}

#[test]
fn noise_repeats_and_moves() {
    let input = scene(W, H);
    for kind in ["film_grain", "old_film", "vhs", "glitch", "light_leak", "fog", "turbulence", "heat_haze", "shake"] {
        let at = |frame: f64, seed: u32| Run { frame, seed, ..Default::default() }.go(kind, &input);
        assert_eq!(gap(&at(41.0, 7), &at(41.0, 7)), 0.0, "{kind} is not repeatable");
        assert!(gap(&at(41.0, 7), &at(48.0, 7)) > 1e-4, "{kind} stands still");
        assert!(gap(&at(41.0, 7), &at(41.0, 8)) > 1e-4, "{kind} ignores the clip seed");
    }
    for kind in ["glitch", "light_leak", "turbulence", "shake"] {
        let at = |s: f64| set(&[("seed", n(s))]).go(kind, &input);
        assert!(gap(&at(1.0), &at(2.0)) > 1e-4, "{kind} ignores its seed");
        let on = |clip: u32| Run { set: vec![("seed", n(3.0))], seed: clip, ..Default::default() }.go(kind, &input);
        assert_eq!(gap(&on(7), &on(8)), 0.0, "{kind} with a picked seed must look the same on every clip");
    }
}

/// Everything an effect draws outside the layer must fit in the margin it asks for.
#[test]
fn margins_are_wide_enough() {
    for (kind, s) in [
        ("gaussian_blur", vec![("radius", n(20.0)), ("repeat_edges", Value::Bool(false))]),
        ("drop_shadow", vec![("distance", n(14.0)), ("angle", n(0.0)), ("blur", n(10.0)), ("color", "#000000".into())]),
        ("outline", vec![("width", n(9.0))]),
        ("matte_choke", vec![("amount", n(-7.0)), ("feather", n(4.0))]),
        ("corner_pin", vec![("bottom_right", l(&[1.01, 1.01]))]),
    ] {
        let map = values(def(kind), &s);
        let need = margin(kind, &Params::new(def(kind), &map, 0.0, FPS)).ceil() as usize;
        assert!(need > 0, "{kind} asks for no margin");
        let m = need + 12;
        let input = Frame::from_fn(80 + 2 * m, 60 + 2 * m, |x, y| if x >= m && x < m + 80 && y >= m && y < m + 60 { [0.5, 0.5, 0.5, 1.0] } else { [0.0; 4] });
        let out = Run { set: s, margin: m, ..Default::default() }.go(kind, &input);
        let mut grew = false;
        for y in 0..out.height() {
            for x in 0..out.width() {
                let a = out.at(x, y)[3];
                let away = (12i32 - x as i32).max(12 - y as i32).max(x as i32 - (out.width() - 13) as i32).max(y as i32 - (out.height() - 13) as i32);
                assert!(away <= 0 || a < 0.02, "{kind} draws {a} past its margin at {x} {y}");
                grew |= a > 0.02 && (x < m || y < m || x >= m + 80 || y >= m + 60);
            }
        }
        assert!(grew, "{kind} never leaves the layer");
    }
    for d in registry::EFFECTS.iter() {
        let map = d.defaults();
        let m = margin(d.kind, &Params::new(d, &map, 0.0, FPS));
        assert!(m.is_finite() && m >= 0.0);
    }
}

fn flat(c: [f32; 3]) -> Frame {
    Frame::filled(W, H, [c[0], c[1], c[2], 1.0])
}

fn middle(f: &Frame) -> [f32; 3] {
    let p = f.at(f.width() / 2, f.height() / 2);
    [p[0], p[1], p[2]]
}

fn near(a: [f32; 3], b: [f32; 3], e: f32) {
    assert!((0..3).all(|i| (a[i] - b[i]).abs() < e), "{a:?} is not {b:?}");
}

#[test]
fn colour_numbers() {
    let grey = flat([0.5; 3]);
    // One stop doubles linear light.
    let k = 2f32.powf(1.0 / 2.4);
    let up = middle(&set(&[("exposure", n(1.0))]).go("color", &flat([0.3; 3])));
    near(up, [0.3 * k; 3], 0.012);
    let warm = middle(&set(&[("temperature", n(50.0))]).go("color", &grey));
    assert!(warm[0] > warm[2] + 0.02, "{warm:?}");
    let lum = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let none = middle(&set(&[("saturation", n(-100.0))]).go("color", &flat([0.8, 0.4, 0.2])));
    assert!((none[0] - none[1]).abs() < 1e-3 && (none[1] - none[2]).abs() < 1e-3 && (lum(none) - 0.475).abs() < 0.06, "{none:?}");
    near(middle(&set(&[]).go("invert", &flat([0.2, 0.5, 0.9]))), [0.8, 0.5, 0.1], 1e-4);
    near(middle(&set(&[("levels", n(2.0))]).go("posterize", &flat([0.2, 0.6, 0.9]))), [0.0, 1.0, 1.0], 0.02);
    near(middle(&set(&[("red", n(100.0)), ("green", n(0.0)), ("blue", n(0.0))]).go("mono", &flat([0.7, 0.1, 0.2]))), [0.7; 3], 1e-3);
    // A curve goes through its points and stays between them.
    let c = [("master", l(&[0.0, 0.0, 0.25, 0.1, 0.5, 0.6, 1.0, 1.0]))];
    near(middle(&set(&c).go("curves", &flat([0.25; 3]))), [0.1; 3], 0.004);
    near(middle(&set(&c).go("curves", &grey)), [0.6; 3], 0.004);
    let mut last = -1.0;
    for i in 0..=50 {
        let v = middle(&set(&c).go("curves", &flat([i as f32 / 50.0; 3])))[1];
        assert!(v >= last - 1e-5 && v <= 1.001, "the curve turns back at {i}");
        last = v;
    }
    // Only the picked colour changes.
    let q = [("target", "#cc3322".into()), ("hue", n(120.0))];
    let red = middle(&set(&q).go("qualifier", &flat([0.8, 0.2, 0.133])));
    assert!(red[1] > red[0] + 0.2, "{red:?}");
    near(middle(&set(&q).go("qualifier", &flat([0.2, 0.3, 0.8]))), [0.2, 0.3, 0.8], 1e-3);
    // A LUT is read between its points.
    let run = Run { set: vec![("file", "x.cube".into())], files: files(), ..Default::default() };
    near(middle(&run.go("lut", &flat([0.3, 0.6, 0.9]))), [0.3, 0.3, 0.9], 1e-3);
    // Tone mapping keeps order and fits.
    let mut last = 0.0;
    for i in 1..38 {
        let v = middle(&set(&[]).go("tonemap", &flat([i as f32 * 0.05; 3])))[0];
        assert!(v > last && v <= 1.0001, "{v} after {last}");
        last = v;
    }
}

#[test]
fn matching_moves_a_shot_to_its_reference() {
    let shot = scene(160, 90);
    let look = Frame::from_fn(160, 90, |x, y| {
        let p = shot.at(x, y);
        [p[0] * 0.8 + 0.1, p[1] * 0.7 + 0.05, p[2] * 0.6 + 0.02, 1.0]
    });
    let out = set(&[("data", match_data(&shot, &look).into())]).go("match", &shot);
    assert!(mean_gap(&out, &look) < mean_gap(&shot, &look) * 0.35, "{} from {}", mean_gap(&out, &look), mean_gap(&shot, &look));
}

#[test]
fn neighbouring_grades_share_a_pass() {
    let input = scene(W, H);
    let files = Files::default();
    let (a, b, c) =
        (values(def("color"), &[("exposure", n(0.7))]), values(def("tint"), &[("mix", n(40.0))]), values(def("gaussian_blur"), &[("radius", n(6.0))]));
    let cx = |d: &'static Def, m| EffectContext {
        params: Params::new(d, m, 0.0, FPS),
        scale: 1.0,
        seconds: 0.0,
        frame: 0.0,
        fps: FPS,
        seed: 1,
        hdr: false,
        draft: false,
        margin: 0,
        sources: &files,
        media: None,
        other: &|_| None,
        backdrop: None,
    };
    let stack =
        || [("color", cx(def("color"), &a)), ("tint", cx(def("tint"), &b)), ("gaussian_blur", cx(def("gaussian_blur"), &c)), ("color", cx(def("color"), &a))];
    let mut one = input.clone();
    for (k, cx) in &stack() {
        one = apply(k, one, cx);
    }
    assert!(gap(&apply_all(&stack(), input), &one) < 1e-4);
    assert!(effects::is_color("curves") && !effects::is_color("glow"));
}

#[test]
fn a_baked_grade_matches_the_exact_one() {
    // Large pictures go through a table and small ones do not. Both hold the same colours here, with some light above white.
    let side = 48;
    let pick = |i: usize| {
        let k = |m: usize| (i * m % 997) as f32 / 996.0;
        let near = k(331) * 0.35;
        // Mostly the mild colours of real pictures, with a share of extreme ones.
        if i % 5 == 0 { [k(619), k(757), k(883), 1.0] } else { [k(619) * 0.65 + near, k(619) * 0.65 + k(757) * 0.35, k(619) * 0.65 + k(883) * 0.35, 1.0] }
    };
    let small = Frame::from_fn(side, side, |x, y| if y == 0 { [1.4, 1.1, 0.7, 1.0] } else { pick(y * side + x) });
    let large = Frame::from_fn(side * 20, side * 20, |x, y| small.at(x % side, y % side));
    let files = Files::default();
    let color =
        [("temperature", n(25.0)), ("contrast", n(30.0)), ("highlights", n(-40.0)), ("shadows", n(30.0)), ("saturation", n(20.0)), ("vibrance", n(25.0))];
    let (a, b) = (values(def("color"), &color), values(def("curves"), &[("master", l(&[0.0, 0.03, 0.3, 0.24, 0.7, 0.8, 1.0, 0.97]))]));
    let cx = |d: &'static Def, m| EffectContext {
        params: Params::new(d, m, 0.0, FPS),
        scale: 1.0,
        seconds: 0.0,
        frame: 0.0,
        fps: FPS,
        seed: 1,
        hdr: false,
        draft: false,
        margin: 0,
        sources: &files,
        media: None,
        other: &|_| None,
        backdrop: None,
    };
    let stack = || [("color", cx(def("color"), &a)), ("curves", cx(def("curves"), &b))];
    let (exact, baked) = (apply_all(&stack(), small.clone()), apply_all(&stack(), large));
    let (mut sum, mut most) = (0.0f64, 0.0f32);
    for y in 0..side {
        for x in 0..side {
            for c in 0..3 {
                let d = (exact.at(x, y)[c] - baked.at(x + side * 7, y + side * 11)[c]).abs();
                sum += d as f64;
                most = most.max(d);
                assert!(y > 0 || d < 1e-5, "light above white must not go through the table");
            }
        }
    }
    let mean = sum / (side * side * 3) as f64;
    assert!(mean < 0.001 && most < 0.02, "mean {mean}, most {most}");
}

#[test]
fn blur_is_a_true_bell() {
    // Narrow blurs run directly and wide ones on a smaller copy. Both must match the formula, wherever the dot is.
    for (radius, off) in [(3.0f64, 0usize), (9.0, 1), (10.0, 0), (10.0, 1), (60.0, 0), (60.0, 5), (60.0, 9)] {
        let sigma = radius as f32 * 0.5;
        let size = (sigma * 8.0) as usize | 1;
        let mid = size / 2 + off;
        let mut dot = Frame::new(size, size);
        dot.pixels_mut()[mid * size + mid] = [1.0; 4];
        let out = set(&[("radius", n(radius)), ("repeat_edges", Value::Bool(false))]).go("gaussian_blur", &dot);
        let top = 1.0 / (std::f32::consts::TAU * sigma * sigma);
        for y in 0..size {
            for x in 0..size {
                let (dx, dy) = (x.abs_diff(mid) as f32, y.abs_diff(mid) as f32);
                let want = top * (-(dx * dx + dy * dy) / (2.0 * sigma * sigma)).exp();
                let v = out.at(x, y)[3];
                assert!((v - want).abs() < top * 0.055, "radius {radius}, moved {off}: {v} for {want} at {dx}, {dy} from the dot, top {top}");
            }
        }
        let sum: f32 = out.pixels().iter().map(|p| p[3]).sum();
        assert!((sum - 1.0).abs() < 0.01, "radius {radius} lost light: {sum}");
    }
    let flat = Frame::filled(77, 53, [0.4, 0.5, 0.6, 1.0]);
    for radius in [9.0, 40.0, 300.0] {
        assert!(gap(&set(&[("radius", n(radius))]).go("gaussian_blur", &flat), &flat) < 1e-5, "radius {radius} changes a flat picture");
    }
}

#[test]
fn green_screen_keys_cleanly() {
    let green = [0.05f32, 0.69, 0.25];
    let skin = [0.82f32, 0.6, 0.5];
    let (w, h) = (160, 90);
    let a = |x: usize| ((x as f32 - 78.0) / 4.0).clamp(0.0, 1.0);
    let input = Frame::from_fn(w, h, |x, y| {
        let k = a(x);
        // An uneven screen with noise.
        let shade = 0.8 + 0.25 * y as f32 / h as f32 + (noise(x, y, 1) - 0.5) * 0.03;
        std::array::from_fn(|i| if i == 3 { 1.0 } else { green[i] * shade * (1.0 - k) + skin[i] * k })
    });
    let out = set(&[("color", "#0db040".into())]).go("chroma_key", &input);
    for y in 0..h {
        for x in 0..w {
            let p = out.at(x, y);
            if x < 74 {
                assert!(p[3] < 0.004, "the screen shows at {x} {y}: {p:?}");
            }
            if x > 86 {
                assert!(p[3] > 0.996, "a hole at {x} {y}: {p:?}");
                near([p[0], p[1], p[2]], skin, 0.03);
            }
            assert!(p[1] <= p[0].max(p[2]) + 0.01, "green is left at {x} {y}: {p:?}");
        }
    }
    let edge: f32 = (74..86).map(|x| (out.at(x, 40)[3] - a(x)).abs()).sum::<f32>() / 12.0;
    assert!(edge < 0.2, "the edge is off by {edge}");
    let matte = set(&[("color", "#0db040".into()), ("show_matte", Value::Bool(true))]).go("chroma_key", &input);
    assert!(matte.at(20, 20)[0] < 0.01 && matte.at(130, 20)[0] > 0.99 && matte.at(20, 20)[3] == 1.0);
}

#[test]
fn other_keys() {
    let ramp = Frame::from_fn(W, H, |x, _| [x as f32 / W as f32; 4].map(|v| v.min(1.0))).resized(W, H);
    let ramp = Frame::from_fn(W, H, |x, y| [ramp.at(x, y)[0], ramp.at(x, y)[0], ramp.at(x, y)[0], 1.0]);
    let s = [("low", n(0.2)), ("high", n(0.4))];
    let out = set(&s).go("luma_key", &ramp);
    assert!(out.at(10, 5)[3] == 0.0 && out.at(35, 5)[3] == 1.0);
    let mut s = s.to_vec();
    s.push(("invert", Value::Bool(true)));
    let out = set(&s).go("luma_key", &ramp);
    assert!(out.at(10, 5)[3] == 1.0 && out.at(35, 5)[3] == 0.0);

    let plate = scene(W, H);
    let mut shot = plate.clone();
    for y in 15..35 {
        for x in 25..50 {
            shot.pixels_mut()[y * W + x] = [0.1, 0.9, 0.9, 1.0];
        }
    }
    let run = Run { set: vec![("plate", "plate.png".into())], files: Files { plate: Some(Arc::new(plate)), ..Default::default() }, ..Default::default() };
    let out = run.go("difference_key", &shot);
    assert!(out.at(37, 25)[3] > 0.99 && out.at(5, 5)[3] < 0.01 && out.at(65, 40)[3] < 0.01);

    let subject = Frame::from_fn(W, H, |x, _| if x < W / 2 { [1.0; 4] } else { [0.0; 4] });
    let files = || Files { subject: Some(Arc::new(subject.clone())), ..Default::default() };
    let get = |output: &str| Run { set: vec![("output", output.into())], files: files(), ..Default::default() }.go("remove_background", &scene(W, H));
    assert!(get("subject").at(10, 20)[3] > 0.99 && get("subject").at(60, 20)[3] < 0.01);
    assert!(get("background").at(10, 20)[3] < 0.01 && get("background").at(60, 20)[3] > 0.99);
    assert!(get("matte").at(10, 20)[0] > 0.99 && get("matte").at(60, 20)[0] < 0.01);
    assert!(gap(&Frame::filled(1, 1, get("blur").at(10, 20)), &Frame::filled(1, 1, scene(W, H).at(10, 20))) < 0.01);

    let ball = Frame::from_fn(96, 96, |x, y| [(20.5 - (x as f32 - 47.5).hypot(y as f32 - 47.5)).clamp(0.0, 1.0); 4]);
    let area = |f: &Frame| f.pixels().iter().map(|p| p[3]).sum::<f32>();
    let choke = |v: f64| area(&set(&[("amount", n(v))]).go("matte_choke", &ball));
    let r = (area(&ball) / std::f32::consts::PI).sqrt();
    for v in [-6.0, -2.5, 3.0, 9.0] {
        let got = (choke(v) / std::f32::consts::PI).sqrt();
        assert!((got - (r - v as f32)).abs() < 0.7, "choke {v}: radius {got} from {r}");
    }
}

#[test]
fn geometry_lands_where_it_should() {
    // The pinned corners receive the corners of the picture.
    let (w, h) = (200, 100);
    let marks = Frame::from_fn(w, h, |x, y| match (x < 100, y < 50) {
        (true, true) => [1.0, 0.0, 0.0, 1.0],
        (false, true) => [0.0, 1.0, 0.0, 1.0],
        (false, false) => [0.0, 0.0, 1.0, 1.0],
        _ => [1.0, 1.0, 1.0, 1.0],
    });
    let q = [("top_left", l(&[0.2, 0.1])), ("top_right", l(&[0.9, 0.3])), ("bottom_right", l(&[0.8, 0.9])), ("bottom_left", l(&[0.1, 0.8]))];
    let out = set(&q).go("corner_pin", &marks);
    assert!(out.at(46, 16)[0] > 0.9 && out.at(174, 34)[1] > 0.9 && out.at(155, 84)[2] > 0.9 && out.at(26, 76)[2] > 0.9);
    assert!(out.at(5, 5)[3] == 0.0 && out.at(195, 95)[3] == 0.0 && out.at(100, 50)[3] == 1.0);

    let out = set(&[]).go("mirror", &marks);
    assert_eq!(out.at(199, 10), out.at(0, 10));
    let out = set(&[("side", "bottom".into())]).go("mirror", &marks);
    assert_eq!(out.at(30, 0), marks.at(30, 99));

    // A full frame stays full through every distortion.
    for kind in [
        "wave",
        "ripple",
        "turbulence",
        "heat_haze",
        "bulge",
        "twirl",
        "fisheye",
        "kaleidoscope",
        "mirror",
        "shake",
        "punch_zoom",
        "glitch",
        "chromatic",
        "radial_blur",
        "stabilize",
        "old_film",
    ] {
        for frame in [3.0, 17.0, 40.0] {
            let out = Run { files: files(), frame, ..Default::default() }.go(kind, &scene(W, H));
            assert!(out.pixels().iter().all(|p| p[3] > 0.999), "{kind} leaves a hole");
        }
    }
}

#[test]
fn stabilising_undoes_the_shake() {
    let (w, h) = (320usize, 180usize);
    let look = |x: f32, y: f32| {
        let v = |k: f32| 0.5 + 0.2 * (x * 0.09 * k).sin() + 0.2 * (y * 0.11 + x * 0.02 * k).cos();
        [v(1.0), v(1.3), v(0.7), 1.0]
    };
    // Shift in widths, then rotation and scale, added up from the first frame.
    let path: Vec<[f32; 4]> = (0..80)
        .map(|i| [(noise(i, 0, 1) - 0.5) * 0.03, (noise(i, 0, 2) - 0.5) * 0.02, (noise(i, 0, 3) - 0.5) * 0.03, 1.0 + (noise(i, 0, 4) - 0.5) * 0.02])
        .collect();
    let shot = |i: usize| {
        let m = path[i];
        let (s, c) = (-m[2]).sin_cos();
        Frame::from_fn(w, h, |x, y| {
            let (u, v) = ((x as f32 + 0.5 - w as f32 / 2.0) - m[0] * w as f32, (y as f32 + 0.5 - h as f32 / 2.0) - m[1] * w as f32);
            look((u * c - v * s) / m[3], (u * s + v * c) / m[3])
        })
    };
    let files = || Files { path: Some(Arc::new(CameraPath { fps: FPS, steps: path.clone() })), ..Default::default() };
    let steady = |i: usize| {
        Run { set: vec![("smoothness", n(100.0)), ("zoom", n(15.0))], files: files(), frame: i as f64, ..Default::default() }.go("stabilize", &shot(i))
    };
    let inner = |f: &Frame| Frame::from_fn(w / 2, h / 2, |x, y| f.at(x + w / 4, y + h / 4));
    let (mut before, mut after) = (0.0, 0.0);
    for i in 36..44 {
        before += mean_gap(&inner(&shot(i)), &inner(&shot(i + 1)));
        after += mean_gap(&inner(&steady(i)), &inner(&steady(i + 1)));
    }
    assert!(after < before * 0.12, "movement {after} from {before}");
}

#[test]
fn time_effects_read_other_frames() {
    let shots: Vec<Arc<Frame>> = (0..40).map(|i| Arc::new(Frame::filled(W, H, [i as f32 / 40.0, 0.5, 0.5, 1.0]))).collect();
    let other = |f: f64| usize::try_from(f as i64).ok().and_then(|i| shots.get(i)).cloned();
    let run = |s: &[(&'static str, Value)], kind: &str, i: usize| {
        Run { set: s.to_vec(), frame: i as f64, others: Some(&other), ..Default::default() }.go(kind, &shots[i])
    };
    assert_eq!(run(&[("fps", n(6.0))], "posterize_time", 22).at(3, 3)[0], 20.0 / 40.0);
    let lighten = run(&[("mode", "lighten".into()), ("decay", n(1.0))], "echo", 20).at(3, 3)[0];
    assert!((lighten - 0.5).abs() < 1e-3);
    let trail = run(&[("decay", n(0.9))], "echo", 20).at(3, 3)[0];
    assert!(trail < 0.499 && trail > 0.2, "{trail}");
    // No earlier frames at the start of a clip.
    assert!((run(&[], "echo", 0).at(3, 3)[0] - 0.0).abs() < 1e-4);

    let flicker: Vec<Arc<Frame>> = (0..60)
        .map(|i| {
            let mut f = scene(W, H);
            let k = 1.0 + (noise(i, 0, 9) - 0.5) * 0.3;
            f.map(|p| [p[0] * k, p[1] * k, p[2] * k, p[3]]);
            Arc::new(f)
        })
        .collect();
    let other = |f: f64| usize::try_from(f as i64).ok().and_then(|i| flicker.get(i)).cloned();
    let light = |f: &Frame| f.pixels().iter().map(|p| p[1]).sum::<f32>() / (W * H) as f32;
    let spread = |v: &[f32]| v.windows(2).map(|w| (w[0] - w[1]).abs()).sum::<f32>();
    let before: Vec<f32> = (20..40).map(|i| light(&flicker[i])).collect();
    let after: Vec<f32> = (20..40)
        .map(|i| light(&Run { set: vec![("amount", n(100.0))], frame: i as f64, others: Some(&other), ..Default::default() }.go("deflicker", &flicker[i])))
        .collect();
    assert!(spread(&after) < spread(&before) * 0.35, "{} from {}", spread(&after), spread(&before));
}

#[test]
fn denoising_cleans_and_keeps_edges() {
    let (w, h) = (240, 136);
    let clean = scene(w, h);
    let shot = |k: u32| {
        Arc::new(Frame::from_fn(w, h, |x, y| {
            let p = clean.at(x, y);
            [p[0] + (noise(x, y, k) - 0.5) * 0.12, p[1] + (noise(x, y, k + 100) - 0.5) * 0.12, p[2] + (noise(x, y, k + 200) - 0.5) * 0.12, 1.0]
        }))
    };
    let shots: Vec<_> = (0..9).map(shot).collect();
    let other = |f: f64| usize::try_from(f as i64).ok().and_then(|i| shots.get(i)).cloned();
    let error = |f: &Frame| mean_gap(f, &clean);
    let run = |s: &[(&'static str, Value)]| error(&Run { set: s.to_vec(), frame: 4.0, others: Some(&other), ..Default::default() }.go("denoise", &shots[4]));
    let before = error(&shots[4]);
    let (space, time) = (run(&[("luma", n(50.0)), ("chroma", n(60.0))]), run(&[("luma", n(50.0)), ("chroma", n(60.0)), ("temporal", n(100.0))]));
    assert!(space < before * 0.45, "{space} from {before}");
    assert!(time <= space, "{time} with other frames, {space} without");
    let only = run(&[("luma", n(0.0)), ("chroma", n(0.0)), ("temporal", n(100.0))]);
    assert!(only < before * 0.62, "{only} from {before}");
}
