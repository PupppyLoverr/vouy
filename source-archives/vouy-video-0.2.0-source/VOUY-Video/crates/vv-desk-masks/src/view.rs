//! The clip on its own time in the place of the timeline: its frames, its masks with the stretch over which each is
//! tracked, and how sure the track of the chosen one is.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, AnyView, App, AppContext, Bounds, Context, CursorStyle, Entity, FocusHandle, IntoElement, Pixels, Render, SharedString, Window, canvas, div, fill,
    point, prelude::*, px,
};
use vv_core::edit::MaskPatch;
use vv_core::model::{Clip, Mask, MaskShape};
use vv_core::{Command, Id, ParamMap, Rate};

use crate::commands::{self, Do};
use crate::draw::{area, line, text, watch, wide};
use crate::follow::{self, WEAK, strokes, weak};
use crate::{forms, hand};
use crate::masks::{self, State};
use crate::pictures::{Thumbs, round_time};
use crate::shape::{Lie, outline, tracked};
use crate::side::{beside, shape_name};
use crate::state::{app, transport};
use crate::theme::{R_CLIP, Sizes, Theme, Type};
use crate::ui::{
    Choose, Item, Place, Scroller, ToolHead, Track, button, h, hint, item, list_row, nth, on_control, open_menu, open_picker, paint_picture, placeholder,
    pointer_area, scroll_area, toggle, typing, v,
};

/// How long a name on the ruler may be, with room.
const LABEL: f32 = 118.;

pub fn head(head: ToolHead, _: &mut Window, cx: &mut App) -> ToolHead {
    let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
    let why = masks::no_add(cx);
    let file = why.clone().or_else(|| masks::no_file(cx));
    let drawing = State::get(cx).pen.is_some();
    let others = masks::owner(cx).map(|c| beside(cx, &c)).unwrap_or_default();
    let none = why.clone().or_else(|| others.is_empty().then(|| "No other clip lies beside this one in time".into()));
    let one = |id: &'static str, name: &'static str, shape: MaskShape| {
        button(id, name).ghost().off(why.clone()).on_click(move |_, _, cx| {
            if let Some(c) = masks::owner(cx) {
                masks::add(c.id, shape.clone(), None, ParamMap::new(), cx);
                masks::say_pen(cx);
            }
        })
    };
    let from = button("other", shape_name(&MaskShape::Matte { clip: 0, luma: false })).ghost().off(none).on_open(move |b, window, cx| {
        let ids: Vec<Id> = others.iter().map(|o| o.0).collect();
        let names: Rc<Vec<Choose>> = Rc::new(others.iter().map(|o| o.1.clone()).collect());
        let pick = Rc::new(move |i: usize, _: &mut Window, cx: &mut App| {
            if let Some(c) = masks::owner(cx) {
                masks::add(c.id, MaskShape::Matte { clip: ids[i], luma: false }, None, ParamMap::new(), cx);
            }
        });
        open_picker(Place::Below(b), names, None, px(240.), pick, window, cx);
    });
    head.choices(
        h().child(z.label.on(div()).pl(px(12.)).text_color(t.faint).child("Add"))
            .child(one("rectangle", "Rectangle", MaskShape::Rectangle).command("inspector.mask_rectangle"))
            .child(one("ellipse", "Ellipse", MaskShape::Ellipse).command("inspector.mask_ellipse"))
            .child(button("drawn", "Drawn shape").ghost().active(drawing).off(why.clone()).command("masks.draw").on_click(|_, _, cx| masks::turn_pen(cx)))
            .child(one("subject", "Subject", MaskShape::Subject))
            .child(button("face", "Face").ghost().off(file).on_click(|_, _, cx| masks::face(cx)))
            .child(from),
    )
}

pub fn view(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(Tool::new).into()
}

/// The time area: where it begins and how wide it is, inside the tool.
type Room = Rc<Cell<(f32, f32)>>;

struct Tool {
    focus: FocusHandle,
    /// The tool was opened a moment ago and wants the keyboard, so that its keys act on masks.
    wants: bool,
    /// The clip and how many masks it had. A new mask takes the keyboard, so that Enter tracks it.
    had: (Id, usize),
    open: bool,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    room: Room,
    head: Entity<PlayLine>,
    thumbs: Thumbs,
    scroller: Scroller,
}

impl Tool {
    fn new(cx: &mut Context<Self>) -> Self {
        cx.observe(&app(cx), |v: &mut Self, _, cx| {
            let open = masks::is_open(cx);
            v.wants |= open && !v.open;
            if !open && v.open && State::get(cx).pen.is_some() {
                // Leaving the tool gives up a shape that is half drawn.
                cx.default_global::<State>().pen = None;
                masks::say_pen(cx);
            }
            v.open = open;
            if open {
                cx.notify();
            }
        })
        .detach();
        // While a shape is drawn these keys belong to it, wherever the pointer clicked last.
        cx.intercept_keystrokes(|e, window, cx| {
            if e.keystroke.modifiers.modified() || typing(window) || State::get(cx).pen.is_none() || !masks::is_open(cx) {
                return;
            }
            match e.keystroke.key.as_str() {
                "escape" => masks::turn_pen(cx),
                "enter" => masks::close_pen(cx),
                "backspace" | "delete" => State::change(cx, |s| _ = s.pen.as_mut().and_then(|p| p.1.pop())),
                _ => return,
            }
            cx.stop_propagation();
        })
        .detach();
        let room: Room = Default::default();
        let line = room.clone();
        Self {
            focus: cx.focus_handle(),
            wants: true,
            had: Default::default(),
            open: true,
            bounds: Default::default(),
            head: cx.new(|cx| PlayLine::new(line, cx)),
            room,
            thumbs: Thumbs::new(126),
            scroller: Scroller::new(),
        }
    }

    fn act(&mut self, a: &Do, _: &mut Window, cx: &mut Context<Self>) {
        match a.0 {
            "edit.delete" | "edit.ripple_delete" => {
                let Some(c) = masks::owner(cx) else { return cx.propagate() };
                let Some(m) = masks::chosen(&c, cx) else { return };
                masks::run("Delete the mask", vec![Command::RemoveMask { id: m.id }], cx);
            }
            // The keys Up and Down go from mask to mask here, as in a list.
            "play.prev_edit" | "play.next_edit" => {
                let Some(c) = masks::owner(cx).filter(|c| c.masks.len() > 1) else { return cx.propagate() };
                let at = masks::chosen(&c, cx).and_then(|m| c.masks.iter().position(|x| x.id == m.id)).unwrap_or(0);
                let to = if a.0 == "play.next_edit" { (at + 1).min(c.masks.len() - 1) } else { at.saturating_sub(1) };
                masks::choose(c.id, c.masks[to].id, cx);
            }
            _ => cx.propagate(),
        }
    }
}

/// The parts of the clip's time as places.
#[derive(Clone, Copy)]
struct Time {
    x: f32,
    wide: f32,
    frames: i64,
    start: i64,
    rate: Rate,
}

impl Time {
    /// The left end of a frame, from the left of the time area.
    fn at(&self, local: i64) -> f32 {
        self.wide * local as f32 / self.frames.max(1) as f32
    }

    fn back(&self, x: f32) -> i64 {
        ((x / self.wide.max(1.) * self.frames as f32) as i64).clamp(0, (self.frames - 1).max(0))
    }

    /// The frames that get a name on the ruler, and how many lie between two of them.
    fn names(&self) -> (i64, Vec<i64>) {
        let fps = self.rate.fps().round().max(1.) as i64;
        let few = [1, 2, 5, 10].into_iter().chain([fps / 2, fps, 2 * fps, 5 * fps, 10 * fps, 30 * fps, 60 * fps, 300 * fps, 600 * fps, 1800 * fps, 3600 * fps]);
        let step = few.filter(|s| *s > 0).find(|s| self.at(*s) >= LABEL).unwrap_or(self.frames.max(1));
        (step, (0..self.frames).step_by(step.max(1) as usize).filter(|f| self.at(*f) + LABEL - 24. < self.wide).collect())
    }
}

/// "ellipse, follows what is inside".
fn about(m: &Mask, c: &Clip) -> String {
    let shape = shape_name(&m.shape).to_lowercase();
    match m.shape {
        MaskShape::Matte { .. } => shape,
        MaskShape::Subject => "found in every frame".into(),
        _ if tracked(m, c).is_some() => format!("{shape}, follows what is inside"),
        _ => format!("{shape}, stays in place"),
    }
}

/// How far a track has come while it is made: the frames that are done, first and last.
fn on_the_way(c: &Clip, m: &Mask, cx: &mut App) -> Option<(i64, i64)> {
    let r = State::get(cx).run.as_ref().filter(|r| r.clip == c.id && r.mask == m.id)?;
    let (at, back) = (r.at(), r.back);
    let had = tracked(m, c);
    let start = app(cx).read(cx).playhead() - c.start;
    Some(if back { (at, had.map_or(start, |h| h.1).max(at)) } else { (had.map_or(start, |h| h.0).min(at), at) })
}

impl Tool {
    fn frames(&mut self, c: &Clip, time: Time, high: f32, cx: &mut Context<Self>) -> AnyElement {
        let s = app(cx).read(cx);
        let (project, session) = (s.project.clone(), s.session.clone());
        let aspect = masks::aspect(c, &project);
        let count = (time.wide / (high * aspect as f32 + 1.)).round().max(1.) as usize;
        let cell = time.wide / count as f32;
        let from = masks::source(&project, &c.content);
        let map = c.time_map(time.rate);
        let fps = time.rate.fps();
        let chosen = masks::chosen(c, cx);
        let span = chosen.and_then(|m| tracked(m, c));
        let t = *Theme::get(cx);
        self.thumbs.begin();
        let cells: Vec<_> = (0..count)
            .map(|i| {
                let local = time.frames as f64 * (i as f64 + 0.5) / count as f64;
                let image = from.and_then(|(media, off)| self.thumbs.get(&session, media, round_time(map.at(local) + off, time.frames as f64 / fps / count as f64)));
                // The outline stops where the track does.
                let line = chosen
                    .filter(|m| span.is_none_or(|(a, b)| (a..=b).contains(&(local as i64))) && !matches!(m.shape, MaskShape::Subject | MaskShape::Matte { .. }))
                    .map(|m| outline(&m.shape, &Lie::of(m, local, fps, aspect)))
                    .unwrap_or_default();
                (image, line)
            })
            .collect();
        self.thumbs.end(cx);
        canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                for (i, (image, o)) in cells.iter().enumerate() {
                    let r = Bounds::new(b.origin + point(px(i as f32 * cell), px(0.)), gpui::size(px(cell - 1.), b.size.height));
                    window.paint_quad(fill(r, t.lane).corner_radii(R_CLIP));
                    let Some(image) = image else { continue };
                    paint_picture(image, r, true, R_CLIP, window);
                    if o.len() > 2 {
                        // The picture fills its cell, so what hangs over is cut on both sides.
                        let tall = b.size.height;
                        let full = tall * aspect as f32;
                        let (w, h) = if full >= r.size.width { (full, tall) } else { (r.size.width, r.size.width / aspect as f32) };
                        let from = r.center() - point(w / 2., h / 2.);
                        let mut line_of: Vec<_> = o.iter().map(|p| from + point(w * p[0] as f32, h * p[1] as f32)).collect();
                        line_of.push(line_of[0]);
                        window.with_content_mask(Some(gpui::ContentMask { bounds: r }), |window| {
                            line(&line_of, 3., t.edge, window);
                            line(&line_of, 1.5, t.hand, window);
                        });
                    }
                }
            },
        )
        .size_full()
        .into_any_element()
    }

    fn bar(&self, c: &Clip, m: &Mask, time: Time, chosen: bool, cx: &mut App) -> AnyElement {
        let t = *Theme::get(cx);
        let finds = matches!(m.shape, MaskShape::Subject | MaskShape::Matte { .. });
        let way = on_the_way(c, m, cx);
        let span = way.or_else(|| tracked(m, c));
        let (a, b) = span.unwrap_or((0, time.frames - 1));
        let ink = if chosen && m.enabled { t.hand } else { t.faint };
        let left = time.frames - 1 - b;
        let to_go: Option<SharedString> = (span.is_some() && !finds && left > 0).then(|| if left == 1 { "1 frame to go".into() } else { format!("{left} frames to go").into() });
        let mut marks: Vec<f32> = vec![];
        for k in m.params.get("center").into_iter().flat_map(|p| &p.keys).filter(|k| (0..time.frames).contains(&k.t)) {
            let x = time.at(k.t);
            // Close together they would be one smear.
            if marks.last().is_none_or(|l| x - l >= 28.) {
                marks.push(x);
            }
        }
        let still = span.is_none();
        canvas(
            |_, _, _| {},
            move |r, _, window, cx| {
                let mid = f32::from(r.size.height) / 2.;
                let (x0, x1) = (time.at(a), time.at(b + 1));
                let quad = |x: f32, w: f32, h: f32| area(x, mid - h / 2., w.max(1.), h) + r.origin;
                window.paint_quad(fill(quad(x0, x1 - x0, 6.), if still { ink.opacity(ink.a * 0.55) } else { ink }).corner_radii(px(1.)));
                if x0 > 1. {
                    window.paint_quad(gpui::outline(quad(0., x0 - 2., 6.), t.line2, Default::default()));
                }
                let mut from = x1 + 8.;
                if let Some(words) = &to_go {
                    let w = wide(words.clone(), &Type::LABEL, window);
                    if from + 6. + w < time.wide {
                        text(words.clone(), r.origin + point(px(from + 6.), px(mid - 8.)), 16., 12., false, t.dim, window, cx);
                        from += w + 14.;
                    }
                }
                if from + 4. < time.wide && !still {
                    window.paint_quad(gpui::outline(quad(from, time.wide - from, 6.), t.line2, Default::default()));
                }
                for x in &marks {
                    let c = r.origin + point(px(*x), px(mid));
                    let mut p = gpui::PathBuilder::fill();
                    p.move_to(c + point(px(0.), px(-6.5)));
                    p.line_to(c + point(px(6.5), px(0.)));
                    p.line_to(c + point(px(0.), px(6.5)));
                    p.line_to(c + point(px(-6.5), px(0.)));
                    p.close();
                    if let Ok(p) = p.build() {
                        window.paint_path(p, ink);
                    }
                }
            },
        )
        .size_full()
        .into_any_element()
    }

    /// The curve with its line at 60 % and the places to look at.
    fn curve(&self, c: &Clip, m: Option<&Mask>, time: Time, high: f32, cx: &mut App) -> AnyElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let mut list: BTreeMap<i64, f32> = m.filter(|m| tracked(m, c).is_some()).map(|m| m.sure.iter().copied().collect()).unwrap_or_default();
        if let (Some(m), Some(run)) = (m, State::get(cx).run.as_ref())
            && run.mask == m.id
            && let Ok(f) = run.found.lock()
        {
            list.retain(|k, _| if run.back { *k > run.at_start() } else { *k < run.at_start() });
            list.extend(f.steps.iter().map(|s| (s.0, s.2)));
        }
        let base = div().relative().size_full().bg(t.lane).overflow_hidden();
        let words = match m {
            _ if !list.is_empty() => None,
            None => return div().into_any_element(),
            Some(m) if matches!(m.shape, MaskShape::Subject | MaskShape::Matte { .. }) => Some("This mask is found anew in every frame, so it needs no track."),
            Some(m) if tracked(m, c).is_some() => Some("This track was made earlier. Track again to see how sure it is."),
            Some(_) => Some("Track on, and this shows how sure the track is in each frame."),
        };
        if let Some(words) = words {
            // No band to look at while there is nothing in it.
            return div().child(hint(words, cx)).into_any_element();
        }
        let room = high - 8.;
        let pieces = strokes(&list, |f| time.at(f) + time.at(1) / 2., room, &t);
        let level = 4. + (1. - WEAK) * room;
        let paint = canvas(
            |_, _, _| {},
            move |r, _, window, cx| {
                window.paint_quad(fill(area(0., level, time.wide, 1.) + r.origin, t.line2));
                let note = "60 %, below this it asks you to look";
                let w = wide(note, &Type::LABEL, window);
                let (x, y) = note_at(&pieces, w, level, time.wide);
                text(note, r.origin + point(px(x), px(y)), 16., 12., false, t.dim, window, cx);
                for s in &pieces {
                    let points: Vec<_> = s.points.iter().map(|p| r.origin + point(px(p.0), px(p.1 + 4.))).collect();
                    if s.dashed { dashes(&points, s.color, window) } else { line(&points, 1.5, s.color, window) }
                }
            },
        );
        // Every weak stretch has a button that goes to its weakest frame. Those that would lie on another one are counted.
        let stretches = weak(&list);
        let mut notes: Vec<AnyElement> = vec![];
        let (mut end, mut more) = (f32::MIN, 0);
        for (a, b, at) in &stretches {
            let label = if a == b { format!("Look here, frame {}", a + 1) } else { format!("Look here, frames {} to {}", a + 1, b + 1) };
            let long = label.len() as f32 * 6.6 + 20.;
            let x = (time.at(*a) - 8.).min(time.wide - long).max(0.);
            if x < end + 8. {
                more += 1;
                continue;
            }
            end = x + long;
            let frame = c.start + at;
            let go = button(nth("look", *at as u64), label).ghost().tip("Go to the weakest frame of this stretch").on_click(move |_, _, cx| seek(frame, cx));
            let lowest = list.get(at).copied().unwrap_or(0.);
            let top = (4. + (1. - lowest) * room + 6.).max(level + 4.).min(high - f32::from(z.h_btn));
            notes.push(div().absolute().left(px(x)).top(px(top)).child(go).into_any_element());
        }
        if more > 0 {
            let label = if more == 1 { "1 more place to look at".to_string() } else { format!("{more} more places to look at") };
            notes.push(div().absolute().left(px(8.)).top(px(4.)).child(hint(label, cx)).into_any_element());
        }
        base.child(paint.absolute().size_full()).children(notes).into_any_element()
    }
}

/// Where the note at the line goes: at the right end over the line, or where the curve leaves room for it.
fn note_at(pieces: &[follow::Stroke], w: f32, level: f32, wide: f32) -> (f32, f32) {
    let right = wide - w - 8.;
    let all = [(right, level - 20.), (right, level + 4.), (8., level - 20.), (8., level + 4.)];
    let free = |(x, y): &(f32, f32)| {
        let near = |p: &(f32, f32)| (x - 6. ..=x + w + 6.).contains(&p.0) && (y - 4. ..=y + 18.).contains(&(p.1 + 4.));
        !pieces.iter().flat_map(|s| &s.points).any(|p| near(p))
    };
    all.into_iter().find(free).unwrap_or(all[0])
}

fn dashes(points: &[gpui::Point<Pixels>], color: gpui::Hsla, window: &mut Window) {
    let mut gone = 0f32;
    for w in points.windows(2) {
        let long = (w[1] - w[0]).magnitude() as f32;
        let mut at = 0f32;
        while at < long {
            let phase = (gone + at) % 8.;
            let step = (if phase < 5. { 5. - phase } else { 8. - phase }).max(0.05).min(long - at);
            if phase < 5. {
                let on = |k: f32| w[0] + point((w[1].x - w[0].x) * k, (w[1].y - w[0].y) * k);
                line(&[on(at / long), on((at + step) / long)], 2., color, window);
            }
            at += step;
        }
        gone += long;
    }
}

fn seek(frame: i64, cx: &mut App) {
    transport(cx).update(cx, |t, cx| t.seek(frame, cx));
}

fn menu(c: &Clip, m: &Mask, at: Place, window: &mut Window, cx: &mut App) {
    let (id, on, name, clip) = (m.id, m.enabled, m.name.clone(), c.id);
    let again = Command::AddMask {
        clip,
        shape: m.shape.clone(),
        params: m.params.clone(),
        patch: MaskPatch { name: Some(format!("{} copy", m.name)), mode: Some(m.mode), invert: Some(m.invert), enabled: Some(m.enabled), cuts_layer: Some(m.cuts_layer), ..Default::default() },
    };
    let items: Vec<Item> = vec![
        item("Rename", move |window, cx| {
            forms::ask("Rename the mask", "Name", &name, "Rename", window, cx, move |name, _, cx| {
                masks::update("Rename the mask", id, MaskPatch { name: Some(name), ..Default::default() }, cx)
            })
        })
        .into(),
        item(if on { "Switch it off" } else { "Switch it on" }, move |_, cx| turn(id, !on, cx)).into(),
        item("Duplicate", move |_, cx| masks::run("Duplicate the mask", vec![again.clone()], cx)).into(),
        crate::ui::command_item("masks.track_on", cx),
        crate::ui::command_item("masks.track_back", cx),
        Item::Line,
        item("Delete the mask", move |_, cx| masks::run("Delete the mask", vec![Command::RemoveMask { id }], cx)).into(),
    ];
    open_menu(at, items, window, cx);
}

fn turn(id: Id, on: bool, cx: &mut App) {
    let label = if on { "Switch the mask on" } else { "Switch the mask off" };
    masks::update(label, id, MaskPatch { enabled: Some(on), ..Default::default() }, cx);
}

impl Render for Tool {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        if let Some(c) = masks::owner(cx) {
            let now = (c.id, c.masks.len());
            self.wants |= now.0 == self.had.0 && now.1 > self.had.1;
            self.had = now;
        }
        if std::mem::take(&mut self.wants) {
            window.focus(&self.focus, cx);
        }
        let root = v()
            .id("masks-tool")
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .key_context(hand::place::TOOL)
            .on_action(cx.listener(Self::act))
            .on_key_down(cx.listener(|_, e: &gpui::KeyDownEvent, window, cx| {
                if e.keystroke.modifiers.modified() || on_control(window) {
                    return;
                }
                if e.keystroke.key == "enter" {
                    cx.stop_propagation();
                    commands::run("masks.track_on", window, cx);
                }
            }));
        let Some(c) = masks::owner(cx) else {
            return root.child(placeholder("Select a clip with a picture to see its masks.", None, cx));
        };
        let size = self.bounds.get().size;
        let (w, high) = (f32::from(size.width), f32::from(size.height));
        let margin = f32::from(z.margin);
        // The names take a fifth of the width, and never less than their words need.
        let names = (w * 0.21).clamp(230., 354.);
        let rate = app(cx).read(cx).sequence().settings.rate;
        let time = Time { x: names, wide: (w - names - margin).max(10.), frames: c.duration.max(1), start: c.start, rate };
        self.room.set((time.x, time.wide));
        let root = root.child(watch(self.bounds.clone()));
        if w < 10. {
            return root;
        }
        let ruler = 22.;
        let frames = if high < 280. { 44. } else { 63. };
        let row = f32::from(z.h_row) + 4.;
        let gap = f32::from(z.gap_rows);
        // The curve keeps what it needs to be read, and the masks scroll in the rest.
        let left = high - ruler - frames - 3. * gap;
        let list = (row * c.masks.len().max(1) as f32).min((left - 64.).max(row));
        let curve = (left - list).max(40.);

        let (step, marks) = time.names();
        let scale = canvas(
            |_, _, _| {},
            move |r, _, window, cx| {
                for f in &marks {
                    let x = time.at(*f);
                    window.paint_quad(fill(area(x, 8., 1., ruler - 12.) + r.origin, t.line2));
                    let half = time.at(*f) + time.at(step) / 2.;
                    if half < time.wide {
                        window.paint_quad(fill(area(half, ruler - 8., 1., 4.) + r.origin, t.line2));
                    }
                    let name = time.rate.timecode(time.start + f);
                    text(name, r.origin + point(px(x + 6.), px(0.)), ruler - 4., 12., true, t.dim, window, cx);
                }
            },
        );
        let name = |words: &'static str| z.body.on(div()).pl(px(margin)).w(px(names)).flex_none().text_color(t.dim).child(words);
        let pictures = self.frames(&c, time, frames, cx);
        let chosen = masks::chosen(&c, cx).cloned();
        let clip = c.id;
        let rows: Vec<AnyElement> = c
            .masks
            .iter()
            .map(|m| {
                let (id, on) = (m.id, m.enabled);
                let is = chosen.as_ref().is_some_and(|x| x.id == id);
                let bar = self.bar(&c, m, time, is, cx);
                let (cc, mm) = (c.clone(), m.clone());
                let label = list_row(nth("mask", id), m.name.clone())
                    .about(if names < 300. { shape_name(&m.shape).to_lowercase() } else { about(m, &c) })
                    .chosen(is)
                    .trailing(toggle(nth("on", id), on).on_change(move |on, _, cx| turn(id, on, cx)))
                    .on_click(move |_, _, cx| masks::choose(clip, id, cx))
                    .on_open(move |_, cx| masks::choose(clip, id, cx));
                h().h(px(row))
                    .flex_none()
                    .on_mouse_down(gpui::MouseButton::Right, move |e, window, cx| {
                        masks::choose(clip, id, cx);
                        menu(&cc, &mm, Place::At(e.position), window, cx);
                    })
                    .child(div().w(px(names)).flex_none().pl(px(margin - 8.)).pr(px(12.)).child(label))
                    .child(div().w(px(time.wide)).h_full().child(bar))
                    .into_any_element()
            })
            .collect();
        let empty = c.masks.is_empty().then(|| div().pl(px(margin)).h(px(row)).child(hint("No mask yet. Add one above.", cx)));
        let sure = self.curve(&c, chosen.as_ref(), time, curve, cx);
        let scrub = |id: &'static str, high: f32| {
            div().absolute().top_0().left(px(time.x)).w(px(time.wide)).h(px(high)).child(pointer_area(id, CursorStyle::Arrow, move |track, _, cx| {
                if let Track::Down(p) | Track::Move(p) | Track::Up(p) = track {
                    seek(time.start + time.back(f32::from(p.pos.x - p.bounds.left())), cx);
                }
            }))
        };
        root.child(h().h(px(ruler)).flex_none().child(div().w(px(names)).flex_none()).child(scale.w(px(time.wide)).h_full()))
            .child(h().h(px(frames)).flex_none().child(name("Frames of the clip")).child(div().w(px(time.wide)).h_full().child(pictures)))
            .child(div().h(px(list)).mt(px(gap)).flex_none().child(scroll_area("masks").track(&self.scroller).on(t.bg).child(v().children(empty).children(rows))))
            .child(
                h().items_start()
                    .h(px(curve))
                    .mt(px(gap))
                    .flex_none()
                    .child(name(if c.masks.is_empty() { "" } else { "How sure the track is" }))
                    .child(div().w(px(time.wide)).h_full().child(sure)),
            )
            .child(scrub("scrub", ruler + frames))
            .child(self.head.clone())
    }
}

/// The playhead through all rows. It is a view of its own, so that nothing else is drawn again while the film plays.
struct PlayLine {
    room: Room,
}

impl PlayLine {
    fn new(room: Room, cx: &mut Context<Self>) -> Self {
        cx.observe(&transport(cx), |_, _, cx| {
            if masks::is_open(cx) {
                cx.notify();
            }
        })
        .detach();
        Self { room }
    }
}

impl Render for PlayLine {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *Theme::get(cx);
        let at = transport(cx).read(cx).frame;
        let clip: Option<Arc<Clip>> = masks::owner(cx).filter(|c| c.contains(at));
        let (x, w) = self.room.get();
        let line = clip.map(|c| {
            let x = x + w * (at - c.start) as f32 / c.duration.max(1) as f32;
            canvas(
                |_, _, _| {},
                move |r, _, window, _| {
                    window.paint_quad(fill(area(x - 1., 16., 2., f32::from(r.size.height) - 16. - 8.) + r.origin, t.hand));
                    window.paint_quad(fill(area(x - 5., 12., 10., 8.) + r.origin, t.hand).corner_radii(px(3.)));
                },
            )
            .size_full()
        });
        div().absolute().inset_0().children(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_on_the_ruler_never_touch() {
        for (wide, frames) in [(1286., 116), (900., 116), (900., 5), (1286., 90_000), (700., 1)] {
            let t = Time { x: 0., wide, frames, start: 4000, rate: Rate::new(25, 1) };
            let (step, names) = t.names();
            assert!(!names.is_empty() && names.len() < 14, "{wide} {frames}");
            assert!(names.windows(2).all(|n| t.at(n[1]) - t.at(n[0]) >= LABEL - 0.5 && n[1] - n[0] == step));
        }
    }

    #[test]
    fn the_note_at_the_line_keeps_clear_of_the_curve() {
        let curve = |y: f32| vec![follow::Stroke { points: (0..100).map(|i| (i as f32 * 10., y)).collect(), dashed: false, color: Default::default() }];
        assert_eq!(note_at(&curve(4.), 200., 70., 1000.), (792., 50.));
        assert_eq!(note_at(&curve(55.), 200., 70., 1000.), (792., 74.));
    }

    #[test]
    fn a_press_finds_the_frame_it_is_on() {
        let t = Time { x: 0., wide: 1160., frames: 116, start: 0, rate: Rate::new(25, 1) };
        assert_eq!((t.back(0.), t.back(15.), t.back(1159.), t.back(5000.)), (0, 1, 115, 115));
        assert!((0..116).all(|f| t.back(t.at(f) + 1.) == f));
    }
}
