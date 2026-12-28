//! Effects that use other moments.

use super::EffectContext;
use super::simd::V;
use rayon::prelude::*;
use vv_frame::Frame;

pub fn echo(input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let (n, gap) = (p.num("count").round().clamp(0.0, 30.0) as usize, p.get("gap").num().max(1.0));
    let (decay, mode) = (p.num("decay").clamp(0.0, 1.0), p.text("mode"));
    if n == 0 || decay <= 0.0 {
        return input;
    }
    let size = input.size();
    let past = (1..=n).map_while(|i| (cx.other)(cx.frame - gap * i as f64).filter(|f| f.size() == size).map(|f| (f, decay.powi(i as i32))));
    let mut out = input;
    if mode != "blend" {
        for (f, k) in past {
            out.rows_mut().for_each(|(y, row)| {
                for (o, s) in row.iter_mut().zip(f.row(y)) {
                    let (a, b) = (V::of(o), V::of(s) * k);
                    *o = if mode == "add" { (a + b).with_alpha((a + b).min(V::n(1.0))) } else { a.max(b) }.px();
                }
            });
        }
        return out;
    }
    let (w, h) = out.size();
    let mut trail = Frame::new(w, h);
    let mut total = 0.0;
    for (f, k) in past {
        trail.rows_mut().for_each(|(y, row)| row.iter_mut().zip(f.row(y)).for_each(|(o, s)| *o = (V::of(o) + V::of(s) * k).px()));
        total += k;
    }
    if total <= 0.0 {
        return out;
    }
    let share = total / (1.0 + total);
    out.rows_mut().for_each(|(y, row)| {
        for (o, t) in row.iter_mut().zip(trail.row(y)) {
            let t = V::of(t) * (1.0 / total);
            let (a, ta) = (o[3], t.px()[3]);
            // Solid pictures average. Where the layer is empty now, the trail shows behind it.
            *o = (V::of(o) * (1.0 - share * ta) + t * (share + (1.0 - share) * (1.0 - a))).px();
        }
    });
    out
}

pub fn strobe(mut input: Frame, cx: &EffectContext) -> Frame {
    let p = &cx.params;
    let phase = (cx.seconds * p.get("rate").num()).rem_euclid(1.0) as f32;
    if phase < p.num("duty") || p.num("duty") >= 1.0 {
        return input;
    }
    match p.text("mode").as_str() {
        "white" => input.map(|p| [p[3], p[3], p[3], p[3]]),
        "clear" => input.map(|_| [0.0; 4]),
        "invert" => input.map(|p| [(p[3] - p[0]).max(0.0), (p[3] - p[1]).max(0.0), (p[3] - p[2]).max(0.0), p[3]]),
        _ => input.map(|p| [0.0, 0.0, 0.0, p[3]]),
    }
    input
}

pub fn posterize_time(input: Frame, cx: &EffectContext) -> Frame {
    let rate = cx.params.get("fps").num().max(0.1);
    if rate >= cx.fps {
        return input;
    }
    // The small number absorbs rounding, so a frame that starts a step belongs to it.
    let step = (cx.frame / cx.fps * rate + 1e-6).floor();
    let held = (step / rate * cx.fps - 1e-6).ceil().max(0.0);
    if (held - cx.frame).abs() < 1e-6 {
        return input;
    }
    match (cx.other)(held) {
        Some(f) if f.size() == input.size() => (*f).clone(),
        _ => input,
    }
}
