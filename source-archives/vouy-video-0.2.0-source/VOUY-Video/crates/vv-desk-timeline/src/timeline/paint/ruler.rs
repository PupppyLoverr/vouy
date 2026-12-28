//! The ruler: times, the range between In and Out, and markers.

use gpui::{App, Window, fill, px};
use vv_core::Rate;

use super::pen::{Area, area, quad, width, write};
use super::Scene;
use crate::names::length_name;
use crate::rows::marks;
use crate::timeline::geometry::{NOTCH, View, ruler_step};

/// A labelled mark, and the ones between.
const TICKS: (f32, f32) = (8., 4.);

/// "12:20", and with frames ("12:20:12") for a mark between two seconds.
pub fn time_label(frame: i64, rate: Rate) -> String {
    let each = rate.nominal().max(1);
    let (whole, rest) = (frame.div_euclid(each), frame.rem_euclid(each));
    let s = length_name(whole as f64);
    if rest == 0 { s } else { format!("{s}:{rest:02}") }
}

/// Where the times stand in the ruler: the frame, and the place of its words from the left edge of the lanes.
pub fn labels(v: &View, rate: Rate) -> impl Iterator<Item = (i64, f32)> + use<> {
    let (step, v) = (ruler_step(v.ppf, rate).0, *v);
    let (from, to) = v.range();
    (0..).map(move |i| (from.max(0).div_euclid(step) + i) * step).take_while(move |f| *f <= to).map(move |f| (f, v.at(f as f64).round() + LABEL))
}

/// From a labelled mark to its words.
const LABEL: f32 = 8.;

pub fn ruler(sc: &Scene, b: Area, window: &mut Window, cx: &mut App) {
    let (t, z, v, s) = (&sc.t, &sc.z, &sc.view, &sc.film.sequence);
    let (left, top, tall): (f32, f32, f32) = (b.left().into(), b.top().into(), z.h_ruler.into());
    let rate = s.settings.rate;
    let (step, parts) = ruler_step(v.ppf, rate);
    let (from, to) = v.range();
    let small = (step / parts).max(1);
    let ty = z.label.number();
    let mut f = from.max(0).div_euclid(step) * step;
    while f <= to {
        let x = (left + v.at(f as f64)).round();
        let high = if f % step == 0 { TICKS.0 } else { TICKS.1 };
        if x >= left {
            quad(area(x, top + tall - high, 1., high), t.line2, window);
        }
        f += small;
    }
    for (f, x) in labels(v, rate) {
        let words = time_label(f, rate);
        // A time is there whole or not at all.
        if x >= 0. && x + width(words.clone(), ty, window) <= v.width {
            write(words, ty, t.faint, (left + x, top + (tall - 16.) / 2. - 1.), 16., window, cx);
        }
    }
    if let Some((a, z)) = marks(s) {
        let (xa, xz) = (v.at(a as f64).max(0.), v.at(z as f64).min(v.width));
        if xz > xa {
            quad(area(left + xa, top + tall - 2., xz - xa, 2.), t.hand, window);
        }
    }
    for m in &s.markers {
        let x = left + v.at(m.frame as f64);
        if m.duration > 0 {
            quad(area(x, top + tall - 1., (m.duration as f64 * v.ppf) as f32, 1.), t.dim, window);
        }
        if x < left - NOTCH || x > left + v.width + NOTCH {
            continue;
        }
        let color = if sc.selection.marker == Some(m.id) { t.hand } else { t.dim };
        window.paint_quad(fill(area(x - NOTCH / 2., top + tall - NOTCH - 2., NOTCH, NOTCH), color).corner_radii(px(1.)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_stand_beside_their_marks() {
        let v = View { ppf: 4., x: 1000., y: 0., width: 500., height: 300. };
        let all: Vec<_> = labels(&v, Rate::new(25, 1)).collect();
        assert_eq!(all, [(250, 8.), (300, 208.), (350, 408.)], "one every two seconds, from the first that is seen");
    }

    #[test]
    fn times_read_as_a_person_says_them() {
        let r = Rate::new(24, 1);
        assert_eq!(time_label(740 * 24, r), "12:20");
        assert_eq!(time_label(3740 * 24, r), "1:02:20");
        assert_eq!(time_label(7 * 24 + 12, r), "0:07:12");
        assert_eq!(time_label(0, r), "0:00");
        // 23.976 frames a second still count whole seconds of timecode.
        assert_eq!(time_label(240, Rate::new(24000, 1001)), "0:10");
    }
}
