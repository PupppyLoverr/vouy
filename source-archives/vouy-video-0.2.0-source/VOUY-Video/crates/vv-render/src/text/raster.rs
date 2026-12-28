//! Vector paths to soft-edged masks, and masks to pixels.

use rayon::prelude::*;
use vv_frame::{Frame, Px};
use zeno::{Command, PathBuilder, Vector};

pub type Pt = [f32; 2];

/// Rows are handled in parallel above this many pixels.
const PARALLEL: usize = 1 << 15;

/// A 3x3 matrix, so units can turn in depth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat(pub [[f32; 3]; 3]);

impl Mat {
    pub const ID: Mat = Mat([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);

    pub fn shift(x: f32, y: f32) -> Mat {
        Mat([[1.0, 0.0, x], [0.0, 1.0, y], [0.0, 0.0, 1.0]])
    }

    pub fn scale(x: f32, y: f32) -> Mat {
        Mat([[x, 0.0, 0.0], [0.0, y, 0.0], [0.0, 0.0, 1.0]])
    }

    /// Clockwise on screen, in radians.
    pub fn turn(a: f32) -> Mat {
        let (s, c) = a.sin_cos();
        Mat([[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]])
    }

    pub fn skew(x: f32) -> Mat {
        Mat([[1.0, x, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]])
    }

    /// Turns about the x axis, seen from `eye` pixels away.
    pub fn tilt(a: f32, eye: f32) -> Mat {
        let (s, c) = a.sin_cos();
        Mat([[1.0, 0.0, 0.0], [0.0, c, 0.0], [0.0, s / eye, 1.0]])
    }

    /// `self` after `first`.
    pub fn after(self, first: Mat) -> Mat {
        let mut o = [[0.0; 3]; 3];
        for (r, row) in o.iter_mut().enumerate() {
            for (c, v) in row.iter_mut().enumerate() {
                *v = (0..3).map(|k| self.0[r][k] * first.0[k][c]).sum();
            }
        }
        Mat(o)
    }

    pub fn about(self, x: f32, y: f32) -> Mat {
        Mat::shift(x, y).after(self).after(Mat::shift(-x, -y))
    }

    #[inline]
    pub fn at(&self, p: Pt) -> Pt {
        let m = &self.0;
        let w = m[2][0] * p[0] + m[2][1] * p[1] + m[2][2];
        let k = if w > 1e-3 { 1.0 / w } else { 1e3 };
        [(m[0][0] * p[0] + m[0][1] * p[1] + m[0][2]) * k, (m[1][0] * p[0] + m[1][1] * p[1] + m[1][2]) * k]
    }

    pub fn inverse(&self) -> Option<Mat> {
        let m = &self.0;
        let c = |a: usize, b: usize, i: usize, j: usize| m[a][i] * m[b][j] - m[a][j] * m[b][i];
        let det = m[0][0] * c(1, 2, 1, 2) - m[0][1] * c(1, 2, 0, 2) + m[0][2] * c(1, 2, 0, 1);
        if det.abs() < 1e-12 {
            return None;
        }
        let k = 1.0 / det;
        Some(Mat([
            [c(1, 2, 1, 2) * k, -c(0, 2, 1, 2) * k, c(0, 1, 1, 2) * k],
            [-c(1, 2, 0, 2) * k, c(0, 2, 0, 2) * k, -c(0, 1, 0, 2) * k],
            [c(1, 2, 0, 1) * k, -c(0, 2, 0, 1) * k, c(0, 1, 0, 1) * k],
        ]))
    }

    /// How much lengths grow, on average.
    pub fn growth(&self) -> f32 {
        let m = &self.0;
        (m[0][0] * m[1][1] - m[0][1] * m[1][0]).abs().sqrt()
    }
}

pub fn v(p: Pt) -> Vector {
    Vector::new(p[0], p[1])
}

pub fn transform(path: &[Command], m: &Mat) -> Vec<Command> {
    let t = |p: &Vector| v(m.at([p.x, p.y]));
    path.iter()
        .map(|c| match c {
            Command::MoveTo(p) => Command::MoveTo(t(p)),
            Command::LineTo(p) => Command::LineTo(t(p)),
            Command::QuadTo(a, p) => Command::QuadTo(t(a), t(p)),
            Command::CurveTo(a, b, p) => Command::CurveTo(t(a), t(b), t(p)),
            Command::Close => Command::Close,
        })
        .collect()
}

/// Smallest box around the points of a path as x0, y0, x1, y1.
pub fn extent(path: &[Command]) -> [f32; 4] {
    let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    let mut add = |p: &Vector| b = [b[0].min(p.x), b[1].min(p.y), b[2].max(p.x), b[3].max(p.y)];
    for c in path {
        match c {
            Command::MoveTo(p) | Command::LineTo(p) => add(p),
            Command::QuadTo(a, p) => [a, p].into_iter().for_each(&mut add),
            Command::CurveTo(a, b, p) => [a, b, p].into_iter().for_each(&mut add),
            Command::Close => {}
        }
    }
    if b[0] > b[2] { [0.0; 4] } else { b }
}

/// Lines that follow a path closely. The flag says whether a line is closed.
pub fn flatten(path: &[Command], tolerance: f32) -> Vec<(Vec<Pt>, bool)> {
    let mut out: Vec<(Vec<Pt>, bool)> = vec![];
    let mut cur: Vec<Pt> = vec![];
    let end = |cur: &mut Vec<Pt>, closed: bool, out: &mut Vec<(Vec<Pt>, bool)>| {
        if cur.len() > 1 {
            out.push((std::mem::take(cur), closed));
        }
        cur.clear();
    };
    let steps = |bend: f32| ((bend / tolerance.max(1e-4)).sqrt().ceil() as usize).clamp(1, 200);
    for c in path {
        let last = cur.last().copied().unwrap_or([0.0; 2]);
        match c {
            Command::MoveTo(p) => {
                end(&mut cur, false, &mut out);
                cur.push([p.x, p.y]);
            }
            Command::LineTo(p) => cur.push([p.x, p.y]),
            Command::QuadTo(a, p) => {
                let n = steps(((last[0] - 2.0 * a.x + p.x).hypot(last[1] - 2.0 * a.y + p.y)) * 0.25);
                for i in 1..=n {
                    let t = i as f32 / n as f32;
                    let u = 1.0 - t;
                    let k = [u * u, 2.0 * u * t, t * t];
                    cur.push([last[0] * k[0] + a.x * k[1] + p.x * k[2], last[1] * k[0] + a.y * k[1] + p.y * k[2]]);
                }
            }
            Command::CurveTo(a, b, p) => {
                let d1 = (last[0] - 2.0 * a.x + b.x).hypot(last[1] - 2.0 * a.y + b.y);
                let d2 = (a.x - 2.0 * b.x + p.x).hypot(a.y - 2.0 * b.y + p.y);
                let n = steps(d1.max(d2) * 0.75);
                for i in 1..=n {
                    let t = i as f32 / n as f32;
                    let u = 1.0 - t;
                    let k = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
                    cur.push([last[0] * k[0] + a.x * k[1] + b.x * k[2] + p.x * k[3], last[1] * k[0] + a.y * k[1] + b.y * k[2] + p.y * k[3]]);
                }
            }
            Command::Close => {
                let first = cur.first().copied();
                end(&mut cur, true, &mut out);
                cur.extend(first);
            }
        }
    }
    end(&mut cur, false, &mut out);
    out
}

pub fn from_lines(lines: &[(Vec<Pt>, bool)]) -> Vec<Command> {
    let mut out = vec![];
    for (l, closed) in lines {
        for (i, p) in l.iter().enumerate() {
            out.push(if i == 0 { Command::MoveTo(v(*p)) } else { Command::LineTo(v(*p)) });
        }
        if *closed {
            out.push(Command::Close);
        }
    }
    out
}

fn length(l: &[Pt], closed: bool) -> f32 {
    let open: f32 = l.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
    match (l.first(), l.last()) {
        (Some(a), Some(b)) if closed => open + (a[0] - b[0]).hypot(a[1] - b[1]),
        _ => open,
    }
}

/// The part of a path between two shares of its whole length.
pub fn trim(path: &[Command], start: f32, end: f32) -> Vec<Command> {
    let (start, end) = (start.clamp(0.0, 1.0), end.clamp(0.0, 1.0));
    if start <= 0.0 && end >= 1.0 {
        return path.to_vec();
    }
    if end - start <= 1e-5 {
        return vec![];
    }
    let lines = flatten(path, 0.05);
    let total: f32 = lines.iter().map(|(l, c)| length(l, *c)).sum();
    let (from, to) = (start * total, end * total);
    let mut at = 0.0;
    let mut out = vec![];
    for (mut l, closed) in lines {
        let len = length(&l, closed);
        if at >= from - 1e-3 && at + len <= to + 1e-3 {
            out.push((l, closed));
            at += len;
            continue;
        }
        if closed {
            l.push(l[0]);
        }
        let mut part: Vec<Pt> = vec![];
        for w in l.windows(2) {
            let d = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
            if d > 0.0 && at + d > from && at < to {
                let (a, b) = (((from - at) / d).max(0.0), ((to - at) / d).min(1.0));
                let p = |t: f32| [w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t];
                if part.is_empty() {
                    part.push(p(a));
                }
                part.push(p(b));
            }
            at += d;
        }
        if part.len() > 1 {
            out.push((part, false));
        }
    }
    from_lines(&out)
}

pub fn rect(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Vec<Command> {
    let r = radius.min(w * 0.5).min(h * 0.5).max(0.0);
    let mut p: Vec<Command> = vec![];
    if r <= 1e-3 {
        p.move_to([x, y]).line_to([x + w, y]).line_to([x + w, y + h]).line_to([x, y + h]).close();
        return p;
    }
    // A quarter circle with cubic handles.
    let k = r * 0.447_715_24;
    let (x1, y1) = (x + w, y + h);
    p.move_to([x + r, y]).line_to([x1 - r, y]).curve_to([x1 - k, y], [x1, y + k], [x1, y + r]);
    p.line_to([x1, y1 - r]).curve_to([x1, y1 - k], [x1 - k, y1], [x1 - r, y1]);
    p.line_to([x + r, y1]).curve_to([x + k, y1], [x, y1 - k], [x, y1 - r]);
    p.line_to([x, y + r]).curve_to([x, y + k], [x + k, y], [x + r, y]).close();
    p
}

/// Starts at the top and runs clockwise.
pub fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32) -> Vec<Command> {
    let (kx, ky) = (rx * 0.552_284_75, ry * 0.552_284_75);
    let mut p: Vec<Command> = vec![];
    p.move_to([cx, cy - ry]).curve_to([cx + kx, cy - ry], [cx + rx, cy - ky], [cx + rx, cy]);
    p.curve_to([cx + rx, cy + ky], [cx + kx, cy + ry], [cx, cy + ry]).curve_to([cx - kx, cy + ry], [cx - rx, cy + ky], [cx - rx, cy]);
    p.curve_to([cx - rx, cy - ky], [cx - kx, cy - ry], [cx, cy - ry]).close();
    p
}

/// Part of a circle from `a0` to `a1` radians, clockwise from the right.
pub fn arc(cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> Vec<Command> {
    let n = (((a1 - a0).abs() / std::f32::consts::FRAC_PI_4).ceil() as usize).max(1);
    let step = (a1 - a0) / n as f32;
    let k = 4.0 / 3.0 * (step / 4.0).tan() * r;
    let mut p: Vec<Command> = vec![];
    let at = |a: f32| [cx + a.cos() * r, cy + a.sin() * r];
    p.move_to(at(a0));
    for i in 0..n {
        let (a, b) = (a0 + step * i as f32, a0 + step * (i + 1) as f32);
        let (p0, p1) = (at(a), at(b));
        p.curve_to([p0[0] - a.sin() * k, p0[1] + a.cos() * k], [p1[0] + b.sin() * k, p1[1] - b.cos() * k], p1);
    }
    p
}

pub fn polygon(points: &[Pt]) -> Vec<Command> {
    from_lines(&[(points.to_vec(), true)])
}

#[derive(Clone, Copy, Debug)]
pub struct Pen {
    pub width: f32,
    pub join: zeno::Join,
    pub cap: zeno::Cap,
    pub dash: f32,
}

impl Pen {
    pub fn round(width: f32) -> Pen {
        Pen { width, join: zeno::Join::Round, cap: zeno::Cap::Round, dash: 0.0 }
    }

    pub fn sharp(width: f32) -> Pen {
        Pen { width, join: zeno::Join::Miter, cap: zeno::Cap::Butt, dash: 0.0 }
    }
}

/// The outline of a drawn line.
pub fn stroke(path: &[Command], pen: Pen) -> Vec<Command> {
    let mut s = zeno::Stroke::new(pen.width);
    s.join(pen.join).cap(pen.cap).miter_limit(4.0);
    let dashes = [pen.dash, pen.dash * if pen.cap == zeno::Cap::Round { 1.0 } else { 0.7 } + if pen.cap == zeno::Cap::Round { pen.width } else { 0.0 }];
    if pen.dash > 0.0 {
        s.dash(&dashes, 0.0);
    }
    let mut out: Vec<Command> = vec![];
    zeno::apply(path, s, None, &mut out);
    out
}

/// Whole pixels as x0, y0, x1, y1.
pub type Clip = [i32; 4];

/// Coverage from 0 to 1 over a box of pixels.
#[derive(Clone, Debug, Default)]
pub struct Mask {
    pub x: i32,
    pub y: i32,
    pub w: usize,
    pub h: usize,
    pub a: Vec<f32>,
}

impl Mask {
    pub fn empty(x: i32, y: i32, w: usize, h: usize) -> Mask {
        Mask { x, y, w, h, a: vec![0.0; w * h] }
    }

    pub fn is_empty(&self) -> bool {
        self.a.is_empty()
    }

    /// Exact area coverage of a filled path. Overlapping parts join.
    pub fn fill(path: &[Command], clip: Clip) -> Mask {
        let b = extent(path);
        let x0 = (b[0].floor().max(clip[0] as f32 - 1.0) as i32).max(clip[0]);
        let y0 = (b[1].floor().max(clip[1] as f32 - 1.0) as i32).max(clip[1]);
        let x1 = (b[2].ceil().min(clip[2] as f32 + 1.0) as i32).min(clip[2]);
        let y1 = (b[3].ceil().min(clip[3] as f32 + 1.0) as i32).min(clip[3]);
        if x1 <= x0 || y1 <= y0 || !b.iter().all(|v| v.is_finite()) {
            return Mask::default();
        }
        let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let mut acc = Accumulator { w: w + 2, h, a: vec![0.0; (w + 2) * h] };
        let o = [x0 as f32, y0 as f32];
        for (l, _) in flatten(path, 0.03) {
            let mut last = *l.last().unwrap();
            for p in &l {
                acc.line([last[0] - o[0], last[1] - o[1]], [p[0] - o[0], p[1] - o[1]]);
                last = *p;
            }
        }
        let mut a = vec![0.0f32; w * h];
        let sum = |(row, src): (&mut [f32], &[f32])| {
            let mut s = 0.0;
            for (o, d) in row.iter_mut().zip(src) {
                s += d;
                let c = s.abs();
                *o = if c < 2e-3 { 0.0 } else { c.min(1.0) };
            }
        };
        if w * h > PARALLEL {
            a.par_chunks_mut(w).zip(acc.a.par_chunks(w + 2)).for_each(sum);
        } else {
            a.chunks_mut(w).zip(acc.a.chunks(w + 2)).for_each(sum);
        }
        Mask { x: x0, y: y0, w, h, a }
    }

    pub fn stroke(path: &[Command], pen: Pen, clip: Clip) -> Mask {
        Mask::fill(&stroke(path, pen), clip)
    }

    #[inline]
    pub fn at(&self, x: i32, y: i32) -> f32 {
        let (x, y) = (x - self.x, y - self.y);
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 { 0.0 } else { self.a[y as usize * self.w + x as usize] }
    }

    pub fn row(&self, y: usize) -> &[f32] {
        &self.a[y * self.w..(y + 1) * self.w]
    }

    /// Adds another mask, joining soft edges.
    pub fn join(&mut self, o: &Mask, k: f32) {
        let x0 = o.x.max(self.x);
        let x1 = (o.x + o.w as i32).min(self.x + self.w as i32);
        if x1 <= x0 {
            return;
        }
        for y in o.y.max(self.y)..(o.y + o.h as i32).min(self.y + self.h as i32) {
            let s = &o.a[(y - o.y) as usize * o.w + (x0 - o.x) as usize..][..(x1 - x0) as usize];
            let d = &mut self.a[(y - self.y) as usize * self.w + (x0 - self.x) as usize..][..(x1 - x0) as usize];
            for (d, s) in d.iter_mut().zip(s) {
                *d += s * k * (1.0 - *d);
            }
        }
    }

    /// Changes every value with the one of another mask at the same place.
    pub fn weigh(&mut self, o: &Mask, f: impl Fn(f32, f32) -> f32 + Sync) {
        let (x, y, w) = (self.x, self.y, self.w);
        if w == 0 {
            return;
        }
        let from = (o.x - x).clamp(0, w as i32) as usize;
        let to = (o.x + o.w as i32 - x).clamp(from as i32, w as i32) as usize;
        self.a.par_chunks_mut(w).with_min_len(32).enumerate().for_each(|(i, row)| {
            let j = y + i as i32 - o.y;
            if j < 0 || j >= o.h as i32 || to == from {
                row.iter_mut().for_each(|a| *a = f(*a, 0.0));
                return;
            }
            let other = &o.row(j as usize)[(x + from as i32 - o.x) as usize..][..to - from];
            row[..from].iter_mut().for_each(|a| *a = f(*a, 0.0));
            row[from..to].iter_mut().zip(other).for_each(|(a, b)| *a = f(*a, *b));
            row[to..].iter_mut().for_each(|a| *a = f(*a, 0.0));
        });
    }

    /// Keeps what lies between two heights, with soft edges for fractions of a pixel.
    pub fn keep_rows(&mut self, top: f32, bottom: f32) {
        for y in 0..self.h {
            let c = (self.y + y as i32) as f32;
            let k = (bottom.min(c + 1.0) - top.max(c)).clamp(0.0, 1.0);
            if k < 1.0 {
                self.a[y * self.w..(y + 1) * self.w].iter_mut().for_each(|v| *v *= k);
            }
        }
    }

    /// A Gaussian blur. The mask grows to hold it, up to `clip`.
    pub fn blurred(&self, sigma: f32, clip: Clip) -> Mask {
        if sigma < 0.05 || self.is_empty() {
            return self.clone();
        }
        let r = (sigma * 3.0).ceil() as i32 + 1;
        let x0 = (self.x - r).max(clip[0].min(self.x));
        let y0 = (self.y - r).max(clip[1].min(self.y));
        let x1 = (self.x + self.w as i32 + r).min(clip[2].max(self.x + self.w as i32));
        let y1 = (self.y + self.h as i32 + r).min(clip[3].max(self.y + self.h as i32));
        // Wide blurs run on a smaller copy, which looks the same.
        let step = if sigma >= 30.0 {
            8
        } else if sigma >= 13.0 {
            4
        } else if sigma >= 6.0 {
            2
        } else {
            1usize
        };
        let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
        if step == 1 {
            let mut m = Mask::empty(x0, y0, w, h);
            m.copy(self);
            blur_plane(&mut m.a, w, h, sigma);
            return m;
        }
        let (sw, sh) = (w.div_ceil(step) + 2, h.div_ceil(step) + 2);
        let mut small = vec![0.0f32; sw * sh];
        let k = 1.0 / (step * step) as f32;
        for y in 0..self.h {
            let sy = (self.y + y as i32 - y0) as usize / step + 1;
            let row = &mut small[sy * sw..(sy + 1) * sw];
            let ox = (self.x - x0) as usize;
            for (x, a) in self.row(y).iter().enumerate() {
                row[(ox + x) / step + 1] += a * k;
            }
        }
        blur_plane(&mut small, sw, sh, sigma / step as f32);
        let mut m = Mask::empty(x0, y0, w, h);
        let inv = 1.0 / step as f32;
        let up = |(y, row): (usize, &mut [f32])| {
            let fy = (y as f32 + 0.5) * inv + 0.5;
            let iy = fy as usize;
            let ty = fy - iy as f32;
            let (a, b) = (&small[iy * sw..(iy + 1) * sw], &small[(iy + 1).min(sh - 1) * sw..][..sw]);
            for (x, o) in row.iter_mut().enumerate() {
                let fx = (x as f32 + 0.5) * inv + 0.5;
                let ix = fx as usize;
                let tx = fx - ix as f32;
                let jx = (ix + 1).min(sw - 1);
                let (p, q) = (a[ix] + (a[jx] - a[ix]) * tx, b[ix] + (b[jx] - b[ix]) * tx);
                *o = p + (q - p) * ty;
            }
        };
        if w * h > PARALLEL {
            m.a.par_chunks_mut(w).enumerate().for_each(up);
        } else {
            m.a.chunks_mut(w).enumerate().for_each(up);
        }
        m
    }

    fn copy(&mut self, o: &Mask) {
        for y in 0..o.h {
            let (dy, dx) = ((o.y - self.y) as usize + y, (o.x - self.x) as usize);
            self.a[dy * self.w + dx..][..o.w].copy_from_slice(o.row(y));
        }
    }
}

struct Accumulator {
    w: usize,
    h: usize,
    a: Vec<f32>,
}

impl Accumulator {
    /// Signed area to the right of a line, spread over the pixels it crosses.
    fn line(&mut self, a: Pt, b: Pt) {
        if a[1] == b[1] {
            return;
        }
        let (dir, p, q) = if a[1] < b[1] { (1.0, a, b) } else { (-1.0, b, a) };
        let h = self.h as f32;
        if q[1] <= 0.0 || p[1] >= h {
            return;
        }
        let dxdy = (q[0] - p[0]) / (q[1] - p[1]);
        let (y0, y1) = (p[1].max(0.0), q[1].min(h));
        let mut x = p[0] + (y0 - p[1]) * dxdy;
        let max = (self.w - 2) as f32;
        for y in y0 as usize..(y1.ceil() as usize).min(self.h) {
            let row = &mut self.a[y * self.w..(y + 1) * self.w];
            let dy = (y as f32 + 1.0).min(y1) - (y as f32).max(y0);
            let next = x + dxdy * dy;
            let d = dy * dir;
            let (l, r) = if x < next { (x, next) } else { (next, x) };
            x = next;
            if r <= 0.0 {
                row[0] += d;
                continue;
            }
            if l >= max {
                continue;
            }
            if l < 0.0 || r > max {
                // Part of the line is outside. Split it so the inside part keeps its slope.
                let span = (r - l).max(1e-9);
                let left = ((0.0 - l) / span).clamp(0.0, 1.0);
                let right = ((r - max) / span).clamp(0.0, 1.0);
                row[0] += d * left;
                let inside = d * (1.0 - left - right);
                spread(row, l.max(0.0), r.min(max), inside);
                continue;
            }
            spread(row, l, r, d);
        }
    }
}

#[inline]
fn spread(row: &mut [f32], l: f32, r: f32, d: f32) {
    let lf = l.floor();
    let li = lf as usize;
    let rc = r.ceil();
    let ri = rc as usize;
    if ri <= li + 1 {
        let m = 0.5 * (l + r) - lf;
        row[li] += d * (1.0 - m);
        row[li + 1] += d * m;
        return;
    }
    let s = 1.0 / (r - l);
    let lx = l - lf;
    let a0 = 0.5 * s * (1.0 - lx) * (1.0 - lx);
    let rx = r - rc + 1.0;
    let am = 0.5 * s * rx * rx;
    row[li] += d * a0;
    if ri == li + 2 {
        row[li + 1] += d * (1.0 - a0 - am);
    } else {
        let a1 = s * (1.5 - lx);
        row[li + 1] += d * (a1 - a0);
        for v in &mut row[li + 2..ri - 1] {
            *v += d * s;
        }
        let a2 = a1 + (ri - li - 3) as f32 * s;
        row[ri - 1] += d * (1.0 - a2 - am);
    }
    row[ri] += d * am;
}

/// Three box passes each way. The box width is not limited to whole pixels, so an animated blur does not step.
fn blur_plane(a: &mut Vec<f32>, w: usize, h: usize, sigma: f32) {
    let width = (4.0 * sigma * sigma + 1.0).sqrt();
    let r = (width - 1.0) * 0.5;
    let rows = |a: &mut [f32], w: usize| {
        let pass = |tmp: &mut Vec<f32>, row: &mut [f32]| {
            for _ in 0..3 {
                tmp.clear();
                tmp.extend_from_slice(row);
                box_row(tmp, row, r);
            }
        };
        if a.len() > PARALLEL {
            a.par_chunks_mut(w).with_min_len(16).for_each_init(Vec::new, pass);
        } else {
            let mut t = vec![];
            a.chunks_mut(w).for_each(|row| pass(&mut t, row));
        }
    };
    rows(a, w);
    let mut t = transpose(a, w, h);
    rows(&mut t, h);
    *a = transpose(&t, h, w);
}

fn box_row(src: &[f32], dst: &mut [f32], r: f32) {
    let n = src.len() as i64;
    let (ri, f) = (r.floor() as i64, r.fract());
    let k = 1.0 / (2.0 * r + 1.0);
    let get = |i: i64| if i < 0 || i >= n { 0.0 } else { src[i as usize] };
    let mut sum: f32 = (-ri..=ri).map(get).sum();
    for (i, o) in dst.iter_mut().enumerate() {
        let i = i as i64;
        *o = ((sum + f * (get(i - ri - 1) + get(i + ri + 1))) * k).max(0.0);
        sum += get(i + ri + 1) - get(i - ri);
    }
}

fn transpose(a: &[f32], w: usize, h: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; w * h];
    let run = |(bx, block): (usize, &mut [f32])| {
        for y0 in (0..h).step_by(16) {
            for (i, col) in block.chunks_mut(h).enumerate() {
                let x = bx * 16 + i;
                for y in y0..(y0 + 16).min(h) {
                    col[y] = a[y * w + x];
                }
            }
        }
    };
    if w * h > PARALLEL {
        out.par_chunks_mut(h * 16).enumerate().for_each(run);
    } else {
        out.chunks_mut(h * 16).enumerate().for_each(run);
    }
    out
}

/// What fills a mask.
#[derive(Clone, Debug)]
pub enum Paint {
    /// Premultiplied.
    Flat(Px),
    /// Colours along a direction, where `t = x * dx + y * dy + c` runs from 0 to 1.
    Ramp { colors: std::sync::Arc<Vec<Px>>, dx: f32, dy: f32, c: f32 },
    /// One colour left of an edge and another right of it, with a soft change of `soft` pixels.
    Split { x: f32, soft: f32, left: Px, right: Px },
}

impl Paint {
    pub fn flat(c: [f32; 4]) -> Paint {
        Paint::Flat(vv_frame::premultiply([c[0], c[1], c[2]], c[3]))
    }

    #[inline]
    pub fn at(&self, x: f32, y: f32) -> Px {
        match self {
            Paint::Flat(c) => *c,
            Paint::Ramp { colors, dx, dy, c } => lookup(colors, x * dx + y * dy + c),
            Paint::Split { x: e, soft, left, right } => {
                let t = ((x - e) / soft.max(1e-3) + 0.5).clamp(0.0, 1.0);
                mix(*left, *right, t)
            }
        }
    }
}

#[inline]
pub fn mix(a: Px, b: Px, t: f32) -> Px {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, a[3] + (b[3] - a[3]) * t]
}

#[inline]
pub fn lookup(colors: &[Px], t: f32) -> Px {
    let f = t.clamp(0.0, 1.0) * (colors.len() - 1) as f32;
    let i = (f as usize).min(colors.len() - 2);
    mix(colors[i], colors[i + 1], f - i as f32)
}

#[inline]
pub fn blend(dst: &mut Px, src: Px, k: f32) {
    let q = 1.0 - src[3] * k;
    *dst = [src[0] * k + dst[0] * q, src[1] * k + dst[1] * q, src[2] * k + dst[2] * q, src[3] * k + dst[3] * q];
}

/// Paints a mask on a picture whose top left pixel is at `origin`.
pub fn paint_at(f: &mut Frame, origin: [i32; 2], m: &Mask, paint: &Paint, opacity: f32) {
    let (fw, fh) = (f.width() as i32, f.height() as i32);
    let (x0, y0) = ((m.x - origin[0]).max(0), (m.y - origin[1]).max(0));
    let (x1, y1) = ((m.x - origin[0] + m.w as i32).min(fw), (m.y - origin[1] + m.h as i32).min(fh));
    if x1 <= x0 || y1 <= y0 || opacity <= 0.0 {
        return;
    }
    let w = fw as usize;
    let run = |(i, row): (usize, &mut [Px])| {
        let y = y0 + i as i32 + origin[1];
        let src = &m.row((y - m.y) as usize)[(x0 + origin[0] - m.x) as usize..][..(x1 - x0) as usize];
        let dst = &mut row[x0 as usize..x1 as usize];
        if let Paint::Flat(c) = paint {
            for (d, a) in dst.iter_mut().zip(src) {
                if *a > 0.0 {
                    blend(d, *c, a * opacity);
                }
            }
            return;
        }
        for (j, (d, a)) in dst.iter_mut().zip(src).enumerate() {
            if *a > 0.0 {
                blend(d, paint.at((x0 + origin[0] + j as i32) as f32 + 0.5, y as f32 + 0.5), a * opacity);
            }
        }
    };
    let rows = &mut f.pixels_mut()[y0 as usize * w..y1 as usize * w];
    if (x1 - x0) as usize * (y1 - y0) as usize > PARALLEL {
        rows.par_chunks_mut(w).enumerate().for_each(run);
    } else {
        rows.chunks_mut(w).enumerate().for_each(run);
    }
}

pub fn paint(f: &mut Frame, m: &Mask, paint: &Paint, opacity: f32) {
    paint_at(f, [0, 0], m, paint, opacity);
}

pub fn whole(f: &Frame) -> Clip {
    [0, 0, f.width() as i32, f.height() as i32]
}

pub fn fill_path(f: &mut Frame, path: &[Command], p: &Paint, opacity: f32) {
    let m = Mask::fill(path, whole(f));
    paint(f, &m, p, opacity);
}

pub fn stroke_path(f: &mut Frame, path: &[Command], pen: Pen, p: &Paint, opacity: f32) {
    fill_path(f, &stroke(path, pen), p, opacity);
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLIP: Clip = [0, 0, 200, 200];

    fn area(m: &Mask) -> f32 {
        m.a.iter().sum()
    }

    #[test]
    fn fills_have_exact_area() {
        assert!((area(&Mask::fill(&rect(10.25, 10.5, 50.5, 20.25, 0.0), CLIP)) - 50.5 * 20.25).abs() < 0.1);
        assert!((area(&Mask::fill(&ellipse(100.0, 100.0, 60.0, 40.0), CLIP)) - std::f32::consts::PI * 2400.0).abs() < 7.0);
        // Outside parts are cut without leaking in.
        assert!((area(&Mask::fill(&rect(-50.0, -50.0, 100.0, 100.0, 0.0), CLIP)) - 2500.0).abs() < 0.5);
        assert!((area(&Mask::fill(&polygon(&[[150.0, 100.0], [250.0, 50.0], [250.0, 150.0]]), CLIP)) - 1250.0).abs() < 1.0);
        assert!((area(&Mask::fill(&polygon(&[[50.0, 100.0], [-50.0, 50.0], [-50.0, 150.0]]), CLIP)) - 1250.0).abs() < 1.0);
    }

    #[test]
    fn blur_keeps_weight_and_grows_smoothly() {
        let m = Mask::fill(&rect(80.0, 80.0, 40.0, 40.0, 0.0), CLIP);
        for s in [0.4, 3.0, 11.0, 26.0] {
            let b = m.blurred(s, [-400, -400, 600, 600]);
            assert!((area(&b) - 1600.0).abs() < 16.0, "{s} {}", area(&b));
        }
        let c = |s: f32| m.blurred(s, CLIP).at(100, 100);
        assert!((c(9.99) - c(10.01)).abs() < 0.01 && (c(23.9) - c(24.1)).abs() < 0.01);
    }

    #[test]
    fn trims_by_length() {
        let p = rect(0.0, 0.0, 100.0, 50.0, 0.0);
        let half = flatten(&trim(&p, 0.0, 0.5), 0.1);
        assert_eq!(half[0].0.last().unwrap(), &[100.0, 50.0]);
        assert!(trim(&p, 0.4, 0.4).is_empty());
        let mid = flatten(&trim(&p, 0.25, 0.5), 0.1);
        assert!((mid[0].0[0][0] - 75.0).abs() < 1e-2);
    }

    #[test]
    fn matrices_invert() {
        let m = Mat::shift(20.0, -5.0).after(Mat::tilt(0.7, 500.0)).after(Mat::turn(0.4)).after(Mat::scale(2.0, 0.5));
        let q = m.inverse().unwrap().at(m.at([12.0, -7.0]));
        assert!((q[0] - 12.0).abs() < 1e-2 && (q[1] + 7.0).abs() < 1e-2);
    }
}
