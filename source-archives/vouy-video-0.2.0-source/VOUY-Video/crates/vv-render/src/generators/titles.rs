//! Titles, counters and captions.

use super::Canvas;
use crate::text::anim::{self, By, Motion, Pose, Timing};
use crate::text::draw::{self, Ink, Mark, Plate, Scene, Style};
use crate::text::layout::{self, Align, Layout, Spec};
use crate::text::raster::{self, Mat};
use crate::text::smooth;
use std::ops::Range;
use std::sync::Arc;
use unicode_script::{Script, UnicodeScript};
use vv_core::Word;
use vv_frame::Frame;

fn style(c: &Canvas) -> Style {
    Style {
        color: c.color("color"),
        gradient: (c.text("fill") == "gradient").then(|| (c.color("color2"), c.num("gradient_angle"))),
        stroke_color: c.color("stroke_color"),
        stroke: c.num("stroke"),
        stroke_only: c.cx.params.bool("stroke_only"),
        shadow_color: c.color("shadow_color"),
        shadow_blur: c.num("shadow_blur"),
        shadow_offset: c.point("shadow_offset"),
        box_color: c.color("box_color"),
        box_padding: c.num("box_padding"),
        box_radius: c.num("box_radius"),
    }
}

fn align(c: &Canvas) -> Align {
    match c.text("align").as_str() {
        "left" => Align::Left,
        "right" => Align::Right,
        _ => Align::Center,
    }
}

/// How far the block moves so that its aligned edge, and not its middle, is at the position.
fn held(c: &Canvas, l: &Layout, align: Align) -> f32 {
    if c.text("hold") != "edge" {
        return 0.0;
    }
    match align {
        Align::Left => -l.bounds[0],
        Align::Right => -l.bounds[2],
        Align::Center => 0.0,
    }
}

fn cased(text: &str, case: &str) -> String {
    match case {
        "upper" => text.to_uppercase(),
        "lower" => text.to_lowercase(),
        "title" => {
            let mut fresh = true;
            text.chars()
                .flat_map(|c| {
                    let up = fresh && c.is_alphabetic();
                    if c.is_whitespace() || c == '-' {
                        fresh = true;
                    } else if c.is_alphanumeric() {
                        fresh = false;
                    }
                    if up { c.to_uppercase().collect::<Vec<_>>() } else { vec![c] }
                })
                .collect()
        }
        _ => text.to_string(),
    }
}

fn spec(c: &Canvas, text: String) -> Spec {
    Spec {
        text: cased(&text, &c.text("case")).replace('\t', "    "),
        font: c.text("font"),
        weight: c.num("weight"),
        italic: c.cx.params.bool("italic"),
        size: c.num("size").max(0.5),
        tracking: c.num("tracking"),
        space: 0.0,
        line_height: c.num("line_height"),
        align: align(c),
        wrap: c.num("wrap"),
        balance: false,
        tabular: false,
        min_width: 0.0,
        words: vec![],
    }
}

fn timing(c: &Canvas, frame: f64, duration: f64) -> Timing {
    Timing {
        frame: frame as f32,
        fps: c.cx.fps as f32,
        duration: duration as f32,
        kind_in: c.text("anim_in"),
        kind_out: c.text("anim_out"),
        by: match c.text("anim_by").as_str() {
            "word" => By::Word,
            "line" => By::Line,
            "all" => By::All,
            _ => By::Char,
        },
        order: c.text("anim_order"),
        time_in: c.num("anim_in_time"),
        time_out: c.num("anim_out_time"),
        overlap: c.num("anim_overlap") / 100.0,
        amount: c.num("anim_amount"),
        seed: c.cx.seed,
    }
}

/// A number the way it is shown, with a true minus sign.
pub(super) fn number(v: f64, decimals: usize, grouping: bool) -> String {
    // Halves go up, as people expect. Formatting alone would turn 12.5 into 12.
    let step = 10f64.powi(decimals as i32);
    let text = format!("{:.*}", decimals, if v.abs() < 1e13 { (v.abs() * step).round() / step } else { v.abs() });
    let zero = text.chars().all(|c| matches!(c, '0' | '.'));
    let (whole, rest) = text.split_once('.').unwrap_or((&text, ""));
    let mut out = String::new();
    if v < 0.0 && !zero {
        out.push('\u{2212}');
    }
    for (i, d) in whole.chars().enumerate() {
        if grouping && i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(d);
    }
    if !rest.is_empty() {
        out.push('.');
        out.push_str(rest);
    }
    out
}

fn counter(c: &Canvas) -> Spec {
    let p = &c.cx.params;
    let (from, to) = (p.get("from").num(), p.get("to").num());
    let (decimals, grouping) = (c.num("decimals").round().max(0.0) as usize, p.bool("grouping"));
    let full = |v: f64| format!("{}{}{}", c.text("prefix"), number(v, decimals, grouping), c.text("suffix"));
    let mut s = spec(c, full(from + (to - from) * p.get("progress").num()));
    s.tabular = true;
    if s.align != Align::Center {
        // The edge stays in place while digits are added.
        let width = |t: String| {
            let l = layout::layout(&Spec { text: cased(&t, &c.text("case")), ..s.clone() });
            l.bounds[2] - l.bounds[0]
        };
        s.min_width = width(full(from)).max(width(full(to)));
    }
    s
}

pub fn draw(kind: &str, c: &Canvas) -> Frame {
    if kind == "caption" {
        return caption(c);
    }
    let s = if kind == "counter" { counter(c) } else { spec(c, c.text("text")) };
    let l = layout::layout(&s);
    if l.clusters.is_empty() {
        return c.blank();
    }
    let m = anim::motion(&l, &timing(c, c.cx.frame, c.cx.duration));
    draw::draw(&Scene {
        layout: &l,
        style: &style(c),
        motion: &m,
        align: s.align,
        marks: &[],
        plates: &[],
        center: [c.mid[0] + held(c, &l, s.align) * c.k, c.mid[1]],
        scale: c.k,
        size: (c.w, c.h),
        seed: c.cx.seed,
    })
}

pub fn bounds(kind: &str, c: &Canvas) -> Option<[f32; 4]> {
    let (l, shift) = match kind {
        "caption" => {
            let g = group(c)?;
            (g.layout, g.shift)
        }
        _ => {
            let s = if kind == "counter" { counter(c) } else { spec(c, c.text("text")) };
            let l = layout::layout(&s);
            let x = held(c, &l, s.align);
            (l, [x, 0.0])
        }
    };
    let mut b = l.bounds;
    if c.color("box_color")[3] > 0.0 {
        let p = draw::plate_box(&l, c.num("box_padding"));
        b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[2]), b[3].max(p[3])];
    }
    Some([b[0] + shift[0], b[1] + shift[1], b[2] + shift[0], b[3] + shift[1]])
}

/// The words of a caption that are on screen now.
struct Group {
    layout: Arc<Layout>,
    /// Middle of the block, in sequence pixels from the middle of the frame.
    shift: [f32; 2],
    words: Vec<Word>,
    start: f64,
    end: f64,
}

fn group(c: &Canvas) -> Option<Group> {
    let length = c.cx.duration / c.cx.fps.max(1.0);
    let mut words: Vec<Word> = c.cx.words.iter().filter(|w| !w.text.trim().is_empty()).cloned().collect();
    if words.is_empty() {
        words = vv_core::captions::fit_words(&c.text("text"), length);
    }
    let max = c.num("max_words").round() as usize;
    let (mut start, mut end) = (0.0, length);
    if max > 0 && words.len() > max {
        // Even groups look better than a last word on its own.
        let n = words.len().div_ceil(max);
        let cut = |i: usize| i * words.len() / n;
        let i = (0..n).rev().find(|i| words[cut(*i)].start <= c.cx.frame / c.cx.fps.max(1.0) + 1e-6).unwrap_or(0);
        let (a, b) = (cut(i), cut(i + 1));
        start = if i == 0 { 0.0 } else { words[a].start };
        end = words.get(b).map_or(length, |w| w.start);
        words = words[a..b].to_vec();
    }
    if words.is_empty() {
        return None;
    }
    let case = c.text("case");
    let mut text = String::new();
    let mut ranges: Vec<Range<usize>> = vec![];
    let wide = |c: Option<char>| {
        c.is_some_and(|c| {
            matches!(c.script(), Script::Han | Script::Hiragana | Script::Katakana) || matches!(c, '、' | '。' | '，' | '！' | '？' | '「' | '」')
        })
    };
    for w in &words {
        let t = cased(w.text.trim(), &case);
        if !text.is_empty() && !(wide(text.chars().last()) && wide(t.chars().next())) {
            text.push(' ');
        }
        ranges.push(text.len()..text.len() + t.len());
        text.push_str(&t);
    }
    let (fw, fh) = (c.w as f32 / c.k, c.h as f32 / c.k);
    let mut s = spec(c, String::new());
    s.text = text;
    s.words = ranges;
    s.balance = true;
    // Room for a box or a word that grows.
    s.space = match c.text("highlight").as_str() {
        "box" => 0.1,
        "pop" => 0.12 + c.num("stroke") / s.size * 1.2,
        _ => 0.0,
    };
    let pad = if c.color("box_color")[3] > 0.0 { c.num("box_padding") } else { 0.0 } + c.num("stroke");
    let safe = fw * 0.88 - pad * 2.0;
    s.wrap = if s.wrap > 0.0 { s.wrap.min(safe) } else { safe }.max(s.size);
    let mut l = layout::layout(&s);
    // One long word gets smaller instead of leaving the frame.
    let widest = l.lines.iter().map(|l| l.x1 - l.x0).fold(0.0, f32::max);
    if let Some(split) = split_word(&l, s.wrap, widest) {
        s.size *= split;
        l = layout::layout(&s);
    }
    // So does a text with too many lines.
    for _ in 0..12 {
        if l.bounds[3] - l.bounds[1] + pad * 2.0 <= fh * 0.92 {
            break;
        }
        s.size *= 0.85;
        l = layout::layout(&s);
    }
    let place = c.point("place");
    let edge = |v: f32, half: f32, full: f32| {
        let room = (full * 0.96 * 0.5 - half).max(0.0);
        v.clamp(-room, room)
    };
    let half = [(l.bounds[2] - l.bounds[0]) * 0.5 + pad, (l.bounds[3] - l.bounds[1]) * 0.5 + pad];
    let shift = [edge((place[0] - 0.5) * fw, half[0], fw), edge((place[1] - 0.5) * fh, half[1], fh)];
    Some(Group { layout: l, shift, words, start, end })
}

/// How much smaller the text must be for its longest word to stay on one line.
fn split_word(l: &Layout, wrap: f32, widest: f32) -> Option<f32> {
    let mut need = widest;
    for w in 0..l.words {
        let parts: Vec<_> = l.clusters.iter().filter(|c| c.word == w).collect();
        if parts.windows(2).any(|p| p[0].line != p[1].line) {
            need = need.max(parts.iter().map(|c| c.x1 - c.x0).sum::<f32>());
        }
    }
    (need > wrap * 1.001).then(|| (wrap / need * 0.99).max(0.2))
}

fn caption(c: &Canvas) -> Frame {
    let Some(g) = group(c) else { return c.blank() };
    let l = &g.layout;
    let fps = c.cx.fps.max(1.0);
    let now = c.cx.frame / fps;
    let mut t = timing(c, c.cx.frame - g.start * fps, (g.end - g.start) * fps);
    // Short groups still need time to be read.
    t.time_in = t.time_in.min(t.duration * 0.4);
    t.time_out = t.time_out.min(t.duration * 0.3);
    let m = anim::motion(l, &t);
    let highlight = c.text("highlight");
    let st = style(c);
    let (marks, plates) = marks(c, &g, &highlight, now, &m, &st);
    let center = [c.mid[0] + g.shift[0] * c.k, c.mid[1] + g.shift[1] * c.k];
    draw::draw(&Scene {
        layout: l,
        style: &st,
        motion: &m,
        align: align(c),
        marks: &marks,
        plates: &plates,
        center,
        scale: c.k,
        size: (c.w, c.h),
        seed: c.cx.seed,
    })
}

/// Eases toward 1 with a small overshoot, `t` in seconds.
fn kick(t: f32, time: f32) -> f32 {
    let x = (t / time).clamp(0.0, 1.0);
    1.0 - (-5.5 * x).exp() * (9.0 * x).cos() * (1.0 - x * x)
}

/// The box around each part of a word, one per line it is on: line, left, right.
fn spans(l: &Layout, word: usize) -> Vec<(usize, f32, f32)> {
    let mut out: Vec<(usize, f32, f32)> = vec![];
    for c in l.clusters.iter().filter(|c| c.word == word) {
        match out.iter_mut().find(|s| s.0 == c.line) {
            Some(s) => (s.1, s.2) = (s.1.min(c.x0), s.2.max(c.x1)),
            None => out.push((c.line, c.x0, c.x1)),
        }
    }
    out
}

fn marks(c: &Canvas, g: &Group, highlight: &str, now: f64, m: &Motion, st: &Style) -> (Vec<Mark>, Vec<Plate>) {
    let l = &g.layout;
    if highlight == "none" || g.words.is_empty() {
        return (vec![], vec![]);
    }
    let hot = c.color("highlight_color");
    // The spoken word stays lit through short gaps.
    let active = g.words.iter().rposition(|w| w.start <= now + 1e-6);
    let lit = active.filter(|i| now < g.words[*i].end + 0.7 || g.words.get(i + 1).is_some_and(|n| n.start - g.words[*i].end < 0.7));
    let since = |i: usize| (now - g.words[i].start) as f32;
    let mix = |a: [f32; 4], b: [f32; 4], t: f32| {
        let p = draw::from_lab(draw::mix_lab(draw::to_lab(a), draw::to_lab(b), t));
        let s = vv_frame::straight(p);
        [s[0], s[1], s[2], p[3]]
    };
    let mut plates = vec![];
    let mut marks: Vec<Mark> = (0..g.words.len()).map(|_| Mark { color: None, pose: Pose::REST }).collect();
    // Words fade back to the plain colour after they are spoken.
    let glow = |i: usize| -> f32 {
        if lit == Some(i) {
            smooth(since(i) / 0.07 + 0.35)
        } else if active.is_some_and(|a| i + 1 == a) {
            1.0 - smooth(since(i + 1) / 0.12 + 0.35)
        } else {
            0.0
        }
    };
    match highlight {
        "word" => {
            for (i, k) in marks.iter_mut().enumerate() {
                let t = glow(i);
                if t > 0.0 {
                    k.color = Some(Ink::Flat(mix(st.color, hot, t)));
                }
            }
        }
        "pop" => {
            for (i, k) in marks.iter_mut().enumerate() {
                let t = glow(i);
                if t <= 0.0 {
                    continue;
                }
                k.color = Some(Ink::Flat(mix(st.color, hot, t)));
                let grow = if lit == Some(i) { kick(since(i), 0.42) } else { t };
                if let Some((line, x0, x1)) = spans(l, i).first() {
                    let (x, y) = ((x0 + x1) * 0.5, l.lines[*line].base - l.cap * 0.45);
                    // Long words grow less, so they never cover the next one.
                    let z = 1.0 + (0.15 * l.size / (x1 - x0)).clamp(0.045, 0.14) * grow;
                    k.pose.m = Mat::turn(-0.028 * grow).after(Mat::scale(z, z)).about(x, y);
                }
            }
        }
        "karaoke" => {
            for (i, k) in marks.iter_mut().enumerate() {
                let w = &g.words[i];
                k.color = Some(if now >= w.end {
                    Ink::Flat(hot)
                } else if now < w.start {
                    Ink::Flat(st.color)
                } else {
                    let t = ((now - w.start) / (w.end - w.start).max(1e-3)) as f32;
                    let rtl = l.clusters.iter().find(|c| c.word == i).is_some_and(|c| c.rtl);
                    let list = spans(l, i);
                    let (x0, x1) = (list.iter().map(|s| s.1).fold(f32::MAX, f32::min), list.iter().map(|s| s.2).fold(f32::MIN, f32::max));
                    let soft = l.size * 0.12;
                    let (from, to) = (x0 - soft * 0.5, x1 + soft * 0.5);
                    if rtl {
                        Ink::Split { x: to + (from - to) * t, soft, left: st.color, right: hot }
                    } else {
                        Ink::Split { x: from + (to - from) * t, soft, left: hot, right: st.color }
                    }
                });
            }
        }
        "box" => {
            if let Some(i) = lit {
                let pad = [0.15 * l.size, 0.17 * l.size];
                let list = spans(l, i);
                // The box glides from the word before when it is on the same line.
                let prev = i.checked_sub(1).map(|p| spans(l, p)).and_then(|s| s.last().copied()).filter(|p| list.first().is_some_and(|n| n.0 == p.0));
                for (n, (line, x0, x1)) in list.iter().enumerate() {
                    let t = since(i) / 0.16;
                    let e = 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3);
                    let (mut a, mut b, mut z) = (*x0, *x1, 1.0);
                    match prev.filter(|_| n == 0) {
                        Some((_, p0, p1)) if since(i) < 0.16 => {
                            // The leading edge arrives first, so the box stretches as it moves.
                            let ahead = 1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(5);
                            let forward = *x0 > p0;
                            (a, b) = if forward { (p0 + (x0 - p0) * e, p1 + (x1 - p1) * ahead) } else { (p0 + (x0 - p0) * ahead, p1 + (x1 - p1) * e) };
                        }
                        Some(_) => {}
                        None => z = 0.75 + 0.25 * kick(since(i), 0.3),
                    }
                    let base = l.lines[*line].base;
                    let (y0, y1) = (base - l.cap - pad[1], base + pad[1]);
                    let path = raster::rect(a - pad[0], y0, b - a + pad[0] * 2.0, y1 - y0, 0.18 * l.size);
                    let at = Mat::scale(z, z).about((a + b) * 0.5, (y0 + y1) * 0.5);
                    plates.push(Plate { path: raster::transform(&path, &at), color: hot });
                }
                // Dark letters on a bright box, light letters on a dark one.
                let shine = vv_frame::luma([hot[0], hot[1], hot[2]]);
                let near = (vv_frame::luma([st.color[0], st.color[1], st.color[2]]) - shine).abs() < 0.42;
                if near {
                    let ink = if shine > 0.45 { [0.05, 0.05, 0.06, st.color[3]] } else { [1.0, 1.0, 1.0, st.color[3]] };
                    marks[i].color = Some(Ink::Flat(mix(st.color, ink, smooth(since(i) / 0.08 + 0.4))));
                }
            }
        }
        "underline" => {
            for i in 0..g.words.len() {
                let (grow, fade) = if lit == Some(i) {
                    (1.0 - (1.0 - (since(i) / 0.2).clamp(0.0, 1.0)).powi(4), 1.0)
                } else if active.is_some_and(|a| i + 1 == a) {
                    (1.0, 1.0 - smooth(since(i + 1) / 0.14))
                } else {
                    continue;
                };
                for (line, x0, x1) in spans(l, i) {
                    let rtl = l.clusters.iter().find(|c| c.word == i).is_some_and(|c| c.rtl);
                    let w = (x1 - x0) * grow;
                    let x = if rtl { x1 - w } else { x0 };
                    let h = 0.09 * l.size;
                    let y = l.lines[line].base + 0.14 * l.size;
                    plates.push(Plate { path: raster::rect(x, y, w, h, h * 0.5), color: [hot[0], hot[1], hot[2], hot[3] * fade] });
                }
            }
        }
        _ => {}
    }
    // Boxes and lines come and go with the text.
    let seen = m.poses.iter().map(|p| p.alpha).fold(0.0, f32::max);
    plates.iter_mut().for_each(|p| p.color[3] *= seen);
    (marks, plates)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(number(1234567.891, 2, true), "1,234,567.89");
        assert_eq!(number(-0.4, 0, true), "0");
        assert_eq!(number(-12.5, 1, false), "\u{2212}12.5");
        assert_eq!(number(999.6, 0, true), "1,000");
    }

    #[test]
    fn cases() {
        assert_eq!(cased("hello big-world, don't", "title"), "Hello Big-World, Don't");
        assert_eq!(cased("straße", "upper"), "STRASSE");
    }
}
