//! Rectangles, ovals, polygons, lines, SVG paths and speed lines.

use super::Canvas;
use crate::text::raster::{self, Mask, Mat, Paint, Pen, Pt};
use crate::text::{rnd, smooth};
use std::f32::consts::{PI, TAU};
use vv_frame::Frame;
use zeno::{Cap, Command, Join, PathData};

fn outline(kind: &str, c: &Canvas) -> Vec<Command> {
    match kind {
        "rectangle" => {
            let s = c.size("size");
            raster::rect(-s[0] * 0.5, -s[1] * 0.5, s[0], s[1], c.num("radius"))
        }
        "ellipse" => {
            let s = c.size("size");
            raster::ellipse(0.0, 0.0, s[0] * 0.5, s[1] * 0.5)
        }
        "polygon" => {
            let n = c.num("sides").round().max(3.0) as usize;
            let (r, inner) = (c.num("radius"), c.num("inner") / 100.0);
            let at = |a: f32, r: f32| [(a - PI * 0.5).cos() * r, (a - PI * 0.5).sin() * r];
            let star = inner < 0.9995;
            let points: Vec<Pt> = if star {
                (0..n * 2).map(|i| at(i as f32 * PI / n as f32, if i % 2 == 0 { r } else { r * inner })).collect()
            } else {
                (0..n).map(|i| at(i as f32 * TAU / n as f32, r)).collect()
            };
            raster::polygon(&points)
        }
        "path" => svg(&c.text("path")),
        _ => vec![],
    }
}

/// The good part of an SVG path. A damaged end is left out.
fn svg(text: &str) -> Vec<Command> {
    let list: Vec<Command> = text.trim().commands().take(200_000).collect();
    let ok = |c: &Command| match c {
        Command::MoveTo(p) | Command::LineTo(p) => p.x.is_finite() && p.y.is_finite(),
        Command::QuadTo(a, p) => [a, p].iter().all(|p| p.x.is_finite() && p.y.is_finite()),
        Command::CurveTo(a, b, p) => [a, b, p].iter().all(|p| p.x.is_finite() && p.y.is_finite()),
        Command::Close => true,
    };
    list.into_iter().take_while(ok).collect()
}

pub fn draw(kind: &str, c: &Canvas) -> Frame {
    let mut f = c.blank();
    match kind {
        "line" => line(c, &mut f),
        "rays" => rays(c, &mut f),
        _ => shape(kind, c, &mut f),
    }
    f
}

fn shape(kind: &str, c: &Canvas, f: &mut Frame) {
    let path = raster::transform(&outline(kind, c), &c.place());
    let (color, stroke) = (c.color("color"), c.num("stroke"));
    let start = if kind == "path" { c.num("trim_start").clamp(0.0, 1.0) } else { 0.0 };
    let end = c.num("trim").clamp(0.0, 1.0);
    if end <= start {
        return;
    }
    let clip = raster::whole(f);
    let part = end - start;
    if color[3] > 0.0 {
        let mut m = Mask::fill(&path, clip);
        let mut alpha = 1.0;
        if part < 1.0 {
            if stroke > 0.0 {
                // The outline draws first, then the inside comes up.
                alpha = smooth((part - 0.5) / 0.5);
            } else {
                reveal(kind, c, &mut m, start, end);
            }
        }
        raster::paint(f, &m, &Paint::flat(color), alpha);
    }
    if stroke > 0.0 {
        let sharp = matches!(kind, "rectangle" | "polygon");
        let whole = part >= 1.0;
        let pen = Pen {
            width: stroke * c.k,
            join: if sharp { Join::Miter } else { Join::Round },
            cap: if whole || sharp { Cap::Butt } else { Cap::Round },
            dash: 0.0,
        };
        let line = raster::trim(&path, start, end);
        raster::stroke_path(f, &line, pen, &Paint::flat(c.color("stroke_color")), 1.0);
    }
}

/// Uncovers a filled shape: boxes from the left, the rest around the middle like a clock.
fn reveal(kind: &str, c: &Canvas, m: &mut Mask, start: f32, end: f32) {
    if m.is_empty() {
        return;
    }
    if kind == "rectangle" || kind == "path" {
        let s = if kind == "path" {
            raster::extent(&raster::transform(&outline(kind, c), &c.place()))
        } else {
            [c.mid[0] - c.size("size")[0] * 0.5 * c.k, 0.0, c.mid[0] + c.size("size")[0] * 0.5 * c.k, 0.0]
        };
        let (a, b) = (s[0] + (s[2] - s[0]) * start, s[0] + (s[2] - s[0]) * end);
        for y in 0..m.h {
            for x in 0..m.w {
                let px = (m.x + x as i32) as f32;
                m.a[y * m.w + x] *= (b.min(px + 1.0) - a.max(px)).clamp(0.0, 1.0);
            }
        }
        return;
    }
    let stop = end * TAU;
    for y in 0..m.h {
        for x in 0..m.w {
            let (dx, dy) = ((m.x + x as i32) as f32 + 0.5 - c.mid[0], (m.y + y as i32) as f32 + 0.5 - c.mid[1]);
            let r = dx.hypot(dy).max(0.5);
            let a = dx.atan2(-dy).rem_euclid(TAU);
            // Distance to the two cutting edges in pixels keeps them smooth.
            let near = if a > PI + stop * 0.5 { (a - TAU) * r } else { a * r };
            let k = (near + 0.5).clamp(0.0, 1.0) * ((stop - a) * r + 0.5).clamp(0.0, 1.0);
            m.a[y * m.w + x] *= k;
        }
    }
}

fn curve(c: &Canvas) -> Vec<Command> {
    let (a, b, bend) = (c.point("from"), c.point("to"), c.point("bend"));
    if bend == [0.0; 2] {
        return vec![Command::MoveTo(raster::v(a)), Command::LineTo(raster::v(b))];
    }
    let mid = [(a[0] + b[0]) * 0.5 + bend[0] * 2.0, (a[1] + b[1]) * 0.5 + bend[1] * 2.0];
    vec![Command::MoveTo(raster::v(a)), Command::QuadTo(raster::v(mid), raster::v(b))]
}

/// Tip and direction of an arrow head at the end of a line.
fn head(path: &[Command]) -> Option<(Pt, Pt)> {
    let lines = raster::flatten(path, 0.05);
    let l = &lines.last()?.0;
    let tip = *l.last()?;
    // Look back a little, so a tiny last step does not turn the head.
    let from = l.iter().rev().find(|p| (p[0] - tip[0]).hypot(p[1] - tip[1]) > 0.5)?;
    let d = [tip[0] - from[0], tip[1] - from[1]];
    let n = d[0].hypot(d[1]);
    Some((tip, [d[0] / n, d[1] / n]))
}

fn line(c: &Canvas, f: &mut Frame) {
    let (s, e) = (c.num("start").clamp(0.0, 1.0), c.num("end").clamp(0.0, 1.0));
    let (s, e) = (s.min(e), s.max(e));
    if e - s < 1e-4 {
        return;
    }
    let width = c.num("width");
    let path = raster::transform(&raster::trim(&curve(c), s, e), &c.place());
    let w = width * c.k;
    let mut all = raster::stroke(&path, Pen { dash: c.num("dash") * c.k, ..Pen::round(w) });
    if c.cx.params.bool("arrow")
        && let Some((tip, d)) = head(&path)
    {
        let grow = smooth((e - s) / 0.12);
        let arm = (width * 2.6 + 9.0) * c.k * grow;
        let side = [-d[1], d[0]];
        let end = |k: f32| [tip[0] - d[0] * arm + side[0] * arm * k, tip[1] - d[1] * arm + side[1] * arm * k];
        let v = raster::from_lines(&[(vec![end(0.82), tip, end(-0.82)], false)]);
        all.extend(raster::stroke(&v, Pen::round(w)));
    }
    // One mask for both, so a clear colour does not show where they cross.
    raster::fill_path(f, &all, &Paint::flat(c.color("color")), 1.0);
}

fn rays(c: &Canvas, f: &mut Frame) {
    let n = c.num("count").round().max(2.0) as u32;
    let p = c.point("center");
    let (cx, cy) = (p[0] * c.w as f32, p[1] * c.h as f32);
    let half = (c.w as f32).hypot(c.h as f32) * 0.5;
    let far = [cx, c.w as f32 - cx].iter().fold(0.0f32, |a, v| a.max(v.abs())).hypot([cy, c.h as f32 - cy].iter().fold(0.0f32, |a, v| a.max(v.abs()))) + 4.0;
    let (inner, spin) = (c.num("inner") * half, c.num("spin") * c.cx.seconds as f32 * 0.5);
    let step = (c.cx.seconds.max(0.0) * c.num("flicker") as f64 + 1e-6) as u32;
    let seed = c.seed();
    let mut path = vec![];
    for i in 0..n {
        let r = |k: u32| rnd(seed.wrapping_add(step.wrapping_mul(977)), i, k);
        let a = (i as f32 + r(0) * 0.9) / n as f32 * TAU + spin;
        // A few heavy lines among many fine ones.
        let wide = TAU / n as f32 * if r(1) < 0.25 { 0.35 + 0.5 * r(2) } else { 0.05 + 0.2 * r(2) };
        let from = inner * (0.82 + 0.75 * r(3) * r(3));
        if from >= far {
            continue;
        }
        let at = |a: f32, q: f32| [cx + a.cos() * q, cy + a.sin() * q];
        path.extend(raster::polygon(&[at(a, from), at(a - wide * 0.5, far / (wide * 0.5).cos()), at(a + wide * 0.5, far / (wide * 0.5).cos())]));
    }
    raster::fill_path(f, &path, &Paint::flat(c.color("color")), 1.0);
}

pub fn bounds(kind: &str, c: &Canvas) -> Option<[f32; 4]> {
    let (path, pad) = if kind == "line" {
        let head = if c.cx.params.bool("arrow") { c.num("width") * 2.6 + 9.0 } else { 0.0 };
        (curve(c), c.num("width") * 0.5 + head * 0.82)
    } else {
        (outline(kind, c), c.num("stroke") * 0.5)
    };
    let points: Vec<Command> = raster::from_lines(&raster::flatten(&raster::transform(&path, &Mat::ID), 0.2));
    if points.is_empty() {
        return None;
    }
    let b = raster::extent(&points);
    Some([b[0] - pad, b[1] - pad, b[2] + pad, b[3] + pad])
}
