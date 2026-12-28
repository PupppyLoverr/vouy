//! Movement between two pictures: what the camera did, and what moved on its own.

use super::look::Look;

/// Movement of the picture as a whole, in widths of the frame, and what is left over.
#[derive(Clone, Copy, Default, Debug)]
pub(super) struct Move {
    pub x: f32,
    pub y: f32,
    /// Growth from the centre: 0.01 is one percent larger.
    pub zoom: f32,
    /// Mean movement of parts against the rest, in widths.
    pub own: f32,
    /// Where parts moved against the rest, weighted, from 0 to 1. The third value is the weight.
    pub place: [f32; 3],
    /// How well one movement explains the picture, 0 to 1.
    pub trust: f32,
}

/// Mean difference of two blocks, with the second one shifted. Outside pixels do not count.
fn cost(a: &[u8], b: &[u8], w: usize, h: usize, at: [usize; 4], dx: i32, dy: i32) -> f32 {
    let [x, y, bw, bh] = at;
    let x0 = (x as i32).max(-dx).max(0);
    let x1 = ((x + bw) as i32).min(w as i32 - dx).min(w as i32);
    let y0 = (y as i32).max(-dy).max(0);
    let y1 = ((y + bh) as i32).min(h as i32 - dy).min(h as i32);
    if (x1 - x0) * 2 < bw as i32 || (y1 - y0) * 2 < bh as i32 {
        return f32::INFINITY;
    }
    let n = (x1 - x0) as usize;
    let mut sum = 0u32;
    for j in y0..y1 {
        let p = &a[j as usize * w + x0 as usize..][..n];
        let q = &b[(j + dy) as usize * w + (x0 + dx) as usize..][..n];
        sum += p.iter().zip(q).map(|(a, b)| a.abs_diff(*b) as u32).sum::<u32>();
    }
    sum as f32 / (n as i32 * (y1 - y0)) as f32
}

fn best(f: impl Fn(i32, i32) -> f32, cx: i32, cy: i32, rx: i32, ry: i32) -> (i32, i32, f32) {
    // Standing still wins when nothing is clearly better.
    let mut top = (cx, cy, f(cx, cy) * 0.97);
    for dy in cy - ry..=cy + ry {
        for dx in cx - rx..=cx + rx {
            let c = f(dx, dy);
            if c < top.2 {
                top = (dx, dy, c);
            }
        }
    }
    top
}

/// How the picture moved from `a` to `b`.
pub(super) fn between(a: &Look, b: &Look) -> Move {
    let (w, h) = (a.w, a.h);
    let (hw, hh) = ((w / 2).max(1), (h / 2).max(1));
    if a.y.len() != b.y.len() || w < 32 || h < 32 {
        return Move::default();
    }
    // The whole picture first, at half size, so that fast moves are found.
    let all = [0, 0, hw, hh];
    let whole = |dx: i32, dy: i32| cost(&a.half, &b.half, hw, hh, all, dx, dy);
    let (mut gx, mut gy, mut top) = (0, 0, whole(0, 0) * 0.97);
    let far = (-12i32..=12).step_by(2).flat_map(|y| (-20i32..=20).step_by(2).map(move |x| (x, y)));
    let near = (-4i32..=4).flat_map(|y| (-6i32..=6).map(move |x| (x, y)));
    for (dx, dy) in near.chain(far) {
        // Patterns fit in many places. The nearest one is likely the right one.
        let c = whole(dx, dy) * (1.0 + 0.01 * (dx.abs() + dy.abs()) as f32);
        if c < top {
            (gx, gy, top) = (dx, dy, c);
        }
    }
    let (gx, gy, _) = best(whole, gx, gy, 1, 1);

    const COLUMNS: usize = 8;
    let rows = (COLUMNS * h / w).clamp(3, 14);
    let (bw, bh) = (w / COLUMNS, h / rows);
    let mut found: Vec<[f32; 5]> = vec![];
    for r in 0..rows {
        for c in 0..COLUMNS {
            let at = [c * bw, r * bh, bw, bh];
            // Flat blocks fit anywhere, so they say nothing.
            let (mut s, mut s2) = (0f32, 0f32);
            for j in 0..bh {
                for v in &a.y[(at[1] + j) * w + at[0]..][..bw] {
                    (s, s2) = (s + *v as f32, s2 + (*v as f32).powi(2));
                }
            }
            let n = (bw * bh) as f32;
            let dev = (s2 / n - (s / n).powi(2)).max(0.0).sqrt();
            if dev < 3.0 {
                continue;
            }
            let half = [at[0] / 2, at[1] / 2, bw / 2, bh / 2];
            let (hx, hy, _) = best(|x, y| cost(&a.half, &b.half, hw, hh, half, x, y), gx, gy, 4, 4);
            let f = |x: i32, y: i32| cost(&a.y, &b.y, w, h, at, x, y);
            let (x, y, c0) = best(f, hx * 2, hy * 2, 2, 2);
            if !c0.is_finite() {
                continue;
            }
            // The lowest point lies between pixels.
            let part = |m: f32, p: f32| {
                if m.is_finite() && p.is_finite() && m + p - 2.0 * c0 > 1e-3 { ((m - p) / (2.0 * (m + p - 2.0 * c0))).clamp(-0.5, 0.5) } else { 0.0 }
            };
            let (px, py) = (part(f(x - 1, y), f(x + 1, y)), part(f(x, y - 1), f(x, y + 1)));
            let place = [(at[0] as f32 + bw as f32 / 2.0) / w as f32 - 0.5, (at[1] as f32 + bh as f32 / 2.0 - h as f32 / 2.0) / w as f32];
            let weight = (dev / 20.0).min(1.0) / (1.0 + c0 / 6.0);
            found.push([place[0], place[1], (x as f32 + px) / w as f32, (y as f32 + py) / w as f32, weight]);
        }
    }
    if found.len() < 4 {
        return Move { x: gx as f32 / hw as f32, y: gy as f32 / hw as f32, trust: 0.2, ..Default::default() };
    }
    let mut weight: Vec<f32> = found.iter().map(|f| f[4]).collect();
    let (mut tx, mut ty, mut zoom) = (0f32, 0f32, 0f32);
    let mut start = found.clone();
    let mid = found.len() / 2;
    tx += start.select_nth_unstable_by(mid, |a, b| a[2].total_cmp(&b[2])).1[2];
    ty += start.select_nth_unstable_by(mid, |a, b| a[3].total_cmp(&b[3])).1[3];
    for round in 0..5 {
        let limit = [0.03, 0.02, 0.012, 0.008, 0.008][round];
        for (w, f) in weight.iter_mut().zip(&found) {
            let e = ((f[2] - tx - zoom * f[0]).powi(2) + (f[3] - ty - zoom * f[1]).powi(2)).sqrt();
            *w = f[4] / (1.0 + (e / limit * 2.0).powi(2));
        }
        let s: f32 = weight.iter().sum::<f32>().max(1e-6);
        let mean = |i: usize| weight.iter().zip(&found).map(|(w, f)| w * f[i]).sum::<f32>() / s;
        let (mx, my, mu, mv) = (mean(0), mean(1), mean(2), mean(3));
        let (mut top, mut low) = (0f32, 1e-4f32 * s);
        for (w, f) in weight.iter().zip(&found) {
            top += w * ((f[0] - mx) * (f[2] - mu) + (f[1] - my) * (f[3] - mv));
            low += w * ((f[0] - mx).powi(2) + (f[1] - my).powi(2));
        }
        zoom = top / low;
        (tx, ty) = (mu - zoom * mx, mv - zoom * my);
    }
    let mut m = Move { x: tx, y: ty, zoom, ..Default::default() };
    let (mut fits, mut total) = (0f32, 1e-6f32);
    for f in &found {
        let e = ((f[2] - tx - zoom * f[0]).powi(2) + (f[3] - ty - zoom * f[1]).powi(2)).sqrt();
        total += f[4];
        if e < 0.006 {
            fits += f[4];
        } else {
            let k = f[4] * (e - 0.006).min(0.06);
            m.place[0] += k * (f[0] + 0.5);
            m.place[1] += k * (f[1] * w as f32 / h as f32 + 0.5);
            m.place[2] += k;
        }
        m.own += f[4] * e;
    }
    m.own /= total;
    m.trust = fits / total;
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_frame::Frame;

    fn scene(dx: f32, dy: f32, zoom: f32) -> Look {
        Look::new(&Frame::from_fn(320, 180, |x, y| {
            let u = (x as f32 - 160.0) / zoom + 160.0 - dx;
            let v = (y as f32 - 90.0) / zoom + 90.0 - dy;
            let c = 0.5 + 0.2 * (u * 0.071).sin() * (v * 0.093).cos() + 0.15 * (u * 0.19 + v * 0.13).sin() + 0.1 * (v * 0.23 - u * 0.05).cos();
            [c, c * 0.9, c * 0.8, 1.0]
        }))
    }

    #[test]
    fn measures_shift_and_zoom() {
        let a = scene(0.0, 0.0, 1.0);
        let m = between(&a, &scene(8.0, -4.0, 1.0));
        assert!((m.x - 8.0 / 320.0).abs() < 0.003 && (m.y + 4.0 / 320.0).abs() < 0.003 && m.zoom.abs() < 0.01, "{m:?}");
        let m = between(&a, &scene(0.0, 0.0, 1.04));
        assert!((m.zoom - 0.04).abs() < 0.01 && m.x.abs() < 0.004, "{m:?}");
        let m = between(&a, &a);
        assert!(m.x.abs() < 1e-3 && m.own < 1e-3 && m.trust > 0.95, "{m:?}");
    }
}
