//! Windows, phones and tablets with an empty screen.

use super::Canvas;
use crate::text::Cache;
use crate::text::draw::{self, Style};
use crate::text::layout::{self, Align};
use crate::text::raster::{self, Mask, Mat, Paint, Pen};
use std::sync::{Arc, LazyLock};
use vv_frame::Frame;
use zeno::Command;

/// Outer size. A phone or tablet with the default size stands or lies the way people know it.
pub fn size(c: &Canvas) -> [f32; 2] {
    let [w, h] = c.size("size");
    match c.text("style").as_str() {
        _ if c.is_set("size") => [w, h],
        "phone" => [h * 0.487, h],
        "tablet" => [h * 1.36, h],
        _ => [w, h],
    }
}

struct Body {
    bezel: f32,
    top: f32,
    outer: f32,
    inner: f32,
}

fn body(c: &Canvas) -> Body {
    let [w, h] = size(c);
    let short = w.min(h);
    let set = c.is_set("radius");
    let radius = c.num("radius");
    match c.text("style").as_str() {
        "phone" => {
            let outer = if set { radius } else { short * 0.165 };
            let bezel = short * 0.034;
            Body { bezel, top: bezel, outer, inner: (outer - bezel).max(0.0) }
        }
        "tablet" => {
            let outer = if set { radius } else { short * 0.062 };
            let bezel = short * 0.036;
            Body { bezel, top: bezel, outer, inner: (outer - bezel).max(short * 0.012).min(outer) }
        }
        s => Body { bezel: 0.0, top: bar(s, h), outer: radius, inner: 0.0 },
    }
}

/// Height of the title bar.
fn bar(style: &str, h: f32) -> f32 {
    if style == "window" { (h * 0.054).clamp(18.0, 64.0) } else { (h * 0.076).clamp(26.0, 90.0) }
}

/// The screen as left, top, right, bottom and its corner radius.
pub fn screen(c: &Canvas) -> ([f32; 4], f32) {
    let [w, h] = size(c);
    let b = body(c);
    let flat = b.bezel == 0.0;
    ([-w * 0.5 + b.bezel, -h * 0.5 + b.top, w * 0.5 - b.bezel, h * 0.5 - b.bezel], if flat { b.outer } else { b.inner })
}

fn cut(m: &mut Mask, hole: &Mask) {
    m.weigh(hole, |a, b| a * (1.0 - b));
}

pub fn draw(c: &Canvas) -> Frame {
    // A frame rarely changes, so the last few are kept.
    type Key = (Vec<u32>, String, usize, usize);
    static KEPT: LazyLock<Cache<Key, Arc<Frame>>> = LazyLock::new(|| Cache::within(6, 160 << 20, |f| f.pixels().len() * 16));
    let ([w, h], color, light) = (size(c), c.color("color"), c.fit([0.0, 1.0, 0.0, 1.0]));
    let radius = if c.is_set("radius") { c.num("radius") } else { -1.0 };
    let look = [w, h, color[0], color[1], color[2], color[3], radius, c.k, light[0]].map(f32::to_bits).to_vec();
    let key = (look, format!("{}/{}", c.text("style"), c.text("label")), c.w, c.h);
    (*KEPT.get(key, || Arc::new(render(c)))).clone()
}

fn render(c: &Canvas) -> Frame {
    let mut f = c.blank();
    let style = c.text("style");
    let [w, h] = size(c);
    let b = body(c);
    let color = c.color("color");
    let place = c.place();
    let clip = raster::whole(&f);
    let fill = |p: &[Command]| Mask::fill(&raster::transform(p, &place), clip);
    let ([x0, y0, x1, y1], inner) = screen(c);
    let outer_path = raster::rect(-w * 0.5, -h * 0.5, w, h, b.outer);
    let outer = fill(&outer_path);
    if outer.is_empty() {
        return f;
    }
    let flat = b.bezel == 0.0;
    let bright = vv_frame::luma([color[0], color[1], color[2]]) > 0.5;
    let ink = if bright { [0.0, 0.0, 0.0] } else { [1.0, 1.0, 1.0] };
    let tone = |a: f32| Paint::flat([ink[0], ink[1], ink[2], a]);
    let mut hole = if flat {
        // The lower corners follow the window, the upper edge is straight.
        let mut m = outer.clone();
        m.keep_rows(c.mid[1] + y0 * c.k, f32::MAX);
        m
    } else {
        fill(&raster::rect(x0, y0, x1 - x0, y1 - y0, inner))
    };

    // Two soft shadows: a wide one for height and a tight one for contact. The screen stays clear.
    let s = w.min(h) * c.k;
    let roomy: raster::Clip = [clip[0] - 400, clip[1] - 400, clip[2] + 400, clip[3] + 400];
    for (sigma, drop, a) in [(0.05, 0.045, 0.34), (0.012, 0.01, 0.22)] {
        let moved = Mask::fill(&raster::transform(&outer_path, &Mat::shift(0.0, drop * s).after(place)), roomy);
        let mut m = moved.blurred(sigma * s, roomy);
        cut(&mut m, &outer);
        raster::paint(&mut f, &m, &Paint::flat([0.0, 0.0, 0.0, a * color[3]]), 1.0);
    }

    if !flat {
        // Buttons stand out a little from the sides.
        if style == "phone" {
            let long = h >= w;
            let t = w.min(h) * 0.009;
            let l = w.max(h);
            for (side, at, len) in [(-1.0, -0.235, 0.036), (-1.0, -0.155, 0.068), (-1.0, -0.075, 0.068), (1.0, -0.13, 0.108)] {
                let (a, n) = (at * l, len * l);
                let e = side * w.min(h) * 0.5;
                let p = if long { raster::rect(e - t, a, t * 2.0, n, t * 0.7) } else { raster::rect(a, -e - t, n, t * 2.0, t * 0.7) };
                let mut m = fill(&p);
                cut(&mut m, &outer);
                raster::paint(&mut f, &m, &Paint::flat(shade(color, 0.12)), 1.0);
            }
        }
    }
    let mut shell = outer.clone();
    cut(&mut shell, &hole);
    if flat {
        raster::paint(&mut f, &shell, &Paint::flat(color), 1.0);
    } else {
        // A metal edge around dark glass.
        let edge = w.min(h) * 0.0095;
        let glass = fill(&raster::rect(-w * 0.5 + edge, -h * 0.5 + edge, w - edge * 2.0, h - edge * 2.0, (b.outer - edge).max(0.0)));
        let p0 = c.mid[1] - h * 0.5 * c.k;
        let ramp = draw::ramp(&[(0.0, shade(color, 0.34)), (0.18, shade(color, 0.16)), (0.82, shade(color, 0.1)), (1.0, shade(color, 0.26))], 129);
        raster::paint(&mut f, &shell, &Paint::Ramp { colors: Arc::new(ramp), dx: 0.0, dy: 1.0 / (h * c.k), c: -p0 / (h * c.k) }, 1.0);
        let mut g = glass;
        cut(&mut g, &hole);
        raster::paint(&mut f, &g, &Paint::flat([0.012, 0.012, 0.014, color[3]]), 1.0);
    }

    // A hairline catches the light on the edge.
    let hair = (w.min(h) / 780.0 * 1.4).max(0.8);
    let mut rim = Mask::stroke(
        &raster::transform(&raster::rect(-w * 0.5 + hair * 0.5, -h * 0.5 + hair * 0.5, w - hair, h - hair, (b.outer - hair * 0.5).max(0.0)), &place),
        Pen::sharp(hair * c.k),
        clip,
    );
    if flat {
        // It runs over the picture too, so the window reads as one piece.
        hole = Mask::default();
    }
    cut(&mut rim, &hole);
    raster::paint(&mut f, &rim, &tone(if bright { 0.14 } else { 0.17 }), color[3]);

    if flat {
        let line = raster::rect(-w * 0.5, y0 - hair, w, hair, 0.0);
        let mut m = fill(&line);
        cut_to(&mut m, &outer);
        raster::paint(&mut f, &m, &tone(if bright { 0.12 } else { 0.1 }), color[3]);
        let mid = (-h * 0.5 + y0) * 0.5;
        let r = b.top * if style == "window" { 0.155 } else { 0.115 };
        let gap = r * 3.3;
        let left = -w * 0.5 + (b.top * 0.42).max(b.outer * 0.55);
        for (i, k) in ["#ff5f57", "#febc2e", "#28c840"].iter().enumerate() {
            let k = c.fit(vv_core::Value::Text((*k).into()).color());
            let dot = raster::ellipse(left + r + gap * i as f32, mid, r, r);
            raster::fill_path(&mut f, &raster::transform(&dot, &place), &Paint::flat(k), color[3]);
        }
        let label = c.text("label");
        let text = b.top * if style == "window" { 0.4 } else { 0.27 };
        if style == "window" {
            let room = w - (left + gap * 3.0 + w * 0.5) * 2.0;
            words(c, &mut f, &label, text, 600.0, [0.0, mid], room, [ink[0], ink[1], ink[2], 0.72 * color[3]]);
        } else {
            browser(c, &mut f, &label, text, mid, left + gap * 3.0, [w, b.top], ink, color[3]);
        }
    } else if style == "phone" {
        // The camera sits in a small dark pill at the top of the screen.
        let long = h >= w;
        let s = w.min(h);
        let (pw, ph) = (s * 0.29, s * 0.084);
        let off = s * 0.03;
        let (cx, cy, pw, ph) = if long { (0.0, y0 + off + ph * 0.5, pw, ph) } else { (x0 + off + ph * 0.5, 0.0, ph, pw) };
        let black = Paint::flat([0.0, 0.0, 0.0, color[3]]);
        raster::fill_path(&mut f, &raster::transform(&raster::rect(cx - pw * 0.5, cy - ph * 0.5, pw, ph, s), &place), &black, 1.0);
        let lens = if long { [cx + pw * 0.5 - ph * 0.5, cy] } else { [cx, cy + ph * 0.5 - pw * 0.5] };
        let r = s * 0.0165;
        raster::fill_path(&mut f, &raster::transform(&raster::ellipse(lens[0], lens[1], r, r), &place), &Paint::flat([0.09, 0.1, 0.16, color[3]]), 1.0);
        raster::fill_path(
            &mut f,
            &raster::transform(&raster::ellipse(lens[0] - r * 0.25, lens[1] - r * 0.3, r * 0.3, r * 0.3), &place),
            &Paint::flat([0.4, 0.45, 0.7, color[3]]),
            1.0,
        );
    } else {
        let r = w.min(h) * 0.0052;
        let at = if w >= h { [0.0, -h * 0.5 + b.bezel * 0.5] } else { [0.0, -h * 0.5 + b.bezel * 0.5] };
        raster::fill_path(&mut f, &raster::transform(&raster::ellipse(at[0], at[1], r, r), &place), &Paint::flat([0.12, 0.13, 0.2, color[3]]), 1.0);
    }
    f
}

fn cut_to(m: &mut Mask, keep: &Mask) {
    m.weigh(keep, |a, b| a * b);
}

/// Toward white by `t`.
fn shade(c: [f32; 4], t: f32) -> [f32; 4] {
    [c[0] + (1.0 - c[0]) * t, c[1] + (1.0 - c[1]) * t, c[2] + (1.0 - c[2]) * t, c[3]]
}

/// One line of text around a point. It gets smaller to fit.
#[allow(clippy::too_many_arguments)]
fn words(c: &Canvas, f: &mut Frame, text: &str, size: f32, weight: f32, at: [f32; 2], room: f32, color: [f32; 4]) -> f32 {
    let text = text.replace('\n', " ");
    if text.trim().is_empty() || room <= 0.0 {
        return 0.0;
    }
    let measure = |s: f32| {
        let l = layout::label(&text, s, weight, Align::Center);
        let w = l.lines.first().map_or(0.0, |l| l.x1 - l.x0);
        (l, w)
    };
    let (mut l, mut wide) = measure(size);
    if wide > room {
        (l, wide) = measure(size * room / wide);
    }
    draw::stamp(f, &l, &Style::plain(color), [c.mid[0] + at[0] * c.k, c.mid[1] + at[1] * c.k], c.k);
    wide
}

/// Arrows, the address in its field, and a plus sign.
#[allow(clippy::too_many_arguments)]
fn browser(c: &Canvas, f: &mut Frame, label: &str, text: f32, mid: f32, left: f32, [w, top]: [f32; 2], ink: [f32; 3], alpha: f32) {
    let place = c.place();
    let tone = |a: f32| Paint::flat([ink[0], ink[1], ink[2], a * alpha]);
    let thin = Pen::round((top * 0.031).max(0.8) * c.k);
    let a = top * 0.095;
    let stroke = |f: &mut Frame, p: &[Command], k: f32| raster::stroke_path(f, &raster::transform(p, &place), thin, &tone(k), 1.0);
    let field = (w * 0.44).max(top * 3.0).min(w * 0.62);
    let (x0, tall) = (-field * 0.5, top * 0.58);
    // Small windows drop the arrows before the address gets crowded.
    if x0 - left > top * 1.5 {
        let x = left + top * 0.3;
        stroke(f, &raster::from_lines(&[(vec![[x + a * 0.5, mid - a], [x - a * 0.5, mid], [x + a * 0.5, mid + a]], false)]), 0.6);
        let x = x + top * 0.48;
        stroke(f, &raster::from_lines(&[(vec![[x - a * 0.5, mid - a], [x + a * 0.5, mid], [x - a * 0.5, mid + a]], false)]), 0.28);
    }
    let x = w * 0.5 - top * 0.55;
    if x - field * 0.5 > top * 0.4 {
        stroke(f, &raster::from_lines(&[(vec![[x - a, mid], [x + a, mid]], false), (vec![[x, mid - a], [x, mid + a]], false)]), 0.6);
    }
    let pill = raster::rect(x0, mid - tall * 0.5, field, tall, tall * 0.32);
    raster::fill_path(f, &raster::transform(&pill, &place), &tone(0.09), 1.0);
    let lock = text * 0.95;
    let wide = words(c, f, label, text, 500.0, [lock * 0.45, mid], field - tall - lock * 2.0, [ink[0], ink[1], ink[2], 0.82 * alpha]);
    if wide > 0.0 {
        let x = lock * 0.45 - wide * 0.5 - lock * 0.95;
        let (bw, bh) = (lock * 0.58, lock * 0.44);
        let y = mid - lock * 0.02;
        raster::fill_path(f, &raster::transform(&raster::rect(x, y, bw, bh, bh * 0.22), &place), &tone(0.55), 1.0);
        let mut arch = vec![Command::MoveTo(raster::v([x + bw * 0.22, y]))];
        let ring = raster::arc(x + bw * 0.5, y - bh * 0.28, bw * 0.28, std::f32::consts::PI, std::f32::consts::TAU);
        arch.extend(ring.into_iter().map(|c| if let Command::MoveTo(p) = c { Command::LineTo(p) } else { c }));
        arch.push(Command::LineTo(raster::v([x + bw * 0.78, y])));
        raster::stroke_path(f, &raster::transform(&arch, &place), Pen::sharp((lock * 0.085).max(0.7) * c.k), &tone(0.55), 1.0);
    }
}
