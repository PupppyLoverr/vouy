//! A flat world map wrapped around a lit ball.

use super::EffectContext;
use super::util::*;
use rayon::prelude::*;
use std::f32::consts::PI;
use vv_frame::{Frame, Px};

pub fn globe(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let g = Geo::new(&input, cx);
    let [ox, oy] = g.pt(p.point("center"));
    let radius = p.num("size").max(0.0) * 0.5 * g.short();
    if radius < 1.0 {
        return Frame::new(input.width(), input.height());
    }
    let turn = p.num("turn") / 360.0 + (cx.seconds * p.num("spin") as f64 / 360.0).rem_euclid(1.0) as f32;
    let (ts, tc) = p.num("tilt").to_radians().sin_cos();
    let (rs, rc) = p.num("roll").to_radians().sin_cos();
    let (ls, lc) = p.num("light").to_radians().sin_cos();
    let (es, ec) = p.num("light_height").to_radians().sin_cos();
    let light = [ls * ec, es, lc * ec];
    let (ambient, soft) = (p.num("ambient") / 100.0, (p.num("softness") / 100.0).max(0.005));
    let (dark, flat) = (p.text("side") == "dark", p.text("side") == "flat");
    let air = p.color("air");
    let (air_k, reach) = (air[3], p.num("air_size").max(0.0) / 100.0);
    let (x0, y0, w, h) = (g.m, g.m, g.iw, g.ih);

    let look = |lon: f32, lat: f32| -> Px {
        let u = fract(lon + 0.5) * w;
        let v = (0.5 - lat / PI).clamp(0.0, 1.0) * h;
        // The map joins at its left and right edge, so reading wraps around there.
        let (fx, fy) = (u - 0.5, (v - 0.5).clamp(0.0, h - 1.0));
        let (ix, iy) = (fl(fx), fl(fy));
        let (tx, ty) = (fx - ix as f32, fy - iy as f32);
        let wide = w as i32;
        let at = |dx: i32, dy: i32| input.at(((ix + dx).rem_euclid(wide) + x0 as i32) as usize, ((iy + dy).clamp(0, h as i32 - 1) + y0 as i32) as usize);
        let (a, b, c, d) = (at(0, 0), at(1, 0), at(0, 1), at(1, 1));
        std::array::from_fn(|i| mix(mix(a[i], b[i], tx), mix(c[i], d[i], tx), ty))
    };

    // A point of the picture, in radii from the centre: its colour on the map, how far it faces us, and the sine of its latitude.
    let ground = |dx: f32, dy: f32| {
        // Roll turns the ball in the plane of the picture. The light stays where it is.
        let (nx, ny) = (dx * rc - dy * rs, dx * rs + dy * rc);
        let d = nx.hypot(ny);
        let k = if d > 0.9999 { 0.9999 / d } else { 1.0 };
        let (nx, ny) = (nx * k, ny * k);
        let nz = (1.0 - nx * nx - ny * ny).max(0.0).sqrt();
        let (gy, gz) = (ny * tc + nz * ts, nz * tc - ny * ts);
        (look(turn_of(nx, gz) - turn, gy.clamp(-1.0, 1.0).asin()), nz, gy)
    };
    // Points of the map in one pixel, where the ball faces us at the equator.
    let dense = w / (2.0 * PI * radius);

    let mut out = Frame::raw(input.width(), input.height());
    out.rows_mut().for_each(|(y, row)| {
        for (x, o) in row.iter_mut().enumerate() {
            let (dx, dy) = ((x as f32 + 0.5 - ox) / radius, (oy - y as f32 - 0.5) / radius);
            let d = (dx * dx + dy * dy).sqrt();
            let mut c = [0.0f32; 4];
            let cover = ((1.0 - d) * radius + 0.5).clamp(0.0, 1.0);
            if cover > 0.0 {
                let (one, nz, gy) = ground(dx, dy);
                c = one;
                // Toward the edge a pixel covers many points of the map. Taking one of them would flicker while the ball turns.
                let across = dense / (1.0 - gy * gy).max(0.01).sqrt();
                let (n, m) = ((across / nz.max(0.02)).ceil().clamp(1.0, 24.0) as i32, across.ceil().clamp(1.0, 4.0) as i32);
                if n * m > 1 {
                    let (ux, uy) = if d > 1e-3 { (dx / d, dy / d) } else { (1.0, 0.0) };
                    let mut sum = [0.0f32; 4];
                    for i in 0..n {
                        for j in 0..m {
                            let (a, b) = (((i as f32 + 0.5) / n as f32 - 0.5) / radius, ((j as f32 + 0.5) / m as f32 - 0.5) / radius);
                            let s = ground(dx + ux * a - uy * b, dy + uy * a + ux * b).0;
                            (0..4).for_each(|q| sum[q] += s[q]);
                        }
                    }
                    c = sum.map(|v| v / (n * m) as f32);
                }
                let k = if d > 0.9999 { 0.9999 / d } else { 1.0 };
                let (vx, vy) = (dx * k, dy * k);
                let day = smooth(-soft, soft, vx * light[0] + vy * light[1] + nz * light[2]);
                let lit = (vx * light[0] + vy * light[1] + nz * light[2]).max(0.0);
                let shade = if dark {
                    1.0 - day
                } else if flat {
                    1.0
                } else {
                    ambient + (1.0 - ambient) * day * (0.35 + 0.65 * lit.sqrt())
                };
                (0..3).for_each(|i| c[i] *= shade);
                if dark {
                    c[3] *= shade;
                }
                if air_k > 0.0 && !dark {
                    // Air looks denser toward the edge, where one looks through more of it.
                    let rim = (1.0 - nz) * (1.0 - nz) * (1.0 - nz) * air_k * day;
                    (0..3).for_each(|i| c[i] = c[i] * (1.0 - rim * 0.6) + air[i] * rim * c[3]);
                }
                c.iter_mut().for_each(|v| *v *= cover);
            }
            if cover < 1.0 && air_k > 0.0 && reach > 0.0 && !dark {
                let out_by = ((d - 1.0) / reach).max(0.0);
                if out_by < 1.0 {
                    let day = smooth(-0.35, 0.5, (dx * light[0] + dy * light[1]) / d.max(1e-3) + light[2] * 0.35);
                    let k = (1.0 - out_by) * (1.0 - out_by) * (1.0 - out_by) * air_k * 0.7 * day * (1.0 - cover);
                    (0..3).for_each(|i| c[i] += air[i] * k);
                    c[3] = (c[3] + k).min(1.0);
                }
            }
            *o = c;
        }
    });
    out
}
