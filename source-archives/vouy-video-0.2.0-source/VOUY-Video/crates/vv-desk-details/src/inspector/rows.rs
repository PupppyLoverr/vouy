//! One row for each setting, whatever its kind: the name, the control, and the formula under it. The rows of the right
//! side and of All settings are the same ones.

use std::hash::{Hash, Hasher};
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, ElementId, Entity, FocusHandle, Focusable, IntoElement, MouseButton, Pixels, Render, SharedString, Window,
    div, prelude::*, px,
};
use vv_core::registry::{self, ParamDef, ParamKind};
use vv_core::value::Value;
use vv_core::{Command, Ease, Id, Track, TrackKind};

use super::spot::{Owner, Seen, Spot, look, option_name, scale_of, toggle_key};
use super::{Body, fonts, inputs, kept, keep};
use crate::files;
use crate::state::{app, transport};
use crate::theme::{Sizes, Theme};
use crate::ui::*;

/// A control in a row has this much room around its text. It stands out of the column, so that the text ends at the edge
/// of the column; what has no such room is set in by it.
pub const OUT: f32 = 6.;
/// Untouched settings that are seldom needed are drawn this much weaker.
const WEAK: f32 = 0.62;

/// One row with the height it takes, so that a column can be filled and cut without laying it out first.
pub struct Line {
    pub high: f32,
    /// Has room above it: the first row of another group.
    pub gap: bool,
    pub el: AnyElement,
}

impl Line {
    pub fn new(high: f32, el: impl IntoElement) -> Self {
        Line { high, gap: false, el: el.into_any_element() }
    }

    pub fn after_a_gap(mut self) -> Self {
        self.gap = true;
        self
    }

    pub fn weak(mut self, weak: bool) -> Self {
        if weak {
            self.el = div().opacity(WEAK).child(self.el).into_any_element();
        }
        self
    }
}

/// The height of a row.
pub fn row_high(cx: &App) -> f32 {
    Sizes::get(cx).h_row.into()
}

/// A row with a name and a control that is no setting of the registry.
pub fn line(id: impl Into<ElementId>, name: impl Into<SharedString>, control: impl IntoElement, cx: &App) -> Line {
    Line::new(row_high(cx), property_row(id, name).value(control))
}

/// Text or a switch: what has no room around it.
pub fn plain(el: impl IntoElement) -> gpui::Div {
    div().pr(px(OUT)).child(el)
}

/// A switch. Where several selected things differ, the word stands before it, and a click sets all of them.
pub fn turn(switch: impl IntoElement, mixed: bool, cx: &App) -> gpui::Div {
    let (t, z) = (Theme::get(cx), Sizes::get(cx));
    plain(h().gap(px(8.)).when(mixed, |d| d.child(z.body.number().on(div()).text_color(t.dim).child("Mixed"))).child(switch))
}

/// A value that cannot be changed here.
pub fn fact(name: &'static str, value: impl Into<SharedString>, cx: &App) -> Line {
    let (t, z) = (Theme::get(cx), Sizes::get(cx));
    let value: SharedString = value.into();
    let size = fact_type(&value, z.body);
    line(name, name, plain(size.on(div()).text_color(t.text).truncate().child(value)), cx)
}

/// A name and a field that fills the rest of the row.
pub fn with_field(id: impl Into<ElementId>, name: impl Into<SharedString>, input: &Entity<TextInput>, cx: &App) -> Line {
    let (t, z) = (Theme::get(cx), Sizes::get(cx));
    let high = f32::from(z.h_field);
    let row = h()
        .id(id)
        .h(px(high))
        .gap(px(8.))
        .child(z.body.on(div()).w(px(72.)).flex_none().truncate().text_color(t.dim).child(name.into()))
        .child(div().flex_1().min_w_0().pr(px(OUT)).child(field(input).side()));
    Line::new(high + 4., div().h(px(high + 4.)).child(row))
}

/// Room for a field of several lines, cut at `high`. The cut leaves room for the outline of the focus on every side.
pub fn room(high: f32, right: f32, el: impl IntoElement) -> Line {
    const RING: f32 = 4.;
    let inner = div().absolute().top(px(-RING)).left(px(-RING)).right_0().bottom_0().pt(px(RING)).pl(px(RING)).pr(px(right)).overflow_hidden().child(el);
    Line::new(high, div().relative().w_full().h(px(high)).child(inner))
}

/// A sentence in weak text, over the whole width. `rows` is how many lines it takes.
pub fn note(text: impl Into<SharedString>, rows: usize, cx: &App) -> Line {
    let (t, z) = (Theme::get(cx), Sizes::get(cx));
    let high = f32::from(z.label.line) * rows as f32 + 6.;
    Line::new(high, z.label.on(div()).h(px(high)).pr(px(OUT)).text_color(t.dim).child(text.into()))
}

/// A button that stands in a row or in a column of rows.
pub fn in_row(b: Button) -> Button {
    b.small()
}

/// A line of a column that does something when it is clicked.
pub fn action(id: impl Into<ElementId>, name: impl Into<SharedString>, why: Why, run: impl Fn(&mut Window, &mut App) + 'static, cx: &App) -> Line {
    Line::new(row_high(cx), div().mx(px(-8.)).pr(px(OUT)).child(list_row(id, name).off(why).on_click(move |_, window, cx| run(window, cx))))
}

/// A value that opens a place to choose from, drawn like a [`select`].
pub fn chooser(id: impl Into<ElementId>, value: impl Into<SharedString>, weak: bool, open: impl Fn(Bounds<Pixels>, &mut Window, &mut App) + 'static, cx: &App) -> impl IntoElement {
    let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
    let place = Rc::new(std::cell::Cell::new(Bounds::default()));
    let at = place.clone();
    z.body
        .on(h())
        .id(id)
        .relative()
        .h(px(if z.small { 22. } else { 24. }))
        .min_w_0()
        .px(px(OUT))
        .gap(px(6.))
        .rounded(crate::theme::R_BTN)
        .text_color(if weak { t.dim } else { t.text })
        .role(gpui::Role::ComboBox)
        .hover(|s| s.bg(t.raise))
        .active(|s| s.bg(t.hover))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
            open(at.get(), window, cx);
        })
        .child(div().flex_1().min_w_0().truncate().child(value.into()))
        .child(icon("chevron-down", 14., t.dim))
        .child(measure(place))
}

/// Changes a setting of everything selected. `value` gets what each has now.
pub fn change(label: &str, spots: &[Spot], value: impl Fn(&Value) -> Value, phase: Phase, cx: &mut App) {
    app(cx).update(cx, |s, cx| {
        let (at, p) = (s.playhead(), s.project.clone());
        let list = match phase {
            Phase::Cancel => vec![],
            _ => spots.iter().map(|spot| spot.set(&p, at, value(&now(spot, &p, at)))).collect(),
        };
        s.slide(label, list, phase, cx).ok();
    });
}

/// The stored value at the playhead.
fn now(spot: &Spot, p: &vv_core::Project, at: i64) -> Value {
    use super::spot::Keyed;
    let def = def_of(spot, p);
    match spot.find(p) {
        Some(q) => q.keyed_value(spot.local(p, at) as f64, p.active().settings.rate.fps()),
        None => def.map_or(Value::Num(0.), |d| d.default_value()),
    }
}

fn def_of(spot: &Spot, p: &vv_core::Project) -> Option<&'static ParamDef> {
    let s = p.active();
    match spot.owner {
        Owner::Clip(_) | Owner::Layer { .. } => vv_core::ops::param_def(spot.holder(p)?.0, &spot.path).ok(),
        Owner::Track(id) => match spot.path.strip_prefix("fx.") {
            Some(rest) => {
                let (fx, key) = rest.split_once('.')?;
                let fx: Id = fx.parse().ok()?;
                registry::audio_effect(&s.track(id)?.channel.effects.iter().find(|e| e.id == fx)?.kind)?.param(key)
            }
            None => registry::STRIP.param(&spot.path),
        },
        Owner::Style(_) => registry::generator("caption")?.param(&spot.path),
        Owner::Transition(id) => registry::transition(&s.tracks.iter().flat_map(|t| &t.transitions).find(|t| t.id == id)?.kind)?.param(&spot.path),
    }
}

pub fn run_all(label: &str, commands: Vec<Command>, cx: &mut App) {
    app(cx).update(cx, |s, cx| _ = s.edit_all(label, commands, cx));
}

/// How a setting is called in a row. The settings of an effect keep the names of the registry; of the clip itself they
/// have the words of the design.
pub fn name_of(def: &ParamDef, path: &str) -> &'static str {
    if ["fx.", "audiofx.", "mask.", "node."].iter().any(|g| path.starts_with(g)) {
        return def.name;
    }
    match def.key {
        "scale" => "Size",
        // A shape has a size in pixels beside the size of its clip.
        "size" if matches!(def.kind, ParamKind::Point { .. }) => "Width, height",
        "anchor" => "Turning point",
        "fit" => "Fills the frame",
        "corner_radius" => "Round corners",
        "flip_x" => "Mirrored",
        "flip_y" => "Upside down",
        "auto_orient" => "Turns with the path",
        "spatial_curve" => "Curved path",
        "rotation_y" => "Swing",
        "volume" => "Level",
        "tracking" => "Space between letters",
        "line_height" => "Lines",
        "wrap" => "Width",
        "align" => "Lies",
        "hold" => "Holds",
        "case" => "Capitals",
        "stroke" => "Edge",
        "stroke_color" => "Edge colour",
        "stroke_only" => "Edge only",
        "shadow_color" => "Shadow",
        "shadow_offset" => "Shadow falls",
        "box_color" => "Band behind",
        "box_padding" => "Room in the band",
        "box_radius" => "Round corners",
        "gradient_angle" => "Direction",
        "anim_in" => "Arrives",
        "anim_out" => "Leaves",
        "anim_in_time" => "Arrives in",
        "anim_out_time" => "Leaves in",
        "anim_by" => "Moves by",
        "highlight" => "Words light up as spoken",
        "highlight_color" => "Colour of the word",
        _ => def.name,
    }
}

/// "Change the size", for the history.
fn step_name(name: &str) -> String {
    let mut c = name.chars();
    let small = c.next().map(|f| f.to_lowercase().collect::<String>() + c.as_str()).unwrap_or_default();
    format!("Change {small}")
}

/// The control of a setting and the room it needs. A tall one stands under its name.
struct Control {
    el: AnyElement,
    high: Option<f32>,
}

fn one(el: impl IntoElement) -> Control {
    Control { el: el.into_any_element(), high: None }
}

/// What tells the field of a setting from all others, short also when the whole film is selected.
fn key_of(spots: &[Spot]) -> String {
    let mut all = std::hash::DefaultHasher::new();
    spots.iter().for_each(|s| s.owner.hash(&mut all));
    format!("{} {:x}", spots.last().map_or("", |s| s.path.as_ref()), all.finish())
}

fn tall(high: f32, el: impl IntoElement) -> Control {
    Control { el: div().w_full().h(px(high)).pr(px(OUT)).child(el).into_any_element(), high: Some(high) }
}

impl Body {
    /// The row of one setting of the registry.
    pub fn setting(&mut self, def: &'static ParamDef, spots: Vec<Spot>, window: &mut Window, cx: &mut Context<Self>) -> Line {
        let path = spots.last().map(|s| s.path.clone()).unwrap_or_default();
        self.setting_as(name_of(def, &path), def, spots, window, cx)
    }

    /// The same with another name before it.
    pub fn setting_as(&mut self, name: &'static str, def: &'static ParamDef, spots: Vec<Spot>, window: &mut Window, cx: &mut Context<Self>) -> Line {
        let state = app(cx);
        let s = state.read(cx);
        let (project, at) = (s.project.clone(), s.playhead());
        let seen = look(&spots, def, &project, at);
        self.moving |= seen.moves();
        let spots: Rc<[Spot]> = spots.into();
        let path = spots.last().map(|s| s.path.clone()).unwrap_or_default();
        let key = key_of(&spots);
        let control = self.control(name, def, &spots, &seen, &key, window, cx);
        let set_back = {
            let spots = spots.clone();
            move |_: &mut Window, cx: &mut App| put_back(name, def, &spots, cx)
        };
        let mut row = property_row(path, name).value(control.el).on_reset(set_back);
        if seen.keyed {
            let spots = spots.clone();
            row = row.keyframe(seen.around.here).on_keyframe(move |_, cx| key_here(def, &spots, cx));
        }
        let high = match control.high {
            Some(high) => {
                row = row.above();
                high + f32::from(Sizes::get(cx).label.line) + 12.
            }
            None => row_high(cx),
        };
        let menu = {
            let (me, spots, seen, key) = (cx.entity(), spots.clone(), seen.clone(), key.clone());
            move |e: &gpui::MouseDownEvent, window: &mut Window, cx: &mut App| {
                // In a field that is open the menu of the text comes.
                if e.button == MouseButton::Right && !window.context_stack().iter().any(|c| c.contains("TextInput")) {
                    cx.stop_propagation();
                    let items = menu(&me, name, def, &spots, &seen, &key, cx);
                    open_menu(Place::At(e.position), items, window, cx);
                }
            }
        };
        let row = div().id(SharedString::from(format!("row {key}"))).w_full().capture_any_mouse_down(menu).child(row);
        if seen.expr.is_none() && !self.exprs.contains(&key) {
            return Line::new(high, row);
        }
        let (more, formula) = self.formula(def, &spots, &seen, &key, window, cx);
        Line::new(high + more, v().w_full().child(row).child(formula))
    }

    fn control(&mut self, name: &'static str, def: &'static ParamDef, spots: &Rc<[Spot]>, seen: &Seen, key: &str, window: &mut Window, cx: &mut Context<Self>) -> Control {
        let label: SharedString = step_name(name).into();
        let (spots, fps) = (spots.clone(), app(cx).read(cx).sequence().settings.rate.fps());
        match &def.kind {
            ParamKind::Number { default, .. } => {
                let sc = scale_of(def, fps);
                let f = sc.factor;
                one(number("value", seen.value.num() * f)
                    .range(sc.min, sc.max)
                    .step(sc.step)
                    .decimals(sc.decimals)
                    .unit(sc.unit)
                    .default(default * f)
                    .mixed(seen.is_mixed())
                    .on_change(move |v, phase, _, cx| change(&label, &spots, |_| Value::Num(v / f), phase, cx)))
            }
            ParamKind::Point { default, .. } => {
                let sc = scale_of(def, fps);
                let (f, now) = (sc.factor, seen.value.point());
                let both = def.key == "scale" && kept(cx).linked;
                let part = |i: usize| {
                    let (spots, label) = (spots.clone(), label.clone());
                    number(["x", "y"][i], now[i] * f)
                        .range(sc.min, sc.max)
                        .step(if def.key == "scale" { 0.5 } else { sc.step })
                        .decimals(sc.decimals)
                        .default(default[i] * f)
                        .mixed(seen.mixed.get(i).copied().unwrap_or(false))
                        .on_change(move |v, phase, _, cx| change(&label, &spots, |old| moved(old.point(), i, v / f, both).into(), phase, cx))
                };
                if both {
                    return one(part(0).unit(sc.unit));
                }
                one(pair(part(0), part(1).unit(sc.unit), cx))
            }
            ParamKind::Bool { .. } => {
                let one_for_all = toggle("value", seen.value.bool()).on_change(move |on, _, cx| change(&label, &spots, |_| Value::Bool(on), Phase::Done, cx));
                one(turn(one_for_all, seen.is_mixed(), cx))
            },
            ParamKind::Color { .. } if matches!(def.key, "lift" | "gamma" | "gain" | "offset") => tall(88., wheel_of(&spots, seen, label)),
            ParamKind::Color { .. } => {
                one(colour(seen.value.color(), false, cx, move |c, phase, _, cx| change(&label, &spots, |_| Value::from(c.map(f64::from)), phase, cx)))
            }
            ParamKind::Choice { options, .. } => {
                let options = *options;
                let on = options.iter().position(|o| seen.value.text() == *o);
                let pick = move |i: usize, _: &mut Window, cx: &mut App| change(&label, &spots, |_| Value::from(options[i]), Phase::Done, cx);
                one(select("value", options.iter().map(|o| Choose::from(option_name(o))).collect(), on, pick).mixed(seen.is_mixed()))
            }
            ParamKind::Text { .. } if def.key == "font" => {
                let now = seen.value.text();
                let shown = if seen.is_mixed() { "Mixed".to_string() } else { now.clone() };
                one(chooser("value", shown, seen.is_mixed(), move |place, window, cx| fonts::open(Place::Below(place), now.clone(), spots.clone(), window, cx), cx))
            }
            ParamKind::Text { .. } if def.key == "data" => tall(56., self.measured(&spots, seen, cx)),
            ParamKind::Text { .. } if def.key == "look" => {
                let list = vv_engine::library::search(Some(vv_engine::library::Kind::Lut), "");
                let now = seen.value.text();
                let on = list.iter().position(|a| a.id == now || a.id.rsplit('/').next() == Some(now.as_str())).map_or(0, |i| i + 1);
                let ids: Vec<String> = std::iter::once(String::new()).chain(list.iter().map(|a| a.id.clone())).collect();
                let names = std::iter::once(Choose::from("None")).chain(list.iter().map(|a| Choose { label: a.name.clone().into(), group: Some(a.category.clone().into()), ..Default::default() }));
                one(select("value", names.collect(), Some(on), move |i, _, cx| change(&label, &spots, |_| Value::from(ids[i].as_str()), Phase::Done, cx)).mixed(seen.is_mixed()))
            }
            ParamKind::Text { .. } => {
                let long = def.key == "text";
                let kind = inputs::Kind { placeholder: if long { "Type the text" } else { "" }, rows: if long { 3 } else { 1 }, mono: def.key == "path", live: true };
                let shown = if seen.is_mixed() { String::new() } else { seen.value.text() };
                let clips: Vec<Id> = spots.iter().filter_map(Spot::clip_id).collect();
                let input = self.inputs.get(
                    format!("text {key}"),
                    &shown,
                    kind,
                    move |text, phase, _, cx| change(&label, &spots, |_| Value::from(text), phase, cx),
                    window,
                    cx,
                );
                if long {
                    super::take_cursor(&clips, &input, window, cx);
                }
                let z = Sizes::get(cx);
                if long { tall(z.h_area.into(), field(&input).side()) } else { one(div().w(px(132.)).pr(px(OUT)).child(field(&input).side())) }
            }
            ParamKind::Curve => {
                let centred = def.key.starts_with("hue_") || def.key == "luma_sat";
                let list = seen.value.list();
                let mut points: Vec<[f64; 2]> = list.chunks_exact(2).map(|c| [c[0], c[1]]).collect();
                if centred && points == [[0., 0.], [1., 1.]] {
                    points = vec![[0., 0.5], [1., 0.5]];
                }
                // The three channels of a picture, not the colours of the window.
                let color = match def.key {
                    "red" => 0xe5484d,
                    "green" => 0x46a758,
                    "blue" => 0x3e8ef7,
                    _ => 0,
                };
                let mut c = curve_editor("value", points, move |points, phase, _, cx| change(&label, &spots, |_| Value::Vec(points.iter().flatten().copied().collect()), phase, cx));
                if color != 0 {
                    c = c.color(crate::theme::hex(color));
                }
                tall(132., c)
            }
            ParamKind::File { extensions } => {
                let (extensions, now) = (*extensions, seen.value.text());
                let name = std::path::Path::new(&now).file_name().map(|n| n.to_string_lossy().to_string());
                let (clear, cleared, has) = (spots.clone(), label.clone(), name.is_some());
                let choose = chooser(
                    "value",
                    name.unwrap_or_else(|| "Choose a file".into()),
                    !has,
                    move |_, window, cx| {
                        let (spots, label) = (spots.clone(), label.clone());
                        files::pick(crate::file_dialog::Want::file("Choose a file", extensions.to_vec()), window, cx, move |paths, _, cx| {
                            if let Some(p) = paths.first() {
                                change(&label, &spots, |_| Value::from(p.to_string_lossy().as_ref()), Phase::Done, cx);
                            }
                        });
                    },
                    cx,
                );
                let gone = in_row(icon_button("clear", "x")).tip("Take the file away").on_click(move |_, _, cx| change(&cleared, &clear, |_| Value::from(""), Phase::Done, cx));
                one(h().min_w_0().child(choose).when(has, |d| d.child(gone)))
            }
            ParamKind::Track => {
                let s = app(cx).read(cx).sequence().clone();
                let own: Vec<Id> = spots
                    .iter()
                    .filter_map(|p| match p.owner {
                        Owner::Track(id) => Some(id),
                        _ => super::near::find_clip(&s, p.clip_id()?).map(|(t, _)| t.id),
                    })
                    .collect();
                let tracks: Vec<&Track> = s.tracks_of(TrackKind::Audio).map(|t| &**t).filter(|t| !own.contains(&t.id)).collect();
                let ids: Vec<Id> = std::iter::once(0).chain(tracks.iter().map(|t| t.id)).collect();
                let on = ids.iter().position(|id| *id as f64 == seen.value.num());
                let names = std::iter::once(Choose::from("No track")).chain(tracks.iter().map(|t| Choose::from(t.name.clone()))).collect();
                one(select("value", names, on, move |i, _, cx| change(&label, &spots, |_| Value::Num(ids[i] as f64), Phase::Done, cx)).mixed(seen.is_mixed()))
            }
        }
    }

    /// What a tool measured for an effect, with the button that measures it.
    fn measured(&self, spots: &Rc<[Spot]>, seen: &Seen, cx: &mut Context<Self>) -> AnyElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let done = !seen.value.text().is_empty();
        let state = app(cx);
        let s = state.read(cx);
        let clip = spots.last().and_then(Spot::clip_id);
        let kind = spots.last().and_then(|p| {
            let fx: Id = p.path.split('.').nth(1)?.parse().ok()?;
            Some(super::near::find_clip(s.sequence(), clip?)?.1.effects.iter().find(|e| e.id == fx)?.kind.clone())
        });
        let say = |text: &'static str| z.label.on(div()).text_color(t.dim).child(text);
        if kind.as_deref() != Some("stabilize") {
            return say(if done { "Set from another picture" } else { "Match another picture in Colour to fill this in." }).into_any_element();
        }
        let job = s.running_jobs().find(|j| j.kind == "stabilise").map(|j| j.progress as f32);
        let session = s.session.clone();
        v().gap(px(6.))
            .child(say(match (job.is_some(), done) {
                (true, _) => "The movement of the camera is being measured.",
                (false, true) => "The movement is measured.",
                (false, false) => "The clip has not been measured yet.",
            }))
            .child(match job {
                Some(at) => progress(Some(at), t.text, cx).into_any_element(),
                None => h()
                    .child(in_row(button("measure", if done { "Measure again" } else { "Measure the clip" })).on_click(move |_, _, cx| {
                        if let Some(c) = clip {
                            session.stabilise(c);
                            app(cx).update(cx, |_, cx| cx.notify());
                        }
                    }))
                    .into_any_element(),
            })
            .into_any_element()
    }

    /// The formula of a setting with what it gives now, and the height it adds to the row.
    fn formula(&mut self, def: &'static ParamDef, spots: &Rc<[Spot]>, seen: &Seen, key: &str, window: &mut Window, cx: &mut Context<Self>) -> (f32, AnyElement) {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let me = cx.entity();
        let kind = inputs::Kind { placeholder: "wiggle(2, 10)", rows: 1, mono: true, live: false };
        let input = {
            let spots = spots.clone();
            self.inputs.get(
                format!("expr {key}"),
                seen.expr.as_deref().unwrap_or(""),
                kind,
                move |text, phase, _, cx| {
                    if phase == Phase::Done && (text.trim().is_empty() || vv_core::expr::check(text).is_ok()) {
                        express(&spots, Some(text.trim().to_string()), cx);
                    }
                },
                window,
                cx,
            )
        };
        if self.write.take_if(|k| k == key).is_some() {
            let input = input.clone();
            window.on_next_frame(move |window, cx| input.update(cx, |i, cx| i.focus_all(window, cx)));
        }
        let text = input.read(cx).text().trim().to_string();
        let error = if text.is_empty() { None } else { vv_core::expr::check(&text).err() };
        let result = error.is_none().then_some(seen.expr.as_ref()).flatten().and_then(|e| {
            let s = app(cx);
            let s = s.read(cx);
            let (spot, fps) = (spots.last()?, s.sequence().settings.rate.fps());
            let v = vv_core::expr::apply(e, &seen.value, spot.local(&s.project, s.playhead()) as f64, fps).ok()?;
            let sc = scale_of(def, fps);
            Some(v.list().iter().map(|n| show_number(n * sc.factor, sc.decimals.max(1))).collect::<Vec<_>>().join(", "))
        });
        let (all, id) = (spots.clone(), key.to_string());
        let wrong = error.map(|e| {
            let mut c = e.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        });
        let high = f32::from(z.h_field) + 6. + if wrong.is_some() { 36. } else { 0. };
        let gone = in_row(icon_button("drop", "x")).tip("Take the formula away").on_click(move |_, _, cx| {
            me.update(cx, |b, cx| {
                b.exprs.remove(&id);
                cx.notify();
            });
            express(&all, None, cx);
        });
        let mut f = field(&input).side().trailing(h().gap(px(4.)).children(result.map(|r| z.label.number().on(div()).text_color(t.dim).child(format!("= {r}")))).child(gone));
        if let Some(w) = wrong {
            f = f.wrong(w);
        }
        (high, div().w_full().h(px(high)).pr(px(OUT)).child(f).into_any_element())
    }
}

/// Several numbers in one value: "0, −24". Each is as wide as its own number.
pub fn together(numbers: impl IntoIterator<Item = AnyElement>, cx: &App) -> gpui::Div {
    let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
    h().children(numbers.into_iter().enumerate().map(move |(i, n)| {
        let comma = z.body.number().on(div()).flex_none().ml(px(-OUT)).text_color(t.text).child(",");
        h().flex_none().when(i > 0, |d| d.child(comma)).child(div().flex_none().child(n))
    }))
}

pub fn pair(a: NumberField, b: NumberField, cx: &App) -> gpui::Div {
    together([a.into_any_element(), b.into_any_element()], cx)
}

/// A colour with its value, which ends at the edge of the column.
pub fn colour(color: Rgb, solid: bool, cx: &App, on_change: impl Fn(Rgb, Phase, &mut Window, &mut App) + 'static) -> impl IntoElement {
    let letters = if color[3] > 0. { to_hex(color).len() as f32 } else { 4. };
    // The square, the space after it and the room at both sides; a letter of the mono font is 0.6 of its size wide.
    let wide = 16. + 8. + 2. * OUT + letters * f32::from(Sizes::get(cx).body.size) * 0.6;
    let field = color_field("value", color, on_change);
    div().w(px(wide.ceil())).child(if solid { field.solid() } else { field })
}

/// A point after one of its two values was changed. With `both` the other goes along, and a clip that is wider than high
/// keeps its shape.
fn moved(old: [f64; 2], i: usize, to: f64, both: bool) -> [f64; 2] {
    let mut p = old;
    if !both {
        p[i] = to;
    } else if p[0].abs() > 1e-6 {
        p = [to, p[1] * to / p[0]];
    } else {
        p = [to, to];
    }
    p
}

/// One of the four wheels of a grade, with its brightness beside it.
fn wheel_of(spots: &Rc<[Spot]>, seen: &Seen, label: SharedString) -> impl IntoElement {
    let whole = |old: &Value| {
        let mut v = if let Value::Vec(v) = old { v.clone() } else { vec![0.; 4] };
        v.resize(4, 0.);
        v
    };
    let list = whole(&seen.value);
    let (a, b, name) = (spots.clone(), spots.clone(), label.clone());
    let round = wheel("wheel", [list[0], list[1], list[2]], move |c, phase, _, cx| change(&label, &a, |old| Value::Vec(vec![c[0], c[1], c[2], whole(old)[3]]), phase, cx));
    let master = number("master", list[3] * 100.).range(-100., 100.).step(0.25).unit("%").default(0.).on_change(move |v, phase, _, cx| {
        change(
            &name,
            &b,
            |old| {
                let mut w = whole(old);
                w[3] = v / 100.;
                Value::Vec(w)
            },
            phase,
            cx,
        )
    });
    h().w_full().h_full().justify_between().child(round.reach(0.5).size(84.)).child(div().flex_none().child(master))
}

fn express(spots: &[Spot], text: Option<String>, cx: &mut App) {
    let project = app(cx).read(cx).project.clone();
    let list: Vec<Command> = spots
        .iter()
        .filter(|s| s.find(&project).and_then(|q| q.expr.clone()) != text.clone().filter(|t| !t.is_empty()))
        .filter_map(|s| Some(Command::SetExpression { clip: s.clip_id()?, path: s.path.to_string(), expression: text.clone() }))
        .collect();
    run_all("Change the formula", list, cx);
}

/// Puts a setting back to its default everywhere.
pub fn put_back(name: &str, def: &ParamDef, spots: &[Spot], cx: &mut App) {
    let s = app(cx);
    let list = {
        let s = s.read(cx);
        spots.iter().flat_map(|spot| spot.reset(&s.project, s.playhead(), def)).collect()
    };
    run_all(&step_name(name).replacen("Change", "Set back", 1), list, cx);
}

pub fn key_here(def: &ParamDef, spots: &[Spot], cx: &mut App) {
    let s = app(cx);
    let (list, on) = {
        let s = s.read(cx);
        (toggle_key(spots, def, &s.project, s.playhead()), look(spots, def, &s.project, s.playhead()).around.here)
    };
    if list.is_empty() {
        return toast(Tone::Info, "Move the playhead over the clip to add a keyframe.", cx);
    }
    run_all(if on { "Remove a keyframe" } else { "Add a keyframe" }, list, cx);
}

/// Goes to the keyframe before or after the playhead.
fn go_to(spots: &Rc<[Spot]>, to: Option<i64>, cx: &mut App) {
    let s = app(cx);
    let start = {
        let s = s.read(cx);
        spots.last().map_or(0, |x| s.playhead() - x.local(&s.project, s.playhead()))
    };
    if let Some(f) = to {
        transport(cx).update(cx, |p, cx| p.seek(start + f, cx));
    }
}

/// What a right click on a row offers.
fn menu(me: &Entity<Body>, name: &'static str, def: &'static ParamDef, spots: &Rc<[Spot]>, seen: &Seen, key: &str, cx: &App) -> Vec<Item> {
    let clips = spots.iter().any(Spot::has_keys);
    let s = spots.clone();
    let untouched: Why = (!seen.changed).then(|| "Nothing was changed here".into());
    let mut out: Vec<Item> = vec![item("Set back", move |_, cx| put_back(name, def, &s, cx)).icon("restore").off(untouched).into()];
    if def.key == "scale" {
        let on = kept(cx).linked;
        out.push(item("Width and height go together", move |_, cx| keep(cx, |k| k.linked = !on)).checked(on).into());
    }
    out.push(Item::Line);
    if clips && def.can_animate() {
        let s = spots.clone();
        let away: Why = (!seen.under).then(|| "Move the playhead over the clip first".into());
        out.push(item(if seen.around.here { "Remove this keyframe" } else { "Add a keyframe" }, move |_, cx| key_here(def, &s, cx)).icon("keyframe").off(away).into());
        if seen.keyed {
            for (label, look, to) in [("Previous keyframe", "chevron-left", seen.around.before), ("Next keyframe", "chevron-right", seen.around.after)] {
                let s = spots.clone();
                let none: Why = to.is_none().then(|| "There is no keyframe on that side".into());
                out.push(item(label, move |_, cx| go_to(&s, to, cx)).icon(look).off(none).into());
            }
            let eases = Ease::PRESETS
                .iter()
                .map(|(name, e)| {
                    let (s, e) = (spots.clone(), *e);
                    item(*name, move |_, cx| set_ease(&s, e, cx)).checked(seen.ease == Some(e)).into()
                })
                .chain([Item::Line, {
                    let (s, now) = (spots.clone(), seen.ease.unwrap_or_default());
                    item("Draw a curve", move |window, cx| open_ease(s.clone(), now, window, cx)).icon("vector-bezier").checked(matches!(seen.ease, Some(Ease::Bezier(_)))).into()
                }])
                .collect();
            out.push(submenu("On the way to the next keyframe", Some("ease-in-out"), eases));
            let s = spots.clone();
            out.push(
                item("Remove all keyframes", move |_, cx| {
                    let list = s.iter().filter_map(|s| Some(Command::ClearKeys { clip: s.clip_id()?, path: s.path.to_string() })).collect();
                    run_all("Remove all keyframes", list, cx);
                })
                .icon("keyframes")
                .into(),
            );
        }
    }
    if clips && matches!(def.kind, ParamKind::Number { .. } | ParamKind::Point { .. }) {
        let (me, key, spots, has) = (me.clone(), key.to_string(), spots.clone(), seen.expr.is_some());
        out.push(
            item(if has { "Take the formula away" } else { "Write a formula" }, move |_, cx| {
                if has {
                    express(&spots, None, cx);
                }
                me.update(cx, |b, cx| {
                    if has {
                        _ = b.exprs.remove(&key)
                    } else {
                        (_, b.write) = (b.exprs.insert(key.clone()), Some(key.clone()))
                    }
                    cx.notify();
                });
            })
            .icon("braces")
            .into(),
        );
    }
    if !matches!(out.last(), Some(Item::Line)) {
        out.push(Item::Line);
    }
    let text = serde_json::to_string(&seen.value).unwrap_or_default();
    out.push(item("Copy the value", move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))).icon("copy").into());
    let held = cx.read_from_clipboard().and_then(|c| c.text()).and_then(|t| read_value(&t, def));
    let s = spots.clone();
    let nothing: Why = held.is_none().then(|| "No value that suits this setting was copied".into());
    out.push(
        item("Paste the value", move |_, cx| {
            if let Some(v) = held.clone() {
                change(&step_name(name), &s, |_| v.clone(), Phase::Done, cx);
            }
        })
        .icon("clipboard")
        .off(nothing)
        .into(),
    );
    out
}

/// A copied value, when it suits the setting.
pub fn read_value(text: &str, def: &ParamDef) -> Option<Value> {
    let v = serde_json::from_str::<Value>(text.trim())
        .ok()
        .or_else(|| matches!(def.kind, ParamKind::Text { .. } | ParamKind::Color { .. }).then(|| Value::from(text.trim())))?;
    def.check(v).ok()
}

fn set_ease(spots: &[Spot], ease: Ease, cx: &mut App) {
    let list = eases(spots, ease, cx);
    run_all("Change the way to the next keyframe", list, cx);
}

/// The ease of the keyframe at the playhead or before it.
fn eases(spots: &[Spot], ease: Ease, cx: &App) -> Vec<Command> {
    let s = app(cx);
    let s = s.read(cx);
    spots
        .iter()
        .filter_map(|spot| {
            let clip = spot.clip_id()?;
            let (q, at) = (spot.find(&s.project)?, spot.local(&s.project, s.playhead()));
            let k = q.keys.iter().rev().find(|k| k.t <= at).or(q.keys.first())?;
            Some(Command::SetEase { clip, path: spot.path.to_string(), frame: Some(k.t), ease })
        })
        .collect()
}

/// The curve from one keyframe to the next, to be drawn by hand.
struct EaseBox {
    focus: FocusHandle,
    spots: Rc<[Spot]>,
    now: [f64; 4],
}

fn open_ease(spots: Rc<[Spot]>, now: Ease, window: &mut Window, cx: &mut App) {
    let place = Place::At(window.mouse_position());
    let view = cx.new(|cx| EaseBox { focus: cx.focus_handle(), spots, now: now.handles() });
    popover("How it moves on", place, view, window, cx);
}

impl Focusable for EaseBox {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for EaseBox {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (h4, spots, me) = (self.now, self.spots.clone(), cx.entity());
        panel_box(cx)
            .track_focus(&self.focus)
            .w(px(240.))
            .p(px(10.))
            .gap(px(8.))
            .child(heading("On the way to the next keyframe", cx))
            .child(div().h(px(200.)).child(ease_editor(
                "ease",
                Some(h4),
                move |x| Ease::Bezier(h4).at(x),
                move |to, phase, _, cx| {
                    me.update(cx, |b, cx| {
                        b.now = to;
                        cx.notify();
                    });
                    let list = eases(&spots, Ease::Bezier(to), cx);
                    app(cx).update(cx, |s, cx| _ = s.slide("Change the way to the next keyframe", list, phase, cx));
                },
            )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn width_and_height_go_together_or_not() {
        assert_eq!(moved([100., 50.], 0, 200., true), [200., 100.], "a clip that is wider than high keeps its shape");
        assert_eq!(moved([0., 0.], 0, 80., true), [80., 80.]);
        assert_eq!(moved([100., 50.], 1, 70., false), [100., 70.]);
    }

    #[test]
    fn the_rows_have_the_words_of_the_design() {
        let of = |def: &'static registry::Def, group: &str, key: &str| name_of(def.param(key).unwrap(), &format!("{group}.{key}"));
        assert_eq!(of(&registry::TRANSFORM, "transform", "scale"), "Size");
        assert_eq!(of(&registry::STRIP, "audio", "volume"), "Level");
        assert_eq!(of(registry::generator("rectangle").unwrap(), "content", "size"), "Width, height");
        assert_eq!(of(registry::generator("caption").unwrap(), "content", "highlight"), "Words light up as spoken");
        for p in registry::TRANSFORM.params.iter().chain(&registry::STRIP.params).chain(registry::generator("title").unwrap().params.iter()) {
            let name = name_of(p, "transform.x");
            for old in ["Scale", "Transform", "Volume", "Anchor", "Flip", "Outline", "Box", "Tracking"] {
                assert!(!name.contains(old), "{name}");
            }
        }
        assert_eq!(step_name("Round corners"), "Change round corners");
    }

    #[test]
    fn copied_values_must_suit() {
        let scale = registry::TRANSFORM.param("scale").unwrap();
        assert_eq!(read_value("[120, 80]", scale), Some([120., 80.].into()));
        assert_eq!(read_value("120", scale), Some([120., 120.].into()));
        assert_eq!(read_value("hello", scale), None);
        let color = registry::generator("title").unwrap().param("color").unwrap();
        assert_eq!(read_value("#ff8800", color), Some("#ff8800".into()));
        assert_eq!(read_value("orange", color), None);
        assert_eq!(read_value("999", registry::TRANSFORM.param("opacity").unwrap()), Some(100.0.into()), "kept in range");
    }
}
