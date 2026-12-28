//! Text and drawn content.
//!
//! `VV_SHEETS=/some/folder cargo test -p vv-render --test generators sheets -- --ignored` writes contact sheets to look at.

use serde_json::{Value as Json, json};
use std::collections::BTreeMap;
use std::sync::Arc;
use vv_core::registry::{self, GENERATORS, ParamKind, TEXT_ANIMATIONS};
use vv_core::{ColorMode, MediaItem, Param, ParamMap, Project, Value, Word};
use vv_frame::Frame;
use vv_render::generators::{self, GeneratorContext};
use vv_render::{Lut, Params, Sources};

struct Sound;

impl Sources for Sound {
    fn picture(&self, _: &MediaItem, _: f64, _: (usize, usize), _: ColorMode) -> Option<Arc<Frame>> {
        None
    }

    fn lut(&self, _: &str) -> Option<Arc<Lut>> {
        None
    }

    /// A made up beat with a falling top end.
    fn spectrum(&self, _: &Project, _: u64, seconds: f64, bands: usize) -> Vec<f32> {
        (0..bands)
            .map(|i| {
                let x = i as f64 / bands as f64;
                let beat = (-(seconds * 2.0).fract() * 4.0).exp();
                let v = (1.0 - x).powf(1.4) * (0.35 + 0.6 * beat) * (0.65 + 0.35 * (x * 31.0 + seconds * 9.0).sin())
                    + 0.12 * (x * 70.0 - seconds * 17.0).sin().abs() * (1.0 - x);
                v.clamp(0.0, 1.0) as f32
            })
            .collect()
    }
}

fn params(v: &Json) -> ParamMap {
    let mut out = BTreeMap::new();
    for (k, v) in v.as_object().into_iter().flatten() {
        let v = match v {
            Json::String(s) => Value::from(s.as_str()),
            Json::Bool(b) => Value::from(*b),
            Json::Array(a) => Value::from([a[0].as_f64().unwrap(), a[1].as_f64().unwrap()]),
            v => Value::from(v.as_f64().unwrap()),
        };
        out.insert(k.clone(), Param::from(v));
    }
    out
}

struct Shot {
    size: (f64, f64),
    scale: f32,
    frame: f64,
    duration: f64,
    draft: bool,
    words: Vec<Word>,
}

impl Shot {
    fn at(frame: f64, scale: f32) -> Shot {
        Shot { size: (1920.0, 1080.0), scale, frame, duration: 120.0, draft: false, words: vec![] }
    }

    fn with<R>(&self, kind: &str, p: &Json, f: impl FnOnce(&GeneratorContext) -> R) -> R {
        let project = Project::new("Test");
        let map = params(p);
        let def = registry::generator(kind).unwrap();
        let seconds = self.frame / 30.0;
        f(&GeneratorContext {
            params: Params::new(def, &map, self.frame, 30.0),
            scale: self.scale,
            seconds,
            frame: self.frame,
            fps: 30.0,
            duration: self.duration,
            seed: 5,
            draft: self.draft,
            sources: &Sound,
            project: &project,
            sequence: project.active_sequence,
            sequence_seconds: seconds,
            words: &self.words,
        })
    }

    fn pixels(&self) -> (usize, usize) {
        ((self.size.0 * self.scale as f64).round() as usize, (self.size.1 * self.scale as f64).round() as usize)
    }

    fn draw(&self, kind: &str, p: &Json) -> Frame {
        let (w, h) = self.pixels();
        self.with(kind, p, |cx| generators::draw(kind, w, h, cx))
    }

    fn bounds(&self, kind: &str, p: &Json) -> Option<[f64; 4]> {
        self.with(kind, p, |cx| generators::bounds(kind, cx, self.size.0, self.size.1))
    }
}

fn speech(text: &str, each: f64) -> Vec<Word> {
    text.split_whitespace()
        .enumerate()
        .map(|(i, w)| Word { text: w.into(), start: i as f64 * each, end: (i as f64 + 0.92) * each, confidence: 1.0, speaker: String::new() })
        .collect()
}

fn ink(f: &Frame) -> f64 {
    f.pixels().iter().map(|p| p[3] as f64).sum()
}

fn valid(f: &Frame, what: &str) {
    for p in f.pixels() {
        assert!(p.iter().all(|v| v.is_finite()), "{what} has a broken pixel");
        assert!((0.0..=1.0005).contains(&p[3]), "{what} alpha {}", p[3]);
        assert!(p[..3].iter().all(|v| *v >= -0.01), "{what} {p:?}");
    }
}

fn far(a: &Frame, b: &Frame) -> f64 {
    assert_eq!(a.size(), b.size());
    a.pixels().iter().zip(b.pixels()).map(|(a, b)| (0..4).map(|i| (a[i] - b[i]).abs() as f64).sum::<f64>()).sum::<f64>() / (a.pixels().len() * 4) as f64
}

/// The box around everything drawn, in sequence pixels from the middle.
fn drawn(f: &Frame, scale: f64) -> [f64; 4] {
    let (w, h) = f.size();
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for y in 0..h {
        for x in 0..w {
            if f.at(x, y)[3] > 0.05 {
                b = [b[0].min(x as f64), b[1].min(y as f64), b[2].max(x as f64 + 1.0), b[3].max(y as f64 + 1.0)];
            }
        }
    }
    let (mx, my) = (w as f64 / 2.0, h as f64 / 2.0);
    [(b[0] - mx) / scale, (b[1] - my) / scale, (b[2] - mx) / scale, (b[3] - my) / scale]
}

#[test]
fn every_generator_draws() {
    for d in GENERATORS.iter() {
        let mut s = Shot::at(45.0, 0.25);
        s.words = speech("One two three four", 0.5);
        let f = s.draw(d.kind, &json!({}));
        valid(&f, d.kind);
        assert!(ink(&f) > 20.0, "{} is empty", d.kind);
        assert!(far(&f, &s.draw(d.kind, &json!({}))) == 0.0, "{} is not repeatable", d.kind);
    }
}

/// The part of an animation that stands still looks like a plain title.
#[test]
fn text_animations_start_apart_and_come_to_rest() {
    let plain = Shot::at(60.0, 0.2).draw("title", &json!({"text": "Two words\nand more", "size": 200}));
    let mut n = 0;
    for a in &TEXT_ANIMATIONS[1..] {
        for by in ["char", "word", "line", "all"] {
            let order = ["forward", "backward", "center", "edges", "random"][n % 5];
            n += 1;
            let p = json!({"text": "Two words\nand more", "size": 200, "anim_in": a, "anim_out": a, "anim_by": by, "anim_order": order});
            let what = format!("{a} by {by} {order}");
            let shot = |f: f64| Shot::at(f, 0.2).draw("title", &p);
            let moving: Vec<Frame> = [0.0, 6.0, 15.0, 108.0, 117.0].map(shot).into();
            for f in &moving {
                valid(f, &what);
            }
            assert!(far(&moving[0], &plain) > 1e-4, "{what} starts at rest");
            assert!(far(&moving[4], &plain) > 1e-4, "{what} never leaves");
            if *a != "wave" {
                // The caret of the typewriter blinks for three seconds after the last letter.
                let rest = Shot { duration: 400.0, ..Shot::at(if *a == "typewriter" { 200.0 } else { 60.0 }, 0.2) }.draw("title", &p);
                assert!(far(&rest, &plain) < 1e-5, "{what} does not come to rest");
            }
            // The same frame again, after others.
            assert!(far(&shot(6.0), &moving[1]) == 0.0, "{what} is not repeatable");
        }
    }
}

#[test]
fn every_order_shows_letters_in_turn() {
    // Which third of the line has the most ink shortly after the start.
    let share = |order: &str| {
        let f = Shot::at(9.0, 0.25)
            .draw("title", &json!({"text": "ooooooooo", "size": 200, "anim_in": "fade", "anim_order": order, "anim_overlap": 0, "anim_in_time": 27}));
        let w = f.width();
        let mut s = [0.0f32; 3];
        for y in 0..f.height() {
            for (x, p) in f.row(y).iter().enumerate() {
                let q = (x as f32 / w as f32 - 0.5) * 1920.0 / 380.0;
                s[if q < -1.0 / 1.5 {
                    0
                } else if q > 1.0 / 1.5 {
                    2
                } else {
                    1
                }] += p[3];
            }
        }
        s
    };
    let [a, b, c] = share("forward");
    assert!(a > b && b >= c, "forward {a} {b} {c}");
    let [a, b, c] = share("backward");
    assert!(c > b && b >= a, "backward {a} {b} {c}");
    let [a, b, c] = share("center");
    assert!(b > a * 2.0 && b > c * 2.0, "center {a} {b} {c}");
    let [a, b, c] = share("edges");
    assert!(a > b && c > b, "edges {a} {b} {c}");
}

#[test]
fn text_and_shapes_fill_their_bounds() {
    // Kind, settings, and how far ink may stay inside the box as a share of the text size or in pixels.
    let list = [
        ("title", json!({"text": "Hxgp", "size": 200}), 70.0),
        ("title", json!({"text": "Left\nand longer", "size": 160, "align": "left"}), 60.0),
        ("title", json!({"text": "Boxed", "size": 160, "box_color": "#ff0000", "box_padding": 40}), 1.5),
        ("title", json!({"text": "Held", "size": 160, "align": "left", "hold": "edge"}), 60.0),
        ("counter", json!({"to": 1234, "size": 200}), 70.0),
        ("counter", json!({"to": 1234, "size": 200, "align": "right", "hold": "edge"}), 70.0),
        ("rectangle", json!({"size": [600, 300]}), 1.5),
        ("rectangle", json!({"size": [600, 300], "stroke": 20}), 21.5),
        ("ellipse", json!({"size": [500, 300]}), 2.5),
        ("path", json!({"path": "M-100,-50 L200,-50 L200,150 Z", "color": "#ffffff", "stroke": 0}), 1.5),
        ("frame", json!({"size": [800, 500]}), 1.5),
    ];
    for (kind, p, room) in &list {
        let s = Shot::at(60.0, 0.5);
        let b = s.bounds(kind, p).unwrap();
        let d = drawn(&s.draw(kind, p), 0.5);
        let b = [b[0], b[1], b[0] + b[2], b[1] + b[3]];
        // Shadows of devices are allowed to reach out.
        let out = if *kind == "frame" { 90.0 } else { 3.0 };
        for i in 0..4 {
            let inside = if i < 2 { d[i] - b[i] } else { b[i] - d[i] };
            assert!((-out..=*room).contains(&inside), "{kind} {p} side {i}: bounds {b:?}, drawn {d:?}");
        }
    }
    assert!(Shot::at(0.0, 1.0).bounds("mesh", &json!({})).is_none());
}

#[test]
fn previews_match_exports() {
    let half = |f: &Frame| {
        Frame::from_fn(f.width() / 2, f.height() / 2, |x, y| {
            let mut o = [0.0; 4];
            for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let p = f.at(x * 2 + i, y * 2 + j);
                (0..4).for_each(|c| o[c] += p[c] * 0.25);
            }
            o
        })
    };
    let words = speech("One two three four five six", 0.4);
    for (kind, p, most) in [
        ("title", json!({"text": "Same size", "size": 200, "stroke": 8, "shadow_blur": 30, "box_color": "#2244ff"}), 0.003),
        ("title", json!({"text": "Same size", "size": 200, "anim_in": "blur", "anim_in_time": 60}), 0.003),
        ("title", json!({"text": "Same size", "size": 200, "anim_in": "zoom_blur", "anim_in_time": 90}), 0.004),
        ("title", json!({"text": "Same size", "size": 200, "anim_in": "flip", "anim_in_time": 90}), 0.003),
        ("caption", json!({"highlight": "box", "size": 90, "max_words": 4}), 0.003),
        ("counter", json!({"to": 5000, "progress": 0.4}), 0.003),
        ("mesh", json!({"grain": 0}), 0.01),
        ("noise", json!({}), 0.02),
        ("grid", json!({"style": "perspective", "color": "#ffffff"}), 0.02),
        ("ellipse", json!({"stroke": 20, "trim": 0.7}), 0.003),
        ("line", json!({"arrow": true, "bend": [0, -100]}), 0.003),
        ("chart", json!({}), 0.003),
        ("waveform", json!({}), 0.003),
        ("frame", json!({}), 0.004),
        ("particles", json!({"preset": "confetti"}), 0.01),
        ("particles", json!({"preset": "smoke"}), 0.01),
    ] {
        let shot = |scale| Shot { words: words.clone(), ..Shot::at(30.0, scale) };
        let d = far(&half(&shot(0.5).draw(kind, &p)), &shot(0.25).draw(kind, &p));
        assert!(d < most, "{kind} {p} differs by {d}");
    }
}

#[test]
fn captions_stay_inside_and_follow_the_words() {
    let text = "Extraordinarily complicated internationalisation requirements should never leave the picture";
    for size in [(1920.0, 1080.0), (1080.0, 1920.0), (600.0, 600.0)] {
        for (highlight, px) in [("none", 54), ("word", 120), ("box", 200), ("pop", 160), ("underline", 90)] {
            for place in [[0.5, 0.86], [0.0, 0.0], [1.0, 1.0]] {
                let s = Shot { size, words: speech(text, 0.3), ..Shot::at(20.0, 0.25) };
                let f = s.draw("caption", &json!({"highlight": highlight, "size": px, "stroke": 6, "place": place, "box_color": "#000000a0"}));
                valid(&f, highlight);
                assert!(ink(&f) > 10.0);
                let (w, h) = f.size();
                let edge = (0..w).map(|x| f.at(x, 0)[3].max(f.at(x, h - 1)[3])).chain((0..h).map(|y| f.at(0, y)[3].max(f.at(w - 1, y)[3]))).fold(0.0, f32::max);
                assert!(edge < 0.02, "{highlight} {px} at {place:?} touches the edge of {size:?}");
            }
        }
    }
    // Yellow reaches the right side of an Arabic line first and the left side of an English one.
    for (text, right) in [("هذا نص عربي للترجمة", true), ("this is an english text", false)] {
        let s = Shot { words: speech(text, 0.5), ..Shot::at(20.0, 0.25) };
        let f = s.draw("caption", &json!({"highlight": "karaoke", "size": 90}));
        let (mut at, mut sum) = (0.0, 0.0);
        for y in 0..f.height() {
            for (x, p) in f.row(y).iter().enumerate() {
                let yellow = (p[3] * 0.9 - p[2]).max(0.0) as f64;
                at += yellow * (x as f64 / f.width() as f64 - 0.5);
                sum += yellow;
            }
        }
        assert!(sum > 5.0 && (at / sum > 0.0) == right, "{text}: {}", at / sum);
    }
    // Only the current group of words is on screen.
    let draw = |frame: f64, max: i32| Shot { words: speech("one two three four", 0.5), ..Shot::at(frame, 0.25) }.draw("caption", &json!({"max_words": max}));
    assert!(ink(&draw(10.0, 2)) < ink(&draw(10.0, 0)) * 0.7);
    assert!(far(&draw(10.0, 2), &draw(40.0, 2)) > 1e-3);
}

#[test]
fn numbers_may_be_wider_than_their_chart() {
    for style in ["line", "area", "bars", "ring"] {
        let f = Shot::at(60.0, 0.25).draw("chart", &json!({"style": style, "values": "$1250000, $3400000", "size": [100, 400]}));
        valid(&f, style);
        assert!(ink(&f) > 5.0, "{style} is empty");
    }
}

#[test]
fn odd_settings_do_no_harm() {
    let words = speech("Some words here", 0.3);
    for d in GENERATORS.iter() {
        let shot = Shot { words: words.clone(), ..Shot::at(11.0, 0.05) };
        for p in &d.params {
            let tries: Vec<Json> = match &p.kind {
                ParamKind::Number { min, max, .. } => vec![json!(min), json!(max)],
                ParamKind::Point { .. } => vec![json!([0, 0]), json!([-5000, 5000]), json!([1, 90000])],
                ParamKind::Bool { default } => vec![json!(!default)],
                ParamKind::Choice { options, .. } => options.iter().map(|o| json!(o)).collect(),
                ParamKind::Text { .. } | ParamKind::Color { .. } => {
                    ["", " \n\n ", "nonsense", "-3, x, 5%", "M0,0 L", "\u{202e}abc\u{0}\u{ad}", "#12"].map(|s| json!(s)).into()
                }
                _ => vec![],
            };
            for v in tries {
                let mut set = json!({});
                set[p.key] = v;
                let what = format!("{} {set}", d.kind);
                valid(&shot.draw(d.kind, &set), &what);
                if let Some(b) = shot.bounds(d.kind, &set) {
                    assert!(b.iter().all(|v| v.is_finite()) && b[2] >= 0.0 && b[3] >= 0.0, "{what} {b:?}");
                }
            }
        }
    }
    // Frames of any size, before the start and after the end.
    for frame in [-50.0, 0.0, 1e6] {
        for d in GENERATORS.iter() {
            valid(&Shot { size: (1.0, 1.0), ..Shot::at(frame, 1.0) }.draw(d.kind, &json!({})), d.kind);
            valid(&Shot { size: (3.0, 700.0), ..Shot::at(frame, 0.1) }.draw(d.kind, &json!({})), d.kind);
        }
    }
}

#[test]
fn particles_draw_any_frame_on_its_own() {
    for preset in ["dust", "snow", "rain", "embers", "sparks", "confetti", "bubbles", "magic", "smoke", "explosion"] {
        let p = json!({"preset": preset});
        let at = |f: f64| Shot::at(f, 0.2).draw("particles", &p);
        let first = at(20.0);
        valid(&first, preset);
        assert!(ink(&first) > 5.0, "{preset} is empty");
        assert!(far(&first, &at(21.0)) > 0.0, "{preset} stands still");
        assert!(far(&first, &at(20.0)) == 0.0, "{preset} is not repeatable");
        // Frames far from the start cost and look the same.
        if preset != "explosion" {
            assert!(ink(&at(100_000.0)) > 5.0, "{preset} runs dry");
        }
    }
}

#[test]
fn a_release_at_once_empties() {
    let p = json!({"preset": "confetti", "release": "once", "life": 2, "rate": 200});
    let at = |f: f64| ink(&Shot::at(f, 0.2).draw("particles", &p));
    assert!(at(6.0) > 5.0 && at(200.0) == 0.0, "{} then {}", at(6.0), at(200.0));
}

#[test]
fn a_held_edge_does_not_move() {
    let s = Shot::at(60.0, 0.5);
    let side = |text: &str, align: &str| s.bounds("title", &json!({"text": text, "size": 100, "align": align, "hold": "edge"})).unwrap();
    for text in ["I", "Much longer"] {
        assert!(side(text, "left")[0].abs() < 0.01);
        let r = side(text, "right");
        assert!((r[0] + r[2]).abs() < 0.01);
    }
}

#[test]
fn own_families_come_first_and_work() {
    let all = vv_render::text::families();
    assert_eq!(&all[..registry::FONTS.len()], registry::FONTS);
    let mut seen: Vec<Frame> = vec![];
    for f in registry::FONTS {
        let f = Shot::at(0.0, 0.2).draw("title", &json!({"text": "Rag", "size": 400, "font": f}));
        assert!(seen.iter().all(|s| far(s, &f) > 1e-3), "two families look the same");
        seen.push(f);
    }
}

#[test]
fn gradients_have_no_steps() {
    // A dark blend over the whole width. Eight bit values may only differ by noise from the true ramp.
    let f = Shot::at(0.0, 0.5).draw("gradient", &json!({"color": "#101010", "color2": "#202020", "angle": 0}));
    let bytes = f.to_rgba8();
    let (w, h) = f.size();
    let mean = |x: usize| (0..h).map(|y| bytes[(y * w + x) * 4] as f64).sum::<f64>() / h as f64;
    let (a, b) = (mean(0), mean(w - 1));
    assert!((a - 16.0).abs() < 0.6 && (b - 32.0).abs() < 0.6, "{a} {b}");
    let mut last = a;
    for x in (0..w).step_by(8) {
        let v = mean(x);
        assert!((v - last).abs() < 0.45, "a step at {x}: {last} {v}");
        last = v;
    }
}

// Contact sheets

struct Row {
    name: String,
    kind: &'static str,
    params: Json,
    frames: Vec<f64>,
    words: Vec<Word>,
    duration: f64,
}

fn row(name: &str, kind: &'static str, params: Json, frames: &[f64]) -> Row {
    Row { name: name.into(), kind, params, frames: frames.to_vec(), words: vec![], duration: 120.0 }
}

fn sheet(file: &str, rows: &[Row], columns: usize, cell: (usize, usize), back: [f32; 3]) {
    let Ok(dir) = std::env::var("VV_SHEETS") else { return };
    if std::env::var("VV_ONLY").is_ok_and(|o| !o.split(',').any(|o| file.starts_with(o))) {
        return;
    }
    let (w, h) = cell;
    let cells: Vec<(String, Frame)> = rows
        .iter()
        .flat_map(|r| {
            r.frames.iter().map(move |f| {
                let s = Shot {
                    size: (1920.0, 1920.0 * h as f64 / w as f64),
                    scale: w as f32 / 1920.0,
                    frame: *f,
                    duration: r.duration,
                    draft: false,
                    words: r.words.clone(),
                };
                let mut under = Frame::filled(w, h, [back[0], back[1], back[2], 1.0]);
                let top = s.draw(r.kind, &r.params);
                assert_eq!(top.size(), (w, h));
                under.over(&top);
                (format!("{} {f}", r.name), under)
            })
        })
        .collect();
    let gap = 4;
    let lines = cells.len().div_ceil(columns);
    let mut out = Frame::filled(columns * (w + gap) + gap, lines * (h + gap) + gap, [0.35, 0.35, 0.37, 1.0]);
    let ow = out.width();
    for (i, (name, f)) in cells.iter().enumerate() {
        let (x, y) = (gap + (i % columns) * (w + gap), gap + i / columns * (h + gap));
        let s = Shot { size: (w as f64, 24.0), ..Shot::at(0.0, 1.0) };
        let label = s.draw("title", &json!({"text": name, "size": 12, "color": "#ffffffb0", "weight": 500, "shadow_blur": 4}));
        for j in 0..h {
            let row = &mut out.pixels_mut()[(y + j) * ow + x..][..w];
            row.copy_from_slice(f.row(j));
            if j + 20 >= h {
                let k = j + 20 - h;
                for (d, s) in row.iter_mut().zip(label.row(k)) {
                    let q = 1.0 - s[3];
                    *d = [s[0] + d[0] * q, s[1] + d[1] * q, s[2] + d[2] * q, 1.0];
                }
            }
        }
    }
    let file = std::fs::File::create(std::path::Path::new(&dir).join(format!("{file}.png"))).unwrap();
    let mut e = png::Encoder::new(std::io::BufWriter::new(file), out.width() as u32, out.height() as u32);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(&out.to_rgba8()).unwrap();
}

const DARK: [f32; 3] = [0.075, 0.075, 0.09];

#[test]
#[ignore = "writes pictures"]
fn sheets() {
    let title = |a: &str, out: bool| {
        let mut p = json!({"text": "Make it move", "size": 210, "weight": 700});
        p[if out { "anim_out" } else { "anim_in" }] = json!(a);
        p
    };
    for (n, part) in TEXT_ANIMATIONS[1..].chunks(8).enumerate() {
        let rows: Vec<Row> = part.iter().map(|a| row(a, "title", title(a, false), &[2.0, 5.0, 8.0, 11.0, 14.0, 18.0])).collect();
        sheet(&format!("in{n}"), &rows, 6, (320, 180), DARK);
        let rows: Vec<Row> = part.iter().map(|a| row(a, "title", title(a, true), &[104.0, 107.0, 110.0, 113.0, 115.0, 118.0])).collect();
        sheet(&format!("out{n}"), &rows, 6, (320, 180), DARK);
    }
    let styles = vec![
        row("plain", "title", json!({"text": "Office fluff & fjord", "size": 170}), &[0.0]),
        row("serif", "title", json!({"text": "The quiet\nhours", "font": "Instrument Serif", "size": 300, "line_height": 0.95, "weight": 400}), &[0.0]),
        row(
            "anton",
            "title",
            json!({"text": "Big news", "font": "Anton", "size": 420, "case": "upper", "fill": "gradient", "color": "#ffe45e", "color2": "#ff4d6d"}),
            &[0.0],
        ),
        row("outline", "title", json!({"text": "Outline", "size": 360, "weight": 900, "stroke": 14, "stroke_color": "#ff5c8a"}), &[0.0]),
        row("only", "title", json!({"text": "Hollow", "size": 380, "weight": 800, "stroke": 6, "stroke_only": true, "stroke_color": "#8affc1"}), &[0.0]),
        row(
            "shadow",
            "title",
            json!({"text": "Shadow", "size": 380, "weight": 800, "shadow_blur": 50, "shadow_offset": [0, 26], "color": "#ffd60a", "shadow_color": "#ff3b30"}),
            &[0.0],
        ),
        row(
            "box",
            "title",
            json!({"text": "Lower third\nwith a box", "size": 130, "align": "left", "box_color": "#2f6bff", "box_padding": 40, "box_radius": 28}),
            &[0.0],
        ),
        row("playfair", "title", json!({"text": "Italics", "font": "Playfair Display", "italic": true, "size": 380}), &[0.0]),
        row("caveat", "title", json!({"text": "Handwritten note", "font": "Caveat", "size": 260, "weight": 700}), &[0.0]),
        row("mono", "title", json!({"text": "fn main() {}", "font": "Geist Mono", "size": 200, "italic": true}), &[0.0]),
        row("syne", "title", json!({"text": "Syne 800", "font": "Syne", "size": 300, "weight": 800}), &[0.0]),
        row(
            "wrap",
            "title",
            json!({"text": "A long line of words that has to wrap inside the width that was set for it", "size": 110, "wrap": 1300, "align": "right"}),
            &[0.0],
        ),
        row("arabic", "title", json!({"text": "مرحبا بالعالم", "size": 260}), &[0.0]),
        row("hebrew", "title", json!({"text": "שלום עולם 2026", "size": 260}), &[0.0]),
        row("cjk", "title", json!({"text": "你好世界\nこんにちは", "size": 260}), &[0.0]),
        row("emoji", "title", json!({"text": "Go 🚀 team 👩‍💻🔥", "size": 220}), &[0.0]),
        row("mixed", "title", json!({"text": "Price: 45 دولار now", "size": 200}), &[0.0]),
        row("tracking", "title", json!({"text": "Wide open", "case": "upper", "tracking": 400, "size": 130, "weight": 500}), &[0.0]),
        row("bebas", "title", json!({"text": "Bebas Neue", "font": "Bebas Neue", "size": 380}), &[0.0]),
        row("oswald", "title", json!({"text": "Oswald light", "font": "Oswald", "size": 270, "weight": 200}), &[0.0]),
        row("grotesk", "title", json!({"text": "Space Grotesk", "font": "Space Grotesk", "size": 240, "weight": 700}), &[0.0]),
    ];
    sheet("style", &styles, 3, (560, 315), [0.13, 0.14, 0.18]);

    let words = speech("This is how captions should look when people talk fast", 0.4);
    let mut caps = vec![];
    for (name, p) in [
        ("none", json!({"box_color": "#000000a0"})),
        ("word", json!({"highlight": "word", "size": 80, "weight": 800, "max_words": 5, "stroke": 6, "shadow_blur": 12, "shadow_offset": [0, 6]})),
        ("karaoke", json!({"highlight": "karaoke", "size": 80, "weight": 800, "max_words": 5, "highlight_color": "#5ce1ff"})),
        ("box", json!({"highlight": "box", "size": 92, "weight": 800, "max_words": 4, "highlight_color": "#7c3aed"})),
        (
            "pop",
            json!({"highlight": "pop", "size": 120, "font": "Anton", "case": "upper", "max_words": 3, "stroke": 8, "anim_in": "pop", "anim_by": "word", "anim_in_time": 6, "place": [0.5, 0.6]}),
        ),
        ("underline", json!({"highlight": "underline", "size": 84, "weight": 700, "max_words": 5, "highlight_color": "#ff5c8a"})),
        ("bright box", json!({"highlight": "box", "size": 92, "weight": 800, "max_words": 4, "highlight_color": "#ffe600"})),
    ] {
        let mut r = row(name, "caption", p, &[1.0, 13.0, 16.0, 26.0, 40.0]);
        r.words = words.clone();
        caps.push(r);
    }
    let mut r = row("arabic", "caption", json!({"highlight": "karaoke", "size": 90, "weight": 700}), &[1.0, 13.0, 16.0, 26.0, 40.0]);
    r.words = speech("هذا نص عربي للترجمة", 0.4);
    caps.push(r);
    let mut r = row(
        "long",
        "caption",
        json!({"text": "A much longer caption that needs two balanced lines so that it stays inside the safe area of the frame", "box_color": "#000000b0"}),
        &[1.0, 13.0, 16.0, 26.0, 40.0],
    );
    r.frames.truncate(5);
    caps.push(r);
    sheet("captions", &caps, 5, (384, 216), [0.28, 0.33, 0.36]);

    let f = [0.0, 45.0, 90.0];
    let backs = vec![
        row("mesh", "mesh", json!({}), &f),
        row("mesh warm", "mesh", json!({"color": "#ff7a18", "color2": "#ffd1a4", "color3": "#af002d", "color4": "#319197", "seed": 4}), &f),
        row("mesh light", "mesh", json!({"color": "#cfe3ff", "color2": "#ffd6e8", "color3": "#d9ffe9", "color4": "#ffffff", "seed": 9}), &f),
        row("noise", "noise", json!({}), &f),
        row("smoke noise", "noise", json!({"color": "#0b1020", "color2": "#8fd3ff", "scale": 2.5, "warp": 1.4, "detail": 7}), &f),
        row("linear", "gradient", json!({}), &[0.0]),
        row("radial 3", "gradient", json!({"shape": "radial", "color": "#ffe29f", "color2": "#ff719a", "color3": "#2b1055"}), &[0.0]),
        row("conic", "gradient", json!({"shape": "conic", "color": "#12c2e9", "color2": "#c471ed", "color3": "#f64f59"}), &[0.0]),
        row("grid", "grid", json!({"background": "#0b0d12"}), &[0.0]),
        row("dots", "grid", json!({"style": "dots", "size": 60, "width": 3, "color": "#ffffff70", "background": "#101418"}), &[0.0]),
        row("floor", "grid", json!({"style": "perspective", "color": "#ff4fd8", "background": "#0c0420", "speed": 1, "width": 3}), &[10.0]),
        row("stars", "starfield", json!({}), &[0.0]),
        row("stars still", "starfield", json!({"speed": 0, "count": 1500}), &[0.0]),
        row("warp", "starfield", json!({"speed": 3, "streak": 4, "count": 900}), &[30.0]),
        row("rays", "rays", json!({}), &[4.0]),
    ];
    sheet("back", &backs, 3, (560, 315), DARK);

    let shapes = vec![
        row("rect", "rectangle", json!({"radius": 40, "color": "#6ea8ff"}), &[0.0]),
        row("rect trim", "rectangle", json!({"radius": 40, "color": "#6ea8ff40", "stroke": 10, "trim": 0.6}), &[0.0]),
        row("rect wipe", "rectangle", json!({"trim": 0.6}), &[0.0]),
        row("ellipse", "ellipse", json!({"color": "#ffd60a", "size": [700, 400]}), &[0.0]),
        row("ellipse sweep", "ellipse", json!({"color": "#ffd60a", "trim": 0.7}), &[0.0]),
        row("ring", "ellipse", json!({"color": "#00000000", "stroke": 30, "trim": 0.7}), &[0.0]),
        row("hexagon", "polygon", json!({"color": "#00000000", "stroke": 16, "radius": 300}), &[0.0]),
        row("star", "polygon", json!({"sides": 5, "inner": 42, "radius": 360, "color": "#ff5c8a"}), &[0.0]),
        row("line", "line", json!({"arrow": true, "width": 14}), &[0.0]),
        row("bend", "line", json!({"arrow": true, "width": 14, "bend": [0, -240], "end": 0.8, "color": "#8affc1"}), &[0.0]),
        row("dash", "line", json!({"dash": 30, "width": 12, "bend": [0, 200], "arrow": true}), &[0.0]),
        row("path", "path", json!({"stroke": 8, "color": "#8b5cf6"}), &[0.0]),
        row(
            "path trim",
            "path",
            json!({"path": "M-400,100 C-300,-300 -100,-300 0,0 S300,300 400,-100", "color": "#00000000", "stroke": 22, "trim_start": 0.1, "trim": 0.8}),
            &[0.0],
        ),
        row(
            "heart",
            "path",
            json!({"path": "M0,200 C-300,0 -260,-220 -110,-220 C-40,-220 0,-170 0,-130 C0,-170 40,-220 110,-220 C260,-220 300,0 0,200 Z", "color": "#ff375f"}),
            &[0.0],
        ),
        row("clear stroke", "ellipse", json!({"color": "#ff375f80", "stroke": 40, "stroke_color": "#ffffff80"}), &[0.0]),
    ];
    sheet("shapes", &shapes, 5, (384, 216), DARK);

    let parts: Vec<Row> = ["dust", "snow", "rain", "embers", "sparks", "confetti", "bubbles", "magic", "smoke"]
        .iter()
        .map(|p| row(p, "particles", json!({"preset": p}), &[60.0, 90.0]))
        .collect();
    sheet("particles", &parts, 3, (640, 360), DARK);
    sheet(
        "explosion",
        &[row("explosion", "particles", json!({"preset": "explosion"}), &[1.0, 3.0, 5.0, 8.0, 12.0, 17.0, 24.0, 32.0, 42.0])],
        3,
        (640, 360),
        DARK,
    );

    let p = |v: f64| json!({"progress": v, "labels": "Mon, Tue, Wed, Thu, Fri, Sat"});
    let with = |mut a: Json, k: &str, v: Json| {
        a[k] = v;
        a
    };
    let data = vec![
        row("bars .4", "chart", p(0.4), &[0.0]),
        row("bars", "chart", p(1.0), &[0.0]),
        row("bars units", "chart", json!({"values": "$1200, $3400, -$900, $4100", "labels": "Q1, Q2, Q3, Q4"}), &[0.0]),
        row("line .5", "chart", with(p(0.5), "style", json!("line")), &[0.0]),
        row("line", "chart", with(p(1.0), "style", json!("line")), &[0.0]),
        row("area", "chart", with(p(1.0), "style", json!("area")), &[0.0]),
        row("ring .5", "chart", with(p(0.5), "style", json!("ring")), &[0.0]),
        row("ring", "chart", with(p(1.0), "style", json!("ring")), &[0.0]),
        row("ring bare", "chart", json!({"style": "ring", "values": "60%, 40%"}), &[0.0]),
        row("progress", "progress", json!({}), &[0.0]),
        row("progress tiny", "progress", json!({"progress": 0.02, "size": [900, 60]}), &[0.0]),
        row("progress ring", "progress", json!({"style": "ring", "progress": 0.7}), &[0.0]),
        row("wave bars", "waveform", json!({}), &[31.0]),
        row("wave line", "waveform", json!({"style": "line"}), &[31.0]),
        row("wave ring", "waveform", json!({"style": "ring", "size": [800, 800]}), &[31.0]),
        row("wave mirror", "waveform", json!({"style": "mirror"}), &[31.0]),
        row("counter", "counter", json!({"to": 1234567, "progress": 0.7, "prefix": "$"}), &[0.0]),
        row("many bars", "chart", json!({"values": "3,5,8,13,9,14,18,22,17,25,31,28,36,40,38,45,51,49,58,63,60,71,77,80", "gap": 0.2}), &[0.0]),
    ];
    sheet("data", &data, 3, (560, 315), DARK);
    let devices = vec![
        row("browser", "frame", json!({}), &[0.0]),
        row("browser light", "frame", json!({"color": "#f4f4f6", "label": "example.com/pricing"}), &[0.0]),
        row("window", "frame", json!({"style": "window", "label": "notes.txt"}), &[0.0]),
        row("phone", "frame", json!({"style": "phone"}), &[0.0]),
        row("tablet", "frame", json!({"style": "tablet", "color": "#d8d8dc"}), &[0.0]),
        row("phone lying", "frame", json!({"style": "phone", "size": [1300, 640]}), &[0.0]),
    ];
    sheet("devices", &devices, 2, (840, 472), [0.36, 0.45, 0.62]);
}

/// Time that all threads of this program have worked. Unlike a clock, it does not change when the machine is busy.
fn cpu_ms() -> f64 {
    std::fs::read_dir("/proc/self/task")
        .map(|d| {
            d.flatten().filter_map(|t| std::fs::read_to_string(t.path().join("schedstat")).ok()?.split(' ').next()?.parse::<f64>().ok()).sum::<f64>() / 1e6
        })
        .unwrap_or(0.0)
}

#[test]
#[ignore = "takes a while"]
fn speeds() {
    let time = |name: &str, kind: &str, p: Json, scale: f32, frames: std::ops::Range<i32>, words: Vec<Word>| {
        let mut s = Shot::at(0.0, scale);
        s.words = words;
        s.frame = frames.start as f64;
        s.draw(kind, &p);
        let (cpu, count) = (cpu_ms(), frames.len() as f64);
        let mut t: Vec<f64> = frames
            .map(|f| {
                s.frame = f as f64;
                let t = std::time::Instant::now();
                std::hint::black_box(s.draw(kind, &p));
                t.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        t.sort_by(f64::total_cmp);
        println!(
            "{name:<26} best {:6.1} ms  middle {:6.1} ms  worst {:6.1} ms  processor {:6.1} ms",
            t[0],
            t[t.len() / 2],
            t[t.len() - 1],
            (cpu_ms() - cpu) / count
        );
    };
    let none = Vec::new;
    let text = json!({"text": "Make it move", "size": 210, "weight": 700});
    time("title held", "title", text.clone(), 1.0, 30..50, none());
    for a in &TEXT_ANIMATIONS[1..] {
        let mut p = text.clone();
        p["anim_in"] = json!(a);
        time(&format!("title {a}"), "title", p, 1.0, 1..24, none());
    }
    let full = json!({"text": "Two lines with\neverything on", "size": 180, "stroke": 8, "shadow_blur": 40, "shadow_offset": [0, 10], "box_color": "#2f6bff", "fill": "gradient", "anim_in": "rise"});
    time("title everything", "title", full, 1.0, 1..24, none());
    time(
        "caption box",
        "caption",
        json!({"highlight": "box", "size": 90, "max_words": 4}),
        1.0,
        0..60,
        speech("This is how captions should look when people talk fast", 0.2),
    );
    time(
        "caption pop",
        "caption",
        json!({"highlight": "pop", "size": 110, "max_words": 3, "stroke": 8, "shadow_blur": 20}),
        1.0,
        0..60,
        speech("This is how captions should look when people talk fast", 0.2),
    );
    for k in [
        "solid",
        "gradient",
        "mesh",
        "noise",
        "grid",
        "starfield",
        "rectangle",
        "ellipse",
        "polygon",
        "line",
        "path",
        "rays",
        "chart",
        "progress",
        "waveform",
        "frame",
        "counter",
    ] {
        time(k, k, json!({}), 1.0, 10..30, none());
    }
    time("noise detail 8", "noise", json!({"detail": 8, "scale": 8}), 1.0, 10..20, none());
    time("floor", "grid", json!({"style": "perspective"}), 1.0, 10..30, none());
    for p in ["dust", "snow", "rain", "embers", "sparks", "confetti", "bubbles", "magic", "smoke", "explosion"] {
        time(p, "particles", json!({"preset": p}), 1.0, 1..60, none());
    }
    time("5000 at half size", "particles", json!({"preset": "snow", "rate": 460}), 0.5, 60..90, none());
    time("20000 sparks at half size", "particles", json!({"preset": "sparks", "rate": 5000, "life": 4}), 0.5, 200..220, none());
}
