//! The right panel of the Animate mode: what is selected on the timeline, ready animations and the values of the layer.

use gpui::{AnyElement, Context, SharedString, Window, div, prelude::*, px};
use vouy_design_core::doc::motion::edit::KeyRef;
use vouy_design_core::doc::motion::{AnimProperty as P, AnimValue, Clip, ClipDirection, ClipKind, ClipMode, ClipRepeat, Ease, base_value, value_at};
use vouy_design_core::doc::{Node, NodeId, Paint, PaintKind, Vec2};
use vouy_design_core::ops::motion::{Beat, time_of};

use super::{MotionCmd, Workspace};
use crate::overlays::picker::Target;
use crate::panels::right::{Choice, Common, Prop, paints};
use crate::theme::Theme;
use crate::ui::{self, Tips, row, section};

/// The numbers of this panel. They go through the same fields and sliders as those of the Design tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Num {
    Length,
    /// Of the selected clips or keys.
    Start,
    Duration,
    Amount,
    Times,
    Bounce,
    /// Of the layer at the moment that is shown.
    ScaleX,
    ScaleY,
}

impl Num {
    pub fn unit(self) -> &'static str {
        match self {
            Num::Length => "s",
            Num::Start | Num::Duration => "ms",
            Num::Bounce | Num::ScaleX | Num::ScaleY => "%",
            Num::Amount | Num::Times => "",
        }
    }
}

/// The lists of this panel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pick {
    Ease,
    Way,
    Speed,
}

const SPEEDS: [u32; 5] = [24, 25, 30, 60, 120];

fn factor(kind: ClipKind) -> f32 {
    if kind == ClipKind::Position || kind == ClipKind::Rotation { 1. } else { 100. }
}

fn same<T: PartialEq>(mut all: impl Iterator<Item = T>) -> Option<T> {
    let first = all.next()?;
    all.all(|v| v == first).then_some(first)
}

fn common<T: PartialEq>(all: impl Iterator<Item = T>) -> Common<T> {
    let mut all = all.peekable();
    if all.peek().is_none() {
        return Common::None;
    }
    same(all).map_or(Common::Mixed, Common::One)
}

impl Workspace {
    fn picked_clips(&self) -> Vec<(NodeId, Clip)> {
        let of = |b: &Beat| match b {
            Beat::Clip(id, c) => Some((*id, self.ed.doc.get(*id)?.motion.clip(*c)?.clone())),
            Beat::Key(_) => None,
        };
        self.motion.picked.iter().filter_map(of).collect()
    }

    fn picked_keys(&self) -> Vec<(KeyRef, Ease)> {
        let of = |b: &Beat| match b {
            Beat::Key(k) => Some((*k, self.ed.doc.get(k.node)?.motion.track(k.property)?.key_at(k.time_ms)?.easing)),
            Beat::Clip(..) => None,
        };
        self.motion.picked.iter().filter_map(of).collect()
    }

    fn picked_ease(&self) -> Common<Ease> {
        common(self.picked_clips().into_iter().map(|c| c.1.easing).chain(self.picked_keys().into_iter().map(|k| k.1)))
    }

    fn first_start(&self) -> Option<u32> {
        self.motion.picked.iter().filter_map(|b| time_of(&self.ed.doc, *b)).min()
    }

    pub fn read_motion(&self, num: Num) -> Common<f32> {
        let clips = || self.picked_clips().into_iter().map(|c| c.1);
        let scale = |f: fn(Vec2) -> f32| {
            // The design as it rests has its own size.
            let shown = |n: &Node| self.motion.at.and_then(|t| value_at(n, P::Scale, t)).and_then(|v| v.vec2());
            self.common(|n| Some(shown(n).map_or(100., |v| (f(v) * 1000.).round() / 10.)))
        };
        match num {
            Num::Length => Common::One(self.ed.timeline().duration_ms as f32 / 1000.),
            Num::Start => self.first_start().map_or(Common::None, |t| Common::One(t as f32)),
            Num::Duration => common(clips().map(|c| c.duration_ms as f32)),
            Num::Amount => common(clips().map(|c| (c.amount * factor(c.kind) * 100.).round() / 100.)),
            Num::Times => common(clips().filter_map(|c| if let ClipRepeat::Times(n) = c.repeat { Some(n as f32) } else { None })),
            Num::Bounce => match self.picked_ease() {
                Common::One(e) => e.bounce().map_or(Common::None, |b| Common::One(b * 100.)),
                Common::Mixed => Common::Mixed,
                Common::None => Common::None,
            },
            Num::ScaleX => scale(|v| v.x),
            Num::ScaleY => scale(|v| v.y),
        }
    }

    /// Changes a number live, starting from what it was before.
    pub fn write_motion(&mut self, num: Num, value: impl Fn(Option<f32>) -> f32) {
        if self.ed.is_live() && !self.motion.held.is_empty() {
            self.motion.picked = self.motion.held.clone();
        } else {
            self.motion.held = self.motion.picked.clone();
        }
        self.ed.cancel_live();
        let v = value(self.read_motion(num).one());
        let picked = self.motion.picked.clone();
        let done = match num {
            Num::Length => {
                let t = self.ed.timeline();
                self.ed.set_timeline((v * 1000.).round().clamp(10., 600_000.) as u32, t.fps, t.looping).map(|_| ())
            }
            Num::Start => {
                let first = self.first_start().unwrap_or(0);
                self.ed.move_beats(&picked, v.round() as i64 - i64::from(first), true).map(|moved| self.motion.picked = moved)
            }
            Num::Duration => self.ed.change_clips(&picked, true, |c| c.duration_ms = v.round().clamp(1., 600_000.) as u32),
            Num::Amount => self.ed.change_clips(&picked, true, |c| c.amount = v / factor(c.kind)),
            Num::Times => self.ed.change_clips(&picked, true, |c| c.repeat = ClipRepeat::Times(v.round().clamp(1., 1000.) as u32)),
            Num::Bounce => self.ed.set_easing(&picked, Ease::spring((v / 100.).clamp(-0.8, 0.9)), true),
            Num::ScaleX | Num::ScaleY => {
                let (ids, now, k) = (self.ed.editable_selection(), self.now(), v / 100.);
                // A scale only exists at a moment.
                self.motion.at = Some(now as f32);
                let set = |v: AnimValue| match v {
                    AnimValue::Vec2(old) => AnimValue::Vec2(if num == Num::ScaleX { Vec2::new(k, old.y) } else { Vec2::new(old.x, k) }),
                    v => v,
                };
                self.ed.set_keys(&ids, P::Scale, now, true, set)
            }
        };
        let _ = done;
    }

    pub fn choose_motion(&self, pick: Pick, value: impl Into<SharedString>, tip: &'static str, cx: &mut Context<Self>) -> AnyElement {
        div().flex().flex_1().min_w_0().debug_selector(|| format!("pick-{pick:?}")).child(self.choose(Choice::Motion(pick), value, tip, cx)).into_any_element()
    }

    pub fn motion_menu(&mut self, pick: Pick, cx: &mut Context<Self>) -> AnyElement {
        type Act = Box<dyn Fn(&mut Workspace, &mut Context<Workspace>)>;
        let mut rows: Vec<(String, bool, Act)> = Vec::new();
        match pick {
            Pick::Ease => {
                let now = self.picked_ease().one();
                let mut all: Vec<(&str, Ease)> = Ease::PRESETS.to_vec();
                let own = now.unwrap_or(Ease::EaseOut);
                all.push(("Custom curve", Ease::CustomBezier(own.control_points().unwrap_or([0.3, 0., 0.2, 1.]))));
                all.push(("Custom spring", Ease::spring(own.bounce().unwrap_or(0.3))));
                for (name, e) in all {
                    let on = now.is_some_and(|n| n.name() == e.name());
                    rows.push((
                        name.into(),
                        on,
                        Box::new(move |this, cx| {
                            let picked = this.motion.picked.clone();
                            let done = this.ed.set_easing(&picked, e, false);
                            this.check(done, cx);
                        }),
                    ));
                }
            }
            Pick::Way => {
                let Some((id, clip)) = self.picked_clips().into_iter().next() else { return div().into_any_element() };
                for mode in [ClipMode::In, ClipMode::Out] {
                    for d in clip.kind.directions().iter().copied().chain(clip.kind.directions().is_empty().then_some(clip.direction)) {
                        let on = (clip.mode, clip.direction) == (mode, d);
                        rows.push((
                            way(clip.kind, mode, d),
                            on,
                            Box::new(move |this, cx| {
                                let done = this.ed.change_clip(id, clip.id, false, |c| (c.mode, c.direction) = (mode, d));
                                this.check(done, cx);
                            }),
                        ));
                    }
                }
            }
            Pick::Speed => {
                let t = self.ed.timeline();
                for fps in SPEEDS {
                    rows.push((
                        format!("{fps} fps"),
                        t.fps == fps,
                        Box::new(move |this, cx| {
                            let done = this.ed.set_timeline(t.duration_ms, fps, t.looping);
                            this.check(done, cx);
                        }),
                    ));
                }
            }
        }
        let rows = rows.into_iter().enumerate().map(|(i, (name, on, act))| {
            ui::menu_row(("motion", i), name, None, on, true, cx).debug_selector(move || format!("motion-{i}")).on_click(cx.listener(move |this, _, _, cx| {
                this.menu = None;
                act(this, cx);
                cx.notify();
            }))
        });
        div().flex().flex_col().children(rows.collect::<Vec<_>>()).into_any_element()
    }

    pub fn motion_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.check_picked();
        self.seeing(|this| this.motion_sections(window, cx))
    }

    fn motion_sections(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        if !self.picked_clips().is_empty() || !self.picked_keys().is_empty() {
            out.push(self.picked_section(window, cx));
        }
        if self.ed.editable_selection().is_empty() {
            out.push(self.nothing_selected(cx));
        } else {
            let (presets, moment) = (self.preset_section(cx), self.moment_section(window, cx));
            // A keyframe is about the values of the layer.
            out.extend(if self.picked_keys().is_empty() { [presets, moment] } else { [moment, presets] });
        }
        out.push(self.play_section(cx));
        if !self.ed.animated().is_empty() || self.motion.save.watch.is_some() {
            out.push(self.save_section(cx));
        }
        out
    }

    fn nothing_selected(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let text = if self.ed.selection().is_empty() {
            "Select a layer to animate it. Shift adds more layers, which then start one by one."
        } else {
            "This layer is locked. Unlock it to animate it."
        };
        ui::empty_state("play", "Bring it to life", text, cx)
    }

    /// The settings of clips and keys.
    fn picked_section(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (clips, keys) = (self.picked_clips(), self.picked_keys());
        let title = match (clips.len(), keys.len()) {
            (0, 1) => "Keyframe",
            (0, _) => "Keyframes",
            (1, 0) => "Animation",
            (_, 0) => "Animations",
            _ => "Animations and keyframes",
        };
        let remove = ui::tool("remove-picked", "trash", false, true, cx)
            .debug_selector(|| "remove-picked".into())
            .tip("Remove (Delete)")
            .on_click(cx.listener(|this, _, _, cx| this.remove_picked(cx)));
        let mut rows = Vec::new();
        if let [(_, clip)] = &clips[..]
            && keys.is_empty()
            && clip.mode != ClipMode::Custom
        {
            let name = way(clip.kind, clip.mode, clip.direction);
            rows.push(row(vec![self.choose_motion(Pick::Way, name, "Where it comes from or goes to", cx)]));
        }
        let start = if clips.is_empty() { "Time" } else { "Start" };
        let mut times = vec![self.number_with(start, Num::Start, "When it starts, in milliseconds", window, cx)];
        if !clips.is_empty() {
            times.push(self.number_with("Length", Num::Duration, "How long one round takes, in milliseconds", window, cx));
        }
        if let [(_, clip)] = &clips[..]
            && clip.mode != ClipMode::Custom
        {
            let (label, tip) = match clip.kind {
                ClipKind::Position => ("Distance", "How far it moves"),
                ClipKind::Rotation => ("Degrees", "How far it turns"),
                _ => ("Percent", "Where it begins or ends, 100 is as it rests"),
            };
            times.push(self.number_with(label, Num::Amount, tip, window, cx));
        }
        rows.push(row(times));
        if !clips.is_empty() {
            rows.push(self.repeat_row(&clips, window, cx));
            let back = clips.iter().all(|c| c.1.yoyo);
            if clips.iter().all(|c| c.1.repeat != ClipRepeat::Once) {
                rows.push(ui::switch("There and back", back, cx, move |this, cx| {
                    let picked = this.motion.picked.clone();
                    let done = this.ed.change_clips(&picked, false, |c| c.yoyo = !back);
                    this.check(done, cx);
                }));
            }
        }
        let last = |k: &KeyRef| self.ed.doc.get(k.node).and_then(|n| n.motion.track(k.property)?.keys.last().copied()).is_some_and(|l| l.time_ms == k.time_ms);
        if clips.is_empty() && keys.iter().all(|k| last(&k.0)) {
            let t = Theme::get(cx);
            let text = "The last keyframe. The curve of a change is set at the keyframe it starts from.";
            rows.push(div().text_size(px(11.5)).text_color(t.faint).child(text).into_any_element());
        } else {
            let ease = self.picked_ease().one();
            rows.extend(self.ease_rows(ease, window, cx));
        }
        section(title, Some(remove.into_any_element()), rows, cx)
    }

    fn number_with(&mut self, label: &'static str, num: Num, tip: &'static str, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(3.))
            .child(div().text_size(px(11.5)).text_color(t.faint).child(label))
            .child(div().flex().child(self.num(Prop::Motion(num), "", tip, window, cx)))
            .into_any_element()
    }

    fn repeat_row(&mut self, clips: &[(NodeId, Clip)], window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let now = same(clips.iter().map(|c| std::mem::discriminant(&c.1.repeat)));
        let kinds = [("Once", ClipRepeat::Once), ("Times", ClipRepeat::Times(2)), ("Forever", ClipRepeat::Infinite)];
        let parts = kinds.map(|(name, repeat)| {
            ui::segment(name, now == Some(std::mem::discriminant(&repeat)), cx)
                .debug_selector(move || format!("repeat-{name}"))
                .aria_label(name)
                .text_size(px(12.5))
                .child(name)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let picked = this.motion.picked.clone();
                    let done = this.ed.change_clips(&picked, false, |c| c.repeat = repeat);
                    this.check(done, cx);
                }))
        });
        let mut items = vec![ui::segments(cx).children(parts).into_any_element()];
        if clips.iter().any(|c| matches!(c.1.repeat, ClipRepeat::Times(_))) {
            items.push(div().w(px(52.)).flex().flex_none().child(self.num(Prop::Motion(Num::Times), "", "How many times", window, cx)).into_any_element());
        }
        row(items)
    }

    /// The values that can be animated, as they are at the moment that is shown, with a button for a keyframe each.
    fn moment_section(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let has = |this: &Self, p: P| this.nodes().all(|n| base_value(n, p).is_some());
        let solid = |this: &Self, stroke: bool| {
            let at = |n: &vouy_design_core::doc::Node| {
                let list = paints(n, stroke);
                list.iter().position(|p| matches!(p.kind, PaintKind::Solid(_)) && p.visible).filter(|i| matches!(list[*i], Paint { .. }))
            };
            this.common(at).one()
        };
        let mut rows = Vec::new();
        let place = vec![self.num(Prop::X, "X", "Left edge", window, cx), self.num(Prop::Y, "Y", "Top edge", window, cx)];
        rows.push(self.key_row(&[P::Position], place, cx));
        if has(self, P::Width) {
            let size = vec![self.num(Prop::W, "W", "Width", window, cx), self.num(Prop::H, "H", "Height", window, cx)];
            rows.push(self.key_row(&[P::Width, P::Height], size, cx));
        }
        let scale = vec![
            self.num(Prop::Motion(Num::ScaleX), "scale", "Scale across", window, cx),
            self.num(Prop::Motion(Num::ScaleY), "scale", "Scale down", window, cx),
        ];
        rows.push(self.key_row(&[P::Scale], scale, cx));
        let turn = self.num(Prop::Rotation, "rotate", "Rotation", window, cx);
        rows.push(self.key_row(&[P::Rotation], vec![turn], cx));
        let solidity = self.num(Prop::Opacity, "opacity", "Opacity", window, cx);
        rows.push(self.key_row(&[P::Opacity], vec![solidity], cx));
        if has(self, P::CornerRadius) {
            let radius = self.num(Prop::Radius, "radius", "Corner radius", window, cx);
            rows.push(self.key_row(&[P::CornerRadius], vec![radius], cx));
        }
        if let Some(i) = solid(self, false).filter(|_| has(self, P::FillColor)) {
            let color = self.color_row(Target::Fill(i as u8), window, cx);
            rows.push(self.key_row(&[P::FillColor], vec![div().flex_1().min_w_0().child(color).into_any_element()], cx));
        }
        if let Some(i) = solid(self, true).filter(|_| has(self, P::StrokeColor)) {
            let color = self.color_row(Target::Stroke(i as u8), window, cx);
            rows.push(self.key_row(&[P::StrokeColor], vec![div().flex_1().min_w_0().child(color).into_any_element()], cx));
        }
        let text = match (self.motion.at, self.motion.record) {
            (None, _) => "The design as it rests. Move the playhead to change a moment.".to_string(),
            (Some(ms), true) => format!("At {:.2} s. What you change here or on the canvas becomes a keyframe.", ms / 1000.),
            (Some(ms), false) => format!("At {:.2} s. Recording is off, so changes go into the design.", ms / 1000.),
        };
        rows.push(div().text_size(px(11.5)).text_color(t.faint).child(text).into_any_element());
        section("Layer", Some(self.motion_tools(cx)), rows, cx)
    }

    fn motion_tools(&self, cx: &mut Context<Self>) -> AnyElement {
        let all = [
            (MotionCmd::Copy, "copy", "Copy the animation"),
            (MotionCmd::Paste, "download", "Paste the animation"),
            (MotionCmd::Clear, "trash", "Remove every animation of the layer"),
        ];
        let tools = all.into_iter().filter(|(cmd, ..)| self.can_motion(*cmd)).map(|(cmd, icon, tip)| {
            ui::tool(tip, icon, false, true, cx).debug_selector(move || format!("motion-{cmd:?}")).tip(tip).on_click(cx.listener(move |this, _, _, cx| {
                this.settle(cx);
                this.run_motion(cmd, cx);
            }))
        });
        div().flex().children(tools.collect::<Vec<_>>()).into_any_element()
    }

    fn key_row(&mut self, properties: &'static [P], mut items: Vec<AnyElement>, cx: &mut Context<Self>) -> AnyElement {
        let on = properties.iter().all(|p| self.keyed_here(*p));
        let moves = self.nodes().any(|n| properties.iter().any(|p| n.motion.track(*p).is_some()));
        let t = Theme::get(cx);
        let name = properties[0].name();
        let key = ui::tool(name, if on { "key-full" } else { "key" }, false, true, cx)
            .debug_selector(move || format!("key-{name}"))
            .when(!moves, |d| d.text_color(t.faint).opacity(0.6))
            .tip(if on { "Remove the keyframe" } else { "Set a keyframe" })
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_keys(properties, cx)));
        items.push(key.into_any_element());
        row(items)
    }

    fn play_section(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let fps = self.ed.timeline().fps;
        let speed = row(vec![self.choose_motion(Pick::Speed, format!("{fps} fps"), "How finely time is divided", cx)]);
        section("Timeline", None, vec![speed], cx)
    }
}

/// "From the left", "To the top", "Clockwise".
fn way(kind: ClipKind, mode: ClipMode, d: ClipDirection) -> String {
    let side = if kind.directions().is_empty() { String::new() } else { d.label(mode) };
    let what = mode.label(kind);
    if side.is_empty() { what } else { format!("{what}, {}", side.to_lowercase()) }
}
