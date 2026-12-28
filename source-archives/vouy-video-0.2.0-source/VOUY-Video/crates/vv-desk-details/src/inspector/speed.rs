//! Speed of the clips: one number, or a curve over the length of the clip.

use std::rc::Rc;

use gpui::{AnyElement, App, Bounds, Context, CursorStyle, IntoElement, PathBuilder, Pixels, canvas, div, fill, point, prelude::*, px, size};
use vv_core::model::{Clip, FrameFill, Sequence, Speed};
use vv_core::{Command, Ease, Id, Rate};

use super::ramps::{self, Point, height, rate_at};
use super::near::find_clip;
use super::rows::{Line, OUT, line, note, run_all, turn};
use super::settings::{Column, WIDE, moves_along};
use super::{Body, differ, kept};
use crate::state::app;
use crate::theme::{R_BTN, R_CLIP, Sizes, Theme};
use crate::ui::*;

const LABEL: &str = "Change the speed";
const CURVE: &str = "Change the speed curve";
const HIGH: f32 = 132.;

/// The speed curve while a point of it is dragged. The source time is the one from before the drag, so that nothing drifts.
#[derive(Clone)]
pub struct Held {
    points: Vec<Point>,
    seconds: Vec<(Id, f64)>,
    at: usize,
}

/// One command for each clip. Linked partners follow by themselves, so only one of them is named.
fn commands(clips: &[Id], q: &Sequence, ripple: bool, f: impl Fn(&Clip) -> Speed) -> Vec<Command> {
    let mut seen = std::collections::HashSet::new();
    clips
        .iter()
        .filter_map(|id| Some(find_clip(q, *id)?.1))
        .filter(|c| c.link.is_none_or(|l| seen.insert(l)))
        .map(|c| Command::SetSpeed { id: c.id, speed: f(c), ripple, keep_length: false, linked: true })
        .collect()
}

/// The source time that a clip shows now. A held frame shows none, so its length counts.
fn used(c: &Clip, rate: Rate) -> f64 {
    let span = c.source_span(rate);
    if span > 0. { span } else { rate.seconds(c.duration) }
}

fn set(clips: &[Id], ripple: bool, phase: Phase, cx: &mut App, f: impl Fn(&Clip) -> Speed) {
    app(cx).update(cx, |s, cx| {
        let list = if phase == Phase::Cancel { vec![] } else { commands(clips, s.sequence(), ripple, f) };
        _ = s.slide(LABEL, list, phase, cx);
    });
}

fn with_ramp(c: &Clip, points: &[Point], seconds: f64, rate: Rate) -> Speed {
    Speed { ramp: Some(ramps::param(points, seconds, rate)), rate: 1., freeze: false, ..c.speed.clone() }
}

/// Where the curve lies, beside the names of the speeds.
fn inner(b: Bounds<Pixels>) -> Bounds<Pixels> {
    Bounds::new(b.origin + point(px(38.), px(12.)), size(b.size.width - px(50.), b.size.height - px(24.)))
}

fn speed_text(r: f64) -> String {
    format!("{} %", show_number(r * 100., if r < 1. { 1 } else { 0 }))
}

/// What the rows need to know about the clips.
struct Now {
    clip: std::sync::Arc<Clip>,
    ids: Rc<[Id]>,
    rate: Rate,
    ramped: bool,
    mixed: bool,
}

fn now(clips: &[Id], cx: &App) -> Option<Now> {
    let q = app(cx).read(cx).sequence();
    let clip = find_clip(q, *clips.last()?)?.1.clone();
    let mixed = clips.iter().filter_map(|id| find_clip(q, *id)).any(|(_, o)| (o.speed.rate, &o.speed.ramp, o.speed.freeze) != (clip.speed.rate, &clip.speed.ramp, clip.speed.freeze));
    let ramped = clip.speed.ramp.as_ref().is_some_and(|r| !r.keys.is_empty());
    Some(Now { ids: clips.into(), rate: q.settings.rate, ramped, mixed, clip })
}

/// Changes something about the speed that leaves the length as it is.
fn same_length(ids: &[Id], label: &str, cx: &mut App, f: impl Fn(Speed) -> Speed) {
    let q = app(cx).read(cx).sequence().clone();
    let list = ids.iter().filter_map(|id| find_clip(&q, *id));
    let list = list.map(|(_, c)| Command::SetSpeed { id: c.id, speed: f(c.speed.clone()), ripple: false, keep_length: true, linked: true }).collect();
    run_all(label, list, cx);
}

impl Body {
    /// The speed in per cent. A click on the number that stands for a curve makes one speed of it.
    pub fn speed_row(&mut self, clips: &[Id], cx: &mut Context<Self>) -> Line {
        let Some(n) = now(clips, cx) else { return note("", 1, cx) };
        let speed = &n.clip.speed;
        let shown = if n.ramped { used(&n.clip, n.rate) / n.rate.seconds(n.clip.duration.max(1)) } else { speed.rate };
        let ripple = kept(cx).ripple;
        let (ids, back) = (n.ids.clone(), n.ids.clone());
        let field = number("percent", shown * 100.)
            .range(1., 10_000.)
            .step(1.)
            .decimals(1)
            .unit("%")
            .default(100.)
            .mixed(n.mixed)
            .off(speed.freeze.then(|| "The clip holds one frame".into()))
            .on_change(move |v, phase, _, cx| set(&ids, ripple, phase, cx, |c| Speed { rate: (v / 100.).clamp(0.01, 100.), ramp: None, freeze: false, ..c.speed.clone() }));
        let mut row = property_row("speed", "Speed").value(field);
        let p = &app(cx).read(cx).project;
        if differ(p, clips, |c| c.speed.clone()) || !speed.is_normal() || speed.fill != FrameFill::default() {
            row = row.on_reset(move |_, cx| {
                let q = app(cx).read(cx).sequence().clone();
                run_all("Set the speed back", commands(&back, &q, ripple, |_| Speed::default()), cx);
            });
        }
        Line::new(super::rows::row_high(cx), row)
    }

    /// Speed, backwards, and what stands between the frames when the clip is slower than the film.
    pub fn speed_rows(&mut self, clips: &[Id], seen: bool, cx: &mut Context<Self>) -> Vec<Line> {
        let Some(n) = now(clips, cx) else { return vec![] };
        const FILLS: [(FrameFill, &str, &str); 3] = [
            (FrameFill::Nearest, "Repeated", "Each frame stays longer"),
            (FrameFill::Blend, "Blended", "One frame fades into the next"),
            (FrameFill::OpticalFlow, "Drawn", "From the movement in the picture"),
        ];
        let (ids, fill, p) = (n.ids.clone(), n.ids.clone(), app(cx).read(cx).project.clone());
        let back = toggle("backwards", n.clip.speed.reverse).on_change(move |on, _, cx| {
            same_length(&ids, if on { "Play backwards" } else { "Play forwards" }, cx, |s| Speed { reverse: on, ..s });
        });
        let list = FILLS.iter().map(|f| Choose { label: f.1.into(), note: Some(f.2.into()), ..Default::default() }).collect();
        let fills = select("frames", list, FILLS.iter().position(|f| f.0 == n.clip.speed.fill), move |i, _, cx| {
            same_length(&fill, "Change the new frames", cx, |s| Speed { fill: FILLS[i].0, ..s })
        });
        let mut lines = vec![self.speed_row(clips, cx).after_a_gap(), line("backwards", "Backwards", turn(back, differ(&p, clips, |c| c.speed.reverse), cx), cx)];
        lines.extend(seen.then(|| line("frames", "New frames", fills.mixed(differ(&p, clips, |c| c.speed.fill)), cx)));
        lines
    }

    /// What is needed less often: a held frame, the pitch, a wished length, and whether later clips move along.
    pub fn more_speed(&mut self, clips: &[Id], seen: bool, cx: &mut Context<Self>) -> Vec<Line> {
        let Some(n) = now(clips, cx) else { return vec![] };
        let (hold, pitch, fit) = (n.ids.clone(), n.ids.clone(), n.ids.clone());
        let (rate, ripple, p) = (n.rate, kept(cx).ripple, app(cx).read(cx).project.clone());
        let hold = toggle("hold", n.clip.speed.freeze).on_change(move |on, _, cx| {
            same_length(&hold, if on { "Hold the frame" } else { "Let the clip run" }, cx, |s| Speed { freeze: on, ..s });
        });
        let pitch = toggle("pitch", n.clip.speed.keep_pitch).on_change(move |on, _, cx| same_length(&pitch, "Change the pitch", cx, |s| Speed { keep_pitch: on, ..s }));
        // The speed follows from the length that is asked for.
        let fit = number("fit", n.clip.duration as f64).timecode(rate).range(1., 1e9).on_change(move |v, phase, _, cx| {
            if phase == Phase::Done {
                let long = v.round().max(1.) as i64;
                set(&fit, ripple, phase, cx, |c| Speed { rate: (used(c, rate) / rate.seconds(long)).clamp(0.01, 100.), ramp: None, freeze: false, ..c.speed.clone() });
            }
        });
        let mut lines = vec![line("fit", "Speed to last", fit.mixed(differ(&p, clips, |c| c.duration)), cx).after_a_gap()];
        lines.extend(seen.then(|| line("hold", "Hold the frame", turn(hold, differ(&p, clips, |c| c.speed.freeze), cx), cx)));
        lines.extend([line("pitch", "Keep the pitch", turn(pitch, differ(&p, clips, |c| c.speed.keep_pitch), cx), cx), moves_along(cx)]);
        lines
    }

    /// Speed that changes inside the clip.
    pub fn ramp_column(&mut self, clips: &[Id], cx: &mut Context<Self>) -> Column {
        let Some(n) = now(clips, cx) else { return Column::new("speed", "Speed curve", vec![]) };
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let (c, rate, ids, ramped) = (n.clip, n.rate, n.ids, n.ramped);
        let ripple = kept(cx).ripple;
        self.moving = true;
        let points = self.held.as_ref().map_or_else(|| ramps::points_of(&c), |h| h.points.clone());
        let at = ((app(cx).read(cx).playhead() - c.start) as f64 / c.duration.max(1) as f64).clamp(-1., 2.);
        let mut lines = vec![Line::new(HIGH, div().pr(px(OUT)).child(self.ramp(points.clone(), ramped, at, ids.clone(), rate, cx)))];
        if ramped {
            let i = self.pad.point.filter(|i| *i < points.len()).unwrap_or(0);
            let p = points[i];
            let put = {
                let (points, ids) = (points.clone(), ids.clone());
                move |new: Point, cx: &mut App| {
                    let mut now = points.clone();
                    now[i] = new;
                    app(cx).update(cx, |s, cx| {
                        let list = commands(&ids, s.sequence(), ripple, |c| with_ramp(c, &now, used(c, rate), rate));
                        _ = s.slide(CURVE, list, Phase::Done, cx);
                    });
                }
            };
            let ease = put.clone();
            // The curve keeps its shape while a value is typed, so only the finished number counts.
            let value = number("point", p.rate * 100.).range(ramps::SLOWEST * 100., ramps::FASTEST * 100.).step(1.).decimals(0).unit("%").on_change(move |v, phase, _, cx| {
                if phase == Phase::Done {
                    put(Point { rate: v / 100., ..p }, cx)
                }
            });
            let names = Ease::PRESETS.iter().map(|(n, _)| Choose::from(*n)).collect();
            let way = select("way", names, Ease::PRESETS.iter().position(|(_, e)| *e == p.ease), move |i, _, cx| {
                if let Some((_, e)) = Ease::PRESETS.get(i) {
                    ease(Point { ease: *e, ..p }, cx)
                }
            });
            lines.push(line("point", format!("Point {} of {}", i + 1, points.len()), value, cx).after_a_gap());
            lines.push(line("way", "Moves", way.placeholder("Own curve"), cx));
        } else {
            lines.push(note("Click on the line to add a point, and drag it.", 2, cx));
        }
        let card_high = 34. + 4. + f32::from(z.h_name);
        let wide = (WIDE - 2. * 8.) / 3.;
        let mut left = ramps::PRESETS.iter().enumerate();
        loop {
            let three: Vec<_> = left.by_ref().take(3).collect();
            if three.is_empty() {
                break;
            }
            let row = h().items_start().gap(px(8.)).children(three.into_iter().map(|(i, (name, about, preset))| {
                let ids = ids.clone();
                let same = ramped && points.len() == preset.len() && points.iter().zip(*preset).all(|(a, b)| (a.rate - b.rate).abs() < 1e-6 && (a.at - b.at).abs() < 0.03);
                div().id(nth("about", i as u64)).w(px(wide)).flex_none().tooltip(tip(*about, None)).child(
                    card(nth("curve", i as u64), div().size_full().rounded(R_BTN).bg(t.raise).p(px(6.)).child(shape(preset, if same { t.text } else { t.dim })), *name)
                        .ratio(wide / 34.)
                        .chosen(same)
                        .on_click(move |_, _, cx| {
                            let q = app(cx).read(cx).sequence().clone();
                            let list = commands(&ids, &q, ripple, |c| with_ramp(c, preset, used(c, rate), rate));
                            run_all(&format!("Speed curve: {}", name.to_lowercase()), list, cx);
                        }),
                )
            }));
            let first = lines.last().is_some_and(|l| l.high != card_high + 8.);
            let line = Line::new(card_high + 8., row);
            lines.push(if first { line.after_a_gap() } else { line });
        }
        let gone: Why = (!ramped).then(|| "The speed is even".into());
        let clear = super::rows::action(
            "even",
            "Make the speed even",
            gone,
            move |_, cx| {
                let q = app(cx).read(cx).sequence().clone();
                run_all("Take the speed curve away", commands(&ids, &q, ripple, |c| Speed { ramp: None, rate: 1., ..c.speed.clone() }), cx);
            },
            cx,
        );
        lines.push(clear);
        Column::new("speed", "Speed curve", lines)
    }

    /// The curve: speed upwards, the clip from left to right.
    fn ramp(&self, points: Vec<Point>, ramped: bool, playhead: f64, ids: Rc<[Id]>, rate: Rate, cx: &mut Context<Self>) -> AnyElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let me = cx.entity();
        let picked = ramped.then_some(self.pad.point.unwrap_or(0));
        let held = self.held.is_some();
        let ripple = kept(cx).ripple;
        let shown = points.clone();
        let label = |at: f64, text: &'static str| {
            let top = 12. + (HIGH - 24.) * (1. - height(at) as f32) - 8.;
            z.label.number().on(div()).absolute().left(px(6.)).top(px(top)).text_color(t.dim).child(text)
        };
        div()
            .relative()
            .h(px(HIGH))
            .w_full()
            .rounded(R_CLIP)
            .overflow_hidden()
            .bg(t.raise)
            .child(
                canvas(
                    |_, _, _| {},
                    move |b, _, window, _| {
                        let b = inner(b);
                        let at = |x: f64, y: f64| point(b.left() + b.size.width * x as f32, b.bottom() - b.size.height * y as f32);
                        for r in [0.25, 0.5, 1., 2., 4.] {
                            let y = at(0., height(r)).y;
                            window.paint_quad(fill(
                                Bounds::new(point(b.left(), y), size(b.size.width, px(1.))),
                                t.text.opacity(if r == 1. { 0.16 } else { 0.06 }),
                            ));
                        }
                        let values = ramps::sampled(&shown, 96);
                        let base = height(1.);
                        let mut area = PathBuilder::fill();
                        area.move_to(at(0., base));
                        let mut path = PathBuilder::stroke(px(2.));
                        for (i, r) in values.iter().enumerate() {
                            let p = at(i as f64 / 96., height(*r));
                            area.line_to(p);
                            if i == 0 { path.move_to(p) } else { path.line_to(p) }
                        }
                        area.line_to(at(1., base));
                        area.close();
                        if let Ok(p) = area.build() {
                            window.paint_path(p, t.text.opacity(0.08));
                        }
                        if let Ok(p) = path.build() {
                            window.paint_path(p, if ramped { t.text } else { t.dim });
                        }
                        if (0. ..=1.).contains(&playhead) {
                            let x = at(playhead, 0.).x;
                            window.paint_quad(fill(Bounds::new(point(x, b.top() - px(8.)), size(px(1.), b.size.height + px(16.))), t.line2));
                        }
                        for (i, p) in shown.iter().enumerate() {
                            let on = picked == Some(i);
                            let r = if on { 5.5 } else { 4.5 };
                            let c = at(p.at, height(p.rate));
                            let quad = |r: f32| Bounds::new(c - point(px(r), px(r)), size(px(r * 2.), px(r * 2.)));
                            window.paint_quad(fill(quad(r + 1.5), t.raise).corner_radii(px(r + 1.5)));
                            window.paint_quad(fill(quad(r), if on { t.hand } else { t.dim }).corner_radii(px(r)));
                        }
                    },
                )
                .size_full(),
            )
            .child(label(4., "400"))
            .child(label(1., "100"))
            .child(label(0.25, "25"))
            .when(held, |d| {
                let text = self.held.as_ref().map(|h| speed_text(h.points[h.at].rate)).unwrap_or_default();
                d.child(z.body.number().on(div()).absolute().right(px(8.)).top(px(6.)).text_color(t.text).child(text))
            })
            .child(pointer_area("ramp", CursorStyle::Crosshair, move |track, window, cx| {
                let place = |p: &PointerAt| {
                    let b = inner(p.bounds);
                    let x = f64::from((p.pos.x - b.left()) / b.size.width);
                    let y = 1. - f64::from((p.pos.y - b.top()) / b.size.height);
                    (x.clamp(0., 1.), rate_at(y))
                };
                let apply = |h: &Held, phase: Phase, cx: &mut App| {
                    let h = h.clone();
                    let ids = ids.clone();
                    app(cx).update(cx, |s, cx| {
                        let of = |c: &Clip| h.seconds.iter().find(|x| x.0 == c.id).map_or_else(|| used(c, rate), |x| x.1);
                        let list = if phase == Phase::Cancel { vec![] } else { commands(&ids, s.sequence(), ripple, |c| with_ramp(c, &h.points, of(c), rate)) };
                        _ = s.slide(CURVE, list, phase, cx);
                    })
                };
                match track {
                    Track::Down(p) => {
                        window.prevent_default();
                        let b = inner(p.bounds);
                        let far =
                            |q: &Point| (point(b.left() + b.size.width * q.at as f32, b.bottom() - b.size.height * height(q.rate) as f32) - p.pos).magnitude();
                        let near =
                            points.iter().enumerate().map(|(i, q)| (i, far(q))).min_by(|a, b| a.1.total_cmp(&b.1)).filter(|(_, d)| *d < 13.).map(|n| n.0);
                        let q = app(cx).read(cx).sequence().clone();
                        let seconds = ids.iter().filter_map(|id| find_clip(&q, *id)).map(|(_, c)| (c.id, used(c, rate))).collect();
                        let mut now = points.clone();
                        let away = p.clicks == 2 && near.is_some_and(|i| i > 0 && i + 1 < now.len());
                        let at = match near {
                            Some(i) if away => {
                                now.remove(i);
                                i - 1
                            }
                            Some(i) => i,
                            None => {
                                let (x, r) = place(&p);
                                let i = ramps::insert(&mut now, x.clamp(0.01, 0.99));
                                let i = i.clamp(1, now.len() - 2);
                                ramps::move_to(&mut now, i, x, r);
                                i
                            }
                        };
                        let h = Held { points: now, seconds, at };
                        if away {
                            apply(&h, Phase::Done, cx);
                        } else if near.is_none() {
                            apply(&h, Phase::Live, cx);
                        }
                        me.update(cx, |b, cx| {
                            b.pad.point = Some(at);
                            b.held = (!away).then_some(h);
                            cx.notify();
                        });
                    }
                    Track::Move(p) | Track::Up(p) => {
                        let up = matches!(track, Track::Up(_));
                        let (x, r) = place(&p);
                        let moved = p.moved();
                        let next = me.update(cx, |b, cx| {
                            let h = b.held.as_mut()?;
                            if moved {
                                ramps::move_to(&mut h.points, h.at, x, r);
                            }
                            let h = h.clone();
                            if up {
                                b.held = None;
                            }
                            cx.notify();
                            Some(h)
                        });
                        if let Some(h) = next {
                            if moved {
                                apply(&h, if up { Phase::Done } else { Phase::Live }, cx);
                            } else if up {
                                app(cx).update(cx, |s, cx| s.end_slide(cx));
                            }
                        }
                    }
                    Track::Cancel => {
                        if let Some(h) = me.update(cx, |b, _| b.held.take()) {
                            apply(&h, Phase::Cancel, cx);
                        }
                    }
                }
            }))
            .into_any_element()
    }
}

/// A small picture of a ramp.
fn shape(points: &'static [Point], color: gpui::Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let mut path = PathBuilder::stroke(px(1.5));
            for (i, r) in ramps::sampled(points, 40).into_iter().enumerate() {
                let p = point(b.left() + b.size.width * (i as f32 / 40.), b.bottom() - b.size.height * height(r) as f32);
                if i == 0 { path.move_to(p) } else { path.line_to(p) }
            }
            if let Ok(p) = path.build() {
                window.paint_path(p, color);
            }
        },
    )
    .size_full()
}
