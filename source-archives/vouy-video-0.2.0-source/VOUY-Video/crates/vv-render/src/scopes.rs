//! Video scopes, drawn as pictures.

use rayon::prelude::*;
use vv_frame::color::{REFERENCE_NITS, from_linear};
use vv_frame::{Frame, Px, luma, straight};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Waveform,
    Parade,
    Vectorscope,
    Histogram,
}

/// Samples taken from a frame. Enough for a steady trace, few enough to draw while playing.
const SAMPLES: usize = 260_000;
/// Values above this mean the picture has highlights beyond white, and the scales switch to nits.
const HDR_FROM: f32 = 1.02;
const PEAK_NITS: f32 = 1000.0;

/// Draws a scope of `frame` at the given size on a transparent background.
///
/// Brightness scales count in percent of white, or in nits when the picture has highlights beyond white.
pub fn draw(scope: Scope, frame: &Frame, width: usize, height: usize) -> Frame {
    let (width, height) = (width.max(8), height.max(8));
    let mut out = Frame::new(width, height);
    match scope {
        Scope::Waveform => waveform(&mut out, frame, false),
        Scope::Parade => waveform(&mut out, frame, true),
        Scope::Vectorscope => vectorscope(&mut out, frame),
        Scope::Histogram => histogram(&mut out, frame),
    }
    out
}

/// Text size in whole pixels per dot.
fn dot(out: &Frame) -> usize {
    (out.width().min(out.height() * 2) / 420).clamp(1, 4)
}

fn put(out: &mut Frame, x: i64, y: i64, c: [f32; 3], a: f32) {
    if x >= 0 && y >= 0 && (x as usize) < out.width() && (y as usize) < out.height() {
        let i = y as usize * out.width() + x as usize;
        let p = &mut out.pixels_mut()[i];
        let k = 1.0 - a;
        *p = [c[0] * a + p[0] * k, c[1] * a + p[1] * k, c[2] * a + p[2] * k, a + p[3] * k];
    }
}

const INK: [f32; 3] = [0.82, 0.84, 0.88];

fn line_h(out: &mut Frame, x0: i64, x1: i64, y: i64, a: f32) {
    (x0..x1).for_each(|x| put(out, x, y, INK, a));
}

/// A smooth line between two points.
fn line(out: &mut Frame, a: [f32; 2], b: [f32; 2], c: [f32; 3], alpha: f32) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let n = dx.abs().max(dy.abs()).ceil().max(1.0) as usize;
    for i in 0..=n {
        let k = i as f32 / n as f32;
        let (x, y) = (a[0] + dx * k, a[1] + dy * k);
        if dx.abs() >= dy.abs() {
            let f = (y - 0.5).floor();
            let r = y - 0.5 - f;
            put(out, x as i64, f as i64, c, alpha * (1.0 - r));
            put(out, x as i64, f as i64 + 1, c, alpha * r);
        } else {
            let f = (x - 0.5).floor();
            let r = x - 0.5 - f;
            put(out, f as i64, y as i64, c, alpha * (1.0 - r));
            put(out, f as i64 + 1, y as i64, c, alpha * r);
        }
    }
}

/// Letters of five by seven dots, one number per row with the leftmost dot in the highest of five bits.
fn glyph(c: char) -> [u8; 7] {
    match c {
        '0' => [14, 17, 19, 21, 25, 17, 14],
        '1' => [4, 12, 4, 4, 4, 4, 14],
        '2' => [14, 17, 1, 2, 4, 8, 31],
        '3' => [31, 2, 4, 2, 1, 17, 14],
        '4' => [2, 6, 10, 18, 31, 2, 2],
        '5' => [31, 16, 30, 1, 1, 17, 14],
        '6' => [6, 8, 16, 30, 17, 17, 14],
        '7' => [31, 1, 2, 4, 8, 8, 8],
        '8' => [14, 17, 17, 14, 17, 17, 14],
        '9' => [14, 17, 17, 15, 1, 2, 12],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'G' => [14, 17, 16, 23, 17, 17, 15],
        'B' => [30, 17, 17, 30, 17, 17, 30],
        'C' => [14, 17, 16, 16, 16, 17, 14],
        'M' => [17, 27, 21, 21, 17, 17, 17],
        'Y' => [17, 17, 17, 10, 4, 4, 4],
        'g' => [0, 15, 17, 17, 15, 1, 14],
        'y' => [0, 17, 17, 17, 15, 1, 14],
        'l' => [12, 4, 4, 4, 4, 4, 14],
        _ => [0; 7],
    }
}

fn text(out: &mut Frame, s: &str, x: i64, y: i64, size: usize, c: [f32; 3], a: f32) {
    let size = size as i64;
    for (n, ch) in s.chars().enumerate() {
        for (row, bits) in glyph(ch).iter().enumerate() {
            for col in (0..5).filter(|col| bits >> (4 - col) & 1 == 1) {
                for (i, j) in (0..size * size).map(|k| (k % size, k / size)) {
                    put(out, x + (n as i64 * 6 + col as i64) * size + i, y + row as i64 * size + j, c, a);
                }
            }
        }
    }
}

/// The brightness scale: lowest and highest value shown, and the lines with their names.
struct Scale {
    low: f32,
    high: f32,
    marks: Vec<(f32, String)>,
}

impl Scale {
    fn of(frame: &Frame) -> Scale {
        let step = (frame.pixels().len() / 40_000).max(1);
        let top = frame.pixels().iter().step_by(step).fold(0.0f32, |m, p| m.max(p[0]).max(p[1]).max(p[2]));
        if top > HDR_FROM {
            let at = |nits: f32| from_linear(nits / REFERENCE_NITS);
            let marks = [0.0, 10.0, 50.0, 100.0, 203.0, 400.0, 1000.0].map(|n| (at(n), format!("{n}"))).to_vec();
            Scale { low: -0.06, high: at(PEAK_NITS) + 0.08, marks }
        } else {
            Scale { low: -0.04, high: 1.04, marks: [0, 25, 50, 75, 100].map(|n| (n as f32 / 100.0, n.to_string())).to_vec() }
        }
    }

    /// Row from the top for a value, in a plot `h` pixels high.
    fn y(&self, v: f32, h: usize) -> f32 {
        (self.high - v) / (self.high - self.low) * h as f32
    }
}

/// Turns hits into brightness of the trace. `mean` is the count an even spread would give. Single hits stay visible and dense areas do not burn out.
#[inline]
fn intensity(n: f32, mean: f32) -> f32 {
    if n <= 0.0 { 0.0 } else { 1.0 - (-0.85 * (n / mean.max(1e-6)).powf(0.55)).exp() }
}

fn waveform(out: &mut Frame, frame: &Frame, parade: bool) {
    let (w, h) = out.size();
    let scale = Scale::of(frame);
    let size = dot(out);
    let widest = scale.marks.iter().map(|m| m.1.len()).max().unwrap_or(0);
    let margin = if w >= 160 && h >= 80 { (widest * 6 + 4) * size } else { 0 };
    let (parts, gap) = if parade { (3, (w / 90).max(2)) } else { (1, 0) };
    let wide = (w - margin - gap * (parts - 1)) / parts;
    if wide < 2 {
        return;
    }
    for (v, name) in &scale.marks {
        let y = scale.y(*v, h) as i64;
        let strong = *v == 0.0 || (*v - 1.0).abs() < 1e-4 || (scale.high > 1.2 && name == "1000");
        line_h(out, margin as i64, w as i64, y, if strong { 0.34 } else { 0.16 });
        if margin > 0 {
            let room = (h as i64 - 7 * size as i64).max(0);
            let x = margin as i64 - ((name.len() * 6 + 3) * size) as i64;
            text(out, name, x, (y - 3 * size as i64).clamp(0, room), size, INK, 0.62);
        }
    }
    let (fw, fh) = frame.size();
    // Every column of the plot takes its samples from its own slice of the picture.
    let sub = (fw / wide).clamp(1, 3);
    let rows = (SAMPLES / (wide * sub)).clamp(1, fh);
    let columns: Vec<usize> = (0..wide * sub).map(|i| ((i as f32 + 0.5) * fw as f32 / (wide * sub) as f32) as usize).map(|x| x.min(fw - 1)).collect();
    let k = h as f32 / (scale.high - scale.low);
    // Eight bit pictures have gaps between their levels on a tall plot; a small spread closes them.
    let spread = (k / 255.0 * 0.6).max(0.5);
    let mean = (rows * sub) as f32 / h as f32;
    const TALL: usize = 32;
    // Columns are stored one after another, so each thread owns its part of the plot.
    let mut hits = vec![0.0f32; wide * h * parts];
    hits.par_chunks_mut(h * parts * TALL).enumerate().for_each(|(chunk, hits)| {
        let cols = &columns[chunk * TALL * sub..((chunk + 1) * TALL * sub).min(columns.len())];
        for j in 0..rows {
            let src = frame.row((2 * j + 1) * fh / (2 * rows));
            for (i, x) in cols.iter().enumerate() {
                let p = src[*x];
                if p[3] <= 0.0 {
                    continue;
                }
                let c = if p[3] >= 1.0 { [p[0], p[1], p[2]] } else { straight(p) };
                let base = i / sub * h * parts;
                let values = if parade { c } else { [luma(c), 0.0, 0.0] };
                for (n, v) in values.iter().take(parts).enumerate() {
                    // `max` first, so that a broken number lands on 0.
                    let y = ((scale.high - v) * k - 0.5).max(0.0).min((h - 1) as f32);
                    let y0 = y as usize;
                    let f = y - y0 as f32;
                    hits[base + n * h + y0] += (1.0 - f) * p[3];
                    hits[base + n * h + (y0 + 1).min(h - 1)] += f * p[3];
                }
            }
        }
        if spread > 0.6 {
            let r = spread.ceil() as usize;
            let kernel: Vec<f32> = (0..=r).map(|i| (1.0 - i as f32 / (spread + 1.0)).max(0.0)).collect();
            let sum = kernel[0] + 2.0 * kernel[1..].iter().sum::<f32>();
            let mut copy = vec![0.0; h];
            for col in hits.chunks_exact_mut(h) {
                copy.copy_from_slice(col);
                for (y, o) in col.iter_mut().enumerate() {
                    *o = copy[y] * kernel[0] / sum;
                    for (i, k) in kernel.iter().enumerate().skip(1) {
                        *o += (if y >= i { copy[y - i] } else { 0.0 } + if y + i < h { copy[y + i] } else { 0.0 }) * k / sum;
                    }
                }
            }
        }
    });
    let colors: [[f32; 3]; 3] = if parade { [[1.0, 0.33, 0.30], [0.36, 0.92, 0.45], [0.38, 0.58, 1.0]] } else { [[0.80, 0.93, 0.86]; 3] };
    out.rows_mut().for_each(|(y, row)| {
        for n in 0..parts {
            let c = colors[n];
            let left = margin + n * (wide + gap);
            for (x, o) in row[left..left + wide].iter_mut().enumerate() {
                let hit = hits[(x * parts + n) * h + y];
                if hit > 0.0 {
                    add_trace(o, c, intensity(hit, mean));
                }
            }
        }
    });
}

/// Lays a glowing trace over what is there. The densest spots turn whiter.
#[inline]
fn add_trace(o: &mut Px, c: [f32; 3], i: f32) {
    let hot = ((i - 0.75) * 1.6).clamp(0.0, 0.4);
    let k = 1.0 - i;
    for n in 0..3 {
        o[n] = (c[n] + (1.0 - c[n]) * hot) * i + o[n] * k;
    }
    o[3] = i + o[3] * k;
}

/// Blue and red difference of a colour, by Rec.709.
#[inline]
fn chroma(c: [f32; 3]) -> [f32; 2] {
    let y = luma(c);
    [(c[2] - y) / 1.8556, (c[0] - y) / 1.5748]
}

/// Difference value at the rim of the vectorscope. Pure red, green and blue fit inside.
const RIM: f32 = 0.64;

/// Middle and radius of the round plot.
fn dial(w: usize, h: usize) -> ([f32; 2], f32) {
    ([w as f32 * 0.5, h as f32 * 0.5], (w.min(h) as f32 * 0.5 - 1.5).max(2.0))
}

fn vectorscope(out: &mut Frame, frame: &Frame) {
    let (w, h) = out.size();
    let ([cx, cy], r) = dial(w, h);
    let k = r / RIM;
    // Graticule: rim, cross, the line of skin tones and boxes for the colours of a 75 percent test card.
    let ring = |out: &mut Frame, radius: f32, a: f32| {
        let n = (radius * 8.0) as usize;
        let mut last = [cx + radius, cy];
        for i in 1..=n / 8 {
            let t = i as f32 / (n / 8) as f32 * std::f32::consts::TAU;
            let next = [cx + radius * t.cos(), cy - radius * t.sin()];
            line(out, last, next, INK, a);
            last = next;
        }
    };
    ring(out, r, 0.30);
    ring(out, r * 0.5, 0.10);
    line(out, [cx - r, cy], [cx + r, cy], INK, 0.14);
    line(out, [cx, cy - r], [cx, cy + r], INK, 0.14);
    let skin = 123f32.to_radians();
    line(out, [cx, cy], [cx + r * skin.cos(), cy - r * skin.sin()], [1.0, 0.72, 0.55], 0.60);
    let size = dot(out);
    for (name, c) in [
        ("R", [0.75, 0.0, 0.0]),
        ("Mg", [0.75, 0.0, 0.75]),
        ("B", [0.0, 0.0, 0.75]),
        ("Cy", [0.0, 0.75, 0.75]),
        ("G", [0.0, 0.75, 0.0]),
        ("Yl", [0.75, 0.75, 0.0]),
    ] {
        let [cb, cr] = chroma(c);
        let (x, y) = (cx + cb * k, cy - cr * k);
        let b = (r * 0.045).max(3.0);
        let tint = c.map(|v| 0.35 + v * 0.8);
        for (p, q) in [([x - b, y - b], [x + b, y - b]), ([x + b, y - b], [x + b, y + b]), ([x + b, y + b], [x - b, y + b]), ([x - b, y + b], [x - b, y - b])] {
            line(out, p, q, tint, 0.75);
        }
        if r > 60.0 {
            // Names sit outside the boxes, away from the middle.
            let far = (cb * cb + cr * cr).sqrt().max(1e-6);
            let (dx, dy) = (cb / far, -cr / far);
            let half = [(name.len() * 6 - 1) as f32 * 0.5 * size as f32, 3.5 * size as f32];
            let push = b + 4.0 + half[0].max(half[1]);
            text(out, name, (x + dx * push - half[0]) as i64, (y + dy * push - half[1]) as i64, size, tint, 0.85);
        }
    }
    let (fw, fh) = frame.size();
    let step = ((fw * fh) as f32 / SAMPLES as f32).sqrt().max(1.0);
    let (cols, rows) = ((fw as f32 / step) as usize, (fh as f32 / step) as usize);
    let (cols, rows) = (cols.clamp(1, fw), rows.clamp(1, fh));
    let side = (2.0 * r) as usize + 3;
    let origin = side as f32 * 0.5;
    let threads = rayon::current_num_threads().clamp(1, 8);
    let hits = (0..threads)
        .into_par_iter()
        .map(|t| {
            let mut hits = vec![0.0f32; side * side];
            for j in (t..rows).step_by(threads) {
                let src = frame.row(((j as f32 + 0.5) * fh as f32 / rows as f32) as usize);
                for i in 0..cols {
                    let p = src[((i as f32 + 0.5) * fw as f32 / cols as f32) as usize];
                    if p[3] <= 0.0 {
                        continue;
                    }
                    let [cb, cr] = chroma(if p[3] >= 1.0 { [p[0], p[1], p[2]] } else { straight(p) });
                    // Colours past the rim stay on it, so that they are not lost.
                    let far = (cb * cb + cr * cr).sqrt();
                    let m = if far > RIM { RIM / far } else { 1.0 } * k;
                    let (x, y) = (origin + cb * m - 0.5, origin - cr * m - 0.5);
                    let (x, y) = (x.max(0.0).min((side - 2) as f32), y.max(0.0).min((side - 2) as f32));
                    let (xi, yi) = (x as usize, y as usize);
                    let (fx, fy) = (x - xi as f32, y - yi as f32);
                    let n = yi * side + xi;
                    hits[n] += (1.0 - fx) * (1.0 - fy) * p[3];
                    hits[n + 1] += fx * (1.0 - fy) * p[3];
                    hits[n + side] += (1.0 - fx) * fy * p[3];
                    hits[n + side + 1] += fx * fy * p[3];
                }
            }
            hits
        })
        .reduce(Vec::new, |mut a, b| {
            if a.is_empty() {
                return b;
            }
            a.iter_mut().zip(&b).for_each(|(a, b)| *a += b);
            a
        });
    let mean = (cols * rows) as f32 / (side * side) as f32 * 3.0;
    let (ox, oy) = (cx - origin, cy - origin);
    out.rows_mut().for_each(|(y, row)| {
        let v = y as f32 - oy;
        if v < 0.0 || v >= side as f32 {
            return;
        }
        for (x, o) in row.iter_mut().enumerate() {
            let u = x as f32 - ox;
            if u < 0.0 || u >= side as f32 {
                continue;
            }
            // Plots of an odd size sit half a pixel off the grid, so read between the counts.
            let read = |i: usize, j: usize| if i < side && j < side { hits[j * side + i] } else { 0.0 };
            let (ui, vi) = (u as usize, v as usize);
            let (fu, fv) = (u - ui as f32, v - vi as f32);
            let hit = (read(ui, vi) * (1.0 - fu) + read(ui + 1, vi) * fu) * (1.0 - fv) + (read(ui, vi + 1) * (1.0 - fu) + read(ui + 1, vi + 1) * fu) * fv;
            if hit <= 0.0 {
                continue;
            }
            // The trace has the colour it stands for.
            let (cb, cr) = ((x as f32 + 0.5 - cx) / k, (cy - y as f32 - 0.5) / k);
            let (cb, cr) = (cb * 1.3, cr * 1.3);
            let c = [0.62 + 1.5748 * cr, 0.62 - 0.1873 * cb - 0.4681 * cr, 0.62 + 1.8556 * cb].map(|v| v.clamp(0.12, 1.0));
            add_trace(o, c, intensity(hit, mean));
        }
    });
}

fn histogram(out: &mut Frame, frame: &Frame) {
    let (w, h) = out.size();
    let scale = Scale::of(frame);
    let size = dot(out);
    let foot = if h >= 80 { 11 * size } else { 0 };
    let tall = h - foot;
    let (low, high) = (scale.low, scale.high);
    let x_of = |v: f32| (v - low) / (high - low) * w as f32;
    for (v, name) in &scale.marks {
        let x = x_of(*v);
        line(out, [x, 0.0], [x, tall as f32], INK, if *v == 0.0 || (*v - 1.0).abs() < 1e-4 { 0.30 } else { 0.14 });
        if foot > 0 {
            let half = (name.len() * 6 * size / 2) as i64;
            let left = (x as i64 - half).clamp(0, (w as i64 - 2 * half).max(0));
            text(out, name, left, (tall + 3 * size) as i64, size, INK, 0.62);
        }
    }
    line_h(out, 0, w as i64, tall as i64 - 1, 0.30);
    // One bin per level of an eight bit picture.
    let bins = ((high - low) * 255.0).round() as usize + 1;
    let step = (frame.pixels().len() / SAMPLES).max(1) | 1;
    let counts = frame
        .pixels()
        .par_chunks(1 << 16)
        .map(|c| {
            let mut n = vec![[0.0f32; 4]; bins];
            for p in c.iter().step_by(step).filter(|p| p[3] > 0.0) {
                let s = if p[3] >= 1.0 { [p[0], p[1], p[2]] } else { straight(*p) };
                for (i, v) in [s[0], s[1], s[2], luma(s)].into_iter().enumerate() {
                    n[(((v - low) * 255.0 + 0.5).max(0.0) as usize).min(bins - 1)][i] += p[3];
                }
            }
            n
        })
        .reduce(
            || vec![[0.0f32; 4]; bins],
            |mut a, b| {
                a.iter_mut().zip(&b).for_each(|(a, b)| (0..4).for_each(|i| a[i] += b[i]));
                a
            },
        );
    // Flat areas and clipped ends make single tall spikes. The scale follows the body of the curve and lets those run off the top.
    let mut tops: Vec<f32> = counts.iter().flat_map(|c| c[..3].iter().copied()).filter(|v| *v > 0.0).collect();
    if tops.is_empty() {
        return;
    }
    tops.sort_by(f32::total_cmp);
    let body = tops[(tops.len() * 97 / 100).min(tops.len() - 1)];
    let full = body.max(tops[tops.len() - 1] * 0.10) * 1.12;
    // Height of each curve at every column.
    let curve: Vec<[f32; 4]> = (0..w)
        .map(|x| {
            let b = (((x as f32 + 0.5) / w as f32 * (high - low)) * 255.0).clamp(0.0, (bins - 1) as f32);
            let i = b as usize;
            let f = b - i as f32;
            let (p, q) = (counts[i], counts[(i + 1).min(bins - 1)]);
            [0, 1, 2, 3].map(|c| ((p[c] + (q[c] - p[c]) * f) / full).min(1.0).powf(0.8) * (tall as f32 - 2.0))
        })
        .collect();
    let base = tall as f32 - 1.0;
    out.rows_mut().take(tall).for_each(|(y, row)| {
        for (x, o) in row.iter_mut().enumerate() {
            let up = base - y as f32;
            let fill = [0, 1, 2].map(|c| (curve[x][c] - up + 1.0).min(curve[x][c]).clamp(0.0, 1.0));
            let most = fill[0].max(fill[1]).max(fill[2]);
            if most > 0.0 {
                let c = [0.10 + 0.72 * fill[0], 0.10 + 0.66 * fill[1], 0.12 + 0.78 * fill[2]];
                let a = 0.78 * most;
                for i in 0..3 {
                    o[i] = c[i] * a + o[i] * (1.0 - a);
                }
                o[3] = a + o[3] * (1.0 - a);
            }
        }
    });
    // Brightness as a line on top, stepping up and down between neighbours.
    for x in 1..w {
        let (a, b) = (curve[x - 1][3], curve[x][3]);
        if a.max(b) < 0.5 {
            continue;
        }
        line(out, [x as f32 - 0.5, base - a + 0.5], [x as f32 + 0.5, base - b + 0.5], [0.95, 0.95, 0.95], 0.8);
    }
}

/// Numbers an agent can read: darkest, brightest and mean brightness, clipped share, mean saturation and colour cast.
///
/// Brightness runs from 0 to 1 at white, higher for highlights beyond white. The clipped shares count pixels at pure black, and pixels with
/// a channel at the limit. Saturation is the mean distance between the strongest and the weakest channel. Transparent areas do not count.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Reading {
    pub min: f32,
    pub max: f32,
    pub mean: f32,
    pub clipped_low: f32,
    pub clipped_high: f32,
    pub saturation: f32,
    pub mean_rgb: [f32; 3],
}

struct Tally {
    min: f32,
    max: f32,
    top: f32,
    weight: f64,
    sums: [f64; 5],
    low: f64,
    white: f64,
    peak: f64,
}

pub fn read(frame: &Frame) -> Reading {
    let peak = from_linear(PEAK_NITS / REFERENCE_NITS);
    let empty = || Tally { min: f32::MAX, max: f32::MIN, top: 0.0, weight: 0.0, sums: [0.0; 5], low: 0.0, white: 0.0, peak: 0.0 };
    let t = frame
        .pixels()
        .par_chunks(1 << 15)
        .map(|c| {
            let mut t = empty();
            // Short sums in f32, collected in f64, stay exact enough and fast.
            for c in c.chunks(1 << 10) {
                let (mut w, mut s) = (0.0f32, [0.0f32; 5]);
                let (mut low, mut white, mut over) = (0.0f32, 0.0f32, 0.0f32);
                for p in c {
                    let a = p[3];
                    if a < 0.004 || !(p[0] + p[1] + p[2]).is_finite() {
                        continue;
                    }
                    let k = 1.0 / a;
                    let c = [p[0] * k, p[1] * k, p[2] * k];
                    let y = luma(c);
                    let (hi, lo) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
                    t.min = t.min.min(y);
                    t.max = t.max.max(y);
                    t.top = t.top.max(hi);
                    w += a;
                    s[0] += p[0];
                    s[1] += p[1];
                    s[2] += p[2];
                    s[3] += y * a;
                    s[4] += (hi - lo) * a;
                    low += if hi <= 0.002 { a } else { 0.0 };
                    white += if hi >= 0.998 { a } else { 0.0 };
                    over += if hi >= peak * 0.998 { a } else { 0.0 };
                }
                t.weight += w as f64;
                (0..5).for_each(|i| t.sums[i] += s[i] as f64);
                t.low += low as f64;
                t.white += white as f64;
                t.peak += over as f64;
            }
            t
        })
        .reduce(empty, |a, b| Tally {
            min: a.min.min(b.min),
            max: a.max.max(b.max),
            top: a.top.max(b.top),
            weight: a.weight + b.weight,
            sums: std::array::from_fn(|i| a.sums[i] + b.sums[i]),
            low: a.low + b.low,
            white: a.white + b.white,
            peak: a.peak + b.peak,
        });
    if t.weight <= 0.0 {
        return Reading::default();
    }
    let part = |v: f64| (v / t.weight) as f32;
    // Highlights beyond white are not clipped until they reach the peak.
    let high = if t.top > HDR_FROM { t.peak } else { t.white };
    Reading {
        min: t.min,
        max: t.max,
        mean: part(t.sums[3]),
        clipped_low: part(t.low),
        clipped_high: part(high),
        saturation: part(t.sums[4]),
        mean_rgb: [part(t.sums[0]), part(t.sums[1]), part(t.sums[2])],
    }
}
