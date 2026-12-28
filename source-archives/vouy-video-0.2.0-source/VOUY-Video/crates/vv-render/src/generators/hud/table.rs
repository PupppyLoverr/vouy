//! Charts from a small table: several series, figures on the scale, units, one part that stands out.
//!
//! `values` begins with the line `table`. Then come settings, one on a line, and `row:` lines with one number for each
//! series. `labels` holds one name on a line.
//!
//! Bars always stand on zero. Every figure that is written is one of the table, never one on the way there.

use super::super::Canvas;
use super::{cut_right, scale_of, settle, stagger};
use crate::text::draw::{self, Style};
use crate::text::layout::{self, Align, Spec};
use crate::text::raster::{self, Mask, Paint, Pen, Pt};
use crate::text::smooth;
use std::f32::consts::{PI, TAU};
use std::sync::Arc;
use vv_frame::Frame;
use zeno::Command;

/// Points along the chart and series beside each other.
const MOST_ROWS: usize = 2000;
const MOST_SERIES: usize = 8;

#[derive(Default)]
struct Table {
    rows: Vec<Vec<f64>>,
    names: Vec<String>,
    before: String,
    after: String,
    decimals: usize,
    mark: Option<usize>,
    text: f32,
    font: String,
    colors: Vec<[f32; 4]>,
    quiet: [f32; 4],
    surface: [f32; 4],
    from: f64,
    at: Vec<f64>,
    total: String,
}

pub(super) fn is_table(values: &str) -> bool {
    values.lines().next().is_some_and(|l| l.trim() == "table")
}

fn read(c: &Canvas, values: &str, labels: &str) -> Table {
    let ink = c.color("text_color");
    let mut t = Table { font: "Geist".into(), text: (c.size("size")[1] * 0.05).clamp(12.0, 60.0), quiet: [ink[0], ink[1], ink[2], ink[3] * 0.35], ..Default::default() };
    let color = |s: &str| vv_core::value::parse_color(s).map(|q| c.fit(q));
    let nums = |s: &str| -> Vec<f64> { s.split_whitespace().filter_map(|n| n.parse().ok()).filter(|n: &f64| n.is_finite()).collect() };
    for line in values.lines().skip(1) {
        let Some((key, v)) = line.split_once(':') else { continue };
        // Units may begin or end with a space.
        let plain = v.strip_prefix(' ').unwrap_or(v);
        let v = v.trim();
        match key.trim() {
            "row" if t.rows.len() < MOST_ROWS => t.rows.push(nums(v)),
            "before" => t.before = plain.into(),
            "after" => t.after = plain.into(),
            "decimals" => t.decimals = v.parse().unwrap_or(0usize).min(6),
            "highlight" => t.mark = v.parse().ok(),
            "text" => t.text = v.parse().ok().filter(|n: &f32| n.is_finite()).unwrap_or(t.text).clamp(4.0, 400.0),
            "font" if !v.is_empty() => t.font = v.into(),
            "colors" => t.colors = v.split_whitespace().filter_map(color).collect(),
            "quiet" => t.quiet = color(v).unwrap_or(t.quiet),
            "surface" => t.surface = color(v).unwrap_or(t.surface),
            "from" => t.from = v.parse().ok().filter(|n: &f64| n.is_finite()).unwrap_or(0.0),
            "at" => t.at = nums(v),
            "total" => t.total = v.into(),
            _ => {}
        }
    }
    let wide = t.rows.first().map_or(0, Vec::len).min(MOST_SERIES);
    t.rows.retain(|r| r.len() >= wide);
    t.rows.iter_mut().for_each(|r| r.truncate(wide));
    if wide == 0 {
        t.rows.clear();
    }
    t.names = labels.lines().map(|l| l.trim().to_string()).collect();
    t.names.resize(t.rows.len(), String::new());
    t.mark = t.mark.filter(|m| *m < t.rows.len());
    if t.colors.is_empty() {
        t.colors = vec![c.color("color"), c.color("color2")];
    }
    t
}

/// Large figures are written short, with two decimals at most.
fn figure(v: f64, decimals: usize, short: bool) -> String {
    let n = |v, d| super::super::titles::number(v, d, true);
    if short {
        for (size, name) in [(1e12, "tn"), (1e9, "bn"), (1e6, "M")] {
            if v.abs() >= size {
                let t = n(v / size, 2);
                let t = if t.contains('.') { t.trim_end_matches('0').trim_end_matches('.') } else { &t };
                return format!("{t}{name}");
            }
        }
    }
    n(v, decimals)
}

impl Table {
    fn series(&self) -> usize {
        self.rows.first().map_or(0, Vec::len)
    }

    /// Figures above a million are written short when the unit leaves room for that.
    fn show(&self, v: f64, decimals: usize) -> String {
        let t = figure(v, decimals, !self.after.trim_start().starts_with(['M', 'm', 'b', 't', 'k', 'K']));
        match t.strip_prefix('\u{2212}') {
            Some(n) => format!("\u{2212}{}{n}{}", self.before, self.after),
            None => format!("{}{t}{}", self.before, self.after),
        }
    }

    fn color(&self, i: usize) -> [f32; 4] {
        self.colors[i % self.colors.len()]
    }

    fn layout(&self, text: &str, size: f32, weight: f32, align: Align) -> Arc<layout::Layout> {
        layout::layout(&Spec {
            text: text.into(),
            font: self.font.clone(),
            weight,
            italic: false,
            size,
            tracking: 0.0,
            space: 0.0,
            line_height: 1.15,
            align,
            wrap: 0.0,
            balance: false,
            tabular: true,
            min_width: 0.0,
            words: vec![],
        })
    }

    fn width(&self, text: &str, size: f32, weight: f32) -> f32 {
        self.layout(text, size, weight, Align::Left).lines.first().map_or(0.0, |l| l.x1 - l.x0)
    }

    #[allow(clippy::too_many_arguments)]
    fn write(&self, c: &Canvas, f: &mut Frame, text: &str, size: f32, weight: f32, align: Align, at: Pt, color: [f32; 4], alpha: f32) {
        if text.is_empty() || alpha <= 0.0 {
            return;
        }
        let l = self.layout(text, size, weight, align);
        let Some(line) = l.lines.first() else { return };
        let x = match align {
            Align::Left => at[0] - line.x0,
            Align::Center => at[0] - (line.x0 + line.x1) * 0.5,
            Align::Right => at[0] - line.x1,
        };
        draw::stamp(f, &l, &Style::plain([color[0], color[1], color[2], color[3] * alpha]), [c.mid[0] + x * c.k, c.mid[1] + at[1] * c.k], c.k);
    }

    /// A name on one line, or on two when that fits better. None when it fits on neither.
    fn broken(&self, name: &str, size: f32, room: f32) -> Option<Vec<String>> {
        if self.width(name, size, 500.0) <= room {
            return Some(vec![name.into()]);
        }
        let words: Vec<&str> = name.split_whitespace().collect();
        (1..words.len())
            .map(|i| vec![words[..i].join(" "), words[i..].join(" ")])
            .map(|l| (l.iter().map(|t| self.width(t, size, 500.0)).fold(0.0, f32::max), l))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .filter(|l| l.0 <= room)
            .map(|l| l.1)
    }

    /// Cuts a name that has no room, and says so with three dots.
    fn cut(&self, name: &str, size: f32, weight: f32, room: f32) -> String {
        if self.width(name, size, weight) <= room {
            return name.into();
        }
        let mut t: Vec<char> = name.chars().collect();
        while !t.is_empty() {
            t.pop();
            let s: String = t.iter().collect::<String>().trim_end().to_string() + "\u{2026}";
            if self.width(&s, size, weight) <= room {
                return s;
            }
        }
        String::new()
    }
}

fn soft(c: [f32; 4], a: f32) -> [f32; 4] {
    [c[0], c[1], c[2], c[3] * a]
}

fn flat(c: &Canvas, f: &mut Frame, path: &[Command], color: [f32; 4], alpha: f32) {
    raster::fill_path(f, &raster::transform(path, &c.place()), &Paint::flat(color), alpha);
}

/// Places a value on the scale, and the lines that go with it.
struct Scale {
    low: f64,
    high: f64,
    step: f64,
    decimals: usize,
}

impl Scale {
    fn of(t: &Table, zero: bool) -> Scale {
        let all = || t.rows.iter().flatten().copied();
        let from = if zero { 0.0 } else { t.from };
        let (hi, lo) = (all().fold(from, f64::max), all().fold(from, f64::min));
        let (_, step) = scale_of((hi - lo).max(1e-9));
        let (low, high) = ((lo / step + 1e-9).floor() * step, (hi / step - 1e-9).ceil() * step);
        let decimals = (0..6).find(|d| ((step * 10f64.powi(*d)).round() - step * 10f64.powi(*d)).abs() < 1e-6 * step * 10f64.powi(*d)).unwrap_or(6) as usize;
        Scale { low, high: if high > low { high } else { low + step }, step, decimals }
    }

    fn at(&self, v: f64) -> f32 {
        ((v - self.low) / (self.high - self.low)) as f32
    }

    fn lines(&self) -> Vec<f64> {
        let n = ((self.high - self.low) / self.step).round().clamp(1.0, 20.0) as i64;
        (0..=n).map(|i| self.low + self.step * i as f64).map(|v| if v.abs() < self.step * 1e-6 { 0.0 } else { v }).collect()
    }
}

pub(super) fn chart(c: &Canvas, f: &mut Frame, style: &str) {
    let t = read(c, &c.text("values"), &c.text("labels"));
    if t.rows.is_empty() {
        return;
    }
    match style {
        "ring" => ring(c, f, &t),
        "line" | "area" => line(c, f, &t, style == "area"),
        _ => {
            let slot = c.size("size")[0] / t.rows.len() as f32;
            // Names that do not fit side by side get a line of their own.
            if t.names.iter().all(|n| t.broken(n, t.text, slot * 0.94).is_some()) { columns(c, f, &t) } else { bars(c, f, &t) }
        }
    }
}

/// The parts of a row beside each other: thickness of one, and where each begins from the middle of the row.
fn beside(slot: f32, gap: f32, n: usize, most: f32) -> (f32, Vec<f32>) {
    let space = if n > 1 { (slot * 0.012).clamp(1.5, 4.0) } else { 0.0 };
    let one = ((slot * (1.0 - gap) - space * (n - 1) as f32) / n as f32).min(most).max(0.5);
    let whole = one * n as f32 + space * (n - 1) as f32;
    (one, (0..n).map(|i| -whole * 0.5 + (one + space) * i as f32).collect())
}

fn shade_of(t: &Table, row: usize, series: usize) -> [f32; 4] {
    match t.mark {
        Some(m) if m != row && t.series() == 1 => t.quiet,
        Some(m) if m != row => soft(t.color(series), 0.42),
        _ => t.color(series),
    }
}

fn columns(c: &Canvas, f: &mut Frame, t: &Table) {
    let [w, h] = c.size("size");
    let ink = c.color("text_color");
    let p = c.num("progress").clamp(0.0, 1.0);
    let (n, m, size) = (t.rows.len(), t.series(), t.text);
    let big = size * 1.12;
    let gap = c.num("gap").clamp(0.0, 0.9);
    let named = t.names.iter().any(|s| !s.is_empty());
    let texts: Vec<Vec<String>> = t.rows.iter().map(|r| r.iter().map(|v| t.show(*v, t.decimals)).collect()).collect();
    let widest = texts.iter().flatten().map(|s| t.width(s, big, 600.0)).fold(0.0, f32::max);
    let slot = w / n as f32;
    let (one, _) = beside(slot, gap, m, size * 6.0);
    // With a figure on every bar the scale says nothing more.
    let told = if m == 1 { widest <= slot * 0.94 } else { widest <= one * 1.04 };
    let scale = Scale::of(t, true);
    let edge = if told { 0.0 } else { scale.lines().iter().map(|v| t.width(&t.show(*v, scale.decimals), size, 500.0)).fold(0.0, f32::max) + size * 0.7 };
    let (x0, x1) = (-w * 0.5 + edge, w * 0.5);
    let slot = (x1 - x0) / n as f32;
    let (one, starts) = beside(slot, gap, m, size * 6.0);
    let rows: Vec<Vec<String>> = t.names.iter().map(|s| t.broken(s, size, slot * 0.94).unwrap_or_else(|| vec![t.cut(s, size, 500.0, slot * 0.94)])).collect();
    let deep = rows.iter().map(Vec::len).max().unwrap_or(1) as f32;
    let (hi, lo) = if told { (t.rows.iter().flatten().copied().fold(0.0, f64::max), t.rows.iter().flatten().copied().fold(0.0, f64::min)) } else { (scale.high, scale.low) };
    let y0 = -h * 0.5 + if told { big * 1.7 } else { size * 0.6 };
    let y1 = h * 0.5 - if named { size * (0.9 + 1.15 * deep) } else { 2.0 } - if told && lo < 0.0 { big * 1.5 } else { 0.0 };
    let y_of = |v: f64| y1 - ((v - lo) / (hi - lo).max(1e-12)) as f32 * (y1 - y0);
    let hair = (size / 18.0).clamp(1.0, 4.0);
    let shown = settle(p / 0.3);
    if !told {
        for v in scale.lines() {
            let y = y_of(v);
            flat(c, f, &raster::rect(x0, y - hair * 0.5, (x1 - x0) * shown, hair, 0.0), soft(ink, 0.13), 1.0);
            t.write(c, f, &t.show(v, scale.decimals), size, 500.0, Align::Right, [x0 - size * 0.7, y], soft(ink, 0.66), shown);
        }
    }
    for (i, r) in t.rows.iter().enumerate() {
        let part = stagger(p, i, n);
        let mid = x0 + slot * (i as f32 + 0.5);
        for (s, v) in r.iter().enumerate() {
            let y = y_of(0.0) + (y_of(*v) - y_of(0.0)) * if part >= 1.0 { 1.0 } else { settle(part) };
            let (a, b) = (y.min(y_of(0.0)), y.max(y_of(0.0)));
            let x = mid + starts[s];
            if b - a > 0.05 {
                let r = (one * 0.12).min(size * 0.22).min(b - a);
                // Round where the value is, square where it stands.
                let path = raster::rect(x, if *v < 0.0 { a - r } else { a }, one, b - a + r, r);
                let mut mask = Mask::fill(&raster::transform(&path, &c.place()), raster::whole(f));
                mask.keep_rows(c.mid[1] + a * c.k, c.mid[1] + b * c.k);
                raster::paint(f, &mask, &Paint::flat(shade_of(t, i, s)), 1.0);
            }
            if told {
                let y = if *v < 0.0 { y_of(*v) + big * 0.8 } else { y_of(*v) - big * 0.8 };
                let quiet = t.mark.is_some_and(|q| q != i);
                t.write(c, f, &texts[i][s], big, 600.0, Align::Center, [x + one * 0.5, y], soft(ink, if quiet { 0.72 } else { 1.0 }), smooth((part - 0.55) / 0.35));
            }
        }
        for (k, line) in rows[i].iter().enumerate() {
            let y = h * 0.5 - size * (0.55 + 1.15 * (deep - 1.0 - k as f32));
            let strong = t.mark == Some(i);
            t.write(c, f, line, size, if strong { 600.0 } else { 500.0 }, Align::Center, [mid, y], soft(ink, if strong { 1.0 } else { 0.74 }), smooth(part * 2.0));
        }
    }
    flat(c, f, &raster::rect(x0, y_of(0.0) - hair * 0.5, (x1 - x0) * shown, hair, 0.0), soft(ink, 0.55), 1.0);
}

/// Bars that lie, for long names and tall frames.
fn bars(c: &Canvas, f: &mut Frame, t: &Table) {
    let [w, h] = c.size("size");
    let ink = c.color("text_color");
    let p = c.num("progress").clamp(0.0, 1.0);
    let (n, m) = (t.rows.len(), t.series());
    let slot = h / n as f32;
    let size = t.text.min(slot * 0.5);
    let big = (size * 1.12).min(slot * 0.55);
    let texts: Vec<Vec<String>> = t.rows.iter().map(|r| r.iter().map(|v| t.show(*v, t.decimals)).collect()).collect();
    let longest = t.names.iter().map(|s| t.width(s, size, 600.0)).fold(0.0, f32::max);
    // The names stand before the bars, or above them when they would take the room.
    let above = longest > w * 0.36 && slot > size * 2.6;
    let edge = if above || longest <= 0.0 { 0.0 } else { longest.min(w * 0.42) + size * 0.8 };
    let head = if above { size * 1.5 } else { 0.0 };
    let (one, starts) = beside(slot - head, c.num("gap").clamp(0.0, 0.9), m, size * 2.4);
    let told = m == 1 || one >= big * 0.86;
    let (hi, lo) = (t.rows.iter().flatten().copied().fold(0.0, f64::max), t.rows.iter().flatten().copied().fold(0.0, f64::min));
    let widest = if told { texts.iter().flatten().map(|s| t.width(s, big, 600.0)).fold(0.0, f32::max) + size * 0.9 } else { size };
    let scale = Scale::of(t, true);
    let foot = if told { 0.0 } else { size * 1.7 };
    let slot = (h - foot) / n as f32;
    let (one, starts) = if told { (one, starts) } else { beside(slot - head, c.num("gap").clamp(0.0, 0.9), m, size * 2.4) };
    let (hi, lo) = if told { (hi, lo) } else { (scale.high, scale.low) };
    let (x0, x1) = (-w * 0.5 + edge + if lo < 0.0 && told { widest } else { 0.0 }, w * 0.5 - widest);
    let x_of = |v: f64| x0 + ((v - lo) / (hi - lo).max(1e-12)) as f32 * (x1 - x0);
    let hair = (size / 18.0).clamp(1.0, 4.0);
    let shown = settle(p / 0.3);
    if !told {
        for v in scale.lines() {
            flat(c, f, &raster::rect(x_of(v) - hair * 0.5, -h * 0.5, hair, (h - foot) * shown, 0.0), soft(ink, 0.13), 1.0);
            t.write(c, f, &t.show(v, scale.decimals), size, 500.0, Align::Center, [x_of(v), h * 0.5 - size * 0.55], soft(ink, 0.66), shown);
        }
    }
    for (i, r) in t.rows.iter().enumerate() {
        let part = stagger(p, i, n);
        let top = -h * 0.5 + slot * i as f32;
        let mid = top + head + (slot - head) * 0.5 - if above { size * 0.1 } else { 0.0 };
        let strong = t.mark == Some(i);
        let quiet = t.mark.is_some() && !strong;
        let color = soft(ink, if strong { 1.0 } else { 0.8 });
        let weight = if strong { 600.0 } else { 500.0 };
        let name = t.cut(&t.names[i], size, weight, if above { w } else { edge - size * 0.4 });
        t.write(c, f, &name, size, weight, Align::Left, [-w * 0.5, if above { mid + starts[0] - size * 0.85 } else { mid }], color, smooth(part * 2.0));
        for (s, v) in r.iter().enumerate() {
            let x = x_of(0.0) + (x_of(*v) - x_of(0.0)) * if part >= 1.0 { 1.0 } else { settle(part) };
            let (a, b) = (x.min(x_of(0.0)), x.max(x_of(0.0)));
            let y = mid + starts[s];
            if b - a > 0.05 {
                let r = (one * 0.12).min(size * 0.22).min(b - a);
                let path = raster::rect(if *v < 0.0 { a } else { a - r }, y, b - a + r, one, r);
                let mut mask = Mask::fill(&raster::transform(&path, &c.place()), raster::whole(f));
                if *v < 0.0 {
                    cut_right(&mut mask, c.mid[0] + b * c.k);
                } else {
                    cut_left(&mut mask, c.mid[0] + a * c.k);
                }
                raster::paint(f, &mask, &Paint::flat(shade_of(t, i, s)), 1.0);
            }
            if told {
                let (x, align) = if *v < 0.0 { (x_of(*v) - size * 0.45, Align::Right) } else { (x_of(*v) + size * 0.45, Align::Left) };
                t.write(c, f, &texts[i][s], big, 600.0, align, [x, y + one * 0.5], soft(ink, if quiet { 0.72 } else { 1.0 }), smooth((part - 0.55) / 0.35));
            }
        }
    }
    // Names above the bars begin where the bars do, and a line would run through them.
    if !above || lo < 0.0 {
        flat(c, f, &raster::rect(x_of(0.0) - hair * 0.5, -h * 0.5, hair, (h - foot) * shown, 0.0), soft(ink, 0.55), 1.0);
    }
}

fn cut_left(m: &mut Mask, x: f32) {
    for row in m.a.chunks_mut(m.w.max(1)) {
        for (i, a) in row.iter_mut().enumerate() {
            *a *= ((m.x + i as i32 + 1) as f32 - x).clamp(0.0, 1.0);
        }
    }
}

fn line(c: &Canvas, f: &mut Frame, t: &Table, area: bool) {
    let [w, h] = c.size("size");
    let ink = c.color("text_color");
    let p = c.num("progress").clamp(0.0, 1.0);
    let (n, m, size) = (t.rows.len(), t.series(), t.text);
    let big = size * 1.12;
    let scale = Scale::of(t, false);
    let edge = scale.lines().iter().map(|v| t.width(&t.show(*v, scale.decimals), size, 500.0)).fold(0.0, f32::max) + size * 0.7;
    let last: Vec<String> = t.rows[n - 1].iter().map(|v| t.show(*v, t.decimals)).collect();
    let end = last.iter().map(|s| t.width(s, big, 600.0)).fold(0.0, f32::max) + size * 0.9;
    let named = t.names.iter().any(|s| !s.is_empty());
    let (x0, x1) = (-w * 0.5 + edge + size * 0.3, w * 0.5 - end);
    let (y0, y1) = (-h * 0.5 + big * 1.3, h * 0.5 - if named { size * 2.0 } else { size * 0.6 });
    // Points stand where their time is, so a missing month leaves its room.
    let at: Vec<f64> = if t.at.len() == n && t.at.windows(2).all(|q| q[0] < q[1]) { t.at.clone() } else { (0..n).map(|i| i as f64).collect() };
    let span = (at[n - 1] - at[0]).max(1e-9);
    let x_of = |i: usize| if n > 1 { x0 + ((at[i] - at[0]) / span) as f32 * (x1 - x0) } else { (x0 + x1) * 0.5 };
    let y_of = |v: f64| y1 - scale.at(v) * (y1 - y0);
    let hair = (size / 18.0).clamp(1.0, 4.0);
    let shown = settle(p / 0.3);
    let right = x1 + size * 0.3;
    for v in scale.lines() {
        let (y, base) = (y_of(v), v == 0.0);
        flat(c, f, &raster::rect(x0 - size * 0.3, y - hair * 0.5, (right - x0 + size * 0.3) * shown, hair, 0.0), soft(ink, if base { 0.55 } else { 0.13 }), 1.0);
        t.write(c, f, &t.show(v, scale.decimals), size, 500.0, Align::Right, [x0 - size, y], soft(ink, 0.66), shown);
    }
    if named {
        // The first and the last name count most, then the one that stands out, then as many as fit evenly.
        let half: Vec<f32> = t.names.iter().map(|s| t.width(s, size, 600.0) * 0.5).collect();
        let place = |i: usize| x_of(i).clamp(-w * 0.5 + half[i], w * 0.5 - half[i]);
        let mut put: Vec<usize> = vec![];
        let room = |put: &[usize], i: usize| put.iter().all(|q| (place(*q) - place(i)).abs() > half[*q] + half[i] + size * 0.7);
        for i in t.mark.into_iter().chain([n - 1, 0]) {
            if !put.contains(&i) && room(&put, i) {
                put.push(i);
            }
        }
        let widest = half.iter().fold(0.0f32, |a, b| a.max(*b)) * 2.0 + size * 1.2;
        let every = ((widest * n as f32 / (x1 - x0).max(1.0)).ceil() as usize).max(1);
        for i in named_points(n, every) {
            if !put.contains(&i) && room(&put, i) {
                put.push(i);
            }
        }
        for i in put {
            let strong = t.mark == Some(i);
            t.write(c, f, &t.names[i], size, if strong { 600.0 } else { 500.0 }, Align::Center, [place(i), h * 0.5 - size * 0.55], soft(ink, if strong { 1.0 } else { 0.74 }), shown);
        }
    }
    let q = if p >= 1.0 { 1.0 } else { smooth(p) };
    let reach = x_of(0) + (x_of(n - 1) - x_of(0)) * q;
    let to = |x: f32| c.mid[0] + x * c.k;
    if let Some(i) = t.mark.filter(|i| *i != n - 1) {
        // From the point down to its name, so that it does not cross the figure above.
        let top = t.rows[i].iter().map(|v| y_of(*v)).fold(y1, f32::min);
        flat(c, f, &raster::rect(x_of(i) - hair * 0.5, top, hair, y1 - top, 0.0), soft(ink, 0.4), smooth((reach - x_of(i)) / (size * 2.0) + if q >= 1.0 { 1.0 } else { 0.0 }));
    }
    let thick = (size * 0.19).clamp(2.0, 20.0);
    let gaps = gaps(&at);
    let points: Vec<Vec<Pt>> = (0..m).map(|s| (0..n).map(|i| [x_of(i), y_of(t.rows[i][s])]).collect()).collect();
    if area && m == 1 && n > 1 && scale.low <= 0.0 && scale.high >= 0.0 {
        let mut shape = points[0].clone();
        shape.extend([[x_of(n - 1), y_of(0.0)], [x_of(0), y_of(0.0)]]);
        let mut mask = Mask::fill(&raster::transform(&raster::polygon(&shape), &c.place()), raster::whole(f));
        cut_right(&mut mask, to(reach));
        raster::paint(f, &mask, &Paint::flat(soft(t.color(0), 0.14)), 1.0);
    }
    for (s, list) in points.iter().enumerate().rev() {
        if n > 1 {
            // Straight from one figure to the next: a curve would show values that nobody measured.
            let mut parts: Vec<(Vec<Pt>, bool)> = vec![(vec![list[0]], false)];
            let mut open = vec![];
            for i in 1..n {
                if gaps[i - 1] {
                    open.push((vec![list[i - 1], list[i]], false));
                    parts.push((vec![list[i]], false));
                } else if let Some(p) = parts.last_mut() {
                    p.0.push(list[i]);
                }
            }
            parts.retain(|p| p.0.len() > 1);
            for (lines, pen) in [(parts, Pen::round(thick * c.k)), (open, Pen { dash: thick * 2.2 * c.k, ..Pen::round(thick * 0.7 * c.k) })] {
                if lines.is_empty() {
                    continue;
                }
                let mut mask = Mask::stroke(&raster::transform(&raster::from_lines(&lines), &c.place()), pen, raster::whole(f));
                if q < 1.0 {
                    cut_right(&mut mask, to(reach));
                }
                raster::paint(f, &mask, &Paint::flat(t.color(s)), 1.0);
            }
        }
    }
    let few = n <= 13 && m <= 2;
    for (s, list) in points.iter().enumerate().rev() {
        for (i, at) in list.iter().enumerate() {
            let strong = t.mark == Some(i) || i == n - 1;
            if !strong && !few {
                continue;
            }
            let come = if p >= 1.0 { 1.0 } else { smooth((reach - at[0]) / (size * 1.2)) };
            let r = thick * if strong { 1.55 } else { 1.05 } * come;
            let edge = r + size * 0.09 * come;
            flat(c, f, &raster::ellipse(at[0], at[1], edge, edge), [t.surface[0], t.surface[1], t.surface[2], t.surface[3].min(1.0)], come);
            flat(c, f, &raster::ellipse(at[0], at[1], r, r), t.color(s), come);
        }
    }
    // Figures at the end of each line, and at the point that stands out, as long as they do not touch.
    let mut taken: Vec<[f32; 4]> = vec![];
    let mut tell = |f: &mut Frame, text: &str, x: f32, y: f32, align: Align, alpha: f32| {
        let wide = t.width(text, big, 600.0);
        let from = match align {
            Align::Left => x,
            Align::Center => x - wide * 0.5,
            Align::Right => x - wide,
        };
        let b = [from, y - big * 0.52, from + wide, y + big * 0.52];
        if taken.iter().any(|o| b[0] < o[2] && o[0] < b[2] && b[1] < o[3] && o[1] < b[3]) {
            return;
        }
        taken.push(b);
        t.write(c, f, text, big, 600.0, align, [x, y], ink, alpha);
    };
    let done = if p >= 1.0 { 1.0 } else { smooth((q - 0.96) / 0.04) };
    // All of them or, among many lines, none: one figure alone would not tell which line it belongs to.
    let ends = spread(&points.iter().map(|l| l[n - 1][1]).collect::<Vec<_>>(), big * 1.12);
    if big * 1.12 * m as f32 <= y1 - y0 {
        for (s, y) in ends.into_iter().enumerate() {
            tell(f, &last[s], x_of(n - 1) + size * 0.75, y, Align::Left, done);
        }
    }
    if let Some(i) = t.mark.filter(|i| *i != n - 1) {
        let come = if p >= 1.0 { 1.0 } else { smooth((reach - x_of(i)) / (size * 2.0)) };
        for s in 0..m {
            let text = t.show(t.rows[i][s], t.decimals);
            let half = t.width(&text, big, 600.0) * 0.5;
            let [x, y] = points[s][i];
            // Beside the line where it climbs, so that the figure does not lie on it.
            let over = (0..m).all(|o| points[o][i][1] >= y);
            let y = if over { y - big * 1.0 } else { y + big * 1.05 };
            tell(f, &text, x.clamp(x0 + half, w * 0.5 - half), y, Align::Center, come);
        }
    }
}

/// Steps in time that are much longer than usual. Something is missing there, and the line is dashed.
fn gaps(at: &[f64]) -> Vec<bool> {
    let steps: Vec<f64> = at.windows(2).map(|w| w[1] - w[0]).collect();
    let mut sorted = steps.clone();
    sorted.sort_by(f64::total_cmp);
    let usual = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
    steps.iter().map(|s| steps.len() > 2 && *s > usual * 1.7).collect()
}

/// Which points get a name when there is room for every so many: the first, the last and even steps between.
fn named_points(n: usize, every: usize) -> Vec<usize> {
    let whole = n.saturating_sub(1);
    match (every..=every * 2).find(|e| whole % e == 0) {
        Some(e) => (0..n).step_by(e).collect(),
        None => {
            let k = (whole / every).max(1);
            (0..=k).map(|j| (j * whole + k / 2) / k).collect()
        }
    }
}

/// Moves places that lie closer than `gap` apart, and keeps their order.
fn spread(list: &[f32], gap: f32) -> Vec<f32> {
    let mut order: Vec<usize> = (0..list.len()).collect();
    order.sort_by(|a, b| list[*a].total_cmp(&list[*b]));
    let mut out = list.to_vec();
    for _ in 0..60 {
        for q in order.windows(2) {
            let push = (gap - (out[q[1]] - out[q[0]])) * 0.5;
            if push > 0.0 {
                out[q[0]] -= push;
                out[q[1]] += push;
            }
        }
    }
    out
}

fn ring(c: &Canvas, f: &mut Frame, t: &Table) {
    let [w, h] = c.size("size");
    let ink = c.color("text_color");
    let p = c.num("progress").clamp(0.0, 1.0);
    let n = t.rows.len();
    let list: Vec<f64> = t.rows.iter().map(|r| r[0]).collect();
    let total: f64 = list.iter().sum();
    // A part below nothing has no place in a whole.
    if total <= 0.0 || list.iter().any(|v| *v < 0.0) {
        return;
    }
    let texts: Vec<String> = list.iter().map(|v| t.show(*v, t.decimals)).collect();
    let color = |i: usize| match t.mark {
        Some(m) if m != i => {
            let after = (0..i).filter(|q| *q != m).count() as f32;
            soft(t.quiet, 1.0 - 0.45 * after / (n.max(3) - 2) as f32)
        }
        Some(_) => t.color(0),
        None => t.color(i),
    };
    let values = |size: f32| texts.iter().map(|s| t.width(s, size, 600.0)).fold(0.0, f32::max);
    let names = |size: f32| t.names.iter().map(|s| t.width(s, size, 600.0)).fold(0.0, f32::max);
    let beside = w >= h * 1.25;
    let mut size = t.text * 1.1;
    let (r, cx, cy, key_x, key_y, key_w, row);
    if beside {
        r = (h * 0.5).min(w * 0.26);
        let room = w - r * 2.0 - size * 3.0;
        while names(size) + values(size) + size * 3.6 > room && size > t.text * 0.6 {
            size *= 0.95;
        }
        row = (size * 2.3).min(h / n as f32);
        key_w = (names(size) + values(size) + size * 4.5).min(room);
        let left = -(r * 2.0 + size * 3.0 + key_w) * 0.5;
        (cx, cy) = (left + r, 0.0);
        (key_x, key_y) = (cx + r + size * 3.0, -row * (n - 1) as f32 * 0.5);
    } else {
        row = (size * 2.0).min(h * 0.5 / n as f32);
        let keys = row * n as f32;
        r = ((h - keys - size * 2.0) * 0.5).min(w * 0.4).max(4.0);
        while names(size) + values(size) + size * 3.6 > w && size > t.text * 0.6 {
            size *= 0.95;
        }
        key_w = (names(size) + values(size) + size * 6.0).max(w * 0.7).min(w);
        let top = -(r * 2.0 + size * 2.0 + keys) * 0.5;
        (cx, cy) = (0.0, top + r);
        (key_x, key_y) = (-key_w * 0.5, top + r * 2.0 + size * 2.0 + row * 0.5);
    }
    let wide = r * 0.27;
    let sweep = if p >= 1.0 { 1.0 } else { settle(p / 0.9) };
    let space = if n > 1 { (size * 0.13).max(2.0) / (r - wide * 0.5) } else { 0.0 };
    let mut a = 0.0f64;
    for (i, v) in list.iter().enumerate() {
        let (b0, b1) = ((a / total) as f32 * TAU * sweep, ((a + v) / total) as f32 * TAU * sweep);
        a += v;
        // A very small part stays a hair wide, or it would look like nothing.
        let gap = (space * 0.5 * sweep).min((b1 - b0) * 0.4);
        if b1 > b0 {
            let arc = raster::arc(cx, cy, r - wide * 0.5, b0 + gap - PI * 0.5, b1 - gap - PI * 0.5);
            raster::stroke_path(f, &raster::transform(&arc, &c.place()), Pen::sharp(wide * c.k), &Paint::flat(color(i)), 1.0);
        }
        let part = stagger(p, i, n);
        let (x, y, alpha) = (key_x, key_y + row * i as f32, smooth(part * 1.6));
        let strong = t.mark == Some(i);
        flat(c, f, &raster::rect(x, y - size * 0.36, size * 0.72, size * 0.72, size * 0.16), color(i), alpha);
        let weight = if strong { 600.0 } else { 500.0 };
        let name = t.cut(&t.names[i], size, weight, key_w - values(size) - size * 2.2);
        t.write(c, f, &name, size, weight, Align::Left, [x + size * 1.3, y], soft(ink, if strong { 1.0 } else { 0.8 }), alpha);
        t.write(c, f, &texts[i], size, 600.0, Align::Right, [x + key_w, y], soft(ink, if t.mark.is_some() && !strong { 0.8 } else { 1.0 }), alpha);
    }
    let inner = (r - wide) * 2.0;
    let (figure, name) = match t.mark {
        Some(m) => (texts[m].clone(), t.names[m].clone()),
        None if !t.total.is_empty() => (t.show(total, t.decimals), t.total.clone()),
        None => return,
    };
    let alpha = smooth((p - 0.3) / 0.4);
    let large = (inner * 0.72 / t.width(&figure, 100.0, 600.0).max(1.0) * 100.0).min(inner * 0.3);
    let small = (inner * 0.7 / t.width(&name, 100.0, 500.0).max(1.0) * 100.0).min(t.text);
    // A name that would only fit in tiny letters stands in the list alone.
    let below = small >= t.text * 0.62;
    t.write(c, f, &figure, large, 600.0, Align::Center, [cx, cy - if below { small * 0.6 } else { 0.0 }], ink, alpha);
    if below {
        t.write(c, f, &name, small, 500.0, Align::Center, [cx, cy + large * 0.62], soft(ink, 0.74), alpha);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_figures_are_short_and_small_ones_whole() {
        assert_eq!(figure(1_234_567.0, 0, true), "1.23M");
        assert_eq!(figure(2e9, 0, true), "2bn");
        assert_eq!(figure(999_999.0, 0, true), "999,999");
        assert_eq!(figure(-1_500_000.0, 0, true), "\u{2212}1.5M");
        assert_eq!(figure(1_234_567.0, 0, false), "1,234,567");
        assert_eq!(figure(10_000_000.0, 0, true), "10M");
    }

    #[test]
    fn figures_at_the_ends_of_lines_keep_apart_and_in_order() {
        assert_eq!(spread(&[10.0, 90.0], 20.0), [10.0, 90.0]);
        assert_eq!(spread(&[50.0, 46.0], 20.0), [58.0, 38.0]);
        let s = spread(&[50.0, 52.0, 51.0, 200.0], 20.0);
        assert!(s[0] < s[2] && s[2] < s[1] && s[1] < s[3] && s[2] - s[0] > 19.0 && s[1] - s[2] > 19.0, "{s:?}");
    }

    #[test]
    fn names_are_even_and_missing_time_is_seen() {
        assert_eq!(named_points(10, 2), [0, 3, 6, 9]);
        assert_eq!(named_points(12, 1), (0..12).collect::<Vec<_>>());
        assert_eq!(named_points(12, 2), [0, 2, 4, 7, 9, 11]);
        assert_eq!((named_points(1, 1), named_points(2, 5)), (vec![0], vec![0, 1]));
        assert_eq!(gaps(&[0.0, 91.0, 121.0, 152.0, 182.0]), [true, false, false, false]);
        assert_eq!(gaps(&[0.0, 31.0, 59.0, 90.0]), [false; 3]);
    }

    #[test]
    fn bars_stand_on_zero_and_lines_may_begin_higher() {
        let mut t = Table { rows: vec![vec![98.0], vec![102.0]], from: 97.0, ..Default::default() };
        let bars = Scale::of(&t, true);
        assert_eq!((bars.low, bars.at(0.0)), (0.0, 0.0));
        let line = Scale::of(&t, false);
        assert!(line.low > 90.0 && line.low <= 97.0, "{}", line.low);
        t.rows = vec![vec![-3.0], vec![5.0]];
        let both = Scale::of(&t, true);
        assert!(both.low <= -3.0 && both.high >= 5.0 && both.lines().contains(&0.0));
        // The figures of a fine scale keep their decimals.
        t.rows = vec![vec![0.02], vec![0.05]];
        assert_eq!(Scale::of(&t, true).decimals, 2);
    }
}
