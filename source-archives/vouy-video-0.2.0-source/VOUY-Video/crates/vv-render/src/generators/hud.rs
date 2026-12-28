//! Charts, progress and sound pictures.

mod table;

use super::Canvas;
use crate::text::draw::{self, Style, from_lab, mix_lab, ramp, to_lab};
use crate::text::layout::{self, Align};
use crate::text::raster::{self, Mask, Paint, Pen, Pt};
use crate::text::smooth;
use std::f32::consts::{PI, TAU};
use std::sync::Arc;
use vv_frame::{Frame, Px};
use zeno::Command;

fn blend_of(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    let p = from_lab(mix_lab(to_lab(a), to_lab(b), t));
    let s = vv_frame::straight(p);
    [s[0], s[1], s[2], p[3]]
}

/// Colours that run from one height or side to another, in output pixels.
fn along(from: Pt, to: Pt, a: [f32; 4], b: [f32; 4]) -> Paint {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    let n = (dx * dx + dy * dy).max(1e-6);
    Paint::Ramp { colors: Arc::new(ramp(&[(0.0, a), (1.0, b)], 129)), dx: dx / n, dy: dy / n, c: -(from[0] * dx + from[1] * dy) / n }
}

struct Number {
    value: f64,
    decimals: usize,
    before: String,
    after: String,
}

/// Reads "12, 30.5, $40, 25%". Units stay with their number.
fn numbers(text: &str) -> Vec<Number> {
    text.split([',', ';', '\n'])
        .flat_map(|part| {
            if part.split_whitespace().all(|p| p.parse::<f64>().is_ok()) {
                part.split_whitespace().map(str::to_string).collect()
            } else {
                vec![part.trim().to_string()]
            }
        })
        .filter_map(|s| {
            let from = s.find(|c: char| c.is_ascii_digit())?;
            let from = if from > 0 && s[..from].ends_with(['.', '-']) { from - 1 } else { from };
            let from = if from > 0 && s[..from].ends_with('-') { from - 1 } else { from };
            let rest = &s[from..];
            let len = rest.char_indices().find(|(i, c)| !(c.is_ascii_digit() || *c == '.' || *i == 0 && *c == '-')).map_or(rest.len(), |(i, _)| i);
            let value = rest[..len].trim_end_matches('.').parse::<f64>().ok().filter(|v| v.is_finite())?;
            let decimals = rest[..len].split_once('.').map_or(0, |(_, d)| d.len().min(3));
            // The sign may stand before the unit, as in -$900.
            let (value, before) = match s[..from].trim_start().strip_prefix(['-', '\u{2212}']) {
                Some(b) => (-value, b),
                None => (value, &s[..from]),
            };
            Some(Number { value, decimals, before: before.to_string(), after: rest[len..].to_string() })
        })
        .take(400)
        .collect()
}

impl Number {
    fn show(&self, t: f32) -> String {
        let n = super::titles::number(self.value * t as f64, self.decimals, true);
        match n.strip_prefix('\u{2212}') {
            Some(n) => format!("\u{2212}{}{n}{}", self.before, self.after),
            None => format!("{}{n}{}", self.before, self.after),
        }
    }
}

/// Names that stand on lines of their own may hold commas, as "Bergen, Norway" does.
fn labels(text: &str) -> Vec<String> {
    let lines = text.trim_end().contains('\n');
    text.split(|c| if lines { c == '\n' } else { matches!(c, ',' | ';') }).map(|s| s.trim().to_string()).collect()
}

/// Writes a label with its optical middle at a height. `x` is the left edge, the middle or the right edge.
fn write(c: &Canvas, f: &mut Frame, text: &str, size: f32, weight: f32, align: Align, at: Pt, color: [f32; 4], alpha: f32) {
    if text.is_empty() || alpha <= 0.0 {
        return;
    }
    let l = layout::label(text, size, weight, align);
    let Some(line) = l.lines.first() else { return };
    let x = match align {
        Align::Left => at[0] - line.x0,
        Align::Center => at[0] - (line.x0 + line.x1) * 0.5,
        Align::Right => at[0] - line.x1,
    };
    let style = Style::plain([color[0], color[1], color[2], color[3] * alpha]);
    draw::stamp(f, &l, &style, [c.mid[0] + x * c.k, c.mid[1] + at[1] * c.k], c.k);
}

fn text_width(text: &str, size: f32, weight: f32) -> f32 {
    let l = layout::label(text, size, weight, Align::Left);
    l.lines.first().map_or(0.0, |l| l.x1 - l.x0)
}

/// Overshoots a touch and settles, for things that grow.
fn grow(t: f32) -> f32 {
    let u = t.clamp(0.0, 1.0) - 1.0;
    1.0 + 1.9 * u * u * u + 0.9 * u * u
}

fn settle(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(4)
}

/// Progress of one item when they follow each other.
fn stagger(p: f32, i: usize, n: usize) -> f32 {
    let wait = if n > 1 { 0.45 / (n - 1) as f32 } else { 0.0 };
    ((p - wait * i as f32) / if n > 1 { 0.55 } else { 1.0 }).clamp(0.0, 1.0)
}

/// A clean top for the scale and the step between its lines.
fn scale_of(max: f64) -> (f64, f64) {
    let raw = (max / 4.0).max(1e-12);
    let p = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0].iter().map(|m| m * p).find(|s| *s >= raw * 0.999).unwrap_or(raw);
    ((max / step).ceil() * step, step)
}

pub fn chart(c: &Canvas) -> Frame {
    let mut f = c.blank();
    let values = c.text("values");
    if table::is_table(&values) {
        table::chart(c, &mut f, &c.text("style"));
        return f;
    }
    let list = numbers(&values);
    if list.is_empty() {
        return f;
    }
    let names = labels(&c.text("labels"));
    match c.text("style").as_str() {
        "ring" => ring(c, &mut f, &list, &names),
        s => plot(c, &mut f, &list, &names, s),
    }
    f
}

fn plot(c: &Canvas, f: &mut Frame, list: &[Number], names: &[String], style: &str) {
    let [w, h] = c.size("size");
    let (color, color2, ink) = (c.color("color"), c.color("color2"), c.color("text_color"));
    let p = c.num("progress").clamp(0.0, 1.0);
    let n = list.len();
    let (small, big) = ((h * 0.046).clamp(8.0, 60.0), (h * 0.058).clamp(9.0, 80.0));
    let named = names.iter().any(|s| !s.is_empty());
    let (hi, lo) = (list.iter().map(|v| v.value).fold(0.0, f64::max), list.iter().map(|v| v.value).fold(0.0, f64::min));
    let (_, step) = scale_of((hi - lo).max(1e-9));
    // Lines for the scale stay under the highest value, so its label has air above it.
    let (top, bottom) = (hi, lo);
    let (x0, x1) = (-w * 0.5, w * 0.5);
    let y0 = -h * 0.5 + big * 1.9;
    let y1 = h * 0.5 - if named { small * 2.0 } else { 2.0 } - if lo < 0.0 { big * 1.7 } else { 0.0 };
    let y_of = |v: f64| y1 - ((v - bottom) / (top - bottom).max(1e-12)) as f32 * (y1 - y0);
    let to = |p: Pt| [c.mid[0] + p[0] * c.k, c.mid[1] + p[1] * c.k];
    let place = c.place();
    let faint = |a: f32| [ink[0], ink[1], ink[2], ink[3] * a];
    let shown = settle(p / 0.3);
    // The scale, very quiet.
    let hair = (h / 500.0).clamp(1.0, 4.0);
    let mut v = (bottom / step).ceil() * step;
    while v <= top + step * 1e-6 {
        let base = v.abs() < step * 1e-6;
        let y = y_of(v);
        let path = raster::rect(x0, y - hair * 0.5, w * shown, hair, 0.0);
        raster::fill_path(f, &raster::transform(&path, &place), &Paint::flat(faint(if base { 0.4 } else { 0.12 })), 1.0);
        v += step;
    }
    let slot = w / n as f32;
    let mid = |i: usize| x0 + slot * (i as f32 + 0.5);
    let y_zero = y_of(0.0);
    // Only as many labels as fit side by side.
    let widest = |size: f32, weight: f32, texts: &mut dyn Iterator<Item = String>| texts.map(|t| text_width(&t, size, weight)).fold(0.0, f32::max);
    let every = |wide: f32| ((wide + small * 0.6) / slot).ceil().max(1.0) as usize;
    let skip_values = every(widest(big, 600.0, &mut list.iter().map(|v| v.show(1.0))));
    if named {
        let skip = every(widest(small, 500.0, &mut names.iter().take(n).cloned()));
        for (i, s) in names.iter().take(n).enumerate().filter(|(i, _)| i % skip == 0) {
            write(c, f, s, small, 500.0, Align::Center, [mid(i), h * 0.5 - small * 0.6], faint(0.66), smooth(stagger(p, i, n) * 2.0));
        }
    }
    let down = along(to([0.0, y0]), to([0.0, y1]), color, color2);
    if style == "bars" {
        let bar = slot * (1.0 - c.num("gap").clamp(0.0, 0.9));
        for (i, v) in list.iter().enumerate() {
            let t = stagger(p, i, n);
            let y = y_zero + (y_of(v.value) - y_zero) * if t >= 1.0 { 1.0 } else { grow(t) };
            let (a, b) = (y.min(y_zero), y.max(y_zero));
            if b - a > 0.05 {
                // Round where the value is, square where it stands.
                let r = (bar * 0.16).min(10.0 * h / 500.0).min(b - a);
                let mut path = raster::rect(mid(i) - bar * 0.5, a, bar, b - a + r, r);
                if v.value < 0.0 {
                    path = raster::rect(mid(i) - bar * 0.5, a - r, bar, b - a + r, r);
                }
                let mut m = Mask::fill(&raster::transform(&path, &place), raster::whole(f));
                m.keep_rows(to([0.0, a])[1], to([0.0, b])[1]);
                raster::paint(f, &m, &down, 1.0);
            }
            if i % skip_values == 0 {
                let y = if v.value < 0.0 { b + big * 0.85 } else { a - big * 0.85 };
                write(c, f, &v.show(settle(t)), big, 600.0, Align::Center, [mid(i), y], ink, smooth(t * 3.0));
            }
        }
        return;
    }
    let points: Vec<Pt> = list.iter().enumerate().map(|(i, v)| [if n > 1 { mid(i) } else { 0.0 }, y_of(v.value)]).collect();
    let line = through(&points);
    let q = if p >= 1.0 { 1.0 } else { smooth(p) };
    let reach = points[0][0] + (points[n - 1][0] - points[0][0]) * q;
    let thick = (h * 0.0105).clamp(2.0, 14.0);
    if style == "area" && n > 1 {
        let mut path = line.clone();
        path.push(Command::LineTo(raster::v([points[n - 1][0], y_zero])));
        path.push(Command::LineTo(raster::v([points[0][0], y_zero])));
        path.push(Command::Close);
        let mut m = Mask::fill(&raster::transform(&path, &place), raster::whole(f));
        cut_right(&mut m, to([reach, 0.0])[0]);
        let clear = [color2[0], color2[1], color2[2], 0.0];
        raster::paint(f, &m, &along(to([0.0, y0]), to([0.0, y1]), [color[0], color[1], color[2], color[3] * 0.5], clear), 1.0);
    }
    if n > 1 {
        let mut m = Mask::stroke(&raster::transform(&line, &place), Pen::round(thick * c.k), raster::whole(f));
        cut_right(&mut m, to([reach, 0.0])[0]);
        raster::paint(f, &m, &along(to([x0, 0.0]), to([x1, 0.0]), color2, color), 1.0);
    }
    // The highest point and the last one get a number, plus a dot that rides on the line.
    let peak = (0..n).max_by(|a, b| list[*a].value.total_cmp(&list[*b].value)).unwrap_or(0);
    let mut marks = vec![(n - 1, 1.0f32)];
    if n > 2 && (points[peak][0] - points[n - 1][0]).abs() > big * 4.0 {
        marks.push((peak, smooth((q - (points[peak][0] - points[0][0]) / (points[n - 1][0] - points[0][0]).max(1.0)) / 0.08)));
    }
    let head = [reach, at_x(&line, reach).unwrap_or(points[n - 1][1])];
    for (i, a) in marks {
        let riding = i == n - 1;
        let at = if riding { head } else { points[i] };
        let a = if riding { smooth(p / 0.08) } else { a };
        let col = blend_of(color2, color, (at[0] - x0) / w);
        let dot = raster::ellipse(at[0], at[1], thick * 1.55 * (0.4 + 0.6 * a), thick * 1.55 * (0.4 + 0.6 * a));
        if riding {
            let halo = raster::ellipse(at[0], at[1], thick * 3.6, thick * 3.6);
            raster::fill_path(f, &raster::transform(&halo, &place), &Paint::flat([col[0], col[1], col[2], 0.22]), a);
        }
        raster::fill_path(f, &raster::transform(&dot, &place), &Paint::flat(col), a);
        let core = raster::ellipse(at[0], at[1], thick * 0.7, thick * 0.7);
        raster::fill_path(f, &raster::transform(&core, &place), &Paint::flat([1.0, 1.0, 1.0, col[3]]), a);
        let shown = if riding && p < 1.0 {
            // Counts through the values as it passes them.
            let v = bottom + (top - bottom) * ((y1 - at[1]) / (y1 - y0)) as f64;
            Number { value: v, decimals: list[i].decimals, before: list[i].before.clone(), after: list[i].after.clone() }.show(1.0)
        } else {
            list[i].show(1.0)
        };
        // A number wider than the chart sits in the middle.
        let half = (text_width(&shown, big, 600.0) * 0.5).min(w * 0.5);
        write(c, f, &shown, big, 600.0, Align::Center, [at[0].clamp(x0 + half, x1 - half), at[1] - big * 1.05 - thick], ink, a);
    }
}

fn cut_right(m: &mut Mask, x: f32) {
    for row in m.a.chunks_mut(m.w.max(1)) {
        for (i, a) in row.iter_mut().enumerate() {
            *a *= (x - (m.x + i as i32) as f32).clamp(0.0, 1.0);
        }
    }
}

/// A smooth line through points that never rises above or falls below them.
fn through(p: &[Pt]) -> Vec<Command> {
    let n = p.len();
    let mut out = vec![Command::MoveTo(raster::v(p[0]))];
    if n < 2 {
        return out;
    }
    let slope: Vec<f32> = p.windows(2).map(|q| (q[1][1] - q[0][1]) / (q[1][0] - q[0][0]).max(1e-6)).collect();
    let tangent: Vec<f32> = (0..n)
        .map(|i| {
            if i == 0 || i == n - 1 {
                return slope[i.min(n - 2)];
            }
            let (a, b) = (slope[i - 1], slope[i]);
            if a * b <= 0.0 { 0.0 } else { 2.0 * a * b / (a + b) }
        })
        .collect();
    for i in 0..n - 1 {
        let d = (p[i + 1][0] - p[i][0]) / 3.0;
        out.push(Command::CurveTo(
            raster::v([p[i][0] + d, p[i][1] + tangent[i] * d]),
            raster::v([p[i + 1][0] - d, p[i + 1][1] - tangent[i + 1] * d]),
            raster::v(p[i + 1]),
        ));
    }
    out
}

fn at_x(path: &[Command], x: f32) -> Option<f32> {
    let lines = raster::flatten(path, 0.05);
    let l = &lines.first()?.0;
    l.windows(2).find(|q| q[0][0] <= x && x <= q[1][0]).map(|q| q[0][1] + (q[1][1] - q[0][1]) * ((x - q[0][0]) / (q[1][0] - q[0][0]).max(1e-6)))
}

/// Runs from the first to the second colour and from light to dark, so parts next to each other differ.
fn part_color(a: [f32; 4], b: [f32; 4], i: usize, n: usize) -> [f32; 4] {
    if n < 2 {
        return a;
    }
    let t = i as f32 / (n - 1) as f32;
    let mut l = mix_lab(to_lab(a), to_lab(b), t);
    let reach = ((n - 2) as f32 * 0.09).min(0.34);
    l[0] = (l[0] + reach * (0.4 - t)).clamp(0.2, 0.97);
    let p = from_lab(l);
    let s = vv_frame::straight(p);
    [s[0].min(1.0), s[1].min(1.0), s[2].min(1.0), p[3]]
}

fn ring(c: &Canvas, f: &mut Frame, list: &[Number], names: &[String]) {
    let [w, h] = c.size("size");
    let (color, color2, ink) = (c.color("color"), c.color("color2"), c.color("text_color"));
    let p = c.num("progress").clamp(0.0, 1.0);
    let place = c.place();
    let total: f64 = list.iter().map(|v| v.value.max(0.0)).sum();
    if total <= 0.0 {
        return;
    }
    let n = list.len();
    let r = (w.min(h) * 0.5).max(4.0);
    let wide = r * 0.24;
    // The names sit beside the ring when there is room.
    let row = (h / n as f32).min(h * 0.13).min(84.0);
    let size = (row * 0.42).max(6.0);
    let show = |i: usize| names.get(i).filter(|s| !s.is_empty());
    let key = (0..n).map(|i| text_width(show(i).map_or("", |s| s), size, 500.0) + text_width(&list[i].show(1.0), size, 600.0)).fold(0.0, f32::max) + size * 3.4;
    let room = names.iter().any(|s| !s.is_empty()) && w >= r * 2.0 + key + size * 2.0;
    let left = if room { -(r * 2.0 + size * 2.4 + key) * 0.5 } else { -r };
    let cx = left + r;
    let sweep = if p >= 1.0 { 1.0 } else { settle(p / 0.9) };
    let space = if n > 1 { (h / 500.0 * 5.0).max(2.0) / (r - wide * 0.5) } else { 0.0 };
    let mut a = 0.0f32;
    for (i, v) in list.iter().enumerate() {
        let part = (v.value.max(0.0) / total) as f32;
        let (a0, a1) = (a * TAU * sweep, (a + part) * TAU * sweep);
        a += part;
        let col = part_color(color, color2, i, n);
        let (b0, b1) = (a0 + space * 0.5 * sweep, a1 - space * 0.5 * sweep);
        if b1 > b0 {
            let arc = raster::arc(cx, 0.0, r - wide * 0.5, b0 - PI * 0.5, b1 - PI * 0.5);
            raster::stroke_path(f, &raster::transform(&arc, &place), Pen::sharp(wide * c.k), &Paint::flat(col), 1.0);
        }
        if room {
            let t = stagger(p, i, n);
            let y = (i as f32 - (n - 1) as f32 * 0.5) * row;
            let x = cx + r + size * 2.4 + (1.0 - settle(t)) * size;
            let alpha = smooth(t * 1.6);
            let box_ = raster::rect(x, y - size * 0.36, size * 0.72, size * 0.72, size * 0.2);
            raster::fill_path(f, &raster::transform(&box_, &place), &Paint::flat(col), alpha);
            write(c, f, show(i).map_or("", |s| s), size, 500.0, Align::Left, [x + size * 1.25, y], [ink[0], ink[1], ink[2], ink[3] * 0.75], alpha);
            write(c, f, &v.show(settle(t)), size, 600.0, Align::Right, [x + key, y], ink, alpha);
        }
    }
    // Shares always add up to the same number, so the largest one says more.
    let share = list.iter().all(|v| v.after.trim() == "%");
    let value = if share { list.iter().map(|v| v.value).fold(0.0, f64::max) } else { total };
    let sum = Number { value, decimals: list.iter().map(|v| v.decimals).max().unwrap_or(0), before: list[0].before.clone(), after: list[0].after.clone() };
    let text = sum.show(settle(p));
    let fit = (r - wide) * 1.35 / text_width(&sum.show(1.0), 100.0, 600.0).max(1.0) * 100.0;
    write(c, f, &text, fit.min(r * 0.42), 600.0, Align::Center, [cx, 0.0], ink, smooth(p * 4.0));
}

pub fn progress(c: &Canvas) -> Frame {
    let mut f = c.blank();
    let [w, h] = c.size("size");
    let (color, track) = (Paint::flat(c.color("color")), Paint::flat(c.color("track")));
    let p = c.num("progress").clamp(0.0, 1.0);
    let place = c.place();
    if c.text("style") == "ring" {
        // The default size is a flat bar, which would leave a tiny ring.
        let d = if w.min(h) * 4.0 < w.max(h) { w.max(h) * 0.35 } else { w.min(h) };
        let wide = if w.min(h) * 4.0 < w.max(h) { w.min(h).max(2.0) } else { d * 0.09 };
        let r = d * 0.5 - wide * 0.5;
        raster::stroke_path(&mut f, &raster::transform(&raster::ellipse(0.0, 0.0, r, r), &place), Pen::sharp(wide * c.k), &track, 1.0);
        if p > 0.0 {
            let arc = if p >= 1.0 { raster::ellipse(0.0, 0.0, r, r) } else { raster::arc(0.0, 0.0, r, -PI * 0.5, -PI * 0.5 + TAU * p) };
            raster::stroke_path(&mut f, &raster::transform(&arc, &place), Pen::round(wide * c.k), &color, 1.0);
        }
        return f;
    }
    let (r, up) = (w.min(h) * 0.5, h > w);
    let bar = |k: f32| {
        if up { raster::rect(-w * 0.5, h * 0.5 - h * k, w, h * k, r) } else { raster::rect(-w * 0.5, -h * 0.5, w * k, h, r) }
    };
    raster::fill_path(&mut f, &raster::transform(&bar(1.0), &place), &track, 1.0);
    // The round end keeps its shape and slides in from behind the edge.
    let clip = Mask::fill(&raster::transform(&bar(1.0), &place), raster::whole(&f));
    let (len, thick) = (w.max(h), w.min(h));
    let front = thick + len * p;
    if p > 0.0 && !clip.is_empty() {
        let path = if up { raster::rect(-w * 0.5, h * 0.5 + thick - front, w, front, r) } else { raster::rect(-w * 0.5 - thick, -h * 0.5, front, h, r) };
        let mut m = Mask::fill(&raster::transform(&path, &place), raster::whole(&f));
        m.weigh(&clip, f32::min);
        raster::paint(&mut f, &m, &color, 1.0);
    }
    f
}

/// Loudness by band, following peaks at once and falling back slowly.
fn levels(c: &Canvas, bands: usize) -> Vec<f32> {
    let keep = c.num("smoothing").clamp(0.0, 0.98);
    let fps = c.cx.fps.max(1.0);
    let get = |s: f64| c.cx.sources.spectrum(c.cx.project, c.cx.sequence, s, bands);
    let mut out = get(c.cx.sequence_seconds);
    out.resize(bands, 0.0);
    if keep > 0.01 {
        // Frames until a peak has all but gone, looked at in a few steps.
        let far = (0.12f32.ln() / keep.ln()).clamp(1.0, 40.0);
        let steps = (far.ceil() as usize).min(if c.cx.draft { 4 } else { 8 });
        for i in 1..=steps {
            let back = far * i as f32 / steps as f32;
            let s = c.cx.sequence_seconds - back as f64 / fps;
            if s < 0.0 {
                break;
            }
            let k = keep.powf(back);
            out.iter_mut().zip(get(s)).for_each(|(o, v)| *o = o.max(v * k));
        }
    }
    out.iter_mut().for_each(|v| *v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 });
    // Neighbours pull on each other a little.
    let soft: Vec<f32> = (0..bands).map(|i| out[i] * 0.7 + (out[i.saturating_sub(1)] + out[(i + 1).min(bands - 1)]) * 0.15).collect();
    soft
}

pub fn waveform(c: &Canvas) -> Frame {
    let mut f = c.blank();
    let [w, h] = c.size("size");
    let (color, color2) = (c.color("color"), c.color("color2"));
    let n = c.num("bands").round().max(4.0) as usize;
    let v = levels(c, n);
    let place = c.place();
    let to = |p: Pt| [c.mid[0] + p[0] * c.k, c.mid[1] + p[1] * c.k];
    let slot = w / n as f32;
    let bar = slot * 0.62;
    let style = c.text("style");
    match style.as_str() {
        "line" => {
            // Low sounds in the middle, high ones at both sides, above and below.
            let m = n * 2 - 1;
            let at = |i: usize| {
                let far = (i as i32 - (n as i32 - 1)).unsigned_abs() as usize;
                let edge = 1.0 - (far as f32 / n as f32).powi(3);
                v[far] * edge
            };
            let x = |i: usize| -w * 0.5 + w * (i as f32 + 0.5) / m as f32;
            let line = |k: f32| {
                let mut p: Vec<Pt> = vec![[-w * 0.5, 0.0]];
                p.extend((0..m).map(|i| [x(i), -at(i) * h * 0.5 * k]));
                p.push([w * 0.5, 0.0]);
                raster::transform(&through(&p), &place)
            };
            let paint = |a: f32| {
                let edge = [color2[0], color2[1], color2[2], color2[3] * a * 0.25];
                let q = [color2[0], color2[1], color2[2], color2[3] * a];
                let (p0, p1) = (to([-w * 0.5, 0.0]), to([w * 0.5, 0.0]));
                let stops = [(0.0, edge), (0.22, q), (0.5, [color[0], color[1], color[2], color[3] * a]), (0.78, q), (1.0, edge)];
                Paint::Ramp { colors: Arc::new(ramp(&stops, 257)), dx: 1.0 / (p1[0] - p0[0]).max(1.0), dy: 0.0, c: -p0[0] / (p1[0] - p0[0]).max(1.0) }
            };
            let thick = (h * 0.016).max(2.0) * c.k;
            for (k, a, t) in [(-0.45, 0.22, 0.7), (0.55, 0.3, 0.7), (-0.9, 0.5, 0.85), (1.0, 1.0, 1.0)] {
                raster::stroke_path(&mut f, &line(k), Pen::round(thick * t), &paint(a), 1.0);
            }
        }
        "ring" => {
            let r = w.min(h) * 0.5;
            // Both halves mirror each other, so the ring closes.
            let count = n * 2;
            let r0 = r * 0.6;
            let wide = (TAU * r0 / count as f32 * 0.55).max(0.5);
            let colors: Vec<Px> = ramp(&[(0.0, color), (1.0, color2)], 65);
            let mut groups: Vec<Vec<Command>> = vec![vec![]; 9];
            for i in 0..count {
                let band = if i < n { i } else { count - 1 - i };
                let a = (i as f32 + 0.5) / count as f32 * TAU + PI * 0.5;
                let len = v[band] * (r - r0 - wide);
                let (s, co) = a.sin_cos();
                let line = raster::from_lines(&[(vec![[co * r0, s * r0], [co * (r0 + len + 0.01), s * (r0 + len + 0.01)]], false)]);
                groups[band * 8 / n.max(1)].extend(raster::stroke(&raster::transform(&line, &place), Pen::round(wide * c.k)));
            }
            for (i, g) in groups.iter().enumerate().filter(|(_, g)| !g.is_empty()) {
                raster::fill_path(&mut f, g, &Paint::Flat(colors[i * 8]), 1.0);
            }
        }
        _ => {
            let mirror = style == "mirror";
            let mut path = vec![];
            for (i, l) in v.iter().enumerate() {
                let x = -w * 0.5 + slot * (i as f32 + 0.5) - bar * 0.5;
                // A silent band rests as a dot.
                let tall = (l * h).max(bar.min(h));
                let y = if mirror { -tall * 0.5 } else { h * 0.5 - tall };
                path.extend(raster::rect(x, y, bar, tall, bar * 0.5));
            }
            let paint = if mirror {
                let (a, b) = (to([0.0, -h * 0.5]), to([0.0, h * 0.5]));
                Paint::Ramp {
                    colors: Arc::new(ramp(&[(0.0, color2), (0.5, color), (1.0, color2)], 129)),
                    dx: 0.0,
                    dy: 1.0 / (b[1] - a[1]).max(1.0),
                    c: -a[1] / (b[1] - a[1]).max(1.0),
                }
            } else {
                along(to([0.0, h * 0.5]), to([0.0, -h * 0.5]), color2, color)
            };
            raster::fill_path(&mut f, &raster::transform(&path, &place), &paint, 1.0);
        }
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_numbers() {
        let n = numbers("12, -3.5, $40, 25%, .5, 7 8, -$900");
        let v: Vec<f64> = n.iter().map(|n| n.value).collect();
        assert_eq!(v, [12.0, -3.5, 40.0, 25.0, 0.5, 7.0, 8.0, -900.0]);
        assert_eq!(n[2].show(1.0), "$40");
        assert_eq!(n[3].show(0.5), "13%");
        assert_eq!(n[7].show(1.0), "\u{2212}$900");
        assert!(numbers("none").is_empty());
    }

    #[test]
    fn names_on_lines_keep_their_commas() {
        assert_eq!(labels("Bergen, Norway\nTurku, Finland"), ["Bergen, Norway", "Turku, Finland"]);
        assert_eq!(labels("Mon, Tue; Wed"), ["Mon", "Tue", "Wed"]);
    }

    #[test]
    fn clean_scale() {
        assert_eq!(scale_of(80.0), (80.0, 20.0));
        assert_eq!(scale_of(3.0), (3.0, 1.0));
    }
}
