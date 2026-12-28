//! Places in the editor: frames and values on one side, pixels on the other, and the marks between them.

use gpui::{App, Bounds, Hsla, PathBuilder, Pixels, Point, Window, fill, point, px, size};
use vv_core::Rate;

pub use crate::draw::{area, line, watch, wide};
use crate::names::length_name;
use crate::theme::{MONO, SANS, Sizes, Theme, Type};

/// The height of a row.
pub const LINE: f32 = 26.;
/// Room before the first frame when curves are shown. Their numbers stand there.
pub const SCALE: f32 = 58.;
/// Room at the ends of the lanes, so that a keyframe on the first or last frame is whole.
pub const EDGE: f32 = 8.;
const MIN_PPF: f64 = 0.002;
const MAX_PPF: f64 = 80.;

/// The part of time that can be seen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    /// Pixels per frame.
    pub ppf: f64,
    /// The frame at the left edge.
    pub from: f64,
    pub width: f32,
    /// Pixels before the first frame when everything is in view.
    pub lead: f32,
}

impl Default for Span {
    fn default() -> Self {
        Self { ppf: 4., from: 0., width: 0., lead: EDGE }
    }
}

impl Span {
    pub fn at(&self, frame: f64) -> f32 {
        ((frame - self.from) * self.ppf) as f32
    }

    pub fn frame(&self, x: f32) -> f64 {
        self.from + x as f64 / self.ppf
    }

    pub fn zoom(&mut self, factor: f64, x: f32) {
        let keep = self.frame(x);
        self.ppf = (self.ppf * factor).clamp(MIN_PPF, MAX_PPF);
        self.from = keep - x as f64 / self.ppf;
        self.keep();
    }

    /// Fits frames `a` to `b` with a little room on both sides.
    pub fn show(&mut self, a: f64, b: f64) {
        let room = ((self.width - self.lead - EDGE) as f64).max(40.);
        self.ppf = (room / (b - a).max(1.)).clamp(MIN_PPF, MAX_PPF);
        self.from = a - self.lead as f64 / self.ppf;
        self.keep();
    }

    /// Time begins at zero; a little room is left before it.
    pub fn keep(&mut self) {
        self.from = self.from.max(-self.lead as f64 / self.ppf);
    }
}

/// Heights in the graph, larger values higher.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axis {
    /// The value in the middle.
    pub mid: f64,
    /// Pixels per unit.
    pub ppu: f64,
    pub height: f32,
}

impl Default for Axis {
    fn default() -> Self {
        Self { mid: 0.5, ppu: 1., height: 0. }
    }
}

/// Above and below a curve, as a part of its range.
const AIR: f64 = 0.1;

impl Axis {
    pub fn at(&self, v: f64) -> f32 {
        (self.height as f64 / 2. - (v - self.mid) * self.ppu) as f32
    }

    pub fn value(&self, y: f32) -> f64 {
        self.mid + (self.height as f64 / 2. - y as f64) / self.ppu
    }

    pub fn zoom(&mut self, factor: f64, y: f32) {
        let keep = self.value(y);
        self.ppu = (self.ppu * factor).clamp(1e-7, 1e7);
        self.mid = keep - (self.height as f64 / 2. - y as f64) / self.ppu;
    }

    /// All of every curve is in view, from 0 to 1 with the air around it.
    pub fn whole(&mut self) {
        self.mid = 0.5;
        self.ppu = (self.height as f64).max(20.) / (1. + 2. * AIR);
    }

    /// The view that all curves share, for a curve with a range of its own. The range takes the place from 0 to 1.
    pub fn of(&self, (lo, hi): (f64, f64)) -> Axis {
        let span = (hi - lo).max(1e-9);
        Axis { mid: lo + self.mid * span, ppu: self.ppu / span, height: self.height }
    }
}

/// The range a curve is drawn to: from its lowest to its highest keyframe. What bends out of that by more than the air
/// around it makes it larger, and a curve that never changes lies in the middle.
pub fn range(keys: (f64, f64), all: (f64, f64)) -> (f64, f64) {
    let span = keys.1 - keys.0;
    let air = span * AIR;
    let lo = if all.0 < keys.0 - air { all.0 } else { keys.0 };
    let hi = if all.1 > keys.1 + air { all.1 } else { keys.1 };
    if hi - lo > 1e-9 {
        return (lo, hi);
    }
    let half = (lo.abs() * 0.1).max(0.5);
    (lo - half, hi + half)
}

/// A round distance, at least `least`: 1, 2 or 5 times a power of ten.
pub fn nice_step(least: f64) -> f64 {
    let p = 10f64.powf(least.max(1e-9).log10().floor());
    [1., 2., 5., 10.].into_iter().map(|k| k * p).find(|s| *s >= least * 0.999).unwrap_or(10. * p)
}

/// The distance between the labelled marks of the ruler and the parts between them, in frames.
pub fn ruler_step(ppf: f64, rate: Rate) -> (i64, i64) {
    const LEAST: f64 = 116.;
    let fps = rate.nominal();
    for (frames, parts) in [(1, 1), (2, 2), (5, 5), (fps / 2, 2)] {
        if (1..fps).contains(&frames) && fps % frames == 0 && frames as f64 * ppf >= LEAST {
            return (frames, if frames % parts == 0 { parts } else { 1 });
        }
    }
    for (seconds, parts) in [(1, 4), (2, 4), (5, 5), (10, 5), (15, 3), (30, 6), (60, 6), (120, 4), (300, 5), (600, 5), (1800, 6), (3600, 6), (7200, 4)] {
        let frames = seconds * fps;
        if frames as f64 * ppf >= LEAST {
            return (frames, if frames % parts == 0 { parts } else { 1 });
        }
    }
    (36_000 * fps, 10)
}

/// "2:07", and with frames ("2:07:12") for a mark between two seconds.
pub fn time_label(frame: i64, rate: Rate) -> String {
    let each = rate.nominal().max(1);
    let (whole, rest) = (frame.div_euclid(each), frame.rem_euclid(each));
    let s = length_name(whole as f64);
    if rest == 0 { s } else { format!("{s}:{rest:02}") }
}

fn four(at: Point<Pixels>, r: f32) -> [Point<Pixels>; 4] {
    [point(at.x, at.y - px(r)), point(at.x + px(r), at.y), point(at.x, at.y + px(r)), point(at.x - px(r), at.y)]
}

/// The look of a keyframe: a diamond, or a square when the value holds until the next one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Diamond,
    Square,
}

pub fn mark_of(e: vv_core::Ease) -> Mark {
    match e {
        vv_core::Ease::Hold => Mark::Square,
        _ => Mark::Diamond,
    }
}

pub fn mark(at: Point<Pixels>, kind: Mark, r: f32, color: Hsla, edge: Hsla, window: &mut Window) {
    match kind {
        Mark::Diamond => {
            for (r, c) in [(r + 1.6, edge), (r, color)] {
                let p = four(at, r);
                let mut b = PathBuilder::fill();
                b.move_to(p[0]);
                p[1..].iter().for_each(|q| b.line_to(*q));
                b.close();
                if let Ok(b) = b.build() {
                    window.paint_path(b, c);
                }
            }
        }
        Mark::Square => {
            let r = r * 0.78;
            for (r, c) in [(r + 1.2, edge), (r, color)] {
                window.paint_quad(fill(Bounds::centered_at(at, size(px(r * 2.), px(r * 2.))), c).corner_radii(px(1.)));
            }
        }
    }
}

/// Writes one line in the middle of `tall` and returns how wide it is.
pub fn write(s: impl Into<gpui::SharedString>, ty: &Type, color: Hsla, at: Point<Pixels>, tall: f32, window: &mut Window, cx: &mut App) -> f32 {
    let s: gpui::SharedString = s.into();
    let mut f = gpui::font(if ty.mono { MONO } else { SANS });
    f.weight = ty.weight;
    let run = gpui::TextRun { len: s.len(), font: f, color, background_color: None, underline: None, strikethrough: None };
    let shaped = window.text_system().shape_line(s, ty.size, &[run], None);
    shaped.paint(point(at.x.round(), at.y.round()), px(tall), gpui::TextAlign::Left, None, window, cx).ok();
    shaped.width.into()
}

/// The time marks along the top, as in the timeline: a time stands 8 right of its mark, whole or not at all.
/// `taken` are the places of the playhead at rest and of the grips. A label they would cover is left out.
pub fn ruler(span: &Span, rate: Rate, taken: &[f32], b: Bounds<Pixels>, t: &Theme, z: &Sizes, window: &mut Window, cx: &mut App) {
    let (left, top, tall): (f32, f32, f32) = (b.left().into(), b.top().into(), z.h_ruler.into());
    let (step, parts) = ruler_step(span.ppf, rate);
    let small = (step / parts).max(1);
    let first = span.lead - EDGE;
    let ty = z.label.number();
    let mut f = (span.from as i64).max(0).div_euclid(step) * step;
    while f <= span.frame(span.width) as i64 {
        let x = span.at(f as f64).round();
        let labelled = f % step == 0;
        let high = if labelled { 8. } else { 4. };
        if x >= first {
            window.paint_quad(fill(area(left + x, top + tall - high, 1., high), t.line2));
            let words = labelled.then(|| time_label(f, rate));
            if let Some(words) = words.filter(|w| {
                let end = x + 8. + wide(w.clone(), &ty, window);
                end <= span.width && taken.iter().all(|h| h + 7. < x + 8. || h - 7. > end)
            }) {
                write(words, &ty, t.faint, point(px(left + x + 8.), px(top + (tall - 16.) / 2. - 1.)), 16., window, cx);
            }
        }
        f += small;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_and_pixels() {
        let mut s = Span { ppf: 4., from: 10., width: 400., lead: SCALE };
        assert_eq!((s.at(20.), s.frame(40.)), (40., 20.));
        s.zoom(2., 40.);
        assert!((s.at(20.) - 40.).abs() < 1e-3, "the frame under the pointer stays");
        s.show(100., 200.);
        assert!((s.at(100.) - SCALE).abs() < 1e-3 && (s.at(200.) - 392.).abs() < 1e-3, "the clip fills the lanes");
        s.show(0., 10_000_000.);
        assert!(s.ppf >= MIN_PPF);
    }

    #[test]
    fn values_and_pixels() {
        let mut a = Axis { mid: 0., ppu: 2., height: 100. };
        assert_eq!((a.at(10.), a.value(30.)), (30., 10.));
        a.zoom(3., 30.);
        assert!((a.at(10.) - 30.).abs() < 1e-3);
    }

    #[test]
    fn two_curves_of_different_units_are_each_drawn_to_their_own_range() {
        let mut view = Axis { height: 240., ..Default::default() };
        view.whole();
        // A place in pixels and a strength in percent: both use the whole height, with a tenth of their range around them.
        for (lo, hi) in [(330., 1010.), (0., 100.), (-0.02, 0.03)] {
            let a = view.of(range((lo, hi), (lo, hi)));
            assert!((a.at(hi) - 20.).abs() < 1e-3 && (a.at(lo) - 220.).abs() < 1e-3, "{lo} to {hi}: {} and {}", a.at(hi), a.at(lo));
            assert!((a.value(a.at(hi)) - hi).abs() < 1e-3 * (hi - lo));
        }
        // Zooming goes for all of them in step.
        view.zoom(2., 120.);
        assert!((view.of((0., 100.)).at(50.) - 120.).abs() < 1e-3 && (view.of((330., 1010.)).at(670.) - 120.).abs() < 1e-3);
    }

    #[test]
    fn a_curve_that_bends_far_out_is_seen_whole() {
        assert_eq!(range((0., 100.), (-5., 104.)), (0., 100.), "a small swing stays in the air around the curve");
        assert_eq!(range((0., 100.), (0., 140.)), (0., 140.));
        let (lo, hi) = range((50., 50.), (50., 50.));
        assert!((lo + hi) / 2. == 50. && hi > lo, "a value that never changes lies in the middle");
    }

    #[test]
    fn times_read_as_in_the_timeline() {
        let r = Rate::new(24, 1);
        assert_eq!((time_label(127 * 24, r), time_label(127 * 24 + 12, r)), ("2:07".into(), "2:07:12".into()));
        assert_eq!((ruler_step(14., r), ruler_step(120., r), ruler_step(5., r)), ((12, 2), (1, 1), (24, 4)));
    }

    #[test]
    fn steps_are_round() {
        for (least, want) in [(0.7, 1.), (1., 1.), (1.2, 2.), (23., 50.), (0.03, 0.05), (700., 1000.)] {
            assert!((nice_step(least) - want).abs() < 1e-9, "{least}");
        }
    }
}
