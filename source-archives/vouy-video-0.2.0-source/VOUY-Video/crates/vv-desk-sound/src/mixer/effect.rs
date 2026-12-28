//! The window of one effect: its graph, what it hears while the film plays, and all of its settings.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    App, AppContext, Background, Bounds, Context, CursorStyle, FocusHandle, Focusable, FontWeight, Hsla, IntoElement, PathBuilder, Pixels, Render,
    SharedString, Window, canvas, div, fill, point, prelude::*, px, size,
};
use vv_core::edit::Target;
use vv_core::model::{Effect, Project, TrackKind};
use vv_core::registry::{self, Def, ParamDef, ParamKind};
use vv_core::{Command, Id, Value};

use super::automation::strip_of;
use super::response::{Eq, Transfer, hz_at, number as setting, place};
use super::strip::track_of;
use super::tape::{BANDS, Probe, Reading};
use crate::state::{app, transport};
use crate::theme::{MONO, R_CLIP, Theme};
use crate::ui::{
    Choose, Item, Phase, Place, PointerAt, Track, choice, close_top, h, icon_button, item, number, open_menu, param_label, pointer_area, popover, segmented,
    select, show_number, slider, spacer, toggle, v,
};

const WIDTH: f32 = 476.;
/// The dB at the top and the bottom of the equaliser's graph.
const REACH: f64 = 24.;
/// The level at the left and the bottom edge of the transfer graph.
const QUIET: f64 = -60.;
/// Readings kept for the picture of what an effect takes away.
const PAST: usize = 120;
const TICK: Duration = Duration::from_millis(55);

/// Opens the window of an effect next to its slot.
pub fn open(target: Target, effect: Id, at: Place, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| EffectEditor::new(target, effect, cx));
    popover("Effect on the sound", at, view, window, cx);
}

/// Effects that turn the sound down, with a picture of when and by how much.
fn cuts(kind: &str) -> bool {
    matches!(kind, "compressor" | "multiband" | "limiter" | "gate" | "ducking" | "deesser")
}

pub struct EffectEditor {
    target: Target,
    effect: Id,
    focus: FocusHandle,
    /// The band of the equaliser that was used last, and whether it is being dragged.
    band: usize,
    grabbed: Option<Grab>,
    probe: Option<Probe>,
    /// The project and the frame that were heard last.
    heard: Option<(Arc<Project>, i64)>,
    reading: Reading,
    past: VecDeque<f32>,
}

/// The settings under the pointer when a drag of a graph began.
#[derive(Clone, Copy)]
struct Grab {
    x: f64,
    y: f64,
    q: f64,
}

/// The settings that a point of the equaliser moves: frequency, gain and width.
const BANDS_OF_EQ: [(&str, &str, Option<&str>, Option<&str>); 6] = [
    ("Low cut", "low_cut", None, None),
    ("Low", "low_freq", Some("low_gain"), None),
    ("Low mid", "mid1_freq", Some("mid1_gain"), Some("mid1_q")),
    ("High mid", "mid2_freq", Some("mid2_gain"), Some("mid2_q")),
    ("High", "high_freq", Some("high_gain"), None),
    ("High cut", "high_cut", None, None),
];

impl Focusable for EffectEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The commands that set settings of an effect. A setting with keyframes gets one at the playhead.
pub fn set_params(target: &Target, e: &Effect, list: &[(&str, Value)], frame: i64) -> Vec<Command> {
    list.iter()
        .map(|(key, value)| Command::SetStripParam {
            target: target.clone(),
            path: format!("fx.{}.{key}", e.id),
            value: value.clone(),
            frame: e.params.get(*key).filter(|p| !p.keys.is_empty()).map(|_| frame),
            ease: None,
        })
        .collect()
}

/// Changes settings of an effect as one step of a drag.
pub fn slide_params(target: &Target, effect: Id, list: &[(&str, Value)], phase: Phase, cx: &mut App) {
    let frame = transport(cx).read(cx).frame;
    app(cx).update(cx, |s, cx| {
        let Some(e) = strip_of(s, target).and_then(|x| x.effects.iter().find(|e| e.id == effect)).cloned() else { return };
        let name = registry::audio_effect(&e.kind).map_or("effect", |d| d.name).to_lowercase();
        let commands = if phase == Phase::Cancel { vec![] } else { set_params(target, &e, list, frame) };
        s.slide(&format!("Change {name}"), commands, phase, cx).ok();
    });
}

impl EffectEditor {
    fn new(target: Target, effect: Id, cx: &mut Context<Self>) -> Self {
        cx.observe(&app(cx), |_, _, cx| cx.notify()).detach();
        let kind = strip_of(app(cx).read(cx), &target).and_then(|s| s.effects.iter().find(|e| e.id == effect)).map(|e| e.kind.clone()).unwrap_or_default();
        let probe = (kind == "eq" || cuts(&kind)).then(|| Probe::new(target.clone(), effect));
        if probe.is_some() {
            cx.spawn(async move |this, cx| {
                loop {
                    let job = this.update(cx, |e, cx| e.next(cx));
                    match job {
                        Err(_) => return,
                        Ok(None) => cx.background_executor().timer(TICK).await,
                        Ok(Some((mut probe, project, frame))) => {
                            let (reading, probe) = cx.background_executor().spawn(async move { (probe.hear(&project, frame), probe) }).await;
                            if this.update(cx, |e, cx| e.take(probe, reading, cx)).is_err() {
                                return;
                            }
                            cx.background_executor().timer(TICK).await;
                        }
                    }
                }
            })
            .detach();
        }
        Self { target, effect, focus: cx.focus_handle(), band: 2, grabbed: None, probe, heard: None, reading: Reading::default(), past: VecDeque::new() }
    }

    /// What should be heard next, when something moved since the last time.
    fn next(&mut self, cx: &App) -> Option<(Probe, Arc<Project>, i64)> {
        let project = app(cx).read(cx).project.clone();
        let frame = transport(cx).read(cx).frame;
        if self.heard.as_ref().is_some_and(|(p, f)| Arc::ptr_eq(p, &project) && *f == frame) {
            return None;
        }
        self.heard = Some((project.clone(), frame));
        Some((self.probe.take()?, project, frame))
    }

    fn take(&mut self, probe: Probe, reading: Option<Reading>, cx: &mut Context<Self>) {
        self.probe = Some(probe);
        if let Some(mut r) = reading {
            // Bars fall slowly, so that the eye can follow them.
            for (now, was) in [(&mut r.before, &self.reading.before), (&mut r.after, &self.reading.after)] {
                now.iter_mut().zip(was).for_each(|(n, w)| *n = n.max(w - 5.));
            }
            if transport(cx).read(cx).playing {
                self.past.push_back(r.cut);
                let extra = self.past.len().saturating_sub(PAST);
                self.past.drain(..extra);
            }
            self.reading = r;
            cx.notify();
        }
    }

    fn slide(&self, list: &[(&str, Value)], phase: Phase, cx: &mut App) {
        slide_params(&self.target, self.effect, list, phase, cx);
    }

    /// A drag of a point of the equaliser. Alt changes the width.
    fn drag_eq(&mut self, track: Track, e: &Effect, cx: &mut Context<Self>) {
        let fps = app(cx).read(cx).sequence().settings.rate.fps();
        let frame = transport(cx).read(cx).frame as f64;
        let read = |key: &str| setting(e, key, frame, fps);
        let points: Vec<(f64, f64)> = BANDS_OF_EQ.iter().map(|b| (place(read(b.1)), 0.5 - b.2.map_or(0., read) / REACH / 2.)).collect();
        let write = |s: &Self, p: PointerAt, phase: Phase, cx: &mut App| {
            let (_, freq, gain, width) = BANDS_OF_EQ[s.band];
            let Some(g) = s.grabbed else { return };
            let (dx, dy) = (f64::from((p.pos.x - p.start.x) / p.bounds.size.width), f64::from((p.pos.y - p.start.y) / p.bounds.size.height));
            let mut list = vec![];
            if let Some(w) = width.filter(|_| p.modifiers.alt) {
                list.push((w, Value::Num((g.q * 2f64.powf(-dy * 6.)).clamp(0.1, 18.))));
            } else {
                list.push((freq, Value::Num(hz_at(g.x + dx).round())));
                if let Some(k) = gain {
                    list.push((k, Value::Num((((0.5 - g.y - dy) * REACH * 2.).clamp(-REACH, REACH) * 10.).round() / 10.)));
                }
            }
            s.slide(&list, phase, cx);
        };
        match track {
            Track::Down(p) => {
                let (x, y) = p.unit();
                let far = |i: &usize| {
                    let (dx, dy) = (
                        (points[*i].0 - x as f64) * f64::from(p.bounds.size.width / px(1.)),
                        (points[*i].1 - y as f64) * f64::from(p.bounds.size.height / px(1.)),
                    );
                    dx * dx + dy * dy
                };
                self.band = (0..points.len()).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(2);
                let (_, freq, gain, width) = BANDS_OF_EQ[self.band];
                if p.clicks == 2 {
                    let def = registry::audio_effect("eq").unwrap();
                    let list: Vec<_> = [Some(freq), gain, width].into_iter().flatten().filter_map(|k| Some((k, def.param(k)?.default_value()))).collect();
                    self.grabbed = None;
                    self.slide(&list, Phase::Done, cx);
                } else {
                    self.grabbed = Some(Grab { x: points[self.band].0, y: points[self.band].1, q: width.map_or(1., read) });
                }
            }
            Track::Move(p) if p.moved() => write(self, p, Phase::Live, cx),
            Track::Move(_) => {}
            Track::Up(p) => {
                if p.moved() {
                    write(self, p, Phase::Done, cx);
                }
                self.grabbed = None;
            }
            Track::Cancel => {
                self.grabbed = None;
                self.slide(&[], Phase::Cancel, cx);
            }
        }
        cx.notify();
    }

    /// A drag of the transfer graph: sideways the threshold, up and down how strong it is.
    fn drag_transfer(&mut self, track: Track, e: &Effect, cx: &mut Context<Self>) {
        let fps = app(cx).read(cx).sequence().settings.rate.fps();
        let frame = transport(cx).read(cx).frame as f64;
        let read = |key: &str| setting(e, key, frame, fps);
        let kind = e.kind.clone();
        let write = |s: &Self, p: PointerAt, phase: Phase, cx: &mut App| {
            let Some(g) = s.grabbed else { return };
            let dx = f64::from((p.pos.x - p.start.x) / p.bounds.size.width) * -QUIET;
            let dy = f64::from((p.pos.y - p.start.y) / p.bounds.size.height);
            let tidy = |v: f64| Value::Num((v * 10.).round() / 10.);
            let list = match kind.as_str() {
                "compressor" => vec![("threshold", tidy((g.x + dx).clamp(-60., 0.))), ("ratio", tidy(1. / (1. - (1. - 1. / g.y + dy).clamp(0., 0.95))))],
                "limiter" => vec![("ceiling", tidy((g.y + dy * QUIET).clamp(-24., 0.)))],
                _ => vec![("threshold", tidy((g.x + dx).clamp(-90., 0.))), ("range", tidy((g.y + dy * QUIET).clamp(-90., 0.)))],
            };
            s.slide(&list, phase, cx);
        };
        match track {
            Track::Down(_) => {
                self.grabbed = Some(match e.kind.as_str() {
                    "compressor" => Grab { x: read("threshold"), y: read("ratio").max(1.), q: 0. },
                    "limiter" => Grab { x: 0., y: read("ceiling"), q: 0. },
                    _ => Grab { x: read("threshold"), y: read("range"), q: 0. },
                })
            }
            Track::Move(p) if p.moved() => write(self, p, Phase::Live, cx),
            Track::Move(_) => {}
            Track::Up(p) => {
                if p.moved() {
                    write(self, p, Phase::Done, cx);
                }
                self.grabbed = None;
            }
            Track::Cancel => {
                self.grabbed = None;
                self.slide(&[], Phase::Cancel, cx);
            }
        }
        cx.notify();
    }

    fn eq_graph(&self, e: &Effect, eq: Eq, rate: f64, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = *Theme::get(cx);
        let (reading, band, on, held) = (self.reading.clone(), self.band, e.enabled, self.grabbed.is_some());
        let points: [(f64, f64); 6] =
            [(eq.low_cut, 0.), (eq.low[0], eq.low[1]), (eq.mid1[0], eq.mid1[1]), (eq.mid2[0], eq.mid2[1]), (eq.high[0], eq.high[1]), (eq.high_cut, 0.)];
        let (me, e) = (cx.entity(), e.clone());
        div()
            .relative()
            .h(px(190.))
            .rounded(R_CLIP)
            .overflow_hidden()
            .bg(t.lane)
            .child(
                canvas(
                    |_, _, _| {},
                    move |b, _, window, cx| {
                        let (w, tall) = (f32::from(b.size.width), f32::from(b.size.height));
                        let x = |hz: f64| b.left() + px(place(hz) as f32 * w);
                        let y = |db: f64| b.top() + px((0.5 - db / REACH / 2.) as f32 * tall);
                        for (hz, name) in
                            [(50., "50"), (100., "100"), (200., "200"), (500., "500"), (1000., "1k"), (2000., "2k"), (5000., "5k"), (10000., "10k")]
                        {
                            window.paint_quad(fill(Bounds::new(point(x(hz), b.top()), size(px(1.), b.size.height)), t.line));
                            write(name.to_string(), point(x(hz) + px(3.), b.bottom() - px(15.)), t.faint, window, cx);
                        }
                        for db in [-12., 0., 12.] {
                            window.paint_quad(fill(
                                Bounds::new(point(b.left(), y(db)), size(b.size.width, px(1.))),
                                if db == 0. { t.faint.opacity(0.6) } else { t.line },
                            ));
                            write(format!("{}{db:.0}", if db > 0. { "+" } else { "" }), point(b.left() + px(if db == 0. { 18. } else { 4. }), y(db) - px(13.)), t.faint, window, cx);
                        }
                        // The highs of most sound are quiet, so the picture is tilted by 3 dB per octave.
                        let level = |s: &[f32], i: usize| {
                            let hz = hz_at((i as f64 + 0.5) / BANDS as f64);
                            ((s[i] + 3. * (hz / 1000.).log2() as f32 + 78.) / 78.).clamp(0., 1.)
                        };
                        if reading.after.len() == BANDS {
                            shape(b, BANDS, |i| level(&reading.after, i), t.text.opacity(0.1), window);
                            line(b, BANDS, |i| level(&reading.before, i), 1., t.text.opacity(0.22), window);
                        }
                        let steps = (w / 2.) as usize;
                        let ink = if on { t.text } else { t.dim };
                        line(b, steps, |i| (0.5 + eq.db(hz_at(i as f64 / (steps - 1).max(1) as f64), rate) / REACH / 2.) as f32, 2., ink, window);
                        for (i, (hz, db)) in points.iter().enumerate() {
                            let own = i == band;
                            let d = if own && held { 15. } else { 12. };
                            let at = point(x(*hz).clamp(b.left() + px(7.), b.right() - px(7.)), y(*db).clamp(b.top() + px(7.), b.bottom() - px(7.)));
                            window.paint_quad(fill(Bounds::centered_at(at, size(px(d + 4.), px(d + 4.))), t.lane).corner_radii(px(d / 2. + 2.)));
                            window.paint_quad(fill(Bounds::centered_at(at, size(px(d), px(d))), if own { t.hand } else { t.wave[0] }).corner_radii(px(d / 2.)));
                        }
                    },
                )
                .size_full(),
            )
            .child(pointer_area("eq", CursorStyle::Arrow, move |track, _, cx| me.update(cx, |s, cx| s.drag_eq(track, &e, cx))))
    }

    /// Frequency, gain and width of each band, under the graph.
    fn eq_bands(&self, e: &Effect, frame: f64, fps: f64, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = *Theme::get(cx);
        let def = registry::audio_effect("eq").unwrap();
        h().items_start().gap(px(4.)).children(BANDS_OF_EQ.iter().enumerate().map(|(i, (name, freq, gain, width))| {
            let me = cx.entity();
            let field = |key: &'static str, unit: &'static str| {
                let Some(ParamKind::Number { default, min, max, .. }) = def.param(key).map(|p| &p.kind) else { return div().into_any_element() };
                let me = me.clone();
                number(key, setting(e, key, frame, fps))
                    .range(*min, *max)
                    .fit()
                    .map(|n| if unit == "Hz" { n.step(5.).decimals(0) } else { n })
                    .unit(unit)
                    .default(*default)
                    .width(px(72.))
                    .on_change(move |v, phase, _, cx| {
                        me.update(cx, |s, cx| {
                            s.band = i;
                            s.slide(&[(key, Value::Num(v))], phase, cx);
                        })
                    })
                    .into_any_element()
            };
            v().w(px(72.))
                .gap(px(4.))
                .child(div().text_size(px(12.)).text_color(if i == self.band { t.hand } else { t.dim }).child(*name))
                .child(field(freq, "Hz"))
                .children(gain.map(|k| field(k, "dB")))
                .children(width.map(|k| field(k, "Q")))
        }))
    }

    /// The transfer curve and what the effect took away in the last seconds.
    fn level_graph(&self, e: &Effect, frame: f64, fps: f64, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = *Theme::get(cx);
        let transfer = Transfer::read(e, frame, fps);
        let (reading, past) = (self.reading.clone(), self.past.clone());
        let live = reading.input;
        let cut = reading.cut;
        let on = e.enabled;
        let (me, own) = (cx.entity(), e.clone());
        h().h(px(168.))
            .gap(px(8.))
            .items_stretch()
            .children(transfer.map(|f| {
                div()
                    .relative()
                    .flex_none()
                    .w(px(168.))
                    .rounded(R_CLIP)
                    .overflow_hidden()
                    .bg(t.lane)
                    .child(
                        canvas(
                            |_, _, _| {},
                            move |b, _, window, cx| {
                                let side = f32::from(b.size.width);
                                let at = |db: f64| ((db - QUIET) / -QUIET).clamp(0., 1.) as f32;
                                for db in [-48., -36., -24., -12.] {
                                    let k = at(db) * side;
                                    window.paint_quad(fill(Bounds::new(point(b.left() + px(k), b.top()), size(px(1.), b.size.height)), t.line));
                                    window.paint_quad(fill(Bounds::new(point(b.left(), b.bottom() - px(k)), size(b.size.width, px(1.))), t.line));
                                    write(format!("{db:.0}"), point(b.left() + px(k + 3.), b.bottom() - px(14.)), t.faint, window, cx);
                                }
                                line(b, 2, |i| i as f32, 1., t.faint.opacity(0.5), window);
                                let steps = 84;
                                line(b, steps, |i| at(f.out(QUIET * (1. - i as f64 / (steps - 1) as f64))), 2., if on { t.text } else { t.dim }, window);
                                let x = b.left() + px(at(f.threshold()) * side);
                                window.paint_quad(fill(Bounds::new(point(x, b.top()), size(px(1.), b.size.height)), t.hand.opacity(0.7)));
                                if live as f64 > QUIET {
                                    let p = point(b.left() + px(at(live as f64) * side), b.bottom() - px(at(f.out(live as f64)) * side));
                                    let p = point(p.x.min(b.right() - px(6.)), p.y.max(b.top() + px(6.)));
                                    window.paint_quad(fill(Bounds::centered_at(p, size(px(9.), px(9.))), t.hand).corner_radii(px(4.5)));
                                }
                            },
                        )
                        .size_full(),
                    )
                    .child(pointer_area("transfer", CursorStyle::PointingHand, move |track, _, cx| me.update(cx, |s, cx| s.drag_transfer(track, &own, cx))))
            }))
            .child(
                v().flex_1()
                    .min_w_0()
                    .rounded(R_CLIP)
                    .overflow_hidden()
                    .bg(t.lane)
                    .child(
                        h().flex_none()
                            .px(px(10.))
                            .h(px(26.))
                            .text_size(px(12.))
                            .child(div().text_color(t.dim).child("Turned down by"))
                            .child(spacer())
                            .child(
                                div()
                                    .font_family(MONO)
                                    .text_color(if cut < -0.1 { t.text } else { t.dim })
                                    .child(format!("{} dB", show_number((-cut * 10.).round() as f64 / 10., 1))),
                            ),
                    )
                    .child(
                        canvas(
                            |_, _, _| {},
                            move |b, _, window, cx| {
                                let tall = f32::from(b.size.height);
                                let y = |db: f32| (db / -24.).clamp(0., 1.) * tall;
                                for db in [-6, -12, -18] {
                                    window.paint_quad(fill(Bounds::new(point(b.left(), b.top() + px(y(db as f32))), size(b.size.width, px(1.))), t.line));
                                    write(format!("{}", -db), point(b.left() + px(4.), b.top() + px(y(db as f32) - 13.)), t.faint, window, cx);
                                }
                                let step = f32::from(b.size.width) / PAST as f32;
                                let first = PAST - past.len();
                                for (i, db) in past.iter().enumerate() {
                                    let high = y(*db);
                                    if high >= 0.5 {
                                        window.paint_quad(fill(
                                            Bounds::new(point(b.left() + px((first + i) as f32 * step), b.top()), size(px(step.max(1.)), px(high))),
                                            t.wave[0],
                                        ));
                                    }
                                }
                                window.paint_quad(fill(Bounds::new(point(b.right() - px(6.), b.top()), size(px(6.), px(y(cut)))), t.dim));
                            },
                        )
                        .flex_1(),
                    ),
            )
    }

    /// One row for a setting.
    fn setting(&self, e: &Effect, p: &'static ParamDef, frame: f64, fps: f64, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let def = registry::audio_effect(&e.kind).unwrap();
        let value = def.value(&e.params, p.key, frame, fps);
        let changed = value != p.default_value();
        let (target, id, key) = (self.target.clone(), self.effect, p.key);
        let send = move |v: Value, phase: Phase, cx: &mut App| slide_params(&target, id, &[(key, v)], phase, cx);
        let (reset, usual) = (send.clone(), p.default_value());
        let control = match &p.kind {
            ParamKind::Number { default, min, max, unit } => {
                let (a, b) = (send.clone(), send);
                // Frequencies and times need more room at their low end.
                let curve = if matches!(*unit, "Hz" | "ms") || max / min.max(1.) > 100. { 3. } else { 1. };
                let origin = if *min < 0. && *max > 0. {
                    0.
                } else if *max <= 0. {
                    *max
                } else {
                    *min
                };
                h().flex_1()
                    .gap(px(8.))
                    .child(
                        div().flex_1().child(
                            slider((key, 0usize), value.num(), *min, *max)
                                .default(*default)
                                .origin(origin)
                                .curve(curve)
                                .on_change(move |v, phase, _, cx| a(v.into(), phase, cx)),
                        ),
                    )
                    .child(
                        number((key, 1usize), value.num())
                            .range(*min, *max)
                            .fit()
                            .unit(*unit)
                            .default(*default)
                            .width(px(78.))
                            .on_change(move |v, phase, _, cx| b(v.into(), phase, cx)),
                    )
                    .into_any_element()
            }
            ParamKind::Bool { .. } => toggle(key, value.num() != 0.).on_change(move |on, _, cx| send(Value::Bool(on), Phase::Done, cx)).into_any_element(),
            ParamKind::Choice { options, .. } => {
                let on = options.iter().position(|o| value == Value::from(*o)).unwrap_or(0);
                let options = *options;
                segmented(key, options.iter().map(|o| choice(title(o))).collect(), on, move |i, _, cx| send(Value::from(options[i]), Phase::Done, cx))
                    .into_any_element()
            }
            ParamKind::Track => {
                let own = track_of(&self.target);
                let tracks: Vec<(Id, SharedString)> = std::iter::once((0, "Nothing".into()))
                    .chain(app(cx).read(cx).sequence().tracks_of(TrackKind::Audio).filter(|t| Some(t.id) != own).map(|t| (t.id, t.name.clone().into())))
                    .collect();
                let on = tracks.iter().position(|t| t.0 as f64 == value.num());
                let names: Vec<Choose> = tracks.iter().map(|t| t.1.clone().into()).collect();
                div()
                    .flex_1()
                    .child(
                        select(key, names, on, move |i, _, cx| send(Value::Num(tracks[i].0 as f64), Phase::Done, cx))
                            .wide()
                            .placeholder("A track that is gone"),
                    )
                    .into_any_element()
            }
            _ => div().into_any_element(),
        };
        h().gap(px(10.))
            .min_h(px(28.))
            .child(div().w(px(104.)).flex_none().child(param_label((key, 2usize), p.name, changed, move |_, cx| reset(usual.clone(), Phase::Done, cx), cx)))
            .child(control)
    }
}

/// "tape" as "Tape".
fn title(word: &str) -> SharedString {
    let mut c = word.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default().into()
}

/// Writes one short line of numbers on a graph.
fn write(s: String, at: gpui::Point<Pixels>, color: Hsla, window: &mut Window, cx: &mut App) {
    crate::draw::text(s, at, 16., 12., true, color, window, cx);
}

/// A filled shape over `count` even steps. `high` gives 0 for the bottom and 1 for the top.
fn shape(b: Bounds<Pixels>, count: usize, high: impl Fn(usize) -> f32, color: impl Into<Background>, window: &mut Window) {
    let mut p = PathBuilder::fill();
    p.move_to(point(b.left(), b.bottom()));
    for i in 0..count {
        p.line_to(point(b.left() + b.size.width * (i as f32 / (count - 1).max(1) as f32), b.bottom() - b.size.height * high(i)));
    }
    p.line_to(point(b.right(), b.bottom()));
    p.close();
    if let Ok(p) = p.build() {
        window.paint_path(p, color);
    }
}

fn line(b: Bounds<Pixels>, count: usize, high: impl Fn(usize) -> f32, thick: f32, color: Hsla, window: &mut Window) {
    let mut p = PathBuilder::stroke(px(thick));
    for i in 0..count {
        let at = point(b.left() + b.size.width * (i as f32 / (count - 1).max(1) as f32), b.bottom() - b.size.height * high(i));
        if i == 0 {
            p.move_to(at);
        } else {
            p.line_to(at);
        }
    }
    if let Ok(p) = p.build() {
        window.paint_path(p, color);
    }
}

fn effect_menu(target: Target, e: &Effect, def: &'static Def) -> Vec<Item> {
    let id = e.id;
    let all: Vec<(&'static str, Value)> = def.params.iter().filter(|p| !matches!(p.kind, ParamKind::Track)).map(|p| (p.key, p.default_value())).collect();
    vec![
        item("Reset all settings", move |_, cx| slide_params(&target, id, &all, Phase::Done, cx)).icon("refresh").into(),
        item("Remove effect", move |window, cx| {
            app(cx).update(cx, |s, cx| _ = s.edit_all("Remove effect", vec![Command::RemoveEffect { effect: id }], cx));
            close_top(window, cx);
        })
        .icon("trash")
        .danger()
        .into(),
    ]
}

impl Render for EffectEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *Theme::get(cx);
        let state = app(cx);
        let s = state.read(cx);
        let settings = &s.sequence().settings;
        let (fps, rate) = (settings.rate.fps(), settings.sample_rate as f64);
        let frame = transport(cx).read(cx).frame as f64;
        let shell = crate::ui::panel_box(cx).id("effect").track_focus(&self.focus).w(px(WIDTH)).p(px(12.)).gap(px(10.));
        let Some(e) = strip_of(s, &self.target).and_then(|x| x.effects.iter().find(|e| e.id == self.effect)).cloned() else {
            return shell.child(div().text_size(px(13.)).text_color(t.dim).child("This effect is no longer there."));
        };
        let Some(def) = registry::audio_effect(&e.kind) else {
            return shell.child(div().text_size(px(13.)).text_color(t.dim).child("This version of the app does not know this effect."));
        };
        let owner = match &self.target {
            Target::Track { id } => s.sequence().track(*id).map_or(String::new(), |t| t.name.clone()),
            Target::ClipAudio { id } => s.sequence().find_clip(*id).map_or(String::new(), |c| c.1.name.clone()),
            _ => "The whole film".into(),
        };
        let (id, on, own, menu) = (e.id, e.enabled, self.target.clone(), e.clone());
        let head = h()
            .gap(px(8.))
            .child(toggle("on", on).on_change(move |on, _, cx| {
                app(cx).update(cx, |s, cx| {
                    _ = s.edit_all(if on { "Switch effect on" } else { "Switch effect off" }, vec![Command::EnableEffect { effect: id, enabled: on }], cx)
                });
            }))
            .child(div().text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(def.name))
            .child(div().flex_1().truncate().text_size(px(13.)).text_color(t.dim).child(owner))
            .child(icon_button("more", "dots").ghost().tip("More").on_open(move |b, window, cx| {
                let items = effect_menu(own.clone(), &menu, def);
                open_menu(Place::BelowEnd(b), items, window, cx);
            }))
            .child(icon_button("close", "x").ghost().tip("Close").on_click(|_, window, cx| {
                close_top(window, cx);
            }));
        let body = v().gap(px(10.)).when(!on, |d| d.opacity(crate::theme::O_OFF));
        let body = if e.kind == "eq" {
            let eq = Eq::read(&e, frame, fps);
            body.child(self.eq_graph(&e, eq, rate, cx)).child(self.eq_bands(&e, frame, fps, cx))
        } else {
            let rows: Vec<_> = def.params.iter().map(|p| self.setting(&e, p, frame, fps, cx).into_any_element()).collect();
            body.child(div().text_size(px(13.)).text_color(t.dim).child(def.about))
                .when(cuts(&e.kind), |d| d.child(self.level_graph(&e, frame, fps, cx)))
                .child(v().gap(px(2.)).children(rows))
        };
        shell.child(head).child(body).when(e.kind == "eq", |d| {
            d.child(div().text_size(px(12.)).text_color(t.dim).child("Drag a point. Hold Alt to change its width. Double click to reset it."))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_core::value::{Ease, Param};

    #[test]
    fn a_setting_with_keyframes_gets_one_at_the_playhead() {
        let mut p = Param::from(-20.);
        p.set_key(0, Value::Num(-20.), Some(Ease::Linear));
        let e = Effect { id: 4, kind: "compressor".into(), enabled: true, params: [("threshold".to_string(), p)].into(), masks: vec![] };
        let list = set_params(&Target::Track { id: 1 }, &e, &[("threshold", (-10.).into()), ("ratio", 2f64.into())], 30);
        let frames: Vec<Option<i64>> = list.iter().map(|c| if let Command::SetStripParam { frame, .. } = c { *frame } else { None }).collect();
        assert_eq!(frames, [Some(30), None]);
    }

    #[test]
    fn every_point_of_the_equaliser_moves_real_settings() {
        let def = registry::audio_effect("eq").unwrap();
        let mut keys: Vec<&str> = BANDS_OF_EQ.iter().flat_map(|b| [Some(b.1), b.2, b.3]).flatten().collect();
        assert!(keys.iter().all(|k| def.param(k).is_some()));
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), def.params.len());
    }
}
