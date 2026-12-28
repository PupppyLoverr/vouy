//! The view of the tool Colour: the clips before and after, and under them the part that is open.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, AnyView, App, AppContext, Context, ElementId, Entity, FocusHandle, Global, IntoElement, MouseButton, Render, SharedString, StyleRefinement, Window,
    canvas, div, prelude::*, px,
};
use vv_core::model::{Clip, Effect};
use vv_core::registry::{self, ParamDef};
use vv_core::{Command, Id, Value};

use super::graph::{self, Base, Effect as Bends, graph};
use super::{Part, compare, grade, key, matching, near, open_now, rows, store};
use crate::state::{app, transport};
use crate::theme::{R_CLIP, Sizes, Theme};
use crate::ui::{
    Phase, Place, button, empty, h, icon_button, item, key_focus, named_command_button, number, open_menu, paint_picture, property_row, scroll_area,
    tip, toggle, tool_head_height, unpush, v, wheel,
};
use crate::{asks, layout};

const TONES: [(&str, &str); 4] = [("master", "Brightness"), ("red", "Red"), ("green", "Green"), ("blue", "Blue")];
const BENDS: [(&str, &str, Base); 4] = [
    ("hue_hue", "Hue by hue", Base::Hue(Bends::Hue)),
    ("hue_sat", "Saturation by hue", Base::Hue(Bends::Saturation)),
    ("hue_luma", "Brightness by hue", Base::Hue(Bends::Light)),
    ("luma_sat", "Saturation by brightness", Base::Light),
];
/// The rows at the left of the wheels, in their order.
const FIRST: [&str; 9] = ["exposure", "contrast", "highlights", "shadows", "whites", "blacks", "temperature", "tint", "saturation"];
/// The wheels with the names of the window. The rows Highlights and Shadows change brightness and never share a name with them.
const WHEELS: [(&str, &str); 4] = [("lift", "Dark"), ("gamma", "Middle"), ("gain", "Bright"), ("offset", "All")];

struct Tool {
    near: Entity<near::Near>,
    /// The point touched last on each curve.
    picked: HashMap<&'static str, usize>,
    key: Entity<key::KeyPicture>,
    /// What was drawn, so that a playing film only draws again what changes.
    seen: (Vec<Id>, i64, u64),
    /// How often each brightness occurs, and the picture it was read from.
    bars: (u64, [Rc<Vec<f32>>; 4]),
    counting: bool,
    /// The frame the playhead stood on, to follow it to another clip.
    at: i64,
    open: bool,
    focus: FocusHandle,
    /// Opened, and not drawn since.
    fresh: bool,
}

pub fn make(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(Tool::new).into()
}

/// The clip that is shown, with everything a part needs to draw.
struct Look<'a> {
    clips: &'a [Arc<Clip>],
    runs: Vec<Option<grade::Run>>,
    frame: f64,
    fps: f64,
}

impl Look<'_> {
    fn effect(&self, kind: &str) -> Option<&Effect> {
        grade::find(&self.clips[0], self.runs[0].as_ref(), kind)
    }

    fn read(&self, kind: &'static str) -> impl Fn(&str) -> rows::Shown {
        let maps = self.clips.iter().zip(&self.runs).map(|(c, r)| grade::find(c, r.as_ref(), kind).map(|e| &e.params)).collect();
        rows::reader(kind, maps, self.frame, self.fps, self.effect(kind).map(|e| (self.clips[0].id, e.id)))
    }
}

/// The sizes of a part: its room, the space between columns, and how high a row may be.
#[derive(Clone, Copy)]
struct Room {
    w: f32,
    h: f32,
    gap: f32,
    row: f32,
    least: f32,
}

impl Room {
    /// The columns that `rows` rows need, and how high each row is.
    fn fit(&self, rows: usize) -> (usize, f32) {
        let columns = (1..=rows).find(|c| rows.div_ceil(*c) as f32 * self.least <= self.h).unwrap_or(rows.max(1));
        (columns, (self.h / rows.div_ceil(columns) as f32).floor().clamp(self.least, self.row))
    }
}

const BARS: usize = 128;

/// Counts the levels of a picture in steps, the highest scaled to 1: of its brightness, its red, green and blue.
fn count(f: &vv_engine::frame::Frame) -> [Vec<f32>; 4] {
    let mut n = [[0_f32; BARS]; 4];
    let step = (f.pixels().len() / 12_000).max(1) | 1;
    for p in f.pixels().iter().step_by(step).filter(|p| p[3] > 0.5) {
        let c = vv_engine::frame::straight(*p);
        for (n, v) in n.iter_mut().zip([vv_engine::frame::luma(c), c[0], c[1], c[2]]) {
            n[(v.clamp(0., 1.) * (BARS - 1) as f32).round() as usize] += 1.;
        }
    }
    n.map(level)
}

fn level(n: [f32; BARS]) -> Vec<f32> {
    // One full bin, such as a black border, must not flatten all others.
    let mut sorted = n;
    sorted.sort_by(f32::total_cmp);
    let top = (sorted[BARS - 6] * 1.15).max(1.);
    n.iter().map(|v| (v / top).min(1.).sqrt()).collect()
}

/// The name of a column.
fn title(text: impl Into<SharedString>, high: f32, cx: &App) -> gpui::Div {
    let (t, s) = (Theme::get(cx), Sizes::get(cx));
    s.body.medium().on(h()).h(px(high)).flex_none().text_color(t.text).child(div().truncate().child(text.into()))
}

fn param(kind: &str, key: &str) -> Option<&'static ParamDef> {
    registry::effect(kind)?.param(key)
}

impl Tool {
    fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&app(cx), |c: &mut Self, _, cx| {
            // The names in the head and at the right are those of the clip that the wheels change.
            let open = app(cx).read(cx).frame.tool.as_deref() == Some(super::TOOL);
            if open && !std::mem::replace(&mut c.open, open) {
                c.fresh = true;
                // A clip chosen before the tool opens is the one to work on, so the picture goes to it.
                match away(app(cx).read(cx)) {
                    Some(clip) => {
                        c.at = near::middle(&clip);
                        near::go(&clip, cx);
                    }
                    None => {
                        c.at = i64::MIN;
                        c.follow(cx);
                    }
                }
            }
            c.open = open;
            name(cx);
            cx.notify()
        })
        .detach();
        // During playback only a change of the clip or of values with keyframes is worth drawing again.
        cx.observe(&transport(cx), |c: &mut Self, _, cx| {
            c.follow(cx);
            let now = c.glance(cx);
            if now != c.seen {
                name(cx);
                cx.notify();
            }
        })
        .detach();
        let matcher = matching::matcher(cx);
        cx.observe(&matcher, |_, _, cx| cx.notify()).detach();
        let watched = compare::compare(cx);
        cx.observe(&watched, |_, _, cx| cx.notify()).detach();
        // The tool is made when it is first opened, after the film told of it. This tells it once more.
        let film = app(cx);
        cx.defer(move |cx| film.update(cx, |_, cx| cx.notify()));
        let at = transport(cx).read(cx).frame;
        let near = near::view(cx);
        Self { near, picked: HashMap::new(), key: cx.new(key::KeyPicture::new), seen: (vec![], 0, 0), bars: (0, Default::default()), counting: false, at, open: false, focus: cx.focus_handle(), fresh: true }
    }

    /// Up and Down go to the next cut and the tool follows (6.0): once the playhead leaves the one selected clip, the clip
    /// under it is selected. Several clips that were selected on purpose stay.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let t = transport(cx);
        let t = t.read(cx);
        if t.playing || t.frame == self.at {
            return;
        }
        self.at = t.frame;
        let state = app(cx);
        let s = state.read(cx);
        if s.frame.tool.as_deref() != Some(super::TOOL) {
            return;
        }
        if let Some(id) = followed(s, self.at) {
            state.update(cx, |s, cx| s.set_clips(vec![id], cx));
        }
    }

    fn glance(&self, cx: &App) -> (Vec<Id>, i64, u64) {
        let s = app(cx);
        let clips = grade::targets(s.read(cx));
        let keyed = clips.iter().any(|c| c.effects.iter().any(|e| e.params.values().any(|p| !p.keys.is_empty() || p.expr.is_some())));
        let t = transport(cx);
        let t = t.read(cx);
        let curves = matches!(open_now(cx), Part::Wheels | Part::Curves) && !t.playing;
        (clips.iter().map(|c| c.id).collect(), if keyed { t.frame } else { 0 }, if curves { t.picture } else { 0 })
    }

    /// The levels of the picture. A new picture is counted on another thread, and the old levels stay until that is done.
    fn histogram(&mut self, cx: &mut Context<Self>) -> [Rc<Vec<f32>>; 4] {
        let at = transport(cx).read(cx).picture;
        if (self.bars.0 != at || self.bars.1[0].is_empty())
            && !self.counting
            && let Some((_, f)) = app(cx).read(cx).session.player().picture()
        {
            self.counting = true;
            cx.spawn(async move |this, cx| {
                let bars = cx.background_executor().spawn(async move { count(&f) }).await;
                this.update(cx, |c, cx| {
                    c.counting = false;
                    c.bars = (at, bars.map(Rc::new));
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        self.bars.1.clone()
    }

    fn curve(&self, kind: &'static str, key: &'static str, name: &'static str, look: &Look, base: Base, window: &mut Window, cx: &mut Context<Self>) -> graph::Graph {
        let me = cx.entity();
        let pick = me.clone();
        let id = ElementId::from(SharedString::from(format!("{kind}.{key}")));
        let focus = key_focus(&id, window, cx);
        let points = graph::points(&look.read(kind)(key).value, base);
        let put = move |me: &Entity<Self>, i: usize, cx: &mut App| {
            me.update(cx, |c, cx| {
                c.picked.insert(key, i);
                cx.notify();
            })
        };
        graph(
            id,
            points,
            base,
            self.picked.get(key).copied(),
            focus,
            move |p, i, phase, _, cx| {
                put(&me, i, cx);
                grade::change(kind, key, graph::value(&p), phase, cx);
            },
            move |i, _, cx| put(&pick, i, cx),
        )
        .name(name)
    }

    /// A curve with its name, and the place of the picked point in numbers.
    #[allow(clippy::too_many_arguments)]
    fn curve_cell(
        &self,
        (kind, key, name, base): (&'static str, &'static str, &'static str, Base),
        look: &Look,
        bars: Option<Rc<Vec<f32>>>,
        wide: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = *Theme::get(cx);
        let z = *Sizes::get(cx);
        let points = graph::points(&look.read(kind)(key).value, base);
        let graph = self.curve(kind, key, name, look, base, window, cx);
        let changed = points != graph::rest(base);
        let picked = self.picked.get(key).copied().filter(|i| *i < points.len());
        let fields = picked.filter(|_| wide > 270.).map(|i| {
            let field = |name: &'static str, axis: usize| {
                let points = points.clone();
                // 0 is the rest of a flat curve.
                let zero = if axis == 1 && base != Base::Tone { 0.5 } else { 0. };
                number(SharedString::from(format!("{key}.{name}")), (points[i][axis] - zero) * 100.)
                    .range(-100. * zero, 100. * (1. - zero))
                    .decimals(0)
                    .prefix(name)
                    .width(px(if axis == 0 { 58. } else { 68. }))
                    .on_change(move |v, phase, _, cx| {
                        let mut now = points.clone();
                        let mut to = now[i];
                        to[axis] = v / 100. + zero;
                        graph::shift(&mut now, i, to, base);
                        grade::change(kind, key, graph::value(&now), phase, cx);
                    })
            };
            h().flex_none().child(field("In", 0)).child(field("Out", 1))
        });
        let back = changed.then(|| {
            icon_button(SharedString::from(format!("{key}.back")), "restore")
                .tip("Set this curve back")
                .on_click(move |_, _, cx| grade::change(kind, key, graph::value(&graph::rest(Base::Tone)), Phase::Done, cx))
        });
        let graph = match bars {
            Some(b) => graph.histogram(b),
            None => graph,
        };
        v().w(px(wide))
            .h_full()
            .flex_none()
            .child(
                h().flex_none()
                    .h(z.h_btn)
                    .gap(px(4.))
                    .child(z.body.on(div()).flex_1().min_w_0().truncate().text_color(if changed { t.text } else { t.dim }).child(name))
                    .children(fields)
                    .children(back),
            )
            .child(div().flex_1().min_h_0().child(graph))
            .into_any_element()
    }

    fn wheels(&mut self, look: &Look, room: Room, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let read = look.read("color");
        let params: Vec<_> = FIRST.iter().filter_map(|k| param("color", k)).collect();
        let (columns, high) = room.fit(params.len());
        let column = if columns == 1 { (room.w * 0.16).clamp(190., 250.) } else { (room.w * 0.125).clamp(150., 200.) };
        let mut list = rows::of("color", &params, &read, high, cx);
        let each = list.len().div_ceil(columns);
        let left = h().flex_none().items_start().gap(px(room.gap)).children((0..columns).map(|_| {
            let rest = list.split_off(each.min(list.len()));
            v().w(px(column)).children(std::mem::replace(&mut list, rest))
        }));
        let used = columns as f32 * (column + room.gap) - room.gap;
        // The curve goes first when there is no room for all: it has a part of its own.
        let side = (room.h * 1.44).min(room.w * 0.185).clamp(150., 300.);
        let rest = room.w - used - room.gap * 2.;
        let curve = (rest - side - room.gap * 2.) / 4. >= 150.;
        let middle = if curve { rest - side - room.gap } else { rest };
        let cells = wheels(look, middle, room.h, cx);
        let bars = self.histogram(cx);
        h().size_full()
            .items_start()
            .child(left)
            .child(div().w(px(room.gap)).flex_none())
            .child(cells.flex_1().min_w_0())
            .when(curve, |d| {
                let graph = self.curve("curves", TONES[0].0, TONES[0].1, look, Base::Tone, window, cx).histogram(bars[0].clone());
                d.child(div().flex_none().w(px(side)).h(px(room.h)).ml(px(room.gap)).child(graph))
            })
            .into_any_element()
    }

    fn curves(&mut self, look: &Look, room: Room, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let bars = self.histogram(cx);
        let wide = ((room.w - 3. * room.gap) / 4.).floor();
        let cells: Vec<_> =
            TONES.iter().zip(bars).map(|(t, bars)| self.curve_cell(("curves", t.0, t.1, Base::Tone), look, Some(bars), wide, window, cx)).collect();
        h().size_full().gap(px(room.gap)).children(cells).into_any_element()
    }

    fn by_hue(&mut self, look: &Look, room: Room, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let read = look.read("color");
        let params: Vec<_> = ["hue", "saturation", "vibrance"].iter().filter_map(|k| param("color", k)).collect();
        let column = (room.w * 0.13).clamp(150., 210.);
        let left = v().flex_none().w(px(column)).children(rows::of("color", &params, &read, room.row, cx));
        let wide = ((room.w - column - 4. * room.gap) / 4.).floor();
        let cells: Vec<_> = BENDS.iter().map(|b| self.curve_cell(("hue_curves", b.0, b.1, b.2), look, None, wide, window, cx)).collect();
        h().size_full().items_start().gap(px(room.gap)).child(left).child(h().h_full().gap(px(room.gap)).children(cells)).into_any_element()
    }

    fn one_colour(&mut self, look: &Look, room: Room, cx: &mut Context<Self>) -> AnyElement {
        const RANGE: [&str; 5] = ["target", "hue_range", "sat_range", "luma_range", "softness"];
        const CHANGE: [&str; 6] = ["hue", "saturation", "exposure", "tint", "invert", "show_mask"];
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        self.key.update(cx, |k, cx| k.open(cx));
        let picking = compare::is_picking(cx);
        // A name and seven rows, which stay in one column.
        let high = (room.h / 8.).floor().clamp(20., room.row);
        let foot = f32::from(z.h_btn);
        let tall = (room.h - foot - 4.).min(room.w * 0.26 * 9. / 16.);
        let picture = v()
            .flex_none()
            .w(px(tall * 16. / 9.))
            .gap(px(4.))
            .child(div().w_full().h(px(tall)).child(self.key.clone()))
            .child(
                h().h(px(foot))
                    .gap(px(8.))
                    .child(z.label.on(div()).flex_1().min_w_0().truncate().text_color(t.dim).child("Click a colour, or drag over some"))
                    .child(
                        icon_button("pick", "color-picker")
                            .active(picking)
                            .tip("Pick in the large picture")
                            .off((!compare::is_ready()).then(|| "The picture is closed".into()))
                            .on_click(|_, _, cx| pick_in_picture(cx)),
                    ),
            );
        let column = |list: Vec<AnyElement>, wide: f32| v().flex_none().w(px(wide)).children(list);
        let rest = room.w - tall * 16. / 9. - 3. * room.gap;
        let wide = (rest / 3.).min(300.).floor();
        let some = |keys: &[&str], kind: &'static str| -> Vec<_> { keys.iter().filter_map(|k| param(kind, k)).collect() };
        let read = look.read("qualifier");
        let mut range = vec![title("The colour", high, cx).into_any_element()];
        range.extend(rows::of("qualifier", &some(&RANGE, "qualifier"), &read, high, cx));
        let mut change = vec![title("What changes", high, cx).into_any_element()];
        change.extend(rows::of("qualifier", &some(&CHANGE, "qualifier"), &read, high, cx));
        let screen = self.effect("chroma_key", look, high, cx);
        h().size_full()
            .items_start()
            .gap(px(room.gap))
            .child(picture)
            .child(column(range, wide))
            .child(column(change, wide))
            .child(column(screen, wide))
            .into_any_element()
    }

    /// One effect as a column: its name with a switch, and its rows.
    fn effect(&self, kind: &'static str, look: &Look, high: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(def) = registry::effect(kind) else { return vec![] };
        let there = look.effect(kind);
        let (on, some) = (there.is_some_and(|e| e.enabled), there.is_some());
        let name = effect_name(kind, def.name);
        let switch = toggle(SharedString::from(format!("{kind}.on")), on).label(name).on_change(move |on, _, cx| {
            if some {
                let step = format!("Switch {name} {}", if on { "on" } else { "off" });
                grade::slide(&step, Phase::Done, cx, move |c, run, _| {
                    grade::find(c, run, kind).map(|e| Command::EnableEffect { effect: e.id, enabled: on }).into_iter().collect()
                })
            } else {
                grade::slide(&format!("Add {name}"), Phase::Done, cx, move |c, run, frame| grade::set(c, run, kind, &[], frame))
            }
        });
        let back = icon_button(SharedString::from(format!("{kind}.back")), "restore")
            .tip(format!("Take {name} off this clip"))
            .on_click(move |_, _, cx| grade::slide(&format!("Take {name} off"), Phase::Done, cx, move |c, run, _| grade::reset(c, run, &[kind])));
        let head = title(name, high, cx).justify_between().gap(px(8.)).child(h().flex_none().gap(px(4.)).when(some, |d| d.child(back)).child(h().pr(px(6.)).child(switch)));
        let list: Vec<_> = def.params.iter().collect();
        let mut out = vec![head.into_any_element()];
        out.extend(rows::of(kind, &list, &look.read(kind), high, cx));
        if kind == "glow" && registry::effect("halation").is_none() {
            let red = button("halation", "Halation").ghost().tip("A red glow around lights, as on film").on_click(|_, _, cx| {
                let v = [
                    ("threshold", Value::Num(0.78)),
                    ("radius", Value::Num(26.)),
                    ("intensity", Value::Num(0.55)),
                    ("tint", Value::Text("#ff5a36".into())),
                ];
                grade::slide("Add halation", Phase::Done, cx, move |c, run, frame| grade::set(c, run, "glow", &v, frame));
            });
            out.push(rows::lane(high, h().w_full().justify_end().child(red)));
        }
        out
    }

    fn detail(&self, look: &Look, room: Room, cx: &mut Context<Self>) -> AnyElement {
        let kinds: Vec<_> = grade::DETAIL.into_iter().filter(|k| registry::effect(k).is_some()).collect();
        let (_, high) = room.fit(7);
        let wide = ((room.w - (kinds.len() - 1) as f32 * room.gap) / kinds.len() as f32).floor();
        h().size_full()
            .items_start()
            .gap(px(room.gap))
            .children(kinds.into_iter().map(|k| v().flex_none().w(px(wide)).children(self.effect(k, look, high, cx))))
            .into_any_element()
    }

    fn matching(&self, look: &Look, room: Room, cx: &mut Context<Self>) -> AnyElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let matcher = matching::matcher(cx);
        let (reference, busy) = (matcher.read(cx).reference.clone(), matcher.read(cx).busy);
        let foot = f32::from(z.h_name) + 4.;
        let tall = (room.h - foot).min(room.w * 0.3 * 9. / 16.);
        let wide = tall * 16. / 9.;
        let name: SharedString = reference.as_ref().map_or("".into(), |r| r.name.clone());
        let none = reference.is_none().then(|| h().size_full().justify_center().child(z.body.on(div()).text_color(t.dim).child("No frame to match yet")));
        let picture = v()
            .flex_none()
            .w(px(wide))
            .gap(px(4.))
            .child(
                div()
                    .w_full()
                    .h(px(tall))
                    .rounded(R_CLIP)
                    .bg(t.raise)
                    .children(none)
                    .children(reference.as_ref().and_then(|r| r.image.clone()).map(|i| canvas(|_, _, _| {}, move |b, _, window, _| paint_picture(&i, b, false, R_CLIP, window)).size_full())),
            )
            .child(z.label.on(div()).h(z.h_name).truncate().text_color(t.dim).child(name));
        let clips = look.clips.len();
        let again = if clips > 1 { format!("Match {clips} clips to it") } else { "Match this clip to it".into() };
        let why = if busy {
            Some("The colours are being compared".into())
        } else {
            reference.is_none().then(|| "Take a frame to match first".into())
        };
        let acts = v()
            .flex_none()
            .items_start()
            .gap(px(8.))
            .child(named_command_button("colour.match_before", cx))
            .child(named_command_button("colour.match_after", cx))
            .child(button("refer", "Take this frame to match").icon("camera").on_click(|_, _, cx| matching::refer_to_frame(cx)))
            .child(button("again", again).icon("target").busy(busy).off(why).on_click(|_, _, cx| matching::run(cx)));
        let matched = look.effect("match").map(|e| {
            let mix = e.params.get("mix").map_or(100., |p| p.value.num());
            let strength = number("match-mix", mix)
                .range(0., 100.)
                .decimals(1)
                .unit("%")
                .default(100.)
                .width(px(72.))
                .on_change(|v, phase, _, cx| grade::change("match", "mix", Value::Num(v), phase, cx));
            v().child(rows::lane(room.row, property_row("match-row", "Strength").value(strength))).child(
                h().mt(px(4.)).child(
                    button("unmatch", "Take the match off")
                        .on_click(|_, _, cx| grade::slide("Take the match off", Phase::Done, cx, |c, run, _| grade::reset(c, run, &["match"]))),
                ),
            )
        });
        let about = "The colours of the picked clips move to those of the frame. A click with the right button on a clip above matches to that one.";
        let words = v().flex_none().w(px(260.)).gap(px(10.)).children(matched).child(z.body.on(div()).text_color(t.dim).child(about));
        h().size_full().items_start().gap(px(room.gap)).child(picture).child(acts).child(words).into_any_element()
    }
}

/// The clip that the controls change while something else is selected, or nothing. The head and the right side name it.
pub fn unselected(s: &crate::state::AppState) -> Option<std::sync::Arc<vv_core::model::Clip>> {
    grade::targets(s).into_iter().next().filter(|c| !s.selection.has(c.id))
}

fn name(cx: &mut App) {
    let s = app(cx).read(cx);
    let clip = match grade::targets(s).len() {
        n @ 2.. => Some((format!("{n} clips").into(), "They change together".into())),
        _ => unselected(s).map(|c| (crate::names::clip_name(&s.project, &c).into(), "At the playhead".into())),
    };
    crate::registry::set_chosen(super::TOOL, clip, cx);
}

/// The one selected picture clip, when the playhead stands elsewhere.
fn away(s: &crate::state::AppState) -> Option<std::sync::Arc<vv_core::model::Clip>> {
    let mut picked = s.selected_clips().into_iter().filter(|(t, c)| t.kind == vv_core::model::TrackKind::Video && grade::can_grade(c));
    let (_, clip) = picked.next()?;
    (picked.next().is_none() && !clip.contains(s.playhead())).then(|| clip.clone())
}

/// The clip the tool goes to when the playhead came to `at`: the one there, once at most one clip is selected and it does
/// not hold the playhead.
fn followed(s: &crate::state::AppState, at: i64) -> Option<Id> {
    let selected: Vec<_> = s.selected_clips().into_iter().filter(|(t, _)| t.kind == vv_core::model::TrackKind::Video).collect();
    if selected.len() > 1 || selected.iter().any(|(_, c)| c.contains(at)) {
        return None;
    }
    // In a gap the clip stays, though a look may lie over it.
    grade::under(s).filter(|c| !matches!(c.content, vv_core::model::Content::Adjustment)).map(|c| c.id)
}

/// The name of an effect in this tool.
fn effect_name(kind: &str, name: &'static str) -> &'static str {
    if kind == "denoise" { "Less noise" } else { name }
}

/// The four wheels side by side.
fn wheels(look: &Look, room: f32, high: f32, cx: &App) -> gpui::Div {
    let z = Sizes::get(cx);
    let read = look.read("wheels");
    let cell = room / WHEELS.len() as f32;
    let line = if z.small { 22. } else { 24. };
    let size = (high - 2. * (line + 6.)).min(cell - 16.).max(60.).floor();
    h().items_start().justify_around().children(WHEELS.iter().filter_map(|(key, name)| {
        let shown = read(key);
        Some(wheel_cell(param("wheels", key)?, name, shown, cell, size, line, cx))
    }))
}

/// Lets the person take the colour from the large picture.
fn pick_in_picture(cx: &mut App) {
    let c = compare::compare(cx);
    if compare::is_picking(cx) {
        return c.update(cx, |c, cx| c.pick(None, cx));
    }
    let f = |from: [f32; 2], to: [f32; 2], phase: Phase, _: &mut Window, cx: &mut App| {
        let frame = cx.try_global::<KeyFrame>().and_then(|k| k.0.read(cx).frame());
        if let Some(p) = frame.and_then(|f| key::read(&f, from, to)) {
            key::aim(p, phase, cx);
        }
        if phase != Phase::Live {
            compare::compare(cx).update(cx, |c, cx| c.pick(None, cx));
        }
    };
    c.update(cx, |c, cx| c.pick(Some(Rc::new(f)), cx));
}

/// The picture of the part One colour, for the pipette in the large picture.
struct KeyFrame(Entity<key::KeyPicture>);

impl Global for KeyFrame {}

/// How far a wheel and its number reach. Dark tones need small steps, bright ones larger ones.
fn reach(key: &str) -> f64 {
    match key {
        "lift" | "offset" => 0.2,
        "gamma" => 0.5,
        _ => 0.4,
    }
}

fn wheel_cell(p: &'static ParamDef, name: &'static str, shown: rows::Shown, cell: f32, size: f32, line: f32, cx: &App) -> impl IntoElement + use<> {
    let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
    let c = shown.value.list();
    let c: [f64; 4] = if c.len() == 4 { [c[0], c[1], c[2], c[3]] } else { shown.value.color().map(f64::from) };
    let key = p.key;
    let changed = c.iter().any(|v| v.abs() > 1e-6);
    let put =
        move |c: [f64; 4], phase: Phase, cx: &mut App| grade::change("wheels", key, Value::Vec(c.iter().map(|v| (v * 1e4).round() / 1e4).collect()), phase, cx);
    let id = move |part: &str| SharedString::from(format!("{key}.{part}"));
    let rgb = [c[0], c[1], c[2]];
    let far = {
        let (x, y) = unpush(rgb);
        x.hypot(y)
    };
    let field = |part: &str, i: usize| {
        number(id(part), c[i]).range(-1., 1.).step(0.005).decimals(3).default(0.).on_change(move |v, phase, _, cx| {
            let mut to = c;
            to[i] = v;
            put(to, phase, cx)
        })
    };
    // The letters need room beside three numbers.
    let letters = cell >= 206.;
    let wide = size.max((cell - 12.).min(if letters { 206. } else { 170. }));
    let menu = (shown.spot.clone(), shown.keyed);
    let mark = shown.keyed.zip(shown.spot).map(|(here, spot)| {
        icon_button(id("keyframe"), if here { "keyframe-filled" } else { "keyframe" })
            .icon_size(12.)
            .tip(if here { "Remove this keyframe" } else { "Add a keyframe here" })
            .on_click(move |_, _, cx| asks::keyframes::toggle_here(Some(spot.clone()), cx))
    });
    v().id(id("cell"))
        .flex_none()
        .w(px(wide))
        .items_center()
        .gap(px(6.))
        .on_mouse_down(MouseButton::Right, move |e, window, cx| {
            cx.stop_propagation();
            let back = item("Set back", move |_, cx| put([0.; 4], Phase::Done, cx)).off((!changed).then(|| "Nothing was changed here".into()));
            let mut items = vec![back.into()];
            items.extend(rows::keyframes(menu.0.clone(), menu.1));
            open_menu(Place::At(e.position), items, window, cx);
        })
        .child(
            h().w(px(size.max(130.).min(wide)))
                .h(px(line))
                .child(z.body.on(div()).flex_1().min_w_0().truncate().text_color(if changed { t.text } else { t.dim }).child(name))
                .children(mark)
                .child(div().flex_none().mr(px(-6.)).child(field("master", 3).width(px(62.)))),
        )
        // The rim gives way when somebody types a push beyond it.
        .child(wheel(id("wheel"), rgb, move |rgb, phase, _, cx| put([rgb[0], rgb[1], rgb[2], c[3]], phase, cx)).reach(reach(key).max(far)).size(size))
        .child(h().w_full().h(px(line)).justify_between().when(letters, |d| d.pl(px(8.))).children([("R", "Red", 0), ("G", "Green", 1), ("B", "Blue", 2)].map(|(letter, colour, i)| {
            let f = field(letter, i).decimals(2);
            let slot = div().id(id(colour)).flex_none();
            if !letters {
                return slot.child(f.width(px((wide / 3.).floor().min(56.)))).tooltip(tip(colour, None));
            }
            // The number stands right behind its letter. The slots keep their places, so no letter moves with a value.
            let long = crate::ui::show_number(c[i], 2).chars().count() as f32;
            let fit = (12. + long * f32::from(z.body.size) * 0.6).ceil().max(26.);
            slot.w(px(66.)).child(h().gap(px(3.)).child(z.label.on(div()).flex_none().text_color(t.faint).child(letter)).child(h().flex_none().w(px(fit)).child(f)))
        })))
}

impl Render for Tool {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let now = self.glance(cx);
        // A point that was picked belongs to the curve of its clip.
        if now.0 != self.seen.0 {
            self.picked.clear();
        }
        self.seen = now;
        let state = app(cx);
        let s = state.read(cx);
        let clips = grade::targets(s);
        let rate = s.sequence().settings.rate;
        let head = s.playhead();
        // Opened with its key, the tool takes the keys that follow: Tab goes to its clips and values.
        if std::mem::take(&mut self.fresh) && window.last_input_was_keyboard() {
            let focus = self.focus.clone();
            window.defer(cx, move |window, cx| {
                if !focus.contains_focused(window, cx) {
                    focus.focus(window, cx);
                }
            });
        }
        let base = v()
            .size_full()
            .min_h_0()
            .track_focus(&self.focus)
            .text_color(t.text)
            .on_mouse_down(MouseButton::Left, |_, _, cx| app(cx).update(cx, |s, cx| s.set_area(super::TOOL, cx)));
        let part = open_now(cx);
        if part != Part::OneColour || clips.is_empty() {
            self.key.update(cx, |k, cx| k.rest(cx));
            if compare::is_picking(cx) {
                compare::compare(cx).update(cx, |c, cx| c.pick(None, cx));
            }
        } else if !cx.has_global::<KeyFrame>() {
            cx.set_global(KeyFrame(self.key.clone()));
        }
        let Some(first) = clips.first() else {
            return base.child(empty("color-filter", "No picture to colour here", "Select a clip with a picture, or move the playhead over one.", None, cx));
        };
        let look = Look {
            frame: (head - first.start) as f64,
            fps: rate.num as f64 / rate.den as f64,
            runs: clips.iter().map(|c| store::run_of(c)).collect(),
            clips: &clips,
        };
        // The frame has laid the tool out before it draws it.
        let place = layout::now(cx).timeline;
        let margin = f32::from(z.margin);
        let beside = near::high(z.small, z.h_name.into());
        let (above, between, below) = if z.small { (6., 6., 8.) } else { (8., 12., 12.) };
        let wide = (place.w - 2. * margin).max(200.);
        let tall = place.h - f32::from(tool_head_height(cx)) - 1. - above - beside - between - below;
        let (row, least) = (f32::from(z.h_row), if z.small { 22. } else { 23. });
        // In a small or a narrow window the part keeps a size it can be used at, and the room scrolls.
        let room = Room { w: wide.max(if part == Part::Wheels { 860. } else { 980. }), h: tall.max(150.), gap: if z.small { 20. } else { 28. }, row, least };
        let scrolls = room.w > wide || room.h > tall;
        self.near.update(cx, |n, cx| n.set_width(wide, cx));
        let body = match part {
            Part::Wheels => self.wheels(&look, room, window, cx),
            Part::Curves => self.curves(&look, room, window, cx),
            Part::ByHue => self.by_hue(&look, room, window, cx),
            Part::OneColour => self.one_colour(&look, room, cx),
            Part::Detail => self.detail(&look, room, cx),
            Part::Match => self.matching(&look, room, cx),
        };
        let body = div().w(px(room.w)).h(px(room.h)).child(body);
        let near = AnyView::from(self.near.clone()).cached(StyleRefinement::default().size_full());
        base.px(z.margin)
            .pt(px(above))
            .child(div().flex_none().w_full().h(px(beside)).child(near))
            .child(div().flex_none().w_full().h(px(tall.max(0.))).mt(px(between)).map(|d| {
                if scrolls { d.child(scroll_area("part").both_ways().child(body)) } else { d.child(body) }
            }))
    }
}

#[cfg(test)]
#[path = "../../../vv-desk-base/src/not_used.rs"]
mod not_used;

#[cfg(test)]
mod tests {
    use super::*;

    const DESIGN: &str = include_str!("../../../../docs/design.md");

    /// The strings of the source of the tool that a person can read: those with a space or a capital at the start.
    fn said(source: &str) -> Vec<String> {
        let source = source.split("#[cfg(test)]").next().unwrap_or_default();
        let lines = source.lines().filter(|l| !l.trim_start().starts_with("//") && !l.contains(".expect("));
        lines
            .flat_map(|l| l.split('"').skip(1).step_by(2).map(String::from).collect::<Vec<_>>())
            .filter(|s| s.contains(' ') || s.starts_with(|c: char| c.is_uppercase()))
            .collect()
    }

    #[test]
    fn the_tool_says_no_word_of_the_not_used_columns() {
        // The row "edits" is about what an AI does to a part, and this tool speaks of no AI.
        let not_used: Vec<_> = not_used::rows(DESIGN).into_iter().filter(|r| r.0 != "edits").collect();
        let sources = [
            include_str!("tool.rs"),
            include_str!("near.rs"),
            include_str!("rows.rs"),
            include_str!("graph.rs"),
            include_str!("compare.rs"),
            include_str!("matching.rs"),
            include_str!("key.rs"),
            include_str!("stills.rs"),
            include_str!("../scopes/mod.rs"),
        ];
        let mut all: Vec<String> = sources.iter().flat_map(|s| said(s)).collect();
        assert!(all.len() > 80, "{} words were found", all.len());
        all.extend(Part::ALL.iter().map(|p| p.name().to_string()));
        for kind in Part::ALL.iter().flat_map(|p| p.kinds()) {
            for p in registry::effect(kind).iter().flat_map(|d| &d.params) {
                all.push(rows::label(kind, p).to_string());
            }
        }
        let wrong: Vec<_> = all.iter().filter_map(|s| Some((s, not_used::word(s, &not_used)?))).collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
        // 6.3 by its words.
        for word in ["Dark", "Middle", "Bright", "All", "Warmth", "Before", "Now", "Brightest", "Darkest", "Mean", "Clipped"] {
            assert!(all.iter().any(|s| s == word), "{word} is said nowhere");
        }
    }

    #[test]
    fn rows_take_a_second_column_before_they_get_too_low() {
        let room = |h| Room { w: 1640., h, gap: 28., row: 28., least: 23. };
        assert_eq!(room(208.).fit(9), (1, 23.));
        assert_eq!(room(178.).fit(9), (2, 28.));
        assert_eq!(room(400.).fit(9), (1, 28.));
        assert_eq!(room(30.).fit(9), (9, 28.));
    }

    #[test]
    fn curves_and_wheels_match_the_registry() {
        let c = registry::effect("curves").unwrap();
        assert!(TONES.iter().all(|t| c.param(t.0).is_some()));
        let b = registry::effect("hue_curves").unwrap();
        assert!(BENDS.iter().all(|t| b.param(t.0).is_some()));
        let w = registry::effect("wheels").unwrap();
        assert_eq!(w.params.iter().filter(|p| matches!(p.kind, registry::ParamKind::Color { .. })).count(), 4);
    }

    #[test]
    fn a_black_border_does_not_flatten_the_histogram() {
        let f = vv_engine::frame::Frame::from_fn(256, 64, |x, y| {
            if y < 40 {
                [0., 0., 0., 1.]
            } else {
                let v = x as f32 / 255.;
                [v, v, v, 1.]
            }
        });
        let n = count(&f)[0].clone();
        assert_eq!(n.len(), BARS);
        assert!(n[0] == 1. && n[BARS / 2] > 0.5, "{n:?}");
    }
}
