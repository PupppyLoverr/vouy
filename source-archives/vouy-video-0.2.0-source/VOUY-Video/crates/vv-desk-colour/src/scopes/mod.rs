//! The scope: the light and the colours of the picture as a graph with its numbers. It is the face of the right side while
//! Colour is open (6.3).

pub mod trace;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyView, App, AppContext, Bounds, Context, IntoElement, MouseMoveEvent, Pixels, Render, RenderImage, SharedString, Window, canvas, div, prelude::*, px,
    relative,
};
use serde::{Deserialize, Serialize};
use vv_core::ColorMode;
use vv_engine::frame::Frame;
use vv_engine::frame::color::to_linear;
use vv_engine::render::Options;
use vv_engine::render::scopes::{self, Reading};

use crate::commands::command;
use crate::prefs;
use crate::registry::Registry;
use crate::state::{AppEvent, app, transport};
use crate::theme::{R_CLIP, Sizes, Theme, hex, mono};
use crate::ui::{Item, Place, drop_picture, h, icon_button, item, measure, open_menu, paint_picture, property_row, scroll_area, select, to_image, v};
use trace::{RIM, Scale, Unit, WHITE, Wave, chroma, histogram, trace, vector};

pub fn register(r: &mut Registry) {
    r.command(command("scopes.show", "Show the scopes", "Colour", "wave-saw-tool", |_, cx| crate::window::show_panel("scopes", cx)));
}

pub fn make(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(Scope::new).into()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Waveform,
    Parade,
    Overlay,
    Vectorscope,
    Histogram,
}

impl Kind {
    const ALL: [(Kind, &'static str); 5] = [
        (Kind::Parade, "Red, green, blue"),
        (Kind::Waveform, "Brightness"),
        (Kind::Vectorscope, "Colour wheel"),
        (Kind::Histogram, "Histogram"),
        (Kind::Overlay, "Red, green, blue in one"),
    ];

    fn wave(self) -> Option<Wave> {
        match self {
            Kind::Waveform => Some(Wave::Luma),
            Kind::Parade => Some(Wave::Parade),
            Kind::Overlay => Some(Wave::Overlay),
            _ => None,
        }
    }
}

/// What is remembered. The settings of 0.1.0 for several scopes are passed over.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Setup {
    kind: Kind,
    unit: Option<Unit>,
    /// Brightness of the traces, 1 being normal.
    gain: f32,
    /// How much the colour wheel is magnified: 1, 2 or 4.
    zoom: f32,
}

impl Default for Setup {
    fn default() -> Self {
        Self { kind: Kind::Parade, unit: None, gain: 1., zoom: 1. }
    }
}

const NOTE: &str = "scopes";

fn setup(cx: &App) -> Setup {
    let mut s: Setup = prefs::get(cx).note(NOTE).unwrap_or_default();
    s.gain = s.gain.clamp(0.2, 4.);
    s.zoom = s.zoom.clamp(1., 4.);
    s
}

fn change(cx: &mut App, f: impl FnOnce(&mut Setup)) {
    let mut s = setup(cx);
    f(&mut s);
    prefs::set(cx, |p| p.remember(NOTE, &s));
}

/// The ground of the plots. It stays dark in the light colours too: a trace is light, and faint ones must be seen.
const GROUND: u32 = 0x0e0f11;

struct Scope {
    image: Option<Arc<RenderImage>>,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    /// The room under the name of the clip.
    room: Rc<Cell<Bounds<Pixels>>>,
    /// How it was drawn.
    face: Face,
    reading: Option<Reading>,
    hdr: bool,
    busy: bool,
    /// What the graph was drawn from: picture, size and settings.
    drawn: Option<Key>,
    /// Set when the scope is drawn and cleared when a graph is started, so that a hidden scope costs nothing.
    visible: bool,
    /// Pixels of the screen per point.
    scale: f32,
    /// The height of the pointer in the graph, to read a value.
    probe: Option<f32>,
}

#[derive(Clone, PartialEq)]
struct Key {
    picture: u64,
    frame: i64,
    size: (usize, usize),
    setup: Setup,
}

/// The least time between two graphs during playback. The picture comes first, and graphs faster than this cannot be read.
const PACE: Duration = Duration::from_millis(66);

impl Scope {
    fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&transport(cx), |s: &mut Self, _, cx| s.refresh(cx)).detach();
        cx.subscribe(&app(cx), |s: &mut Self, _, e: &AppEvent, cx| {
            if matches!(e, AppEvent::Opened) {
                s.drawn = None;
                cx.notify();
            }
        })
        .detach();
        Self { image: None, bounds: Rc::default(), room: Rc::default(), face: Face::default(), reading: None, hdr: false, busy: false, drawn: None, visible: false, scale: 1., probe: None }
    }

    /// Draws the graphs of the newest picture on another thread. Pictures that come while one is being read are left out.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.busy || !self.visible {
            return;
        }
        let state = app(cx);
        let s = state.read(cx);
        let hdr = s.sequence().settings.color != ColorMode::Rec709;
        let Some((at, picture)) = s.session.player().picture() else { return };
        let setup = setup(cx);
        let dense = self.scale;
        let b = self.bounds.get().size;
        let size = ((f32::from(b.width) * dense) as usize, (f32::from(b.height) * dense) as usize);
        let key = Key { picture: transport(cx).read(cx).picture, frame: at, size, setup };
        if self.drawn.as_ref() == Some(&key) || size.0 < 8 || size.1 < 8 {
            return;
        }
        let playing = transport(cx).read(cx).playing;
        // The preview of an HDR film is fitted to a normal screen, so its scopes need a picture of their own.
        let own = hdr.then(|| (s.session.clone(), s.project.clone(), s.project.active_sequence));
        let scale = (960. / s.sequence().settings.width as f32).min(1.);
        self.busy = true;
        self.visible = false;
        self.drawn = Some(key.clone());
        let begun = Instant::now();
        cx.spawn(async move |this, cx| {
            let work = cx.background_executor().spawn(async move {
                let wide = own.map(|(session, project, sequence)| {
                    session.render_project(&project, sequence, at, Options { scale, draft: true, transparent: false, sdr_preview: false })
                });
                let f: Frame = wide.unwrap_or_else(|| cut(&picture));
                let scale = Scale::new(key.setup.unit.unwrap_or(if hdr { Unit::Nits } else { Unit::Percent }), hdr);
                let (w, h) = key.size;
                let image = to_image(&match key.setup.kind.wave() {
                    Some(wave) => trace(&f, w, h, wave, &scale, key.setup.gain),
                    None if key.setup.kind == Kind::Vectorscope => vector(&f, w.min(h), key.setup.zoom, key.setup.gain),
                    None => histogram(&f, w, h, &scale, key.setup.gain),
                });
                (image, scopes::read(inside(&f).as_ref().unwrap_or(&f)))
            });
            let (image, reading) = work.await;
            this.update(cx, |s, cx| {
                s.hdr = hdr;
                s.reading = Some(reading);
                if let Some(old) = std::mem::replace(&mut s.image, image) {
                    drop_picture(old, cx);
                }
                cx.notify();
            })
            .ok();
            // On a slow machine the graphs rest as long as they work, so that they never take more than half a core.
            let took = begun.elapsed();
            if playing {
                cx.background_executor().timer(PACE.saturating_sub(took).max(took)).await;
            }
            this.update(cx, |s, cx| {
                s.busy = false;
                s.refresh(cx);
            })
            .ok();
        })
        .detach();
    }
}

/// The picture as a normal film stores it: nothing below black or above white. What the colour settings push further is lost, and
/// the scopes have to show that as clipped.
fn cut(f: &Frame) -> Frame {
    let mut f = f.clone();
    f.pixels_mut().iter_mut().for_each(|p| *p = [p[0].clamp(0., p[3]), p[1].clamp(0., p[3]), p[2].clamp(0., p[3]), p[3]]);
    f
}

/// The picture without the black bars around it, or nothing when it has none. Bars are no lost shadows, so the numbers
/// leave them out. A picture that is black all over is read as it is.
fn inside(f: &Frame) -> Option<Frame> {
    let black = |p: &vv_engine::frame::Px| p[0].max(p[1]).max(p[2]) <= 0.002;
    let (w, h) = f.size();
    let row = |y: &usize| !f.row(*y).iter().all(black);
    let (top, bottom) = ((0..h).find(row)?, (0..h).rev().find(row)?);
    let column = |x: &usize| !(top..=bottom).all(|y| black(&f.at(*x, y)));
    let (left, right) = ((0..w).find(column)?, (0..w).rev().find(column)?);
    ((left, top, right + 1, bottom + 1) != (0, 0, w, h)).then(|| Frame::from_fn(right + 1 - left, bottom + 1 - top, |x, y| f.at(left + x, top + y)))
}

/// The lines of the vectorscope: rim, cross, the line that skin tones follow, and the colours of a test card.
fn dial(zoom: f32, ink: gpui::Hsla) -> impl IntoElement {
    let card = [("R", [1., 0., 0.]), ("Mg", [1., 0., 1.]), ("B", [0., 0., 1.]), ("Cy", [0., 1., 1.]), ("G", [0., 1., 0.]), ("Yl", [1., 1., 0.])];
    // Shares of the side, from the left and from the top.
    let marks = card.map(|(n, c)| {
        let [x, y] = chroma(c.map(|v: f32| v * 0.75));
        (n, c, (0.5 + x / RIM / 2. * zoom, 0.5 - y / RIM / 2. * zoom))
    });
    let marks: Vec<_> = marks.into_iter().filter(|m| (m.2.0 - 0.5).hypot(m.2.1 - 0.5) < 0.49).collect();
    let names: Vec<_> = marks
        .iter()
        .map(|(name, c, (x, y))| {
            let far = (x - 0.5).hypot(y - 0.5);
            let (x, y) = (x + (x - 0.5) / far * 0.1, y + (y - 0.5) / far * 0.1);
            let text = div().absolute().left(px(-14.)).top(px(-8.)).w(px(28.)).flex().justify_center().text_size(crate::theme::Type::LABEL.size).text_color(tint(*c)).child(*name);
            div().absolute().left(relative(x)).top(relative(y)).child(text)
        })
        .collect();
    let lines = canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let r = b.size.width / 2.;
            let at = |x: f32, y: f32| gpui::point(b.left() + b.size.width * x, b.top() + b.size.height * y);
            let mut stroke = |points: Vec<gpui::Point<Pixels>>, wide: f32, color: gpui::Hsla| {
                let mut p = gpui::PathBuilder::stroke(px(wide));
                p.move_to(points[0]);
                points[1..].iter().for_each(|q| p.line_to(*q));
                if let Ok(p) = p.build() {
                    window.paint_path(p, color);
                }
            };
            for (part, strong) in [(1., 0.34), (0.5, 0.14)] {
                let ring = (0..=96).map(|i| i as f32 / 96. * std::f32::consts::TAU);
                stroke(ring.map(|a| b.center() + gpui::point(r * part * a.cos(), r * part * a.sin())).collect(), 1., ink.opacity(strong));
            }
            stroke(vec![at(0., 0.5), at(1., 0.5)], 1., ink.opacity(0.14));
            stroke(vec![at(0.5, 0.), at(0.5, 1.)], 1., ink.opacity(0.14));
            let skin = 123_f32.to_radians();
            stroke(vec![at(0.5, 0.5), at(0.5 + skin.cos() / 2., 0.5 - skin.sin() / 2.)], 1.5, hex(0xffb88c).opacity(0.7));
            for (_, c, (x, y)) in marks {
                let d = 0.02;
                stroke(vec![at(x - d, y - d), at(x + d, y - d), at(x + d, y + d), at(x - d, y + d), at(x - d, y - d)], 1.25, tint(c));
            }
        },
    );
    div().absolute().size_full().child(lines.size_full()).children(names)
}

fn tint(c: [f32; 3]) -> gpui::Hsla {
    let c = c.map(|v| 0.42 + v * 0.58);
    crate::ui::to_hsla([c[0], c[1], c[2], 1.])
}

/// A share of the picture in words. Tiny shares are not worth a warning.
fn share(part: f32) -> Option<String> {
    let percent = part * 100.;
    if percent < 0.05 {
        None
    } else if percent < 1. {
        Some(format!("{percent:.1} %"))
    } else {
        Some(format!("{percent:.0} %"))
    }
}

/// A level in the unit of the scale. Percent and IRE count the same.
fn level(v: f32, unit: Unit) -> String {
    match unit {
        Unit::Nits => format!("{:.0} nits", to_linear(v.max(0.)) * WHITE),
        Unit::Ire => format!("{:.0} IRE", v * 100.),
        Unit::Percent => format!("{:.0} %", v * 100.),
    }
}

/// The rows under the graph.
fn facts(r: &Reading, unit: Unit) -> [(&'static str, String); 4] {
    let clipped = share(r.clipped_low + r.clipped_high).unwrap_or_else(|| "0 %".into());
    [("Brightest", level(r.max, unit)), ("Darkest", level(r.min, unit)), ("Mean", level(r.mean, unit)), ("Clipped", clipped)]
}

/// How much the colour wheel can spread weak colours.
const ZOOMS: [f32; 3] = [1., 2., 4.];
const GAINS: [(&str, f32); 4] = [("Faint trace", 0.5), ("Normal trace", 1.), ("Bright trace", 2.), ("Very bright trace", 4.)];

fn menu(kind: Kind, unit: Unit, now: &Setup) -> Vec<Item> {
    let mut items = vec![];
    if kind == Kind::Vectorscope {
        items.extend(ZOOMS.map(|z| {
            let name: SharedString = if z == 1. { "Whole wheel".into() } else { format!("{z} times larger").into() };
            item(name, move |_, cx| change(cx, |s| s.zoom = z)).checked(now.zoom == z).into()
        }));
    }
    items.extend(Unit::ALL.map(|u| item(format!("Count in {}", if u.0 == Unit::Ire { "IRE" } else if u.0 == Unit::Nits { "nits" } else { "percent" }), move |_, cx| change(cx, |s| s.unit = Some(u.0))).checked(unit == u.0).into()));
    items.push(Item::Line);
    let near = GAINS.iter().min_by(|a, b| (a.1 / now.gain).ln().abs().total_cmp(&(b.1 / now.gain).ln().abs())).map(|g| g.0);
    items.extend(GAINS.map(|(name, g)| item(name, move |_, cx| change(cx, |s| s.gain = g)).checked(near == Some(name)).into()));
    items
}

/// Between the select, the graph and the rows.
const GAP: f32 = 6.;
/// The lowest graph that can be read.
const LEAST: f32 = 88.;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Face {
    /// How high the graph is.
    high: f32,
    /// How high each row is.
    row: f32,
    /// The rows stand at the right of the graph and not under it.
    beside: bool,
    fits: bool,
}

/// `free` is the height for the graph and the rows. A low window has the rows beside the graph, so that all four are seen.
fn face(free: f32, row: f32) -> Face {
    let under = free - GAP - 4. * row;
    if under >= LEAST {
        return Face { high: under.min(170.).floor(), row, beside: false, fits: true };
    }
    let high = free.clamp(LEAST, 120.).floor();
    Face { high, row: (high / 4.).min(row), beside: true, fits: free >= LEAST }
}

impl Scope {
    fn unit(&self, now: &Setup) -> Unit {
        now.unit.unwrap_or(if self.hdr { Unit::Nits } else { Unit::Percent })
    }

    /// How the graph and its four rows share the room under the name of the clip.
    fn face(&self, cx: &App) -> Face {
        let z = Sizes::get(cx);
        face(f32::from(self.room.get().size.height) - f32::from(z.h_btn) - GAP, f32::from(z.h_row))
    }

    fn plot(&self, now: &Setup, high: f32, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let z = *Sizes::get(cx);
        let kind = now.kind;
        let unit = self.unit(now);
        let scale = Scale::new(unit, self.hdr);
        let ink = hex(0xd6d9df);
        let probe = self.probe.filter(|_| kind.wave().is_some());
        let label = move |name: &str| div().text_size(z.label.size).font_family(mono()).whitespace_nowrap().text_color(ink.opacity(0.75)).child(name.to_string());
        let line = |strong: bool| ink.opacity(if strong { 0.30 } else { 0.13 });
        // The dark ground, the lines at 0 and 100 strong. Every second name is left out where they would touch.
        let step = scale.marks.len().div_ceil(if high < 130. { 3 } else { 5 }).max(1);
        let shown = |i: usize, strong: bool| strong || i.is_multiple_of(step);
        let lines: Vec<gpui::AnyElement> = match kind {
            Kind::Vectorscope => vec![],
            Kind::Histogram => scale
                .marks
                .iter()
                .enumerate()
                .map(|(i, (v, name, strong))| {
                    let name = div().absolute().left(px(-20.)).w(px(40.)).top(relative(1.)).mt(px(1.)).flex().justify_center().child(label(name));
                    let line = div().absolute().top_0().bottom_0().left(relative(1. - scale.place(*v))).w(px(1.)).bg(line(*strong));
                    line.when(shown(i, *strong), |d| d.child(name)).into_any_element()
                })
                .collect(),
            _ => scale
                .marks
                .iter()
                .enumerate()
                .map(|(i, (v, name, strong))| {
                    let name = div().absolute().right(relative(1.)).mr(px(6.)).top(px(-8.)).child(label(name));
                    let line = div().absolute().left_0().right_0().top(relative(scale.place(*v))).h(px(1.)).bg(line(*strong));
                    line.when(shown(i, *strong), |d| d.child(name)).into_any_element()
                })
                .collect(),
        };
        let gutter = if kind.wave().is_none() { 8. } else if unit == Unit::Nits { 36. } else { 30. };
        let foot = if kind == Kind::Histogram { 20. } else { 6. };
        let room = self.bounds.get().size;
        let side = room.width.min(room.height);
        let read = probe.map(|y| {
            let text = z.label.number().on(div()).absolute().right(px(2.)).px(px(5.)).rounded(R_CLIP).bg(gpui::black().opacity(0.75)).text_color(gpui::white());
            let text = if y > 0.15 { text.bottom(px(3.)) } else { text.top(px(3.)) };
            div().absolute().left_0().right_0().top(relative(y)).h(px(1.)).bg(gpui::white().opacity(0.55)).child(text.child(scale.read(y, unit)))
        });
        let (image, bounds, zoom) = (self.image.clone(), self.bounds.clone(), now.zoom);
        div().relative().flex_none().w_full().h(px(high)).rounded(R_CLIP).overflow_hidden().bg(hex(GROUND)).child(
            div()
                .id("plot")
                .absolute()
                .left(px(gutter))
                .right(px(6.))
                .top(px(6.))
                .bottom(px(foot))
                .child(measure(self.bounds.clone()))
                .children(lines)
                .map(|d| {
                    let trace = image.map(|i| canvas(|_, _, _| {}, move |b, _, window, _| paint_picture(&i, b, false, px(0.), window)).absolute().size_full());
                    if kind != Kind::Vectorscope {
                        return d.children(trace);
                    }
                    // The wheel is a square in the middle.
                    let (x, y) = ((room.width - side) / 2., (room.height - side) / 2.);
                    d.child(div().absolute().left(x).top(y).size(side).children(trace).child(dial(zoom, ink)))
                })
                .children(read)
                .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                    let b = bounds.get();
                    let y = f32::from(e.position.y - b.top()) / f32::from(b.size.height).max(1.);
                    s.probe = (0. ..=1.).contains(&y).then_some(y);
                    cx.notify();
                }))
                .on_hover(cx.listener(|s, on: &bool, _, cx| {
                    if !on {
                        s.probe = None;
                        cx.notify();
                    }
                })),
        )
    }
}

impl Render for Scope {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.visible = true;
        self.scale = window.scale_factor();
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let now = setup(cx);
        // Size and settings are known after this drawing.
        let again = cx.weak_entity();
        window.on_next_frame(move |_, cx| {
            _ = again.update(cx, |s, cx| {
                if s.face != s.face(cx) {
                    cx.notify();
                }
                s.refresh(cx)
            })
        });
        let shape = self.face(cx);
        self.face = shape;
        let on = Kind::ALL.iter().position(|k| k.0 == now.kind);
        let unit = self.unit(&now);
        // Without a picture the rows keep their places.
        let facts = facts(&self.reading.clone().unwrap_or_default(), unit);
        let some = self.reading.is_some();
        let setup = now.clone();
        let face = v()
            .w_full()
            .text_color(t.text)
            .child(
                h().flex_none()
                    .h(z.h_btn)
                    .gap(px(4.))
                    .child(div().flex_1().min_w_0().child(
                        select("scope", Kind::ALL.iter().map(|k| k.1.into()).collect(), on, |i, _, cx| change(cx, |s| s.kind = Kind::ALL[i].0)).wide(),
                    ))
                    .child(icon_button("scope-more", "dots").tip("Unit and brightness of the scope").on_open(move |b, window, cx| {
                        open_menu(Place::BelowEnd(b), menu(setup.kind, unit, &setup), window, cx);
                    })),
            )
            .child({
                let plot = self.plot(&now, shape.high, cx);
                let rows = v().children(facts.map(|(name, value)| {
                    let value = z.body.number().on(div()).text_color(if some { t.text } else { t.dim }).child(if some { value } else { "None".into() });
                    div().h(px(shape.row)).flex().items_center().child(property_row(name, name).value(value))
                }));
                let both = if shape.beside { h().items_start() } else { v() };
                both.w_full()
                    .mt(px(GAP))
                    .gap(px(if shape.beside { 12. } else { GAP }))
                    .child(div().flex_1().min_w_0().when(!shape.beside, |d| d.w_full().flex_none()).child(plot))
                    .child(rows.flex_none().map(|d| if shape.beside { d.w(px(124.)) } else { d.w_full() }))
            });
        let face = if shape.fits { face.into_any_element() } else { scroll_area("scope-face").child(face).into_any_element() };
        div().relative().size_full().child(measure(self.room.clone())).child(face)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_settings_are_read() {
        let s: Setup = serde_json::from_str(r#"{"count":4,"kinds":["waveform","parade","overlay","histogram"],"gain":2.0}"#).unwrap();
        assert_eq!((s.kind, s.gain), (Kind::Parade, 2.));
    }

    #[test]
    fn the_numbers_under_the_scope_are_those_of_the_picture() {
        let mut f = Frame::filled(100, 1, [0.5, 0.5, 0.5, 1.]);
        f.pixels_mut()[..3].fill([1., 1., 1., 1.]);
        f.pixels_mut()[3] = [0., 0., 0., 1.];
        let of = |unit| facts(&scopes::read(&f), unit).map(|(_, v)| v);
        assert_eq!(of(Unit::Percent), ["100 %", "0 %", "51 %", "4 %"]);
        assert_eq!(of(Unit::Nits)[0], "203 nits");
    }

    #[test]
    fn black_bars_are_not_clipped() {
        let mut f = Frame::filled(100, 60, [0.5, 0.5, 0.5, 1.]);
        f.pixels_mut()[..1000].fill([0., 0., 0., 1.]);
        f.pixels_mut()[5000..].fill([0., 0., 0., 1.]);
        f.pixels_mut()[2050] = [0., 0., 0., 1.];
        let i = inside(&f).unwrap();
        assert_eq!(i.size(), (100, 40));
        assert_eq!(facts(&scopes::read(&i), Unit::Percent)[3].1, "0 %");
        assert!(inside(&Frame::filled(8, 8, [0.; 4])).is_none(), "a black picture stays what it is");
        assert!(inside(&i).is_none());
    }

    #[test]
    fn all_four_numbers_are_seen_in_a_low_window() {
        let (large, low) = (face(245., 28.), face(88., 24.));
        assert_eq!((large.beside, large.high, large.fits), (false, 127., true));
        assert_eq!((low.beside, low.row, low.fits), (true, 22., true));
        assert!(!face(60., 24.).fits, "then the side scrolls");
        assert_eq!(face(900., 28.).high, 170.);
    }

    #[test]
    fn small_shares_are_no_warning() {
        assert_eq!(share(0.0002), None);
        assert_eq!(share(0.004).as_deref(), Some("0.4 %"));
        assert_eq!(share(0.126).as_deref(), Some("13 %"));
    }

    #[test]
    fn a_normal_film_ends_at_white() {
        let f = cut(&Frame::filled(8, 8, [1.7, 0.5, -0.2, 1.]));
        assert_eq!(f.at(0, 0), [1., 0.5, 0., 1.]);
        assert!(scopes::read(&f).clipped_high > 0.99);
    }
}
