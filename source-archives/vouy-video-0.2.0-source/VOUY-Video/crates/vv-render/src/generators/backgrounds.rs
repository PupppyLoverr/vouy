//! Pictures that fill the frame.

use super::Canvas;
use super::splat::{self, Dot, Shape};
use crate::text::draw::{from_lab, mix_lab, ramp, to_lab};
use crate::text::{fast, low, rnd, smooth};
use rayon::prelude::*;
use std::f32::consts::{PI, TAU};
use vv_frame::{Frame, Px};

/// Half of one step in 8 bits. Two of these added up hide the edges between steps.
const STEP: f32 = 0.5 / 255.0;

/// A random value from -1 to 1 with most near 0, for one pixel of a row.
#[inline(always)]
fn grain(row: u32, x: usize) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ row;
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 13)).wrapping_mul(0x297A_2D39);
    h ^= h >> 16;
    ((h & 0xFFFF) as i32 + (h >> 16) as i32) as f32 * (1.0 / 65535.0) - 1.0
}

fn grain_row(seed: u32, y: usize) -> u32 {
    let h = (y as u32 ^ seed.rotate_left(16)).wrapping_mul(0x85EB_CA77);
    (h ^ (h >> 14)).wrapping_mul(0xC2B2_AE3D)
}

#[inline(always)]
fn dither(p: Px, n: f32) -> Px {
    let n = n * p[3];
    [p[0] + n, p[1] + n, p[2] + n, p[3]]
}

fast! {
    /// Colours a row from places in a table, with noise that hides its steps.
    fn tint(out: &mut [Px], t: &[f32], table: &[Px], seed: u32) {
        let last = (table.len() - 1) as f32;
        let most = table.len() - 2;
        for (x, (o, t)) in out.iter_mut().zip(t).enumerate() {
            let f = t.clamp(0.0, 1.0) * last;
            let i = (f as i32 as usize).min(most);
            let k = f - i as f32;
            let (a, b) = (&table[i], &table[i + 1]);
            let n = grain(seed, x) * STEP;
            *o = dither([a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k, a[3] + (b[3] - a[3]) * k], n);
        }
    }
}

fast! {
    fn radial_row(t: &mut [f32], cx: f32, dy: f32, inv: f32) {
        for (x, o) in t.iter_mut().enumerate() {
            let dx = x as i32 as f32 + 0.5 - cx;
            *o = (dx * dx + dy * dy).sqrt() * inv;
        }
    }
}

fast! {
    fn conic_row(t: &mut [f32], cx: f32, dy: f32, from: f32) {
        for (x, o) in t.iter_mut().enumerate() {
            let v = turn(dy, x as i32 as f32 + 0.5 - cx) - from;
            *o = v - low(v) as f32;
        }
    }
}

pub fn solid(c: &Canvas) -> Frame {
    let k = c.color("color");
    Frame::filled(c.w, c.h, vv_frame::premultiply([k[0], k[1], k[2]], k[3]))
}

pub fn gradient(c: &Canvas) -> Frame {
    let (a, b, d) = (c.color("color"), c.color("color2"), c.color("color3"));
    let three = d[3] > 0.0 || c.is_set("color3");
    let shape = c.text("shape");
    let spread = c.num("spread").max(0.01);
    let mut stops = if three { vec![(0.0, a), (0.5, b), (1.0, d)] } else { vec![(0.0, a), (1.0, b)] };
    if shape == "conic" {
        // Ends where it starts, so there is no seam.
        stops = if three { vec![(0.0, a), (1.0 / 3.0, b), (2.0 / 3.0, d), (1.0, a)] } else { vec![(0.0, a), (0.5, b), (1.0, a)] };
        if spread < 1.0 {
            stops = stops
                .windows(2)
                .flat_map(|s| {
                    let (m, r) = ((s[0].0 + s[1].0) * 0.5, (s[1].0 - s[0].0) * 0.5 * spread);
                    [(s[0].0, s[0].1), (m - r, s[0].1), (m + r, s[1].1)]
                })
                .chain([(1.0, a)])
                .collect();
        }
    }
    let table = ramp(&stops, 2049);
    let (w, h) = (c.w as f32, c.h as f32);
    let p = c.point("center");
    let (cx, cy) = (p[0] * w, p[1] * h);
    let angle = c.num("angle").to_radians();
    let (sin, cos) = angle.sin_cos();
    let mut f = Frame::raw(c.w, c.h);
    f.rows_mut().for_each_init(
        || vec![0.0f32; c.w],
        |t, (y, row)| {
            let dy = y as f32 + 0.5 - cy;
            match shape.as_str() {
                "radial" => radial_row(t, cx, dy, 1.0 / (w.hypot(h) * 0.5 * spread)),
                "conic" => conic_row(t, cx, dy, angle / TAU),
                _ => {
                    let len = ((w * cos).abs() + (h * sin).abs()).max(1.0) * spread;
                    let (kx, k0) = (cos / len, dy * sin / len + 0.5 - cx * cos / len);
                    t.iter_mut().enumerate().for_each(|(x, o)| *o = (x as f32 + 0.5) * kx + k0);
                }
            }
            tint(row, t, &table, grain_row(7, y));
        },
    );
    f
}

/// atan2 as a share of a full turn, good to a thousandth of a degree or so.
#[inline(always)]
fn turn(y: f32, x: f32) -> f32 {
    let (a, b) = (x.abs(), y.abs());
    let t = a.min(b) / a.max(b).max(1e-9);
    let s = t * t;
    let mut r =
        ((((((-0.004_054_058 * s + 0.021_861_23) * s - 0.055_909_886) * s + 0.096_420_04) * s - 0.139_085_33) * s + 0.199_465_36) * s - 0.333_298_56) * s * t
            + t;
    if b > a {
        r = PI * 0.5 - r;
    }
    if x < 0.0 {
        r = PI - r;
    }
    r = if y < 0.0 { -r } else { r };
    r / TAU
}

/// Smooth noise whose small slopes turn over time, so it flows instead of sliding.
pub(super) struct Flow {
    seed: u32,
    /// Whole turns that a slope of speed 1 has made.
    turns: f32,
}

impl Flow {
    pub fn new(seed: u32, t: f32) -> Flow {
        Flow { seed: seed.wrapping_mul(0xC2B2_AE3D), turns: t / TAU }
    }

    /// Adds a row of values from about -1 to 1.
    pub fn add(&self, x: &[f32], y: &[f32], gain: f32, out: &mut [f32]) {
        flow_row(self.turns, self.seed, x, y, gain * 1.45, out);
    }
}

/// Sine of a number of whole turns, for -0.5 to 0.75. Good to a thousandth.
#[inline(always)]
fn wave(x: f32) -> f32 {
    let x = x - (x > 0.5) as i32 as f32;
    let y = x * (8.0 - 16.0 * x.abs());
    y * (0.775 + 0.225 * y.abs())
}

fast! {
    fn flow_row(turns: f32, seed: u32, xs: &[f32], ys: &[f32], gain: f32, out: &mut [f32]) {
        // One plain loop without branches, which compiles to eight points at a time.
        let n = out.len();
        let (xs, ys) = (&xs[..n], &ys[..n]);
        for k in 0..n {
            let (i, j) = (low(xs[k]), low(ys[k]));
            let (fx, fy) = (xs[k] - i as f32, ys[k] - j as f32);
            let corner = |ox: i32, oy: i32| {
                let v = (i.wrapping_add(ox) as u32).wrapping_mul(0x9E37_79B1).wrapping_add((j.wrapping_add(oy) as u32).wrapping_mul(0x85EB_CA77)).wrapping_add(seed);
                let v = (v ^ (v >> 15)).wrapping_mul(0x2C1B_3C6D);
                let v = (v ^ (v >> 13)).wrapping_mul(0x297A_2D39);
                // Half of the slopes turn the other way, each at its own speed.
                let speed = (0.55 + (v & 255) as i32 as f32 * (0.9 / 255.0)) * 1i32.wrapping_sub(((v >> 7) & 2) as i32) as f32;
                let a = (v >> 9) as i32 as f32 * (1.0 / 8_388_608.0) + turns * speed;
                let a = a - low(a) as f32 - 0.5;
                wave(a + 0.25) * (fx - ox as f32) + wave(a) * (fy - oy as f32)
            };
            let u = fx * fx * fx * (fx * (fx * 6.0 - 15.0) + 10.0);
            let v = fy * fy * fy * (fy * (fy * 6.0 - 15.0) + 10.0);
            let (a, b, c, d) = (corner(0, 0), corner(1, 0), corner(0, 1), corner(1, 1));
            let (p, q) = (a + (b - a) * u, c + (d - c) * u);
            out[k] += (p + (q - p) * v) * gain;
        }
    }
}

/// Cubic weights that keep slopes and bends smooth.
fn weights(t: f32) -> [f32; 4] {
    let (t2, t3) = (t * t, t * t * t);
    [(1.0 - 3.0 * t + 3.0 * t2 - t3) / 6.0, (4.0 - 6.0 * t2 + 3.0 * t3) / 6.0, (1.0 + 3.0 * t + 3.0 * t2 - 3.0 * t3) / 6.0, t3 / 6.0]
}

/// A small grid of values that grows to a full picture without visible corners.
pub(super) struct Coarse {
    pub step: f32,
    pub w: usize,
    pub h: usize,
    /// First cell and weights for every column.
    columns: Vec<(u32, [f32; 4])>,
}

impl Coarse {
    pub fn new(w: usize, h: usize, step: f32) -> Coarse {
        let grid = |full: usize| (full as f32 / step).ceil() as usize + 4;
        let columns = (0..w).map(|x| Self::near(x, step)).collect();
        Coarse { step, w: grid(w), h: grid(h), columns }
    }

    fn near(x: usize, step: f32) -> (u32, [f32; 4]) {
        let p = (x as f32 + 0.5) / step + 1.0;
        (p as u32 - 1, weights(p - p.floor()))
    }

    /// Middle of a cell in full pixels.
    pub fn middle(&self, i: usize) -> f32 {
        (i as f32 - 1.0) * self.step
    }

    fn rows<'a, T>(&self, small: &'a [T], y: usize) -> ([&'a [T]; 4], [f32; 4]) {
        let (j, k) = Self::near(y, self.step);
        (std::array::from_fn(|n| &small[(j as usize + n) * self.w..][..self.w]), k)
    }

    pub fn pixels(&self, small: &[Px], y: usize, line: &mut Vec<Px>, out: &mut [Px]) {
        let (r, k) = self.rows(small, y);
        line.resize(self.w, [0.0; 4]);
        join_rows(r.map(|r| r.as_flattened()), k, line.as_flattened_mut());
        grow_pixels(line, &self.columns, out);
    }

    fn values(&self, small: &[f32], y: usize, line: &mut Vec<f32>, out: &mut [f32]) {
        let (r, k) = self.rows(small, y);
        line.resize(self.w, 0.0);
        join_rows(r, k, line);
        grow_values(line, &self.columns, out);
    }
}

fast! {
    fn join_rows(r: [&[f32]; 4], k: [f32; 4], out: &mut [f32]) {
        let n = out.len();
        let (a, b, c, d) = (&r[0][..n], &r[1][..n], &r[2][..n], &r[3][..n]);
        for x in 0..n {
            out[x] = a[x] * k[0] + b[x] * k[1] + c[x] * k[2] + d[x] * k[3];
        }
    }
}

fast! {
    fn grow_pixels(line: &[Px], columns: &[(u32, [f32; 4])], out: &mut [Px]) {
        for (o, (j, k)) in out.iter_mut().zip(columns) {
            let p: &[Px; 4] = line[*j as usize..][..4].try_into().unwrap();
            let mut v = [0.0f32; 4];
            for n in 0..4 {
                for i in 0..4 {
                    v[i] += p[n][i] * k[n];
                }
            }
            *o = v;
        }
    }
}

fast! {
    fn grow_values(line: &[f32], columns: &[(u32, [f32; 4])], out: &mut [f32]) {
        for (o, (j, k)) in out.iter_mut().zip(columns) {
            let p: &[f32; 4] = line[*j as usize..][..4].try_into().unwrap();
            *o = p[0] * k[0] + p[1] * k[1] + p[2] * k[2] + p[3] * k[3];
        }
    }
}

fast! {
    /// Film grain. Dark and bright parts carry less of it.
    fn film(row: &mut [Px], seed: u32, amount: f32) {
        for (x, o) in row.iter_mut().enumerate() {
            let l = o[1].clamp(0.0, 1.0);
            let q = dither(*o, grain(seed, x) * (STEP + amount * (0.35 + 2.6 * l * (1.0 - l))));
            *o = [q[0].max(0.0), q[1].max(0.0), q[2].max(0.0), q[3]];
        }
    }
}

pub fn mesh(c: &Canvas) -> Frame {
    let labs = ["color", "color2", "color3", "color4"].map(|k| to_lab(c.color(k)));
    let strong = labs.map(|l| l[1].hypot(l[2]));
    let seed = c.seed();
    let t = c.cx.seconds as f32 * c.num("speed");
    let zoom = c.num("scale").max(0.05) * 1.05;
    let h = c.h as f32;
    let grid = Coarse::new(c.w, c.h, (h / 90.0 / zoom.max(1.0)).max(1.0));
    let bend = [Flow::new(seed, t * 0.9), Flow::new(seed ^ 0xA1, t * 0.8), Flow::new(seed ^ 0xB2, t * 1.1), Flow::new(seed ^ 0xC3, t)];
    let fields: [Flow; 3] = std::array::from_fn(|i| Flow::new(seed.wrapping_add(31 * (i as u32 + 1)), t * (0.7 + 0.2 * i as f32)));
    let n = grid.w;
    let mut small = vec![[0.0f32; 4]; n * grid.h];
    small.par_chunks_mut(n).enumerate().for_each(|(y, row)| {
        let y = (grid.middle(y) - c.mid[1]) / h * zoom;
        let x: Vec<f32> = (0..n).map(|x| (grid.middle(x) - c.mid[0]) / h * zoom).collect();
        // One smooth field over places that were moved, scaled and shifted.
        let field = |f: &Flow, xs: &[f32], ys: &[f32], k: f32, ox: f32, oy: f32| {
            let (a, b): (Vec<f32>, Vec<f32>) = xs.iter().zip(ys).map(|(x, y)| (x * k + ox, y * k + oy)).unzip();
            let mut o = vec![0.0; n];
            f.add(&a, &b, 1.0, &mut o);
            o
        };
        let moved = |v: &[f32], by: &[f32], k: f32| -> Vec<f32> { v.iter().zip(by).map(|(v, b)| v + k * b).collect() };
        // Space is folded twice, which pulls the colours into long soft bands.
        let ys = vec![y; n];
        let ax = moved(&x, &field(&bend[0], &x, &ys, 0.9, 3.1, t * 0.13), 0.42);
        let ay = moved(&ys, &field(&bend[1], &x, &ys, 0.9, -7.7, 1.9), 0.42);
        let px = moved(&ax, &field(&bend[2], &ax, &ay, 1.6, 0.0, 5.2), 0.3);
        let py = moved(&ay, &field(&bend[3], &ax, &ay, 1.6, 9.4, -t * 0.1), 0.3);
        let f = [(0, 0.95, 0.4), (1, 1.05, 11.3), (2, 1.15, 23.9)].map(|(i, k, o): (usize, f32, f32)| field(&fields[i], &px, &py, k, o, -o * 0.7));
        for (i, o) in row.iter_mut().enumerate() {
            let (mut col, mut pure) = (labs[3], strong[3]);
            for (j, t) in [f[0][i] + 0.6, f[1][i] * 1.35 + 0.34, f[2][i] * 1.35 + 0.28].into_iter().enumerate() {
                let t = smooth(t);
                (col, pure) = (mix_lab(col, labs[j], t), pure + (strong[j] - pure) * t);
            }
            // Opposite colours meet in grey. Some of their strength is put back.
            let left = col[1].hypot(col[2]);
            let lift = (0.9 * pure / left.max(1e-4)).clamp(1.0, 1.7);
            (col[1], col[2]) = (col[1] * lift, col[2] * lift);
            // The folds catch a little light.
            let fold = (ax[i] - x[i]) * 0.8 + (py[i] - ay[i]) * 1.3;
            col[0] += fold * 0.16 * col[0].min(1.0);
            *o = from_lab(col);
        }
    });
    // The grain changes with every frame. Smaller previews show less of it, as a shrunk export would.
    let amount = c.num("grain") / 100.0 * 0.55 * c.k.clamp(0.35, 1.0);
    let tick = seed ^ (c.cx.frame.round() as i64 as u32).wrapping_mul(2_654_435);
    let mut f = Frame::raw(c.w, c.h);
    f.rows_mut().for_each_init(Vec::new, |line, (y, row)| {
        grid.pixels(&small, y, line, row);
        film(row, grain_row(tick, y), amount);
    });
    f
}

pub fn noise(c: &Canvas) -> Frame {
    let (scale, warp, contrast) = (c.num("scale").max(0.05), c.num("warp"), c.num("contrast"));
    let detail = c.num("detail").clamp(1.0, 9.0);
    let seed = c.seed();
    let t = c.cx.seconds as f32 * c.num("speed");
    let h = c.h as f32;
    // Steps smaller than a pixel only add flicker.
    let cell = h / scale;
    let detail = detail.min((cell / 1.6).max(1.0).log2() + 1.0).max(1.0);
    let count = detail.ceil() as usize;
    // The finest layers are so faint that half the pixels are enough for them.
    let least = (h / if c.cx.draft { 270.0 } else { 540.0 }).max(1.0);
    let grid = Coarse::new(c.w, c.h, (cell / 2f32.powf(detail - 1.0) / 4.0).clamp(least, 10.0f32.max(least)));
    let layers: Vec<Flow> = (0..count).map(|i| Flow::new(seed.wrapping_add(i as u32 * 101), t * (0.8 + 0.45 * i as f32))).collect();
    let bends: Vec<Flow> = (0..4).map(|i| Flow::new(seed.wrapping_add(5000 + i * 37), t * (0.5 + 0.2 * i as f32))).collect();
    let n = grid.w;
    let all = (0..count).map(|o| 0.52f32.powi(2 * o as i32) * (detail - o as f32).min(1.0)).sum::<f32>().sqrt();
    let mut small = vec![0.0f32; n * grid.h];
    small.par_chunks_mut(n).enumerate().for_each(|(row, out)| {
        let y0 = (grid.middle(row) - c.mid[1]) / h * scale + t * 0.12;
        let mut x: Vec<f32> = (0..n).map(|x| (grid.middle(x) - c.mid[0]) / h * scale).collect();
        let mut y = vec![y0; n];
        if warp > 0.0 {
            let (mut qx, mut qy) = (vec![0.0; n], vec![0.0; n]);
            for (q, from, ox, oy) in [(&mut qx, 0, 1.7, 0.0), (&mut qy, 2, -9.2, 5.1)] {
                let mut a: Vec<f32> = x.iter().map(|x| x * 0.55 + ox).collect();
                let mut b: Vec<f32> = y.iter().map(|y| y * 0.55 + oy).collect();
                bends[from].add(&a, &b, warp * 1.15, q);
                a.iter_mut().for_each(|v| *v = *v * 2.03 + 4.7);
                b.iter_mut().for_each(|v| *v = *v * 2.03 - 1.3);
                bends[from + 1].add(&a, &b, warp * 0.48, q);
            }
            x.iter_mut().zip(&qx).for_each(|(v, q)| *v += q);
            y.iter_mut().zip(&qy).for_each(|(v, q)| *v += q);
        }
        out.fill(0.5);
        let mut amp = 0.66 * contrast / all;
        for (o, l) in layers.iter().enumerate() {
            l.add(&x, &y, amp * (detail - o as f32).min(1.0), out);
            amp *= 0.52;
            // Each layer is turned a little, so no grid shows.
            for (x, y) in x.iter_mut().zip(&mut y) {
                (*x, *y) = (*x * 1.616 + *y * 1.216 + 17.3, *y * 1.616 - *x * 1.216 - 5.9);
            }
        }
    });
    let table = ramp(&[(0.0, c.color("color")), (1.0, c.color("color2"))], 1025);
    let mut f = Frame::raw(c.w, c.h);
    f.rows_mut().for_each_init(
        || (vec![], vec![0.0f32; c.w]),
        |(line, t), (y, row)| {
            grid.values(&small, y, line, t);
            t.iter_mut().for_each(|v| *v = smooth(*v));
            tint(row, t, &table, grain_row(3, y));
        },
    );
    f
}

/// How much of a pixel `w` wide a repeating line covers. Lines sit on whole numbers and are `duty` wide.
#[inline(always)]
fn stripes(x: f32, duty: f32, w: f32) -> f32 {
    let total = |v: f32| {
        let v = v + duty * 0.5;
        let whole = low(v) as f32;
        whole * duty + (v - whole).min(duty)
    };
    ((total(x + w * 0.5) - total(x - w * 0.5)) / w.max(1e-6)).clamp(0.0, 1.0)
}

#[derive(Clone, Copy)]
struct Floor {
    ox: f32,
    cell: f32,
    duty: f32,
    k: f32,
    du: f32,
    /// Rows below the horizon.
    d: f32,
    /// The line that runs along this row.
    cross: f32,
    fade: f32,
    half: f32,
}

fast! {
    fn floor_row(row: &mut [Px], line: Px, back: Px, v: Floor) {
        for (x, o) in row.iter_mut().enumerate() {
            let at = x as i32 as f32 + 0.5;
            let u = (at - v.ox) / v.cell;
            // Lines that lean over reach across more pixels in one row.
            let a = stripes(u, v.duty, v.du + u.abs() / v.d) * v.k;
            let side = (at - v.half) / v.half;
            let a = (a + v.cross - a * v.cross) * v.fade * (1.0 - 0.45 * side * side);
            let q = 1.0 - line[3] * a;
            *o = [line[0] * a + back[0] * q, line[1] * a + back[1] * q, line[2] * a + back[2] * q, line[3] * a + back[3] * q];
        }
    }
}

pub fn grid(c: &Canvas) -> Frame {
    let (color, back) = (c.color("color"), c.color("background"));
    let line = vv_frame::premultiply([color[0], color[1], color[2]], color[3]);
    let back = vv_frame::premultiply([back[0], back[1], back[2]], back[3]);
    let size = c.num("size").max(1.0) * c.k;
    let width = c.num("width") * c.k;
    let offset = c.point("offset").map(|v| v * c.k);
    let run = (c.cx.seconds * c.num("speed") as f64).rem_euclid(4096.0) as f32;
    let style = c.text("style");
    let mut f = Frame::raw(c.w, c.h);
    let ink = |a: f32| {
        let q = 1.0 - line[3] * a;
        [line[0] * a + back[0] * q, line[1] * a + back[1] * q, line[2] * a + back[2] * q, line[3] * a + back[3] * q]
    };
    // Flat grids sit on the middle of the frame, with a line through it.
    let (ox, oy) = (c.mid[0] + offset[0], c.mid[1] + offset[1]);
    match style.as_str() {
        "dots" => {
            let r = width.max(0.4);
            let faint = (width / r).powi(2);
            f.rows_mut().for_each(|(y, row)| {
                let v = (y as f32 + 0.5 - oy) / size - run;
                let dy = (v - v.round()) * size;
                for (x, o) in row.iter_mut().enumerate() {
                    let u = (x as f32 + 0.5 - ox) / size - run;
                    let dx = (u - u.round()) * size;
                    *o = ink((r + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0) * faint);
                }
            });
        }
        "perspective" => {
            let horizon = oy;
            let (w, h) = (c.w as f32, c.h as f32);
            // A cell at the bottom edge is a few times the spacing wide.
            let near = (h - horizon).max(h * 0.1);
            let wide = size * 2.6;
            let depth = 1.35 * wide;
            let half = w * 0.5;
            f.rows_mut().for_each(|(y, row)| {
                let d = y as f32 + 0.5 - horizon;
                if d < 0.25 {
                    row.fill(back);
                    return;
                }
                let z = near / d;
                let cell = wide / z;
                // The far lines would only shimmer, so they melt into a haze.
                let fade = smooth(d / near * 2.6);
                // Lines keep at least most of a pixel and fade instead of breaking up.
                let across = |pixels: f32| {
                    let duty = (width * 1.6 / wide).min(0.9);
                    let least = (0.9 * pixels).min(1.0);
                    (duty.max(least), (duty / duty.max(least)).powf(0.6))
                };
                let (du, dv) = (1.0 / cell, near * near / (d * d) / depth);
                let row_line = {
                    let (duty, k) = across(dv);
                    let v = near * z / depth + run;
                    stripes(v, duty, dv) * k
                };
                let (duty, k) = across(du);
                floor_row(row, line, back, Floor { ox, cell, duty, k, du, d, cross: row_line, fade, half });
            });
        }
        _ => {
            let duty = (width / size).min(1.0);
            let across: Vec<f32> = (0..c.w).map(|x| stripes((x as f32 + 0.5 - ox) / size - run, duty, 1.0 / size)).collect();
            f.rows_mut().for_each(|(y, row)| {
                let b = stripes((y as f32 + 0.5 - oy) / size - run, duty, 1.0 / size);
                for (o, a) in row.iter_mut().zip(&across) {
                    *o = ink(a + b - a * b);
                }
            });
        }
    }
    f
}

pub fn starfield(c: &Canvas) -> Frame {
    let (color, back) = (c.color("color"), c.color("background"));
    let mut f = Frame::filled(c.w, c.h, vv_frame::premultiply([back[0], back[1], back[2]], back[3]));
    let (count, size, streak) = (c.num("count").round() as u32, c.num("size") * c.k, c.num("streak"));
    let seed = c.seed();
    let t = c.cx.seconds;
    let speed = c.num("speed") as f64 * 0.35;
    let (w, h) = (c.w as f32, c.h as f32);
    let fps = c.cx.fps.max(1.0);
    let blur = streak as f64 * 1.6 / fps.min(30.0);
    // About a third of all stars are in view at any time.
    let dots: Vec<Dot> = (0..count * 3)
        .into_par_iter()
        .filter_map(|i| {
            let life = rnd(seed, i, 1) as f64 + t * speed;
            let round = life.floor();
            let z = 1.0 - (life - round) as f32;
            let key = seed.wrapping_add((round as i64 as u32).wrapping_mul(7919));
            let (x, y) = (rnd(key, i, 2) - 0.5, rnd(key, i, 3) - 0.5);
            let at = |z: f32| [c.mid[0] + x * w / z.max(0.012), c.mid[1] + y * h / z.max(0.012)];
            let p = at(z);
            let big = rnd(seed, i, 4);
            let near = 1.0 - z;
            let r = size * (0.5 + 0.6 * big.powi(3) + 1.7 * big.powi(18)) * (0.7 + 1.5 * near * near);
            let q = at(z + (blur * speed) as f32);
            let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
            let reach = dx.hypot(dy) + r + 2.0;
            if p[0] < -reach || p[1] < -reach || p[0] > w + reach || p[1] > h + reach {
                return None;
            }
            let twinkle = 1.0 - 0.3 * rnd(seed, i, 6) * (0.5 + 0.5 * (t as f32 * (1.5 + 3.0 * rnd(seed, i, 7)) + 40.0 * big).sin());
            // New stars come up slowly and leave before they reach the eye.
            let shown = if speed == 0.0 { 1.0 } else { smooth(near / 0.14) * smooth(z / 0.05) };
            let a = color[3] * shown * twinkle * (0.5 + 0.5 * big) * (0.7 + 0.3 * near);
            // A few are warmer or cooler.
            let tint = (rnd(seed, i, 5) - 0.5) * 0.26;
            let rgb = [color[0] * (1.0 + tint.min(0.0)), color[1] * (1.0 - tint.abs() * 0.35), color[2] * (1.0 - tint.max(0.0))];
            let shape = if streak > 0.0 && dx.hypot(dy) > 0.75 { Shape::Streak { dx, dy, soft: 0.6 } } else { Shape::Disc { soft: 0.75 } };
            Some(Dot { x: p[0], y: p[1], r: r * 1.25, color: vv_frame::premultiply(rgb, a), shape })
        })
        .collect();
    splat::draw(&mut f, &dots, true);
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns() {
        for i in 0..360 {
            let a = (i as f32 - 179.5).to_radians();
            assert!((turn(a.sin(), a.cos()) * TAU - a).abs() < 2e-5, "{i}");
        }
    }

    #[test]
    fn stripes_keep_their_share() {
        // The mean over one cell is the width of the line at any pixel size.
        for w in [0.01, 0.2, 0.9] {
            let mean = (0..1000).map(|i| stripes(i as f32 / 1000.0 + 3.0, 0.1, w)).sum::<f32>() / 1000.0;
            assert!((mean - 0.1).abs() < 2e-3, "{w} {mean}");
        }
    }

    #[test]
    fn noise_is_even() {
        let f = Flow::new(4, 1.3);
        let (x, y): (Vec<f32>, Vec<f32>) = (0..20000).map(|i| ((i % 200) as f32 * 0.173, (i / 200) as f32 * 0.191)).unzip();
        let mut v = vec![0.0; x.len()];
        f.add(&x, &y, 1.0, &mut v);
        let mean = v.iter().sum::<f32>() / v.len() as f32;
        let peak = v.iter().fold(0.0f32, |a, b| a.max(b.abs()));
        assert!(mean.abs() < 0.05 && (0.6..1.3).contains(&peak), "{mean} {peak}");
    }
}
