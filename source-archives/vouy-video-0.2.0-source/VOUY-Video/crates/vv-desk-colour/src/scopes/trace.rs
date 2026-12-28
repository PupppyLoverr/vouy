//! The traces of the scopes, without lines and numbers. The panel draws those itself, sharp at any size and in the unit
//! that is wanted. The method is that of `vv_render::scopes`, which draws finished pictures for agents.

use vv_engine::frame::color::{from_linear, to_linear};
use vv_engine::frame::{Frame, luma, straight};

/// Light of the value 1, in nits.
pub const WHITE: f32 = vv_engine::frame::color::REFERENCE_NITS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wave {
    Luma,
    Parade,
    Overlay,
}

/// What the scale of a waveform counts in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    #[default]
    Percent,
    Ire,
    Nits,
}

impl Unit {
    pub const ALL: [(Unit, &'static str); 3] = [(Unit::Percent, "Percent"), (Unit::Ire, "IRE"), (Unit::Nits, "Nits")];
}

/// The values a waveform shows, and its lines.
#[derive(Clone, Debug, PartialEq)]
pub struct Scale {
    pub low: f32,
    pub high: f32,
    /// Value, name, and whether the line matters most.
    pub marks: Vec<(f32, String, bool)>,
}

impl Scale {
    /// `peak` is the brightest value of an HDR picture, or nothing for a normal one.
    pub fn new(unit: Unit, hdr: bool) -> Self {
        let nits = |n: f32| from_linear(n / WHITE);
        let (low, high) = if hdr { (-0.04, nits(1000.) + 0.06) } else { (-0.05, 1.09) };
        let marks = match unit {
            Unit::Nits if hdr => [0., 10., 50., 100., 203., 400., 1000.].map(|n| (nits(n), format!("{n}"), n == 0. || n == 203. || n == 1000.)).to_vec(),
            Unit::Nits => [0., 10., 50., 100., 203.].map(|n| (nits(n), format!("{n}"), n == 0. || n == 203.)).to_vec(),
            _ if hdr => [0., 50., 100., 150., 200.].map(|n| (n / 100., format!("{n}"), n == 0. || n == 100.)).to_vec(),
            _ => [0., 25., 50., 75., 100.].map(|n| (n / 100., format!("{n}"), n == 0. || n == 100.)).to_vec(),
        };
        Self { low, high, marks: marks.into_iter().filter(|m| m.0 <= high).collect() }
    }

    /// Where a value stands, from the top: 0 to 1.
    pub fn place(&self, v: f32) -> f32 {
        (self.high - v) / (self.high - self.low)
    }

    /// The value at a place, in words.
    pub fn read(&self, place: f32, unit: Unit) -> String {
        let v = self.high - place * (self.high - self.low);
        match unit {
            Unit::Nits => format!("{:.0} nits", to_linear(v.max(0.)) * WHITE),
            Unit::Ire => format!("{:.0} IRE", v * 100.),
            Unit::Percent => format!("{:.0} %", v * 100.),
        }
    }
}

/// How many points of the picture are read at most. Enough for a smooth trace, and fast enough for playback.
const SAMPLES: usize = 260_000;

/// Draws the trace on a clear picture. `gain` makes it brighter or darker, 1 being normal.
pub fn trace(f: &Frame, w: usize, h: usize, what: Wave, scale: &Scale, gain: f32) -> Frame {
    let parts = if what == Wave::Luma { 1 } else { 3 };
    let gap = if what == Wave::Parade { (w / 80).max(3) } else { 0 };
    let lanes = if what == Wave::Parade { 3 } else { 1 };
    let wide = w.saturating_sub(gap * (lanes - 1)) / lanes;
    let mut out = Frame::new(w.max(1), h.max(1));
    let (fw, fh) = f.size();
    if wide < 2 || h < 2 || fw == 0 || fh == 0 {
        return out;
    }
    let sub = (fw / wide).clamp(1, 3);
    let rows = (SAMPLES / (wide * sub)).clamp(1, fh);
    let k = (h - 1) as f32 / (scale.high - scale.low);
    let mut hits = vec![0_f32; wide * h * parts];
    hits.chunks_mut(h * parts).enumerate().for_each(|(x, hits)| {
        for s in 0..sub {
            let sx = (((x * sub + s) as f32 + 0.5) * fw as f32 / (wide * sub) as f32) as usize;
            for j in 0..rows {
                let p = f.at(sx.min(fw - 1), (2 * j + 1) * fh / (2 * rows));
                if p[3] <= 0. {
                    continue;
                }
                let c = if p[3] >= 1. { [p[0], p[1], p[2]] } else { straight(p) };
                let v = if parts == 1 { [luma(c), 0., 0.] } else { c };
                for (n, v) in v.iter().take(parts).enumerate() {
                    let y = ((scale.high - v) * k).max(0.).min((h - 1) as f32);
                    let (i, part) = (y as usize, y.fract());
                    hits[n * h + i] += (1. - part) * p[3];
                    hits[n * h + (i + 1).min(h - 1)] += part * p[3];
                }
            }
        }
        // Eight bit pictures leave gaps between their levels on a tall plot.
        let spread = (k / 255.).ceil() as usize;
        if spread > 1 {
            for col in hits.chunks_exact_mut(h) {
                let copy = col.to_vec();
                for (y, o) in col.iter_mut().enumerate() {
                    let (a, b) = (y.saturating_sub(spread / 2), (y + spread / 2).min(h - 1));
                    *o = copy[a..=b].iter().sum::<f32>() / (b - a + 1) as f32;
                }
            }
        }
    });
    let mean = (rows * sub) as f32 / h as f32;
    let colors: [[f32; 3]; 3] = if parts == 1 { [[0.78, 0.92, 0.85]; 3] } else { [[1., 0.32, 0.28], [0.34, 0.92, 0.46], [0.36, 0.56, 1.]] };
    let overlay = what == Wave::Overlay;
    let strength = |n: f32| strength(n, mean, gain);
    out.pixels_mut().chunks_mut(w).enumerate().for_each(|(y, row)| {
        for lane in 0..lanes {
            let left = lane * (wide + gap);
            for x in 0..wide {
                let o = &mut row[left + x];
                if overlay {
                    // Where all three meet the trace turns white.
                    let a = [0, 1, 2].map(|n| strength(hits[(x * parts + n) * h + y]));
                    let top = a[0].max(a[1]).max(a[2]);
                    if top > 0. {
                        let sum = a[0] + a[1] + a[2];
                        let even = a[0].min(a[1]).min(a[2]) / top;
                        let mix = |c: usize| (0..3).map(|n| colors[n][c] * a[n]).sum::<f32>() / sum;
                        *o = std::array::from_fn(|c| if c == 3 { top } else { (mix(c) + (0.95 - mix(c)) * even) * top });
                    }
                    continue;
                }
                let i = strength(hits[(x * parts + lane.min(parts - 1)) * h + y]);
                if i > 0. {
                    let c = colors[lane];
                    let hot = ((i - 0.75) * 1.4).clamp(0., 0.35);
                    *o = [(c[0] + (1. - c[0]) * hot) * i, (c[1] + (1. - c[1]) * hot) * i, (c[2] + (1. - c[2]) * hot) * i, i];
                }
            }
        }
    });
    out
}

/// How far from the middle the rim of the vectorscope is. Pure green is the colour farthest out.
pub const RIM: f32 = 0.6;

/// The place of a colour on the vectorscope: right and up from the middle.
pub fn chroma(c: [f32; 3]) -> [f32; 2] {
    let y = luma(c);
    [(c[2] - y) / 1.8556, (c[0] - y) / 1.5748]
}

/// A trace is as bright as the logarithm of its hits, more or less, so that rare colours show too.
fn strength(n: f32, mean: f32, gain: f32) -> f32 {
    if n <= 0. { 0. } else { 1. - (-0.85 * gain * (n / mean.max(1e-6)).powf(0.55)).exp() }
}

/// Every so many pixels one is read, so that all pictures take the same time.
fn samples(f: &Frame) -> impl Iterator<Item = [f32; 3]> + '_ {
    let step = (f.pixels().len() / SAMPLES).max(1) | 1;
    f.pixels().iter().step_by(step).filter(|p| p[3] > 0.004).map(|p| straight(*p))
}

/// The colours of the picture around the middle of a square. `zoom` spreads weak colours.
pub fn vector(f: &Frame, side: usize, zoom: f32, gain: f32) -> Frame {
    let mut out = Frame::new(side.max(1), side.max(1));
    if side < 8 {
        return out;
    }
    let mid = (side - 1) as f32 / 2.;
    let k = mid / RIM * zoom;
    let mut hits = vec![0_f32; side * side];
    let mut count = 0_f32;
    for c in samples(f) {
        let [cb, cr] = chroma(c);
        let far = cb.hypot(cr) * k;
        if !far.is_finite() {
            continue;
        }
        // Colours beyond the rim stay on it, so that they are not lost.
        let m = if far > mid - 1. { (mid - 1.) / far } else { 1. } * k;
        let (x, y) = (mid + cb * m, mid - cr * m);
        let (i, fx, fy) = (y as usize * side + x as usize, x.fract(), y.fract());
        for (at, part) in [(i, (1. - fx) * (1. - fy)), (i + 1, fx * (1. - fy)), (i + side, (1. - fx) * fy), (i + side + 1, fx * fy)] {
            if let Some(h) = hits.get_mut(at) {
                *h += part;
            }
        }
        count += 1.;
    }
    // Normal is what a point would get if the picture filled a twentieth of the disc.
    let mean = count / (mid * mid * 0.157);
    for (i, o) in out.pixels_mut().iter_mut().enumerate() {
        let a = strength(hits[i], mean, gain);
        if a > 0. {
            let (cb, cr) = (((i % side) as f32 - mid) / k * 1.6, (mid - (i / side) as f32) / k * 1.6);
            let c = [0.66 + 1.5748 * cr, 0.66 - 0.1873 * cb - 0.4681 * cr, 0.66 + 1.8556 * cb].map(|v| v.clamp(0.14, 1.));
            *o = [c[0] * a, c[1] * a, c[2] * a, a];
        }
    }
    out
}

/// How often each level occurs in red, green, blue, and luma as a line on top.
pub fn histogram(f: &Frame, w: usize, h: usize, scale: &Scale, gain: f32) -> Frame {
    let mut out = Frame::new(w.max(1), h.max(1));
    if w < 8 || h < 8 {
        return out;
    }
    let span = scale.high - scale.low;
    let bins = (span * 255.).round() as usize + 1;
    let mut counts = vec![[0_f32; 4]; bins];
    for c in samples(f) {
        for (i, v) in [c[0], c[1], c[2], luma(c)].into_iter().enumerate() {
            counts[(((v - scale.low) * 255. + 0.5).max(0.) as usize).min(bins - 1)][i] += 1.;
        }
    }
    // A preview has fewer levels than bins, which would show as a comb.
    let raw = counts.clone();
    for (i, o) in counts.iter_mut().enumerate() {
        let near = &raw[i.saturating_sub(1)..(i + 2).min(bins)];
        *o = std::array::from_fn(|c| (near.iter().map(|n| n[c]).sum::<f32>() + raw[i][c]) / (near.len() + 1) as f32);
    }
    // Flat areas and clipped ends make single tall spikes. The scale follows the body of the curve and lets those run off.
    let mut tops: Vec<f32> = counts.iter().flat_map(|c| c[..3].iter().copied()).filter(|v| *v > 0.).collect();
    if tops.is_empty() {
        return out;
    }
    tops.sort_by(f32::total_cmp);
    let full = tops[(tops.len() * 97 / 100).min(tops.len() - 1)].max(tops[tops.len() - 1] * 0.1) * 1.12;
    let tall = h as f32 - 1.;
    let curve: Vec<[f32; 4]> = (0..w)
        .map(|x| {
            let b = ((x as f32 + 0.5) / w as f32 * span * 255.).clamp(0., (bins - 1) as f32);
            let (i, t) = (b as usize, b.fract());
            let (p, q) = (counts[i], counts[(i + 1).min(bins - 1)]);
            std::array::from_fn(|c| ((p[c] + (q[c] - p[c]) * t) / full).min(1.).powf(0.8) * tall)
        })
        .collect();
    let body = (0.62 * gain.sqrt()).min(0.95);
    for (y, row) in out.pixels_mut().chunks_mut(w).enumerate() {
        let up = tall - y as f32;
        for (x, o) in row.iter_mut().enumerate() {
            let on: [f32; 3] = std::array::from_fn(|c| (curve[x][c] - up + 1.).clamp(0., 1.));
            let most = on[0].max(on[1]).max(on[2]);
            if most > 0. {
                let c = [0.12 + 0.76 * on[0], 0.12 + 0.70 * on[1], 0.14 + 0.82 * on[2]];
                let a = body * most;
                *o = [c[0] * a, c[1] * a, c[2] * a, a];
            }
            // The line of luma goes up and down with its neighbour, so it has no holes on steep parts.
            let (a, b) = (curve[x.saturating_sub(1)][3], curve[x][3]);
            let d = (a.min(b) - up).max(up - a.max(b)).max(0.);
            let l = if a.max(b) < 0.5 { 0. } else { (1.2 - d).clamp(0., 1.) * 0.85 };
            if l > 0. {
                *o = std::array::from_fn(|c| if c == 3 { l + o[3] * (1. - l) } else { 0.94 * l + o[c] * (1. - l) });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grey(v: f32) -> Frame {
        Frame::filled(64, 32, [v, v, v, 1.])
    }

    /// The row with the strongest trace.
    fn peak(f: &Frame, x: usize) -> usize {
        (0..f.height()).max_by(|a, b| f.at(x, *a)[3].total_cmp(&f.at(x, *b)[3])).unwrap()
    }

    #[test]
    fn a_grey_is_a_line_at_its_height() {
        let s = Scale::new(Unit::Percent, false);
        for v in [0., 0.25, 0.5, 1.] {
            let t = trace(&grey(v), 100, 200, Wave::Luma, &s, 1.);
            let want = s.place(v) * 199.;
            assert!((peak(&t, 50) as f32 - want).abs() <= 1.5, "{v}: {} is not near {want}", peak(&t, 50));
        }
    }

    #[test]
    fn a_parade_has_three_lanes() {
        let s = Scale::new(Unit::Percent, false);
        let t = trace(&Frame::filled(64, 32, [1., 0.5, 0., 1.]), 300, 200, Wave::Parade, &s, 1.);
        assert!(peak(&t, 40) < peak(&t, 150) && peak(&t, 150) < peak(&t, 260));
        assert!(t.at(40, peak(&t, 40))[0] > t.at(40, peak(&t, 40))[2], "the first lane is red");
    }

    #[test]
    fn greys_are_white_in_the_overlay() {
        let s = Scale::new(Unit::Percent, false);
        let t = trace(&grey(0.5), 100, 200, Wave::Overlay, &s, 1.);
        let p = straight(t.at(50, peak(&t, 50)));
        assert!((p[0] - p[2]).abs() < 0.02 && p[0] > 0.9, "{p:?}");
    }

    #[test]
    fn scales_name_the_same_light() {
        let s = Scale::new(Unit::Nits, true);
        assert_eq!(s.marks.last().unwrap().1, "1000");
        assert_eq!(s.read(s.place(1.), Unit::Nits), "203 nits");
        assert_eq!(s.read(s.place(0.5), Unit::Ire), "50 IRE");
        assert!(Scale::new(Unit::Nits, false).marks.iter().all(|m| m.0 <= 1.0001));
    }

    #[test]
    fn colours_point_where_they_belong() {
        let at = |c: [f32; 4]| {
            let v = vector(&Frame::filled(32, 32, c), 101, 1., 1.);
            let i = (0..101 * 101).max_by(|a, b| v.pixels()[*a][3].total_cmp(&v.pixels()[*b][3])).unwrap();
            ((i % 101) as f32 - 50., 50. - (i / 101) as f32)
        };
        assert_eq!(at([0.4, 0.4, 0.4, 1.]), (0., 0.));
        let (x, y) = at([0.75, 0., 0., 1.]);
        assert!(x < 0. && y > 25., "red is up and a little left: {x} {y}");
        let (x, y) = at([0., 0., 0.75, 1.]);
        assert!(x > 25. && y < 0., "blue is right: {x} {y}");
    }

    #[test]
    fn a_histogram_stands_on_its_level() {
        let s = Scale::new(Unit::Percent, false);
        let f = Frame::from_fn(64, 64, |x, _| if x < 32 { [0.2, 0.2, 0.2, 1.] } else { [0.8, 0.8, 0.8, 1.] });
        let h = histogram(&f, 300, 100, &s, 1.);
        let x = |v: f32| ((v - s.low) / (s.high - s.low) * 300.) as usize;
        assert!(h.at(x(0.2), 50)[3] > 0.3 && h.at(x(0.8), 50)[3] > 0.3);
        assert_eq!(h.at(x(0.5), 50)[3], 0.);
    }

    #[test]
    fn broken_numbers_do_no_harm() {
        let f = Frame::filled(8, 8, [f32::NAN, f32::INFINITY, -4., 1.]);
        let s = Scale::new(Unit::Percent, false);
        trace(&f, 40, 40, Wave::Parade, &s, 1.);
        vector(&f, 40, 1., 1.);
        histogram(&f, 40, 40, &s, 1.);
        trace(&Frame::new(1, 1), 1, 1, Wave::Luma, &Scale::new(Unit::Percent, true), 1.);
    }
}
