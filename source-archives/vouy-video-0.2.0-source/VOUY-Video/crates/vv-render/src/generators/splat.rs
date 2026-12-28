//! Many small soft shapes, drawn in bands on all cores.

use super::backgrounds::Flow;
use crate::text::raster::blend;
use crate::text::{rnd, smooth};
use rayon::prelude::*;
use std::sync::LazyLock;
use vv_frame::{Frame, Px};

#[derive(Clone, Copy, Debug)]
pub enum Shape {
    /// `soft` is the share of the radius that fades out.
    Disc { soft: f32 },
    /// A line back to an earlier place, thinner and dimmer at the tail.
    Streak { dx: f32, dy: f32, soft: f32 },
    /// A sheet of paper: cosine and sine of its turn, height over width, and light on it.
    Sheet { cos: f32, sin: f32, ratio: f32 },
    /// A thin shell with two highlights.
    Bubble,
    /// Four long points and a bright middle.
    Glint { cos: f32, sin: f32 },
    /// A cloud with a ragged edge, lit from above. Turned by a small angle.
    Puff { seed: u32, cos: f32, sin: f32 },
}

#[derive(Clone, Copy, Debug)]
pub struct Dot {
    pub x: f32,
    pub y: f32,
    /// Pixels.
    pub r: f32,
    /// Premultiplied.
    pub color: Px,
    pub shape: Shape,
}

const BAND: usize = 24;

impl Dot {
    fn reach(&self) -> [f32; 4] {
        let r = match self.shape {
            Shape::Glint { .. } => self.r * 4.0,
            Shape::Sheet { .. } => self.r * 1.5,
            _ => self.r,
        } + 1.5;
        let mut b = [self.x - r, self.y - r, self.x + r, self.y + r];
        if let Shape::Streak { dx, dy, .. } = self.shape {
            b = [b[0].min(b[0] + dx), b[1].min(b[1] + dy), b[2].max(b[2] + dx), b[3].max(b[3] + dy)];
        }
        b
    }
}

pub fn draw(f: &mut Frame, dots: &[Dot], add: bool) {
    let (w, h) = f.size();
    let mut bands: Vec<Vec<u32>> = vec![vec![]; h.div_ceil(BAND)];
    for (i, d) in dots.iter().enumerate() {
        let b = d.reach();
        if !b.iter().all(|v| v.is_finite()) || b[2] <= 0.0 || b[3] <= 0.0 || b[0] >= w as f32 || b[1] >= h as f32 || d.color[3] <= 0.0015 {
            continue;
        }
        let last = (b[3].min(h as f32 - 1.0) as usize / BAND).min(bands.len() - 1);
        for band in &mut bands[b[1].max(0.0) as usize / BAND..=last] {
            band.push(i as u32);
        }
    }
    f.pixels_mut().par_chunks_mut(w * BAND).zip(bands).enumerate().for_each(|(n, (px, list))| {
        for i in list {
            one(px, w, n * BAND, &dots[i as usize], add);
        }
    });
}

#[inline]
fn put(d: &mut Px, c: Px, a: f32, add: bool) {
    if add {
        // Light adds up. The lower alpha lets the picture below shine through.
        for i in 0..3 {
            d[i] += c[i] * a;
        }
        d[3] += c[3] * a * 0.7 * (1.0 - d[3]);
    } else {
        blend(d, c, a);
    }
}

fn one(px: &mut [Px], w: usize, top: usize, d: &Dot, add: bool) {
    let b = d.reach();
    let rows = px.len() / w;
    let (y0, y1) = ((b[1].floor() as i64 - top as i64).max(0) as usize, ((b[3].ceil() as i64 - top as i64).max(0) as usize).min(rows));
    let (x0, x1) = (b[0].floor().max(0.0) as usize, (b[2].ceil().max(0.0) as usize).min(w));
    let mut each = |f: &mut dyn FnMut(f32, f32) -> f32| {
        for y in y0..y1 {
            let dy = (top + y) as f32 + 0.5 - d.y;
            for (x, p) in px[y * w + x0..y * w + x1.max(x0)].iter_mut().enumerate() {
                let a = f((x0 + x) as f32 + 0.5 - d.x, dy);
                if a > 0.002 {
                    put(p, d.color, a.min(1.0), add);
                }
            }
        }
    };
    // Shapes under a pixel keep their size and get fainter, so small previews match.
    let r = d.r.max(0.55);
    let faint = (d.r / r).powi(2);
    match d.shape {
        Shape::Disc { soft } => {
            let edge = 1.0 / (r * soft + 1.0);
            let far = (r + 0.5) * (r + 0.5);
            each(&mut |x, y| {
                let q = x * x + y * y;
                if q >= far { 0.0 } else { smooth((r + 0.5 - q.sqrt()) * edge) * faint }
            });
        }
        Shape::Streak { dx, dy, soft } => {
            let len2 = (dx * dx + dy * dy).max(1e-6);
            let faint = d.r / r;
            each(&mut |x, y| {
                let t = ((x * dx + y * dy) / len2).clamp(0.0, 1.0);
                let q = (x - dx * t).hypot(y - dy * t);
                let rr = r * (1.0 - 0.75 * t);
                let edge = rr * soft + 1.0;
                ((rr + 0.5 - q) / edge).clamp(0.0, 1.0) * (1.0 - t).powf(1.3) * faint
            });
        }
        Shape::Sheet { cos, sin, ratio } => {
            let hh = (r * ratio.abs()).max(0.3);
            each(&mut |x, y| {
                let (u, v) = ((x * cos + y * sin).abs(), (y * cos - x * sin).abs());
                (r + 0.5 - u).clamp(0.0, 1.0) * (hh + 0.5 - v).clamp(0.0, 1.0).min(2.0 * hh) * faint
            });
        }
        Shape::Bubble => {
            each(&mut |x, y| {
                let q = x.hypot(y) / r;
                if q > 1.0 + 1.0 / r {
                    return 0.0;
                }
                let cut = ((1.0 - q) * r + 0.5).clamp(0.0, 1.0);
                let shell = q.powi(6) * 0.75 + 0.05;
                let (u, v) = (x / r, y / r);
                // A window reflection at the top left and a small one opposite.
                let shine = smooth(1.0 - ((u + 0.42).hypot(v + 0.45) / 0.24)) * 0.9 + smooth(1.0 - ((u - 0.45).hypot(v - 0.48) / 0.16)) * 0.35;
                (shell + shine) * cut * faint
            });
        }
        Shape::Glint { cos, sin } => {
            let long = r * 4.0;
            each(&mut |x, y| {
                let (u, v) = ((x * cos + y * sin).abs(), (y * cos - x * sin).abs());
                let ray = |a: f32, b: f32| {
                    let t = (1.0 - a / long).max(0.0);
                    let wide = (r * 0.28 * t * t).max(0.35);
                    t * t * (1.0 - b / (wide + 0.7)).max(0.0)
                };
                let core = (1.0 - (x * x + y * y) / (r * r * 1.4)).max(0.0);
                (ray(u, v) + ray(v, u) + core * core) * faint
            });
        }
        Shape::Puff { seed, cos, sin } => {
            let cloud = &CLOUDS[(seed % CLOUDS.len() as u32) as usize];
            let k = CLOUD as f32 * 0.5 / r;
            let (cos, sin) = (cos * k, sin * k);
            let flip = if seed >> 8 & 1 == 0 { 1.0 } else { -1.0 };
            for y in y0..y1 {
                let dy = (top + y) as f32 + 0.5 - d.y;
                for (x, p) in px[y * w + x0..y * w + x1.max(x0)].iter_mut().enumerate() {
                    let dx = ((x0 + x) as f32 + 0.5 - d.x) * flip;
                    let (u, v) = (dx * cos + dy * sin + CLOUD as f32 * 0.5, dy * cos - dx * sin + CLOUD as f32 * 0.5);
                    if u < 0.0 || v < 0.0 || u >= CLOUD as f32 - 1.0 || v >= CLOUD as f32 - 1.0 {
                        continue;
                    }
                    let (i, j) = (u as usize, v as usize);
                    let (fu, fv) = (u - i as f32, v - j as f32);
                    let (a, b) = (&cloud[j * CLOUD + i..][..2], &cloud[(j + 1) * CLOUD + i..][..2]);
                    let mix = |n: usize| {
                        let (p, q) = (a[0][n] + (a[1][n] - a[0][n]) * fu, b[0][n] + (b[1][n] - b[0][n]) * fu);
                        p + (q - p) * fv
                    };
                    let thick = mix(0);
                    if thick > 0.002 {
                        let light = mix(1);
                        put(p, [d.color[0] * light, d.color[1] * light, d.color[2] * light, d.color[3]], thick, add);
                    }
                }
            }
        }
    }
}

const CLOUD: usize = 112;

/// How thick and how bright each point of a few clouds is.
static CLOUDS: LazyLock<Vec<Vec<[f32; 2]>>> = LazyLock::new(|| (0..12).into_par_iter().map(cloud).collect());

fn cloud(n: u32) -> Vec<[f32; 2]> {
    let layers: [Flow; 5] = std::array::from_fn(|i| Flow::new(n * 77 + i as u32, rnd(n, i as u32, 4) * 9.0));
    let bend = Flow::new(n * 91 + 7, 0.0);
    // Some room around it, so slopes at the edge are known too.
    const PAD: usize = 4;
    let (size, half) = (CLOUD + 2 * PAD, CLOUD as f32 * 0.5);
    let at = |i: usize| (i as f32 + 0.5 - PAD as f32) / half - 1.0;
    let mut thick = vec![0.0f32; size * size];
    for (y, row) in thick.chunks_mut(size).enumerate() {
        let u: Vec<f32> = (0..size).map(at).collect();
        let (mut a, mut b): (Vec<f32>, Vec<f32>) = u.iter().map(|u| (u * 1.7, at(y) * 1.7)).unzip();
        let (bx, by): (Vec<f32>, Vec<f32>) = u.iter().map(|u| (u * 1.5, at(y) * 1.5)).unzip();
        bend.add(&bx, &by, 0.35, &mut a);
        bend.add(&by, &bx, 0.35, &mut b);
        let (mut n, mut k) = (vec![0.0f32; size], 0.62);
        for l in &layers {
            let mut v = vec![0.0f32; size];
            l.add(&a, &b, 1.0, &mut v);
            // Folded noise makes round lumps instead of streaks.
            n.iter_mut().zip(&v).for_each(|(n, v)| *n += k * (1.0 - 2.4 * v.abs()));
            a.iter_mut().for_each(|a| *a = *a * 1.9 + 3.1);
            b.iter_mut().for_each(|b| *b = *b * 1.9 - 1.7);
            k *= 0.52;
        }
        for ((o, u), n) in row.iter_mut().zip(&u).zip(&n) {
            let body = smooth((1.0 - u.hypot(at(y))) * 1.25);
            *o = body * smooth((body * 1.25 + n * 0.5 - 0.35) * 0.95);
        }
    }
    (0..CLOUD * CLOUD)
        .map(|i| {
            let c = (i / CLOUD + PAD) * size + i % CLOUD + PAD;
            let slope = (thick[c + PAD * size + 1] - thick[c - PAD * size - 1]) * 1.1;
            [thick[c], (0.92 + slope).clamp(0.55, 1.3)]
        })
        .collect()
}
