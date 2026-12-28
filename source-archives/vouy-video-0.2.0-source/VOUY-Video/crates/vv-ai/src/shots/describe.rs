//! Turns the numbers and a few pictures of a shot into words, a score and a descriptor.

use super::look::{Look, Stats};
use super::motion::Move;
use crate::{faces, matte};
use std::sync::Arc;
use vv_core::Shot;
use vv_frame::Frame;

/// How the picture moved during a shot.
#[derive(Default)]
pub(super) struct Travel {
    pub moves: Vec<Move>,
    /// Seconds between two compared pictures.
    pub gap: f64,
    /// Mean difference from picture to picture, 0 to 255.
    pub change: f32,
}

pub(super) struct Job {
    pub span: [f64; 2],
    /// Pictures with their place in the shot.
    pub kept: Vec<(usize, Arc<Frame>)>,
    pub stats: Vec<Stats>,
    pub travel: Travel,
}

impl Job {
    pub fn run(self) -> Shot {
        shot(self.span, &self.kept, &self.stats, &self.travel)
    }
}

pub(super) fn shot(span: [f64; 2], kept: &[(usize, Arc<Frame>)], stats: &[Stats], travel: &Travel) -> Shot {
    let mean = |f: &dyn Fn(&Stats) -> f32| stats.iter().map(f).sum::<f32>() / stats.len().max(1) as f32;
    let color: [f32; 3] = std::array::from_fn(|c| mean(&|s| s.color[c]));
    let brightness = mean(&|s| s.light);
    let colorfulness = mean(&|s| s.colorfulness);
    let edges = mean(&|s| s.edges);
    // The better half counts, so a rack of focus does not make a shot soft.
    let mut crisp: Vec<f32> = stats.iter().map(|s| s.sharpness).collect();
    let k = crisp.len() * 7 / 10;
    let sharpness = if crisp.is_empty() { 0.0 } else { *crisp.select_nth_unstable_by(k, f32::total_cmp).1 };
    let camera = Camera::of(travel);
    let seconds = span[1] - span[0];

    // The clearest picture near the middle stands for the shot.
    let middle = stats.len() as f32 / 2.0;
    let worth = |i: usize| stats.get(i).map_or(0.0, |s| s.sharpness + s.contrast) - (i as f32 - middle).abs() / middle.max(1.0) * 0.5;
    let key = kept.iter().max_by(|a, b| worth(a.0).total_cmp(&worth(b.0)));
    let looks = (seconds / 1.2).ceil().clamp(1.0, 5.0) as usize;
    let picked: Vec<&(usize, Arc<Frame>)> =
        if kept.len() <= looks { kept.iter().collect() } else { (0..looks).map(|i| &kept[(i * 2 + 1) * kept.len() / (looks * 2)]).collect() };
    let mut seen: Vec<Vec<[f32; 4]>> =
        picked.iter().map(|k| faces::look(&k.1, super::SIZE).into_iter().filter(|f| f.1 > 0.7 || f.0[2] * f.0[3] > 0.004).map(|f| f.0).collect()).collect();
    // The usual number of faces, from the picture that shows them best.
    seen.sort_by_key(Vec::len);
    let usual = seen.get(seen.len() / 2).map_or(0, Vec::len);
    let area = |v: &[[f32; 4]]| v.iter().map(|f| f[2] * f[3]).sum::<f32>();
    let mut found = seen.into_iter().filter(|v| v.len() == usual).max_by(|a, b| area(a).total_cmp(&area(b))).unwrap_or_default();
    found.sort_by(|a, b| (b[2] * b[3]).total_cmp(&(a[2] * a[3])));

    let subject = key.map(|k| Spot::find(&k.1)).unwrap_or_default();
    let focus = focus(&found, &subject, travel);
    let motion = 1.0 - (-(camera.speed * 1.6 + camera.own * 6.0 + (travel.change - 1.5).max(0.0) * 0.018)).exp();
    let look = key.map(|k| Look::new(&k.1));
    let scene = look.as_ref().map(Scene::of).unwrap_or_default();
    let tags = tags(&Seen { color, brightness, colorfulness, edges, motion, seconds, faces: &found, subject: &subject, scene: &scene });
    let score = score(brightness, stats, sharpness, colorfulness, motion, seconds, &camera, &found, &subject);
    Shot {
        start: round(span[0]),
        end: round(span[1]),
        brightness,
        motion,
        sharpness,
        colorfulness,
        color,
        focus,
        faces: found,
        camera: camera.word.into(),
        tags,
        score,
        descriptor: look.as_ref().map(descriptor).unwrap_or_default(),
    }
}

/// Longest side of the picture for finding the subject. Enough for its place and size.
const SEE: usize = 160;

/// Times are kept to a tenth of a millisecond.
fn round(v: f64) -> f64 {
    (v * 1e4).round() / 1e4
}

struct Camera {
    word: &'static str,
    /// Widths of the frame per second.
    speed: f32,
    own: f32,
    shake: f32,
}

impl Camera {
    fn of(t: &Travel) -> Camera {
        let moves: Vec<&Move> = t.moves.iter().filter(|m| m.trust > 0.25).collect();
        let per = 1.0 / t.gap.max(1e-3) as f32;
        let n = moves.len() as f32;
        let own = t.moves.iter().map(|m| m.own.min(0.1)).sum::<f32>() / t.moves.len().max(1) as f32 * per;
        if n < 3.0 {
            let speed = moves.iter().map(|m| m.x.hypot(m.y)).sum::<f32>() / n.max(1.0) * per;
            return Camera { word: "static", speed, own, shake: 0.0 };
        }
        let mean = |f: &dyn Fn(&Move) -> f32| moves.iter().map(|m| f(m)).sum::<f32>() / n * per;
        let (x, y, zoom) = (mean(&|m| m.x), mean(&|m| m.y), mean(&|m| m.zoom));
        let (ax, ay, az) = (mean(&|m| m.x.abs()), mean(&|m| m.y.abs()), mean(&|m| m.zoom.abs()));
        let speed = mean(&|m| m.x.hypot(m.y) + m.zoom.abs() * 0.3);
        // Shake is what is left when the slow part of the path is taken away.
        let shake = moves.windows(3).map(|w| (w[1].x - (w[0].x + w[2].x) / 2.0).hypot(w[1].y - (w[0].y + w[2].y) / 2.0)).sum::<f32>() / (n - 2.0) * per;
        let steady = |m: f32, a: f32| m.abs() > a * 0.62;
        let (px, py, pz) = (
            if steady(x, ax) { x.abs() / 0.022 } else { 0.0 },
            if steady(y, ay) { y.abs() / 0.022 } else { 0.0 },
            if steady(zoom, az) { zoom.abs() / 0.022 } else { 0.0 },
        );
        let top = px.max(py).max(pz);
        // The picture moves against the camera.
        let word = if top >= 1.0 && top == pz {
            if zoom > 0.0 { "push in" } else { "pull out" }
        } else if top >= 1.0 && top == px {
            if x < 0.0 { "pan right" } else { "pan left" }
        } else if top >= 1.0 {
            if y < 0.0 { "tilt down" } else { "tilt up" }
        } else if shake > 0.02 || speed > 0.035 {
            "handheld"
        } else {
            "static"
        };
        Camera { word, speed, own, shake }
    }
}

/// Where the subject is and how much of the picture it fills.
#[derive(Default)]
pub(super) struct Spot {
    pub at: [f32; 2],
    area: f32,
    /// How clearly there is one, 0 to 1.
    pub sure: f32,
}

impl Spot {
    pub fn find(frame: &Frame) -> Spot {
        matte::guess(frame, SEE).map(|m| Spot::of(&m)).unwrap_or_default()
    }

    fn of(m: &matte::Mask) -> Spot {
        let (mut across, mut down) = (vec![0f32; m.w], vec![0f32; m.h]);
        let (mut sum, mut firm) = (0f32, 0f32);
        for (i, v) in m.v.iter().enumerate().filter(|v| *v.1 > 0.35) {
            across[i % m.w] += v;
            down[i / m.w] += v;
            sum += v;
            firm += v * v;
        }
        let area = sum / m.v.len() as f32;
        if area < 0.002 {
            return Spot::default();
        }
        // The middle of the mass rather than the mean, so that the larger of two things wins instead of the gap between them.
        let middle = |v: &[f32]| {
            let mut left = sum / 2.0;
            for (i, x) in v.iter().enumerate() {
                if *x >= left && *x > 0.0 {
                    return (i as f32 + left / x) / v.len() as f32;
                }
                left -= x;
            }
            0.5
        };
        Spot { at: [middle(&across), middle(&down)], area, sure: firm / sum * (area / 0.015).min(1.0) }
    }
}

fn focus(faces: &[[f32; 4]], subject: &Spot, travel: &Travel) -> [f32; 2] {
    let (mut x, mut y, mut w) = (0.5 * 0.15, 0.5 * 0.15, 0.15);
    let mut add = |px: f32, py: f32, k: f32| (x, y, w) = (x + px * k, y + py * k, w + k);
    if let Some(big) = faces.first() {
        // Faces that are nearly as large share the focus.
        for f in faces.iter().filter(|f| f[2] * f[3] > big[2] * big[3] * 0.45) {
            add(f[0] + f[2] / 2.0, f[1] + f[3] * 0.55, 4.0 * (f[2] * f[3] / (big[2] * big[3])));
        }
    }
    add(subject.at[0], subject.at[1], subject.sure * if faces.is_empty() { 2.0 } else { 0.4 });
    let moved = travel.moves.iter().fold([0f32; 3], |s, m| [s[0] + m.place[0], s[1] + m.place[1], s[2] + m.place[2]]);
    if moved[2] > 1e-6 {
        let strong = (moved[2] / travel.moves.len() as f32 * 6.0).min(1.0);
        add(moved[0] / moved[2], moved[1] / moved[2], strong * if faces.is_empty() { 0.8 } else { 0.2 });
    }
    [(x / w).clamp(0.02, 0.98), (y / w).clamp(0.02, 0.98)]
}

/// Shares of the picture by colour and place.
#[derive(Default)]
struct Scene {
    /// Red, orange, yellow, green, teal, blue, purple, pink.
    hues: [f32; 8],
    white: f32,
    black: f32,
    sky: f32,
    water: f32,
    /// Small bright parts in a dark picture.
    lamps: f32,
    warmth: f32,
}

const HUES: [&str; 8] = ["red", "orange", "yellow", "green", "teal", "blue", "purple", "pink"];

/// Hue in degrees, saturation and value.
pub(crate) fn hsv(c: [f32; 3]) -> [f32; 3] {
    let (top, low) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    let d = top - low;
    if d < 1e-5 {
        return [0.0, 0.0, top];
    }
    let h = if top == c[0] {
        (c[1] - c[2]) / d
    } else if top == c[1] {
        2.0 + (c[2] - c[0]) / d
    } else {
        4.0 + (c[0] - c[1]) / d
    };
    [(h * 60.0).rem_euclid(360.0), d / top, top]
}

/// Name of a hue in [`HUES`].
pub(crate) fn hue_index(h: f32) -> usize {
    match h {
        h if !(14.0..345.0).contains(&h) => 0,
        h if h < 42.0 => 1,
        h if h < 68.0 => 2,
        h if h < 160.0 => 3,
        h if h < 195.0 => 4,
        h if h < 255.0 => 5,
        h if h < 295.0 => 6,
        _ => 7,
    }
}

impl Scene {
    fn of(l: &Look) -> Scene {
        let mut s = Scene::default();
        let n = l.y.len() as f32;
        let (mut across, mut down, mut wet) = (0f32, 0f32, 0f32);
        for i in 0..l.y.len() {
            let (x, y) = (i % l.w, i / l.w);
            let light = l.y[i] as f32 / 255.0;
            let b = light + (l.cb[i] as f32 - 128.0) / 137.0;
            let r = light + (l.cr[i] as f32 - 128.0) / 162.0;
            let g = (light - 0.2126 * r - 0.0722 * b) / 0.7152;
            let c = [r, g, b].map(|v| v.clamp(0.0, 1.0));
            let [h, sat, v] = hsv(c);
            s.warmth += (r - b) / n;
            if v < 0.12 {
                s.black += 1.0 / n;
            } else if sat < 0.13 && v > 0.8 {
                s.white += 1.0 / n;
            } else if sat > 0.24 && v > 0.16 {
                s.hues[hue_index(h)] += (sat * 1.6).min(1.0) / n;
            }
            if light > 0.6 {
                s.lamps += 1.0 / n;
            }
            let step = |a: usize, b: usize| l.y[a].abs_diff(l.y[b]) as f32;
            let (dx, dy) = (if x + 1 < l.w { step(i, i + 1) } else { 0.0 }, if y + 1 < l.h { step(i, i + l.w) } else { 0.0 });
            let up = (y as f32 + 0.5) / l.h as f32;
            if up < 0.4 && (188.0..250.0).contains(&h) && sat > 0.14 && v > 0.42 && dx + dy < 14.0 {
                s.sky += 1.0 / (n * 0.4);
            }
            if up > 0.35 && (150.0..250.0).contains(&h) && sat > 0.12 && v > 0.1 {
                wet += 1.0 / (n * 0.65);
                (across, down) = (across + dx, down + dy);
            }
        }
        // Ripples lie flat, so light changes more from top to bottom than from side to side.
        let ripple = ((down / across.max(1.0) - 1.05) / 0.5).clamp(0.0, 1.0);
        let rough = (down / (wet * n * 0.65).max(1.0) / 5.0).min(1.0);
        s.water = wet * ripple * rough;
        s
    }
}

struct Seen<'a> {
    color: [f32; 3],
    brightness: f32,
    colorfulness: f32,
    edges: f32,
    motion: f32,
    seconds: f64,
    faces: &'a [[f32; 4]],
    subject: &'a Spot,
    scene: &'a Scene,
}

fn tags(s: &Seen) -> Vec<String> {
    let mut t: Vec<&str> = vec![];
    let sky = s.scene.sky > 0.4 && s.brightness > 0.28;
    let water = s.scene.water > if sky { 0.5 } else { 0.35 };
    let plants = s.scene.hues[3] > 0.22;
    if s.brightness < 0.24 && s.scene.lamps > 0.0015 && s.scene.lamps < 0.12 {
        t.push("night");
    } else if s.brightness > 0.33 && (sky || plants && s.brightness > 0.36) {
        t.push("day");
    }
    if s.brightness > 0.62 {
        t.push("bright");
    } else if s.brightness < 0.22 {
        t.push("dark");
    }
    let tint = s.scene.warmth / s.brightness.max(0.1);
    if tint > 0.16 {
        t.push("warm");
    } else if tint < -0.1 {
        t.push("cool");
    }
    if sky {
        t.push("blue sky");
    }
    if water {
        t.push("water");
    }
    let mut hues: Vec<(usize, f32)> = s.scene.hues.iter().copied().enumerate().filter(|h| h.1 > 0.16).collect();
    hues.sort_by(|a, b| b.1.total_cmp(&a.1));
    t.extend(hues.iter().take(2).map(|h| HUES[h.0]));
    if s.colorfulness > 0.55 {
        t.push("colourful");
    } else if s.colorfulness < 0.08 && s.color.iter().all(|c| (c - s.brightness).abs() < 0.03) {
        t.push(if s.scene.white > 0.6 {
            "white"
        } else if s.scene.black > 0.6 {
            "black"
        } else {
            "grey"
        });
    }
    let big = s.faces.first().map_or(0.0, |f| f[3]);
    match s.faces.len() {
        0 => {}
        1 => t.push("face"),
        2..=5 => t.push("group"),
        _ => t.push("crowd"),
    }
    if big > 0.28 {
        t.push("close face");
    }
    if s.faces.is_empty() && s.subject.sure > 0.7 && s.subject.area > 0.3 {
        t.push("close up");
    } else if big < 0.09 && (s.subject.area < 0.05 || s.subject.sure < 0.4) && s.edges > 0.3 {
        t.push("wide");
    }
    if s.edges > 0.72 {
        t.push("busy");
    }
    if s.motion > 0.55 {
        t.push("fast");
    } else if s.motion < 0.14 && s.edges < 0.6 && s.seconds > 0.0 {
        t.push("calm");
    }
    t.into_iter().map(str::to_owned).collect()
}

#[allow(clippy::too_many_arguments)]
fn score(light: f32, stats: &[Stats], sharp: f32, colorful: f32, motion: f32, seconds: f64, camera: &Camera, faces: &[[f32; 4]], subject: &Spot) -> f32 {
    let contrast = stats.iter().map(|s| s.contrast).sum::<f32>() / stats.len().max(1) as f32;
    let exposed = 1.0 - ((light - 0.45).abs() / 0.45).powi(2).min(1.0);
    let depth = (contrast / 0.2).min(1.0);
    let life = 1.0 - ((motion - 0.35).abs() / 0.65).powi(2).min(1.0);
    let steady = 1.0 - ((camera.shake - 0.04) / 0.16).clamp(0.0, 1.0);
    let who = if faces.is_empty() { subject.sure * 0.6 } else { 0.7 + (faces[0][3] * 1.2).min(0.3) };
    let long = if seconds == 0.0 { 1.0 } else { (seconds as f32 / 1.5).min(1.0) };
    let s = 0.24 * sharp + 0.18 * exposed + 0.12 * depth + 0.10 * colorful.min(0.6) / 0.6 + 0.10 * life + 0.12 * steady + 0.14 * who;
    // Black, blank and very short pictures are never a good pick.
    let blank = (contrast / 0.03).min(1.0) * (light / 0.05).min(1.0);
    (s * blank * (0.5 + 0.5 * long)).clamp(0.0, 1.0)
}

/// 60 numbers: colours, layout and direction of edges. The cosine of two of them says how alike two shots look.
pub(super) fn descriptor(l: &Look) -> Vec<f32> {
    let mut colors = [0f32; 16];
    let mut turns = [0f32; 8];
    let (cols, rows) = (4, 3);
    let mut cells = vec![[0f32; 4]; cols * rows];
    let n = l.y.len() as f32;
    for i in 0..l.y.len() {
        let (x, y) = (i % l.w, i / l.w);
        let light = l.y[i] as f32 / 255.0;
        let (cb, cr) = ((l.cb[i] as f32 - 128.0) / 137.0, (l.cr[i] as f32 - 128.0) / 162.0);
        let (r, b) = (light + cr, light + cb);
        let g = (light - 0.2126 * r - 0.0722 * b) / 0.7152;
        let [h, s, _] = hsv([r, g, b].map(|v| v.clamp(0.0, 1.0)));
        let k = (s * 2.0).min(1.0) * (light * 4.0).min(1.0);
        colors[hue_index(h)] += k / n;
        colors[8 + ((light * 8.0) as usize).min(7)] += (1.0 - k) / n;
        let c = &mut cells[(y * rows / l.h) * cols + x * cols / l.w];
        *c = [c[0] + light, c[1] + cb, c[2] + cr, c[3] + 1.0];
        if x > 0 && x + 1 < l.w && y > 0 && y + 1 < l.h {
            let gx = l.y[i + 1] as f32 - l.y[i - 1] as f32;
            let gy = l.y[i + l.w] as f32 - l.y[i - l.w] as f32;
            let m = gx.hypot(gy);
            if m > 6.0 {
                turns[(((gy.atan2(gx) / std::f32::consts::PI + 1.0) * 8.0) as usize) % 8] += m;
            }
        }
    }
    let light = cells.iter().map(|v| v[0] / v[3].max(1.0)).sum::<f32>() / cells.len() as f32;
    let mut colors: Vec<f32> = colors.iter().map(|v| v.sqrt()).collect();
    let mut layout: Vec<f32> = cells.iter().flat_map(|v| [v[0] / v[3].max(1.0) - light, v[1] / v[3].max(1.0) * 2.0, v[2] / v[3].max(1.0) * 2.0]).collect();
    let mut turns: Vec<f32> = turns.iter().map(|v| v.sqrt()).collect();
    unit(&mut colors, 1.0);
    // A flat layout stays short instead of being blown up to noise.
    unit(&mut layout, 0.8);
    unit(&mut turns, 0.45);
    colors.into_iter().chain(layout).chain(turns).map(|v| (v * 1000.0).round() / 1000.0).collect()
}

fn unit(v: &mut [f32], size: f32) {
    let l = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(0.15);
    v.iter_mut().for_each(|x| *x *= size / l);
}
