//! The Animate mode: a timeline under the canvas and the settings of what is selected on it.
//!
//! The canvas shows the design as it rests, or one moment of its animation. The document keeps the resting design:
//! a moment is put in its place only while something is painted or looked up, see `Editor::show_at`.

mod ease;
mod panel;
mod path;
mod presets;
pub mod save;
pub mod timeline;

use std::collections::HashSet;
use std::time::Instant;

use gpui::{Context, KeyDownEvent, Pixels, Point, ScrollHandle};
use vouy_design_core::doc::motion::edit::KeyRef;
use vouy_design_core::doc::motion::{AnimProperty, NodeMotion};
use vouy_design_core::doc::{NodeId, Vec2};
use vouy_design_core::ops::Pose;
use vouy_design_core::ops::motion::Beat;

pub use panel::{Num, Pick};

use crate::commands::Cmd;
use crate::modes::Mode;
use crate::ui::Step;
use crate::workspace::Workspace;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MotionCmd {
    Play,
    Rest,
    Record,
    Key,
    Copy,
    Paste,
    Clear,
    Video,
}

/// The animation plays.
#[derive(Clone, Copy)]
struct Run {
    since: Instant,
    from: f32,
    /// Where it stops or begins again.
    end: f32,
    looping: bool,
    /// What is shown when it is over.
    back: Option<f32>,
}

/// What the timeline remembers while the window is open.
pub struct Motion {
    /// The moment that is shown, in milliseconds. Without one the design rests.
    pub at: Option<f32>,
    run: Option<Run>,
    /// Changes at a moment become keyframes.
    pub record: bool,
    pub snap: bool,
    pub height: f32,
    /// Pixels per millisecond. The whole timeline fits without one.
    pub scale: Option<f32>,
    /// The first moment in view.
    pub from: f32,
    pub open: HashSet<NodeId>,
    /// Keys and clips that are selected on the timeline.
    pub picked: Vec<Beat>,
    /// An area that is dragged out to select, in the window.
    band: Option<(Point<Pixels>, Point<Pixels>)>,
    /// The selection before a number was changed live.
    held: Vec<Beat>,
    copied: Option<(NodeMotion, Vec2)>,
    group: presets::Group,
    /// How far apart several layers start when they get a preset.
    pub step: f32,
    pub save: save::Save,
    /// The space key went down and nothing else used it yet.
    tap: bool,
    /// A moment stands in the document right now.
    shown: bool,
    over: Option<(&'static str, Instant)>,
    graph: Option<(f32, f32)>,
    scroll: ScrollHandle,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            at: None,
            run: None,
            record: true,
            snap: true,
            height: 232.,
            scale: None,
            from: 0.,
            open: HashSet::new(),
            picked: Vec::new(),
            band: None,
            held: Vec::new(),
            copied: None,
            group: presets::Group::Enter,
            step: 80.,
            save: save::Save::default(),
            tap: false,
            shown: false,
            over: None,
            graph: None,
            scroll: ScrollHandle::new(),
        }
    }
}

impl Motion {
    /// Plays no further than the end of what was just added, and not over and over.
    fn once_until(&mut self, end: f32) {
        if let Some(run) = &mut self.run {
            (run.end, run.looping) = (end.max(run.from + 1.).min(run.end), false);
        }
    }
}

impl Workspace {
    /// Stops playing and shows the design as it is stored.
    pub fn leave_motion(&mut self, _: &mut Context<Self>) {
        self.motion.run = None;
        self.motion.at = None;
        self.motion.picked.clear();
        self.ed.set_pose(None);
    }

    /// The moment the canvas shows. Texts, points and pictures are edited in the resting design.
    pub fn moment(&self) -> Option<f32> {
        let rests = self.mode != Mode::Animate || self.preview || self.text.is_some() || self.crop.is_some() || self.precise.points.is_some();
        self.motion.at.filter(|_| !rests)
    }

    pub fn plays(&self) -> bool {
        self.motion.run.is_some()
    }

    /// Tells the editor which moment edits mean.
    pub fn sync_pose(&mut self) {
        let pose = self.moment().filter(|_| !self.plays()).map(|time_ms| Pose { time_ms, record: self.motion.record });
        if pose != self.ed.pose() {
            self.ed.set_pose(pose);
        }
    }

    /// Runs `f` while the document looks as it is shown. Nothing in `f` may change the document.
    pub fn seeing<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let Some(t) = self.moment().filter(|_| !self.motion.shown) else { return f(self) };
        let stored = self.ed.show_at(t);
        self.motion.shown = true;
        let out = f(self);
        self.motion.shown = false;
        self.ed.put_back(stored);
        out
    }

    /// Moves the playhead on while it plays. Returns whether it goes on.
    pub fn clock(&mut self) -> bool {
        let Some(run) = self.motion.run else { return false };
        let t = run.from + run.since.elapsed().as_secs_f32() * 1000.;
        if t < run.end {
            self.motion.at = Some(t);
        } else if run.looping {
            self.motion.at = Some((t - run.end) % run.end.max(1.));
        } else {
            self.motion.run = None;
            self.motion.at = run.back;
            return false;
        }
        true
    }

    pub fn play_from(&mut self, from: f32, back: Option<f32>, cx: &mut Context<Self>) {
        let t = self.ed.timeline();
        self.motion.run = Some(Run { since: Instant::now(), from, end: t.duration_ms as f32, looping: t.looping, back });
        self.motion.at = Some(from);
        self.sync_pose();
        cx.notify();
    }

    pub fn toggle_play(&mut self, cx: &mut Context<Self>) {
        if self.plays() {
            self.clock();
            self.motion.run = None;
            self.stand_at(self.motion.at, cx);
            return;
        }
        if self.ed.animated().is_empty() {
            self.hint("Nothing on this page is animated yet. Select a layer and choose an animation.", cx);
            return;
        }
        let end = self.ed.timeline().duration_ms as f32;
        let from = self.motion.at.filter(|t| *t < end - 1.);
        self.play_from(from.unwrap_or(0.), from, cx);
    }

    /// Stops and shows a moment, on a whole frame, or the resting design.
    pub fn stand_at(&mut self, at: Option<f32>, cx: &mut Context<Self>) {
        self.motion.run = None;
        let t = self.ed.timeline();
        self.motion.at = at.map(|ms| self.on_frame(ms).clamp(0., t.duration_ms as f32));
        self.sync_pose();
        cx.notify();
    }

    fn on_frame(&self, ms: f32) -> f32 {
        let step = 1000. / self.ed.timeline().fps.max(1) as f32;
        ((ms / step).round() * step).round()
    }

    /// The moment that keys are set at.
    fn now(&self) -> u32 {
        self.motion.at.unwrap_or(0.).round().max(0.) as u32
    }

    /// A press on the canvas stops the animation, so that what is edited stands still.
    pub fn motion_press(&mut self, cx: &mut Context<Self>) {
        self.motion.tap = false;
        if self.plays() {
            self.toggle_play(cx);
        }
        self.motion.picked.clear();
        self.sync_pose();
    }

    pub fn motion_key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        if self.mode != Mode::Animate || self.preview || e.keystroke.modifiers.modified() {
            return false;
        }
        let frame = 1000. / self.ed.timeline().fps.max(1) as f32;
        match e.keystroke.key.as_str() {
            "space" => {
                self.motion.tap |= !self.space;
                return false;
            }
            "," => self.stand_at(Some(self.motion.at.unwrap_or(0.) - frame), cx),
            "." => self.stand_at(Some(self.motion.at.unwrap_or(-frame) + frame), cx),
            _ => return false,
        }
        cx.stop_propagation();
        true
    }

    /// Space without a drag plays or pauses.
    pub fn space_up(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.motion.tap) && self.mode == Mode::Animate {
            self.toggle_play(cx);
        }
    }

    /// Commands that mean something else while the timeline is open. Returns whether that was all.
    pub fn motion_first(&mut self, cmd: Cmd, cx: &mut Context<Self>) -> bool {
        if self.mode != Mode::Animate || self.preview || self.text.is_some() || self.precise.points.is_some() || self.crop.is_some() {
            return false;
        }
        match cmd {
            Cmd::Escape if self.plays() => self.toggle_play(cx),
            Cmd::Escape if !self.motion.picked.is_empty() => self.motion.picked.clear(),
            Cmd::Escape if self.motion.at.is_some() && self.gesture.is_none() && self.pen.is_none() => self.stand_at(None, cx),
            Cmd::Delete if !self.motion.picked.is_empty() => self.remove_picked(cx),
            Cmd::Nudge(..) | Cmd::BigNudge(..) | Cmd::Align(_) | Cmd::Distribute(_) => {
                if self.plays() {
                    self.toggle_play(cx);
                }
                self.sync_pose();
                return false;
            }
            Cmd::ZoomIn | Cmd::ZoomOut | Cmd::ZoomFit | Cmd::ZoomActual | Cmd::ZoomSelection | Cmd::Motion(_) => return false,
            // What builds or takes apart layers works on the resting design.
            _ => {
                self.ed.set_pose(None);
                return false;
            }
        }
        cx.notify();
        true
    }

    pub fn remove_picked(&mut self, cx: &mut Context<Self>) {
        let picked = std::mem::take(&mut self.motion.picked);
        let done = self.ed.remove_beats(&picked);
        self.check(done, cx);
    }

    pub fn can_motion(&self, cmd: MotionCmd) -> bool {
        let layers = !self.ed.editable_selection().is_empty();
        match cmd {
            MotionCmd::Play | MotionCmd::Rest => !self.ed.animated().is_empty(),
            MotionCmd::Record => self.mode == Mode::Animate,
            MotionCmd::Key => self.mode == Mode::Animate && layers,
            MotionCmd::Copy => self.animated_choice().is_some(),
            MotionCmd::Clear => self.ed.editable_selection().iter().any(|id| self.ed.doc.get(*id).is_some_and(|n| !n.motion.is_empty())),
            MotionCmd::Paste => layers && self.motion.copied.is_some(),
            MotionCmd::Video => !self.motion.save.busy && self.film_subject().is_some(),
        }
    }

    /// The selected layer when it is one and animated.
    fn animated_choice(&self) -> Option<NodeId> {
        match self.ed.selection() {
            [id] => Some(*id).filter(|id| self.ed.doc.get(*id).is_some_and(|n| !n.motion.is_empty())),
            _ => None,
        }
    }

    pub fn run_motion(&mut self, cmd: MotionCmd, cx: &mut Context<Self>) {
        if !self.can_motion(cmd) && cmd != MotionCmd::Play {
            return;
        }
        let ids = self.ed.editable_selection();
        match cmd {
            MotionCmd::Play | MotionCmd::Rest => {
                self.set_mode(Mode::Animate, cx);
                if cmd == MotionCmd::Play { self.toggle_play(cx) } else { self.stand_at(None, cx) }
            }
            MotionCmd::Record => {
                self.motion.record = !self.motion.record;
                self.sync_pose();
            }
            MotionCmd::Key => self.toggle_keys(&[AnimProperty::Position], cx),
            MotionCmd::Copy => {
                let Some(n) = self.animated_choice().and_then(|id| self.ed.doc.get(id)) else { return };
                self.motion.copied = Some((n.motion.clone().into_inner(), vouy_design_core::doc::motion::base_position(n)));
                self.hint("Animation copied. Select other layers and paste it.", cx);
            }
            MotionCmd::Paste => {
                let Some((motion, from)) = self.motion.copied.clone() else { return };
                let done = self.ed.paste_motion(&ids, &motion, from);
                self.check(done, cx);
            }
            MotionCmd::Clear => {
                self.motion.picked.clear();
                let done = self.ed.clear_motion(&ids);
                self.check(done, cx);
            }
            // The window runs it, because it asks for a file.
            MotionCmd::Video => {}
        }
        cx.notify();
    }

    /// Whether every selected layer has a key of `p` at the moment that is shown.
    pub fn keyed_here(&self, p: AnimProperty) -> bool {
        let (ids, now) = (self.ed.editable_selection(), self.now());
        let has = |id: &NodeId| self.ed.doc.get(*id).and_then(|n| n.motion.track(p)).is_some_and(|t| t.key_at(now).is_some());
        !ids.is_empty() && ids.iter().all(has)
    }

    /// Sets keys that hold what is shown, or removes them where all are there.
    pub fn toggle_keys(&mut self, properties: &[AnimProperty], cx: &mut Context<Self>) {
        self.settle(cx);
        let (ids, now) = (self.ed.editable_selection(), self.now());
        if properties.iter().all(|p| self.keyed_here(*p)) {
            let keys: Vec<Beat> = ids.iter().flat_map(|id| properties.iter().map(|p| Beat::Key(KeyRef::new(*id, *p, now)))).collect();
            self.motion.picked.retain(|b| !keys.contains(b));
            let done = self.ed.remove_beats(&keys);
            self.check(done, cx);
            return;
        }
        let done = self.ed.one_step(|ed| {
            for p in properties {
                ed.set_keys(&ids, *p, now, false, |v| v)?;
            }
            Ok(())
        });
        if self.check(done, cx).is_some() {
            self.motion.open.extend(ids);
            if self.motion.at.is_none() {
                self.stand_at(Some(0.), cx);
            }
        }
    }

    /// Moves what is held on the timeline, live, and keeps the selection on it.
    fn move_held(&mut self, held: &[Beat], by: i64, cx: &mut Context<Self>) {
        let moved = self.ed.move_beats(held, by, true);
        if let Some(moved) = self.check(moved, cx) {
            self.motion.picked = moved;
        }
    }

    fn drop_held(&mut self, held: &[Beat], step: Step) {
        if step == Step::Cancel {
            self.motion.picked = held.to_vec();
        }
    }

    /// Forgets keys that an undo or another edit took away.
    pub fn check_picked(&mut self) {
        let doc = &self.ed.doc;
        let there = |b: &Beat| vouy_design_core::ops::motion::time_of(doc, *b).is_some();
        if !self.motion.held.is_empty() && !self.motion.picked.iter().all(there) && self.motion.held.iter().all(there) {
            self.motion.picked = std::mem::take(&mut self.motion.held);
        }
        self.motion.picked.retain(there);
        self.motion.open.retain(|id| doc.nodes.contains_key(id));
    }
}
