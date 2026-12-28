//! Particles. Each one is worked out from its number and age alone, so any frame draws on its own.

use super::Canvas;
use super::backgrounds::Coarse;
use super::splat::{self, Dot, Shape};
use crate::text::draw::{from_lab, mix_lab, to_lab};
use crate::text::{rnd, smooth};
use rayon::prelude::*;
use std::f32::consts::TAU;
use vv_frame::Frame;

#[derive(Clone, Copy, PartialEq)]
enum Look {
    Soft,
    Streak,
    Paper,
    Bubble,
    Glint,
    Smoke,
}

/// What a preset uses for every setting that was not changed. Sizes are for a frame 1080 high.
struct Preset {
    look: Look,
    color: &'static str,
    color2: &'static str,
    rate: f32,
    life: f32,
    size: f32,
    size_end: f32,
    speed: f32,
    direction: f32,
    spread: f32,
    gravity: [f32; 2],
    turbulence: f32,
    emitter: [f32; 2],
    area: [f32; 2],
    softness: f32,
    add: bool,
    /// Air resistance per second.
    drag: f32,
    /// The air is already full on the first frame.
    full: bool,
    /// How much sizes differ, 0 to 1.
    vary: f32,
    /// How much speeds differ, 0 to 1.
    pace: f32,
}

fn preset(name: &str) -> Preset {
    let base = Preset {
        look: Look::Soft,
        color: "#ffffff",
        color2: "#ffffff00",
        rate: 80.0,
        life: 4.0,
        size: 6.0,
        size_end: 6.0,
        speed: 60.0,
        direction: -90.0,
        spread: 60.0,
        gravity: [0.0; 2],
        turbulence: 20.0,
        emitter: [0.5, 0.5],
        area: [1.0, 1.0],
        softness: 0.5,
        add: false,
        drag: 0.0,
        full: true,
        vary: 0.6,
        pace: 0.5,
    };
    match name {
        "snow" => Preset {
            rate: 90.0,
            life: 11.0,
            size: 9.0,
            size_end: 9.0,
            speed: 135.0,
            direction: 90.0,
            spread: 14.0,
            turbulence: 46.0,
            emitter: [0.5, -0.05],
            area: [1.25, 0.0],
            softness: 0.75,
            color2: "#ffffffff",
            vary: 0.8,
            pace: 0.55,
            ..base
        },
        "rain" => Preset {
            look: Look::Streak,
            color: "#d6e6fad0",
            color2: "#d6e6fad0",
            rate: 900.0,
            life: 0.85,
            size: 3.4,
            size_end: 3.4,
            speed: 1900.0,
            direction: 97.0,
            spread: 1.5,
            turbulence: 0.0,
            emitter: [0.54, -0.12],
            area: [1.3, 0.1],
            softness: 0.6,
            vary: 0.6,
            pace: 0.45,
            ..base
        },
        "embers" => Preset {
            color: "#ffc266",
            color2: "#ff3d0000",
            rate: 110.0,
            life: 5.5,
            size: 9.5,
            size_end: 3.5,
            speed: 190.0,
            direction: -84.0,
            spread: 34.0,
            turbulence: 95.0,
            emitter: [0.5, 1.03],
            area: [1.1, 0.04],
            softness: 0.65,
            add: true,
            vary: 0.85,
            pace: 0.6,
            ..base
        },
        "sparks" => Preset {
            look: Look::Streak,
            color: "#fff1c4",
            color2: "#ff5a1400",
            rate: 420.0,
            life: 1.2,
            size: 6.5,
            size_end: 2.0,
            speed: 1250.0,
            spread: 78.0,
            gravity: [0.0, 1500.0],
            turbulence: 8.0,
            emitter: [0.5, 0.62],
            area: [0.0, 0.0],
            softness: 0.5,
            add: true,
            drag: 1.1,
            vary: 0.6,
            pace: 0.75,
            ..base
        },
        "confetti" => Preset {
            look: Look::Paper,
            color2: "#ffffffff",
            rate: 110.0,
            life: 7.0,
            size: 24.0,
            size_end: 24.0,
            speed: 330.0,
            direction: 90.0,
            spread: 80.0,
            gravity: [0.0, 560.0],
            turbulence: 44.0,
            emitter: [0.5, -0.08],
            area: [1.1, 0.04],
            softness: 0.0,
            drag: 2.1,
            vary: 0.35,
            pace: 0.7,
            ..base
        },
        "bubbles" => Preset {
            look: Look::Bubble,
            color: "#e8f6ff",
            color2: "#e8f6ff",
            rate: 16.0,
            life: 9.0,
            size: 60.0,
            size_end: 76.0,
            speed: 135.0,
            direction: -90.0,
            spread: 14.0,
            turbulence: 40.0,
            emitter: [0.5, 1.08],
            area: [1.05, 0.02],
            softness: 0.2,
            add: true,
            vary: 0.8,
            pace: 0.5,
            ..base
        },
        "magic" => Preset {
            look: Look::Glint,
            color: "#ffe6a3",
            color2: "#9d6bff00",
            rate: 150.0,
            life: 2.6,
            size: 13.0,
            size_end: 4.0,
            speed: 46.0,
            spread: 360.0,
            gravity: [0.0, -14.0],
            turbulence: 70.0,
            area: [0.72, 0.6],
            softness: 0.7,
            add: true,
            vary: 0.85,
            pace: 0.8,
            ..base
        },
        "smoke" => Preset {
            look: Look::Smoke,
            color: "#d3d6dc34",
            color2: "#8a8f9a00",
            rate: 44.0,
            life: 6.5,
            size: 120.0,
            size_end: 640.0,
            speed: 170.0,
            direction: -88.0,
            spread: 24.0,
            turbulence: 70.0,
            emitter: [0.5, 0.98],
            area: [0.1, 0.02],
            softness: 1.0,
            drag: 0.12,
            vary: 0.35,
            pace: 0.4,
            ..base
        },
        "explosion" => Preset {
            look: Look::Streak,
            color: "#fff6df",
            color2: "#ff4a0a00",
            rate: 700.0,
            life: 1.5,
            size: 8.0,
            size_end: 2.0,
            speed: 2500.0,
            spread: 360.0,
            gravity: [0.0, 420.0],
            turbulence: 26.0,
            area: [0.0, 0.0],
            softness: 0.5,
            add: true,
            drag: 2.7,
            full: false,
            vary: 0.7,
            pace: 0.92,
            ..base
        },
        // Dust
        _ => Preset {
            color: "#fff6e4d0",
            color2: "#fff6e4d0",
            rate: 42.0,
            life: 9.0,
            size: 9.0,
            size_end: 9.0,
            speed: 16.0,
            direction: -60.0,
            spread: 200.0,
            turbulence: 40.0,
            area: [1.1, 1.1],
            softness: 0.8,
            vary: 0.9,
            ..base
        },
    }
}

const PAPER: [&str; 7] = ["#ff4d6d", "#ffb703", "#ffe066", "#3ddc97", "#38b6ff", "#7b61ff", "#ff7bd5"];

pub fn draw(c: &Canvas) -> Frame {
    let mut f = c.blank();
    let name = c.text("preset");
    let p = preset(&name);
    let (w, h) = (c.w as f32 / c.k, c.h as f32 / c.k);
    // Preset sizes fit the frame, sizes the user gave are exact.
    let unit = w.min(h * 16.0 / 9.0).max(h * 0.75) / (1920.0f32 * 0.75).max(1080.0) * 0.75;
    let num = |key: &str, own: f32, unit: f32| if c.is_set(key) { c.num(key) } else { own * unit };
    let pair = |key: &str, own: [f32; 2], unit: f32| if c.is_set(key) { c.point(key) } else { own.map(|v| v * unit) };
    let color = |key: &str, own: &str| if c.is_set(key) { c.color(key) } else { c.fit(vv_core::Value::Text(own.into()).color()) };
    let (rate, life) = (num("rate", p.rate, 1.0), num("life", p.life, 1.0).max(0.02));
    let (size, speed) = (num("size", p.size, unit), num("speed", p.speed, unit));
    // Changing only the first size keeps the way the preset grows.
    let size_end = if c.is_set("size_end") { c.num("size_end") } else { size * p.size_end / p.size };
    let (direction, spread) = (num("direction", p.direction, 1.0).to_radians(), num("spread", p.spread, 1.0).to_radians());
    let gravity = pair("gravity", p.gravity, unit);
    let turbulence = num("turbulence", p.turbulence, unit);
    let (emitter, area) = (pair("emitter", p.emitter, 1.0), pair("emitter_size", p.area, 1.0));
    let softness = num("softness", p.softness, 1.0).clamp(0.0, 1.0);
    let add = if c.is_set("blend") { c.text("blend") == "add" } else { p.add };
    let (first, last) = (color("color", p.color), color("color2", p.color2));
    // A new first colour also tints the end of the preset, unless that was picked too.
    let last = if c.is_set("color") && !c.is_set("color2") {
        if p.color == p.color2 || p.color2.starts_with("#ffffff") {
            [first[0], first[1], first[2], last[3] * if p.color == p.color2 { first[3] / last[3].max(1e-3) } else { 1.0 }]
        } else {
            last
        }
    } else {
        last
    };
    let (a, b) = (to_lab(first), to_lab(last));
    // The end colour shows while a particle fades, so sparks cool down before they go.
    let ramp: Vec<_> = (0..65)
        .map(|i| {
            let t = i as f32 / 64.0;
            let hue = if p.look == Look::Streak { t.powf(0.55) } else { t };
            let clear = if p.look == Look::Smoke { t } else { t * t };
            from_lab([a[0] + (b[0] - a[0]) * hue, a[1] + (b[1] - a[1]) * hue, a[2] + (b[2] - a[2]) * hue, a[3] + (b[3] - a[3]) * clear])
        })
        .collect();
    let paper: Vec<_> = PAPER.iter().map(|s| c.fit(vv_core::Value::Text((*s).into()).color())).collect();
    let paper = if c.is_set("color") { vec![first, if c.is_set("color2") { last } else { first }] } else { paper };

    let seed = c.seed();
    let t = c.cx.seconds;
    let blast = name == "explosion";
    // All of them leave in the first moment.
    let once = blast || c.text("release") == "once";
    let (from, to) = if once {
        (0, rate.round() as i64)
    } else {
        let rate = rate as f64;
        let start = ((t - life as f64) * rate).floor() as i64;
        (if p.full { start } else { start.max(0) }, (t * rate).ceil() as i64)
    };
    let to = to.min(from + 400_000);
    let exposure = 0.5 / c.cx.fps.clamp(12.0, 60.0) as f32;
    let hazy = |i: u32| rnd(seed, i, 11);

    let one = |i: i64| -> Option<[Option<Dot>; 2]> {
        let id = i as u32;
        let r = |k: u32| rnd(seed, id, k);
        let own = life * (0.7 + 0.3 * r(0));
        let age = if blast {
            t as f32
        } else if once {
            t as f32 - r(1) * 0.05
        } else { (t - (i as f64 + r(1) as f64) / (rate as f64).max(1e-6)) as f32
        };
        if age < 0.0 || age >= own {
            return None;
        }
        let q = age / own;
        // Bigger ones seem nearer, so they also move faster.
        let near = r(2).powf(1.6);
        let bulk = 1.0 - p.vary + p.vary * (0.25 + 1.35 * near);
        let v = speed * (1.0 - p.pace + p.pace * if matches!(p.look, Look::Streak | Look::Glint) { 0.1 + 1.5 * r(3) } else { 0.35 + 1.25 * near });
        let a = direction + (r(4) - 0.5) * spread;
        let (vx, vy) = (a.cos() * v, a.sin() * v);
        let start = [(emitter[0] - 0.5 + (r(5) - 0.5) * area[0]) * w, (emitter[1] - 0.5 + (r(6) - 0.5) * area[1]) * h];
        let lift = if p.look == Look::Paper { 0.75 + 0.5 * r(7) } else { 1.0 };
        let place = |age: f32| -> [f32; 2] {
            let (run, fall) = if p.drag > 0.0 {
                let e = 1.0 - (-p.drag * age).exp();
                (e / p.drag, (age - e / p.drag) / p.drag)
            } else {
                (age, 0.5 * age * age)
            };
            let (x, y) = (start[0] + vx * run + gravity[0] * fall * lift, start[1] + vy * run + gravity[1] * fall * lift);
            if turbulence <= 0.0 {
                return [x, y];
            }
            // Slow waves that depend on where a particle started, so neighbours swirl together.
            let grow = turbulence * smooth(age / 1.2);
            let (sx, sy) = (start[0] / 260.0, start[1] / 260.0);
            let (own, now) = (r(8) * 2.4, t as f32 - q * own + age);
            let wave = |a: f32, b: f32, c: f32, d: f32| {
                (sx * a + sy * b + now * c + own + d).sin() + 0.5 * (sx * b * 2.1 - sy * a * 1.7 + now * c * 2.3 + own * 2.0 + d * 1.9).sin()
            };
            [x + grow * wave(1.0, 0.7, 0.9, 0.0), y + grow * 0.7 * wave(-0.6, 1.1, 0.77, 2.1)]
        };
        let now = place(age);
        let pt = |p: [f32; 2]| [c.mid[0] + p[0] * c.k, c.mid[1] + p[1] * c.k];
        let at = pt(now);
        let mut rad = (size + (size_end - size) * q) * 0.5 * bulk * c.k;
        // Fades that suit each look.
        let mut fade = match p.look {
            Look::Smoke => smooth(q / 0.18) * (1.0 - q).powf(0.8),
            Look::Paper => 1.0 - smooth((q - 0.9) / 0.1),
            Look::Bubble => smooth(q / 0.05) * (1.0 - smooth((q - 0.93) / 0.07)),
            Look::Streak => 1.0,
            _ => smooth(q / 0.12) * (1.0 - smooth((q - 0.75) / 0.25)),
        };
        let mut color = ramp[(q * 64.0) as usize];
        let mut soft = softness;
        let mut shape = Shape::Disc { soft };
        match p.look {
            Look::Soft => {
                match name.as_str() {
                    "embers" => fade *= 0.75 + 0.35 * ((t as f32 * (7.0 + 9.0 * r(9)) + 30.0 * r(10)).sin() * (t as f32 * 3.1 + 50.0 * r(9)).sin()),
                    "snow" => fade = smooth(q / 0.02) * (0.45 + 0.55 * near) * (1.0 - smooth((q - 0.94) / 0.06)),
                    _ => fade *= 0.35 + 0.65 * (0.5 + 0.5 * (t as f32 * (0.5 + r(9)) + 40.0 * r(10)).sin()),
                }
                // A few are out of focus.
                if hazy(id) > 0.93 && softness > 0.3 {
                    rad *= 3.4;
                    fade *= 0.24;
                    soft = if name == "snow" { 0.8 } else { 0.4 };
                }
                shape = Shape::Disc { soft };
            }
            Look::Streak => {
                let before = pt(place((age - exposure * if name == "rain" { 1.6 } else { 3.0 }).max(0.0)));
                shape = Shape::Streak { dx: before[0] - at[0], dy: before[1] - at[1], soft: softness };
                if name == "rain" {
                    fade = 0.35 + 0.65 * near;
                }
            }
            Look::Paper => {
                let spin = t as f32 * (2.0 + 5.0 * r(9)) * if r(10) < 0.5 { -1.0 } else { 1.0 } + TAU * r(11);
                let roll = age * (5.0 + 7.0 * r(12)) + TAU * r(13);
                let k = paper[(r(14) * paper.len() as f32) as usize % paper.len()];
                // Light catches the sheet as it turns over.
                let light = 0.72 + 0.4 * (roll + 0.6).sin().abs();
                color = vv_frame::premultiply([k[0], k[1], k[2]].map(|v| (v * light).min(1.0)), k[3]);
                let round = r(15) < 0.22;
                let (s, co) = (spin * 0.5).sin_cos();
                shape = Shape::Sheet { cos: co, sin: s, ratio: roll.cos().abs().max(0.08) * if round { 1.0 } else { 0.45 + 0.3 * r(16) } };
            }
            Look::Bubble => shape = Shape::Bubble,
            Look::Glint => {
                let beat = (t as f32 * (3.0 + 5.0 * r(9)) + 60.0 * r(10)).sin().max(0.0).powi(2);
                fade *= 0.25 + 0.9 * beat;
                if r(12) < 0.4 {
                    let (s, co) = (0.25 * (r(13) - 0.5)).sin_cos();
                    shape = Shape::Glint { cos: co, sin: s };
                    rad *= 0.9 + 0.7 * beat;
                } else {
                    rad *= 0.75;
                }
            }
            Look::Smoke => {
                let (sin, cos) = ((r(9) - 0.5) * (0.8 + 0.5 * age)).sin_cos();
                shape = Shape::Puff { seed: id ^ seed, cos, sin };
            }
        }
        let dot = |r: f32, fade: f32, shape: Shape| Dot { x: at[0], y: at[1], r, color: color.map(|v| v * fade), shape };
        // Things that glow also light up the air around them.
        let glow = match name.as_str() {
            "embers" => Some((5.5, 0.22)),
            "sparks" => Some((5.0, 0.05)),
            "magic" => Some((4.5, 0.2)),
            _ => None,
        }
        .map(|(r, k)| dot(rad * r, (fade * k).min(1.0), Shape::Disc { soft: 1.0 }));
        (fade > 0.003).then(|| [glow, Some(dot(rad.max(0.0), fade.min(1.0), shape))])
    };
    if blast {
        blast_cloud(c, &mut f, t as f32, unit, [emitter[0] - 0.5, emitter[1] - 0.5], [w, h], seed);
    }
    let dots: Vec<Dot> = (0..(to - from).max(0) as usize)
        .into_par_iter()
        .with_min_len(256)
        .filter_map(|i| one(from + i as i64))
        .flat_map_iter(|d| d.into_iter().flatten())
        .collect();
    if p.look == Look::Smoke {
        clouds(&mut f, dots, add);
    } else {
        splat::draw(&mut f, &dots, add);
    }
    f
}

/// Draws big soft shapes on a small picture and enlarges it. Nobody can tell, and it is many times faster.
fn clouds(f: &mut Frame, mut dots: Vec<Dot>, add: bool) {
    let (w, h) = f.size();
    let grid = Coarse::new(w, h, (h as f32 / 240.0).max(1.0));
    for d in &mut dots {
        (d.x, d.y, d.r) = (d.x / grid.step + 1.5, d.y / grid.step + 1.5, d.r / grid.step);
    }
    let mut small = Frame::new(grid.w, grid.h);
    splat::draw(&mut small, &dots, add);
    f.rows_mut().for_each_init(Vec::new, |line, (y, row)| grid.pixels(small.pixels(), y, line, row));
}

/// Flash, fire and smoke in the middle of an explosion.
fn blast_cloud(c: &Canvas, f: &mut Frame, t: f32, unit: f32, at: [f32; 2], size: [f32; 2], seed: u32) {
    let mid = [c.mid[0] + at[0] * size[0] * c.k, c.mid[1] + at[1] * size[1] * c.k];
    let k = unit * c.k;
    let hex = |s: &str| to_lab(c.fit(vv_core::Value::Text(s.into()).color()));
    let (hot, fire, deep, soot) = (hex("#fff0bd"), hex("#ffa02b"), hex("#e8420c"), hex("#2a2422"));
    // The fire breaks out in a few directions, each with its own force.
    let mut puffs: Vec<(f32, Dot)> = (0..150u32)
        .filter_map(|i| {
            let r = |n: u32| rnd(seed ^ 0xF1, i, n);
            let life = 0.8 + 1.5 * r(0);
            let q = t / life;
            if !(0.0..1.0).contains(&q) {
                return None;
            }
            let arm = i % 11;
            let force = 0.45 + 0.85 * rnd(seed ^ 0xF2, arm, 0);
            let a = TAU * (arm as f32 + 0.9 * (rnd(seed ^ 0xF2, arm, 1) - 0.5) + 0.7 * (r(1) - 0.5)) / 11.0;
            let far = r(2).sqrt();
            let run = (1.0 - (-4.2 * t).exp()) * (30.0 + 470.0 * far * force);
            // The outside cools first.
            let heat = t * (1.0 + 1.3 * r(3) + 1.6 * far);
            let col = match heat {
                h if h < 0.22 => mix_lab(hot, fire, h / 0.22),
                h if h < 0.6 => mix_lab(fire, deep, (h - 0.22) / 0.38),
                h => mix_lab(deep, soot, smooth((h - 0.6) / 0.7)),
            };
            let fade = smooth(t / 0.04) * (1.0 - q).powf(1.2) * 0.85;
            let size = (55.0 + 185.0 * (1.0 - (-3.2 * t).exp()) * (1.25 - 0.6 * far) * (0.6 + 0.8 * r(4)) + 60.0 * t) * k;
            let (sin, cos) = ((r(5) - 0.5) * (1.6 + 1.2 * t)).sin_cos();
            let (x, y) = (mid[0] + a.cos() * run * k, mid[1] + (a.sin() * run * 0.92 - 70.0 * t * t) * k);
            Some((
                heat,
                Dot { x, y, r: size, color: from_lab(col).map(|v| v * fade), shape: Shape::Puff { seed: i.wrapping_mul(2_654_435_769) >> 7, cos, sin } },
            ))
        })
        .collect();
    // Dark smoke lies behind what still burns.
    puffs.sort_by(|a, b| b.0.total_cmp(&a.0));
    let puffs: Vec<Dot> = puffs.into_iter().map(|p| p.1).collect();
    clouds(f, puffs, false);
    let flash = (1.0 - t / 0.22).max(0.0).powi(2);
    if flash > 0.0 && t >= 0.0 {
        let col = from_lab(hot);
        let d = |r: f32, a: f32| Dot { x: mid[0], y: mid[1], r: r * k, color: col.map(|v| v * a * flash), shape: Shape::Disc { soft: 1.0 } };
        splat::draw(f, &[d(760.0, 0.6), d(320.0, 1.0)], true);
    }
    // A thin ring runs ahead of the fire.
    let q = t / 0.5;
    if (0.0..1.0).contains(&q) {
        use crate::text::raster::{self, Mask, Paint, Pen};
        let r = (90.0 + 780.0 * (1.0 - (1.0 - q).powi(3))) * k;
        let ring = Mask::stroke(&raster::ellipse(mid[0], mid[1], r, r), Pen::round((20.0 * (1.0 - q) + 1.0) * k), raster::whole(f));
        let soft = ring.blurred((4.0 + 14.0 * q) * k, raster::whole(f));
        raster::paint(f, &soft, &Paint::Flat(from_lab(hot).map(|v| v * 0.5)), (1.0 - q).powi(2));
    }
}
