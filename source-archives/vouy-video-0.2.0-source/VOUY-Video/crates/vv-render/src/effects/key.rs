//! Keys and mattes.

use super::EffectContext;
use super::blur::{defocus, gauss_buf, grow, shrink};
use super::matte::{bleed, choke, feather, fill, refine};
use super::simd::V;
use super::util::*;
use rayon::prelude::*;
use std::sync::Arc;
use vv_core::{ColorMode, MediaInfo, MediaItem, MediaKind};
use vv_frame::{Frame, luma, straight};

#[inline(always)]
fn chroma(c: [f32; 3]) -> (f32, [f32; 2]) {
    let y = luma(c);
    (y, [(c[2] - y) / 1.8556, (c[0] - y) / 1.5748])
}

#[inline(always)]
fn color(y: f32, c: [f32; 2]) -> [f32; 3] {
    let (r, b) = (y + 1.5748 * c[1], y + 1.8556 * c[0]);
    [r, (y - 0.2126 * r - 0.0722 * b) / 0.7152, b]
}

fn show(matte: &Plane) -> Frame {
    let mut out = Frame::raw(matte.w, matte.h);
    out.rows_mut().for_each(|(y, r)| r.iter_mut().zip(matte.line(y)).for_each(|(o, a)| *o = [*a, *a, *a, 1.0]));
    out
}

pub fn chroma_key(mut input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let k = p.color("color");
    let k = [k[0], k[1], k[2]];
    let (ky, kc) = chroma(k);
    let ks = (kc[0] * kc[0] + kc[1] * kc[1]).sqrt();
    if ks < 0.02 {
        // A grey screen has no colour to key on.
        return input;
    }
    // Axes along and across the screen colour, scaled so the screen itself lies at 1.
    let (u, v) = ([kc[0] / (ks * ks), kc[1] / (ks * ks)], [-kc[1] / (ks * ks), kc[0] / (ks * ks)]);
    let gone = (1.0 - p.num("tolerance")).max(0.02);
    let soft = p.num("softness").max(0.0);
    // Softness opens the ramp toward the picture without ever reaching neutral colours.
    let kept = gone * (1.0 - soft / (soft + 0.04)).max(0.02);
    let (w, h) = input.size();

    let mut tone = Buf::<2>::raw(w, h);
    tone.rows().for_each(|(y, r)| {
        for (o, p) in r.iter_mut().zip(input.row(y)) {
            let (y, c) = chroma(straight(*p));
            // Shaded parts of the screen carry less colour. Scaling by brightness brings them back to the same place.
            let lift = (y / ky).clamp(0.3, 1.0);
            let lift = 1.0 / (lift * (0.35 + 0.65 * lift)).sqrt();
            *o = [(c[0] * u[0] + c[1] * u[1]) * lift, (c[0] * v[0] + c[1] * v[1]) * lift];
        }
    });
    // Camera colour is stored at half size, so a small tent hides its steps. Brightness stays sharp.
    let mut screen = Plane::raw(w, h);
    screen.lines().for_each(|(y, r)| {
        let rows = [tone.row(y.saturating_sub(1)), tone.row(y), tone.row((y + 1).min(h - 1))];
        let col = |x: usize| {
            let (a, b, c) = (rows[0][x], rows[1][x], rows[2][x]);
            [a[0] + 2.0 * b[0] + c[0], a[1] + 2.0 * b[1] + c[1]]
        };
        let (mut a, mut b) = (col(0), col(0));
        for (x, o) in r.iter_mut().enumerate() {
            let c = col((x + 1).min(w - 1));
            let t = [(a[0] + 2.0 * b[0] + c[0]) / 16.0, (a[1] + 2.0 * b[1] + c[1]) / 16.0];
            *o = t[0] - t[1].abs();
            (a, b) = (b, c);
        }
    });
    // Cameras store colour at half size or less. Fitting it to the brightness around each pixel brings single hairs back.
    let screen = refine(&Plane::of(&input, |p| luma([p[0], p[1], p[2]])), &screen, (3.0 * cx.scale).max(1.2), 0.000_25);
    let mut matte = Plane::raw(w, h);
    let k1 = 1.0 / (gone - kept).max(1e-3);
    matte.lines().for_each(|(y, r)| r.iter_mut().zip(screen.line(y)).for_each(|(o, s)| *o = ((gone - s) * k1).clamp(0.0, 1.0)));
    let matte = feather(choke(matte, p.num("choke") * cx.scale), p.num("feather") * cx.scale, Edge::Repeat);
    if p.bool("show_matte") {
        return show(&matte);
    }
    let spill = (p.num("spill") / 100.0).clamp(0.0, 1.0);
    let unmix = (spill * 1.6).min(1.0);
    let kv = V::of(&[k[0], k[1], k[2], 0.0]);
    // Green and blue screens stain one channel, which may not rise above the other two. Other colours are drawn back toward grey.
    let top = if k[1] > k[0].max(k[2]) {
        Some((1, 0, 2))
    } else if k[2] > k[0].max(k[1]) {
        Some((2, 0, 1))
    } else {
        None
    };
    input.rows_mut().for_each(|(y, row)| {
        for ((p, a), s) in row.iter_mut().zip(matte.line(y)).zip(screen.line(y)) {
            if *a <= 0.0 {
                *p = [0.0; 4];
                continue;
            }
            let whole = p[3];
            let mut c = straight(*p);
            if spill > 0.0 {
                // Takes the screen's share out of edge pixels, so hair and motion blur keep their own colour.
                let a4 = a * a * a * a;
                let s = s.clamp(0.0, 0.88) * unmix * (1.0 - a4 * a4);
                if s > 0.0 {
                    let q = ((V::of(&[c[0], c[1], c[2], 0.0]) - kv * s) * (1.0 / (1.0 - s))).max(V::n(0.0)).px();
                    c = [q[0], q[1], q[2]];
                }
                if let Some((i, j, l)) = top {
                    let limit = mix(c[j].max(c[l]), (c[j] + c[l]) * 0.5, spill);
                    let extra = c[i] - limit;
                    if extra > 0.0 {
                        // Part of the light that is taken comes back as grey, so the skin near the edge does not turn dark.
                        let back = extra * 0.25 * spill;
                        c[i] -= extra * unmix;
                        c = c.map(|v| v + back);
                    }
                } else {
                    let (y, q) = chroma(c);
                    let (along, side) = (q[0] * u[0] + q[1] * u[1], q[0] * v[0] + q[1] * v[1]);
                    let extra = (along - side.abs() * 0.5).max(0.0) * spill;
                    if extra > 0.0 {
                        c = color((y - ky * extra * 0.4).max(0.0), [q[0] - kc[0] * extra, q[1] - kc[1] * extra]).map(|v| v.max(0.0));
                    }
                }
            }
            let a = a * whole;
            *p = [c[0] * a, c[1] * a, c[2] * a, a];
        }
    });
    input
}

pub fn luma_key(mut input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let (low, high, invert) = (p.num("low"), p.num("high"), p.bool("invert"));
    let (low, high) = (low.min(high), low.max(high));
    if high <= 0.0 && !invert {
        return input;
    }
    input.map(|p| {
        let k = smooth(low, high, luma(straight(p)));
        (V::of(&p) * if invert { 1.0 - k } else { k }).px()
    });
    input
}

/// Loads a still picture by path, stretched to a size.
fn still(path: &str, w: usize, h: usize, cx: &EffectContext) -> Option<Frame> {
    if path.is_empty() {
        return None;
    }
    let info = MediaInfo { has_video: true, ..Default::default() };
    let item = MediaItem {
        id: 0,
        name: String::new(),
        path: path.into(),
        kind: MediaKind::Image,
        info,
        bin: None,
        tags: vec![],
        rating: 0,
        label: 0,
        proxy: None,
        transcript: None,
        analysis: None,
        credit: None,
        waiting: None,
        input: None,
        offset: 0.0,
        rights: None,
    };
    let f: Arc<Frame> = cx.sources.picture(&item, 0.0, (w, h), if cx.hdr { ColorMode::Hdr10 } else { ColorMode::Rec709 })?;
    Some(f.resized(w, h))
}

pub fn difference_key(mut input: Frame, cx: &EffectContext) -> Frame {
    let g = Geo::new(&input, cx);
    let (w, h, m) = (g.iw as usize, g.ih as usize, g.m as usize);
    let Some(plate) = still(&cx.params.text("plate"), w, h, cx) else { return input };
    let (tol, soft) = (cx.params.num("tolerance"), cx.params.num("softness").max(0.004));
    // Averaging the difference over a few pixels tells noise from a real change.
    let diff = Buf::<4>::from_fn(w, h, |x, y| {
        let (a, b) = (straight(input.at(x + m, y + m)), straight(plate.at(x, y)));
        let ((ya, ca), (yb, cb)) = (chroma(a), chroma(b));
        [ya - yb, (ca[0] - cb[0]) * 1.8, (ca[1] - cb[1]) * 1.8, 0.0]
    });
    let diff = gauss_buf(&diff, (1.2 * cx.scale).max(0.3), Edge::Repeat);
    let mut found = Plane::raw(w, h);
    found
        .lines()
        .for_each(|(y, r)| r.iter_mut().zip(diff.row(y)).for_each(|(o, d)| *o = smooth(tol, tol + soft, (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt())));
    drop(diff);
    // Colours from well inside the subject spread over its edge. With them and the plate known, each edge pixel shows how much of either it holds.
    let core = Plane::from_fn(w, h, |x, y| {
        let (a, b) = (straight(input.at(x + m, y + m)), plate.at(x, y));
        let far = (a[0] - b[0]).abs().max((a[1] - b[1]).abs()).max((a[2] - b[2]).abs());
        // The plate seen between strands of hair is not the inside of anything.
        [found.line(y)[x].min(smooth(tol, tol + soft, far * 1.2))]
    });
    let mut core = choke(core, 2.5 * cx.scale);
    core.lines().for_each(|(_, r)| r.iter_mut().for_each(|v| *v = smooth(0.6, 1.0, *v)));
    let mut own = Buf::<4>::raw(w, h);
    own.rows().for_each(|(y, r)| {
        for (x, (o, k)) in r.iter_mut().zip(core.line(y)).enumerate() {
            *o = if *k > 0.0 { (V::of(&input.at(x + m, y + m)) * *k).px() } else { [0.0; 4] };
        }
    });
    let own = fill(shrink(own.px(), w, h, 2, 2, Edge::Repeat));
    let (ow, oh) = (own.w, own.h);
    paint(&mut input, |x, y, p| {
        let (x, y) = (x as i32 - m as i32, y as i32 - m as i32);
        if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
            return;
        }
        let (x, y) = (x as usize, y as usize);
        let (k, sure) = (found.line(y)[x], core.line(y)[x]);
        if sure >= 1.0 {
            return;
        }
        if k <= 0.0 {
            *p = [0.0; 4];
            return;
        }
        let b = V::of(&plate.at(x, y)) * p[3];
        let f = bilinear(own.px(), ow, oh, (x as f32 + 0.5) * 0.5, (y as f32 + 0.5) * 0.5) * p[3];
        let (line, here) = ((f - b).px(), (V::of(p) - b).px());
        let long = line[0] * line[0] + line[1] * line[1] + line[2] * line[2];
        let share = if long > 0.004 { ((line[0] * here[0] + line[1] * here[1] + line[2] * here[2]) / long).clamp(0.0, 1.0) } else { k };
        let a = mix(share * smooth(0.0, 0.5, k), 1.0, sure);
        let own = (V::of(p) - b * (1.0 - a)).max(V::n(0.0));
        *p = own.min(V::n(a * 1.5)).with_alpha(V::n(p[3] * a)).px();
    });
    input
}

pub fn matte_choke(input: Frame, cx: &EffectContext) -> Frame {
    let (r, f) = (cx.params.num("amount") * cx.scale, cx.params.num("feather").max(0.0) * cx.scale);
    if r.abs() < 0.02 && f < 0.24 {
        return input;
    }
    let matte = feather(choke(Plane::of(&input, |p| p[3]), r), f, Edge::Repeat);
    remask(input, &matte, r < 0.0 || f > 0.0)
}

/// Gives a layer a new alpha. With `wider` the colour is first drawn outward to fill what the old alpha hid.
fn remask(input: Frame, matte: &Plane, wider: bool) -> Frame {
    let mut out = if wider { bleed(&input) } else { input };
    out.rows_mut().for_each(|(y, row)| {
        for (p, a) in row.iter_mut().zip(matte.line(y)) {
            let k = if p[3] > 1e-5 { a / p[3] } else { 0.0 };
            // Without fill the old alpha is the most there can be.
            let k = if wider { k } else { k.min(1.0) };
            *p = (V::of(p) * k).with_alpha(V::n(if p[3] > 1e-5 { p[3] * k } else { 0.0 })).px();
        }
    });
    out
}

/// Finds the subject without a model, from the centre, the colours of the border and movement. Coarse, 0 to 1.
fn guess(input: &Frame, g: &Geo, cx: &EffectContext) -> Plane {
    let step = ((g.iw.max(g.ih) / 200.0).round() as usize).max(1);
    let small = |f: &Frame| {
        let (w, h, m) = (g.iw as usize, g.ih as usize, g.m as usize);
        let mut b = Buf::<4>::raw(w, h);
        b.rows().for_each(|(y, r)| r.copy_from_slice(&f.row(y + m)[m..m + w]));
        shrink(b.px(), w, h, step, step, Edge::Repeat)
    };
    let now = small(input);
    let (w, h) = (now.w, now.h);
    let mut moved = Plane::from_fn(w, h, |_, _| [0.0]);
    if !cx.draft {
        for d in [-12.0, -5.0, 5.0, 12.0] {
            if let Some(f) = (cx.other)(cx.frame + d).filter(|f| f.size() == input.size()) {
                let then = small(&f);
                moved.lines().for_each(|(y, r)| {
                    for ((o, a), b) in r.iter_mut().zip(now.row(y)).zip(then.row(y)) {
                        *o = o.max((a[0] - b[0]).abs().max((a[1] - b[1]).abs()).max((a[2] - b[2]).abs()));
                    }
                });
            }
        }
        moved = gauss_buf(&moved, w as f32 * 0.012 + 0.5, Edge::Repeat);
    }
    // A camera move changes everything, and then movement says nothing about the subject.
    let edge = |x: usize, y: usize| x < w / 14 + 1 || x >= w - w / 14 - 1 || y < h / 14 + 1;
    let count = (w * h) as f32;
    let drift = {
        let v: Vec<f32> = (0..w * h).filter(|i| edge(i % w, i / w)).map(|i| moved.flat()[i]).collect();
        v.iter().sum::<f32>() / v.len().max(1) as f32
    };
    let light = Plane::from_fn(w, h, |x, y| {
        let p = now.row(y)[x];
        [luma([p[0], p[1], p[2]])]
    });
    const B: [usize; 3] = [16, 24, 24];
    let bins = B[0] * B[1] * B[2];
    let bin: Vec<[f32; 3]> = now
        .px()
        .iter()
        .map(|p| {
            let (y, c) = chroma(straight(*p));
            [(y * B[0] as f32).clamp(0.0, 15.0), ((c[0] * 1.6 + 0.5) * B[1] as f32).clamp(0.0, 23.0), ((c[1] * 1.6 + 0.5) * B[2] as f32).clamp(0.0, 23.0)]
        })
        .collect();
    let at = |b: &[f32; 3]| (b[0] as usize * B[1] + b[1] as usize) * B[2] + b[2] as usize;
    let place = Plane::from_fn(w, h, |x, y| {
        let (u, v) = ((x as f32 + 0.5) / w as f32 - 0.5, (y as f32 + 0.5) / h as f32 - 0.58);
        [(-(u * u * 9.0 + (v * v) * if v > 0.0 { 1.5 } else { 7.0 })).exp()]
    });
    let mut mask = Plane::from_fn(w, h, |x, y| {
        let m = ((moved.line(y)[x] - drift * 1.6 - 0.015) * 9.0).clamp(0.0, 1.0);
        [if edge(x, y) { 0.0 } else { (place.line(y)[x] * 0.75 + m * 0.6).min(1.0) }]
    });
    for _ in 0..5 {
        let mut hist = [vec![1e-3f32; bins], vec![1e-3f32; bins]];
        for (i, b) in bin.iter().enumerate() {
            let m = mask.flat()[i];
            hist[0][at(b)] += m;
            hist[1][at(b)] += (1.0 - m) * if edge(i % w, i / w) { 2.0 } else { 1.0 };
        }
        // Spreads counts to close colours.
        for hist in &mut hist {
            for stride in [1, B[2], B[2] * B[1]] {
                let old = hist.clone();
                for i in 0..bins {
                    let (a, b) = (if i >= stride { old[i - stride] } else { 0.0 }, if i + stride < bins { old[i + stride] } else { 0.0 });
                    hist[i] = old[i] * 0.5 + (a + b) * 0.25;
                }
            }
        }
        let total = [hist[0].iter().sum::<f32>().max(count * 0.02), hist[1].iter().sum::<f32>()];
        let next = Plane::from_fn(w, h, |x, y| {
            let i = y * w + x;
            let k = at(&bin[i]);
            let (f, b) = (hist[0][k] / total[0], hist[1][k] / total[1]);
            let c = (f / (f + b)).clamp(0.02, 0.98);
            let s = (place.flat()[i] * 0.8 + 0.12 + ((moved.flat()[i] - drift * 1.6) * 6.0).clamp(0.0, 0.5)).clamp(0.03, 0.95);
            let odds = (c / (1.0 - c)).ln() * 1.2 + (s / (1.0 - s)).ln() * 0.9;
            [1.0 / (1.0 + (-odds).exp())]
        });
        mask = refine(&light, &next, w as f32 * 0.03 + 1.0, 0.002);
    }
    mask
}

pub fn remove_background(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let g = Geo::new(&input, cx);
    let (iw, ih, m) = (g.iw as usize, g.ih as usize, g.m as usize);
    let found = cx.media.and_then(|(item, t)| cx.sources.subject(item, t, (iw, ih)));
    let light = {
        let mut l = Plane::raw(iw, ih);
        l.lines().for_each(|(y, r)| r.iter_mut().zip(&input.row(y + m)[m..]).for_each(|(o, p)| *o = luma([p[0], p[1], p[2]])));
        l
    };
    let short = g.short();
    let (rough, rate) = match &found {
        Some(f) => (Plane::of(f, |p| p[3]), f.width() as f32 / iw as f32),
        None => {
            let c = guess(&input, &g, cx);
            let r = c.w as f32 / iw as f32;
            (c, r)
        }
    };
    let (kx, ky) = (rough.w as f32 / iw as f32, rough.h as f32 / ih as f32);
    let mask = Plane::from_fn(iw, ih, |x, y| [rough.sample((x as f32 + 0.5) * kx, (y as f32 + 0.5) * ky)[0]]);
    // A mask smaller than the picture is fitted to the edges in the picture.
    let mask = if rate < 0.9 { refine(&light, &mask, (1.6 / rate).clamp(2.0, short * 0.03 + 2.0), 0.0006) } else { mask };
    let at = p.num("threshold").clamp(0.0, 1.0);
    let band = if found.is_some() { 0.32 } else { 0.22 };
    let (lo, hi) = ((at - band).max(-0.001), (at + band).min(1.001));
    let mut mask = mask;
    mask.map(|v| smooth(lo, hi, v));
    let mask = feather(mask, p.num("feather").max(0.0) * cx.scale, Edge::Repeat);
    let full = if m == 0 {
        mask
    } else {
        Plane::from_fn(input.width(), input.height(), |x, y| if x < m || y < m || x >= m + iw || y >= m + ih { [0.0] } else { [mask.line(y - m)[x - m]] })
    };
    match p.text("output").as_str() {
        "matte" => {
            let mut out = show(&full);
            out.rows_mut().for_each(|(y, r)| r.iter_mut().zip(input.row(y)).for_each(|(o, p)| *o = (V::of(o) * p[3]).px()));
            out
        }
        "background" => cut(input, &full, true),
        "blur" => {
            let behind = cut(input.clone(), &full, true);
            let r = p.num("blur").max(0.0) * cx.scale;
            // The subject is left out of the blur, so it casts no glow around itself.
            let mut soft = if r > 0.2 { defocus(bleed(&behind), r * 0.7, 0.6, 0) } else { input.clone() };
            let front = inner(input, &full, cx.scale);
            soft.rows_mut().for_each(|(y, r)| {
                for ((o, f), a) in r.iter_mut().zip(front.row(y)).zip(full.line(y)) {
                    *o = (V::of(o) * (f[3] * (1.0 - a)) + V::of(f) * *a).px();
                }
            });
            soft
        }
        _ => {
            let mut f = inner(input, &full, cx.scale);
            f.rows_mut().for_each(|(y, r)| r.iter_mut().zip(full.line(y)).for_each(|(p, a)| *p = (V::of(p) * *a).px()));
            f
        }
    }
}

fn cut(mut f: Frame, a: &Plane, invert: bool) -> Frame {
    f.rows_mut().for_each(|(y, r)| r.iter_mut().zip(a.line(y)).for_each(|(p, a)| *p = (V::of(p) * if invert { 1.0 - a } else { *a }).px()));
    f
}

/// Replaces colour in soft edges with colour from inside the subject, which removes the rim of the old background.
fn inner(mut f: Frame, a: &Plane, scale: f32) -> Frame {
    let (w, h) = f.size();
    let mut core = Buf::<4>::raw(w, h);
    core.rows().for_each(|(y, r)| r.iter_mut().zip(f.row(y)).zip(a.line(y)).for_each(|((o, p), a)| *o = (V::of(p) * ramp(0.75, 1.0, *a)).px()));
    let k = ((4.0 * scale) as usize).clamp(1, 16);
    let low = gauss_buf(&shrink(core.px(), w, h, k, k, Edge::Repeat), 1.6, Edge::Repeat);
    let mut wide = Buf::<4>::raw(w, h);
    if k == 1 {
        wide.px_mut().copy_from_slice(low.px())
    } else {
        grow(&low, k, k, w, h, wide.px_mut(), Edge::Repeat)
    }
    f.rows_mut().for_each(|(y, r)| {
        for ((p, c), a) in r.iter_mut().zip(wide.row(y)).zip(a.line(y)) {
            if *a > 0.0 && *a < 1.0 && c[3] > 0.02 && p[3] > 0.0 {
                let own = V::of(c) * (p[3] / c[3]);
                *p = V::of(p).mix(own, (1.0 - a) * 0.75).with_alpha(V::of(p)).px();
            }
        }
    });
    f
}

/// Colour behind a shape, moved and softened. Used for shadows.
pub fn silhouette(input: &Frame, dx: f32, dy: f32, sigma: f32) -> Plane {
    let (w, h) = input.size();
    let a = Plane::of(input, |p| p[3]);
    let s = if sigma > 0.12 { gauss_buf(&a, sigma, Edge::Clear) } else { a };
    let (ix, iy) = (fl(-dx), fl(-dy));
    let (fx, fy) = (-dx - ix as f32, -dy - iy as f32);
    let mut out = Plane::raw(w, h);
    out.lines().for_each(|(y, r)| {
        let row = |j: i32| {
            let y = y as i32 + iy + j;
            (y >= 0 && y < h as i32).then(|| s.line(y as usize))
        };
        let (a, b) = (row(0), row(1));
        let g = |r: Option<&[f32]>, x: i32| r.map_or(0.0, |r| if x >= 0 && x < w as i32 { r[x as usize] } else { 0.0 });
        for (x, o) in r.iter_mut().enumerate() {
            let x = x as i32 + ix;
            *o = mix(mix(g(a, x), g(a, x + 1), fx), mix(g(b, x), g(b, x + 1), fx), fy);
        }
    });
    out
}
