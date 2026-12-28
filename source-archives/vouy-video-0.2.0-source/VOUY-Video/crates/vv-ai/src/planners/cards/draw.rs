//! The drawings. Every kind of card has at least two, so that no two alike stand next to each other.

use super::super::text::{is_stop, norm};
use super::board::{Board, GLIDE, OVER, Rect, SMOOTH, Style};
use super::measure::{Side, fit, size_as_drawn, width};
use super::theme::Tone;
use vv_core::edit::{NewClip, TitleLayer};
use vv_core::papers::*;
use vv_core::{Content, Ease, Project, Value};

/// What a drawing knows about the film around its card.
pub(crate) struct Around<'a> {
    pub project: &'a Project,
    /// Steps in this scene.
    pub steps: u32,
    /// Counts cards, so that shapes take turns.
    pub turn: usize,
    /// No voice leads, so all words are there from the start.
    pub quiet: bool,
}

/// The drawings a card can have, the most fitting first.
pub(crate) fn designs(s: &ShotCard, opener: bool) -> Vec<&'static str> {
    let n = s.text.split_whitespace().count();
    match s.body.as_ref().unwrap_or(&Body::Statement) {
        _ if opener => vec!["opener sun", "opener stack"],
        Body::Statement => {
            let mut v = vec!["statement lines", "statement words"];
            if key(&words(&s.text)).is_some() {
                v.push("statement marker");
            }
            if n <= 12 {
                v.push("statement beside");
            }
            if (2..=7).contains(&n) {
                v.push("statement poster");
            }
            v
        }
        Body::List { items } if items.len() > 4 => vec!["list rows", "list steps"],
        Body::List { .. } => vec!["list rows", "list tiles"],
        Body::Step { .. } => vec!["step numeral", "step ring"],
        Body::Number { value, .. } if value.trim().ends_with('%') => vec!["number ring", "number count"],
        Body::Number { .. } => vec!["number count", "number side"],
        Body::Quote { .. } => vec!["quote mark", "quote side"],
        Body::Compare { .. } => vec!["compare split", "compare columns"],
        Body::Chart { .. } => vec!["chart wide", "chart side"],
        Body::Picture { media: Some(_), .. } => vec!["picture full", "picture framed"],
        Body::Picture { .. } => vec!["picture missing", "picture missing side"],
        Body::Map { .. } => vec!["map route", "map stops"],
        Body::End { .. } => vec!["end centre", "end corner"],
    }
}

/// True for a card that carries a picture, a number or a shape.
pub(crate) fn graphic(design: &str) -> bool {
    !matches!(design, "statement lines" | "statement words" | "statement marker" | "statement poster")
}

fn words(t: &str) -> Vec<String> {
    t.split_whitespace().map(String::from).collect()
}

/// The word that carries a sentence: a number, or the longest word towards its end.
fn key(w: &[String]) -> Option<std::ops::Range<usize>> {
    if w.len() < 3 {
        return None;
    }
    let score = |i: usize| {
        let n = norm(&w[i]);
        if n.chars().any(|c| c.is_ascii_digit()) {
            return 30.0;
        }
        if is_stop(&n) || n.chars().count() < 4 { 0.0 } else { n.chars().count().min(11) as f64 + 4.0 * i as f64 / w.len() as f64 }
    };
    let i = (0..w.len()).max_by(|a, b| score(*a).total_cmp(&score(*b)))?;
    (score(i) > 0.0).then_some(i..i + 1)
}

pub(crate) fn draw(b: &mut Board, s: &ShotCard, design: &str, cx: &Around) {
    let body = s.body.clone().unwrap_or(Body::Statement);
    match (design, body) {
        ("opener sun", _) => opener_sun(b, &s.text),
        ("opener stack", _) => opener_stack(b, &s.text),
        ("statement words", _) => statement_words(b, &s.text, cx),
        ("statement marker", _) => statement_marker(b, &s.text),
        ("statement beside", _) => statement_beside(b, &s.text, cx),
        ("statement poster", _) => statement_poster(b, &s.text),
        ("list tiles", Body::List { items }) => list_tiles(b, &s.text, &items),
        ("list steps", Body::List { items }) => list_rows(b, &s.text, &items, false),
        (_, Body::List { items }) => list_rows(b, &s.text, &items, true),
        ("step ring", Body::Step { n }) => step(b, &s.text, n, cx, true),
        (_, Body::Step { n }) => step(b, &s.text, n, cx, false),
        ("number ring", Body::Number { value, .. }) => number_ring(b, &s.text, &value),
        ("number side", Body::Number { value, label }) => number_side(b, &s.text, &value, &label),
        (_, Body::Number { value, label }) => number_count(b, &s.text, &value, &label),
        (d, Body::Quote { who }) => quote(b, &s.text, &who, d == "quote side"),
        ("compare columns", Body::Compare { left, right }) => compare_columns(b, &left, &right),
        (_, Body::Compare { left, right }) => compare_split(b, &left, &right),
        (d, Body::Chart { chart }) => draw_chart(b, &s.text, &chart, d == "chart side"),
        (d, Body::Picture { media, crop }) => match media.filter(|m| cx.project.media(*m).is_some_and(|m| m.info.width > 0)) {
            Some(m) => picture(b, &s.text, m, crop, cx, d == "picture full"),
            None => picture_missing(b, s, d == "picture missing side"),
        },
        (d, Body::Map { places }) => map(b, &s.text, &places, d == "map stops"),
        ("end corner", Body::End { call, handle }) => end(b, &s.text, &call, &handle, true),
        (_, Body::End { call, handle }) => end(b, &s.text, &call, &handle, false),
        _ => statement_lines(b, &s.text),
    }
}

/// Sets a text in a box and says where its ink is.
#[allow(clippy::too_many_arguments)]
fn say(b: &mut Board, text: &str, show: bool, r: Rect, most: f64, lines: usize, side: Side, v: f64, color: &str) -> Rect {
    let w = words(text);
    if w.is_empty() {
        return Rect::new(r.x0, r.y0, r.x0, r.y0);
    }
    let when = b.when(&w);
    say_at(b, text, show, r, b.most(most), lines, side, v, color, when)
}

#[allow(clippy::too_many_arguments)]
fn say_at(b: &mut Board, text: &str, show: bool, r: Rect, most: f64, lines: usize, side: Side, v: f64, color: &str, when: Vec<f64>) -> Rect {
    let face = if show { b.theme.show.clone() } else { b.theme.text.clone() };
    let t = fit(text, &face, [r.w(), r.h()], most * b.u, lines, side);
    let at = b.place(&t, &r, side, v);
    b.set(&t, at, &Style { color, loud: color, key: None, each: false, when });
    Rect::new(at[0] + t.ink.x0, at[1] + t.ink.y0, at[0] + t.ink.x1, at[1] + t.ink.y1)
}

/// A disc that opens like an eye.
fn disc(b: &mut Board, at: [f64; 2], d: f64, color: &str, from: f64, time: f64, name: &str) -> usize {
    let i = b.shape("ellipse", [("color", color.into()), ("size", Value::from([d, d]))], at, from, name);
    let size = b.keys([(0.0, Value::from([1.0, 1.0]), GLIDE), (time, Value::from([d, d]), Ease::Linear)]);
    b.param(i, "size", size);
    i
}

fn opener_sun(b: &mut Board, text: &str) {
    let (s, tone, len) = (b.safe, b.tone.clone(), b.seconds());
    let (w, h) = (b.w, b.h);
    // Rises beside the title for as long as the card stands. Words never lie on it.
    let d = if b.tall() { w * 0.84 } else { h * 0.8 };
    let at = if b.tall() { [w * 0.14, -h * 0.26] } else { [w * 0.33, -h * 0.1] };
    let i = disc(b, at, d, &tone.accent, 0.0, 1.1, "Sun");
    let rise = b.keys([(0.0, Value::from([at[0], at[1] + h * 0.16]), GLIDE), (1.3, Value::from([at[0], at[1] + h * 0.03]), Ease::Linear), (len + 1.0, Value::from(at), Ease::Linear)]);
    b.move_with(i, "position", rise);
    let r = if b.tall() { Rect::new(s.x0, h * 0.03, s.x1, s.y1) } else { Rect::new(s.x0, s.y0, w * 0.09, s.y1) };
    let from = b.open + 0.3;
    let n = words(text).len();
    let lines = 5;
    let ink = tone.ink.clone();
    say_at(b, text, true, r, if b.tall() { 190.0 } else { 220.0 }, lines, Side::Left, 1.0, &ink, vec![from; n]);
}

fn opener_stack(b: &mut Board, text: &str) {
    let (s, tone) = (b.safe, b.tone.clone());
    let bar = 26.0 * b.u;
    let n = words(text).len();
    let r = Rect::new(s.x0, s.y0 + bar * 6.0, s.x1, s.y1);
    // Three bars open the film, and the longest goes on to the edge of the title.
    for (k, part) in [1.0, 0.62, 0.3].into_iter().enumerate() {
        let y = s.y0 + k as f64 * bar * 1.7;
        let color = if k == 1 { &tone.ink } else { &tone.accent };
        b.rule(Rect::new(s.x0, y, s.x0 + s.w() * part, y + bar), color, 0.1 * k as f64, 1.4 + 0.5 * k as f64, "Bar");
    }
    let from = b.open + 0.35;
    say_at(b, text, true, r, if b.tall() { 210.0 } else { 260.0 }, if b.tall() { 6 } else { 3 }, Side::Left, 1.0, &tone.ink, vec![from; n]);
}

fn statement_lines(b: &mut Board, text: &str) {
    let (s, tone) = (b.safe, b.tone.clone());
    let w = words(text);
    let when = b.when(&w);
    let r = if b.tall() { Rect::new(s.x0, s.y0 + s.h() * 0.2, s.x1, s.y1) } else { Rect::new(s.x0, s.y0 + s.h() * 0.24, s.x0 + s.w() * 0.94, s.y1) };
    let t = fit(text, &b.theme.show.clone(), [r.w(), r.h()], b.most(168.0) * b.u, if b.tall() { 7 } else { 4 }, Side::Left);
    let at = b.place(&t, &r, Side::Left, 1.0);
    let k = key(&w);
    b.set(&t, at, &Style { color: &tone.ink, loud: &tone.loud, key: k, each: false, when });
    // Goes across while the sentence is said.
    let (open, time) = (b.open, b.latest().max(b.open + 0.6));
    b.rule(Rect::new(s.x0, s.y0, s.x1, s.y0 + 10.0 * b.u), &tone.accent, open, time - open + 0.4, "Line");
}

fn statement_words(b: &mut Board, text: &str, cx: &Around) {
    let (s, tone) = (b.safe, b.tone.clone());
    let w = words(text);
    let mut when = b.when(&w);
    if cx.quiet {
        when = (0..w.len()).map(|i| b.open + 0.07 * i as f64).collect();
    }
    let t = fit(text, &b.theme.show.clone(), [s.w(), s.h()], b.most(190.0) * b.u, if b.tall() { 7 } else { 4 }, Side::Center);
    let at = b.place(&t, &s, Side::Center, 0.5);
    let k = key(&w);
    b.set(&t, at, &Style { color: &tone.ink, loud: &tone.loud, key: k, each: true, when });
}

fn statement_marker(b: &mut Board, text: &str) {
    let (s, tone) = (b.safe, b.tone.clone());
    let w = words(text);
    let when = b.when(&w);
    let k = key(&w);
    let pad = 22.0 * b.u;
    let r = Rect::new(s.x0 + pad, s.y0 + s.h() * if b.tall() { 0.04 } else { 0.12 }, s.x1 - pad, s.y1 - s.h() * 0.12);
    let mut face = b.theme.show.clone();
    face.lead = face.lead.max(1.2);
    let t = fit(text, &face, [r.w(), r.h()], b.most(150.0) * b.u, if b.tall() { 7 } else { 4 }, Side::Left);
    let at = b.place(&t, &r, Side::Left, 0.5);
    if let Some(m) = k.as_ref().and_then(|k| t.words.get(k.start)) {
        // The marker is drawn just before the word is said.
        let wide = width(&m.text, &face, t.size);
        let (x, y) = (at[0] + m.x, at[1] + m.y);
        let up = t.cap * 0.5 + 0.17 * t.size;
        b.rule(Rect::new(x - pad * 0.7, y - up, x + wide + pad * 0.7, y + up + 0.06 * t.size), &tone.accent, (when[k.as_ref().unwrap().start] - 0.05).max(b.open), 0.5, "Marker");
    }
    b.set(&t, at, &Style { color: &tone.ink, loud: &tone.on, key: k, each: false, when });
}

fn statement_beside(b: &mut Board, text: &str, cx: &Around) {
    let (s, tone) = (b.safe, b.tone.clone());
    let gap = 90.0 * b.u;
    let (shape, r) = if b.tall() {
        s.rows(0.5, gap)
    } else {
        let (a, z) = s.columns(0.58, gap);
        (z, a)
    };
    // In a tall frame the shape holds the upper half and the words stand on the lower edge.
    let v = if b.tall() { 1.0 } else { 0.5 };
    let d = shape.w().min(shape.h());
    let c = if b.tall() { [shape.x0 + d / 2.0, shape.y0 + d / 2.0] } else { shape.mid() };
    let (open, long) = (b.open, (b.seconds() - b.open).max(1.0));
    match cx.turn % 3 {
        // One disc passes in front of another.
        0 => {
            disc(b, c, d * 0.86, &tone.accent, open, 0.9, "Disc");
            let i = disc(b, c, d * 0.5, &tone.ink, open + 0.15, 0.8, "Moon");
            let path = b.keys([(0.0, Value::from([c[0] - d * 0.25, c[1] + d * 0.2]), Ease::Linear), (long, Value::from([c[0] + d * 0.2, c[1] - d * 0.18]), Ease::Linear)]);
            b.move_with(i, "position", path);
        }
        // A field of dots that fills up, one of them loud.
        1 => {
            let slot = d * 0.92 / 4.0;
            for k in 0..16usize {
                let at = [c[0] + slot * (k as f64 % 4.0 - 1.5), c[1] + slot * ((k / 4) as f64 - 1.5)];
                let loud = k == 6;
                let size = slot * if loud { 0.86 } else { 0.5 };
                let from = open + if loud { (long * 0.4).min(1.4) } else { 0.045 * (k % 4 + k / 4) as f64 };
                disc(b, at, size, if loud { &tone.accent } else { &tone.ink }, from, 0.6, "Dot");
            }
        }
        // Rings that close one after the other.
        _ => {
            for k in 0..3 {
                let dia = d * (0.94 - 0.3 * k as f64);
                let color = if k == 1 { &tone.ink } else { &tone.accent };
                let i = b.shape("progress", [("style", "ring".into()), ("color", color.as_str().into()), ("track", "#00000000".into()), ("size", Value::from([dia, dia]))], c, open + 0.12 * k as f64, "Ring");
                let p = b.keys([(0.0, 0.02.into(), GLIDE), (1.2, (0.62 + 0.1 * k as f64).into(), Ease::Linear), (long, (0.8 + 0.1 * k as f64).into(), Ease::Linear)]);
                b.param(i, "progress", p);
                let turn = b.keys([(0.0, (-60.0 * k as f64).into(), Ease::Linear), (long, (30.0 - 90.0 * k as f64).into(), Ease::Linear)]);
                b.move_with(i, "rotation", turn);
            }
        }
    }
    say(b, text, true, r, 132.0, if b.tall() { 6 } else { 5 }, Side::Left, v, &tone.ink);
}

fn statement_poster(b: &mut Board, text: &str) {
    let (s, tone) = (b.safe, b.tone.clone());
    let w = words(text);
    let when = b.when(&w);
    let face = b.theme.show.clone();
    let strong = w.iter().filter(|x| !is_stop(&norm(x))).count().max(1);
    let want = if b.tall() { w.len().min(5).min(strong) } else { w.len().div_ceil(2).clamp(2, 3) }.min(w.len());
    // Every way to break the words into lines, and the one with the most even lines wins.
    let em: Vec<f64> = w.iter().map(|x| width(x, &face, 1.0)).collect();
    let mut best: (f64, Vec<usize>) = (f64::MAX, vec![]);
    for mask in 0u32..1 << (w.len() - 1) {
        if mask.count_ones() as usize + 1 != want {
            continue;
        }
        let cuts: Vec<usize> = std::iter::once(0).chain((1..w.len()).filter(|i| mask >> (i - 1) & 1 == 1)).chain([w.len()]).collect();
        let long: Vec<f64> = cuts.windows(2).map(|c| em[c[0]..c[1]].iter().sum::<f64>() + 0.25 * (c[1] - c[0] - 1) as f64).collect();
        let (hi, lo) = (long.iter().copied().fold(0.0, f64::max), long.iter().copied().fold(f64::MAX, f64::min));
        // A line of small words only, or one that ends on them, would be loud about nothing.
        let small: f64 = cuts.windows(2).map(|c| if w[c[0]..c[1]].iter().all(|x| is_stop(&norm(x))) { 3.0 } else if c[1] < w.len() && is_stop(&norm(&w[c[1] - 1])) { 0.3 } else { 0.0 }).sum();
        let cost = hi / lo.max(0.1) + small;
        if cost < best.0 {
            best = (cost, cuts);
        }
    }
    // A line whose letters reach below it keeps the next one away.
    let under = |t: &str| if t.contains(['g', 'j', 'p', 'q', 'y']) { 0.42 } else { 0.256 };
    let blocks: Vec<_> = best.1.windows(2).map(|c| (c[0], c[1], fit(&w[c[0]..c[1]].join(" "), &face, [s.w(), s.h() * 0.52], 620.0 * b.u, 1, Side::Left))).collect();
    let high: f64 = blocks.iter().map(|x| x.2.cap * (1.0 + under(&x.2.text))).sum();
    let k = (s.h() / high).min(1.0);
    let k = if k < 1.0 { k * 0.98 } else { 1.0 };
    let key = key(&w).map_or(0, |k| k.start);
    let mut y = s.mid()[1] - high * k / 2.0;
    for (n, (a, z, t)) in blocks.into_iter().enumerate() {
        let t = if k < 1.0 { fit(&t.text, &face, [s.w(), s.h()], t.size * k, 1, Side::Left) } else { t };
        let cap = t.cap;
        let at = [s.x0 - t.ink.x0, y + cap / 2.0];
        let color = if (a..z).contains(&key) { &tone.loud } else { &tone.ink };
        let when = if when[0] == when[w.len() - 1] { vec![when[a] + 0.1 * n as f64; z - a] } else { when[a..z].to_vec() };
        b.set(&t, at, &Style { color, loud: color, key: None, each: false, when });
        y += cap * (1.0 + under(&t.text));
    }
}

/// When the first word of a text is said.
fn moment(b: &mut Board, text: &str) -> f64 {
    b.when(&words(text)).first().copied().unwrap_or(b.open)
}

/// When every item of a list comes: when it is said, or one after the other.
fn item_times(b: &mut Board, items: &[String]) -> Vec<f64> {
    let mut at: Vec<f64> = items.iter().map(|i| moment(b, i)).collect();
    if at.windows(2).all(|p| (p[0] - p[1]).abs() < 1e-6) {
        let step = ((b.latest() - b.open) / items.len() as f64).clamp(0.12, 0.45);
        at = (0..items.len()).map(|i| b.open + 0.25 + step * i as f64).collect();
    }
    at
}

/// A heading above the rest of a card. Gives back what is left.
fn heading(b: &mut Board, text: &str, r: Rect, most: f64) -> Rect {
    if text.trim().is_empty() {
        return r;
    }
    let ink = b.tone.ink.clone();
    let top = Rect { y1: r.y0 + r.h() * if b.tall() { 0.3 } else { 0.27 }, ..r };
    let t = say(b, text, true, top, most, if b.tall() { 3 } else { 2 }, Side::Left, 0.0, &ink);
    Rect { y0: t.y1 + 64.0 * b.u, ..r }
}

fn list_rows(b: &mut Board, title: &str, items: &[String], rules: bool) {
    let tone = b.tone.clone();
    let r = heading(b, title, b.safe, 104.0);
    if items.is_empty() {
        return;
    }
    let at = item_times(b, items);
    let n = items.len().max(1);
    let row = (r.h() / n as f64).min(if b.tall() { 420.0 } else { 230.0 } * b.u);
    let mark = 34.0 * b.u;
    let left = r.x0 + mark * 2.2;
    let face = b.theme.show.clone();
    let room = [r.x1 - left, row * 0.62];
    let lines = if b.tall() { 3 } else { 1 };
    // One size for all rows.
    let size = items.iter().map(|i| fit(i, &face, room, b.most(92.0) * b.u, lines, Side::Left).size).fold(f64::MAX, f64::min);
    let top = r.y0 + if title.trim().is_empty() { (r.h() - row * n as f64) / 2.0 } else { 0.0 };
    for (i, item) in items.iter().enumerate() {
        let y = top + row * i as f64;
        if rules {
            let line = format!("{}55", &tone.ink[..7.min(tone.ink.len())]);
            b.rule(Rect::new(r.x0, y, r.x1, y + 3.0 * b.u), &line, (at[i] - 0.1).max(b.open), 0.7, "Line");
        } else {
            let t = fit(&format!("{}", i + 1), &face, [mark * 1.6, row], size, 1, Side::Left);
            let cell = Rect::new(r.x0, y, r.x0 + mark * 1.6, y + row);
            let p = b.place(&t, &cell, Side::Left, 0.5);
            b.set(&t, p, &Style { color: &tone.loud, loud: &tone.loud, key: None, each: false, when: vec![at[i]] });
        }
        let t = fit(item, &face, room, size, lines, Side::Left);
        let cell = Rect::new(left, y, r.x1, y + row);
        let p = b.place(&t, &cell, Side::Left, 0.5);
        let when = vec![at[i]; words(item).len()];
        b.set(&t, p, &Style { color: &tone.ink, loud: &tone.ink, key: None, each: false, when });
    }
    if rules {
        // One mark goes down the list with the voice.
        let y = |i: usize| top + row * (i as f64 + 0.5);
        let i = b.shape("rectangle", [("color", tone.accent.as_str().into()), ("size", Value::from([mark, mark]))], [r.x0 + mark / 2.0, y(0)], at[0], "Mark");
        let mut p = b.keys([(0.0, Value::from([r.x0 + mark / 2.0, y(0)]), Ease::Hold)]);
        for k in 1..items.len() {
            let t = ((at[k] - at[0]) * b.fps).round() as i64;
            let go = (0.32 * b.fps).round() as i64;
            let last = p.keys.last().map_or(0, |k| k.t);
            p.set_key((t - go).max(last + 1), Value::from([r.x0 + mark / 2.0, y(k - 1)]), Some(SMOOTH));
            p.set_key(t.max(last + 2), Value::from([r.x0 + mark / 2.0, y(k)]), Some(Ease::Hold));
        }
        b.move_with(i, "position", p);
    }
}

fn list_tiles(b: &mut Board, title: &str, items: &[String]) {
    let tone = b.tone.clone();
    let r = heading(b, title, b.safe, 104.0);
    if items.is_empty() {
        return;
    }
    let at = item_times(b, items);
    let n = items.len().max(1);
    let gap = 28.0 * b.u;
    let (cols, rows) = if b.tall() { (1, n) } else if n == 4 { (2, 2) } else { (n, 1) };
    let (w, h) = ((r.w() - gap * (cols as f64 - 1.0)) / cols as f64, (r.h() - gap * (rows as f64 - 1.0)) / rows as f64);
    let pad = 40.0 * b.u;
    let face = b.theme.show.clone();
    let small = b.theme.text.clone();
    let count = 58.0 * b.u;
    let flat = h < 330.0 * b.u;
    let room = if flat { [w - pad * 3.0 - count * 1.4, h - pad * 1.2] } else { [w - pad * 2.0, h - pad * 2.4 - count] };
    let size = items.iter().map(|i| fit(i, &face, room, b.most(96.0) * b.u, 3, Side::Left).size).fold(f64::MAX, f64::min);
    for (i, item) in items.iter().enumerate() {
        let (cx, cy) = (i % cols, i / cols);
        let cell = Rect::new(r.x0 + (w + gap) * cx as f64, r.y0 + (h + gap) * cy as f64, r.x0 + (w + gap) * cx as f64 + w, r.y0 + (h + gap) * cy as f64 + h);
        let t0 = at[i];
        let [mx, my] = cell.mid();
        let k = b.shape("rectangle", [("color", tone.ink.as_str().into()), ("size", Value::from([w, h])), ("radius", (18.0 * b.u).into())], [mx, my], t0, "Tile");
        // Each tile stands up from its lower edge.
        let size_in = b.keys([(0.0, Value::from([w, 2.0]), GLIDE), (0.7, Value::from([w, h]), Ease::Linear)]);
        let pos = b.keys([(0.0, Value::from([mx, cell.y1]), GLIDE), (0.7, Value::from([mx, my]), Ease::Linear)]);
        b.param(k, "size", size_in);
        b.move_with(k, "position", pos);
        let num = fit(&(i + 1).to_string(), &small, [count * 2.0, count * 1.4], count, 1, Side::Left);
        let nr = if flat { Rect::new(cell.x0 + pad, cell.y0, cell.x1, cell.y1) } else { Rect::new(cell.x0 + pad, cell.y0 + pad, cell.x1, cell.y1) };
        let p = b.place(&num, &nr, Side::Left, if flat { 0.5 } else { 0.0 });
        b.set(&num, p, &Style { color: &tone.ground, loud: &tone.ground, key: None, each: false, when: vec![t0 + 0.2] });
        let t = fit(item, &face, room, size, 3, Side::Left);
        let tr = if flat { Rect::new(cell.x0 + pad * 2.0 + count * 1.4, cell.y0, cell.x1 - pad, cell.y1) } else { Rect::new(cell.x0 + pad, cell.y0, cell.x1 - pad, cell.y1 - pad) };
        let p = b.place(&t, &tr, Side::Left, if flat { 0.5 } else { 1.0 });
        let when = vec![t0 + 0.15; words(item).len()];
        b.set(&t, p, &Style { color: &tone.ground, loud: &tone.ground, key: None, each: false, when });
    }
}

fn step(b: &mut Board, text: &str, n: u32, cx: &Around, ring: bool) {
    let (s, tone, open) = (b.safe, b.tone.clone(), b.open);
    let gap = 80.0 * b.u;
    let (a, r) = if b.tall() { s.rows(0.5, gap) } else { s.columns(0.36, gap) };
    let d = a.w().min(a.h());
    let face = b.theme.show.clone();
    let c = [a.x0 + d / 2.0, if b.tall() { a.y0 + d / 2.0 } else { a.mid()[1] }];
    if ring {
        let of = cx.steps.max(n).max(1) as f64;
        let track = format!("{}30", &tone.ink[..7.min(tone.ink.len())]);
        let i = b.shape("progress", [("style", "ring".into()), ("color", tone.accent.as_str().into()), ("track", track.as_str().into()), ("size", Value::from([d, d]))], c, open, "Ring");
        // Starts where the step before left it.
        let p = b.keys([(0.0, ((n as f64 - 1.0) / of).into(), SMOOTH), (0.9, (n as f64 / of).into(), Ease::Linear)]);
        b.param(i, "progress", p);
    }
    let room = if ring { [d * 0.5, d * 0.46] } else { [a.w(), a.h()] };
    let mut t = fit(&n.to_string(), &face, room, if ring { 340.0 } else { 900.0 } * b.u, 1, Side::Left);
    let numeral = |size: f64| {
        let mut m = vv_core::ParamMap::new();
        for (k, v) in [("font", Value::from(face.family.as_str())), ("weight", face.weight.into()), ("size", size.into()), ("from", (n as f64).into()), ("to", (n as f64).into())] {
            m.insert(k.into(), v.into());
        }
        m
    };
    let wide = size_as_drawn("counter", &numeral(t.size))[0];
    if wide > room[0] {
        t = fit(&n.to_string(), &face, room, t.size * room[0] / wide, 1, Side::Left);
    }
    // Digits have no letters below the line, so they stand in the middle of their capitals.
    let at = if ring { [c[0], c[1]] } else { [a.x0 - t.ink.x0, if b.tall() { a.y0 + t.cap / 2.0 } else { a.mid()[1] }] };
    // Set as a counter, because its digits stand on the line in every typeface.
    let x = if ring { at[0] } else { a.x0 };
    let i = b.shape("counter", [("color", (if ring { &tone.ink } else { &tone.loud }).as_str().into()), ("align", (if ring { "center" } else { "left" }).into()), ("hold", "edge".into()), ("anim_in", b.enter.into()), ("anim_by", "all".into()), ("anim_in_time", (0.62 * b.fps).round().into())], [x, at[1]], open, &n.to_string());
    for (k, v) in numeral(t.size) {
        b.param(i, &k, v);
    }
    let side = say(b, text, true, r, 124.0, if b.tall() { 6 } else { 4 }, Side::Left, if b.tall() { 1.0 } else { 0.5 }, &tone.ink);
    if !ring && !b.tall() {
        let x = r.x0 - gap / 2.0;
        b.rule(Rect::new(x - 3.0 * b.u, side.y0.min(at[1] - t.cap / 2.0), x + 3.0 * b.u, side.y1.max(at[1] + t.cap / 2.0)), &tone.accent, open + 0.1, 0.9, "Line");
    }
}

/// A number that can be counted up to.
struct Count {
    prefix: String,
    value: f64,
    decimals: usize,
    suffix: String,
    grouped: bool,
}

fn count(value: &str) -> Option<Count> {
    let v = value.trim();
    let a = v.find(|c: char| c.is_ascii_digit())?;
    let len = v[a..].find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ','))).unwrap_or(v.len() - a);
    let digits = v[a..a + len].trim_end_matches(['.', ',']);
    let (prefix, suffix) = (v[..a].to_string(), v[a + digits.len()..].to_string());
    // A second number would stand still beside the one that counts.
    let clean = !suffix.contains(|c: char| c.is_ascii_digit());
    let n: f64 = digits.replace(',', "").parse().ok()?;
    (clean && n < 1e12).then(|| Count { prefix, value: n, decimals: digits.split_once('.').map_or(0, |d| d.1.len()).min(6), suffix, grouped: digits.contains(',') })
}

/// Sets a number that counts up while its words are said. Gives back its ink.
fn counter(b: &mut Board, value: &str, r: Rect, most: f64, side: Side, v: f64, color: &str, from: f64) -> Rect {
    let mut face = b.theme.show.clone();
    face.tracking = 0.0;
    // It has arrived when it has been said.
    let from = (from - 0.45).max(b.open);
    let Some(c) = count(value) else {
        let n = words(value).len();
        return say_at(b, value, true, r, most, 2, side, v, color, vec![from; n]);
    };
    let mut t = fit(value, &face, [r.w(), r.h()], most * b.u, 1, side);
    let own = [("decimals", Value::Num(c.decimals as f64)), ("prefix", c.prefix.as_str().into()), ("suffix", c.suffix.as_str().into()), ("grouping", c.grouped.into())];
    // Digits of one width are wider than the same text, and the start can be wider than the end, so the counter itself is measured.
    let mut map = vv_core::ParamMap::new();
    for (k, v) in own.iter().cloned().chain([("font", face.family.as_str().into()), ("weight", face.weight.into()), ("size", t.size.into()), ("to", c.value.into()), ("align", "left".into())]) {
        map.insert(k.into(), v.into());
    }
    let mut wide = size_as_drawn("counter", &map)[0];
    if wide > r.w() {
        t = fit(value, &face, [r.w(), r.h()], t.size * r.w() / wide * 0.995, 1, side);
        wide = r.w();
    }
    let at = b.place(&t, &r, side, v);
    let x = match side {
        Side::Left => r.x0,
        Side::Center => r.mid()[0],
        Side::Right => r.x1,
    };
    let align = match side {
        Side::Left => "left",
        Side::Center => "center",
        Side::Right => "right",
    };
    let i = b.shape("counter", [("font", face.family.as_str().into()), ("weight", face.weight.into()), ("size", t.size.into()), ("color", color.into()), ("align", align.into()), ("hold", "edge".into()), ("to", c.value.into())], [x, at[1]], from, value);
    for (k, v) in own.into_iter().chain([("anim_in", "fade".into()), ("anim_by", "all".into()), ("anim_in_time", 4.0.into())]) {
        b.param(i, k, v.into());
    }
    let time = (b.seconds() - from - 0.6).clamp(0.3, 0.9);
    let p = b.keys([(0.0, 0.0.into(), Ease::Bezier([0.2, 0.7, 0.2, 1.0])), (time, 1.0.into(), Ease::Linear)]);
    b.param(i, "progress", p);
    let x0 = match side {
        Side::Left => r.x0,
        Side::Center => x - wide / 2.0,
        Side::Right => r.x1 - wide,
    };
    // Commas hang below the line.
    let deep = if c.grouped && c.value >= 1000.0 { t.size * 0.16 } else { 0.0 };
    Rect::new(x0, at[1] - t.cap / 2.0, x0 + wide, at[1] + t.cap / 2.0 + deep)
}

/// The words before the number, and the moments of the three parts.
fn number_parts(b: &mut Board, text: &str, value: &str, label: &str) -> (String, f64, f64, f64) {
    let digits = value.split_whitespace().next().unwrap_or(value).trim_end_matches('%');
    let lead = text.split_once(digits).map_or("", |p| p.0).trim().trim_end_matches(['$', '€', '£', '(']).trim().to_string();
    // The same words over the number and under it say nothing twice.
    let lead = if lead.trim_end_matches(':').eq_ignore_ascii_case(label.trim()) { String::new() } else { lead };
    let first = if lead.is_empty() { b.open } else { moment(b, &lead) };
    let at = b.when(&words(value));
    let said = b.when(&words(label));
    let mut number = at.first().copied().unwrap_or(first);
    let mut last = said.first().copied().unwrap_or(number);
    if !lead.is_empty() && number <= first {
        number = first + 0.35;
    }
    if last <= number {
        last = number + 0.45;
    }
    let latest = b.latest();
    (lead, first, number.min(latest), last.min(latest))
}

fn number_count(b: &mut Board, text: &str, value: &str, label: &str) {
    let (s, tone) = (b.safe, b.tone.clone());
    let (lead, t0, t1, t2) = number_parts(b, text, value, label);
    let small = if b.tall() { 96.0 } else { 66.0 };
    let band = |k: f64| s.h() * k;
    let mid = Rect::new(s.x0, s.y0 + band(0.24), s.x1, s.y1 - band(if b.tall() { 0.34 } else { 0.26 }));
    let ink = counter(b, value, mid, if b.tall() { 420.0 } else { 520.0 }, Side::Left, 0.5, &tone.loud, t1);
    let gap = 46.0 * b.u;
    let n = words(&lead).len();
    say_at(b, &lead, false, Rect::new(s.x0, s.y0, s.x1, ink.y0 - gap), small, if b.tall() { 4 } else { 3 }, Side::Left, if b.tall() { 0.0 } else { 1.0 }, &tone.ink, vec![t0; n]);
    let n = words(label).len();
    b.rule(Rect::new(s.x0, ink.y1 + gap * 0.8, s.x1, ink.y1 + gap * 0.8 + 8.0 * b.u), &tone.accent, t1, 1.5, "Line");
    say_at(b, label, false, Rect::new(s.x0, ink.y1 + gap * 1.8, s.x1, s.y1), small * 1.15, if b.tall() { 5 } else { 3 }, Side::Left, 0.0, &tone.ink, vec![t2; n]);
}

fn number_side(b: &mut Board, text: &str, value: &str, label: &str) {
    let tone = b.tone.clone();
    let s = b.safe;
    let (lead, t0, t1, t2) = number_parts(b, text, value, label);
    let (w, h) = (b.w, b.h);
    // The number stands on a block of colour that comes up from the edge.
    let block = if b.tall() { Rect::new(-w / 2.0, -h / 2.0, w / 2.0, h * 0.02) } else { Rect::new(-w / 2.0, -h / 2.0, w * 0.06, h / 2.0) };
    let [cx, cy] = block.mid();
    let i = b.shape("rectangle", [("color", tone.accent.as_str().into()), ("size", Value::from([block.w(), block.h()]))], [cx, cy], (t0.min(t1) - 0.35).max(0.0), "Block");
    let (size, pos) = if b.tall() {
        (b.keys([(0.0, Value::from([block.w(), 1.0]), GLIDE), (0.8, Value::from([block.w(), block.h()]), Ease::Linear)]), b.keys([(0.0, Value::from([cx, block.y0]), GLIDE), (0.8, Value::from([cx, cy]), Ease::Linear)]))
    } else {
        (b.keys([(0.0, Value::from([block.w(), 1.0]), GLIDE), (0.8, Value::from([block.w(), block.h()]), Ease::Linear)]), b.keys([(0.0, Value::from([cx, block.y1]), GLIDE), (0.8, Value::from([cx, cy]), Ease::Linear)]))
    };
    b.param(i, "size", size);
    b.move_with(i, "position", pos);
    let gap = 70.0 * b.u;
    let (a, r) = if b.tall() {
        (Rect::new(s.x0, s.y0, s.x1, block.y1 - gap), Rect::new(s.x0, block.y1 + gap, s.x1, s.y1))
    } else {
        (Rect::new(s.x0, s.y0, block.x1 - gap, s.y1), Rect::new(block.x1 + gap, s.y0, s.x1, s.y1))
    };
    let ink = counter(b, value, a, 420.0, Side::Left, if b.tall() { 1.0 } else { 0.5 }, &tone.on, t1);
    let n = words(&lead).len();
    say_at(b, &lead, false, Rect::new(a.x0, a.y0, a.x1, ink.y0 - 46.0 * b.u), b.most(72.0), 3, Side::Left, if b.tall() { 0.0 } else { 1.0 }, &tone.on, vec![t0; n]);
    let n = words(label).len();
    say_at(b, label, true, r, b.most(112.0), 5, Side::Left, if b.tall() { 1.0 } else { 0.5 }, &tone.ink, vec![t2; n]);
}

fn number_ring(b: &mut Board, text: &str, value: &str) {
    let (s, tone) = (b.safe, b.tone.clone());
    // The whole sentence stands beside the ring, because one that is cut around a number reads wrongly.
    let w = words(text);
    let when = b.when(&w);
    let digits = norm(value.split_whitespace().next().unwrap_or(value));
    let t1 = w.iter().position(|x| norm(x) == digits).or_else(|| w.iter().position(|x| x.contains(|c: char| c.is_ascii_digit()))).map_or(b.open, |i| when[i]);
    let gap = 100.0 * b.u;
    let (a, r) = if b.tall() { s.rows(0.5, gap) } else { s.columns(0.46, gap) };
    let d = a.w().min(a.h());
    let c = [a.x0 + d / 2.0, if b.tall() { a.y0 + d / 2.0 } else { a.mid()[1] }];
    let part = count(value).map_or(1.0, |c| (c.value / 100.0).clamp(0.0, 1.0));
    let track = format!("{}30", &tone.ink[..7.min(tone.ink.len())]);
    let i = b.shape("progress", [("style", "ring".into()), ("color", tone.accent.as_str().into()), ("track", track.as_str().into()), ("size", Value::from([d, d]))], c, b.open, "Ring");
    let wait = (t1 - b.open - 0.45).max(0.05);
    let p = b.keys([(0.0, 0.0.into(), Ease::Linear), (wait, 0.0.into(), Ease::Bezier([0.2, 0.7, 0.2, 1.0])), (wait + 0.9, part.into(), Ease::Linear)]);
    b.param(i, "progress", p);
    counter(b, value, Rect::new(c[0] - d * 0.34, c[1] - d * 0.25, c[0] + d * 0.34, c[1] + d * 0.25), 300.0, Side::Center, 0.5, &tone.ink, t1);
    say_at(b, text, true, r, b.most(112.0), if b.tall() { 6 } else { 5 }, Side::Left, if b.tall() { 1.0 } else { 0.5 }, &tone.ink, when);
}

fn quote(b: &mut Board, text: &str, who: &str, side: bool) {
    let (s, tone, open) = (b.safe, b.tone.clone(), b.open);
    let low = 150.0 * b.u;
    let first = b.layers.len();
    let (r, name_x) = if side {
        let x = s.x0 + 70.0 * b.u;
        (Rect::new(x, s.y0 + s.h() * 0.1, s.x1, s.y1 - low), x)
    } else {
        (Rect::new(s.x0, s.y0 + if b.tall() { 260.0 } else { 220.0 } * b.u, s.x1, s.y1 - low), s.x0)
    };
    let t = say(b, text, true, r, 150.0, if b.tall() { 8 } else { 4 }, Side::Left, if side { 0.5 } else { 0.0 }, &tone.ink);
    if side {
        b.rule(Rect::new(s.x0, t.y0, s.x0 + 14.0 * b.u, t.y1 + if who.is_empty() { 0.0 } else { 110.0 * b.u }), &tone.accent, open, 1.4, "Line");
    } else {
        // Two drops, drawn as shapes so that they look the same in every typeface.
        let d = 84.0 * b.u;
        for k in 0..2 {
            let x = s.x0 + d / 2.0 + k as f64 * d * 1.3;
            let y = s.y0 + d * 1.0;
            disc(b, [x, y], d, &tone.accent, open + 0.08 * k as f64, 0.5, "Mark");
            let tail = format!("M{:.1},0 C{:.1},{:.1} {:.1},{:.1} {:.1},{:.1} C{:.1},{:.1} {:.1},{:.1} {:.1},0 Z", -d * 0.5, -d * 0.5, -d * 0.62, -d * 0.2, -d * 0.98, d * 0.28, -d * 1.02, -d * 0.02, -d * 0.86, -d * 0.12, -d * 0.62, d * 0.02);
            b.shape("path", [("color", tone.accent.as_str().into()), ("path", tail.as_str().into())], [x, y], open + 0.12 + 0.08 * k as f64, "Mark");
        }
    }
    if !who.is_empty() {
        let said = moment(b, who);
        // The name comes when the words have been said, and stays long enough to be read.
        let from = said.max((b.seconds() - 1.9).min(b.latest())).max(open + 0.4);
        let n = words(who).len();
        say_at(b, who, false, Rect::new(name_x, t.y1 + 50.0 * b.u, s.x1, s.y1), 54.0, 1, Side::Left, 0.0, &tone.loud, vec![from; n]);
    }
    if !side {
        b.centre(first, s.y0 + 42.0 * b.u, t.y1 + if who.is_empty() { 0.0 } else { 104.0 * b.u }, &s);
    }
}

fn compare_split(b: &mut Board, left: &str, right: &str) {
    let (s, tone) = (b.safe, b.tone.clone());
    let (w, h) = (b.w, b.h);
    let t0 = moment(b, left);
    let mut t1 = moment(b, right);
    if t1 <= t0 {
        t1 = (t0 + 0.7).min(b.latest());
    }
    // The second half pushes in from its own side.
    let half = if b.tall() { Rect::new(-w / 2.0, 0.0, w / 2.0, h / 2.0) } else { Rect::new(0.0, -h / 2.0, w / 2.0, h / 2.0) };
    let [cx, cy] = half.mid();
    let i = b.shape("rectangle", [("color", tone.accent.as_str().into()), ("size", Value::from([half.w() + 2.0, half.h() + 2.0]))], [cx, cy], (t1 - 0.3).max(0.0), "Half");
    let away = if b.tall() { [cx, cy + half.h()] } else { [cx + half.w(), cy] };
    let pos = b.keys([(0.0, Value::from(away), GLIDE), (0.8, Value::from([cx, cy]), Ease::Linear)]);
    b.move_with(i, "position", pos);
    let gap = 60.0 * b.u;
    let (a, z) = if b.tall() { (Rect::new(s.x0, s.y0, s.x1, -gap), Rect::new(s.x0, gap, s.x1, s.y1)) } else { (Rect::new(s.x0, s.y0, -gap, s.y1), Rect::new(gap, s.y0, s.x1, s.y1)) };
    let (size, lines) = pair_size(b, left, right, [a.w().min(z.w()), a.h().min(z.h())]);
    for (text, r, color, t) in [(left, a, &tone.ink, t0), (right, z, &tone.on, t1)] {
        let n = words(text).len();
        say_at(b, text, true, r, size, lines, Side::Left, 0.5, color, vec![t; n]);
    }
}

/// One size, in units, for two texts, and the most lines they take. Fewer lines win when that costs little.
fn pair_size(b: &Board, left: &str, right: &str, room: [f64; 2]) -> (f64, usize) {
    let size = |n: usize| [left, right].iter().map(|t| fit(t, &b.theme.show, room, 170.0 * b.u, n, Side::Left).size).fold(f64::MAX, f64::min) / b.u;
    let best = size(4);
    (1..4).map(|n| (size(n), n)).find(|(s, _)| *s >= best * 0.7).unwrap_or((best, 4))
}

fn compare_columns(b: &mut Board, left: &str, right: &str) {
    let (s, tone, open) = (b.safe, b.tone.clone(), b.open);
    let t0 = moment(b, left);
    let mut t1 = moment(b, right);
    if t1 <= t0 {
        t1 = (t0 + 0.7).min(b.latest());
    }
    let gap = 120.0 * b.u;
    let bar = 10.0 * b.u;
    let (a, z) = if b.tall() { s.rows(0.5, gap) } else { s.columns(0.5, gap) };
    let mid = s.mid();
    let line = if b.tall() { Rect::new(s.x0, mid[1] - bar / 2.0, s.x1, mid[1] + bar / 2.0) } else { Rect::new(mid[0] - bar / 2.0, s.y0, mid[0] + bar / 2.0, s.y1) };
    b.rule(line, &tone.accent, open, 0.9, "Line");
    let (size, lines) = pair_size(b, left, right, [a.w().min(z.w()), a.h().min(z.h())]);
    // The words lean on the line from both sides.
    let (sa, va, vz) = if b.tall() { (Side::Left, 1.0, 0.0) } else { (Side::Right, 0.5, 0.5) };
    for (text, r, side, v, color, t) in [(left, a, sa, va, &tone.ink, t0), (right, z, Side::Left, vz, &tone.loud, t1)] {
        let n = words(text).len();
        say_at(b, text, true, r, size, lines, side, v, color, vec![t; n]);
    }
}

fn draw_chart(b: &mut Board, text: &str, c: &Chart, side: bool) {
    let (tone, open) = (b.tone.clone(), b.open);
    let title = if c.title.trim().is_empty() { text } else { &c.title };
    let gap = 90.0 * b.u;
    let mut s = b.safe;
    if !c.source.trim().is_empty() {
        let r = Rect::new(s.x0, s.y1 - 44.0 * b.u, s.x1, s.y1);
        let n = words(&c.source).len();
        say_at(b, &format!("Source: {}", c.source), false, r, 32.0, 1, Side::Left, 1.0, &tone.ink, vec![open + 0.6; n + 1]);
        s.y1 -= 84.0 * b.u;
    }
    let area = if side && !b.tall() {
        let (a, z) = s.columns(0.34, gap);
        say(b, title, true, a, 96.0, 5, Side::Left, 0.5, &tone.ink);
        z
    } else {
        heading(b, title, s, 96.0)
    };
    let many = c.form != ChartForm::Ring && c.series.len() > 1;
    let colors = shades(&tone, c.series.len());
    let area = if many { legend(b, c, &colors, area) } else { area };
    let num = |v: f64| {
        let t = format!("{v:.2}");
        t.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    let values: Vec<String> = c.series.first().map(|s| s.values.iter().map(|v| format!("{}{}", num(*v), c.unit)).collect()).unwrap_or_default();
    let labels: Vec<String> = c.labels.iter().map(|l| l.replace(',', " ")).collect();
    let style = match c.form {
        ChartForm::Bars => "bars",
        ChartForm::Line => "line",
        ChartForm::Ring => "ring",
    };
    let one = c.series.len() == 1 && c.series[0].values.iter().all(|v| *v >= 0.0);
    if c.form == ChartForm::Bars && one && (2..=7).contains(&labels.len()) && values.len() == labels.len() {
        let shown: Vec<String> = c.series[0].values.iter().map(|v| format!("{}{}", grouped(&num(*v)), c.unit)).collect();
        return bars(b, area, &c.labels, &c.series[0].values, &shown);
    }
    let first = labels.first().map_or(open, |l| moment(b, l));
    let from = first.max(open + 0.2).min(b.latest());
    let size = if c.form == ChartForm::Ring { [area.w().min(area.h() * 1.9), area.h()] } else { [area.w(), area.h()] };
    let (values, labels) = if c.form == ChartForm::Line || many { (measured(c, &colors, &tone, &b.theme.text.family, 40.0 * b.u), c.labels.join("\n")) } else { (values.join(", "), labels.join(", ")) };
    let i = b.shape("chart", [("style", style.into()), ("values", values.as_str().into()), ("labels", labels.as_str().into()), ("color", tone.accent.as_str().into()), ("color2", if c.form == ChartForm::Ring { tone.ink.as_str() } else { tone.accent.as_str() }.into()), ("text_color", tone.ink.as_str().into()), ("size", Value::from(size))], area.mid(), from, "Chart");
    let time = (b.seconds() - from - 0.8).clamp(0.6, 2.6);
    let p = b.keys([(0.0, 0.0.into(), Ease::Linear), (time, 1.0.into(), Ease::Linear)]);
    b.param(i, "progress", p);
}

/// A colour for every series: the loud one, the ink, one between them and a pale ink. All of them stand out from the ground.
fn shades(tone: &Tone, n: usize) -> Vec<String> {
    let mix = |a: &str, to: &str, k: f64| {
        let part = |s: &str, i: usize| s.get(1 + 2 * i..3 + 2 * i).and_then(|h| u8::from_str_radix(h, 16).ok()).unwrap_or(128) as f64;
        let v = [0, 1, 2].map(|i| (part(a, i) * (1.0 - k) + part(to, i) * k).round() as u8);
        format!("#{:02x}{:02x}{:02x}", v[0], v[1], v[2])
    };
    (0..n)
        .map(|i| match i % 4 {
            0 => mix(&tone.accent, &tone.ink, 0.0),
            1 => mix(&tone.ink, &tone.accent, 0.0),
            2 => mix(&tone.accent, &tone.ink, 0.5),
            _ => mix(&tone.ink, &tone.ground, 0.5),
        })
        .collect()
}

/// The names of the series over a chart, each with its colour. Gives back what is left.
fn legend(b: &mut Board, c: &Chart, colors: &[String], r: Rect) -> Rect {
    let (tone, open) = (b.tone.clone(), b.open);
    let face = b.theme.text.clone();
    let (gap, dot) = (26.0 * b.u, 30.0 * b.u);
    let size = b.most(40.0) * b.u;
    let (mut x, mut y) = (r.x0, r.y0);
    for (i, s) in c.series.iter().enumerate() {
        let wide = (width(&s.name, &face, size) * 1.04).min(r.w() - dot - gap);
        if x > r.x0 && x + dot + gap + wide > r.x1 {
            (x, y) = (r.x0, y + size * 1.6);
        }
        b.rule(Rect::new(x, y + size * 0.65 - dot / 2.0, x + dot, y + size * 0.65 + dot / 2.0), &colors[i], open + 0.1 * i as f64, 0.4, "Colour");
        let n = words(&s.name).len();
        say_at(b, &s.name, false, Rect::new(x + dot + gap * 0.7, y, x + dot + gap * 0.7 + wide, y + size * 1.3), size / b.u, 1, Side::Left, 0.5, &tone.ink, vec![open + 0.1 * i as f64; n]);
        x += dot + gap * 2.4 + wide;
    }
    Rect { y0: (y + size * 2.2).min(r.y1 - r.h() * 0.5), ..r }
}

/// A line as the generator for tables takes it: straight from figure to figure, dashed where a stretch of time is missing.
fn measured(c: &Chart, colors: &[String], tone: &Tone, font: &str, size: f64) -> String {
    let list = |v: &[f64]| v.iter().map(f64::to_string).collect::<Vec<_>>().join(" ");
    let values = c.series.first().map(|s| s.values.as_slice()).unwrap_or_default();
    let all = || c.series.iter().flat_map(|s| s.values.iter());
    let decimals = all().map(|v| v.to_string().split_once('.').map_or(0, |d| d.1.len())).max().unwrap_or(0).min(3);
    let money = c.unit.starts_with(['$', '€', '£', '¥', '₹']);
    let (before, after) = if money { (c.unit.as_str(), "") } else { ("", c.unit.as_str()) };
    let mut t = format!("table\nbefore: {before}\nafter: {after}\ndecimals: {decimals}\ntext: {size:.2}\nfont: {font}\ncolors: {}\nsurface: {}\n", colors.join(" "), tone.ground);
    let top = (0..values.len()).max_by(|a, b| values[*a].total_cmp(&values[*b]));
    if let Some(i) = c.highlight.or(top).filter(|_| c.series.len() == 1) {
        t += &format!("highlight: {i}\n");
    }
    if c.at.len() == values.len() {
        t += &format!("at: {}\n", list(&c.at));
    }
    for i in 0..values.len() {
        t += &format!("row: {}\n", c.series.iter().map(|s| s.values.get(i).copied().unwrap_or(0.0).to_string()).collect::<Vec<_>>().join(" "));
    }
    t
}

/// "3400" as "3,400".
fn grouped(n: &str) -> String {
    let (a, z) = n.split_once('.').map_or((n, None), |(a, z)| (a, Some(z)));
    let mut out = String::new();
    for (i, c) in a.chars().enumerate() {
        if i > 0 && (a.len() - i).is_multiple_of(3) && a.len() > 3 {
            out.push(',');
        }
        out.push(c);
    }
    z.map_or(out.clone(), |z| format!("{out}.{z}"))
}

/// Lying bars, so that every name can be read. The largest has the loud colour.
fn bars(b: &mut Board, r: Rect, labels: &[String], values: &[f64], shown: &[String]) {
    let (tone, u) = (b.tone.clone(), b.u);
    let at = item_times(b, labels);
    let (name, number) = (b.theme.text.clone(), b.theme.show.clone());
    let tall = b.tall();
    let row = (r.h() / labels.len() as f64).min(if tall { 400.0 } else { 170.0 } * u);
    let size = (row * if tall { 0.24 } else { 0.32 }).clamp(26.0 * u, if tall { 84.0 } else { 60.0 } * u);
    let widest = |list: &[String], face: &super::theme::Face| list.iter().map(|t| width(t, face, 1.0)).fold(0.0, f64::max);
    let room = if tall { r.w() } else { r.w() * 0.34 };
    let size = size.min(room / widest(labels, &name).max(0.1));
    let big = size * 1.25;
    let gap = 28.0 * u;
    let x0 = if tall { r.x0 } else { r.x0 + widest(labels, &name) * size + gap * 1.4 };
    let long = r.x1 - x0 - widest(shown, &number) * big - gap;
    let most = values.iter().copied().fold(1e-9, f64::max);
    let top = r.y0 + (r.h() - row * labels.len() as f64).max(0.0) / 2.0;
    for (i, label) in labels.iter().enumerate() {
        let y = top + row * i as f64;
        let bar = if tall { Rect::new(x0, y + row * 0.44, x0 + 1.0, y + row * 0.82) } else { Rect::new(x0, y + row * 0.18, x0 + 1.0, y + row * 0.82) };
        let bar = Rect { x1: x0 + (long * values[i] / most).max(8.0 * u), ..bar };
        let loud = values[i] >= most;
        let t = at[i];
        let line = if tall { Rect::new(r.x0, y, r.x1, bar.y0 - 14.0 * u) } else { Rect::new(r.x0, bar.y0, x0 - gap, bar.y1) };
        say_at(b, label, false, line, size / u, 1, Side::Left, if tall { 1.0 } else { 0.5 }, &tone.ink, vec![t; words(label).len()]);
        b.rule(bar, if loud { &tone.accent } else { &tone.ink }, t + 0.05, 0.9, "Bar");
        let value = Rect::new(bar.x1 + gap, bar.y0, r.x1, bar.y1);
        say_at(b, &shown[i], true, Rect { x1: value.x1 + 1.0, ..value }, big / u, 1, Side::Left, 0.5, if loud { &tone.loud } else { &tone.ink }, vec![t + 0.45; words(&shown[i]).len()]);
    }
}

/// A picture that fills a box, with `crop` as the part to show.
fn lay_picture(b: &mut Board, project: &Project, media: vv_core::Id, crop: Option<[f64; 4]>, r: Rect, push: [f64; 2]) {
    let Some(m) = project.media(media) else { return };
    let (mw, mh) = (m.info.width as f64, m.info.height as f64);
    let c = crop.filter(|c| c[2] > 0.01 && c[3] > 0.01).unwrap_or([0.0, 0.0, 1.0, 1.0]);
    let k = (r.w() / (mw * c[2])).max(r.h() / (mh * c[3]));
    // The part of the picture that is seen, around the middle of what was chosen.
    let see = [r.w() / (mw * k), r.h() / (mh * k)].map(|v| v.min(1.0));
    let mid = [c[0] + c[2] / 2.0, c[1] + c[3] / 2.0];
    let mid = [mid[0].clamp(see[0] / 2.0, 1.0 - see[0] / 2.0), mid[1].clamp(see[1] / 2.0, 1.0 - see[1] / 2.0)];
    let whole = b.len + if b.leave { 0 } else { b.tail };
    let mut clip = NewClip { name: m.name.clone(), duration: Some(whole), ..NewClip::new(Content::Media { media }, 0) };
    let at = r.mid();
    let place = [at[0] + (0.5 - mid[0]) * mw * k, at[1] + (0.5 - mid[1]) * mh * k];
    for (key, v) in [
        ("fit", Value::from("none")),
        ("position", Value::from(place)),
        ("crop_left", ((mid[0] - see[0] / 2.0) * 100.0).into()),
        ("crop_right", ((1.0 - mid[0] - see[0] / 2.0) * 100.0).into()),
        ("crop_top", ((mid[1] - see[1] / 2.0) * 100.0).into()),
        ("crop_bottom", ((1.0 - mid[1] - see[1] / 2.0) * 100.0).into()),
    ] {
        clip.transform.insert(key.into(), v.into());
    }
    let long = b.seconds() + 0.8;
    let scale = b.keys([(0.0, Value::from([k * 100.0 * push[0]; 2]), Ease::Linear), (long, Value::from([k * 100.0 * push[1]; 2]), Ease::Linear)]);
    clip.transform.insert("scale".into(), scale);
    b.fade_out(&mut clip);
    b.layers.push(TitleLayer { track: b.layers.len(), clip });
}

fn picture(b: &mut Board, text: &str, media: vv_core::Id, crop: Option<[f64; 4]>, cx: &Around, full: bool) {
    let (s, tone) = (b.safe, b.tone.clone());
    let (w, h) = (b.w, b.h);
    if full {
        lay_picture(b, cx.project, media, crop, Rect::new(-w / 2.0, -h / 2.0, w / 2.0, h / 2.0), [1.02, 1.1]);
        if text.trim().is_empty() {
            return;
        }
        // The words stand on a plate, because nobody knows how bright the picture is.
        let pad = 44.0 * b.u;
        let r = Rect::new(s.x0 + pad, s.y0 + s.h() * 0.45, if b.tall() { s.x1 - pad } else { s.x0 + s.w() * 0.72 }, s.y1 - pad);
        let when = b.when(&words(text));
        let t = fit(text, &b.theme.show.clone(), [r.w(), r.h()], 88.0 * b.u, if b.tall() { 5 } else { 3 }, Side::Left);
        let at = b.place(&t, &r, Side::Left, 1.0);
        let plate = Rect::new(at[0] + t.ink.x0 - pad, at[1] + t.ink.y0 - pad, at[0] + t.ink.x1 + pad, at[1] + t.ink.y1 + pad);
        let from = (when[0] - 0.25).max(b.open);
        b.rule(plate, &tone.ground, from, 0.6, "Plate");
        b.set(&t, at, &Style { color: &tone.ink, loud: &tone.ink, key: None, each: false, when: when.iter().map(|t| t.max(from + 0.2)).collect() });
        return;
    }
    let gap = 90.0 * b.u;
    let r = if b.tall() {
        lay_picture(b, cx.project, media, crop, Rect::new(-w / 2.0, -h / 2.0, w / 2.0, h * 0.06), [1.0, 1.04]);
        Rect::new(s.x0, h * 0.06 + gap, s.x1, s.y1)
    } else {
        lay_picture(b, cx.project, media, crop, Rect::new(w * 0.04, -h / 2.0, w / 2.0, h / 2.0), [1.0, 1.04]);
        Rect::new(s.x0, s.y0, w * 0.04 - gap, s.y1)
    };
    // The ground covers what the push lets out at the inner edge.
    let cover = if b.tall() { Rect::new(-w / 2.0, h * 0.06, w / 2.0, h / 2.0) } else { Rect::new(-w / 2.0, -h / 2.0, w * 0.04, h / 2.0) };
    b.put("rectangle", [("color", tone.ground.as_str().into()), ("size", Value::from([cover.w(), cover.h()]))], cover.mid(), 0.0, None, "Edge");
    say(b, text, true, r, 116.0, 6, Side::Left, if b.tall() { 0.0 } else { 0.5 }, &tone.ink);
}

fn picture_missing(b: &mut Board, s: &ShotCard, side: bool) {
    let (safe, tone, open) = (b.safe, b.tone.clone(), b.open);
    let gap = 80.0 * b.u;
    let bare = s.text.trim().is_empty();
    let (hole, r) = match (b.tall(), side) {
        _ if bare => (safe, safe),
        (true, _) => safe.rows(0.55, gap),
        (false, true) => {
            let (a, z) = safe.columns(0.5, gap);
            (z, a)
        }
        (false, false) => safe.rows(0.66, gap),
    };
    let wide = 6.0 * b.u;
    let i = b.shape("rectangle", [("color", "#00000000".into()), ("size", Value::from([hole.w() - wide, hole.h() - wide])), ("stroke_color", tone.accent.as_str().into()), ("stroke", wide.into())], hole.mid(), open, "Empty picture");
    let p = b.keys([(0.0, 0.0.into(), SMOOTH), (1.2, 1.0.into(), Ease::Linear)]);
    b.param(i, "trim", p);
    let what = if s.prompt.trim().is_empty() { "Picture is missing".to_string() } else { format!("Picture: {}", s.prompt.trim()) };
    let pad = 60.0 * b.u;
    let inner = Rect::new(hole.x0 + pad, hole.y0 + pad, hole.x1 - pad, hole.y1 - pad);
    let n = words(&what).len();
    say_at(b, &what, false, inner, 56.0, 3, Side::Center, 0.5, &tone.ink, vec![open + 0.3; n]);
    if !bare {
        say(b, &s.text, true, r, 104.0, if side || b.tall() { 6 } else { 2 }, Side::Left, if side && !b.tall() { 0.5 } else { 0.0 }, &tone.ink);
    }
}

fn map(b: &mut Board, text: &str, places: &[String], stops: bool) {
    let (tone, open) = (b.tone.clone(), b.open);
    let joined = places.join(", ");
    let title = if text.trim() == joined { "" } else { text };
    let r = heading(b, title, b.safe, 96.0);
    if places.is_empty() {
        return;
    }
    let at = item_times(b, places);
    let n = places.len().max(1);
    let dot = 40.0 * b.u;
    let down = b.tall();
    let face = b.theme.show.clone();
    let slot = if down { r.h() } else { r.w() } / n as f64;
    let points: Vec<[f64; 2]> = (0..n)
        .map(|i| {
            let along = slot * (i as f64 + 0.5);
            // A route winds, a line of stops is straight.
            let off = if stops { 0.0 } else if i % 2 == 0 { -1.0 } else { 1.0 };
            if down { [r.x0 + r.w() * (0.14 + 0.08 * off), r.y0 + along] } else { [r.x0 + along, r.mid()[1] + r.h() * 0.14 * off] }
        })
        .collect();
    let wide = 12.0 * b.u;
    for i in 1..n {
        let (a, z) = (points[i - 1], points[i]);
        let start = (at[i] - 0.5).max(at[i - 1]).max(open);
        let k = b.shape("line", [("color", tone.accent.as_str().into()), ("from", Value::from(a)), ("to", Value::from(z)), ("width", wide.into())], [0.0, 0.0], start, "Way");
        let p = b.keys([(0.0, 0.0.into(), SMOOTH), ((at[i] - start).max(0.25), 1.0.into(), Ease::Linear)]);
        b.param(k, "end", p);
    }
    for (i, name) in places.iter().enumerate() {
        let c = points[i];
        let k = b.shape("ellipse", [("color", tone.ink.as_str().into()), ("size", Value::from([dot, dot]))], c, at[i], "Place");
        let p = b.keys([(0.0, Value::from([1.0, 1.0]), OVER), (0.45, Value::from([dot, dot]), Ease::Linear)]);
        b.param(k, "size", p);
        let count = words(name).len();
        let (cell, side, v) = if down {
            (Rect::new(r.x0 + r.w() * 0.32, c[1] - slot * 0.42, r.x1, c[1] + slot * 0.42), Side::Left, 0.5)
        } else {
            let up = i % 2 == 0;
            let (half, air, high) = (slot * 0.47, dot * 1.3, r.h() * 0.3);
            let y = if up { (c[1] - air - high, c[1] - air) } else { (c[1] + air, c[1] + air + high) };
            (Rect::new(c[0] - half, y.0, c[0] + half, y.1), Side::Center, if up { 1.0 } else { 0.0 })
        };
        let size = places.iter().map(|p| fit(p, &face, [cell.w(), cell.h()], 84.0 * b.u, 2, side).size).fold(f64::MAX, f64::min) / b.u;
        say_at(b, name, true, cell, size, 2, side, v, &tone.ink, vec![at[i] + 0.08; count]);
    }
}

fn end(b: &mut Board, text: &str, call: &str, handle: &str, corner: bool) {
    let (s, tone, open) = (b.safe, b.tone.clone(), b.open);
    let (w, h) = (b.w, b.h);
    let call = if call.trim().is_empty() && handle.trim().is_empty() { text } else { call };
    let main = if call.trim().is_empty() { handle } else { call };
    let sub = if main == handle { "" } else { handle };
    if corner {
        // The sun of the opening goes down.
        let d = if b.tall() { w } else { h * 0.85 };
        let at = if b.tall() { [w * 0.2, h * 0.38] } else { [w * 0.37, h * 0.28] };
        let i = disc(b, at, d, &tone.accent, 0.0, 1.0, "Sun");
        let long = b.seconds() + 0.5;
        let p = b.keys([(0.0, Value::from([at[0], at[1] - h * 0.06]), Ease::Linear), (long, Value::from([at[0], at[1] + h * 0.06]), Ease::Linear)]);
        b.move_with(i, "position", p);
    }
    let side = if corner { Side::Left } else { Side::Center };
    let foot = if sub.is_empty() { 0.0 } else { 190.0 * b.u };
    let r = if corner {
        if b.tall() { Rect::new(s.x0, s.y0, s.x1, s.y0 + s.h() * 0.5) } else { Rect::new(s.x0, s.y0, s.x0 + s.w() * 0.62, s.y1 - foot) }
    } else {
        Rect::new(s.x0, s.y0, s.x1, s.y1 - foot)
    };
    let v = if corner { if b.tall() { 0.4 } else { 0.0 } } else if sub.is_empty() { 0.5 } else { 0.62 };
    let t = say(b, main, true, r, if b.tall() { 170.0 } else { 200.0 }, if b.tall() { 5 } else { 3 }, side, v, &tone.ink);
    if sub.is_empty() {
        if !corner {
            let half = (t.w() / 2.0).min(260.0 * b.u);
            let x = t.mid()[0];
            b.rule(Rect::new(x - half, t.y1 + 60.0 * b.u, x + half, t.y1 + 72.0 * b.u), &tone.accent, open + 0.5, 0.9, "Line");
        }
        return;
    }
    let from = moment(b, sub).max(open + 0.5).min(b.latest());
    let pad = 40.0 * b.u;
    let room = Rect::new(s.x0 + pad, t.y1 + 80.0 * b.u, s.x1 - pad, s.y1);
    let face = b.theme.text.clone();
    let f = fit(sub, &face, [room.w(), 100.0 * b.u], 64.0 * b.u, 1, side);
    let x = match side {
        Side::Center => room.mid()[0] - f.ink.w() / 2.0,
        _ => room.x0,
    };
    let y = room.y0 + pad * 0.9 + f.cap / 2.0;
    let pill = Rect::new(x - pad, y - f.cap / 2.0 - pad * 0.9, x + f.ink.w() + pad, y + f.cap / 2.0 + pad * 0.9);
    let color = if corner { &tone.ink } else { &tone.accent };
    b.rule(pill, color, from, 0.6, "Plate");
    let on = if corner { &tone.ground } else { &tone.on };
    b.set(&f, [x - f.ink.x0, y], &Style { color: on, loud: on, key: None, each: false, when: vec![from + 0.15; words(sub).len()] });
}
