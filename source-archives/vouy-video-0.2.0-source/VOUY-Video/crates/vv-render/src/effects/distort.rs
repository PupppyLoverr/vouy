//! Effects that move pixels.

use super::EffectContext;
use super::blur::grow;
use super::simd::V;
use super::util::*;
use rayon::prelude::*;
use std::f32::consts::PI;
use vv_frame::{Frame, Px};

/// Moves pixels by a smooth field that is worked out on a coarse grid. `f` gets sequence pixels and returns sequence pixels.
fn drift(input: &Frame, cx: &EffectContext, cell: f32, f: impl Fn(f32, f32) -> [f32; 2] + Sync) -> Frame {
    let g = Geo::new(input, cx);
    let (w, h) = input.size();
    let step = ((cell * cx.scale) as usize).clamp(1, 16);
    let field = Buf::<2>::from_fn(w.div_ceil(step), h.div_ceil(step), |x, y| {
        let at = |v: usize| (v * step) as f32 + step as f32 * 0.5 - g.m;
        f(at(x) / cx.scale, at(y) / cx.scale).map(|v| v * cx.scale)
    });
    let mut full = Buf::<2>::raw(w, h);
    if step == 1 {
        full.px_mut().copy_from_slice(field.px())
    } else {
        grow(&field, step, step, w, h, full.px_mut(), Edge::Repeat)
    }
    warp(input, Edge::Mirror, false, |x, y| {
        let [dx, dy] = full.clamped(fl(x), fl(y));
        (x + dx, y + dy)
    })
}

pub fn wave(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let height = p.num("height").max(0.0) * cx.scale;
    if height < 0.02 {
        return input;
    }
    let g = Geo::new(&input, cx);
    let (s, c) = p.num("angle").to_radians().sin_cos();
    let k = 1.0 / (p.num("length").max(1.0) * cx.scale);
    let t = (cx.seconds * p.num("speed") as f64).rem_euclid(1.0) as f32;
    // The wave travels along the angle and swings across it.
    warp(&input, Edge::Mirror, false, |x, y| {
        let along = ((x - g.m) * c + (y - g.m) * s) * k;
        let d = sin_turns(along - t) * height;
        (x + s * d, y + c * d)
    })
}

pub fn ripple(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let height = p.num("height").max(0.0) * cx.scale;
    if height < 0.02 {
        return input;
    }
    let g = Geo::new(&input, cx);
    let [ox, oy] = g.pt(p.point("center"));
    let k = 1.0 / (p.num("length").max(1.0) * cx.scale);
    let t = (cx.seconds * p.num("speed") as f64).rem_euclid(1.0) as f32;
    let fall = p.num("decay").max(0.0) / g.short() * 0.7;
    warp(&input, Edge::Mirror, false, |x, y| {
        let (dx, dy) = (x - ox, y - oy);
        let r = (dx * dx + dy * dy).sqrt();
        // Quiet at the very centre, where a direction has no meaning.
        let calm = 1.0 / (1.0 + r * fall);
        let a = height * ramp(0.0, 0.35, r * k) * calm * calm;
        let d = sin_turns(r * k - t) * a / r.max(1e-3);
        (x - dx * d, y - dy * d)
    })
}

pub fn turbulence(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let amount = p.num("amount").max(0.0);
    if amount * cx.scale < 0.02 {
        return input;
    }
    let g = Geo::new(&input, cx);
    let k = p.num("scale").max(0.01) / (g.short() / cx.scale);
    let t = (cx.seconds * p.num("speed") as f64) as f32 * 0.6;
    let s = seed(cx, 1);
    drift(&input, cx, (0.12 / k).min(8.0), |x, y| {
        let (u, v) = (x * k, y * k);
        [fbm(u, v, t, 3, s) * amount, fbm(u + 31.7, v - 12.9, t + 5.0, 3, s ^ 0x77) * amount]
    })
}

pub fn heat_haze(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let amount = p.num("amount").max(0.0);
    let height = p.num("height").clamp(0.0, 1.0);
    if amount * cx.scale < 0.02 || height <= 0.0 {
        return input;
    }
    let g = Geo::new(&input, cx);
    let (h, unit) = (g.ih / cx.scale, g.short() / cx.scale / 1080.0);
    let t = (cx.seconds * p.num("speed") as f64) as f32;
    let s = seed(cx, 2);
    drift(&input, cx, 6.0, |x, y| {
        // Hot air rises from the ground and thins out on the way.
        let up = 1.0 - y / h;
        let k = if height >= 1.0 { 1.0 } else { 1.0 - smooth(height * 0.4, height, up) };
        if k <= 0.0 {
            return [0.0; 2];
        }
        let (u, v) = (x / (46.0 * unit), y / (74.0 * unit));
        let a = noise3(u, v + t * 1.7, t * 0.9, s) + 0.45 * noise3(u * 2.3, v * 2.1 + t * 3.1, t * 1.4, s ^ 9);
        let b = noise3(u * 0.8 + 40.0, v * 0.9 + t * 1.5, t * 0.8, s ^ 5);
        [a * amount * k, b * amount * 0.6 * k]
    })
}

pub fn bulge(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let g = Geo::new(&input, cx);
    let [ox, oy] = g.pt(p.point("center"));
    let (r, a) = (p.num("radius").max(0.0) * g.short(), p.num("amount"));
    if r < 0.5 || a == 0.0 {
        return input;
    }
    // Zoom in the middle, falling to none at the rim with no visible edge.
    let k = if a > 0.0 { 1.0 - 1.0 / (1.0 + a) } else { a };
    warp(&input, Edge::Mirror, true, |x, y| {
        let (dx, dy) = (x - ox, y - oy);
        let q = (dx * dx + dy * dy) / (r * r);
        if q >= 1.0 {
            return (x, y);
        }
        let w = 1.0 - k * (1.0 - q) * (1.0 - q);
        (ox + dx * w, oy + dy * w)
    })
}

pub fn twirl(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let g = Geo::new(&input, cx);
    let [ox, oy] = g.pt(p.point("center"));
    let (r, a) = (p.num("radius").max(0.0) * g.short(), p.num("angle").to_radians());
    if r < 0.5 || a == 0.0 {
        return input;
    }
    warp(&input, Edge::Mirror, true, |x, y| {
        let (dx, dy) = (x - ox, y - oy);
        let q = (dx * dx + dy * dy).sqrt() / r;
        if q >= 1.0 {
            return (x, y);
        }
        let k = (1.0 - q) * (1.0 - q) * (1.0 + 2.0 * q);
        let (s, c) = sin_cos(-a * k);
        (ox + dx * c - dy * s, oy + dx * s + dy * c)
    })
}

pub fn fisheye(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let (a, zoom) = (p.num("amount"), 1.0 / (1.0 + p.num("zoom") / 100.0).max(0.05));
    if a == 0.0 && zoom == 1.0 {
        return input;
    }
    let g = Geo::new(&input, cx);
    let [ox, oy] = g.pt([0.5, 0.5]);
    let half = 0.5 * (g.iw * g.iw + g.ih * g.ih).sqrt();
    // The corners stay in place, so the frame is always filled.
    let table: Vec<f32> = (0..=512)
        .map(|i| {
            let r = i as f32 / 512.0;
            if a > 0.0 {
                let w = a.min(2.0) * 0.72;
                if r < 1e-4 { w / w.tan() } else { (r * w).tan() / w.tan() / r }
            } else if a < 0.0 {
                let w = -a.max(-2.0) * 1.6;
                if r < 1e-4 { w / w.atan() } else { (r * w).atan() / w.atan() / r }
            } else {
                1.0
            }
        })
        .collect();
    warp(&input, Edge::Mirror, true, |x, y| {
        let (dx, dy) = ((x - ox) * zoom, (y - oy) * zoom);
        let r = ((dx * dx + dy * dy).sqrt() / half * 512.0).min(511.99);
        let i = r as usize;
        let k = mix(table[i], table[i + 1], r - i as f32);
        (ox + dx * k, oy + dy * k)
    })
}

pub fn kaleidoscope(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let g = Geo::new(&input, cx);
    let [ox, oy] = g.pt(p.point("center"));
    let [mx, my] = g.pt([0.5, 0.5]);
    let n = p.num("sides").round().max(2.0);
    let turn = p.num("angle").to_radians();
    let wedge = PI / n;
    warp(&input, Edge::Mirror, false, |x, y| {
        let (dx, dy) = (x - mx, y - my);
        let r = (dx * dx + dy * dy).sqrt();
        // Wedges are laid out from the top, and each shows the slice that starts level and to the right.
        let a = (turn_of(dy, dx) + 0.25) * n;
        let f = ((a - fl(a) as f32) * 2.0 - 1.0).abs() * wedge;
        let (s, c) = sin_cos(f + turn);
        (ox + r * c, oy + r * s)
    })
}

pub fn mirror(input: Frame, cx: &EffectContext) -> Frame {
    let g = Geo::new(&input, cx);
    let (w, h) = input.size();
    let side = cx.params.text("side");
    let (cx2, cy2) = ((g.m * 2.0 + g.iw) as i32 - 1, (g.m * 2.0 + g.ih) as i32 - 1);
    Frame::from_fn(w, h, |x, y| {
        let (x, y) = (x as i32, y as i32);
        let flip = match side.as_str() {
            "right" => x * 2 < cx2,
            "top" => y * 2 > cy2,
            "bottom" => y * 2 < cy2,
            _ => x * 2 > cx2,
        };
        if !flip {
            input.clamped(x as i64, y as i64)
        } else if side == "top" || side == "bottom" {
            input.clamped(x as i64, (cy2 - y) as i64)
        } else {
            input.clamped((cx2 - x) as i64, y as i64)
        }
    })
}

/// Maps the unit square to four corners: top left, top right, bottom right, bottom left. Returns the inverse map.
fn unpin(q: [[f64; 2]; 4]) -> Option<[f64; 9]> {
    let [a, b, c, d] = q;
    let (sx, sy) = (a[0] - b[0] + c[0] - d[0], a[1] - b[1] + c[1] - d[1]);
    let (dx1, dy1, dx2, dy2) = (b[0] - c[0], b[1] - c[1], d[0] - c[0], d[1] - c[1]);
    let den = dx1 * dy2 - dx2 * dy1;
    if den.abs() < 1e-9 {
        return None;
    }
    let (g, h) = ((sx * dy2 - dx2 * sy) / den, (dx1 * sy - sx * dy1) / den);
    let m = [b[0] - a[0] + g * b[0], d[0] - a[0] + h * d[0], a[0], b[1] - a[1] + g * b[1], d[1] - a[1] + h * d[1], a[1], g, h, 1.0];
    let c = |a: usize, b: usize, c: usize, d: usize| m[a] * m[b] - m[c] * m[d];
    let inv = [c(4, 8, 5, 7), c(2, 7, 1, 8), c(1, 5, 2, 4), c(5, 6, 3, 8), c(0, 8, 2, 6), c(2, 3, 0, 5), c(3, 7, 4, 6), c(1, 6, 0, 7), c(0, 4, 1, 3)];
    let det = m[0] * inv[0] + m[1] * inv[3] + m[2] * inv[6];
    (det.abs() > 1e-12).then(|| inv.map(|v| v / det))
}

pub fn corner_pin(input: Frame, cx: &EffectContext) -> Frame {
    let g = Geo::new(&input, cx);
    let q = ["top_left", "top_right", "bottom_right", "bottom_left"].map(|k| cx.params.get(k).point());
    let home = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    if q.iter().flatten().zip(home.iter().flatten()).all(|(a, b): (&f64, &f64)| (a - b).abs() < 1e-7) {
        return input;
    }
    let (w, h) = input.size();
    let Some(m) = unpin(q) else { return Frame::new(w, h) };
    let m = m.map(|v| v as f32);
    let (kx, ky) = (1.0 / g.iw, 1.0 / g.ih);
    // Content in the margin belongs to an effect below and moves with the picture.
    let lo = g.m;
    let bare = g.m == 0.0 || super::empty_margin(&input, g.m as usize);
    // A pixel or two past the border is enough for a smooth edge, the rest stays empty.
    let near = |v: f32| (-0.06..=1.06).contains(&v);
    let out = warp(&input, if bare { Edge::Repeat } else { Edge::Clear }, true, |x, y| {
        let (u, v) = ((x - lo) * kx, (y - lo) * ky);
        let d = m[6] * u + m[7] * v + m[8];
        if d.abs() < 1e-9 || bare && !(near((m[0] * u + m[1] * v + m[2]) / d) && near((m[3] * u + m[4] * v + m[5]) / d)) {
            return (-1e6, -1e6);
        }
        ((m[0] * u + m[1] * v + m[2]) / d * g.iw + lo, (m[3] * u + m[4] * v + m[5]) / d * g.ih + lo)
    });
    if !bare {
        return out;
    }
    // Smooth edges come from the distance to each side of the shape in output pixels.
    let p = q.map(|p| [p[0] as f32 * g.iw + lo, p[1] as f32 * g.ih + lo]);
    let area: f32 = (0..4).map(|i| p[i][0] * p[(i + 1) % 4][1] - p[(i + 1) % 4][0] * p[i][1]).sum();
    let crossed = (0..4).any(|i| {
        let (a, b, c) = (p[i], p[(i + 1) % 4], p[(i + 2) % 4]);
        ((b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0])) * area.signum() < 0.0
    });
    let sides: Vec<[f32; 3]> = (0..4)
        .filter_map(|i| {
            let (a, b) = (p[i], p[(i + 1) % 4]);
            let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
            let len = (ex * ex + ey * ey).sqrt() * area.signum();
            (len.abs() > 1e-3).then(|| [-ey / len, ex / len, (a[0] * ey - a[1] * ex) / len])
        })
        .collect();
    let mut out = out;
    out.rows_mut().for_each(|(y, row)| {
        let y = y as f32 + 0.5;
        // Between these two places the row is well inside every side and stays as it is.
        let (mut from, mut to) = (0.0f32, w as f32);
        for [a, b, c] in &sides {
            let rest = 0.5 - y * b - c;
            if a.abs() < 1e-6 {
                to = if rest > 0.0 { 0.0 } else { to };
            } else if *a > 0.0 {
                from = from.max(rest / a);
            } else {
                to = to.min(rest / a);
            }
        }
        let (from, to) = if crossed || to - from < 4.0 { (w, w) } else { (from as usize + 1, to as usize - 1) };
        for (x, o) in row.iter_mut().enumerate() {
            if o[3] <= 0.0 || (from..to).contains(&x) {
                continue;
            }
            let x = x as f32 + 0.5;
            let mut k = 1.0f32;
            if crossed {
                // A folded shape has no simple outline. Its inside is found through the inverse map.
                let (u, v) = ((x - lo) * kx, (y - lo) * ky);
                let d = m[6] * u + m[7] * v + m[8];
                let (a, b) = ((m[0] * u + m[1] * v + m[2]) / d, (m[3] * u + m[4] * v + m[5]) / d);
                k = ((0.0..=1.0).contains(&a) && (0.0..=1.0).contains(&b)) as i32 as f32;
            } else {
                for [a, b, c] in &sides {
                    k = k.min((x * a + y * b + c + 0.5).clamp(0.0, 1.0));
                }
            }
            if k < 1.0 {
                *o = (V::of(o) * k).px();
            }
        }
    });
    out
}

pub fn shake(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let (amount, rot) = (p.num("amount").max(0.0) * cx.scale, p.num("rotation").to_radians());
    if amount < 0.02 && rot.abs() < 1e-5 {
        return input;
    }
    let g = Geo::new(&input, cx);
    let speed = p.num("speed").max(0.0);
    let s = seed(cx, 3);
    let pose = |t: f64| {
        let t = (t * speed as f64) as f32;
        [wander(t, s) * amount, wander(t + 50.0, s ^ 1) * amount, wander(t * 0.8 + 90.0, s ^ 2) * rot]
    };
    // Just enough zoom that the largest swing never shows an edge.
    let reach = amount * 1.15;
    let turn = (rot.abs() * 1.15).min(0.7);
    let long = g.iw.max(g.ih) / g.short();
    let zoom = 1.0 / ((1.0 - 2.0 * reach / g.short()).max(0.2)) * (turn.cos() + turn.sin() * long);
    let blur = p.num("blur").clamp(0.0, 1.0);
    let [ox, oy] = g.pt([0.5, 0.5]);
    let place = |[dx, dy, a]: [f32; 3]| {
        let (sn, c) = a.sin_cos();
        let (sn, c) = (sn / zoom, c / zoom);
        move |x: f32, y: f32| {
            let (u, v) = (x - ox - dx, y - oy - dy);
            (ox + u * c + v * sn, oy - u * sn + v * c)
        }
    };
    if blur <= 0.0 {
        return warp(&input, Edge::Mirror, true, place(pose(cx.seconds)));
    }
    // The shutter stays open around this moment while the camera keeps moving.
    let open = blur as f64 / cx.fps.max(1.0);
    let span = |a: f64, b: f64| {
        let (a, b) = (pose(cx.seconds + a * open), pose(cx.seconds + b * open));
        (a[0] - b[0]).hypot(a[1] - b[1]) + (a[2] - b[2]).abs() * g.iw * 0.5
    };
    let far = span(-0.5, 0.0) + span(0.0, 0.5);
    if far < 0.6 {
        return warp(&input, Edge::Mirror, true, place(pose(cx.seconds)));
    }
    let n = ((far / 1.6).ceil() as usize).clamp(3, if cx.draft { 5 } else { 16 });
    let at: Vec<_> = (0..n).map(|i| place(pose(cx.seconds + ((i as f64 + 0.5) / n as f64 - 0.5) * open))).collect();
    let (w, h) = input.size();
    Frame::from_fn(w, h, |x, y| {
        let mut t = V::n(0.0);
        for f in &at {
            let (sx, sy) = f(x as f32 + 0.5, y as f32 + 0.5);
            t += bilinear(input.pixels(), w, h, sx, sy);
        }
        (t * (1.0 / n as f32)).px()
    })
}

pub fn punch_zoom(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let a = p.num("amount").max(0.0) / 100.0;
    let beat = (cx.seconds - p.get("offset").num() / cx.fps.max(1.0)) * p.num("bpm").max(1.0) as f64 / 60.0;
    let t = beat.rem_euclid(1.0) as f32;
    // A quick push of a few hundredths of a beat, then an easy way back that ends exactly at rest.
    let end = (-p.num("decay")).exp();
    let k = ((-p.num("decay") * t).exp() - end) / (1.0 - end).max(1e-3) * smooth(-0.02, 0.05, t).max(0.35);
    let zoom = 1.0 + a * k;
    if zoom < 1.0005 {
        return input;
    }
    let g = Geo::new(&input, cx);
    let [ox, oy] = g.pt([0.5, 0.5]);
    warp(&input, Edge::Mirror, true, |x, y| (ox + (x - ox) / zoom, oy + (y - oy) / zoom))
}

/// Straightens a lens: `r' = r (1 + k1 r^2 + k2 r^4)`, with r = 1 at half the diagonal.
pub fn lens_correct(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let (k1, k2, zoom) = (p.num("k1"), p.num("k2"), 1.0 / (1.0 + p.num("zoom") / 100.0).max(0.05));
    if k1 == 0.0 && k2 == 0.0 && zoom == 1.0 {
        return input;
    }
    let g = Geo::new(&input, cx);
    let [ox, oy] = g.pt([0.5, 0.5]);
    let n = 4.0 / (g.iw * g.iw + g.ih * g.ih);
    warp(&input, Edge::Clear, true, |x, y| {
        let (dx, dy) = ((x - ox) * zoom, (y - oy) * zoom);
        let r2 = (dx * dx + dy * dy) * n;
        let k = 1.0 + r2 * (k1 + k2 * r2);
        // Past the fold of the curve there is no picture left to show.
        if k <= 0.0 { (-1e6, -1e6) } else { (ox + dx * k, oy + dy * k) }
    })
}

pub fn chromatic(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let a = p.num("amount").max(0.0) * cx.scale;
    if a < 0.02 {
        return input;
    }
    let g = Geo::new(&input, cx);
    let (w, h) = input.size();
    let [ox, oy] = g.pt([0.5, 0.5]);
    let half = 0.5 * (g.iw * g.iw + g.ih * g.ih).sqrt();
    let (s, c) = p.num("angle").to_radians().sin_cos();
    let radial = p.bool("radial");
    // From the centre the split grows outward and reaches the amount in the corners. The angle turns it into a swirl.
    let (gx, gy) = (a * c / half, a * s / half);
    Frame::from_fn(w, h, |x, y| {
        let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
        let (dx, dy) = if radial {
            let (u, v) = (x - ox, y - oy);
            (u * gx - v * gy, u * gy + v * gx)
        } else {
            (a * c, a * s)
        };
        let q = input.at((x - 0.5) as usize, (y - 0.5) as usize);
        let r = bilinear(input.pixels(), w, h, x - dx, y - dy).px();
        let b = bilinear(input.pixels(), w, h, x + dx, y + dy).px();
        let alpha = r[3].max(q[3]).max(b[3]);
        [r[0], q[1], b[2], alpha]
    })
}

pub fn glitch(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let amount = (p.num("amount") / 100.0).clamp(0.0, 1.0);
    let split = (p.num("split") / 100.0).clamp(0.0, 1.0);
    if amount <= 0.0 && split <= 0.0 {
        return input;
    }
    let g = Geo::new(&input, cx);
    let (w, h) = input.size();
    let (iw, ih) = (g.iw / cx.scale, g.ih / cx.scale);
    let speed = p.num("speed").max(0.0) as f64;
    let step = (cx.seconds * speed + 1e-6).floor();
    let user = seed(cx, 4);
    let s = hash(user ^ (step as i64 as u32).wrapping_mul(0x9e37_79b1));
    // Bursts: some moments are nearly calm and some break apart.
    let burst = {
        let v = rnd(1, 2, s);
        amount * (0.35 + 0.65 * smooth(0.15, 0.75, v)) + amount * amount * 0.4 * (rnd(3, 1, s) > 0.8) as i32 as f32
    };
    let size = p.num("block").max(2.0);

    #[derive(Clone, Copy)]
    struct Patch {
        y0: f32,
        y1: f32,
        x0: f32,
        x1: f32,
        dx: f32,
        dy: f32,
        split: f32,
        tone: u32,
    }
    let mut patches: Vec<Patch> = vec![];
    // Wide torn bands.
    let bands = (ih / size * 0.5 * burst).ceil().min(200.0) as i32;
    for i in 0..bands {
        let r = |k| rnd(i, k, s);
        let y0 = r(0) * ih;
        let tall = size * (0.12 + 1.5 * r(1) * r(1));
        let push = (r(2) - 0.5) * 2.0;
        patches.push(Patch { y0, y1: y0 + tall, x0: -1e6, x1: 1e6, dx: push * push * push * iw * 0.32 * burst, dy: 0.0, split: (r(3) - 0.3) * 2.2, tone: 0 });
    }
    // Loose blocks copied from elsewhere.
    let blocks = (iw * ih / (size * size) * 0.05 * burst).ceil().min(600.0) as i32;
    for i in 0..blocks {
        let r = |k| rnd(i, k, s ^ 0xb10c);
        let (wide, tall) = (size * (0.6 + 5.0 * r(2) * r(2)), size * (0.25 + 1.1 * r(3)));
        let (x0, y0) = (((r(0) * iw * 1.1 - 0.05 * iw) / size).floor() * size, ((r(1) * ih) / (size * 0.25)).floor() * size * 0.25);
        patches.push(Patch {
            y0,
            y1: y0 + tall,
            x0,
            x1: x0 + wide,
            dx: (r(4) - 0.5) * iw * 0.24 * (0.3 + burst),
            dy: if r(5) > 0.6 { (r(6) - 0.5) * size * 3.0 } else { 0.0 },
            split: (r(7) - 0.5) * 3.0,
            tone: if r(8) > 0.86 { 1 + (r(9) * 3.0) as u32 } else { 0 },
        });
    }
    let base = split * iw * 0.012 * (0.35 + 1.3 * burst);
    let jitter = burst * iw * 0.004;
    let mut out = Frame::raw(w, h);
    out.rows_mut().for_each_init(
        || (vec![[0.0f32; 4]; w], vec![0u8; w]),
        |(set, tone), (y, row)| {
            let ys = (y as f32 + 0.5 - g.m) / cx.scale;
            // Lines shake on their own, two sequence lines at a time.
            let line = fl(ys / 2.0);
            let shake = {
                let v = rnd(line, 7, s) * 2.0 - 1.0;
                v * v * v * jitter * 3.0
            };
            set.fill([shake, 0.0, base, 0.0]);
            tone.fill(0);
            for q in patches.iter().filter(|q| ys >= q.y0 && ys < q.y1) {
                let a = ((q.x0 * cx.scale + g.m).clamp(0.0, w as f32)) as usize;
                let b = ((q.x1 * cx.scale + g.m).clamp(0.0, w as f32)) as usize;
                for v in &mut set[a..b.max(a)] {
                    *v = [q.dx + shake, q.dy, base * (1.0 + q.split * 2.0), 0.0];
                }
                tone[a..b.max(a)].fill(q.tone as u8);
            }
            let read = |x: f32, dy: f32| -> Px {
                let x = {
                    let v = (x - g.m) / g.iw;
                    (v - fl(v) as f32) * g.iw + g.m
                };
                input.clamped(x as i64, (y as f32 + dy) as i64)
            };
            for (x, o) in row.iter_mut().enumerate() {
                let [dx, dy, sp, _] = set[x];
                let (px, dy, sp) = (x as f32 + 0.5 - dx * cx.scale, dy * cx.scale, sp * cx.scale);
                let (r, c, b) = (read(px - sp, dy), read(px, dy), read(px + sp, dy));
                let mut q = [r[0], c[1], b[2], r[3].max(c[3]).max(b[3])];
                match tone[x] {
                    1 => q = [q[3] - q[0].min(q[3]), q[3] - q[1].min(q[3]), q[3] - q[2].min(q[3]), q[3]],
                    2 => q = [q[0] * 0.15, q[1] * 1.15, (q[2] * 1.5).min(q[3].max(q[2])), q[3]],
                    3 => {
                        let n = 3.0;
                        for v in &mut q[..3] {
                            *v = fl(*v * n + 0.5) as f32 / n;
                        }
                    }
                    _ => {}
                }
                *o = q;
            }
        },
    );
    out
}
