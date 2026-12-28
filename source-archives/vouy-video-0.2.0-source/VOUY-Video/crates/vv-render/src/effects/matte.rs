//! Work on edges: shrink, grow, distance, refine and colour fill.

use super::blur::{Grow, gauss, shrink};
use super::simd::V;
use super::util::*;
use rayon::prelude::*;
use vv_frame::{Frame, Px};

fn transpose(p: &Plane) -> Plane {
    let mut out = Plane::raw(p.h, p.w);
    let (w, h) = (p.w, p.h);
    let src = p.flat();
    out.flat_mut().par_chunks_mut(h * 32).enumerate().for_each(|(b, strip)| {
        for y0 in (0..h).step_by(32) {
            for (i, row) in strip.chunks_mut(h).enumerate() {
                let x = b * 32 + i;
                for y in y0..(y0 + 32).min(h) {
                    row[y] = src[y * w + x];
                }
            }
        }
    });
    out
}

const FAR: f32 = 1e6;

/// Distance in pixels from each pixel to the shape in `alpha`, 0 inside. Soft edges place the border between pixels.
pub fn distance(alpha: &Plane) -> Plane {
    let mut near = Plane::raw(alpha.w, alpha.h);
    near.lines().for_each(|(y, row)| {
        for (o, a) in row.iter_mut().zip(alpha.line(y)) {
            *o = if *a >= 0.5 {
                0.0
            } else if *a > 0.004 {
                0.5 - a
            } else {
                FAR
            };
        }
        for x in 1..row.len() {
            row[x] = row[x].min(row[x - 1] + 1.0);
        }
        for x in (0..row.len() - 1).rev() {
            row[x] = row[x].min(row[x + 1] + 1.0);
        }
    });
    let mut t = transpose(&near);
    drop(near);
    let n = t.w;
    t.lines().for_each_init(
        || (vec![0usize; n], vec![0.0f32; n + 1], vec![0.0f32; n]),
        |(at, from, f), (_, row)| {
            f.iter_mut().zip(row.iter()).for_each(|(f, v)| *f = v * v);
            // Lower edge of a row of parabolas, one per pixel (Felzenszwalb and Huttenlocher).
            let mut k = 0;
            let mut any = false;
            for q in 0..n {
                if row[q] >= FAR * 0.5 {
                    continue;
                }
                if !any {
                    any = true;
                    at[0] = q;
                    from[0] = f32::NEG_INFINITY;
                    from[1] = f32::INFINITY;
                    continue;
                }
                loop {
                    let p = at[k];
                    let s = ((f[q] - f[p]) / (q - p) as f32 + (q + p) as f32) * 0.5;
                    if s <= from[k] && k > 0 {
                        k -= 1;
                        continue;
                    }
                    k += 1;
                    at[k] = q;
                    from[k] = s;
                    from[k + 1] = f32::INFINITY;
                    break;
                }
            }
            if !any {
                row.fill(FAR);
                return;
            }
            let mut j = 0;
            for (q, o) in row.iter_mut().enumerate() {
                while from[j + 1] < q as f32 {
                    j += 1;
                }
                let d = q as f32 - at[j] as f32;
                *o = (d * d + f[at[j]]).sqrt();
            }
        },
    );
    transpose(&t)
}

/// Smallest value within `r` whole pixels, or the largest when `up`.
fn extreme(p: &Plane, r: usize, up: bool) -> Plane {
    let (w, h) = (p.w, p.h);
    let half: Vec<usize> = (0..=r).map(|dy| ((r as f32 + 0.35).powi(2) - (dy * dy) as f32).max(0.0).sqrt() as usize).collect();
    let level = |len: usize| usize::BITS as usize - 1 - len.leading_zeros() as usize;
    let levels = level(2 * r + 1) + 1;
    const BAND: usize = 64;
    let pad = r + 1;
    let pw = w + 2 * pad;
    #[inline(always)]
    fn pick(o: &mut [f32], a: &[f32], b: &[f32], up: bool) {
        if up {
            o.iter_mut().zip(a).zip(b).for_each(|((o, a), b)| *o = if *a > *b { *a } else { *b });
        } else {
            o.iter_mut().zip(a).zip(b).for_each(|((o, a), b)| *o = if *a < *b { *a } else { *b });
        }
    }
    let mut out = Plane::raw(w, h);
    out.flat_mut().par_chunks_mut(w * BAND).enumerate().for_each(|(b, band)| {
        let rows = band.len() / w;
        let top = (b * BAND) as i32 - r as i32;
        // For every row, extremes of runs of 1, 2, 4... pixels. Two overlapping runs cover any width.
        let mut runs = vec![0.0f32; pw * levels * (rows + 2 * r)];
        for (i, block) in runs.chunks_mut(pw * levels).enumerate() {
            let s = p.line((top + i as i32).clamp(0, h as i32 - 1) as usize);
            block[..pad].fill(s[0]);
            block[pad..pad + w].copy_from_slice(s);
            block[pad + w..pw].fill(s[w - 1]);
            for k in 1..levels {
                let (a, o) = block.split_at_mut(pw * k);
                let a = &a[pw * (k - 1)..];
                let step = 1 << (k - 1);
                pick(&mut o[..pw - step], &a[..pw - step], &a[step..], up);
                o[pw - step..pw].copy_from_slice(&a[pw - step..]);
            }
        }
        let mut one = vec![0.0f32; w];
        for (y, row) in band.chunks_mut(w).enumerate() {
            row.fill(if up { f32::NEG_INFINITY } else { f32::INFINITY });
            for dy in -(r as i32)..=r as i32 {
                let reach = half[dy.unsigned_abs() as usize];
                let len = 2 * reach + 1;
                let k = level(len);
                let block = &runs[(y as i32 + r as i32 + dy) as usize * pw * levels + pw * k..][..pw];
                let left = &block[pad - reach..][..w];
                let right = &block[pad + reach + 1 - (1 << k)..][..w];
                pick(&mut one, left, right, up);
                let prev = &mut *row;
                if up {
                    prev.iter_mut().zip(&one).for_each(|(o, v)| *o = if *v > *o { *v } else { *o });
                } else {
                    prev.iter_mut().zip(&one).for_each(|(o, v)| *o = if *v < *o { *v } else { *o });
                }
            }
        }
    });
    out
}

/// Moves the edge of a matte inward by `r` pixels, or outward when negative.
pub fn choke(a: Plane, r: f32) -> Plane {
    let size = r.abs();
    if size < 0.02 {
        return a;
    }
    let up = r < 0.0;
    let mut whole = size as usize;
    let part = size - whole as f32;
    // Two moves in a row are the same as one long move, and need less memory. A soft edge stays as soft as it was.
    let mut base = a;
    while whole > 0 {
        let step = whole.min(48);
        base = extreme(&base, step, up);
        whole -= step;
    }
    if part < 0.02 {
        return base;
    }
    // One pixel more, mixed in by the fraction, gives a smooth change while the setting moves.
    let mut more = extreme(&base, 1, up);
    more.flat_mut()
        .par_chunks_mut(1 << 13)
        .zip(base.flat().par_chunks(1 << 13))
        .for_each(|(m, b)| m.iter_mut().zip(b).for_each(|(m, b)| *m = mix(*b, *m, part)));
    more
}

pub fn feather(a: Plane, radius: f32, edge: Edge) -> Plane {
    if radius * 0.5 < 0.12 {
        return a;
    }
    let mut out = Plane::raw(a.w, a.h);
    gauss(a.px(), a.w, a.h, out.px_mut(), radius * 0.5, radius * 0.5, edge);
    out
}

/// Fills transparent parts with the colour of the nearest visible ones. The result is opaque wherever any colour could be found.
pub fn fill(first: Buf<4>) -> Buf<4> {
    let mut steps: Vec<Buf<4>> = vec![first];
    while let Some(l) = steps.last()
        && l.w.max(l.h) > 1
    {
        let mut next = shrink(l.px(), l.w, l.h, 2, 2, Edge::Repeat);
        // Weak colour counts for more on every step, so it reaches across gaps.
        next.rows().for_each(|(_, r)| {
            r.iter_mut().for_each(|p| {
                if p[3] > 0.0 && p[3] < 0.5 {
                    let k = (p[3] * 2.0).min(1.0) / p[3];
                    *p = p.map(|v| v * k);
                }
            })
        });
        steps.push(next);
    }
    let mut low = steps.pop().unwrap();
    while let Some(mut l) = steps.pop() {
        l.rows().for_each(|(y, r)| {
            r.iter_mut().enumerate().for_each(|(x, p)| {
                if p[3] < 1.0 {
                    *p = under(p, &low, x, y)
                }
            })
        });
        low = l;
    }
    low
}

#[inline(always)]
fn under(p: &Px, low: &Buf<4>, x: usize, y: usize) -> Px {
    let q = bilinear(low.px(), low.w, low.h, (x as f32 + 0.5) * 0.5, (y as f32 + 0.5) * 0.5);
    (V::of(p) + q * (1.0 - p[3])).px()
}

pub fn bleed(f: &Frame) -> Frame {
    let (w, h) = f.size();
    let low = fill(shrink(f.pixels(), w, h, 2, 2, Edge::Repeat));
    let mut out = f.clone();
    paint(&mut out, |x, y, p| {
        if p[3] < 1.0 {
            *p = under(p, &low, x, y);
        }
    });
    out
}

/// Fits a soft mask to the edges of a brightness picture (guided filter).
pub fn refine(light: &Plane, mask: &Plane, radius: f32, eps: f32) -> Plane {
    let (w, h) = (light.w, light.h);
    let f = if radius > 2.5 { ((radius / 3.0) as usize).clamp(2, 16) } else { 1 };
    let mut both = Buf::<2>::raw(w, h);
    both.rows().for_each(|(y, r)| r.iter_mut().zip(light.line(y)).zip(mask.line(y)).for_each(|((o, a), b)| *o = [*a, *b]));
    let low = shrink(both.px(), w, h, f, f, Edge::Repeat);
    drop(both);
    let four = Buf::<4>::from_fn(low.w, low.h, |x, y| {
        let [g, p] = low.row(y)[x];
        [g, p, g * g, g * p]
    });
    let s = radius / f as f32 * 0.6;
    let m = super::blur::gauss_buf(&four, s, Edge::Repeat);
    let line = Buf::<2>::from_fn(low.w, low.h, |x, y| {
        let [g, p, gg, gp] = m.row(y)[x];
        let a = (gp - g * p) / ((gg - g * g).max(0.0) + eps);
        [a, p - a * g]
    });
    let line = super::blur::gauss_buf(&line, s, Edge::Repeat);
    let full = Grow::new(&line, f, f, w, h, Edge::Repeat);
    let mut out = Plane::raw(w, h);
    out.lines().for_each_init(
        || vec![[0.0f32; 2]; w],
        |fit, (y, r)| {
            full.row(y, fit);
            r.iter_mut().zip(fit.iter()).zip(light.line(y)).for_each(|((o, k), g)| *o = (k[0] * g + k[1]).clamp(0.0, 1.0));
        },
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disc(n: usize, r: f32) -> Plane {
        Plane::from_fn(n, n, |x, y| [(r + 0.5 - (x as f32 + 0.5 - n as f32 / 2.0).hypot(y as f32 + 0.5 - n as f32 / 2.0)).clamp(0.0, 1.0)])
    }

    #[test]
    fn distance_is_exact_around_a_disc() {
        let d = distance(&disc(200, 30.0));
        for (x, y) in [(100, 20), (20, 100), (40, 40), (150, 165)] {
            let want = (x as f32 + 0.5 - 100.0).hypot(y as f32 + 0.5 - 100.0) - 30.0;
            assert!((d.line(y)[x] - want).abs() < 0.6, "{x},{y}: {} {want}", d.line(y)[x]);
        }
        assert_eq!(d.line(100)[100], 0.0);
    }

    #[test]
    fn a_soft_edge_moves_without_a_jump() {
        let soft = || Plane::from_fn(200, 200, |x, y| [((60.0 - (x as f32 - 99.5).hypot(y as f32 - 99.5)) / 10.0 + 0.5).clamp(0.0, 1.0)]);
        let area = |r: f32| (choke(soft(), r).flat().iter().sum::<f32>() / std::f32::consts::PI).sqrt();
        for r in [13.9f32, -13.9, 47.9, -20.9] {
            let next = r + 0.2 * r.signum();
            assert!((area(r) - area(next)).abs() < 0.5, "{r}: {} then {}", area(r), area(next));
        }
    }

    #[test]
    fn choke_moves_the_edge_by_the_amount() {
        let area = |p: &Plane| (p.flat().iter().sum::<f32>() / std::f32::consts::PI).sqrt();
        for r in [0.5f32, 1.0, 3.0, 7.5, 13.0, 20.0] {
            let (a, b) = (area(&choke(disc(200, 40.0), r)), area(&choke(disc(200, 40.0), -r)));
            assert!((a - (40.0 - r)).abs() < 0.8, "shrink {r}: {a}");
            assert!((b - (40.0 + r)).abs() < 0.8, "grow {r}: {b}");
        }
    }
}
