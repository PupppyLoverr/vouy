//! The right side while the tool is open: the settings of the chosen mask, what it follows, and the two buttons that
//! track it.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{AnyElement, AnyView, App, AppContext, Bounds, Context, IntoElement, Pixels, Render, Window, div, prelude::*, px};
use vv_core::edit::MaskPatch;
use vv_core::model::{Clip, Content, Mask, MaskMode, MaskShape, TrackKind};
use vv_core::{Command, Id};

use crate::masks::{self, State};
use crate::registry;
use crate::shape::{self, as_path};
use crate::state::app;
use crate::theme::{R_BTN, Sizes, Theme};
use crate::ui::{Choose, Place, Scroller, button, control_context, h, icon, item, key_focus, measure, open_menu, outline, presses, progress, property_row, scroll_area, select, toggle, v};
use crate::{TOOL, commands};

pub fn view(window: &mut Window, cx: &mut App) -> AnyView {
    let edge = crate::asks::inspector::rows(edge, window, cx);
    let place = crate::asks::inspector::rows(place, window, cx);
    cx.new(|cx| {
        cx.observe(&app(cx), |_, _, cx| {
            tell(cx);
            cx.notify();
        })
        .detach();
        Side { edge, place, scroller: Scroller::new() }
    })
    .into()
}

/// Says in the head of the right side which mask is chosen.
fn tell(cx: &mut App) {
    let said = masks::owner(cx).and_then(|c| {
        let m = masks::chosen(&c, cx)?;
        let at = c.masks.iter().position(|x| x.id == m.id)?;
        Some((m.name.clone().into(), format!("Mask {} of {} on {}", at + 1, c.masks.len(), crate::names::clip_name(&app(cx).read(cx).project, &c)).into()))
    });
    registry::set_chosen(TOOL, said, cx);
}

fn of(keys: &[(&str, &'static str)], cx: &App) -> Vec<(Id, String, Option<&'static str>)> {
    let Some(c) = masks::owner(cx) else { return vec![] };
    let Some(m) = masks::chosen(&c, cx) else { return vec![] };
    keys.iter().map(|(key, name)| (c.id, format!("mask.{}.{key}", m.id), Some(*name))).collect()
}

fn edge(cx: &App) -> Vec<(Id, String, Option<&'static str>)> {
    of(&[("feather", "Soft edge"), ("expand", "Grow"), ("opacity", "Strength")], cx)
}

fn place(cx: &App) -> Vec<(Id, String, Option<&'static str>)> {
    let shape = masks::owner(cx).and_then(|c| masks::chosen(&c, cx).map(|m| m.shape.clone()));
    let keys: &[(&str, &'static str)] = match shape {
        Some(MaskShape::Rectangle) => &[("center", "Position"), ("size", "Size"), ("rotation", "Rotation"), ("roundness", "Round corners")],
        Some(MaskShape::Ellipse | MaskShape::Path { .. }) => &[("center", "Position"), ("size", "Size"), ("rotation", "Rotation")],
        _ => &[],
    };
    of(keys, cx)
}

pub fn shape_name(s: &MaskShape) -> &'static str {
    match s {
        MaskShape::Rectangle => "Rectangle",
        MaskShape::Ellipse => "Ellipse",
        MaskShape::Path { .. } => "Drawn shape",
        MaskShape::Matte { .. } => "From another clip",
        MaskShape::Subject => "Subject",
    }
}

fn names<const N: usize>(all: [&'static str; N]) -> Vec<Choose> {
    all.map(Choose::from).into()
}

/// The clips that lie beside one in time, which can give it their shape.
pub fn beside(cx: &App, c: &Clip) -> Vec<(Id, Choose)> {
    let q = app(cx).read(cx).sequence();
    let gives = |x: &Clip| !matches!(x.content, Content::Adjustment | Content::Camera | Content::Null | Content::Caption { .. });
    q.tracks_of(TrackKind::Video)
        .flat_map(|t| t.clips.iter().filter(|x| x.id != c.id && x.start < c.end() && x.end() > c.start && gives(x)).map(move |x| (t, x)))
        .map(|(t, x)| (x.id, Choose { label: x.name.clone().into(), group: Some(t.name.clone().into()), ..Default::default() }))
        .collect()
}

/// What a mask works on: the picture itself, or effects of the clip.
fn works_on(c: &Clip, m: &Mask) -> Vec<String> {
    let name = |k: &str| vv_core::registry::effect(k).map_or_else(|| k.to_string(), |d| d.name.to_string());
    let picture = m.cuts_layer.then(|| "The picture".to_string());
    picture.into_iter().chain(c.effects.iter().filter(|e| e.masks.contains(&m.id)).map(|e| name(&e.kind))).collect()
}

fn open_works_on(c: &Clip, m: &Mask, at: Place, window: &mut Window, cx: &mut App) {
    let id = m.id;
    let cuts = m.cuts_layer;
    let mut items = vec![
        item("The picture", move |_, cx| {
            let label = if cuts { "Keep the mask for effects" } else { "Cut the picture with the mask" };
            masks::update(label, id, MaskPatch { cuts_layer: Some(!cuts), ..Default::default() }, cx)
        })
        .checked(cuts)
        .into(),
    ];
    if !c.effects.is_empty() {
        items.push(crate::ui::Item::Line);
    }
    let graph = c.graph.is_some().then(|| "The effects of this clip are a graph, and a graph has its own mattes".into());
    for e in &c.effects {
        let name = vv_core::registry::effect(&e.kind).map_or_else(|| e.kind.clone(), |d| d.name.to_string());
        let on = e.masks.contains(&id);
        let mut list = e.masks.clone();
        if on { list.retain(|m| *m != id) } else { list.push(id) }
        let effect = e.id;
        items.push(
            item(name, move |_, cx| masks::run("Change what the mask works on", vec![Command::SetEffectMasks { effect, masks: list.clone() }], cx))
                .checked(on)
                .off(graph.clone())
                .into(),
        );
    }
    items.push(crate::ui::Item::Line);
    items.push(crate::ui::command_item("open.effects", cx));
    open_menu(at, items, window, cx);
}

struct Side {
    edge: Option<AnyView>,
    place: Option<AnyView>,
    scroller: Scroller,
}

impl Side {
    fn rows(&self, c: &Clip, m: &Mask, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let line = || div().my(z.gap_rows).h(px(1.)).w_full().bg(t.line).into_any_element();
        let row = |id: &'static str, name: &'static str, el: AnyElement| property_row(id, name).value(el).into_any_element();
        let (id, clip) = (m.id, c.id);

        // A shape can become another one, but not one that has to be drawn or chosen first.
        let mut shapes: Vec<MaskShape> = vec![MaskShape::Rectangle, MaskShape::Ellipse, MaskShape::Subject];
        match &m.shape {
            s @ (MaskShape::Path { .. } | MaskShape::Matte { .. }) => shapes.push(s.clone()),
            s => shapes.extend(as_path(s)),
        }
        let on = shapes.iter().position(|s| std::mem::discriminant(s) == std::mem::discriminant(&m.shape));
        let labels = shapes.iter().map(|s| Choose::from(shape_name(s))).collect();
        let form = select("shape", labels, on, move |i, _, cx| {
            masks::update("Change the shape", id, MaskPatch { shape: Some(shapes[i].clone()), ..Default::default() }, cx)
        });
        let mut rows = vec![row("shape", "Shape", form.into_any_element())];
        if let MaskShape::Matte { clip: from, luma } = m.shape {
            let list = beside(cx, c);
            let on = list.iter().position(|l| l.0 == from);
            let (ids, names): (Vec<Id>, Vec<Choose>) = list.into_iter().unzip();
            let pick = select("from", names, on, move |i, _, cx| {
                masks::update("Change the clip of the mask", id, MaskPatch { shape: Some(MaskShape::Matte { clip: ids[i], luma }), ..Default::default() }, cx)
            });
            rows.push(row("from", "Clip", div().min_w_0().max_w_full().child(pick).into_any_element()));
            let by = select("by", names_of_by(), Some(luma as usize), move |i, _, cx| {
                masks::update("Change the mask", id, MaskPatch { shape: Some(MaskShape::Matte { clip: from, luma: i == 1 }), ..Default::default() }, cx)
            });
            rows.push(row("by", "White is", by.into_any_element()));
        }
        let works = works_on(c, m);
        let label = if works.is_empty() { "Nothing yet".to_string() } else { works.join(", ") };
        let (cc, mm) = (c.clone(), m.clone());
        let open = several(label, works.is_empty(), move |b, window, cx| open_works_on(&cc, &mm, Place::BelowEnd(b), window, cx), window, cx);
        rows.push(row("works-on", "Works on", open));
        let side = select("side", names(["Inside", "Outside"]), Some(m.invert as usize), move |i, _, cx| {
            masks::update("Change the side of the mask", id, MaskPatch { invert: Some(i == 1), ..Default::default() }, cx)
        });
        rows.push(row("side", "Side", side.into_any_element()));
        rows.push(div().w_full().children(self.edge.clone()).into_any_element());
        rows.push(line());

        let placed = shape::has_place(&m.shape);
        let tracked = shape::tracked(m, c);
        let follows = match &m.shape {
            MaskShape::Subject => z.body.on(div()).text_color(t.text).child("Subject").into_any_element(),
            MaskShape::Matte { .. } => z.body.on(div()).text_color(t.text).child("The other clip").into_any_element(),
            _ => {
                let why = tracked.is_none().then(|| masks::no_track(false, cx)).flatten();
                select("follows", names(["Nothing", "What is inside"]), Some(tracked.is_some() as usize), move |i, _, cx| {
                    let is = masks::owner(cx).and_then(|c| masks::chosen(&c, cx).and_then(|m| shape::tracked(m, &c))).is_some();
                    match (i, is) {
                        (0, true) => masks::run("Let go of the track", vec![Command::ClearKeys { clip, path: format!("mask.{id}.center") }], cx),
                        (1, false) => masks::track(false, cx),
                        _ => {}
                    }
                })
                .off(why)
                .into_any_element()
            }
        };
        rows.push(row("follows", "Follows", follows));
        if placed {
            let count = tracked.map_or(0, |(a, b)| b - a + 1);
            let number = h()
                .gap(px(4.))
                .child(z.body.number().on(div()).text_color(if count > 0 { t.text } else { t.dim }).child(format!("{count} of {}", c.duration)))
                .child(z.body.on(div()).text_color(t.dim).child("frames"));
            rows.push(row("tracked", "Tracked", number.into_any_element()));
        }
        rows.push(steady(c, cx));
        if c.masks.len() > 1 {
            const MODES: [MaskMode; 3] = [MaskMode::Add, MaskMode::Subtract, MaskMode::Intersect];
            let mode = select("mode", names(["Adds to them", "Takes from them", "Where both are"]), MODES.iter().position(|x| *x == m.mode), move |i, _, cx| {
                masks::update("Change how the masks join", id, MaskPatch { mode: Some(MODES[i]), ..Default::default() }, cx)
            });
            rows.push(row("mode", "With the others", mode.into_any_element()));
        }
        if placed {
            rows.push(line());
            rows.push(div().w_full().children(self.place.clone()).into_any_element());
        }
        if matches!(m.shape, MaskShape::Path { .. }) {
            rows.push(words("Ctrl click on the line adds a point, on a point takes it away.", cx));
        }
        rows
    }
}

fn names_of_by() -> Vec<Choose> {
    names(["What is not empty", "What is bright"])
}

/// A value like that of a select, for more than one choice at a time: it opens a menu.
fn several(label: String, weak: bool, open: impl Fn(Bounds<Pixels>, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) -> AnyElement {
    let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
    let id = gpui::ElementId::from("works-on");
    let place = window.use_keyed_state((id.clone(), "place"), cx, |_, _| Rc::new(Cell::new(Bounds::default()))).read(cx).clone();
    let (focus, by_key) = key_focus(&id, window, cx);
    let at = place.clone();
    z.body
        .on(h())
        .id(id)
        .relative()
        .h(px(24.))
        .min_w_0()
        .px(px(6.))
        .gap(px(6.))
        .rounded(R_BTN)
        .role(gpui::Role::ComboBox)
        .text_color(if weak { t.dim } else { t.text })
        .hover(|s| s.bg(t.raise))
        .key_context(control_context())
        .track_focus(&focus)
        .child(div().flex_1().min_w_0().truncate().text_right().child(label))
        .child(icon("chevron-down", 14., t.dim))
        .child(measure(place))
        .when(by_key, |d| d.child(outline(R_BTN, window, cx)))
        .on_click(move |e, window, cx| {
            cx.stop_propagation();
            if presses(e) {
                open(at.get(), window, cx);
            }
        })
        .into_any_element()
}

/// Words that take the lines they need.
fn words(text: &'static str, cx: &App) -> AnyElement {
    Sizes::get(cx).label.on(div()).w_full().text_color(Theme::get(cx).dim).child(text).into_any_element()
}

/// Steady the shot: the stabiliser among the effects of the clip, measured when it is switched on for the first time.
fn steady(c: &Clip, cx: &App) -> AnyElement {
    let s = app(cx).read(cx);
    let have = c.effects.iter().find(|e| e.kind == "stabilize").map(|e| (e.id, e.enabled));
    let row = property_row("steady", "Steady the shot");
    if let Some((job, at)) = s.running_jobs().find(|j| j.kind == "stabilise").map(|j| (j.id, j.progress as f32)) {
        let session = s.session.clone();
        let color = Theme::get(cx).text;
        let el = h()
            .gap(px(8.))
            .child(div().w(px(56.)).child(progress(Some(at), color, cx)))
            .child(button("stop-steady", "Stop").ghost().on_click(move |_, _, _| _ = session.cancel_job(job)));
        return row.value(el).into_any_element();
    }
    let why = if have.is_some() { None } else { masks::source(&s.project, &c.content).is_none().then(|| "This works on a clip that shows a file".into()) };
    let clip = c.id;
    let on = toggle("steady", have.is_some_and(|h| h.1)).off(why.clone()).on_change(move |on, _, cx| match have {
        Some((effect, _)) => masks::run(if on { "Steady the shot" } else { "Leave the shot as it was" }, vec![Command::EnableEffect { effect, enabled: on }], cx),
        None => app(cx).update(cx, |s, cx| {
            s.session.stabilise(clip);
            cx.notify();
        }),
    });
    row.value(on).off(why).into_any_element()
}

impl Render for Side {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let clip = masks::owner(cx);
        let mask = clip.as_ref().and_then(|c| masks::chosen(c, cx));
        let rows = match (&clip, mask) {
            (Some(c), Some(m)) => self.rows(c, m, window, cx),
            (Some(_), None) => vec![words("A mask keeps an effect to a part of the picture, or shows only that part. Add one below the picture.", cx)],
            _ => vec![words("Select a clip with a picture to see its masks.", cx)],
        };
        let running = State::get(cx).run.as_ref().map(|r| r.job);
        let foot = mask.is_some().then(|| match running {
            Some(job) => {
                let s = app(cx).read(cx);
                let at = s.running_jobs().find(|j| j.id == job).map(|j| j.progress as f32);
                let session = s.session.clone();
                let color = t.text;
                h().gap(px(8.))
                    .child(div().flex_1().child(progress(at, color, cx)))
                    .child(button("stop", "Stop here").on_click(move |_, _, _| _ = session.cancel_job(job)))
            }
            None => h()
                .gap(px(8.))
                .child(button("on", "Track on").primary().off(masks::no_track(false, cx)).command("masks.track_on").on_click(|_, window, cx| commands::run("masks.track_on", window, cx)))
                .child(button("back", "Track back").off(masks::no_track(true, cx)).command("masks.track_back").on_click(|_, window, cx| commands::run("masks.track_back", window, cx))),
        });
        let list = v().px(px(8.)).pt(z.gap_rows).children(rows);
        v().h_full()
            .mx(px(-8.))
            .child(div().flex_1().min_h_0().child(scroll_area("mask").track(&self.scroller).on(t.stage).child(list)))
            .children(foot.map(|f| f.flex_none().px(px(8.)).pt(px(8.))))
    }
}
