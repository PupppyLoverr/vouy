//! Shadows, outlines, print and drawing looks.

use super::EffectContext;
use super::blur::{Grow, gauss_buf, gauss_frame, shrink};
use super::key::silhouette;
use super::matte::distance;
use super::simd::V;
use super::util::*;
use rayon::prelude::*;
use vv_frame::{Frame, Px, luma};

fn light_of(f: &Frame) -> Plane {
    Plane::of(f, |p| luma([p[0], p[1], p[2]]))
}

fn premultiplied(c: [f32; 4]) -> V {
    V::of(&[c[0] * c[3], c[1] * c[3], c[2] * c[3], c[3]])
}

pub fn drop_shadow(mut input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let c = p.color("color");
    if c[3] <= 0.0 {
        return input;
    }
    let (s, co) = p.num("angle").to_radians().sin_cos();
    let d = p.num("distance").max(0.0) * cx.scale;
    let shade = silhouette(&input, d * co, d * s, p.num("blur").max(0.0) * cx.scale * 0.5);
    let ink = premultiplied(c);
    input.rows_mut().for_each(|(y, row)| {
        for (p, a) in row.iter_mut().zip(shade.line(y)) {
            if p[3] < 1.0 && *a > 0.0 {
                *p = (V::of(p) + ink * (a * (1.0 - p[3]))).px();
            }
        }
    });
    input
}

pub fn outline(mut input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let (c, width) = (p.color("color"), p.num("width").max(0.0) * cx.scale);
    if c[3] <= 0.0 || width < 0.02 {
        return input;
    }
    let soft = p.num("softness").clamp(0.0, 1.0);
    let far = distance(&Plane::of(&input, |p| p[3]));
    let ink = premultiplied(c);
    // Hard lines cover the last pixel by the part of it they reach.
    let (a, b) = (width * (1.0 - soft) - 0.5, width + 0.5);
    input.rows_mut().for_each(|(y, row)| {
        for (p, d) in row.iter_mut().zip(far.line(y)) {
            if p[3] < 1.0 && *d < b {
                let k = 1.0 - ramp(a, b, *d);
                let k = if soft > 0.0 { mix(k, k * k * (3.0 - 2.0 * k), soft) } else { k };
                *p = (V::of(p) + ink * (k * (1.0 - p[3]))).px();
            }
        }
    });
    input
}

/// Slope of brightness, per sequence pixel.
#[inline(always)]
fn slope(rows: [&[f32]; 3], x: usize, w: usize) -> (f32, f32) {
    let (l, r) = (x.saturating_sub(1), (x + 1).min(w - 1));
    let [a, b, c] = rows;
    ((a[r] + 2.0 * b[r] + c[r] - a[l] - 2.0 * b[l] - c[l]) * 0.125, (c[l] + 2.0 * c[x] + c[r] - a[l] - 2.0 * a[x] - a[r]) * 0.125)
}

fn three(p: &Plane, y: usize) -> [&[f32]; 3] {
    [p.line(y.saturating_sub(1)), p.line(y), p.line((y + 1).min(p.h - 1))]
}

pub fn edges(mut input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let k = p.num("strength").max(0.0);
    let (line, back) = (premultiplied(p.color("color")), premultiplied(p.color("background")));
    let light = gauss_buf(&light_of(&input), (1.1 * cx.scale).max(0.13), Edge::Repeat);
    let w = input.width();
    let gain = k * cx.scale * 5.0;
    input.rows_mut().for_each(|(y, row)| {
        let r = three(&light, y);
        for (x, o) in row.iter_mut().enumerate() {
            let (gx, gy) = slope(r, x, w);
            let m = ((gx * gx + gy * gy).sqrt() - 0.004 * cx.scale).max(0.0) * gain;
            // Weak edges fade in softly and strong ones reach full ink.
            let m = m * m / (m * m + 0.12) * 1.12;
            *o = (back.mix(line, m.min(1.0)) * o[3]).px();
        }
    });
    input
}

/// Smooths flat areas and keeps edges, by fitting colour to brightness in small windows (guided filter).
/// `again` runs it a second time on its own result, which flattens more. Each row of fits is colour slope, then colour offset.
fn calm(input: &Frame, light: &Plane, radius: f32, eps: f32, again: bool) -> Grow<8> {
    let (w, h) = input.size();
    let f = ((radius / 2.5) as usize).clamp(1, 12);
    let mut both = Buf::<4>::raw(w, h);
    both.rows().for_each(|(y, r)| r.iter_mut().zip(input.row(y)).zip(light.line(y)).for_each(|((o, p), l)| *o = [p[0], p[1], p[2], *l]));
    let mut low = shrink(both.px(), w, h, f, f, Edge::Repeat);
    drop(both);
    let s = (radius / f as f32 * 0.6).max(0.3);
    let fit = |low: &Buf<4>, s: f32, eps: f32| {
        let stats = Buf::<8>::from_fn(low.w, low.h, |x, y| {
            let [r, g, b, l] = low.row(y)[x];
            [r, g, b, l, r * l, g * l, b * l, l * l]
        });
        let m = gauss_buf(&stats, s, Edge::Repeat);
        let fit = Buf::<8>::from_fn(low.w, low.h, |x, y| {
            let m = m.row(y)[x];
            let k = 1.0 / ((m[7] - m[3] * m[3]).max(0.0) + eps);
            let a: [f32; 3] = std::array::from_fn(|i| (m[4 + i] - m[i] * m[3]) * k);
            [a[0], a[1], a[2], 0.0, m[0] - a[0] * m[3], m[1] - a[1] * m[3], m[2] - a[2] * m[3], 0.0]
        });
        gauss_buf(&fit, s * 0.7, Edge::Repeat)
    };
    let mut first = fit(&low, s, eps);
    if again {
        low.rows().for_each(|(y, r)| {
            for (o, k) in r.iter_mut().zip(first.row(y)) {
                let l = o[3];
                let c = [k[0] * l + k[4], k[1] * l + k[5], k[2] * l + k[6]];
                *o = [c[0], c[1], c[2], luma(c)];
            }
        });
        let second = fit(&low, s, eps * 0.5);
        // Two straight lines in a row are one straight line.
        first.rows().for_each(|(y, r)| {
            for (a, b) in r.iter_mut().zip(second.row(y)) {
                let (slope, base) = (luma([a[0], a[1], a[2]]), luma([a[4], a[5], a[6]]));
                *a = [b[0] * slope, b[1] * slope, b[2] * slope, 0.0, b[0] * base + b[4], b[1] * base + b[5], b[2] * base + b[6], 0.0];
            }
        });
    }
    Grow::new(&first, f, f, w, h, Edge::Repeat)
}

pub fn cartoon(mut input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let n = p.num("levels").round().max(2.0);
    let (lines, soft) = (p.num("lines").max(0.0), p.num("smooth").max(0.0) * cx.scale);
    let w = input.width();
    let light = light_of(&input);
    let flat = (soft > 0.05).then(|| calm(&input, &light, soft * 2.4, 0.0022, true));
    // Ink where a narrow blur is darker than a wide one, which follows contours like a pen (difference of Gaussians).
    let ink = (lines > 0.0).then(|| {
        let s = ((0.9 + 0.12 * lines) * cx.scale).max(0.2);
        let a = gauss_buf(&light, s, Edge::Repeat);
        let b = gauss_buf(&a, s * 1.5, Edge::Repeat);
        (a, b, 0.35 + 0.65 * lines)
    });
    input.rows_mut().for_each_init(
        || vec![[0.0f32; 8]; w],
        |fit, (y, row)| {
            if let Some(f) = &flat {
                f.row(y, fit);
            }
            let light = light.line(y);
            for (x, p) in row.iter_mut().enumerate() {
                let a = p[3];
                if a <= 0.0 {
                    continue;
                }
                let mut c = [p[0], p[1], p[2]];
                if flat.is_some() {
                    let (k, l) = (&fit[x], light[x]);
                    c = [(k[0] * l + k[4]).max(0.0), (k[1] * l + k[5]).max(0.0), (k[2] * l + k[6]).max(0.0)];
                }
                let l = luma(c) / a;
                // Steps between tones are a few levels of grey wide, so they stay smooth without a blur.
                let t = l * n - 0.5;
                let i = fl(t) as f32;
                let q = ((i + smooth(0.44, 0.56, t - i) + 0.5) / n).max(0.02);
                let k = q / l.max(0.04);
                // Dark tones keep their own colour strength, or noise in shadows would turn into bright stains.
                let (y0, rich) = (q * a, 1.0 + 0.3 * smooth(0.1, 0.35, l));
                c = c.map(|v| y0 + (v * k - y0) * if k > 1.0 { rich / k.min(2.0) } else { rich });
                if let Some((narrow, wide, k)) = &ink {
                    let m = 1.0 - smooth(0.012, 0.05, (wide.line(y)[x] - narrow.line(y)[x]) * k + 0.004 * k.min(2.0));
                    c = c.map(|v| v * m);
                }
                *p = [c[0].max(0.0), c[1].max(0.0), c[2].max(0.0), a];
            }
        },
    );
    input
}

pub fn emboss(mut input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let k = p.num("amount").max(0.0) * cx.scale * 6.0;
    let (s, c) = p.num("angle").to_radians().sin_cos();
    let light = gauss_buf(&light_of(&input), (0.9 * cx.scale).max(0.13), Edge::Repeat);
    let w = input.width();
    input.rows_mut().for_each(|(y, row)| {
        let r = three(&light, y);
        for (x, o) in row.iter_mut().enumerate() {
            let (gx, gy) = slope(r, x, w);
            let d = (gx * c + gy * s) * k;
            // Strong edges bend toward black and white instead of clipping.
            let v = (0.5 + 0.5 * d * 2.0 / (1.0 + (d * 2.0).abs())) * o[3];
            *o = [v, v, v, o[3]];
        }
    });
    input
}

/// Repeats the picture in a grid. Every tile shows the middle of the picture in the shape of its cell, so nothing is squashed.
pub fn repeat(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let (nx, ny) = (p.num("x").max(1.0), p.num("y").max(1.0));
    if nx == 1.0 && ny == 1.0 {
        return input;
    }
    let g = Geo::new(&input, cx);
    let (w, h) = input.size();
    let mirror = p.bool("mirror");
    let k = nx.min(ny);
    let small = input.resized((w as f32 / k).round() as usize, (h as f32 / k).round() as usize);
    let (sw, sh) = small.size();
    let (tw, th) = (g.iw / nx, g.ih / ny);
    let kx = sw as f32 / (w as f32 / k);
    let ky = sh as f32 / (h as f32 / k);
    let mid = [(g.m + g.iw * 0.5) / k * kx, (g.m + g.ih * 0.5) / k * ky];
    Frame::from_fn(w, h, |x, y| {
        let (u, v) = ((x as f32 + 0.5 - g.m) / tw, (y as f32 + 0.5 - g.m) / th);
        let (i, j) = (fl(u), fl(v));
        let (mut a, mut b) = (u - i as f32, v - j as f32);
        if mirror {
            if i & 1 == 1 {
                a = 1.0 - a;
            }
            if j & 1 == 1 {
                b = 1.0 - b;
            }
        }
        // Half a pixel stays free on each side, so neighbours never bleed in.
        let (hx, hy) = ((0.5 / tw).min(0.5), (0.5 / th).min(0.5));
        let (a, b) = (a.clamp(hx, 1.0 - hx) - 0.5, b.clamp(hy, 1.0 - hy) - 0.5);
        bilinear(small.pixels(), sw, sh, mid[0] + a * tw * kx, mid[1] + b * th * ky).px()
    })
}

pub fn reflection(mut input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let (k, len) = ((p.num("opacity") / 100.0).clamp(0.0, 1.0), p.num("length").clamp(0.0, 1.0));
    if k <= 0.0 || len <= 0.0 {
        return input;
    }
    let (w, h) = input.size();
    // The mirror line lies under the lowest visible row, so text is reflected right below its letters.
    let seen: Vec<bool> = (0..h).into_par_iter().map(|y| input.row(y).iter().any(|p| p[3] > 0.02)).collect();
    let Some(bottom) = seen.iter().rposition(|v| *v) else { return input };
    let top = seen.iter().position(|v| *v).unwrap_or(0);
    let start = bottom as f32 + 1.0 + p.num("gap").max(0.0) * cx.scale;
    let reach = (len * (bottom - top + 1) as f32).max(1.0);
    let source = input.clone();
    input.rows_mut().for_each(|(y, row)| {
        let d = y as f32 + 0.5 - start;
        if d <= -0.5 || d >= reach {
            return;
        }
        let from = bottom as f32 + 1.0 - d;
        let t = 1.0 - (d.max(0.0) / reach);
        let a = k * t * t * (d + 0.5).clamp(0.0, 1.0);
        for (x, p) in row.iter_mut().enumerate().take(w) {
            let m = source.sample_inside(x as f32 + 0.5, from);
            *p = (V::of(p) + V::of(&m) * (a * (1.0 - p[3]))).px();
        }
    });
    input
}

pub fn pixelate(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let size = p.num("size").max(1.0) * cx.scale;
    if size <= 1.0 {
        return input;
    }
    let g = Geo::new(&input, cx);
    let (w, h) = input.size();
    let [ox, oy] = g.pt([0.5, 0.5]);
    let shape = p.text("shape");
    if shape == "hex" {
        let soft = gauss_frame(&input, size * 0.28, size * 0.28, Edge::Repeat);
        // Pointed hexagons, one `size` across.
        let (dx, dy) = (size, size * 0.866_025_4 * 2.0);
        return Frame::from_fn(w, h, |x, y| {
            let (x, y) = (x as f32 + 0.5 - ox, y as f32 + 0.5 - oy);
            let near = |ax: f32, ay: f32| {
                let (i, j) = (fl((x - ax) / dx + 0.5) as f32, fl((y - ay) / dy + 0.5) as f32);
                (i * dx + ax, j * dy + ay)
            };
            let (a, b) = (near(0.0, 0.0), near(dx * 0.5, dy * 0.5));
            let d = |c: (f32, f32)| (x - c.0) * (x - c.0) + (y - c.1) * (y - c.1);
            let ((c, dc), (o, dout)) = if d(a) < d(b) { ((a, d(a)), (b, d(b))) } else { ((b, d(b)), (a, d(a))) };
            let at = |c: (f32, f32)| bilinear(soft.pixels(), w, h, (c.0 + ox).clamp(0.5, w as f32 - 0.5), (c.1 + oy).clamp(0.5, h as f32 - 0.5));
            let main = at(c);
            // Distance to the border shared with the other grid, for a smooth edge there.
            let gap = (o.0 - c.0).hypot(o.1 - c.1).max(1e-3);
            let edge = (dout - dc) / (2.0 * gap);
            if edge < 0.5 { main.mix(at(o), 0.5 - edge) } else { main }.px()
        });
    }
    // Cells are laid out from the middle of the picture.
    let cell = |v: usize, o: f32| fl((v as f32 + 0.5 - o) / size + 0.5);
    let cols: Vec<usize> = (0..w).map(|x| (cell(x, ox) - cell(0, ox)) as usize).collect();
    let rows: Vec<usize> = (0..h).map(|y| (cell(y, oy) - cell(0, oy)) as usize).collect();
    let (nx, ny) = (cols[w - 1] + 1, rows[h - 1] + 1);
    let mut means = Buf::<4>::raw(nx, ny);
    means.rows().for_each(|(j, out)| {
        out.fill([0.0; 4]);
        let mut n = vec![0.0f32; nx];
        let (a, b) = (rows.partition_point(|r| *r < j), rows.partition_point(|r| *r <= j));
        for y in a..b {
            for (p, i) in input.row(y).iter().zip(&cols) {
                out[*i] = (V::of(&out[*i]) + V::of(p)).px();
                n[*i] += 1.0;
            }
        }
        out.iter_mut().zip(&n).for_each(|(o, n)| *o = (V::of(o) * (1.0 / n.max(1.0))).px());
    });
    let round = shape == "round";
    Frame::from_fn(w, h, |x, y| {
        let c = means.row(rows[y])[cols[x]];
        if !round {
            return c;
        }
        let u = x as f32 + 0.5 - ox - cell(x, ox) as f32 * size;
        let v = y as f32 + 0.5 - oy - cell(y, oy) as f32 * size;
        let r = (u * u + v * v).sqrt();
        let k = (size * 0.46 + 0.5 - r).clamp(0.0, 1.0);
        // Lamps on a dark wall: lit in the middle, nearly black between.
        let k = mix(0.10, 1.0 + 0.12 * (1.0 - 2.0 * r / size).max(0.0), k);
        (V::of(&c) * k).with_alpha(V::of(&c)).px()
    })
}

/// Spot shape of a print screen, and the level to cut it at for a wanted ink cover.
fn screen_levels() -> Vec<f32> {
    let n = 96;
    let mut v: Vec<f32> = (0..n * n).map(|i| (cos_turns((i % n) as f32 / n as f32) + cos_turns((i / n) as f32 / n as f32)) * 0.25 + 0.5).collect();
    v.sort_by(|a, b| b.total_cmp(a));
    (0..=256)
        .map(|i| {
            if i == 0 {
                1.02
            } else if i == 256 {
                -0.02
            } else {
                v[(i * (n * n - 1)) / 256]
            }
        })
        .collect()
}

pub fn halftone(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let size = (p.num("size").max(1.0) * cx.scale).max(0.5);
    let g = Geo::new(&input, cx);
    let (w, h) = input.size();
    let [ox, oy] = g.pt([0.5, 0.5]);
    let turn = p.num("angle");
    let (ink, paper) = (p.color("ink"), p.color("paper"));
    // Tone is read a little smoothed: whole dots stay round and the picture keeps its detail.
    let soft = gauss_frame(&input, (size * 0.16).max(0.13), (size * 0.16).max(0.13), Edge::Repeat);
    let levels = screen_levels();
    let sharp = size / 2.6;
    let axes = |degrees: f32| {
        let (s, c) = degrees.to_radians().sin_cos();
        [c / size, s / size]
    };
    // Level that the screen is cut at for a wanted cover of ink.
    let cut = |cover: f32| {
        let t = cover.clamp(0.0, 1.0) * 256.0;
        let i = (t as usize).min(255);
        mix(levels[i], levels[i + 1], t - i as f32)
    };
    // Dots grow on paper, so ink cover follows light more than the encoded value.
    let cover = |v: f32| {
        let v = v.clamp(0.0, 1.0);
        1.0 - v * (0.75 + 0.25 * v)
    };
    // Four screens at once, each turned its own way.
    let ax: [[f32; 2]; 4] = if p.text("mode") == "cmyk" { [turn - 30.0, turn + 30.0, turn - 45.0, turn].map(axes) } else { [axes(turn); 4] };
    let (c4, s4) = (V::of(&ax.map(|a| a[0])), V::of(&ax.map(|a| a[1])));
    let dots = |x: f32, y: f32, level: Px| {
        let spot = ((c4 * x + s4 * y).cos_turns() + (c4 * y - s4 * x).cos_turns()) * 0.25 + V::n(0.5);
        ((spot - V::of(&level)) * sharp + V::n(0.5)).max(V::n(0.0)).min(V::n(1.0)).px()
    };
    if p.text("mode") == "cmyk" {
        const INKS: [[f32; 3]; 3] = [[0.0, 0.66, 0.90], [0.90, 0.08, 0.50], [1.0, 0.90, 0.05]];
        let inks = INKS.map(|c| V::of(&[1.0 - c[0], 1.0 - c[1], 1.0 - c[2], 0.0]));
        let one = V::n(1.0);
        let (sheet, black) = (V::of(&paper), V::of(&ink));
        return Frame::from_fn(w, h, |x, y| {
            let p = soft.at(x, y);
            if p[3] <= 0.0 {
                return [0.0; 4];
            }
            let cmy = vv_frame::straight(p).map(cover);
            let grey = cmy[0].min(cmy[1]).min(cmy[2]);
            let dark = smooth(0.25, 1.0, grey) * grey;
            let rest = 1.0 / (1.0 - dark).max(0.05);
            let k = dots(
                x as f32 + 0.5 - ox,
                y as f32 + 0.5 - oy,
                [cut((cmy[0] - dark) * rest), cut((cmy[1] - dark) * rest), cut((cmy[2] - dark) * rest), cut(dark)],
            );
            let o = sheet * (one - inks[0] * k[0]) * (one - inks[1] * k[1]) * (one - inks[2] * k[2]);
            let kk = k[3] * ink[3];
            let a = p[3] * paper[3].max(kk);
            (o.mix(o * black, kk) * a).with_alpha(V::n(a)).px()
        });
    }
    let (a, b) = (premultiplied(paper), premultiplied(ink));
    Frame::from_fn(w, h, |x, y| {
        let p = soft.at(x, y);
        if p[3] <= 0.0 {
            return [0.0; 4];
        }
        let level = cut(cover(luma(vv_frame::straight(p))));
        let k = dots(x as f32 + 0.5 - ox, y as f32 + 0.5 - oy, [level; 4])[0];
        (a.mix(b, k) * p[3]).px()
    })
}

/// Strokes of a character on a grid 4 wide and 8 high, baseline at 6. Pairs of points.
type Glyph = &'static [[f32; 4]];

const GLYPHS: [Glyph; 42] = [
    &[],
    &[[2.0, 5.8, 2.0, 5.9]],                                                                   // .
    &[[2.0, 5.6, 1.6, 7.0]],                                                                   // ,
    &[[2.0, 1.0, 2.0, 2.2]],                                                                   // '
    &[[2.0, 3.0, 2.0, 3.1], [2.0, 5.8, 2.0, 5.9]],                                             // :
    &[[0.7, 4.0, 3.3, 4.0]],                                                                   // -
    &[[0.3, 6.6, 3.7, 6.6]],                                                                   // _
    &[[0.6, 4.4, 1.4, 3.6], [1.4, 3.6, 2.6, 4.4], [2.6, 4.4, 3.4, 3.6]],                       // ~
    &[[0.6, 3.2, 3.4, 3.2], [0.6, 4.8, 3.4, 4.8]],                                             // =
    &[[0.6, 4.0, 3.4, 4.0], [2.0, 2.4, 2.0, 5.6]],                                             // +
    &[[3.4, 0.8, 0.6, 6.6]],                                                                   // /
    &[[0.6, 0.8, 3.4, 6.6]],                                                                   // \
    &[[2.0, 0.6, 2.0, 7.0]],                                                                   // |
    &[[2.8, 0.6, 1.6, 2.2], [1.6, 2.2, 1.6, 5.2], [1.6, 5.2, 2.8, 6.8]],                       // (
    &[[1.2, 0.6, 2.4, 2.2], [2.4, 2.2, 2.4, 5.2], [2.4, 5.2, 1.2, 6.8]],                       // )
    &[[0.8, 2.6, 2.0, 5.8], [3.2, 2.6, 2.0, 5.8]],                                             // v
    &[[0.8, 5.0, 2.0, 1.4], [3.2, 5.0, 2.0, 1.4]],                                             // ^
    &[[0.8, 2.8, 3.2, 5.8], [3.2, 2.8, 0.8, 5.8]],                                             // x
    &[[3.2, 2.9, 1.2, 2.8], [1.2, 2.8, 0.8, 4.3], [0.8, 4.3, 1.2, 5.8], [1.2, 5.8, 3.2, 5.7]], // c
    &[[1.2, 2.8, 2.8, 2.8], [2.8, 2.8, 3.3, 4.3], [3.3, 4.3, 2.8, 5.8], [2.8, 5.8, 1.2, 5.8], [1.2, 5.8, 0.7, 4.3], [0.7, 4.3, 1.2, 2.8]], // o
    &[[2.0, 2.8, 2.0, 5.8], [1.0, 2.8, 2.0, 2.8], [0.9, 5.8, 3.1, 5.8], [2.0, 1.1, 2.0, 1.2]], // i
    &[[1.2, 1.0, 2.0, 1.0], [2.0, 1.0, 2.0, 5.8], [0.9, 5.8, 3.1, 5.8]],                       // l
    &[[2.0, 1.2, 2.0, 5.2], [2.0, 5.2, 3.2, 5.8], [0.9, 2.8, 3.1, 2.8]],                       // t
    &[[0.9, 1.0, 3.1, 1.0], [3.1, 1.0, 1.6, 5.9]],                                             // 7
    &[[0.7, 1.0, 3.3, 1.0], [2.0, 1.0, 2.0, 5.9]],                                             // T
    &[[1.0, 1.0, 1.0, 5.8], [1.0, 5.8, 3.2, 5.8]],                                             // L
    &[[0.8, 1.0, 2.0, 3.4], [3.2, 1.0, 2.0, 3.4], [2.0, 3.4, 2.0, 5.9]],                       // Y
    &[[0.7, 2.4, 3.3, 5.0], [3.3, 2.4, 0.7, 5.0], [0.5, 3.7, 3.5, 3.7], [2.0, 1.9, 2.0, 5.5]], // *
    &[[0.9, 1.0, 0.9, 5.9], [0.9, 1.0, 3.2, 1.0], [0.9, 3.4, 2.8, 3.4]],                       // F
    &[[0.9, 1.0, 0.9, 5.9], [0.9, 1.0, 3.2, 1.0], [0.9, 3.4, 2.8, 3.4], [0.9, 5.9, 3.2, 5.9]], // E
    &[[0.6, 5.9, 2.0, 1.0], [2.0, 1.0, 3.4, 5.9], [1.1, 4.3, 2.9, 4.3]],                       // A
    &[[0.7, 1.0, 0.7, 5.9], [3.3, 1.0, 3.3, 5.9], [0.7, 3.4, 3.3, 3.4]],                       // H
    &[[0.7, 1.0, 0.7, 5.9], [3.3, 1.0, 3.3, 5.9], [0.7, 1.0, 3.3, 5.9]],                       // N
    &[[0.7, 1.0, 3.3, 5.9], [3.3, 1.0, 0.7, 5.9]],                                             // X
    &[[0.7, 1.4, 3.3, 1.0], [3.3, 1.0, 3.3, 5.6], [3.3, 5.6, 0.7, 5.9], [0.7, 5.9, 0.7, 1.4], [3.3, 1.2, 0.7, 5.7]], // 0
    &[[0.9, 1.0, 3.1, 1.0], [3.1, 1.0, 3.1, 3.3], [3.1, 3.3, 0.9, 3.4], [0.9, 3.4, 0.9, 1.0], [0.7, 3.4, 0.7, 5.9], [0.7, 5.9, 3.3, 5.9], [3.3, 5.9, 3.3, 3.4]], // 8
    &[[1.4, 1.4, 1.0, 5.9], [3.0, 1.4, 2.6, 5.9], [0.5, 2.8, 3.6, 2.8], [0.4, 4.5, 3.5, 4.5]], // #
    &[
        [3.4, 0.9, 0.6, 6.1],
        [0.6, 1.1, 1.5, 1.1],
        [1.5, 1.1, 1.5, 2.3],
        [1.5, 2.3, 0.6, 2.3],
        [0.6, 2.3, 0.6, 1.1],
        [2.5, 4.7, 3.4, 4.7],
        [3.4, 4.7, 3.4, 5.9],
        [3.4, 5.9, 2.5, 5.9],
        [2.5, 5.9, 2.5, 4.7],
    ], // %
    &[[0.5, 5.9, 0.5, 1.0], [0.5, 1.0, 2.0, 3.8], [2.0, 3.8, 3.5, 1.0], [3.5, 1.0, 3.5, 5.9]], // M
    &[[0.4, 1.0, 1.1, 5.9], [1.1, 5.9, 2.0, 2.6], [2.0, 2.6, 2.9, 5.9], [2.9, 5.9, 3.6, 1.0]], // W
    &[
        [3.2, 1.6, 2.0, 1.0],
        [2.0, 1.0, 0.8, 1.6],
        [0.8, 1.6, 0.8, 2.8],
        [0.8, 2.8, 3.2, 4.0],
        [3.2, 4.0, 3.2, 5.3],
        [3.2, 5.3, 2.0, 5.9],
        [2.0, 5.9, 0.8, 5.3],
        [2.0, 0.3, 2.0, 6.7],
    ], // $
    &[
        [3.4, 5.9, 1.0, 5.9],
        [1.0, 5.9, 0.4, 4.8],
        [0.4, 4.8, 0.4, 2.0],
        [0.4, 2.0, 1.0, 1.0],
        [1.0, 1.0, 3.0, 1.0],
        [3.0, 1.0, 3.6, 2.0],
        [3.6, 2.0, 3.6, 4.6],
        [3.6, 4.6, 2.2, 4.7],
        [2.2, 4.7, 1.7, 3.5],
        [1.7, 3.5, 2.3, 2.6],
        [2.3, 2.6, 3.5, 2.7],
    ], // @
];

/// How dark a character is at a point of its cell, both 0 to 1.
fn stroke(g: Glyph, u: f32, v: f32, soft: f32) -> f32 {
    let (x, y) = (u * 4.0, v * 8.0);
    let mut d = 9.0f32;
    for [x0, y0, x1, y1] in g {
        let (ex, ey) = (x1 - x0, y1 - y0);
        let t = (((x - x0) * ex + (y - y0) * ey) / (ex * ex + ey * ey).max(1e-6)).clamp(0.0, 1.0);
        d = d.min((x - x0 - ex * t).hypot(y - y0 - ey * t));
    }
    ((0.40 - d) / soft + 0.5).clamp(0.0, 1.0)
}

/// Rebuilds the picture from characters. Each cell takes the character whose shape and weight come closest to what is there.
pub fn ascii(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let g = Geo::new(&input, cx);
    let (w, h) = input.size();
    let size = p.num("size").max(2.0);
    let (cw, chh) = (size * 0.56 * cx.scale, size * cx.scale);
    let (color, back, keep) = (p.color("color"), p.color("background"), p.bool("keep_color"));
    // Parts of a cell that are compared with the characters.
    const SX: usize = 3;
    const SY: usize = 5;
    let shapes: Vec<[f32; SX * SY]> = GLYPHS
        .iter()
        .map(|g| {
            std::array::from_fn(|i| {
                let mut s = 0.0;
                for a in 0..36 {
                    s += stroke(
                        g,
                        ((i % SX) as f32 + ((a % 6) as f32 + 0.5) / 6.0) / SX as f32,
                        ((i / SX) as f32 + ((a / 6) as f32 + 0.5) / 6.0) / SY as f32,
                        0.3,
                    );
                }
                s / 36.0
            })
        })
        .collect();
    let heaviest = shapes.iter().map(|s| s.iter().sum::<f32>()).fold(0.0, f32::max) / (SX * SY) as f32;
    let (nx, ny) = ((g.iw / cw).ceil().max(1.0) as usize, (g.ih / chh).ceil().max(1.0) as usize);
    // Averages over the parts, on a grid that is the same for preview and export.
    let parts = {
        let mut b = Buf::<4>::raw(nx * SX, ny * SY);
        let (kx, ky) = (cw / SX as f32, chh / SY as f32);
        let soft = gauss_frame(&input, (kx * 0.45).max(0.13), (ky * 0.45).max(0.13), Edge::Repeat);
        b.rows().for_each(|(y, r)| {
            for (x, o) in r.iter_mut().enumerate() {
                *o = bilinear(soft.pixels(), w, h, (g.m + (x as f32 + 0.5) * kx).min(w as f32 - 0.5), (g.m + (y as f32 + 0.5) * ky).min(h as f32 - 0.5)).px();
            }
        });
        b
    };
    let cells: Vec<(u8, Px)> = (0..nx * ny)
        .into_par_iter()
        .map(|i| {
            let (cx, cy) = (i % nx, i / nx);
            let mut c = V::n(0.0);
            let mut want = [0.0f32; SX * SY];
            for (k, o) in want.iter_mut().enumerate() {
                let p = parts.row(cy * SY + k / SX)[cx * SX + k % SX];
                c += V::of(&p);
                *o = luma([p[0], p[1], p[2]]).clamp(0.0, 1.0);
            }
            let c = (c * (1.0 / (SX * SY) as f32)).px();
            let mean = want.iter().sum::<f32>() / (SX * SY) as f32;
            // Local contrast is raised so that shapes win over plain weight at edges.
            let want = want.map(|v| ((mean + (v - mean) * 1.8).clamp(0.0, 1.0)).powf(1.25) * heaviest * 1.25);
            let total: f32 = want.iter().sum();
            let mut best = (f32::MAX, 0);
            for (n, s) in shapes.iter().enumerate() {
                let (mut e, mut t) = (0.0, 0.0);
                for (a, b) in s.iter().zip(&want) {
                    e += (a - b) * (a - b);
                    t += a;
                }
                let e = e + (t - total) * (t - total) * 0.12;
                if e < best.0 {
                    best = (e, n);
                }
            }
            (best.1 as u8, c)
        })
        .collect();
    let (gw, gh) = (cw.ceil() as usize + 1, chh.ceil() as usize + 1);
    let soft = (4.0 / cw).max(8.0 / chh);
    // Tiny previews average over the pixel, larger ones draw the stroke itself.
    let n = if chh < 12.0 { 3 } else { 1 };
    let sheet: Vec<Plane> = GLYPHS
        .iter()
        .map(|g| {
            Plane::from_fn(gw, gh, |x, y| {
                let mut s = 0.0;
                for a in 0..n * n {
                    let (u, v) = (((a % n) as f32 + 0.5) / n as f32, ((a / n) as f32 + 0.5) / n as f32);
                    s += stroke(g, (x as f32 + u) / cw, (y as f32 + v) / chh, soft);
                }
                [s / (n * n) as f32]
            })
        })
        .collect();
    let (ink, ground) = (premultiplied(color), premultiplied(back));
    let m = g.m as usize;
    let mut out = Frame::new(w, h);
    out.rows_mut().for_each(|(y, row)| {
        if y < m || y >= h - m {
            return;
        }
        let cy = (((y - m) as f32 + 0.5) / chh) as usize;
        let gy = (y - m) as i32 - (cy as f32 * chh).round() as i32;
        let gy = gy.clamp(0, gh as i32 - 1) as usize;
        for (x, o) in row.iter_mut().enumerate().take(w - m).skip(m) {
            let i = (((x - m) as f32 + 0.5) / cw) as usize;
            let gx = ((x - m) as i32 - (i as f32 * cw).round() as i32).clamp(0, gw as i32 - 1) as usize;
            let (n, c) = &cells[cy.min(ny - 1) * nx + i.min(nx - 1)];
            let k = sheet[*n as usize].line(gy)[gx];
            let a = input.at(x, y)[3];
            let pen = if keep {
                // Characters are thin, so their colour is lifted to keep the picture as bright as it was.
                let top = c[0].max(c[1]).max(c[2]).max(1e-4);
                let lift = (top.powf(0.4) / top).min(4.0);
                V::of(&[c[0] * lift, c[1] * lift, c[2] * lift, 1.0])
            } else {
                ink
            };
            *o = (ground.mix(pen, k) * a).px();
        }
    });
    out
}
