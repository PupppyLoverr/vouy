//! The picture of the part One colour: what its effect gets to see, to pick a colour from. A click takes one colour, a drag
//! takes the colours of an area and sets the ranges to fit them.

use std::sync::Arc;

use gpui::{App, Bounds, Context, CursorStyle, IntoElement, Pixels, Render, RenderImage, Window, canvas, div, fill, point, prelude::*, px, size};
use vv_core::{Id, Value};
use vv_engine::frame::{Frame, luma, straight};
use vv_engine::render::Options;

use super::grade;
use crate::state::{app, transport};
use crate::theme::{R_CLIP, Theme};
use crate::ui::{Phase, Track, drop_picture, fit, paint_picture, pointer_area, rgb_to_hsv, to_image};

pub struct KeyPicture {
    frame: Option<Arc<Frame>>,
    image: Option<Arc<RenderImage>>,
    shown: Option<(grade::Same<vv_core::Project>, i64, Id)>,
    busy: bool,
    /// The area being dragged, 0 to 1 in both directions.
    area: Option<([f32; 2], [f32; 2])>,
}

/// What a key needs to take the colours of an area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picked {
    pub color: [f32; 3],
    /// Degrees to each side, and the two others from 0 to 1. `None` for a single colour, which keeps the ranges.
    pub ranges: Option<[f64; 3]>,
}

/// Reads the colours between two places of a picture.
pub fn read(f: &Frame, from: [f32; 2], to: [f32; 2]) -> Option<Picked> {
    let (w, h) = f.size();
    let at = |p: [f32; 2]| [(p[0] * w as f32) as i64, (p[1] * h as f32) as i64];
    let (a, b) = (at(from), at(to));
    let wide = (a[0] - b[0]).abs() > 2 && (a[1] - b[1]).abs() > 2;
    // One pixel is mostly noise, so a click reads the few around it too.
    let grow = if wide { 0 } else { 2 };
    let (x0, x1) = ((a[0].min(b[0]) - grow).clamp(0, w as i64 - 1) as usize, (a[0].max(b[0]) + grow).clamp(0, w as i64 - 1) as usize);
    let (y0, y1) = ((a[1].min(b[1]) - grow).clamp(0, h as i64 - 1) as usize, (a[1].max(b[1]) + grow).clamp(0, h as i64 - 1) as usize);
    let step = (((x1 - x0) * (y1 - y0)) / 4000).max(1);
    let px: Vec<[f32; 3]> =
        (y0..=y1).flat_map(|y| (x0..=x1).map(move |x| (x, y))).step_by(step).map(|(x, y)| f.at(x, y)).filter(|p| p[3] > 0.5).map(straight).collect();
    if px.is_empty() {
        return None;
    }
    let n = px.len() as f32;
    let color = std::array::from_fn(|i| px.iter().map(|p| p[i]).sum::<f32>() / n);
    let ranges = wide.then(|| {
        let hsv = |c: [f32; 3]| {
            let (h, _, _) = rgb_to_hsv(c.map(|v| v.clamp(0., 1.)));
            let (hi, lo) = (c.iter().copied().fold(f32::MIN, f32::max), c.iter().copied().fold(f32::MAX, f32::min));
            (h, (hi - lo) / hi.max(1e-3), luma(c))
        };
        let (h0, s0, l0) = hsv(color);
        // Nine of ten colours should be inside; the last ones are often edges.
        let most = |mut v: Vec<f32>| {
            v.sort_by(f32::total_cmp);
            f64::from(v[(v.len() - 1) * 9 / 10])
        };
        let all: Vec<_> = px.iter().map(|c| hsv(*c)).collect();
        let hue = most(
            all.iter()
                .filter(|c| c.1 > 0.05)
                .map(|c| {
                    let d = (c.0 - h0).abs();
                    d.min(1. - d)
                })
                .chain([0.])
                .collect(),
        );
        [
            (hue * 360. * 1.5).clamp(14., 180.),
            (most(all.iter().map(|c| (c.1 - s0).abs()).collect()) * 3.).clamp(0.2, 1.),
            (most(all.iter().map(|c| (c.2 - l0).abs()).collect()) * 3.).clamp(0.25, 1.),
        ]
    });
    Some(Picked { color, ranges })
}

/// Aims the key of all target clips at these colours.
pub fn aim(p: Picked, phase: Phase, cx: &mut App) {
    let target = Value::Vec(p.color.iter().map(|v| (f64::from(*v) * 1e4).round() / 1e4).chain([1.]).collect());
    grade::slide("Pick the colour", phase, cx, move |c, run, frame| {
        let mut values = vec![("target", target.clone())];
        if let Some([h, s, l]) = p.ranges {
            values.extend([
                ("hue_range", Value::Num(h.round())),
                ("sat_range", Value::Num((s * 100.).round() / 100.)),
                ("luma_range", Value::Num((l * 100.).round() / 100.)),
            ]);
        }
        grade::set(c, run, "qualifier", &values, frame)
    });
}

impl KeyPicture {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&app(cx), |k: &mut Self, _, cx| k.refresh(cx)).detach();
        cx.observe(&transport(cx), |k: &mut Self, t, cx| {
            if !t.read(cx).playing {
                k.refresh(cx);
            }
        })
        .detach();
        Self { frame: None, image: None, shown: None, busy: false, area: None }
    }

    pub fn frame(&self) -> Option<Arc<Frame>> {
        self.frame.clone()
    }

    /// Lets the picture go, when the section is closed.
    pub fn rest(&mut self, cx: &mut Context<Self>) {
        self.shown = None;
        self.frame = None;
        if let Some(i) = self.image.take() {
            drop_picture(i, cx);
        }
    }

    /// Renders the picture again when it is out of date. The colour under the pointer must not change while one is
    /// picked, so nothing happens during a drag.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        // Nobody looks: the section calls this once when it opens.
        if self.busy || self.area.is_some() || self.shown.is_none() {
            return;
        }
        self.render_now(cx);
    }

    pub fn open(&mut self, cx: &mut Context<Self>) {
        if self.shown.is_none() && !self.busy {
            self.render_now(cx);
        }
    }

    fn render_now(&mut self, cx: &mut Context<Self>) {
        let state = app(cx);
        let s = state.read(cx);
        let Some(clip) = grade::targets(s).into_iter().next() else { return };
        let key = (grade::Same(s.project.clone()), s.playhead(), clip.id);
        if self.shown.as_ref() == Some(&key) {
            return;
        }
        let (session, project, sequence) = (s.session.clone(), s.project.clone(), s.project.active_sequence);
        let options = Options { scale: (640. / s.sequence().settings.width as f32).min(1.), draft: true, transparent: false, sdr_preview: false };
        self.busy = true;
        self.shown = Some(key.clone());
        cx.spawn(async move |this, cx| {
            let made = cx
                .background_executor()
                .spawn(async move {
                    let f = session.render_project(&grade::input_of(&project, key.2, "qualifier", false), sequence, key.1, options);
                    (to_image(&f), Arc::new(f))
                })
                .await;
            this.update(cx, |k, cx| {
                k.busy = false;
                if let Some(old) = std::mem::replace(&mut k.image, made.0) {
                    drop_picture(old, cx);
                }
                k.frame = Some(made.1);
                k.refresh(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for KeyPicture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *Theme::get(cx);
        let me = cx.entity();
        let (image, area) = (self.image.clone(), self.area);
        let shape = self.frame.as_ref().map_or((16., 9.), |f| (f.width() as f32, f.height() as f32));
        div()
            .relative()
            .size_full()
            .rounded(R_CLIP)
            .overflow_hidden()
            .bg(t.raise)
            .child(
                canvas(
                    |_, _, _| {},
                    move |b, _, window, _| {
                        let Some(image) = &image else { return };
                        paint_picture(image, b, false, px(0.), window);
                        if let Some((a, c)) = area.filter(|(a, c)| (a[0] - c[0]).abs() > 0.01) {
                            let p = fit(shape, b);
                            let at = |v: [f32; 2]| point(p.left() + p.size.width * v[0], p.top() + p.size.height * v[1]);
                            let r = Bounds::from_corners(at([a[0].min(c[0]), a[1].min(c[1])]), at([a[0].max(c[0]), a[1].max(c[1])]));
                            outline(r, window);
                        }
                    },
                )
                .size_full(),
            )
            .child(pointer_area("pick", CursorStyle::Crosshair, move |track, _, cx| {
                let part = |p: gpui::Point<Pixels>, b: Bounds<Pixels>| {
                    let b = fit(shape, b);
                    [((p.x - b.left()) / b.size.width).clamp(0., 1.), ((p.y - b.top()) / b.size.height).clamp(0., 1.)]
                };
                let Some(frame) = me.read(cx).frame.clone() else { return };
                let (at, phase) = match track {
                    Track::Down(p) | Track::Move(p) => ((part(p.start, p.bounds), part(p.pos, p.bounds)), Phase::Live),
                    Track::Up(p) => ((part(p.start, p.bounds), part(p.pos, p.bounds)), Phase::Done),
                    Track::Cancel => (([0.; 2], [0.; 2]), Phase::Cancel),
                };
                me.update(cx, |k, cx| {
                    k.area = (phase == Phase::Live).then_some(at);
                    cx.notify();
                });
                if let Some(p) = read(&frame, at.0, at.1) {
                    aim(p, phase, cx);
                }
            }))
    }
}

fn outline(r: Bounds<Pixels>, window: &mut Window) {
    for (color, w) in [(gpui::black().opacity(0.6), 3.), (gpui::white(), 1.)] {
        let e = px((w - 1.) / 2.);
        for b in [
            Bounds::new(point(r.left() - e, r.top() - e), size(r.size.width + e * 2., px(w))),
            Bounds::new(point(r.left() - e, r.bottom() - e), size(r.size.width + e * 2., px(w))),
            Bounds::new(point(r.left() - e, r.top()), size(px(w), r.size.height)),
            Bounds::new(point(r.right() - e, r.top()), size(px(w), r.size.height)),
        ] {
            window.paint_quad(fill(b, color));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Red on the left, a blue that gets darker on the right.
    fn picture() -> Frame {
        Frame::from_fn(100, 50, |x, y| if x < 50 { [0.8, 0.1, 0.1, 1.] } else { [0.1, 0.1, 0.9 - y as f32 * 0.01, 1.] })
    }

    #[test]
    fn a_click_takes_one_colour() {
        let p = read(&picture(), [0.25, 0.5], [0.25, 0.5]).unwrap();
        assert!((p.color[0] - 0.8).abs() < 1e-4 && p.ranges.is_none());
        assert!(read(&picture(), [1., 1.], [1., 1.]).is_some(), "the last corner is inside");
    }

    #[test]
    fn an_area_sets_the_ranges() {
        let r = read(&picture(), [0.6, 0.1], [0.9, 0.9]).unwrap().ranges.unwrap();
        assert!(r[0] <= 20., "one hue: {r:?}");
        assert!(r[2] < 0.6);
        let both = read(&picture(), [0.1, 0.1], [0.9, 0.9]).unwrap().ranges.unwrap();
        assert!(both[0] > 60., "two hues: {both:?}");
    }

    #[test]
    fn nothing_to_read_in_a_clear_picture() {
        assert_eq!(read(&Frame::new(10, 10), [0.5; 2], [0.5; 2]), None);
    }
}
