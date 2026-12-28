//! Renders small projects with drawn test pictures and checks the pixels.
//! Set `VV_PNG` to a folder to keep the pictures.

use std::sync::{Arc, Mutex};
use vv_core::{
    Align, Angle, Blend, Clip, ColorMode, Content, Ease, Effect, FrameFill, Graph, Id, Key, Mask, MaskMode, MaskShape, MediaInfo, MediaItem, MediaKind,
    Multicam, Node, NodeKind, Param, Project, Rate, Sequence, SequenceSettings, Track, TrackKind, Transition, Value,
};
use vv_frame::{Frame, Px};
use vv_render::{Lut, Options, Renderer, Sources};

// Test pictures

const DIGITS: [u16; 10] = [0o75557, 0o26227, 0o71747, 0o71717, 0o55711, 0o74717, 0o74757, 0o71111, 0o75757, 0o75717];

fn digit_at(n: i64, x: f64, y: f64) -> bool {
    // Three digits, each 3 by 5 cells with a gap.
    let (cx, cy) = ((x * 11.0).floor(), (y * 5.0).floor());
    if !(0.0..11.0).contains(&cx) || !(0.0..5.0).contains(&cy) {
        return false;
    }
    let (place, col) = (cx as i64 / 4, cx as i64 % 4);
    if col == 3 {
        return false;
    }
    let d = n.rem_euclid(1000) / 10i64.pow(2 - place as u32) % 10;
    DIGITS[d as usize] >> ((4 - cy as i64) * 3 + (2 - col)) & 1 == 1
}

/// A card with a frame number, a grid and a different colour in every corner.
fn card(w: usize, h: usize, n: i64, hue: f32) -> Frame {
    Frame::from_fn(w, h, |x, y| {
        let (u, v) = ((x as f64 + 0.5) / w as f64, (y as f64 + 0.5) / h as f64);
        let corner = |cu: f64, cv: f64| (u - cu).abs() < 0.12 && ((v - cv) * h as f64 / w as f64).abs() < 0.12;
        if digit_at(n, (u - 0.25) * 2.0, (v - 0.3) / 0.4) {
            return [1.0; 4];
        }
        for (cu, cv, c) in
            [(0.0, 0.0, [1.0, 0.1, 0.1, 1.0]), (1.0, 0.0, [0.1, 0.9, 0.1, 1.0]), (1.0, 1.0, [0.1, 0.3, 1.0, 1.0]), (0.0, 1.0, [1.0, 0.9, 0.1, 1.0])]
        {
            if corner(cu, cv) {
                return c;
            }
        }
        let line = (u * 16.0).fract() < 16.0 * 2.0 / w as f64 || (v * 9.0).fract() < 9.0 * 2.0 / h as f64;
        let k = if line { 0.55 } else { 0.25 + 0.2 * v as f32 };
        [k * (0.6 + 0.4 * hue), k * 0.8, k * (1.1 - 0.5 * hue), 1.0]
    })
}

#[derive(Default)]
struct Fake {
    asked: Mutex<Vec<(Id, i64, (usize, usize))>>,
}

impl Sources for Fake {
    /// The path of an item says what it shows.
    fn picture(&self, m: &MediaItem, seconds: f64, max: (usize, usize), _: ColorMode) -> Option<Arc<Frame>> {
        let n = (seconds * m.info.rate.fps()).floor() as i64;
        self.asked.lock().unwrap().push((m.id, n, max));
        let k = (max.0 as f64 / m.info.width as f64).min(max.1 as f64 / m.info.height as f64).min(1.0);
        let (w, h) = ((m.info.width as f64 * k).round().max(1.0) as usize, (m.info.height as f64 * k).round().max(1.0) as usize);
        let hue = (m.id % 3) as f32 / 2.0;
        Some(Arc::new(match m.path.as_str() {
            "card" => card(w, h, n, hue),
            // One flat colour that tells the frame.
            "count" => Frame::filled(w, h, [n as f32 / 256.0, 0.5, m.id as f32 / 256.0, 1.0]),
            // Soft disc on nothing.
            "disc" => Frame::from_fn(w, h, |x, y| {
                let d = ((x as f64 + 0.5) / w as f64 - 0.5).hypot((y as f64 + 0.5) / h as f64 - 0.5);
                let a = ((0.35 - d) * w as f64 + 0.5).clamp(0.0, 1.0) as f32;
                [a, a * 0.6, a * 0.1, a]
            }),
            // Black on the left and white on the right.
            "halves" => Frame::from_fn(w, h, |x, _| if x * 2 < w { [0.0, 0.0, 0.0, 1.0] } else { [1.0; 4] }),
            // A soft square that moves 8 pixels a frame.
            "mover" => Frame::from_fn(w, h, |x, y| {
                let d = (x as f32 + 0.5 - 60.0 - 8.0 * n as f32).abs().max((y as f32 + 0.5 - h as f32 / 2.0).abs());
                let v = 0.1 + 0.8 * (22.5 - d).clamp(0.0, 1.0) * (0.75 + 0.25 * ((x as i64 - 8 * n + y as i64) as f32 * 0.6).sin());
                [v, v, v, 1.0]
            }),
            "noise" => Frame::from_fn(m.info.width as usize, m.info.height as usize, |x, y| {
                let v = |k: u32| {
                    ((x as u32).wrapping_mul(73856093) ^ (y as u32).wrapping_mul(19349663) ^ k.wrapping_mul(83492791)).wrapping_mul(2654435761) as f32
                        / u32::MAX as f32
                };
                [v(1), v(2), v(3), 1.0]
            })
            .resized(w, h),
            _ => return None,
        }))
    }

    fn lut(&self, _: &str) -> Option<Arc<Lut>> {
        None
    }

    fn subject(&self, m: &MediaItem, _: f64, _: (usize, usize)) -> Option<Arc<Frame>> {
        // The left third.
        (m.path != "disc").then(|| Arc::new(Frame::from_fn(300, 10, |x, _| if x < 100 { [1.0; 4] } else { [0.0; 4] })))
    }
}

// Projects

struct Set {
    p: Project,
    fake: Arc<Fake>,
    r: Renderer,
}

fn settings(w: u32, h: u32) -> SequenceSettings {
    SequenceSettings { width: w, height: h, background: "#000000".into(), ..Default::default() }
}

impl Set {
    fn new(w: u32, h: u32) -> Set {
        let mut p = Project::with_settings("test", settings(w, h));
        let s = Arc::make_mut(&mut p.sequences[0]);
        s.tracks.clear();
        let fake = Arc::new(Fake::default());
        Set { p, r: Renderer::new(fake.clone()), fake }
    }

    fn seq(&mut self) -> &mut Sequence {
        Arc::make_mut(&mut self.p.sequences[0])
    }

    fn media(&mut self, path: &str, w: u32, h: u32, seconds: f64) -> Content {
        let id = self.p.new_id();
        let info =
            MediaInfo { duration: seconds, width: w, height: h, rate: Rate::new(30, 1), has_video: true, has_alpha: path == "disc", ..Default::default() };
        let kind = if seconds == 0.0 { MediaKind::Image } else { MediaKind::Video };
        self.p.media.push(Arc::new(MediaItem {
            id,
            name: path.into(),
            path: path.into(),
            kind,
            info,
            bin: None,
            tags: vec![],
            rating: 0,
            label: 0,
            proxy: None,
            transcript: None,
            analysis: None,
            credit: None,
            waiting: None,
            input: None,
            offset: 0.0,
            rights: None,
        }));
        Content::Media { media: id }
    }

    /// Adds a track on top with one clip.
    fn put(&mut self, content: Content, start: i64, len: i64, f: impl FnOnce(&mut Clip)) -> Id {
        let id = self.p.new_id();
        let track = self.p.new_id();
        let mut c = Clip::new(id, "clip", content, start, len);
        f(&mut c);
        let mut t = Track::new(track, TrackKind::Video, "V");
        t.clips.push(Arc::new(c));
        self.seq().tracks.push(Arc::new(t));
        id
    }

    /// Adds a clip to the top track.
    fn also(&mut self, content: Content, start: i64, len: i64, f: impl FnOnce(&mut Clip)) -> Id {
        let id = self.p.new_id();
        let mut c = Clip::new(id, "clip", content, start, len);
        f(&mut c);
        Arc::make_mut(self.seq().tracks.last_mut().unwrap()).clips.push(Arc::new(c));
        id
    }

    fn edit(&mut self, id: Id, f: impl FnOnce(&mut Clip)) {
        for t in &mut self.seq().tracks {
            if let Some(i) = t.clips.iter().position(|c| c.id == id) {
                return f(Arc::make_mut(&mut Arc::make_mut(t).clips[i]));
            }
        }
    }

    fn solid(&mut self, color: &str, f: impl FnOnce(&mut Clip)) -> Id {
        let color = color.to_string();
        self.put(Content::Generator { kind: "solid".into() }, 0, 100, |c| {
            c.params.insert("color".into(), color.as_str().into());
            f(c);
        })
    }

    fn at(&self, frame: i64) -> Frame {
        self.with(frame, Options::default())
    }

    fn with(&self, frame: i64, o: Options) -> Frame {
        self.r.render(&self.p, self.p.active_sequence, frame, o)
    }

    fn asked(&self) -> Vec<(Id, i64, (usize, usize))> {
        std::mem::take(&mut *self.fake.asked.lock().unwrap())
    }
}

fn set(c: &mut Clip, key: &str, v: impl Into<Param>) {
    c.transform.insert(key.into(), v.into());
}

fn keys(list: &[(i64, Value)]) -> Param {
    Param { value: list[0].1.clone(), keys: list.iter().map(|(t, v)| Key { t: *t, v: v.clone(), ease: Ease::Linear }).collect(), expr: None, from: 0 }
}

fn save(name: &str, f: &Frame) {
    let Ok(dir) = std::env::var("VV_PNG") else { return };
    let file = std::fs::File::create(std::path::Path::new(&dir).join(format!("{name}.png"))).unwrap();
    let mut e = png::Encoder::new(std::io::BufWriter::new(file), f.width() as u32, f.height() as u32);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    // Clear areas are shown on grey, because a viewer may show them as black or white.
    let mut g = Frame::filled(f.width(), f.height(), [0.5, 0.5, 0.5, 1.0]);
    g.over(f);
    e.write_header().unwrap().write_image_data(&g.to_rgba8()).unwrap();
}

fn close(a: Px, b: Px, by: f32) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= by)
}

#[track_caller]
fn check(f: &Frame, x: usize, y: usize, want: Px, by: f32) {
    let got = f.at(x, y);
    assert!(close(got, want, by), "pixel {x},{y} is {got:?}, expected {want:?}");
}

/// Largest difference between two pictures.
fn apart(a: &Frame, b: &Frame) -> f32 {
    assert_eq!(a.size(), b.size());
    a.pixels().iter().zip(b.pixels()).flat_map(|(a, b)| (0..4).map(move |c| (a[c] - b[c]).abs())).fold(0.0, f32::max)
}

fn mean(a: &Frame, b: &Frame) -> f32 {
    a.pixels().iter().zip(b.pixels()).map(|(a, b)| (0..4).map(|c| (a[c] - b[c]).abs()).sum::<f32>()).sum::<f32>() / a.pixels().len() as f32
}

const BLACK: Px = [0.0, 0.0, 0.0, 1.0];
const WHITE: Px = [1.0; 4];

// Geometry

#[test]
fn whole_pictures_and_shifts_are_exact() {
    let mut s = Set::new(320, 180);
    let m = s.media("card", 320, 180, 10.0);
    let id = s.put(m, 0, 100, |_| {});
    let plain = card(320, 180, 7, 0.0);
    let hue = |s: &Set| (s.p.media[0].id % 3) as f32 / 2.0;
    let plain = if hue(&s) == 0.0 { plain } else { card(320, 180, 7, hue(&s)) };
    assert_eq!(apart(&s.at(7), &plain), 0.0);
    s.edit(id, |c| set(c, "position", [30.0, -20.0]));
    let f = s.at(7);
    for (x, y) in [(30, 0), (100, 50), (319, 159)] {
        check(&f, x, y, plain.at(x - 30, y + 20), 0.0);
    }
    check(&f, 29, 50, BLACK, 0.0);
    check(&f, 100, 160, BLACK, 0.0);
    // Half pixels are lined up for clips that stand still.
    s.edit(id, |c| set(c, "position", [30.4, -20.4]));
    assert_eq!(apart(&s.at(7), &f), 0.0);
    s.edit(id, |c| {
        set(c, "position", [0.0, 0.0]);
        set(c, "flip_x", true);
    });
    let f = s.at(7);
    check(&f, 0, 0, plain.at(319, 0), 0.0);
    check(&f, 10, 170, plain.at(309, 170), 0.0);
    s.edit(id, |c| {
        set(c, "flip_x", false);
        set(c, "rotation", 90.0);
    });
    let f = s.at(7);
    save("rotate90", &f);
    // Clockwise: the top left corner of the picture goes to the top right. The picture is 180 wide now, from 70 to 250.
    for (px, py) in [(100usize, 10usize), (160, 90), (200, 150)] {
        let (x, y) = (249 - py, px as i64 - 70);
        check(&f, x, y as usize, plain.at(px, py), 0.004);
    }
    check(&f, 68, 90, BLACK, 0.0);
    check(&f, 251, 90, BLACK, 0.0);
}

#[test]
fn scaled_layers_have_exact_edges() {
    let mut s = Set::new(320, 180);
    let m = s.media("card", 1280, 720, 10.0);
    let id = s.put(m, 0, 100, |c| {
        set(c, "scale", 50.0);
        set(c, "position", [40.0, 20.0]);
    });
    let f = s.at(12);
    save("scaled", &f);
    // 160 by 90 around 200,110.
    check(&f, 119, 100, BLACK, 0.0);
    check(&f, 280, 100, BLACK, 0.0);
    check(&f, 200, 64, BLACK, 0.0);
    check(&f, 200, 155, BLACK, 0.0);
    check(&f, 121, 67, [1.0, 0.1, 0.1, 1.0], 0.02);
    check(&f, 278, 67, [0.1, 0.9, 0.1, 1.0], 0.02);
    check(&f, 278, 152, [0.1, 0.3, 1.0, 1.0], 0.02);
    check(&f, 121, 152, [1.0, 0.9, 0.1, 1.0], 0.02);
    // Only as many pixels as needed are asked for.
    assert_eq!(s.asked().last().unwrap().2, (160, 90));
    let b = s.r.clip_box(&s.p, id, 12).unwrap();
    assert_eq!(b.corners, [[-40.0, -25.0], [120.0, -25.0], [120.0, 65.0], [-40.0, 65.0]]);
    assert_eq!((b.size, b.anchor), ([320.0, 180.0], [40.0, 20.0]));
    assert!(s.r.clip_box(&s.p, id, 100).is_none());
    // The same picture at half size.
    let h = s.with(12, Options { scale: 0.5, ..Default::default() });
    assert_eq!(h.size(), (160, 90));
    check(&h, 59, 50, BLACK, 0.0);
    check(&h, 62, 35, [1.0, 0.1, 0.1, 1.0], 0.05);
    // The anchor stays where the position puts it, and the layer grows around it.
    s.edit(id, |c| {
        set(c, "anchor", [-160.0, -90.0]);
        set(c, "position", [-160.0, -90.0]);
    });
    let f = s.at(12);
    check(&f, 1, 1, [1.0, 0.1, 0.1, 1.0], 0.02);
    check(&f, 158, 88, [0.1, 0.3, 1.0, 1.0], 0.02);
    check(&f, 161, 40, BLACK, 0.0);
}

#[test]
fn fit_modes_place_pictures_of_other_shapes() {
    let mut s = Set::new(320, 180);
    let m = s.media("card", 200, 200, 10.0);
    let id = s.put(m, 0, 100, |_| {});
    let boxes = |s: &Set| s.r.clip_box(&s.p, id, 0).unwrap().size;
    assert_eq!(boxes(&s), [180.0, 180.0]);
    let f = s.at(0);
    check(&f, 69, 90, BLACK, 0.0);
    check(&f, 71, 2, [1.0, 0.1, 0.1, 1.0], 0.02);
    check(&f, 250, 90, BLACK, 0.0);
    s.edit(id, |c| set(c, "fit", "fill"));
    assert_eq!(boxes(&s), [320.0, 320.0]);
    assert!(s.at(0).pixels().iter().all(|p| p[3] == 1.0 && p[1] > 0.05));
    s.edit(id, |c| set(c, "fit", "stretch"));
    assert_eq!(boxes(&s), [320.0, 180.0]);
    check(&s.at(0), 1, 1, [1.0, 0.1, 0.1, 1.0], 0.03);
    s.edit(id, |c| set(c, "fit", "none"));
    assert_eq!(boxes(&s), [200.0, 200.0]);
    check(&s.at(0), 59, 90, BLACK, 0.0);
    check(&s.at(0), 260, 90, BLACK, 0.0);
}

#[test]
fn crop_and_round_corners() {
    let mut s = Set::new(320, 180);
    let id = s.solid("#ffffff", |c| {
        set(c, "crop_left", 25.0);
        set(c, "crop_bottom", 50.0);
    });
    let f = s.at(0);
    check(&f, 79, 40, BLACK, 0.0);
    check(&f, 80, 40, WHITE, 0.0);
    check(&f, 319, 89, WHITE, 0.0);
    check(&f, 200, 90, BLACK, 0.0);
    s.edit(id, |c| set(c, "corner_radius", 30.0));
    let f = s.at(0);
    save("corners", &f);
    check(&f, 82, 2, BLACK, 0.0);
    check(&f, 110, 0, WHITE, 0.0);
    check(&f, 80, 45, WHITE, 0.0);
    let light: f32 = f.pixels().iter().map(|p| p[0]).sum();
    let want = 240.0 * 90.0 - (4.0 - std::f32::consts::PI) * 900.0;
    assert!((light - want).abs() < 3.0, "{light} instead of {want}");
}

#[test]
fn skew_leans_and_keeps_its_area() {
    let mut s = Set::new(320, 180);
    let id = s.solid("#ffffff", |c| {
        set(c, "scale", 50.0);
        set(c, "skew", 20.0);
    });
    let f = s.at(0);
    save("skew", &f);
    let light: f32 = f.pixels().iter().map(|p| p[0]).sum();
    assert!((light - 160.0 * 90.0).abs() < 20.0, "{light}");
    let b = s.r.clip_box(&s.p, id, 0).unwrap().corners;
    assert!((b[0][0] - b[3][0]).abs() > 20.0 && (b[0][1] - b[1][1]).abs() < 1e-9, "{b:?}");
}

#[test]
fn shapes_wider_than_the_frame_are_not_cut_when_moved() {
    let mut s = Set::new(320, 180);
    s.put(Content::Generator { kind: "rectangle".into() }, 0, 100, |c| {
        c.params.insert("size".into(), [900.0, 60.0].into());
        c.params.insert("color".into(), "#ffffff".into());
        c.params.insert("radius".into(), 0.0.into());
        set(c, "position", [-300.0, 0.0]);
    });
    let f = s.at(0);
    save("wide", &f);
    check(&f, 5, 90, WHITE, 0.01);
    check(&f, 300, 90, WHITE, 0.01);
    check(&f, 315, 90, BLACK, 0.01);
}

#[test]
fn very_long_lines_reach_their_ends_at_every_size() {
    let mut s = Set::new(1920, 1080);
    s.put(Content::Generator { kind: "path".into() }, 0, 100, |c| {
        c.params.insert("path".into(), "M -5000 0 L 5000 0".into());
        c.params.insert("stroke".into(), 10.0.into());
        c.params.insert("color".into(), "#ffffff".into());
        set(c, "position", [2500.0, 0.0]);
    });
    check(&s.at(0), 4, 540, WHITE, 0.01);
    // A shape that is large both ways gets softer, but keeps its shape.
    let mut s = Set::new(1920, 1080);
    s.put(Content::Generator { kind: "rectangle".into() }, 0, 100, |c| {
        c.params.insert("size".into(), [9000.0, 5000.0].into());
        c.params.insert("color".into(), "#ffffff".into());
        c.params.insert("radius".into(), 0.0.into());
        set(c, "position", [4400.0, 2400.0]);
    });
    let f = s.at(0);
    check(&f, 880, 460, WHITE, 0.01);
    check(&f, 840, 460, BLACK, 0.01);
    check(&f, 880, 420, BLACK, 0.01);
    check(&f, 1910, 1070, WHITE, 0.01);
}

#[test]
fn shrinking_does_not_shimmer() {
    // Noise that is made ten times smaller must come out as an even grey.
    let mut s = Set::new(320, 180);
    let g = s.media("noise", 320, 180, 10.0);
    s.put(g, 0, 100, |c| {
        set(c, "scale", 10.0);
        set(c, "position", keys(&[(0, [0.0, 0.0].into()), (99, [40.0, 11.0].into())]));
    });
    let f = s.at(33);
    let mut seen = 0;
    for p in f.pixels().iter().filter(|p| p[0] > 0.3) {
        assert!((0.3..0.7).contains(&p[0]), "{p:?}");
        seen += 1;
    }
    assert!(seen > 400);
}

// Blend modes

mod reference {
    //! Written from the W3C and Adobe texts, one colour at a time and without any speed tricks.
    use vv_core::Blend;

    fn lum(c: [f64; 3]) -> f64 {
        0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
    }
    fn clip(c: [f64; 3]) -> [f64; 3] {
        let l = lum(c);
        let n = c.iter().copied().fold(f64::MAX, f64::min);
        let x = c.iter().copied().fold(f64::MIN, f64::max);
        let mut c = c;
        if n < 0.0 {
            c = c.map(|v| l + (v - l) * l / (l - n));
        }
        if x > 1.0 {
            c = c.map(|v| l + (v - l) * (1.0 - l) / (x - l));
        }
        c
    }
    fn set_lum(c: [f64; 3], l: f64) -> [f64; 3] {
        let d = l - lum(c);
        clip(c.map(|v| v + d))
    }
    fn sat(c: [f64; 3]) -> f64 {
        c.iter().copied().fold(f64::MIN, f64::max) - c.iter().copied().fold(f64::MAX, f64::min)
    }
    fn set_sat(c: [f64; 3], s: f64) -> [f64; 3] {
        let lo = c.iter().copied().fold(f64::MAX, f64::min);
        let r = sat(c);
        c.map(|v| if r > 0.0 { (v - lo) * s / r } else { 0.0 })
    }
    fn burn(b: f64, s: f64) -> f64 {
        if b >= 1.0 {
            1.0
        } else if s <= 0.0 {
            0.0
        } else {
            1.0 - ((1.0 - b) / s).min(1.0)
        }
    }
    fn dodge(b: f64, s: f64) -> f64 {
        if b <= 0.0 {
            0.0
        } else if s >= 1.0 {
            1.0
        } else {
            (b / (1.0 - s)).min(1.0)
        }
    }
    fn hard(b: f64, s: f64) -> f64 {
        if s <= 0.5 { b * 2.0 * s } else { b + (2.0 * s - 1.0) - b * (2.0 * s - 1.0) }
    }
    fn soft(b: f64, s: f64) -> f64 {
        if s <= 0.5 {
            b - (1.0 - 2.0 * s) * b * (1.0 - b)
        } else {
            let d = if b <= 0.25 { ((16.0 * b - 12.0) * b + 4.0) * b } else { b.sqrt() };
            b + (2.0 * s - 1.0) * (d - b)
        }
    }

    /// The mixed colour of two full layers. None for modes that work on alpha or on whole pictures.
    pub fn mix(m: Blend, b: [f64; 3], s: [f64; 3]) -> Option<[f64; 3]> {
        let each = |f: &dyn Fn(f64, f64) -> f64| Some([f(b[0], s[0]), f(b[1], s[1]), f(b[2], s[2])]);
        match m.key().as_str() {
            "normal" => Some(s),
            "darken" => each(&f64::min),
            "multiply" => each(&|b, s| b * s),
            "color_burn" => each(&burn),
            "linear_burn" => each(&|b, s| (b + s - 1.0).max(0.0)),
            "darker_color" => Some(if lum(s) < lum(b) { s } else { b }),
            "lighten" => each(&f64::max),
            "screen" => each(&|b, s| b + s - b * s),
            "color_dodge" => each(&dodge),
            "add" => each(&|b, s| (b + s).min(1.0)),
            "lighter_color" => Some(if lum(s) > lum(b) { s } else { b }),
            "overlay" => each(&|b, s| hard(s, b)),
            "soft_light" => each(&soft),
            "hard_light" => each(&hard),
            "vivid_light" => each(&|b, s| if s <= 0.5 { burn(b, 2.0 * s) } else { dodge(b, 2.0 * s - 1.0) }),
            "linear_light" => each(&|b, s| (b + 2.0 * s - 1.0).clamp(0.0, 1.0)),
            "pin_light" => each(&|b, s| if s <= 0.5 { b.min(2.0 * s) } else { b.max(2.0 * s - 1.0) }),
            "hard_mix" => each(&|b, s| if b + s >= 1.0 { 1.0 } else { 0.0 }),
            "difference" => each(&|b, s| (b - s).abs()),
            "exclusion" => each(&|b, s| b + s - 2.0 * b * s),
            "subtract" => each(&|b, s| (b - s).max(0.0)),
            "divide" => each(&|b, s| if s <= 0.0 { if b <= 0.0 { 0.0 } else { 1.0 } } else { (b / s).min(1.0) }),
            "hue" => Some(set_lum(set_sat(s, sat(b)), lum(b))),
            "saturation" => Some(set_lum(set_sat(b, sat(s)), lum(b))),
            "color" => Some(set_lum(s, lum(b))),
            "luminosity" => Some(set_lum(b, lum(s))),
            _ => None,
        }
    }
}

#[test]
fn every_blend_mode_matches_the_published_formula() {
    let pairs = [("#cc6633", "#3399e6"), ("#1a4d80", "#e6b31a"), ("#808080", "#404040"), ("#f2f20d", "#0d0dbf"), ("#334d1a", "#b38099")];
    let num = |t: &str| vv_core::value::parse_color(t).unwrap().map(|v| v as f64);
    let mut checked = 0;
    for mode in Blend::ALL {
        for (below, above) in pairs {
            for opacity in [100.0, 40.0] {
                let mut s = Set::new(8, 8);
                s.solid(below, |_| {});
                s.solid(above, |c| {
                    c.blend = mode;
                    set(c, "opacity", opacity);
                });
                let got = s.at(0).at(3, 3);
                let (b, t) = (num(below), num(above));
                let Some(m) = reference::mix(mode, [b[0], b[1], b[2]], [t[0], t[1], t[2]]) else { continue };
                let k = opacity / 100.0;
                for c in 0..3 {
                    let want = b[c] + (m[c] - b[c]) * k;
                    assert!((got[c] as f64 - want).abs() < 2e-3, "{} of {above} on {below} at {opacity}: {got:?}, expected {want} in channel {c}", mode.key());
                }
                assert!((got[3] - 1.0).abs() < 1e-5);
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 26 * 10, "every separable and non separable mode has a reference");
    assert_eq!(Blend::ALL.len(), 31);
}

#[test]
fn clear_layers_blend_by_the_general_formula() {
    // A half clear layer on a half clear layer, on nothing.
    let mut s = Set::new(8, 8);
    s.solid("#cc6633", |c| set(c, "opacity", 60.0));
    s.solid("#3399e6", |c| {
        c.blend = Blend::Multiply;
        set(c, "opacity", 50.0);
    });
    let p = s.with(0, Options { transparent: true, ..Default::default() }).at(4, 4);
    let (ab, at) = (0.6, 0.5);
    for (c, (b, t)) in [(0.8, 0.2), (0.4, 0.6), (0.2, 0.902)].into_iter().enumerate() {
        let want = (1.0 - ab) * at * t + (1.0 - at) * ab * b + at * ab * b * t;
        assert!((p[c] - want as f32).abs() < 2e-3, "{p:?} {want}");
    }
    assert!((p[3] - 0.8).abs() < 1e-5);
}

#[test]
fn dissolve_keeps_a_share_of_the_pixels() {
    let mut s = Set::new(200, 200);
    s.solid("#000000", |_| {});
    s.solid("#ffffff", |c| {
        c.blend = Blend::Dissolve;
        set(c, "opacity", 30.0);
    });
    let f = s.at(0);
    let on = f.pixels().iter().filter(|p| p[0] == 1.0).count();
    assert!(f.pixels().iter().all(|p| p[0] == 0.0 || p[0] == 1.0));
    assert!((on as f32 / 40000.0 - 0.3).abs() < 0.02, "{on}");
}

#[test]
fn stencils_cut_everything_below() {
    let mut s = Set::new(64, 64);
    s.seq().settings.background = "#0000ff".into();
    s.solid("#ff0000", |_| {});
    s.solid("#00ff00", |c| set(c, "crop_right", 50.0));
    let d = s.media("disc", 64, 64, 0.0);
    let id = s.put(d, 0, 10, |c| c.blend = Blend::StencilAlpha);
    let f = s.at(0);
    save("stencil", &f);
    check(&f, 1, 1, [0.0, 0.0, 1.0, 1.0], 0.0);
    check(&f, 20, 32, [0.0, 1.0, 0.0, 1.0], 1e-4);
    check(&f, 44, 32, [1.0, 0.0, 0.0, 1.0], 1e-4);
    s.edit(id, |c| c.blend = Blend::SilhouetteAlpha);
    let f = s.at(0);
    check(&f, 1, 1, [0.0, 1.0, 0.0, 1.0], 1e-4);
    check(&f, 32, 32, [0.0, 0.0, 1.0, 1.0], 1e-4);
    s.edit(id, |c| c.blend = Blend::StencilLuma);
    let clear = s.with(0, Options { transparent: true, ..Default::default() });
    check(&clear, 1, 1, [0.0; 4], 0.0);
    let k = clear.at(44, 32)[3];
    assert!((k - vv_frame::luma([1.0, 0.6, 0.1])).abs() < 0.02, "{k}");
}

#[test]
fn linear_blending_mixes_light() {
    let mut s = Set::new(8, 8);
    s.seq().settings.linear_blending = true;
    s.solid("#000000", |_| {});
    s.solid("#ffffff", |c| set(c, "opacity", 50.0));
    let v = s.at(0).at(2, 2)[0];
    assert!((v - 0.5f32.powf(1.0 / 2.4)).abs() < 2e-3, "{v}");
}

// Time

/// The source frame shown, read back from the colour.
fn shown(f: &Frame) -> f32 {
    f.at(f.width() / 2, f.height() / 2)[0] * 256.0
}

#[test]
fn speed_reverse_freeze_and_ramps_pick_the_right_frame() {
    let mut s = Set::new(32, 18);
    let m = s.media("count", 32, 18, 8.0);
    let id = s.put(m, 10, 40, |c| c.src_in = 1.0);
    let see = |s: &Set, f: i64| shown(&s.at(f)).round() as i64;
    assert_eq!([10, 11, 49].map(|f| see(&s, f)), [30, 31, 69]);
    s.edit(id, |c| c.speed.reverse = true);
    assert_eq!([10, 11, 49].map(|f| see(&s, f)), [69, 68, 30]);
    s.edit(id, |c| {
        c.speed.reverse = false;
        c.speed.rate = 2.0;
    });
    assert_eq!([10, 11, 49].map(|f| see(&s, f)), [30, 32, 108]);
    s.edit(id, |c| c.speed.freeze = true);
    assert_eq!([10, 30, 49].map(|f| see(&s, f)), [30, 30, 30]);
    s.edit(id, |c| {
        c.speed.freeze = false;
        c.speed.rate = 1.0;
        // Normal speed for ten frames, then three times as fast.
        c.speed.ramp = Some(Param {
            value: 1.0.into(),
            keys: vec![
                Key { t: 0, v: 1.0.into(), ease: Ease::Linear },
                Key { t: 9, v: 1.0.into(), ease: Ease::Linear },
                Key { t: 10, v: 3.0.into(), ease: Ease::Linear },
            ],
            expr: None, from: 0,
        });
    });
    let list: Vec<i64> = (10..26).map(|f| see(&s, f)).collect();
    assert_eq!(list[0], 30);
    assert!(list.windows(2).take(8).all(|w| w[1] - w[0] == 1), "{list:?}");
    assert!(list.windows(2).skip(11).all(|w| w[1] - w[0] == 3), "{list:?}");
}

#[test]
fn slow_motion_blends_between_frames() {
    let mut s = Set::new(32, 18);
    let m = s.media("count", 32, 18, 8.0);
    let id = s.put(m, 0, 40, |c| c.speed.rate = 0.25);
    assert_eq!([0, 1, 3, 4].map(|f| shown(&s.at(f)).round()), [0.0, 0.0, 0.0, 1.0]);
    s.edit(id, |c| c.speed.fill = FrameFill::Blend);
    let list = [0, 1, 2, 3, 4, 6].map(|f| shown(&s.at(f)));
    for (a, b) in list.iter().zip([0.0, 0.25, 0.5, 0.75, 1.0, 1.5]) {
        assert!((a - b).abs() < 0.01, "{list:?}");
    }
    // Scrubbing takes the short way.
    assert_eq!(shown(&s.with(2, Options { draft: true, ..Default::default() })), 0.0);
    // Four times as fast: the frames that pass are averaged.
    s.edit(id, |c| c.speed.rate = 4.0);
    assert!((shown(&s.at(5)) - 21.5).abs() < 0.01);
}

#[test]
fn transitions_use_handles_and_then_hold() {
    let mut s = Set::new(32, 18);
    // The left source ends 3 frames after the cut. The right one starts 2 frames before it.
    let a = s.media("count", 32, 18, 23.0 / 30.0);
    let b = s.media("count", 32, 18, 10.0);
    let l = s.put(a, 0, 20, |_| {});
    let r = s.also(b, 20, 20, |c| c.src_in = 2.0 / 30.0);
    let id = s.p.new_id();
    let t = Transition {
        id,
        kind: "cross_dissolve".into(),
        left: Some(l),
        right: Some(r),
        duration: 10,
        align: Align::Center,
        ease: Ease::Linear,
        params: Default::default(),
    };
    Arc::make_mut(&mut s.seq().tracks[0]).transitions.push(t);
    for f in 13..27 {
        let from = (f as f32).min(22.0);
        let to = (f as f32 - 18.0).max(0.0);
        let k = ((f - 15) as f32 / 10.0).clamp(0.0, 1.0);
        let want = if f < 15 {
            from
        } else if f >= 25 {
            to
        } else {
            from + (to - from) * k
        };
        let got = shown(&s.at(f));
        assert!((got - want).abs() < 0.02, "frame {f}: {got}, expected {want}");
    }
    // Ends at the cut.
    Arc::make_mut(&mut s.seq().tracks[0]).transitions[0].align = Align::End;
    assert_eq!(shown(&s.at(9)).round(), 9.0);
    assert!((shown(&s.at(15)) - 7.5).abs() < 0.02);
    assert_eq!(shown(&s.at(20)).round(), 2.0);
    // One side only: comes from nothing.
    let track = Arc::make_mut(&mut s.seq().tracks[0]);
    track.transitions[0].left = None;
    let p = s.at(25).at(5, 5);
    assert!((p[1] - 0.25).abs() < 1e-3 && p[3] == 1.0, "{p:?}");
    let p = s.with(25, Options { transparent: true, ..Default::default() }).at(5, 5);
    assert!((p[3] - 0.5).abs() < 1e-3, "{p:?}");
    // A clip that is switched off counts as empty.
    Arc::make_mut(&mut s.seq().tracks[0]).transitions[0].left = Some(l);
    s.edit(r, |c| c.enabled = false);
    let p = s.at(15).at(5, 5);
    assert!((p[1] - 0.25).abs() < 1e-3, "{p:?}");
}

#[test]
fn multicam_shows_the_chosen_angle_in_step() {
    let mut s = Set::new(32, 18);
    let (a, b) = (s.media("count", 32, 18, 10.0), s.media("count", 32, 18, 10.0));
    let ids = [a, b].map(|c| if let Content::Media { media } = c { media } else { 0 });
    let id = s.p.new_id();
    let angle = |media, offset| Angle { name: "a".into(), media, offset, sure: None };
    s.p.multicams.push(Arc::new(Multicam { id, name: "m".into(), angles: vec![angle(ids[0], 0.0), angle(ids[1], 1.0)], audio_angle: None }));
    s.put(Content::Multicam { multicam: id, angle: 1 }, 0, 50, |_| {});
    let p = s.at(5).at(3, 3);
    assert_eq!(((p[0] * 256.0).round(), (p[2] * 256.0).round() as u64), (35.0, ids[1]));
}

#[test]
fn effects_can_look_at_other_frames() {
    let mut s = Set::new(32, 18);
    let m = s.media("count", 32, 18, 8.0);
    let id = s.put(m, 0, 60, |c| c.effects.push(effect(1, "posterize_time", &[("fps", 10.0.into())])));
    assert_eq!([0, 1, 2, 3, 4, 31].map(|f| shown(&s.at(f)).round()), [0.0, 0.0, 0.0, 3.0, 3.0, 30.0]);
    // On an adjustment clip it holds everything below.
    s.edit(id, |c| c.effects.clear());
    s.put(Content::Adjustment, 0, 60, |c| c.effects.push(effect(2, "posterize_time", &[("fps", 6.0.into())])));
    assert_eq!([0, 4, 5, 9, 10].map(|f| shown(&s.at(f)).round()), [0.0, 0.0, 5.0, 5.0, 10.0]);
    // Echo reads earlier pictures, and none from before the clip.
    let mut s = Set::new(32, 18);
    let m = s.media("count", 32, 18, 8.0);
    s.put(m, 0, 60, |c| c.effects.push(effect(1, "echo", &[])));
    s.at(20);
    let asked: Vec<i64> = s.asked().iter().map(|a| a.1).collect();
    assert!(asked.contains(&20) && asked.iter().any(|n| *n < 20), "{asked:?}");
    s.at(0);
    assert!(s.asked().iter().all(|a| a.1 == 0));
}

#[test]
fn optical_flow_moves_instead_of_fading() {
    let mut s = Set::new(320, 180);
    let m = s.media("mover", 320, 180, 8.0);
    let id = s.put(m, 0, 60, |c| {
        c.speed.rate = 0.5;
        c.speed.fill = FrameFill::OpticalFlow;
    });
    let f = s.at(21);
    save("flow", &f);
    s.edit(id, |c| c.speed.fill = FrameFill::Blend);
    let faded = s.at(21);
    save("faded", &faded);
    // Halfway between the pictures 10 and 11 the square is at 144.
    let edge =
        |f: &Frame| (0..320).map(|x| f.at(x, 90)[0]).zip(0..).filter(|(v, _)| *v > 0.45).map(|(_, x)| x).fold((320, 0), |a, x: i32| (a.0.min(x), a.1.max(x)));
    let (a, b) = edge(&f);
    assert!((a - 122).abs() <= 2 && (b - 165).abs() <= 2, "{a} {b}");
}

#[test]
fn captions_use_the_style_of_their_track() {
    let mut s = Set::new(640, 360);
    let id = s.p.new_id();
    let word = |t: &str, at: f64| vv_core::Word { text: t.into(), start: at, end: at + 1.0, ..Default::default() };
    let words = vec![word("Hello", 0.0), word("world", 1.0)];
    let mut t = Track::new(id, TrackKind::Caption, "C");
    t.style.insert("color".into(), "#ff0000".into());
    t.style.insert("size".into(), 60.0.into());
    let mut c = Clip::new(id + 1000, "c", Content::Caption { words }, 0, 60);
    c.params.insert("highlight".into(), "none".into());
    t.clips.push(Arc::new(c));
    // Below in the list, and still drawn on top.
    s.seq().tracks.push(Arc::new(t));
    s.solid("#003300", |_| {});
    let f = s.at(20);
    save("caption", &f);
    let count = |f: &Frame, t: fn(&Px) -> bool| f.pixels().iter().filter(|p| t(p)).count();
    assert!(count(&f, |p| p[0] > 0.9 && p[1] < 0.1 && p[2] < 0.1) > 300);
    let track = Arc::make_mut(&mut s.seq().tracks[0]);
    Arc::make_mut(&mut track.clips[0]).params.insert("color".into(), "#0000ff".into());
    let f = s.at(20);
    assert!(count(&f, |p| p[2] > 0.9 && p[0] < 0.1) > 300 && count(&f, |p| p[0] > 0.9 && p[2] < 0.1) == 0);
}

// Structure

#[test]
fn nested_sequences_keep_their_own_frame_rate() {
    let mut s = Set::new(32, 18);
    let m = s.media("count", 32, 18, 8.0);
    s.put(m, 0, 60, |_| {});
    s.seq().settings.rate = Rate::new(15, 1);
    nest(&mut s, |c| c.src_in = 1.0);
    s.seq().settings.rate = Rate::new(30, 1);
    // Second 1 of the inner sequence is its frame 15, which shows second 1 of the media.
    assert_eq!([0, 1, 2, 3].map(|f| shown(&s.at(f)).round()), [30.0, 30.0, 32.0, 32.0]);
}

#[test]
fn adjustment_clips_can_dissolve() {
    let mut s = Set::new(32, 18);
    s.solid("#ff0000", |_| {});
    let l = s.put(Content::Adjustment, 0, 20, |c| c.effects.push(effect(1, "invert", &[])));
    let r = s.also(Content::Adjustment, 20, 20, |_| {});
    let id = s.p.new_id();
    let t = Transition {
        id,
        kind: "cross_dissolve".into(),
        left: Some(l),
        right: Some(r),
        duration: 10,
        align: Align::Center,
        ease: Ease::Linear,
        params: Default::default(),
    };
    Arc::make_mut(&mut s.seq().tracks[1]).transitions.push(t);
    check(&s.at(10), 5, 5, [0.0, 1.0, 1.0, 1.0], 2e-3);
    check(&s.at(20), 5, 5, [0.5, 0.5, 0.5, 1.0], 2e-3);
    check(&s.at(30), 5, 5, [1.0, 0.0, 0.0, 1.0], 2e-3);
}

/// Everything that moves by itself or by chance: a cut through it must not show.
#[test]
fn a_cut_does_not_change_what_goes_on() {
    let mut s = Set::new(160, 90);
    s.solid("#203040", |_| {});
    s.put(Content::Generator { kind: "noise".into() }, 0, 100, |c| {
        c.effects.push(effect(1, "shake", &[]));
        c.effects.push(effect(2, "turbulence", &[]));
    });
    s.put(Content::Generator { kind: "particles".into() }, 0, 100, |c| {
        c.transform.insert("position".into(), Param { expr: Some("wiggle(2, 12)".into()), ..Value::Vec(vec![3.0, 0.0]).into() });
        c.transform.insert("rotation".into(), Param { expr: Some("value + sin(time) * 20".into()), ..Value::Num(4.0).into() });
    });
    let frames = [29, 30, 47, 48, 90];
    let before = frames.map(|f| s.at(f));
    assert!(apart(&before[1], &before[2]) > 0.05, "the picture moves");
    let sequence = s.p.active_sequence;
    for frame in [30, 48] {
        vv_core::ops::apply(&mut s.p, &vv_core::Command::Split { sequence, frame, ids: vec![] }).unwrap();
    }
    assert!(s.seq().tracks.iter().all(|t| t.clips.len() == 3));
    for (f, was) in frames.iter().zip(&before) {
        assert!(apart(&s.at(*f), was) < 1e-3, "frame {f} is the same after the cuts");
    }
    let text = serde_json::to_string(&s.p).unwrap();
    s.p = serde_json::from_str(&text).unwrap();
    assert!(apart(&s.at(90), &before[4]) < 1e-3, "and after saving");
}

/// Moves the clips of the first sequence into a nested one.
fn nest(s: &mut Set, f: impl FnOnce(&mut Clip)) -> Id {
    let id = s.p.new_id();
    let mut inner = (*s.p.sequences[0]).clone();
    inner.id = id;
    s.p.sequences.push(Arc::new(inner));
    s.seq().tracks.clear();
    s.put(Content::Sequence { sequence: id }, 0, 100, f)
}

fn busy() -> Set {
    let mut s = Set::new(320, 180);
    let a = s.media("card", 640, 360, 10.0);
    let b = s.media("disc", 200, 200, 0.0);
    let n = s.media("card", 320, 180, 10.0);
    s.put(a, 0, 100, |_| {});
    s.put(b, 0, 100, |c| {
        set(c, "position", keys(&[(0, [-60.0, 0.0].into()), (50, [70.0, 20.0].into())]));
        set(c, "opacity", 80.0);
        c.blend = Blend::Screen;
    });
    s.put(n, 0, 100, |c| {
        set(c, "scale", 40.0);
        set(c, "rotation", 12.0);
        set(c, "position", [50.0, -30.0]);
        set(c, "corner_radius", 20.0);
    });
    s
}

#[test]
fn a_nested_sequence_equals_the_flat_one() {
    let mut s = busy();
    let flat = s.at(20);
    save("flat", &flat);
    let id = nest(&mut s, |_| {});
    assert!(apart(&flat, &s.at(20)) < 1e-5);
    // It moves as one picture.
    s.edit(id, |c| set(c, "position", [25.0, 10.0]));
    let moved = s.at(20);
    for (x, y) in [(40, 30), (150, 90), (300, 170)] {
        check(&moved, x, y, flat.at(x - 25, y - 10), 1e-5);
    }
    // A sequence that contains itself ends in a card and not in a crash.
    let inner = s.p.sequences[1].id;
    let mut own = (*s.p.sequences[1]).clone();
    let mut t = Track::new(900, TrackKind::Video, "loop");
    t.clips.push(Arc::new(Clip::new(901, "loop", Content::Sequence { sequence: inner }, 0, 100)));
    own.tracks.push(Arc::new(t));
    s.p.sequences[1] = Arc::new(own);
    s.at(20);
}

#[test]
fn parents_carry_their_children() {
    let mut s = Set::new(320, 180);
    let null = s.put(Content::Null, 0, 100, |c| {
        set(c, "position", [80.0, 0.0]);
        set(c, "rotation", 90.0);
        set(c, "scale", 50.0);
    });
    let child = s.solid("#ffffff", |c| {
        set(c, "position", [40.0, 0.0]);
        set(c, "scale", 20.0);
        c.parent = Some(null);
    });
    let f = s.at(0);
    save("parent", &f);
    // 64 by 36 at half size and turned: 18 wide and 32 high, 20 below the null at 240,90.
    let b = s.r.clip_box(&s.p, child, 0).unwrap();
    assert!((b.anchor[0] - 80.0).abs() < 1e-9 && (b.anchor[1] - 20.0).abs() < 1e-9, "{b:?}");
    check(&f, 240, 110, WHITE, 0.0);
    check(&f, 233, 96, WHITE, 0.01);
    check(&f, 229, 110, BLACK, 0.0);
    check(&f, 240, 92, BLACK, 0.0);
    check(&f, 240, 127, BLACK, 0.0);
    // Opacity stays with each clip, and nulls are never drawn.
    s.edit(null, |c| set(c, "opacity", 0.0));
    assert_eq!(apart(&s.at(0), &f), 0.0);
}

fn mask(id: Id, shape: MaskShape) -> Mask {
    Mask { id, name: "m".into(), shape, mode: MaskMode::Add, invert: false, enabled: true, cuts_layer: true, params: Default::default(), sure: vec![] }
}

#[test]
fn masks_cut_layers() {
    let mut s = Set::new(320, 180);
    let mut m = mask(1, MaskShape::Rectangle);
    m.params.insert("center".into(), [0.25, 0.5].into());
    m.params.insert("size".into(), [0.5, 1.0].into());
    let id = s.solid("#ffffff", |c| c.masks.push(m.clone()));
    let f = s.at(0);
    check(&f, 159, 90, WHITE, 1e-4);
    check(&f, 160, 90, BLACK, 1e-4);
    s.edit(id, |c| c.masks[0].invert = true);
    let f = s.at(0);
    check(&f, 159, 90, BLACK, 1e-4);
    check(&f, 160, 90, WHITE, 1e-4);
    // Take an ellipse out of a rectangle.
    s.edit(id, |c| {
        c.masks[0].invert = false;
        c.masks[0].params.clear();
        let mut e = mask(2, MaskShape::Ellipse);
        e.mode = MaskMode::Subtract;
        e.params.insert("size".into(), [0.25, 0.25].into());
        c.masks.push(e);
    });
    let f = s.at(0);
    save("masks", &f);
    check(&f, 160, 90, BLACK, 1e-4);
    check(&f, 100, 90, WHITE, 1e-4);
    check(&f, 78, 90, BLACK, 1e-4);
    // A mask scales with its layer.
    s.edit(id, |c| set(c, "scale", 50.0));
    let f = s.at(0);
    check(&f, 121, 90, WHITE, 1e-4);
    check(&f, 118, 90, BLACK, 1e-4);
    // Off means off.
    s.edit(id, |c| c.masks.iter_mut().for_each(|m| m.enabled = false));
    check(&s.at(0), 160, 90, WHITE, 0.0);
}

#[test]
fn a_blur_softens_the_edge_of_a_masked_layer() {
    let mut s = Set::new(320, 180);
    let mut m = mask(1, MaskShape::Rectangle);
    m.params.insert("size".into(), [0.5, 0.5].into());
    let id = s.solid("#ffffff", |c| c.masks.push(m.clone()));
    for (kind, setting, by) in [("gaussian_blur", "radius", 20.0), ("lens_blur", "radius", 20.0), ("directional_blur", "length", 40.0)] {
        s.edit(id, |c| c.effects = vec![effect(5, kind, &[(setting, by.into())])]);
        let f = s.at(0);
        // The left edge of the mask is at 80.
        let (outside, inside) = (f.at(74, 90)[0], f.at(86, 90)[0]);
        assert!(outside > 0.05 && outside < 0.5 && inside > 0.5 && inside < 0.97, "{kind}: {outside} outside, {inside} inside");
    }
    // A whole picture keeps its edges.
    s.edit(id, |c| c.masks.clear());
    check(&s.at(0), 0, 90, WHITE, 1e-3);
}

#[test]
fn drawn_paths_are_masks_too() {
    let mut s = Set::new(320, 180);
    let points = vec![[0.5, 0.1, 0.0, 0.0, 0.0, 0.0], [0.9, 0.9, 0.0, 0.0, 0.0, 0.0], [0.1, 0.9, 0.0, 0.0, 0.0, 0.0]];
    s.solid("#ffffff", |c| c.masks.push(mask(1, MaskShape::Path { points, closed: true })));
    let f = s.at(0);
    save("path", &f);
    check(&f, 160, 100, WHITE, 1e-4);
    check(&f, 60, 60, BLACK, 1e-4);
    let light: f32 = f.pixels().iter().map(|p| p[0]).sum();
    assert!((light - 256.0 * 144.0 / 2.0).abs() < 60.0, "{light}");
}

#[test]
fn feather_is_wide_and_even() {
    let mut s = Set::new(320, 180);
    let mut m = mask(1, MaskShape::Rectangle);
    m.params.insert("size".into(), [0.5, 0.8].into());
    m.params.insert("feather".into(), 40.0.into());
    s.solid("#ffffff", |c| c.masks.push(m));
    let f = s.at(0);
    save("feather", &f);
    let row: Vec<f32> = (0..160).map(|x| f.at(x, 90)[0]).collect();
    assert!((row[79] + row[80] - 1.0).abs() < 0.03, "{} {}", row[79], row[80]);
    assert!(row.windows(2).all(|w| w[1] >= w[0] - 1e-4), "{row:?}");
    assert!(row[40] < 0.05 && row[120] > 0.95, "{} {}", row[40], row[120]);
}

#[test]
fn clips_can_be_mattes() {
    let mut s = Set::new(320, 180);
    let h = s.media("halves", 320, 180, 0.0);
    let d = s.media("disc", 100, 100, 0.0);
    let halves = s.put(h, 0, 100, |c| c.enabled = false);
    let disc = s.put(d, 0, 100, |c| {
        c.enabled = false;
        set(c, "fit", "none");
        set(c, "position", [80.0, 0.0]);
    });
    let id = s.solid("#ff0000", |c| c.masks.push(mask(1, MaskShape::Matte { clip: disc, luma: false })));
    let f = s.at(0);
    save("matte", &f);
    check(&f, 240, 90, [1.0, 0.0, 0.0, 1.0], 1e-3);
    check(&f, 160, 90, BLACK, 1e-3);
    // The matte stays put when the layer moves.
    s.edit(id, |c| {
        set(c, "scale", 60.0);
        set(c, "position", [100.0, 0.0]);
    });
    check(&s.at(0), 210, 90, [1.0, 0.0, 0.0, 1.0], 1e-3);
    // Brightness of the other picture.
    s.edit(id, |c| {
        c.transform.clear();
        c.masks[0].shape = MaskShape::Matte { clip: halves, luma: true };
    });
    let f = s.at(0);
    check(&f, 100, 90, BLACK, 1e-3);
    check(&f, 200, 90, [1.0, 0.0, 0.0, 1.0], 1e-3);
    // Two clips that mask each other end somewhere.
    s.edit(halves, |c| c.masks.push(mask(2, MaskShape::Matte { clip: id, luma: false })));
    s.at(0);
    // The subject comes from the media.
    let m = s.media("count", 320, 180, 10.0);
    s.put(m, 0, 100, |c| c.masks.push(mask(3, MaskShape::Subject)));
    let f = s.at(0);
    assert!((f.at(50, 90)[1] - 0.5).abs() < 0.02 && f.at(150, 90)[1] < 0.02);
}

fn effect(id: Id, kind: &str, params: &[(&str, Value)]) -> Effect {
    Effect { id, kind: kind.into(), enabled: true, params: params.iter().map(|(k, v)| (k.to_string(), v.clone().into())).collect(), masks: vec![] }
}

#[test]
fn adjustment_clips_change_what_is_below() {
    let mut s = Set::new(320, 180);
    s.solid("#cc3333", |_| {});
    let id = s.put(Content::Adjustment, 0, 100, |c| c.effects.push(effect(1, "invert", &[])));
    s.solid("#112233", |c| set(c, "scale", 10.0));
    let inv = [0.2, 0.8, 0.8, 1.0];
    let red = [0.8, 0.2, 0.2, 1.0];
    let f = s.at(0);
    check(&f, 10, 10, inv, 2e-3);
    check(&f, 160, 90, [17.0 / 255.0, 34.0 / 255.0, 51.0 / 255.0, 1.0], 2e-3);
    s.edit(id, |c| set(c, "opacity", 50.0));
    check(&s.at(0), 10, 10, [0.5, 0.5, 0.5, 1.0], 2e-3);
    s.edit(id, |c| {
        c.transform.clear();
        let mut m = mask(5, MaskShape::Rectangle);
        m.params.insert("center".into(), [0.25, 0.5].into());
        m.params.insert("size".into(), [0.5, 1.0].into());
        c.masks.push(m);
    });
    let f = s.at(0);
    save("adjust", &f);
    check(&f, 100, 40, inv, 2e-3);
    check(&f, 200, 40, red, 2e-3);
    // The clip's own box limits it too.
    s.edit(id, |c| {
        c.masks.clear();
        set(c, "scale", 50.0);
    });
    let f = s.at(0);
    check(&f, 81, 60, inv, 2e-3);
    check(&f, 78, 60, red, 2e-3);
    // Masks of single effects move with the clip.
    s.edit(id, |c| {
        c.transform.clear();
        set(c, "position", [40.0, 0.0]);
        let mut m = mask(5, MaskShape::Rectangle);
        m.cuts_layer = false;
        m.params.insert("center".into(), [0.25, 0.5].into());
        m.params.insert("size".into(), [0.5, 1.0].into());
        c.masks.push(m);
        c.effects[0].masks.push(5);
    });
    let f = s.at(0);
    check(&f, 30, 40, red, 2e-3);
    check(&f, 195, 40, inv, 2e-3);
    check(&f, 205, 40, red, 2e-3);
    s.edit(id, |c| c.enabled = false);
    check(&s.at(0), 81, 60, red, 2e-3);
}

#[test]
fn effects_follow_their_order_and_masks() {
    let mut s = Set::new(320, 180);
    let mut m = mask(9, MaskShape::Rectangle);
    m.cuts_layer = false;
    m.params.insert("center".into(), [0.25, 0.5].into());
    m.params.insert("size".into(), [0.5, 1.0].into());
    let id = s.solid("#cc3333", |c| {
        let mut e = effect(1, "invert", &[]);
        e.masks.push(9);
        c.effects.push(e);
        c.masks.push(m);
    });
    let f = s.at(0);
    check(&f, 100, 90, [0.2, 0.8, 0.8, 1.0], 2e-3);
    check(&f, 200, 90, [0.8, 0.2, 0.2, 1.0], 2e-3);
    // A shadow falls outside a cut layer.
    s.seq().settings.background = "#ffffff".into();
    s.edit(id, |c| {
        c.effects = vec![effect(2, "drop_shadow", &[("distance", 20.0.into()), ("angle", 0.0.into()), ("blur", 0.0.into()), ("color", "#000000".into())])];
        c.masks[0].cuts_layer = true;
        set(c, "scale", 50.0);
    });
    let f = s.at(0);
    save("shadow", &f);
    check(&f, 100, 90, [0.8, 0.2, 0.2, 1.0], 2e-3);
    let p = f.at(165, 90);
    assert!(p[0] < 0.1 && p[1] < 0.1, "the shadow is missing: {p:?}");
    check(&f, 200, 90, WHITE, 2e-3);
}

#[test]
fn node_graphs_replace_the_stack() {
    let mut s = Set::new(64, 36);
    s.solid("#0000ff", |_| {});
    let node = |id: Id, kind: NodeKind, inputs: &[Option<Id>], params: &[(&str, Value)]| Node {
        id,
        kind,
        params: params.iter().map(|(k, v)| (k.to_string(), v.clone().into())).collect(),
        inputs: inputs.to_vec(),
        position: [0.0; 2],
    };
    let id = s.solid("#ff0000", |c| {
        c.graph = Some(Arc::new(Graph {
            nodes: vec![
                node(1, NodeKind::Source, &[], &[]),
                node(2, NodeKind::Backdrop, &[], &[]),
                node(3, NodeKind::Merge, &[Some(2), Some(1)], &[("mode", "add".into()), ("mix", 50.0.into())]),
            ],
            output: 3,
        }))
    });
    check(&s.at(0), 5, 5, [0.5, 0.0, 1.0, 1.0], 2e-3);
    s.edit(id, |c| {
        let g = Arc::make_mut(c.graph.as_mut().unwrap());
        g.nodes.push(node(4, NodeKind::Generator("solid".into()), &[], &[("color", "#404040".into())]));
        g.nodes.push(node(5, NodeKind::Matte, &[Some(4)], &[("channel", "red".into()), ("invert", true.into())]));
        g.nodes.push(node(6, NodeKind::Merge, &[Some(2), Some(1), Some(5)], &[]));
        g.output = 6;
    });
    let k = 1.0 - 64.0 / 255.0;
    check(&s.at(0), 5, 5, [k, 0.0, 1.0 - k, 1.0], 2e-3);
    // A loop in the graph must not hang.
    s.edit(id, |c| Arc::make_mut(c.graph.as_mut().unwrap()).nodes[2].inputs = vec![Some(6), Some(3)]);
    s.at(0);
}

// Depth

#[test]
fn parallel_layers_keep_their_order_when_the_camera_turns() {
    let mut s = Set::new(320, 180);
    s.solid("#ff0000", |c| c.three_d = true);
    // A small layer a little in front of a large one, at its far side.
    s.solid("#00ff00", |c| {
        c.three_d = true;
        set(c, "scale", 10.0);
        set(c, "position", [-100.0, 0.0]);
        set(c, "z", -2.0);
    });
    // And one in the same plane as the large one, on a higher track.
    s.solid("#0000ff", |c| {
        c.three_d = true;
        set(c, "scale", 10.0);
        set(c, "position", [100.0, 0.0]);
    });
    let camera = s.put(Content::Camera, 0, 100, |_| ());
    for x in [-160.0, 0.0, 160.0] {
        s.edit(camera, |c| {
            c.params.insert("position".into(), [x, 0.0].into());
        });
        let f = s.at(0);
        let count = |want: fn(&Px) -> bool| f.pixels().iter().filter(|p| want(p)).count();
        assert!(count(|p| p[1] > 0.9) > 100, "the small layer is hidden with the camera at {x}");
        assert!(count(|p| p[2] > 0.9) > 100, "the layer of the higher track is hidden with the camera at {x}");
    }
}

#[test]
fn cameras_see_depth() {
    let mut s = Set::new(320, 180);
    let far = s.solid("#ff0000", |c| {
        c.three_d = true;
        set(c, "scale", 50.0);
        set(c, "z", 1000.0);
    });
    let near = s.solid("#00ff00", |c| {
        c.three_d = true;
        set(c, "scale", 25.0);
        set(c, "position", [30.0, 0.0]);
    });
    let f = s.at(0);
    save("depth", &f);
    let wide = |id: Id, s: &Set| {
        let b = s.r.clip_box(&s.p, id, 0).unwrap();
        b.corners[1][0] - b.corners[0][0]
    };
    assert!((wide(near, &s) - 80.0).abs() < 1e-6);
    assert!(wide(far, &s) < 100.0);
    check(&f, 200, 90, [0.0, 1.0, 0.0, 1.0], 0.0);
    // Order in depth wins over track order.
    s.edit(far, |c| set(c, "z", -100.0));
    check(&s.at(0), 200, 90, [1.0, 0.0, 0.0, 1.0], 0.0);
    // Unless a flat layer keeps them apart.
    s.edit(far, |c| c.three_d = false);
    check(&s.at(0), 200, 90, [0.0, 1.0, 0.0, 1.0], 0.0);
    s.edit(far, |c| {
        c.three_d = true;
        set(c, "z", 0.0);
    });
    s.edit(near, |c| {
        set(c, "rotation_y", 50.0);
        set(c, "position", [0.0, 0.0]);
        set(c, "scale", 60.0);
        set(c, "z", -20.0);
    });
    let before = wide(far, &s);
    s.put(Content::Camera, 0, 100, |c| {
        c.params.insert("position".into(), [0.0, 0.0].into());
        c.params.insert("z".into(), (-500.0).into());
    });
    let f = s.at(0);
    save("camera", &f);
    let after = wide(far, &s);
    assert!((after / before - 2.0).abs() < 0.8 && after > before, "{before} {after}");
}

#[test]
fn moving_clips_smear_only_when_asked() {
    let mut s = Set::new(320, 180);
    let id = s.solid("#ffffff", |c| {
        set(c, "scale", 10.0);
        set(c, "position", keys(&[(0, [-100.0, 0.0].into()), (10, [100.0, 0.0].into())]));
    });
    let sharp = s.at(5);
    s.edit(id, |c| c.motion_blur = true);
    let soft = s.at(5);
    save("motion", &soft);
    // 20 pixels a frame, open for half of it: 32 wide becomes 42, centred at the same place.
    let row: Vec<f32> = (0..320).map(|x| soft.at(x, 90)[0]).collect();
    let sum: f32 = row.iter().sum();
    assert!((sum - 32.0).abs() < 0.4, "{sum}");
    let first = row.iter().position(|v| *v > 0.01).unwrap() as i32;
    let last = row.iter().rposition(|v| *v > 0.01).unwrap() as i32;
    assert!((first - 139).abs() <= 1 && (last - 180).abs() <= 1, "{first} {last}");
    assert!((row[144] - 0.5).abs() < 0.12, "{}", row[144]);
    assert!(apart(&sharp, &soft) > 0.3);
    assert!(apart(&s.with(5, Options { draft: true, ..Default::default() }), &sharp) < 1e-5);
    // Standing still it is sharp.
    let still = s.at(50);
    s.edit(id, |c| c.motion_blur = false);
    assert_eq!(apart(&still, &s.at(50)), 0.0);
}

// Picking and thumbnails

#[test]
fn clicks_find_the_visible_clip() {
    let mut s = Set::new(320, 180);
    let back = s.solid("#333333", |_| {});
    let d = s.media("disc", 100, 100, 0.0);
    let disc = s.put(d, 0, 100, |c| set(c, "fit", "none"));
    s.put(Content::Adjustment, 0, 100, |_| {});
    let hit = |s: &Set, p: [f64; 2]| s.r.clip_at(&s.p, s.p.active_sequence, 0, p);
    assert_eq!(hit(&s, [0.0, 0.0]), Some(disc));
    // Inside the box of the disc and outside its picture.
    assert_eq!(hit(&s, [46.0, 46.0]), Some(back));
    assert_eq!(hit(&s, [-150.0, 80.0]), Some(back));
    assert_eq!(hit(&s, [400.0, 0.0]), None);
    assert_eq!(s.r.clips_at(&s.p, s.p.active_sequence, 0, [0.0, 0.0]), vec![disc, back]);
    s.edit(disc, |c| set(c, "opacity", 0.0));
    assert_eq!(hit(&s, [0.0, 0.0]), Some(back));
}

#[test]
fn single_clips_ignore_their_place() {
    let mut s = Set::new(320, 180);
    let m = s.media("card", 200, 200, 10.0);
    let id = s.put(m, 0, 100, |c| {
        set(c, "position", [500.0, 0.0]);
        set(c, "opacity", 10.0);
        set(c, "crop_left", 50.0);
    });
    let f = s.r.render_clip(&s.p, id, 5, Options::default()).unwrap();
    assert_eq!(f.size(), (180, 180));
    check(&f, 20, 90, [0.0; 4], 0.0);
    check(&f, 177, 177, [0.1, 0.3, 1.0, 1.0], 0.02);
    let null = s.put(Content::Null, 0, 10, |_| {});
    assert!(s.r.render_clip(&s.p, null, 0, Options::default()).is_none());
}

// Work and order

#[test]
fn hidden_layers_are_not_decoded() {
    let mut s = Set::new(320, 180);
    let (a, b, c) = (s.media("card", 320, 180, 10.0), s.media("card", 320, 180, 10.0), s.media("card", 320, 180, 10.0));
    s.put(a, 0, 100, |_| {});
    let top = s.put(b, 0, 100, |_| {});
    s.put(c, 0, 100, |c| set(c, "position", [1000.0, 0.0]));
    s.at(3);
    let ids: Vec<Id> = s.asked().iter().map(|a| a.0).collect();
    assert_eq!(ids, vec![s.p.media[1].id]);
    s.edit(top, |c| set(c, "opacity", 99.0));
    s.at(3);
    assert_eq!(s.asked().len(), 2);
}

#[test]
fn frames_do_not_depend_on_threads_or_order() {
    let mut s = busy();
    s.put(Content::Generator { kind: "title".into() }, 0, 100, |c| {
        c.params.insert("text".into(), "Hello there".into());
        c.effects.push(effect(77, "drop_shadow", &[]));
    });
    let pool = |n: usize| rayon::ThreadPoolBuilder::new().num_threads(n).build().unwrap();
    let list: Vec<Frame> = pool(1).install(|| (0..60).step_by(12).map(|f| s.at(f)).collect());
    save("title", &list[2]);
    s.r.clear();
    pool(4).install(|| {
        for (i, f) in (0..60).step_by(12).enumerate().collect::<Vec<_>>().into_iter().rev() {
            assert!(s.at(f).pixels() == list[i].pixels(), "frame {f} differs");
        }
    });
    // Drawing again from the cache gives the same picture.
    assert!(s.at(24).pixels() == list[2].pixels());
}

#[test]
fn missing_media_shows_a_card() {
    let mut s = Set::new(640, 360);
    let m = s.media("gone", 640, 360, 10.0);
    let id = s.put(m, 0, 100, |c| c.name = "holiday.mov".into());
    let f = s.at(0);
    save("offline", &f);
    // The words stand in the middle, on two lines: what is wrong, and which file.
    let lines = (0..360).map(|y| (0..640).any(|x| f.at(x, y)[0] > 0.4)).collect::<Vec<_>>();
    let rows = (1..360).filter(|y| lines[*y] && !lines[*y - 1]).count();
    assert!(rows >= 2 && lines[150..210].iter().any(|l| *l), "{rows} lines of text");
    assert!(f.at(5, 5)[0] < 0.2 && f.at(5, 5)[3] == 1.0);
    s.edit(id, |c| c.content = Content::Media { media: 12345 });
    s.at(0);
    s.edit(id, |c| c.content = Content::Generator { kind: "unheard_of".into() });
    check(&s.at(0), 100, 100, BLACK, 0.0);
    // Odd numbers must not end in a crash.
    s.edit(id, |c| {
        set(c, "scale", 0.0);
        set(c, "skew", 90.0);
    });
    s.at(0);
    s.edit(id, |c| set(c, "scale", 1e7));
    s.at(0);
    let f = s.r.render(&s.p, 999, 0, Options::default());
    assert_eq!(f.size(), (1920, 1080));
}

#[test]
fn hdr_turns_into_sdr_for_the_preview() {
    let mut s = Set::new(32, 18);
    s.seq().settings.color = ColorMode::Hdr10;
    s.solid("#ff0000", |_| {});
    s.solid("#ffffff", |c| {
        c.blend = Blend::Add;
        set(c, "crop_left", 50.0);
    });
    let f = s.at(0);
    assert!(f.at(30, 9)[0] > 1.2, "{:?}", f.at(30, 9));
    let p = s.with(0, Options { sdr_preview: true, ..Default::default() });
    assert!(p.pixels().iter().all(|p| p.iter().all(|v| (0.0..=1.0).contains(v))));
    // Red is red again after the way through the wide colours.
    let r = p.at(3, 9);
    assert!(r[0] > 0.8 && r[1] < 0.1 && r[2] < 0.1, "{r:?}");
}

#[test]
fn mean_difference_between_sizes_is_small() {
    let s = busy();
    let full = s.at(20);
    let half = s.with(20, Options { scale: 0.5, ..Default::default() });
    save("half", &half);
    assert!(mean(&full.resized(160, 90), &half) < 0.12);
}

#[test]
fn a_scene_with_everything() {
    let mut s = Set::new(640, 360);
    s.seq().settings.background = "#202838".into();
    for (i, (x, z, r)) in [(-230.0, 700.0, 35.0), (-60.0, 250.0, -20.0), (90.0, 0.0, 15.0), (230.0, -350.0, -35.0)].into_iter().enumerate() {
        let m = s.media("card", 640, 360, 10.0);
        s.put(m, 0, 100, |c| {
            c.src_in = i as f64;
            c.three_d = true;
            set(c, "position", [x, 20.0]);
            set(c, "z", z);
            set(c, "rotation_y", r);
            set(c, "scale", 40.0);
            set(c, "corner_radius", 40.0);
            c.effects.push(effect(500 + i as Id, "color", &[("saturation", 60.0.into())]));
        });
    }
    let look = s.put(Content::Adjustment, 0, 100, |c| {
        c.effects = vec![effect(601, "color", &[("contrast", 25.0.into()), ("temperature", 20.0.into())]), effect(602, "vignette", &[])];
    });
    s.put(Content::Camera, 0, 100, |c| {
        c.params.insert("aperture".into(), 30.0.into());
        c.params.insert("focus".into(), 1000.0.into());
        c.params.insert("position".into(), [0.0, -120.0].into());
    });
    s.put(Content::Generator { kind: "title".into() }, 0, 100, |c| {
        c.params.insert("text".into(), "Depth of field".into());
        c.params.insert("size".into(), 44.0.into());
        set(c, "position", [0.0, 130.0]);
        c.effects.push(effect(701, "drop_shadow", &[]));
    });
    let f = s.at(30);
    save("scene", &f);
    save("scene_draft", &s.with(30, Options { draft: true, ..Default::default() }));
    s.edit(look, |c| c.enabled = false);
    assert!(mean(&f, &s.at(30)) > 0.02);
}

#[test]
fn turning_layers_blur_along_their_arc() {
    let mut s = Set::new(640, 360);
    let m = s.media("card", 640, 360, 10.0);
    let id = s.put(m, 0, 100, |c| {
        set(c, "scale", 60.0);
        set(c, "rotation", keys(&[(0, 0.0.into()), (30, 360.0.into())]));
        set(c, "corner_radius", 60.0);
    });
    let sharp = s.at(3);
    s.edit(id, |c| c.motion_blur = true);
    let soft = s.at(3);
    save("arc_sharp", &sharp);
    save("arc", &soft);
    // The middle hardly moves and the ends move most.
    let near = (0..20).map(|i| (sharp.at(310 + i, 180)[0] - soft.at(310 + i, 180)[0]).abs()).fold(0.0, f32::max);
    assert!(near < 0.35, "{near}");
    assert!(mean(&sharp, &soft) > 0.02);
    // Light is neither lost nor added.
    let sum = |f: &Frame| f.pixels().iter().map(|p| p[1]).sum::<f32>();
    assert!((sum(&sharp) / sum(&soft) - 1.0).abs() < 0.01, "{} {}", sum(&sharp), sum(&soft));
}

/// Every effect, transition and generator at its default settings, on layers that are cut, turned and scaled.
#[test]
fn everything_in_the_registry_can_be_drawn() {
    let sane = |f: &Frame, what: &str| {
        assert!(f.pixels().iter().all(|p| p.iter().all(|v| v.is_finite()) && (0.0..=1.0001).contains(&p[3])), "{what} gives broken pixels")
    };
    let draft = Options { draft: true, scale: 0.4, transparent: true, ..Default::default() };
    for def in vv_core::registry::EFFECTS.iter() {
        let mut s = Set::new(160, 90);
        let m = s.media("card", 100, 100, 10.0);
        s.put(m, 0, 60, |c| {
            set(c, "rotation", 20.0);
            set(c, "scale", 70.0);
            set(c, "corner_radius", 12.0);
            c.effects.push(effect(1, def.kind, &[]));
        });
        s.put(Content::Adjustment, 0, 60, |c| c.effects.push(effect(2, def.kind, &[])));
        sane(&s.at(12), def.kind);
        sane(&s.with(12, draft), def.kind);
    }
    for def in vv_core::registry::TRANSITIONS.iter() {
        let mut s = Set::new(160, 90);
        let (a, b) = (s.media("card", 160, 90, 10.0), s.media("disc", 90, 90, 0.0));
        let l = s.put(a, 0, 20, |_| {});
        let r = s.also(b, 20, 20, |_| {});
        let t = Transition {
            id: 77,
            kind: def.kind.into(),
            left: Some(l),
            right: Some(r),
            duration: 12,
            align: Align::Center,
            ease: Ease::EaseInOut,
            params: Default::default(),
        };
        Arc::make_mut(&mut s.seq().tracks[0]).transitions.push(t);
        for f in [14, 19, 25] {
            sane(&s.at(f), def.kind);
        }
        sane(&s.with(19, draft), def.kind);
    }
    for def in vv_core::registry::GENERATORS.iter() {
        let mut s = Set::new(160, 90);
        let id = s.put(Content::Generator { kind: def.kind.into() }, 0, 60, |c| set(c, "rotation", 10.0));
        sane(&s.at(30), def.kind);
        sane(&s.with(30, draft), def.kind);
        let b = s.r.clip_box(&s.p, id, 30).unwrap_or_else(|| panic!("{} has no box", def.kind));
        assert!(b.size[0] > 0.0 && b.size[1] > 0.0, "{} has an empty box", def.kind);
        s.r.clip_at(&s.p, s.p.active_sequence, 30, [0.0, 0.0]);
    }
}

/// Prints times. Run with `cargo test --release -p vv-render --test compose -- --ignored --nocapture speed`.
#[test]
#[ignore = "takes time and only prints"]
fn speed() {
    let time = |name: &str, s: &Set, o: Options, frames: std::ops::Range<i64>| {
        s.with(frames.start, o);
        let mut list: Vec<f64> = frames
            .map(|f| {
                let t = std::time::Instant::now();
                std::hint::black_box(s.with(f, o));
                t.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        list.sort_by(f64::total_cmp);
        println!("{name:44} best {:6.1} ms, median {:6.1} ms", list[0], list[list.len() / 2]);
    };
    let full = Options::default();
    let draft = Options { draft: true, scale: 0.5, ..full };
    let still = |s: &mut Set, w, h, f: &dyn Fn(&mut Clip)| {
        let m = s.media("count", w, h, 0.0);
        s.put(m, 0, 1000, f)
    };
    // Flat pictures cost next to nothing to draw, but the fake must not draw them again for every frame.
    struct Kept(Fake, Mutex<std::collections::HashMap<(Id, (usize, usize)), Arc<Frame>>>);
    impl Sources for Kept {
        fn picture(&self, m: &MediaItem, t: f64, max: (usize, usize), mode: ColorMode) -> Option<Arc<Frame>> {
            Some(self.1.lock().unwrap().entry((m.id, max)).or_insert_with(|| self.0.picture(m, t, max, mode).unwrap()).clone())
        }
        fn lut(&self, _: &str) -> Option<Arc<Lut>> {
            None
        }
    }
    let new = || {
        let mut s = Set::new(1920, 1080);
        s.r = Renderer::new(Arc::new(Kept(Fake::default(), Default::default())));
        s
    };
    let mut s = new();
    let id = still(&mut s, 1920, 1080, &|_| {});
    time("one full clip", &s, full, 0..30);
    time("one full clip, half size", &s, draft, 0..30);
    s.edit(id, |c| c.effects.push(effect(1, "color", &[("contrast", 20.0.into()), ("exposure", 0.2.into())])));
    s.r.clear();
    time("one full clip with colour, cached still", &s, full, 0..30);
    s.edit(id, |c| c.effects[0].params.insert("exposure".into(), keys(&[(0, 0.0.into()), (900, 1.0.into())])).map_or((), drop));
    time("one full clip with changing colour", &s, full, 0..30);
    let mut s = new();
    still(&mut s, 1920, 1080, &|_| {});
    let id = still(&mut s, 1920, 1080, &|c| set(c, "scale", 50.0));
    time("two layers, still overlay at half", &s, full, 0..30);
    s.edit(id, |c| {
        c.transform.insert("position".into(), keys(&[(0, [-300.0, 0.0].into()), (900, [600.0, 100.0].into())]));
        c.transform.insert("scale".into(), keys(&[(0, 40.0.into()), (900, 90.0.into())]));
    });
    time("two layers, moving and growing overlay", &s, full, 0..30);
    time("the same, half size draft", &s, draft, 0..30);
    s.edit(id, |c| set(c, "rotation", 10.0));
    time("the same, turned", &s, full, 0..30);
    s.edit(id, |c| {
        set(c, "corner_radius", 40.0);
        c.effects.push(effect(2, "drop_shadow", &[]));
    });
    time("the same, round with a shadow", &s, full, 0..20);
    s.edit(id, |c| {
        c.effects.clear();
        c.motion_blur = true;
        c.transform.insert("position".into(), keys(&[(0, [-900.0, 0.0].into()), (60, [900.0, 100.0].into())]));
    });
    time("the same, with motion blur", &s, full, 0..20);
    s.edit(id, |c| {
        c.motion_blur = false;
        c.three_d = true;
        set(c, "rotation_y", 30.0);
    });
    time("the same, in depth", &s, full, 0..20);
    let mut s = new();
    still(&mut s, 1920, 1080, &|_| {});
    for mode in [Blend::Screen, Blend::Multiply, Blend::SoftLight, Blend::Luminosity] {
        let id = still(&mut s, 1920, 1080, &|c| {
            c.blend = mode;
            set(c, "opacity", 50.0);
        });
        time(&format!("full overlay with {}", mode.key()), &s, full, 0..20);
        s.edit(id, |c| c.enabled = false);
    }
    let mut s = new();
    still(&mut s, 1920, 1080, &|_| {});
    s.put(Content::Generator { kind: "title".into() }, 0, 1000, |c| {
        c.params.insert("text".into(), "A title over a picture".into());
        c.effects.push(effect(3, "drop_shadow", &[]));
    });
    time("a resting title with a shadow", &s, full, 100..130);
    time("a title coming in", &s, full, 0..20);
}
