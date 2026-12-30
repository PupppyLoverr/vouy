//! The timeline: a ruler, a row for each animated layer, and clips and keys on them.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, Bounds, ContentMask, Context, Hsla, MouseButton, MouseDownEvent, PathBuilder, Pixels, Point, ScrollEvent, SharedString, Window, canvas, div,
    fill, point, prelude::*, px, size,
};
use vouy_design_core::doc::motion::edit::KeyRef;
use vouy_design_core::doc::motion::{AnimProperty, ClipMode, ClipRepeat};
use vouy_design_core::doc::{Document, NodeId};
use vouy_design_core::ops::motion::{Beat, MAX_TIME, time_of};

use super::MotionCmd;
use super::panel::Num;
use crate::modes::Mode;
use crate::panels::left::layers::layer_icon;
use crate::panels::right::Prop;
use crate::shell::EDGE;
use crate::theme::{GUIDE, MARK, Theme};
use crate::ui::{self, Step, Tips};
use crate::workspace::Workspace;

pub const ROW: f32 = 26.;
const HEAD: f32 = 40.;
const RULER: f32 = 24.;
/// Room before the first and after the last moment.
const PAD: f32 = 14.;
const LOWEST: f32 = 130.;
/// How close the pointer has to be, in pixels.
const NEAR: f32 = 6.;

/// Where moments are on the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axis {
    pub left: f32,
    pub width: f32,
    pub from: f32,
    /// Pixels per millisecond.
    pub scale: f32,
}

impl Axis {
    pub fn x(&self, ms: f32) -> f32 {
        self.left + PAD + (ms - self.from) * self.scale
    }

    pub fn ms(&self, x: f32) -> f32 {
        (x - self.left - PAD) / self.scale + self.from
    }

    /// The distance of the lines with a number on them.
    pub fn step(&self) -> u32 {
        const STEPS: [u32; 14] = [10, 20, 50, 100, 200, 500, 1000, 2000, 5000, 10_000, 20_000, 60_000, 120_000, 300_000];
        STEPS.into_iter().find(|s| *s as f32 * self.scale >= 56.).unwrap_or(600_000)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Line {
    Layer(NodeId),
    Clip(NodeId, u32),
    Track(NodeId, AnimProperty),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    /// `round` is the length of one round of a clip that repeats.
    Bar {
        from: u32,
        to: u32,
        round: Option<u32>,
        endless: bool,
    },
    Key(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub row: usize,
    pub mark: Mark,
    pub beats: Vec<Beat>,
    pub hidden: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Body,
    Start,
    End,
}

pub fn lines(doc: &Document, layers: &[NodeId], open: impl Fn(NodeId) -> bool) -> Vec<Line> {
    let mut out = Vec::new();
    for id in layers {
        out.push(Line::Layer(*id));
        let Some(n) = doc.get(*id).filter(|_| open(*id)) else { continue };
        out.extend(n.motion.clips.iter().map(|c| Line::Clip(*id, c.id)));
        out.extend(n.motion.tracks.iter().map(|t| Line::Track(*id, t.property)));
    }
    out
}

/// What lies on the rows. A row of a layer sums up everything in it.
pub fn spots(doc: &Document, lines: &[Line], length: u32) -> Vec<Spot> {
    let mut out: Vec<Spot> = Vec::new();
    for (row, line) in lines.iter().enumerate() {
        let start = out.len();
        let (id, clip, track) = match *line {
            Line::Layer(id) => (id, None, None),
            Line::Clip(id, c) => (id, Some(c), None),
            Line::Track(id, p) => (id, None, Some(p)),
        };
        let Some(n) = doc.get(id) else { continue };
        let all = matches!(line, Line::Layer(_));
        for c in n.motion.clips.iter().filter(|c| all || clip == Some(c.id)) {
            let endless = c.repeat == ClipRepeat::Infinite;
            let round = (c.repeat != ClipRepeat::Once).then_some(c.duration_ms);
            let mark = Mark::Bar { from: c.delay_ms, to: c.end_ms(length), round, endless };
            put(&mut out, start, Spot { row, mark, beats: vec![Beat::Clip(id, c.id)], hidden: !c.visible });
        }
        for t in n.motion.tracks.iter().filter(|t| all || track == Some(t.property)) {
            for k in &t.keys {
                let beats = vec![Beat::Key(KeyRef::new(id, t.property, k.time_ms))];
                put(&mut out, start, Spot { row, mark: Mark::Key(k.time_ms), beats, hidden: !t.visible });
            }
        }
    }
    out
}

/// Things at the same place of a row are one mark.
fn put(all: &mut Vec<Spot>, start: usize, new: Spot) {
    match all[start..].iter_mut().find(|s| s.mark == new.mark) {
        Some(same) => {
            same.beats.extend(new.beats);
            same.hidden &= new.hidden;
        }
        None => all.push(new),
    }
}

/// The mark under a place, keys before clips.
pub fn spot_at(all: &[Spot], axis: &Axis, x: f32, y: f32) -> Option<(usize, Part)> {
    if y < 0. {
        return None;
    }
    let row = (y / ROW) as usize;
    let near = |s: &Spot| match s.mark {
        Mark::Key(t) => (axis.x(t as f32) - x).abs() <= NEAR + 1.,
        Mark::Bar { from, to, .. } => (axis.x(from as f32) - 2. ..=axis.x(to as f32) + 2.).contains(&x),
    };
    let found = all.iter().enumerate().filter(|(_, s)| s.row == row && near(s));
    let (i, s) = found.min_by_key(|(_, s)| match s.mark {
        Mark::Key(t) => (axis.x(t as f32) - x).abs() as u32,
        Mark::Bar { from, to, .. } => 1000 + (to - from),
    })?;
    let Mark::Bar { from, to, endless, .. } = s.mark else { return Some((i, Part::Body)) };
    let (a, b) = (axis.x(from as f32), axis.x(to as f32));
    let part = match () {
        () if endless || b - a < 24. => Part::Body,
        () if x - a < NEAR => Part::Start,
        () if b - x < NEAR => Part::End,
        () => Part::Body,
    };
    Some((i, part))
}

/// The nearest moment to hold on to within `reach`, or `ms` itself.
fn snapped(ms: f32, to: &[f32], reach: f32) -> Option<f32> {
    to.iter().copied().filter(|t| (t - ms).abs() <= reach).min_by(|a, b| (a - ms).abs().total_cmp(&(b - ms).abs()))
}

fn seconds(ms: f32) -> String {
    format!("{:.2}", ms / 1000.)
}

fn tick(ms: u32, step: u32) -> String {
    if step >= 1000 {
        format!("{}s", ms / 1000)
    } else if step >= 100 {
        format!("{:.1}s", ms as f32 / 1000.)
    } else {
        format!("{ms}")
    }
}

impl Workspace {
    fn timeline_shows(&self) -> bool {
        self.mode == Mode::Animate && !self.home && !self.preview
    }

    /// How much of the canvas the timeline covers, from the bottom.
    pub fn timeline_height(&self) -> f32 {
        if !self.timeline_shows() {
            return 0.;
        }
        let most = (self.area_size().y * 0.55 - 40.).max(LOWEST);
        self.motion.height.clamp(LOWEST, most)
    }

    fn names_width(&self) -> f32 {
        if self.island().w < 560. { 118. } else { 184. }
    }

    pub fn axis(&self) -> Axis {
        let (island, names) = (self.island(), self.names_width());
        let width = (island.w - names).max(60.);
        let length = self.ed.timeline().duration_ms.max(1) as f32;
        let fit = (width - 2. * PAD) / length;
        let scale = self.motion.scale.unwrap_or(fit);
        let room = (width - 2. * PAD) / scale;
        Axis { left: island.x + names, width, from: self.motion.from.clamp(0., (length - room).max(0.)), scale }
    }

    /// Animated layers as the layer list has them, the front one first.
    pub fn timeline_lines(&self) -> Vec<Line> {
        let mut ids = self.ed.animated();
        ids.reverse();
        lines(&self.ed.doc, &ids, |id| self.motion.open.contains(&id))
    }

    pub fn timeline_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.timeline_shows() {
            return None;
        }
        self.check_picked();
        let t = Theme::get(cx);
        let (island, high) = (self.island(), self.timeline_height());
        let rows = self.timeline_lines();
        let body = if rows.is_empty() { self.no_animation(cx) } else { self.timeline_rows(rows, high - HEAD - RULER, cx) };
        let grip = div()
            .id("timeline-grip")
            .debug_selector(|| "timeline-grip".into())
            .absolute()
            .top(px(-3.))
            .left_0()
            .right_0()
            .h(px(7.))
            .cursor_row_resize()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.pull(e.position, move |this, pull, step, cx| {
                        this.motion.height = if step == Step::Cancel { high } else { high - f32::from(pull.at.y - pull.from.y) };
                        cx.notify();
                    });
                }),
            );
        let head = self.timeline_head(island.w, window, cx);
        let ruler = self.time_ruler(cx);
        let layer = div()
            .id("timeline")
            .debug_selector(|| "timeline".into())
            .absolute()
            .left(px(island.x))
            .bottom(px(EDGE))
            .w(px(island.w))
            .h(px(high))
            .occlude()
            .flex()
            .flex_col()
            .bg(t.panel)
            .border_1()
            .border_color(t.ring)
            .rounded_b(px(12.))
            .child(head)
            .child(ruler)
            .child(body)
            .child(grip);
        Some(layer.into_any_element())
    }

    fn timeline_head(&mut self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let settings = self.ed.timeline();
        let shown = self.motion.at.unwrap_or(0.);
        let (plays, record) = (self.plays(), self.motion.record);
        let any = !self.ed.animated().is_empty();
        let play = ui::tool("play", if plays { "pause" } else { "play" }, false, true, cx)
            .debug_selector(|| "play".into())
            .tip(if plays { "Pause (Space)" } else { "Play (Space)" })
            .on_click(cx.listener(|this, _, _, cx| this.toggle_play(cx)));
        let rest = ui::tool("rest", "rest", self.motion.at.is_none(), true, cx)
            .debug_selector(|| "rest".into())
            .tip("Show the design as it rests (Esc)")
            .on_click(cx.listener(|this, _, _, cx| this.stand_at(None, cx)));
        let looping = ui::tool("loop", "loop", settings.looping, true, cx).debug_selector(|| "loop".into()).tip("Play over and over").on_click(cx.listener(
            move |this, _, _, cx| {
                let t = this.ed.timeline();
                let done = this.ed.set_timeline(t.duration_ms, t.fps, !t.looping);
                this.check(done, cx);
                if this.plays() {
                    let at = this.motion.at.unwrap_or(0.);
                    this.play_from(at, Some(at), cx);
                }
            },
        ));
        let red = Hsla { a: if record { 1. } else { 0. }, ..GUIDE };
        let recorder = ui::tool("record", "record", false, true, cx)
            .debug_selector(|| "record".into())
            .when(record, |d| d.child(div().absolute().size(px(6.)).rounded_full().bg(red)))
            .tip(if record {
                "Changes at a moment become keyframes. Turn off to change the design"
            } else {
                "Changes at a moment change the design. Turn on to make keyframes"
            })
            .on_click(cx.listener(|this, _, _, cx| this.run_motion(MotionCmd::Record, cx)));
        let snap = ui::tool("time-snap", "magnet", self.motion.snap, true, cx)
            .debug_selector(|| "time-snap".into())
            .tip("Snap to keys, clips and the playhead")
            .on_click(cx.listener(|this, _, _, cx| {
                this.motion.snap = !this.motion.snap;
                cx.notify();
            }));
        let clock = div()
            .debug_selector(|| "clock".into())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .text_size(px(12.5))
            .font_features(gpui::FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)])))
            .child(div().text_color(if self.motion.at.is_some() { t.text } else { t.faint }).child(seconds(shown)))
            .child(div().text_color(t.faint).child("of"));
        let length = div().w(px(76.)).flex().flex_none().child(self.num(Prop::Motion(Num::Length), "", "Length of the timeline in seconds", window, cx));
        let wide = width >= 520.;
        let axis = self.axis();
        let fit = (axis.width - 2. * PAD) / settings.duration_ms.max(1) as f32;
        let depth = (axis.scale / fit).max(1.).log2() / 6.;
        let zoom = ui::slider("time-zoom", Some(depth), 0. ..=1., 0., move |this, v, cx| this.zoom_time(fit * (v * 6.).exp2(), None, cx), cx)
            .aria_label("Zoom of the timeline");
        div()
            .h(px(HEAD))
            .px(px(8.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .child(rest)
            .child(play)
            .child(looping)
            .child(recorder)
            .child(div().w(px(6.)).flex_none())
            .child(clock)
            .child(length)
            .child(div().flex_1())
            .when(any && self.ed.selection().len() == 1, |d| {
                let key = ui::tool("key-here", "key-add", false, true, cx)
                    .debug_selector(|| "key-here".into())
                    .tip("Set a keyframe for the place of the layer")
                    .on_click(cx.listener(|this, _, _, cx| this.run_motion(MotionCmd::Key, cx)));
                d.child(key)
            })
            .child(snap)
            .when(wide, |d| d.child(div().w(px(96.)).flex().flex_none().child(zoom)))
            .into_any_element()
    }

    pub fn zoom_time(&mut self, scale: f32, around: Option<f32>, cx: &mut Context<Self>) {
        let axis = self.axis();
        let length = self.ed.timeline().duration_ms.max(1) as f32;
        let fit = (axis.width - 2. * PAD) / length;
        let x =
            around.unwrap_or_else(|| self.motion.at.map(|t| axis.x(t)).filter(|x| *x > axis.left && *x < axis.left + axis.width).unwrap_or(axis.left + PAD));
        let held = axis.ms(x);
        let scale = scale.clamp(fit, (fit * 64.).max(2.));
        self.motion.scale = (scale > fit * 1.01).then_some(scale);
        self.motion.from = (held - (x - axis.left - PAD) / scale).max(0.);
        cx.notify();
    }

    fn time_wheel(&mut self, e: &ScrollEvent, cx: &mut Context<Self>) {
        let d = e.delta.pixel_delta(px(20.));
        let (x, y) = (f32::from(d.x), f32::from(d.y));
        let axis = self.axis();
        if ui::secondary(&e.modifiers) || e.modifiers.control {
            self.zoom_time(axis.scale * (y * 0.01).clamp(-0.6, 0.6).exp(), Some(f32::from(e.position.x)), cx);
        } else if x != 0. || e.modifiers.shift {
            self.motion.from = (axis.from - if x != 0. { x } else { y } / axis.scale).max(0.);
            cx.notify();
        } else {
            return;
        }
        cx.stop_propagation();
    }

    fn time_ruler(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let axis = self.axis();
        let length = self.ed.timeline().duration_ms;
        let (step, end) = (axis.step(), axis.ms(axis.left + axis.width));
        let first = (axis.from.max(0.) as u32 / step) * step;
        let labels = (0..64)
            .map(|i| first + i * step)
            .take_while(|ms| *ms as f32 <= end && *ms <= length && axis.x(*ms as f32) + 28. <= axis.left + axis.width)
            .map(|ms| {
                let x = axis.x(ms as f32) - axis.left;
                div().absolute().top(px(3.)).left(px(x + 4.)).text_size(px(10.5)).text_color(t.faint).child(tick(ms, step))
            });
        let labels: Vec<_> = labels.collect();
        let head = self.motion.at;
        let paint = canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                let minor = (step / 5).max(1);
                let mut ms = first;
                while ms as f32 <= end && ms <= length {
                    let x = b.left() + px(axis.x(ms as f32) - axis.left);
                    let tall = if ms.is_multiple_of(step) { px(9.) } else { px(4.) };
                    window.paint_quad(fill(Bounds::new(point(x, b.bottom() - tall), size(px(1.), tall)), t.line_strong));
                    ms += minor;
                }
                if let Some(at) = head {
                    let x = b.left() + px(axis.x(at) - axis.left);
                    window.paint_quad(fill(Bounds::new(point(x - px(5.), b.bottom() - px(12.)), size(px(11.), px(12.))), MARK).corner_radii(px(3.)));
                }
            },
        );
        let track = div()
            .id("time-ruler")
            .debug_selector(|| "time-ruler".into())
            .relative()
            .flex_1()
            .h_full()
            .overflow_hidden()
            .cursor_pointer()
            .child(paint.absolute().size_full())
            .children(labels)
            .on_scroll(cx.listener(|this, e, _, cx| this.time_wheel(e, cx)))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, window, cx| this.scrub_time(e, window, cx)));
        div()
            .h(px(RULER))
            .flex()
            .flex_none()
            .border_t_1()
            .border_b_1()
            .border_color(t.ring)
            .child(div().w(px(self.names_width())).flex_none().h_full().border_r_1().border_color(t.ring))
            .child(track)
            .into_any_element()
    }

    /// Follows the pointer with the playhead.
    fn scrub_time(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.settle(cx);
        window.focus(&self.focus, cx);
        let before = self.motion.at;
        let holds: Vec<f32> = self.times(&[]);
        let to = move |this: &mut Self, x: Pixels, keys: bool, cx: &mut Context<Self>| {
            let axis = this.axis();
            let ms = axis.ms(f32::from(x)).max(0.);
            let held = snapped(ms, &holds, NEAR / axis.scale).filter(|_| this.motion.snap && !keys);
            this.stand_at(Some(held.unwrap_or(ms)), cx);
        };
        to(self, e.position.x, e.modifiers.alt, cx);
        self.pull(e.position, move |this, pull, step, cx| match step {
            Step::Move => to(this, pull.at.x, pull.fine, cx),
            Step::Cancel => this.stand_at(before, cx),
            Step::Drop => {}
        });
    }

    /// The moments that others hold on to.
    fn times(&self, without: &[Beat]) -> Vec<f32> {
        let length = self.ed.timeline().duration_ms;
        let all = spots(&self.ed.doc, &self.timeline_lines(), length);
        let mut out = vec![0., length as f32];
        for s in all.iter().filter(|s| !s.beats.iter().any(|b| without.contains(b))) {
            match s.mark {
                Mark::Key(t) => out.push(t as f32),
                Mark::Bar { from, to, .. } => out.extend([from as f32, to as f32]),
            }
        }
        out
    }

    fn no_animation(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let some = !self.ed.editable_selection().is_empty();
        let empty = self.ed.page_node().children.is_empty();
        let text = match (empty, some) {
            (true, _) => "Draw something first, then bring it to life here.",
            (_, true) => "Choose an animation at the right, or start with this one.",
            _ => "Select a layer and choose an animation at the right, or start with this one.",
        };
        let label = if some { "Let the selection rise in" } else { "Let the page rise in" };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .px(px(16.))
            .text_center()
            .child(div().text_size(px(12.5)).text_color(t.muted).child(text))
            .when(!empty, |d| {
                d.child(
                    ui::button("first-animation", label, true, cx)
                        .debug_selector(|| "first-animation".into())
                        .on_click(cx.listener(|this, _, _, cx| this.first_animation(cx))),
                )
            })
            .into_any_element()
    }

    fn timeline_rows(&mut self, lines: Vec<Line>, room: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let names: Vec<AnyElement> = lines.iter().enumerate().map(|(i, l)| self.line_name(i, *l, cx)).collect();
        let high = (lines.len() as f32 * ROW).max(room - 2.);
        let tracks = self.tracks(lines, high, cx);
        let rows = div()
            .flex()
            .h(px(high))
            .flex_none()
            .child(div().w(px(self.names_width())).flex_none().flex().flex_col().border_r_1().border_color(t.ring).children(names))
            .child(tracks);
        let handle = self.motion.scroll.clone();
        div()
            .flex_1()
            .min_h_0()
            .relative()
            .child(ui::scrolls(div().id("timeline-rows"), &handle).size_full().flex().flex_col().child(rows))
            .child(ui::scroll_bar(&handle, cx))
            .into_any_element()
    }

    fn line_name(&mut self, i: usize, line: Line, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let (Line::Layer(id) | Line::Clip(id, _) | Line::Track(id, _)) = line;
        let Some(n) = self.ed.doc.get(id) else { return div().h(px(ROW)).into_any_element() };
        let (label, icon, visible) = match line {
            Line::Layer(_) => (n.name.clone(), layer_icon(n), true),
            Line::Clip(_, c) => match n.motion.clip(c) {
                Some(c) if c.mode == ClipMode::Custom => (c.kind.name().to_string(), "", c.visible),
                Some(c) => (c.mode.label(c.kind), "", c.visible),
                None => (String::new(), "", true),
            },
            Line::Track(_, p) => (p.name().to_string(), "", n.motion.track(p).is_some_and(|t| t.visible)),
        };
        let on = self.ed.is_selected(id);
        let open = self.motion.open.contains(&id);
        let layer = matches!(line, Line::Layer(_));
        let fold = layer.then(|| {
            ui::tool(("fold", i), if open { "chevron-down" } else { "chevron-right" }, false, true, cx)
                .size(px(18.))
                .debug_selector(move || format!("time-fold-{i}"))
                .tip(if open { "Fold" } else { "Show every animation of the layer" })
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if !this.motion.open.remove(&id) {
                        this.motion.open.insert(id);
                    }
                    cx.notify();
                }))
        });
        let eye = (!layer).then(|| {
            ui::tool(("time-eye", i), if visible { "eye" } else { "eye-off" }, false, true, cx)
                .size(px(20.))
                .debug_selector(move || format!("time-eye-{i}"))
                .tip(if visible { "Turn off" } else { "Turn on" })
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.settle(cx);
                    let done = match line {
                        Line::Clip(id, c) => this.ed.show_clip(id, c, !visible),
                        Line::Track(id, p) => this.ed.show_track(id, p, !visible),
                        Line::Layer(_) => Ok(()),
                    };
                    this.check(done, cx);
                }))
        });
        ui::picked_row(("time-row", i), on && layer, on && !layer, cx)
            .debug_selector(move || format!("time-row-{i}"))
            .aria_label(SharedString::from(label.clone()))
            .h(px(ROW))
            .rounded_none()
            .gap(px(4.))
            .pl(px(if layer { 4. } else { 28. }))
            .when(!layer, |d| d.text_size(px(12.5)).text_color(if visible { t.muted } else { t.faint }))
            .children(fold)
            .when(!icon.is_empty(), |d| d.child(ui::icon(icon, 12., if on { t.text } else { t.muted })))
            .child(div().flex_1().min_w_0().truncate().child(label))
            .children(eye)
            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                this.settle(cx);
                if e.modifiers().shift {
                    this.ed.toggle_selected(id);
                } else {
                    this.ed.select([id]);
                }
                this.motion.picked = this.beats_of(line);
                cx.notify();
            }))
            .into_any_element()
    }

    fn beats_of(&self, line: Line) -> Vec<Beat> {
        if matches!(line, Line::Layer(_)) {
            return Vec::new();
        }
        spots(&self.ed.doc, &[line], self.ed.timeline().duration_ms).into_iter().flat_map(|s| s.beats).collect()
    }

    fn tracks(&mut self, lines: Vec<Line>, high: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let axis = self.axis();
        let length = self.ed.timeline().duration_ms;
        let all = spots(&self.ed.doc, &lines, length);
        let picked: Vec<bool> = all.iter().map(|s| s.beats.iter().any(|b| self.motion.picked.contains(b))).collect();
        let (head, band) = (self.motion.at, self.motion.band);
        let area: Rc<Cell<Bounds<Pixels>>> = Rc::default();
        let measured = area.clone();
        let count = lines.len();
        let layers: Vec<bool> = lines.iter().map(|l| matches!(l, Line::Layer(_))).collect();
        let paint = canvas(
            move |b, _, _| measured.set(b),
            move |b, _, window, _| {
                let mask = b.intersect(&window.content_mask().bounds);
                window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
                    let x = |ms: f32| b.left() + px(axis.x(ms) - axis.left);
                    let past = x(length as f32);
                    if past < b.right() {
                        window.paint_quad(fill(Bounds::from_corners(point(past, b.top()), b.bottom_right()), t.field));
                    }
                    for i in 1..=count {
                        let y = b.top() + px(i as f32 * ROW);
                        window.paint_quad(fill(Bounds::new(point(b.left(), y), size(b.size.width, px(1.))), t.ring.opacity(0.5)));
                    }
                    for (s, on) in all.iter().zip(&picked) {
                        let mid = b.top() + px((s.row as f32 + 0.5) * ROW);
                        if mid + px(ROW) < mask.top() || mid - px(ROW) > mask.bottom() {
                            continue;
                        }
                        paint_spot(s, *on, layers[s.row], mid, &x, &t, window);
                    }
                    if let Some(at) = head {
                        window.paint_quad(fill(Bounds::new(point(x(at), b.top()), size(px(1.), b.size.height)), MARK));
                    }
                    if let Some((p, q)) = band {
                        let area = Bounds::from_corners(point(p.x.min(q.x), p.y.min(q.y)), point(p.x.max(q.x), p.y.max(q.y)));
                        window.paint_quad(fill(area, MARK.opacity(0.12)).border_widths(px(1.)).border_color(MARK.opacity(0.7)));
                    }
                });
            },
        );
        div()
            .id("tracks")
            .debug_selector(|| "tracks".into())
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(high))
            .child(paint.absolute().size_full())
            .on_scroll(cx.listener(|this, e, _, cx| this.time_wheel(e, cx)))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, window, cx| this.track_down(e, area.get(), window, cx)))
            .into_any_element()
    }

    fn track_down(&mut self, e: &MouseDownEvent, area: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.settle(cx);
        window.focus(&self.focus, cx);
        if self.plays() {
            self.toggle_play(cx);
        }
        let (lines, axis) = (self.timeline_lines(), self.axis());
        let all = spots(&self.ed.doc, &lines, self.ed.timeline().duration_ms);
        let (x, y) = (f32::from(e.position.x), f32::from(e.position.y - area.top()));
        let Some((i, part)) = spot_at(&all, &axis, x, y) else {
            if e.click_count == 2
                && let Some(Line::Track(id, p)) = lines.get((y.max(0.) / ROW) as usize).copied()
            {
                let at = self.on_frame(axis.ms(x).max(0.));
                self.ed.select([id]);
                let done = self.ed.set_key(id, p, at as u32, None, None);
                if self.check(done, cx).is_some() {
                    self.stand_at(Some(at), cx);
                    self.motion.picked = vec![Beat::Key(KeyRef::new(id, p, at as u32))];
                }
                return;
            }
            return self.drag_band(e, area, cx);
        };
        let spot = all[i].clone();
        let held = spot.beats.iter().all(|b| self.motion.picked.contains(b));
        if e.modifiers.shift {
            match held {
                true => self.motion.picked.retain(|b| !spot.beats.contains(b)),
                false => self.motion.picked.extend(spot.beats.iter().filter(|b| !self.motion.picked.contains(b)).copied().collect::<Vec<_>>()),
            }
        } else if !held {
            self.motion.picked = spot.beats.clone();
        }
        let mut layers: Vec<NodeId> = self.motion.picked.iter().map(Beat::node).collect();
        layers.dedup();
        self.ed.select(layers);
        cx.notify();
        if e.modifiers.shift {
            return;
        }
        match (part, spot.mark) {
            (Part::Start, Mark::Bar { from, to, .. }) => self.drag_edge(e.position, spot.beats, to, from, cx),
            (Part::End, Mark::Bar { from, to, .. }) => self.drag_edge(e.position, spot.beats, from, to, cx),
            (_, mark) => self.drag_beats(e.position, mark, spot.beats, cx),
        }
    }

    /// Moves the selection. A press without a drag shows the moment of a key.
    fn drag_beats(&mut self, at: Point<Pixels>, mark: Mark, own: Vec<Beat>, cx: &mut Context<Self>) {
        let held = self.motion.picked.clone();
        let holds = self.times(&held).into_iter().chain(self.motion.at).collect::<Vec<_>>();
        let ends: Vec<f32> = match mark {
            Mark::Key(t) => vec![t as f32],
            Mark::Bar { from, to, endless, .. } => [from as f32].into_iter().chain((!endless).then_some(to as f32)).collect(),
        };
        let first = held.iter().filter_map(|b| time_of(&self.ed.doc, *b)).min().unwrap_or(0) as f32;
        let last = held.iter().filter_map(|b| time_of(&self.ed.doc, *b)).max().unwrap_or(0) as f32;
        let most = self.ed.timeline().duration_ms as f32;
        cx.notify();
        self.pull(at, move |this, pull, step, cx| match step {
            Step::Move => {
                let scale = this.axis().scale;
                let by = f32::from(pull.at.x - pull.from.x) / scale;
                let free = this.motion.snap && !pull.fine;
                let near = ends.iter().filter_map(|e| Some(snapped(e + by, &holds, NEAR / scale)? - (e + by))).min_by(|a, b| a.abs().total_cmp(&b.abs()));
                let by = match near.filter(|_| free) {
                    Some(d) => by + d,
                    None => this.on_frame(ends[0] + by) - ends[0],
                };
                this.move_held(&held, by.clamp(-first, (most - last).max(0.)).round() as i64, cx);
            }
            Step::Drop if !pull.moved => {
                this.motion.picked = if held.len() > own.len() { own.clone() } else { held.clone() };
                if let Mark::Key(t) = mark {
                    this.stand_at(Some(t as f32), cx);
                }
            }
            step => this.drop_held(&held, step),
        });
    }

    /// Makes clips longer or shorter. The other end stays where it is.
    fn drag_edge(&mut self, at: Point<Pixels>, beats: Vec<Beat>, fixed: u32, edge: u32, _: &mut Context<Self>) {
        let holds = self.times(&beats).into_iter().chain(self.motion.at).collect::<Vec<_>>();
        self.pull(at, move |this, pull, step, cx| match step {
            Step::Move => {
                let scale = this.axis().scale;
                let to = edge as f32 + f32::from(pull.at.x - pull.from.x) / scale;
                let held = snapped(to, &holds, NEAR / scale).filter(|_| this.motion.snap && !pull.fine);
                let to = held.unwrap_or_else(|| this.on_frame(to)).clamp(0., MAX_TIME as f32);
                let (was, new) = (edge as f32 - fixed as f32, to - fixed as f32);
                let factor = (new / was).clamp((10. / was.abs()).clamp(0.01, 1.), 100.);
                let done = this.ed.stretch_beats(&beats, fixed, factor, true);
                this.check(done, cx);
            }
            step => this.drop_held(&beats, step),
        });
    }

    fn drag_band(&mut self, e: &MouseDownEvent, area: Bounds<Pixels>, cx: &mut Context<Self>) {
        let keep = if e.modifiers.shift { self.motion.picked.clone() } else { Vec::new() };
        let before = std::mem::replace(&mut self.motion.picked, keep.clone());
        cx.notify();
        self.pull(e.position, move |this, pull, step, cx| {
            this.motion.band = (step == Step::Move).then_some((pull.from, pull.at));
            match step {
                Step::Cancel => this.motion.picked = before.clone(),
                Step::Move => {
                    let axis = this.axis();
                    let span = |a: Pixels, b: Pixels| (f32::from(a.min(b)), f32::from(a.max(b)));
                    let (x0, x1) = span(pull.from.x, pull.at.x);
                    let (y0, y1) = span(pull.from.y - area.top(), pull.at.y - area.top());
                    let all = spots(&this.ed.doc, &this.timeline_lines(), this.ed.timeline().duration_ms);
                    let mut picked = keep.clone();
                    for s in &all {
                        let mid = (s.row as f32 + 0.5) * ROW;
                        let (a, b) = match s.mark {
                            Mark::Key(t) => (t, t),
                            Mark::Bar { from, to, .. } => (from, to),
                        };
                        if mid >= y0 - ROW / 2. && mid <= y1 + ROW / 2. && axis.x(b as f32) >= x0 && axis.x(a as f32) <= x1 {
                            picked.extend(s.beats.iter().filter(|b| !keep.contains(b)));
                        }
                    }
                    picked.sort_unstable();
                    picked.dedup();
                    this.motion.picked = picked;
                }
                Step::Drop => {}
            }
            cx.notify();
        });
    }
}

fn paint_spot(s: &Spot, on: bool, layer: bool, mid: Pixels, x: &impl Fn(f32) -> Pixels, t: &Theme, window: &mut Window) {
    let dim = if s.hidden { 0.35 } else { 1. };
    match s.mark {
        Mark::Bar { from, to, round, endless } => {
            let high = px(if layer { 16. } else { 12. });
            let (a, b) = (x(from as f32), x(to as f32).max(x(from as f32) + px(4.)));
            let area = Bounds::from_corners(point(a, mid - high / 2.), point(b, mid + high / 2.));
            let ink = if on { MARK } else { t.muted };
            let quad = fill(area, ink.opacity(if on { 0.38 } else { 0.24 } * dim)).corner_radii(px(5.));
            window.paint_quad(quad.border_widths(px(1.)).border_color(ink.opacity(if on { 1. } else { 0.45 } * dim)));
            if let Some(round) = round.filter(|r| *r > 0) {
                let mut at = from.saturating_add(round);
                while at < to && x(at as f32) - x(at.saturating_sub(round) as f32) > px(4.) {
                    window.paint_quad(fill(Bounds::new(point(x(at as f32), mid - high / 4.), size(px(1.), high / 2.)), ink.opacity(0.6 * dim)));
                    at = at.saturating_add(round);
                }
            }
            if !endless && b - a >= px(24.) {
                for edge in [a + px(4.), b - px(5.)] {
                    window.paint_quad(fill(Bounds::new(point(edge, mid - high / 4.), size(px(1.), high / 2.)), ink.opacity(0.9 * dim)));
                }
            }
        }
        Mark::Key(at) => {
            let (c, r) = (point(x(at as f32), mid), px(if layer { 4.5 } else { 5.5 }));
            for (r, ink) in [(r + px(1.5), t.panel), (r, if on { MARK } else { t.soft })] {
                let mut path = PathBuilder::fill();
                path.move_to(point(c.x, c.y - r));
                path.line_to(point(c.x + r, c.y));
                path.line_to(point(c.x, c.y + r));
                path.line_to(point(c.x - r, c.y));
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, ink.opacity(dim));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moments_and_places_agree() {
        let axis = Axis { left: 200., width: 600., from: 250., scale: 0.4 };
        for ms in [0., 250., 1000.] {
            assert!((axis.ms(axis.x(ms)) - ms).abs() < 0.01);
        }
        assert_eq!(axis.x(250.), 200. + PAD);
        assert_eq!(axis.step(), 200);
        assert_eq!((tick(400, 200), tick(3000, 1000), tick(20, 20)), ("0.4s".into(), "3s".into(), "20".into()));
        assert_eq!(snapped(104., &[0., 100., 107.], 5.), Some(107.));
        assert_eq!(snapped(50., &[0., 100.], 5.), None);
    }
}
