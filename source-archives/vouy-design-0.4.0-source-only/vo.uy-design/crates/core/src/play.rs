// Adapted from desigma (MIT OR Apache-2.0), see NOTICE.
//! Plays a prototype: takes the pointer and keys, and gives the layers to draw at a moment.
//!
//! Times are in milliseconds from any starting point, places are in the space of the screen,
//! which begins at 0, 0 and has [`Player::size`]. The timeline of a frame plays each time the frame comes. The document of the user is never changed.

mod html;
mod input;
mod preview;
mod serve;
mod smart;
mod stage;

use std::collections::{HashMap, HashSet};

use vds_doc::motion::TimelineSettings;
use vds_doc::{
    Action, Affine, Color, Document, Easing, ExprValue, NodeId, NodeKind, OverlayPosition, Paint, Reaction, Rect, Transition, TransitionKind, Trigger,
    VariableValue, Vec2, instance_component, motion, variant_set,
};
use vds_engine::variables::{bound_nodes, reflow_bound};
use vds_render::tiny_skia::Pixmap;

use crate::editor::{EditError, EditResult, Editor};
use crate::ops::prototype::{device_size, direction_of, key_name, prototype_of, screen_of, shown_screens, web_address};
use smart::{Key, Part, Tree};
use stage::{Pose, ScrollArea};

pub use html::{HtmlExport, export_html};
pub(crate) use preview::gif_of;
pub use preview::{encode_gif, encode_gif_resting, transition_frames};
pub use serve::{Share, local_address, share};

/// Pixels the pointer may wander during a click.
const SLOP: f32 = 4.;
/// Steps in one tick. A circle of interactions without a delay goes on in the next one.
const STEPS: usize = 64;
const MAX_HISTORY: usize = 200;
const MAX_OVERLAYS: usize = 16;
const MAX_PIXELS: f32 = 100_000_000.;
/// The page of a scene has a lower one.
const FIRST_ID: u64 = 1000;

/// What happened in a [`Player::tick`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tick {
    /// The scene is another one than at the last tick.
    pub changed: bool,
    /// Something is moving, so the next frame should come right away.
    pub moving: bool,
    /// Milliseconds until something happens by itself, if nothing moves.
    pub wake: Option<f64>,
}

/// What to draw: one page of a document that only exists for this.
pub struct Scene {
    pub doc: Document,
    pub page: NodeId,
    pub size: Vec2,
    /// Goes up whenever the layers change.
    pub rev: u64,
}

/// A frame as it is shown, from when it comes until it goes.
#[derive(Clone, Copy, Debug)]
struct Shown {
    /// Tells two visits to the same frame apart.
    visit: u64,
    frame: NodeId,
}

/// The timeline of a shown frame.
#[derive(Clone, Copy, Debug)]
struct Film {
    begin: f64,
    line: TimelineSettings,
    /// Follows the scroll position, not the clock.
    linked: bool,
}

#[derive(Clone, Copy, Debug)]
struct Overlay {
    shown: Shown,
    position: OverlayPosition,
    offset: Vec2,
    trigger: Rect,
    close_outside: bool,
    background: Option<Color>,
    /// How it came, which it goes in reverse.
    transition: Option<Transition>,
}

#[derive(Clone, Debug)]
struct Entry {
    frame: NodeId,
    scroll: HashMap<NodeId, Vec2>,
    transition: Option<Transition>,
}

/// The layers of one shown frame, the dimmer of an overlay before it.
#[derive(Clone, Debug)]
struct Sheet {
    visit: u64,
    trees: Vec<Tree>,
}

impl Sheet {
    fn root(&self) -> Option<&Tree> {
        self.trees.last()
    }

    fn rect(&self) -> Rect {
        self.root().map(|t| stage::bounds(&t.node.transform, t.node.size)).unwrap_or_default()
    }
}

/// How much of the screen an interaction changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Reach {
    #[default]
    Nothing,
    /// Layers inside of what is shown.
    Inside,
    Overlays,
    Frame,
}

#[derive(Clone, Debug)]
struct Motion {
    reach: Reach,
    kind: TransitionKind,
    easing: Easing,
    start: f64,
    end: f64,
    from: Vec<Sheet>,
}

#[derive(Clone, Copy, Debug)]
struct Glide {
    frame: NodeId,
    from: Vec2,
    to: Vec2,
    easing: Easing,
    start: f64,
    end: f64,
}

/// A layer in something shown.
type Spot = (u64, NodeId);

#[derive(Clone, Debug)]
struct Timer {
    at: f64,
    spot: Spot,
    reaction: Reaction,
    /// Only while the pointer is over the layer.
    hovered: bool,
    /// Only while the pointer is still held down.
    held: bool,
}

/// What an interaction that lasts did, to take it back.
#[derive(Clone, Debug)]
enum Undo {
    Variant { instance: NodeId, was: NodeId },
    Overlay(u64),
    Frame(u64),
    Variable { id: String, mode: String, was: Option<VariableValue> },
    Mode { collection: String, was: Vec<(NodeId, Option<String>)> },
}

/// An interaction that lasts while the pointer is over a layer or holds it.
#[derive(Clone, Debug)]
struct Held {
    spot: Spot,
    press: bool,
    focus: bool,
    area: Rect,
    undo: Vec<Undo>,
    transition: Option<Transition>,
}

#[derive(Clone, Debug)]
struct Press {
    start: Vec2,
    last: Vec2,
    hits: Vec<Spot>,
    outside: Option<u64>,
    moved: bool,
    scrolls: Option<NodeId>,
    /// A long press ran, so letting go is no click.
    long: bool,
}

/// What the actions of one interaction did.
#[derive(Default)]
struct Outcome {
    reach: Reach,
    undo: Vec<Undo>,
    /// For actions that go the way something came.
    way: Option<Transition>,
    closes: bool,
}

pub struct Player {
    /// A copy, whose instances and variables change while playing.
    ed: Editor,
    first: Document,
    start: NodeId,
    device: Option<Vec2>,
    now: f64,
    origin: Option<f64>,
    visits: u64,
    base: Shown,
    overlays: Vec<Overlay>,
    history: Vec<Entry>,
    scroll: HashMap<NodeId, Vec2>,
    motion: Option<Motion>,
    /// When the timelines of the shown frames began, and how long they run.
    films: HashMap<u64, Film>,
    glides: Vec<Glide>,
    timers: Vec<Timer>,
    /// Layers whose delays run or ran, with the component they were a copy of.
    armed: HashMap<Spot, Option<NodeId>>,
    held: Vec<Held>,
    hovered: Vec<Spot>,
    pointer: Option<Vec2>,
    press: Option<Press>,
    links: Vec<String>,
    watch: HashMap<(Spot, usize), input::Seen>,
    focus: Option<Spot>,
    dragging: Option<input::Dragging>,
    /// Where dragged layers were before.
    origins: HashMap<NodeId, Vec2>,
    /// What was typed into fields, and the text they had before.
    typed: HashMap<NodeId, (String, String)>,
    ids: HashMap<(Key, u32), NodeId>,
    scene: Option<Scene>,
    rev: u64,
    seen: u64,
}

impl Player {
    /// Starts at a frame. A layer inside one stands for the frame.
    pub fn new(doc: &Document, start: NodeId) -> EditResult<Self> {
        let start = screen_of(doc, start).ok_or_else(|| EditError::invalid("Choose a frame to start from."))?;
        let n = doc.get(start).ok_or(EditError::NoLayer(start.0))?;
        if !(n.size.x > 0. && n.size.y > 0.) {
            return Err(EditError::invalid("This frame has no size."));
        }
        let mut player = Self {
            ed: Editor::open(doc.clone()),
            first: doc.clone(),
            start,
            device: device_size(&doc.prototype_device),
            now: 0.,
            origin: None,
            visits: 1,
            base: Shown { visit: 1, frame: start },
            overlays: Vec::new(),
            history: Vec::new(),
            scroll: HashMap::new(),
            motion: None,
            films: HashMap::new(),
            glides: Vec::new(),
            timers: Vec::new(),
            armed: HashMap::new(),
            held: Vec::new(),
            hovered: Vec::new(),
            pointer: None,
            press: None,
            links: Vec::new(),
            watch: HashMap::new(),
            focus: None,
            dragging: None,
            origins: HashMap::new(),
            typed: HashMap::new(),
            ids: HashMap::new(),
            scene: None,
            rev: 1,
            seen: 0,
        };
        player.hide_errors();
        player.arm();
        Ok(player)
    }

    /// The frame to start from on a page: that of the first flow, or else the first frame.
    pub fn start_on(doc: &Document, page: NodeId) -> Option<NodeId> {
        let flow = doc.flows.iter().find(|f| f.page == page && screen_of(doc, f.start) == Some(f.start)).map(|f| f.start);
        flow.or_else(|| shown_screens(doc, page).first().copied())
    }

    /// The size of the device, or of the frame that is shown when there is none.
    pub fn size(&self) -> Vec2 {
        let own = || self.ed.doc.get(self.base.frame).map_or(Vec2::new(1., 1.), |n| Vec2::new(n.size.x.max(1.), n.size.y.max(1.)));
        self.device.unwrap_or_else(own)
    }

    /// The frame that is shown, below any overlays.
    pub fn frame(&self) -> NodeId {
        self.base.frame
    }

    /// The overlays that are open, the topmost last.
    pub fn overlays(&self) -> Vec<NodeId> {
        self.overlays.iter().map(|o| o.shown.frame).collect()
    }

    pub fn can_go_back(&self) -> bool {
        !self.history.is_empty()
    }

    /// Back to where it began, with everything as it was.
    pub fn restart(&mut self) {
        let (now, origin, rev) = (self.now, self.origin, self.rev);
        if let Ok(fresh) = Self::new(&self.first, self.start) {
            *self = fresh;
            (self.now, self.origin, self.rev) = (now, origin, rev + 1);
            self.seen = rev;
            // Delays and timelines begin now, not when the first one did.
            self.films.clear();
            self.armed.clear();
            self.timers.clear();
            self.arm();
        }
    }

    /// Goes to the frame before, as the back action does. False when there is none.
    pub fn back(&mut self) -> bool {
        let back = Reaction { trigger: Trigger::OnClick, actions: vec![Action::Back], transition: None };
        self.can_go_back() && self.perform((self.base.visit, self.base.frame), &back, None)
    }

    /// Goes to a frame, as the navigate action does.
    pub fn go_to(&mut self, frame: NodeId, transition: Option<Transition>) -> bool {
        let to = Reaction { trigger: Trigger::OnClick, actions: vec![Action::Navigate { dest: frame, preserve_scroll: false }], transition };
        self.perform((self.base.visit, self.base.frame), &to, None)
    }

    /// Web addresses that were clicked since the last call. Ask before opening one.
    pub fn take_links(&mut self) -> Vec<String> {
        std::mem::take(&mut self.links)
    }

    // ----- time

    /// Moves on to `ms`. Times that go backwards or are no number count as no time passing.
    pub fn tick(&mut self, ms: f64) -> Tick {
        if ms.is_finite() {
            let now = ms - *self.origin.get_or_insert(ms - self.now);
            self.advance(now);
            self.observe();
        }
        let moving = self.motion.is_some() || !self.glides.is_empty() || self.films.values().any(|f| self.runs(f, self.now));
        let changed = self.seen != self.rev || moving;
        self.seen = self.rev;
        let wake = self.timers.iter().map(|t| (t.at - self.now).max(0.)).fold(None, |a: Option<f64>, b| Some(a.map_or(b, |a| a.min(b))));
        Tick { changed, moving, wake: wake.filter(|_| !moving) }
    }

    fn advance(&mut self, to: f64) {
        if to <= self.now {
            return;
        }
        if self.motion.is_some() || !self.glides.is_empty() || self.films.values().any(|f| self.runs(f, self.now)) {
            self.touch();
        }
        for _ in 0..STEPS {
            let end = self.motion.as_ref().map(|m| m.end);
            let timer = self.timers.iter().map(|t| t.at).fold(f64::MAX, f64::min);
            if let Some(end) = end.filter(|e| *e <= to && *e <= timer) {
                self.now = self.now.max(end);
                self.settle();
            } else if timer <= to {
                self.now = self.now.max(timer);
                let Some(at) = self.timers.iter().position(|t| t.at <= timer) else { break };
                let t = self.timers.remove(at);
                if t.held {
                    match &mut self.press {
                        Some(p) if !p.moved => p.long = true,
                        _ => continue,
                    }
                }
                if self.is_shown(t.spot) && (!t.hovered || self.hovered.contains(&t.spot)) {
                    self.perform(t.spot, &t.reaction, None);
                }
            } else {
                break;
            }
        }
        self.now = to;
        // What did not fit into the steps goes on at the next tick.
        self.timers.iter_mut().filter(|t| t.at < to).for_each(|t| t.at = to + 1.);
        if self.motion.as_ref().is_some_and(|m| m.end <= to) {
            self.settle();
        }
        let done: Vec<Glide> = self.glides.iter().filter(|g| g.end <= to).copied().collect();
        self.glides.retain(|g| g.end > to);
        for g in done {
            self.scroll.insert(g.frame, g.to);
        }
    }

    /// Ends the running transition.
    fn settle(&mut self) {
        let Some(m) = self.motion.take() else { return };
        self.touch();
        if m.reach > Reach::Inside {
            self.hover();
        }
    }

    fn runs(&self, f: &Film, at: f64) -> bool {
        !f.linked && !f.line.finished((at - f.begin) as f32)
    }

    fn touch(&mut self) {
        self.rev += 1;
        self.scene = None;
    }

    // ----- pointer and keys

    /// Where the pointer is now, or `None` when it left.
    pub fn pointer_move(&mut self, p: Option<Vec2>) {
        self.pointer = p.filter(|p| p.x.is_finite() && p.y.is_finite());
        if let (Some(p), Some(mut press)) = (self.pointer, self.press.take()) {
            let (dx, dy) = (p.x - press.start.x, p.y - press.start.y);
            if !press.moved && dx.hypot(dy) > SLOP {
                press.moved = true;
                self.timers.retain(|t| !t.held);
                let taken = self.grab(&press.hits) || self.wants_swipe(&press.hits) || self.drag(&press.hits, Vec2::new(dx, dy));
                press.scrolls = if taken { None } else { self.scroller(&press.hits, Vec2::new(-dx, -dy)) };
                press.last = press.start;
            }
            if press.moved {
                self.drag_to(Vec2::new(dx, dy));
            }
            if let Some(frame) = press.scrolls.filter(|_| press.moved) {
                self.scroll_by(frame, Vec2::new(press.last.x - p.x, press.last.y - p.y));
            }
            press.last = p;
            self.press = Some(press);
        }
        self.hover();
        self.observe();
    }

    pub fn pointer_down(&mut self, p: Vec2) {
        if !(p.x.is_finite() && p.y.is_finite()) {
            return;
        }
        // A click during a transition means what is coming.
        if self.motion.as_ref().is_some_and(|m| m.reach > Reach::Inside) {
            self.settle();
        }
        self.pointer = Some(p);
        self.press = None;
        self.hover();
        let (hits, outside) = self.hits(p);
        self.press = Some(Press { start: p, last: p, hits: hits.clone(), outside, moved: false, scrolls: None, long: false });
        // A click gives the focus only to a field. The keyboard reaches everything else.
        self.set_focus(self.focusable(&hits).filter(|s| self.field_of(s.1).is_some()));
        if let Some((spot, r)) = self.first(&hits, &|t| matches!(t, Trigger::LongPress { .. }))
            && let Trigger::LongPress { delay_ms } = r.trigger
        {
            self.timers.push(Timer { at: self.now + f64::from(delay_ms), spot, reaction: r, hovered: false, held: true });
        }
        self.fire(&hits, &|t| matches!(t, Trigger::MouseDown { .. }));
        if let Some((spot, r)) = self.first(&hits, &|t| *t == Trigger::WhilePressing) {
            self.hold(spot, &r, true);
        }
    }

    /// Lets go. Returns false for a click on something that does nothing, so that the app can show what does.
    pub fn pointer_up(&mut self, p: Vec2) -> bool {
        let Some(press) = self.press.take() else { return true };
        if p.x.is_finite() && p.y.is_finite() {
            self.pointer = Some(p);
        }
        let mut did = self.release(|h| h.press);
        did |= self.fire(&press.hits, &|t| matches!(t, Trigger::MouseUp { .. }));
        self.timers.retain(|t| !t.held);
        if press.moved {
            if !self.drop_drag() && press.scrolls.is_none() {
                self.swipe(&press.hits, Vec2::new(p.x - press.start.x, p.y - press.start.y));
            }
            self.observe();
            return true;
        }
        self.dragging = None;
        if press.long {
            return true;
        }
        let click = self.fire(&press.hits, &|t| *t == Trigger::OnClick);
        if !click && let Some(visit) = press.outside {
            did |= self.dismiss(visit);
        }
        self.hover();
        self.observe();
        did | click
    }

    /// Turns the wheel over `p`. Positive values show what is further right and down.
    pub fn wheel(&mut self, p: Vec2, by: Vec2) -> bool {
        if [p.x, p.y, by.x, by.y].iter().any(|v| !v.is_finite()) {
            return false;
        }
        let hits = self.hits(p).0;
        let Some(frame) = self.scroller(&hits, by) else { return false };
        let moved = self.scroll_by(frame, by);
        self.hover();
        self.observe();
        moved
    }

    /// A key as in "k", "Enter" or "Ctrl+Shift+ArrowLeft". Returns whether something listens to it.
    pub fn key(&mut self, keys: &str) -> bool {
        let Some(keys) = key_name(keys) else { return false };
        let is = |name: &str| keys.eq_ignore_ascii_case(name);
        // Tab moves the focus and Backspace edits a field, if there is one to take it.
        if (is("tab") || is("shift+tab")) && self.focus_next(is("shift+tab")) || is("backspace") && self.erase() {
            return true;
        }
        let mut all = Vec::new();
        for sheet in self.sheets().iter().rev() {
            for t in &sheet.trees {
                stage::each(t, Affine::IDENTITY, &mut |t, _| {
                    if t.key.part == Part::Layer {
                        all.push((sheet.visit, t.key.id));
                    }
                    true
                });
            }
        }
        let did = self.fire(&all, &|t| matches!(t, Trigger::KeyPress { keys: k } if key_name(k).as_ref() == Some(&keys)));
        self.observe();
        did
    }

    /// Whether a click at `p` does something.
    pub fn is_hotspot(&self, p: Vec2) -> bool {
        let (hits, outside) = self.hits(p);
        outside.is_some() || self.first(&hits, &is_click).is_some()
    }

    /// The boxes of what can be clicked or dragged, to point them out.
    pub fn hotspots(&self) -> Vec<Rect> {
        let sheets = self.sheets();
        let mut out = Vec::new();
        for sheet in &sheets {
            if sheet.trees.len() > 1 {
                // The dimmer keeps clicks away from everything below.
                out.clear();
            }
            for t in &sheet.trees {
                stage::each(t, Affine::IDENTITY, &mut |t, r| {
                    if t.key.part == Part::Layer && prototype_of(&self.ed.doc, t.key.id).reactions.iter().any(|r| is_click(&r.trigger)) {
                        out.push(r);
                    }
                    true
                });
            }
        }
        out
    }

    /// The layers under `p` and the overlay that a click there closes.
    fn hits(&self, p: Vec2) -> (Vec<Spot>, Option<u64>) {
        for (i, sheet) in self.sheets().iter().enumerate().rev() {
            let mut ids = Vec::new();
            if let Some(root) = sheet.root() {
                stage::hits(root, p, &mut ids);
            }
            let overlay = i.checked_sub(1).and_then(|i| self.overlays.get(i));
            if !ids.is_empty() {
                return (ids.into_iter().map(|id| (sheet.visit, id)).collect(), None);
            }
            match overlay {
                Some(o) if o.close_outside => return (Vec::new(), Some(o.shown.visit)),
                Some(o) if o.background.is_some() => return (Vec::new(), None),
                _ => {}
            }
        }
        (Vec::new(), None)
    }

    /// The first of `spots` with an interaction that `wanted` takes.
    fn first(&self, spots: &[Spot], wanted: &dyn Fn(&Trigger) -> bool) -> Option<(Spot, Reaction)> {
        let of = |s: &Spot| prototype_of(&self.ed.doc, s.1).reactions.iter().find(|r| wanted(&r.trigger)).cloned();
        spots.iter().find_map(|s| of(s).map(|r| (*s, r)))
    }

    /// Runs the interactions of the first of `spots` that has any.
    fn fire(&mut self, spots: &[Spot], wanted: &dyn Fn(&Trigger) -> bool) -> bool {
        let Some((spot, _)) = self.first(spots, wanted) else { return false };
        self.fire_at(spot, wanted);
        true
    }

    fn fire_at(&mut self, spot: Spot, wanted: &dyn Fn(&Trigger) -> bool) {
        let all: Vec<Reaction> = prototype_of(&self.ed.doc, spot.1).reactions.iter().filter(|r| wanted(&r.trigger)).cloned().collect();
        for r in all {
            let delay = match r.trigger {
                Trigger::MouseEnter { delay_ms } | Trigger::MouseLeave { delay_ms } | Trigger::MouseDown { delay_ms } | Trigger::MouseUp { delay_ms } => {
                    delay_ms
                }
                _ => 0,
            };
            if delay > 0 {
                let hovered = matches!(r.trigger, Trigger::MouseEnter { .. });
                self.timers.push(Timer { at: self.now + f64::from(delay), spot, reaction: r, hovered, held: false });
            } else if self.is_shown(spot) {
                self.perform(spot, &r, None);
            }
        }
    }

    /// Starts an interaction that ends when the pointer leaves or lets go.
    fn hold(&mut self, spot: Spot, r: &Reaction, press: bool) {
        if self.held.iter().any(|h| !h.focus && h.spot == spot && h.press == press) {
            return;
        }
        let area = self.rect_of(spot).unwrap_or_default();
        let mut undo = Vec::new();
        self.perform(spot, r, Some(&mut undo));
        self.held.push(Held { spot, press, focus: false, area, undo, transition: r.transition });
    }

    fn hold_focus(&mut self, spot: Spot, r: &Reaction) {
        let mut undo = Vec::new();
        self.perform(spot, r, Some(&mut undo));
        self.held.push(Held { spot, press: false, focus: true, area: Rect::default(), undo, transition: r.transition });
    }

    /// Takes back what the interactions that `which` picks did.
    fn release(&mut self, which: impl Fn(&Held) -> bool) -> bool {
        let (gone, kept): (Vec<Held>, Vec<Held>) = std::mem::take(&mut self.held).into_iter().partition(which);
        self.held = kept;
        let any = !gone.is_empty();
        for h in gone.into_iter().rev() {
            self.take_back(h);
        }
        any
    }

    /// Finds out what the pointer is over now.
    fn hover(&mut self) {
        if self.motion.as_ref().is_some_and(|m| m.reach > Reach::Inside) {
            return;
        }
        let hits = self.pointer.map(|p| self.hits(p).0).unwrap_or_default();
        let before = std::mem::replace(&mut self.hovered, hits.clone());
        let left: Vec<Spot> = before.iter().filter(|s| !hits.contains(s)).copied().collect();
        let keep: Vec<bool> = self.held.iter().map(|h| h.press || h.focus || self.stays(h, &hits)).collect();
        let mut keep = keep.into_iter();
        let ends: HashSet<Spot> = self.held.iter().filter(|_| !keep.next().unwrap_or(true)).map(|h| h.spot).collect();
        if !ends.is_empty() {
            self.release(|h| !h.press && !h.focus && ends.contains(&h.spot));
        }
        for spot in left {
            if self.is_shown(spot) {
                self.fire_at(spot, &|t| matches!(t, Trigger::MouseLeave { .. }));
            }
        }
        for spot in hits.into_iter().filter(|s| !before.contains(s)) {
            if !self.is_shown(spot) {
                continue;
            }
            self.fire_at(spot, &|t| matches!(t, Trigger::MouseEnter { .. }));
            if let Some((spot, r)) = self.first(&[spot], &|t| *t == Trigger::WhileHovering).filter(|(s, _)| self.is_shown(*s)) {
                self.hold(spot, &r, false);
            }
        }
    }

    /// Whether the pointer still counts as over the layer, also when hovering took it away or covered it.
    fn stays(&self, h: &Held, hits: &[Spot]) -> bool {
        let Some(p) = self.pointer else { return false };
        let own = |undo: &Undo| matches!(undo, Undo::Overlay(v) if hits.iter().any(|s| s.0 == *v));
        hits.contains(&h.spot) || h.undo.iter().any(own) || self.rect_of(h.spot).unwrap_or(h.area).contains(p)
    }

    /// Starts what a drag in this direction leads to.
    fn drag(&mut self, hits: &[Spot], by: Vec2) -> bool {
        let fits = |r: &Reaction| {
            let way = r.transition.and_then(|t| direction_of(t.kind)).map(stage::way);
            way.is_none_or(|w| w.x * by.x + w.y * by.y > by.x.hypot(by.y) * 0.7)
        };
        let of = |s: &Spot| prototype_of(&self.ed.doc, s.1).reactions.iter().find(|r| r.trigger == Trigger::OnDrag && fits(r)).cloned();
        let Some((spot, r)) = hits.iter().find_map(|s| of(s).map(|r| (*s, r))) else { return false };
        self.perform(spot, &r, None);
        true
    }

    // ----- scrolling

    fn area(&self, frame: NodeId) -> ScrollArea {
        let shown = std::iter::once(self.base.frame).chain(self.overlays.iter().map(|o| o.shown.frame));
        let alone = shown.into_iter().any(|f| f == frame);
        stage::scroll_area(&self.ed.doc, frame, alone.then(|| self.size()))
    }

    /// The innermost frame under the pointer that can still move this way.
    fn scroller(&self, hits: &[Spot], by: Vec2) -> Option<NodeId> {
        let across = by.x.abs() > by.y.abs();
        let mut able = hits.iter().map(|s| s.1).filter(|id| self.ed.doc.get(*id).is_some_and(|n| n.kind.frame_props().is_some()));
        able.find(|id| {
            let (area, at) = (self.area(*id), self.scroll_of(*id));
            let next = area.clamp(Vec2::new(at.x + by.x, at.y + by.y));
            if across { next.x != at.x } else { next.y != at.y }
        })
    }

    /// How far a frame is scrolled.
    pub fn scroll_of(&self, frame: NodeId) -> Vec2 {
        let at = match self.glides.iter().find(|g| g.frame == frame) {
            Some(g) => {
                let p = ease(&g.easing, progress(g.start, g.end, self.now));
                Vec2::new(g.from.x + (g.to.x - g.from.x) * p, g.from.y + (g.to.y - g.from.y) * p)
            }
            None => self.scroll.get(&frame).copied().unwrap_or(Vec2::ZERO),
        };
        self.area(frame).clamp(at)
    }

    fn scroll_by(&mut self, frame: NodeId, by: Vec2) -> bool {
        let at = self.scroll_of(frame);
        let to = self.area(frame).clamp(Vec2::new(at.x + by.x, at.y + by.y));
        self.glides.retain(|g| g.frame != frame);
        self.scroll.insert(frame, to);
        if to != at {
            self.touch();
        }
        to != at
    }

    fn scroll_to(&mut self, dest: NodeId, offset: Vec2, t: Option<Transition>) {
        let doc = &self.ed.doc;
        let mut frames = Vec::new();
        let (mut at, mut next) = (Affine::IDENTITY, doc.get(dest));
        while let Some(n) = next {
            if n.id != dest && n.kind.frame_props().is_some() {
                frames.push((n.id, at.translation()));
            }
            at = n.transform * at;
            next = n.parent.and_then(|p| doc.get(p));
        }
        for (frame, p) in frames {
            let area = self.area(frame);
            if area.range == Vec2::ZERO {
                continue;
            }
            let from = self.scroll_of(frame);
            let to = area.clamp(Vec2::new(p.x - offset.x, p.y - offset.y));
            self.glides.retain(|g| g.frame != frame);
            match t.map(|t| (t.easing, length(&t))).filter(|(_, ms)| *ms > 0. && from != to) {
                Some((easing, ms)) => self.glides.push(Glide { frame, from, to, easing, start: self.now, end: self.now + ms }),
                None => _ = self.scroll.insert(frame, to),
            }
        }
    }

    // ----- interactions

    fn is_shown(&self, spot: Spot) -> bool {
        let shown = std::iter::once(&self.base).chain(self.overlays.iter().map(|o| &o.shown)).find(|s| s.visit == spot.0);
        shown.is_some_and(|s| s.frame == spot.1 || self.ed.doc.is_ancestor(s.frame, spot.1))
    }

    fn rect_of(&self, spot: Spot) -> Option<Rect> {
        let sheets = self.sheets();
        let mut out = None;
        for t in sheets.iter().filter(|s| s.visit == spot.0).flat_map(|s| &s.trees) {
            stage::each(t, Affine::IDENTITY, &mut |t, r| {
                if t.key.part == Part::Layer && t.key.id == spot.1 {
                    out = Some(r);
                }
                out.is_none()
            });
        }
        out
    }

    /// Runs the actions of an interaction and starts its transition.
    /// With `undo`, collects what is needed to take it back.
    fn perform(&mut self, spot: Spot, r: &Reaction, undo: Option<&mut Vec<Undo>>) -> bool {
        let from = self.leaving();
        let mut done = Outcome::default();
        self.act(spot, &r.actions, r.transition, &mut done, 0);
        if let Some(undo) = undo {
            *undo = std::mem::take(&mut done.undo);
        }
        let transition = match r.transition {
            // An overlay that is told to move in while it closes can only mean out.
            Some(t) if done.closes && matches!(t.kind, TransitionKind::MoveIn(_) | TransitionKind::SlideIn(_)) => {
                let d = direction_of(t.kind).unwrap_or_default();
                Some(Transition { kind: TransitionKind::MoveOut(d), ..t })
            }
            t => t.or(done.way),
        };
        self.begin(from, done.reach, transition);
        done.reach > Reach::Nothing
    }

    fn take_back(&mut self, h: Held) {
        let from = self.leaving();
        let mut reach = Reach::Nothing;
        for u in h.undo.into_iter().rev() {
            match u {
                Undo::Variant { instance, was } => {
                    if self.ed.doc.get(instance).is_some_and(|n| instance_component(n).is_some()) && self.ed.swap_instance(instance, was).is_ok() {
                        reach = reach.max(Reach::Inside);
                    }
                }
                Undo::Overlay(visit) => {
                    if let Some(at) = self.overlays.iter().position(|o| o.shown.visit == visit) {
                        self.overlays.truncate(at);
                        reach = reach.max(Reach::Overlays);
                    }
                }
                Undo::Frame(visit) => {
                    if self.base.visit == visit
                        && let Some(entry) = self.history.pop()
                    {
                        self.enter(entry);
                        reach = Reach::Frame;
                    }
                }
                Undo::Variable { id, mode, was } => {
                    if let Some(v) = self.ed.doc.variables.get_mut(&id) {
                        match was {
                            Some(value) => _ = v.values.insert(mode, value),
                            None => _ = v.values.remove(&mode),
                        }
                        self.reflow([id].into());
                        reach = reach.max(Reach::Inside);
                    }
                }
                Undo::Mode { collection, was } => {
                    for (page, mode) in was {
                        if let Some(n) = self.ed.doc.get_mut(page) {
                            match mode {
                                Some(m) => _ = n.variables.modes.insert(collection.clone(), m),
                                None => _ = n.variables.modes.remove(&collection),
                            }
                        }
                    }
                    self.reflow_collection(&collection);
                    reach = reach.max(Reach::Inside);
                }
            }
        }
        let back = |t: Transition| Transition { kind: stage::reverse(t.kind), ..t };
        self.begin(from, reach, h.transition.map(back));
    }

    /// What is on the screen now, for the transition that may follow.
    fn leaving(&self) -> Vec<Sheet> {
        match &self.motion {
            Some(m) if m.start == self.now => m.from.clone(),
            Some(m) if m.reach == Reach::Inside && m.kind == TransitionKind::SmartAnimate => self.blended(m),
            _ => self.sheets(),
        }
    }

    fn begin(&mut self, from: Vec<Sheet>, reach: Reach, transition: Option<Transition>) {
        if reach == Reach::Nothing {
            return;
        }
        let running = self.motion.take();
        let moves = transition.is_some_and(|t| length(&t) > 0.);
        if reach == Reach::Inside && !moves {
            // What is on its way arrives at what there is now.
            self.motion = running;
        } else if let Some(t) = transition.filter(|t| length(t) > 0.) {
            // Two interactions at once are one change, as large as the larger of them.
            let reach = running.filter(|m| m.start == self.now).map_or(reach, |m| m.reach.max(reach));
            self.motion = Some(Motion { reach, kind: t.kind, easing: t.easing, start: self.now, end: self.now + length(&t), from });
        }
        self.touch();
        self.arm();
    }

    fn act(&mut self, spot: Spot, actions: &[Action], t: Option<Transition>, done: &mut Outcome, depth: usize) {
        if depth > 32 {
            return;
        }
        for a in actions {
            match a {
                Action::Navigate { dest, preserve_scroll } => {
                    let Some(dest) = self.screen(*dest).filter(|d| *d != self.base.frame || !self.overlays.is_empty()) else { continue };
                    let kept = self.scroll_of(self.base.frame);
                    let entry = Entry { frame: self.base.frame, scroll: self.scroll.clone(), transition: t };
                    let same = dest == self.base.frame;
                    self.enter(Entry { frame: dest, scroll: HashMap::new(), transition: None });
                    if *preserve_scroll || same {
                        self.scroll.insert(dest, kept);
                    }
                    if !same {
                        self.history.push(entry);
                        if self.history.len() > MAX_HISTORY {
                            self.history.remove(0);
                        }
                        done.undo.push(Undo::Frame(self.base.visit));
                    }
                    done.reach = Reach::Frame;
                }
                Action::Back => {
                    let Some(entry) = self.history.pop() else { continue };
                    done.way = entry.transition.map(|t| Transition { kind: stage::reverse(t.kind), ..t });
                    self.enter(entry);
                    done.reach = Reach::Frame;
                }
                Action::OpenOverlay { dest, position, offset, close_on_click_outside, background } => {
                    let Some(dest) = self.screen(*dest).filter(|d| self.overlays.last().is_none_or(|o| o.shown.frame != *d)) else { continue };
                    if self.overlays.len() >= MAX_OVERLAYS {
                        continue;
                    }
                    let trigger = self.rect_of(spot).unwrap_or_default();
                    let shown = self.visit(dest);
                    self.overlays.push(Overlay {
                        shown,
                        position: *position,
                        offset: *offset,
                        trigger,
                        close_outside: *close_on_click_outside,
                        background: *background,
                        transition: t,
                    });
                    done.undo.push(Undo::Overlay(shown.visit));
                    done.reach = done.reach.max(Reach::Overlays);
                }
                Action::SwapOverlay { dest } => {
                    let Some(dest) = self.screen(*dest) else { continue };
                    let own = self.overlays.iter().position(|o| o.shown.visit == spot.0).or(self.overlays.len().checked_sub(1));
                    // Without an overlay to take the place of there is nothing to swap.
                    let Some(at) = own.filter(|at| self.overlays[*at].shown.frame != dest) else { continue };
                    self.overlays.truncate(at + 1);
                    let shown = self.visit(dest);
                    self.overlays[at].shown = shown;
                    done.reach = done.reach.max(Reach::Overlays);
                }
                Action::CloseOverlay => {
                    let own = self.overlays.iter().position(|o| o.shown.visit == spot.0).or(self.overlays.len().checked_sub(1));
                    let Some(at) = own else { continue };
                    done.way = self.overlays[at].transition.map(|t| Transition { kind: stage::reverse(t.kind), ..t });
                    done.closes = true;
                    self.overlays.truncate(at);
                    done.reach = done.reach.max(Reach::Overlays);
                }
                Action::ScrollTo { dest, offset } => {
                    if self.ed.doc.get(*dest).is_some() {
                        self.scroll_to(*dest, *offset, t);
                        self.touch();
                    }
                }
                Action::OpenUrl { url, .. } => {
                    if let Some(url) = web_address(url)
                        && self.links.len() < 16
                    {
                        self.links.push(url.into());
                    }
                }
                Action::ChangeTo { dest } => {
                    let doc = &self.ed.doc;
                    let set = variant_set(doc, *dest);
                    let around = std::iter::successors(doc.get(spot.1), |n| n.parent.and_then(|p| doc.get(p)));
                    let mut copies = around.filter_map(|n| instance_component(n).map(|c| (n.id, c)));
                    let Some((instance, was)) = copies.find(|(_, c)| set.is_some() && variant_set(doc, *c) == set).filter(|(_, c)| c != dest) else {
                        continue;
                    };
                    if self.ed.swap_instance(instance, *dest).is_ok() {
                        done.undo.push(Undo::Variant { instance, was });
                        done.reach = done.reach.max(Reach::Inside);
                    }
                }
                Action::SetVariable { variable, value } => {
                    let doc = &self.ed.doc;
                    let Some(v) = doc.variables.get(variable) else { continue };
                    let Some(value) = value.eval(&|id| self.value(spot.1, id)).ok().and_then(|x| x.to_variable_value(v.kind)) else { continue };
                    let Some(mode) = doc.variable_mode(spot.1, &v.collection) else { continue };
                    if matches!(value, VariableValue::Number(n) if !n.is_finite() || n.abs() > 1e6) || v.values.get(&mode) == Some(&value) {
                        continue;
                    }
                    let was = self.ed.doc.variables.get_mut(variable).and_then(|v| v.values.insert(mode.clone(), value));
                    done.undo.push(Undo::Variable { id: variable.clone(), mode, was });
                    self.reflow([variable.clone()].into());
                    done.reach = done.reach.max(Reach::Inside);
                }
                Action::SetVariableMode { collection, mode } => {
                    let known = self.ed.doc.variable_collections.get(collection).is_some_and(|c| c.modes.iter().any(|m| m.id == *mode));
                    if !known {
                        continue;
                    }
                    let mut was = Vec::new();
                    for page in self.ed.doc.pages.clone() {
                        if let Some(n) = self.ed.doc.get_mut(page) {
                            was.push((page, n.variables.modes.insert(collection.clone(), mode.clone())));
                        }
                    }
                    done.undo.push(Undo::Mode { collection: collection.clone(), was });
                    self.reflow_collection(collection);
                    done.reach = done.reach.max(Reach::Inside);
                }
                Action::Conditional { branches, otherwise } => {
                    let holds = |e: &vds_doc::Expression| e.eval_bool(&|id| self.value(spot.1, id)).unwrap_or(false);
                    let then = branches.iter().find(|(e, _)| holds(e)).map_or(otherwise, |(_, b)| b);
                    self.act(spot, then, t, done, depth + 1);
                }
                Action::CheckForm => {
                    done.reach = done.reach.max(Reach::Inside);
                    if !self.check_form(spot) {
                        break;
                    }
                }
                Action::MediaControl { .. } | Action::Animation { .. } => {}
            }
        }
    }

    fn value(&self, at: NodeId, variable: &str) -> Option<ExprValue> {
        self.ed.doc.resolve_variable(at, variable).as_ref().map(ExprValue::from)
    }

    fn reflow_collection(&mut self, collection: &str) {
        let vars = self.ed.doc.variables.values().filter(|v| v.collection == collection).map(|v| v.id.clone()).collect();
        self.reflow(vars);
    }

    fn reflow(&mut self, vars: HashSet<String>) {
        let mut all = vars.clone();
        // Variables that stand for one of these change with it.
        for _ in 0..16 {
            let more: Vec<String> = self
                .ed
                .doc
                .variables
                .values()
                .filter(|v| !all.contains(&v.id) && v.values.values().any(|x| matches!(x, VariableValue::Alias(a) if all.contains(a))))
                .map(|v| v.id.clone())
                .collect();
            if more.is_empty() {
                break;
            }
            all.extend(more);
        }
        let nodes = bound_nodes(&self.ed.doc, &all);
        reflow_bound(&mut self.ed.doc, &all, &nodes);
    }

    /// The frame to show for a link, or `None` if it is gone or has no size.
    fn screen(&self, dest: NodeId) -> Option<NodeId> {
        let doc = &self.ed.doc;
        screen_of(doc, dest).filter(|d| doc.get(*d).is_some_and(|n| n.size.x > 0. && n.size.y > 0.))
    }

    fn visit(&mut self, frame: NodeId) -> Shown {
        self.visits += 1;
        let mut inside = Vec::new();
        self.ed.doc.walk(frame, |n, _| inside.push(n.id));
        for id in inside {
            self.scroll.remove(&id);
            self.glides.retain(|g| g.frame != id);
        }
        Shown { visit: self.visits, frame }
    }

    fn enter(&mut self, to: Entry) {
        self.overlays.clear();
        self.base = self.visit(to.frame);
        self.glides.clear();
        self.scroll = to.scroll;
    }

    fn dismiss(&mut self, visit: u64) -> bool {
        let Some(frame) = self.overlays.iter().find(|o| o.shown.visit == visit).map(|o| o.shown.frame) else { return false };
        let close = Reaction { trigger: Trigger::OnClick, actions: vec![Action::CloseOverlay], transition: None };
        self.perform((visit, frame), &close, None)
    }

    /// Starts the delays of layers that just came and stops those of layers that went.
    fn arm(&mut self) {
        let from = self.motion.as_ref().map_or(self.now, |m| m.end);
        let shown: Vec<Shown> = std::iter::once(self.base).chain(self.overlays.iter().map(|o| o.shown)).collect();
        self.films.retain(|visit, _| shown.iter().any(|s| s.visit == *visit));
        for s in shown {
            if !self.films.contains_key(&s.visit) && stage::moves(&self.ed.doc, s.frame) {
                let line = self.ed.doc.page_of(s.frame).map(|p| self.ed.doc.timeline(p)).unwrap_or_default();
                let linked = prototype_of(&self.ed.doc, s.frame).scroll_linked;
                self.films.insert(s.visit, Film { begin: from, line, linked });
            }
        }
        let mut now = HashMap::new();
        let mut new = Vec::new();
        for sheet in self.sheets() {
            for t in &sheet.trees {
                stage::each(t, Affine::IDENTITY, &mut |t, _| {
                    let spot = (sheet.visit, t.key.id);
                    if t.key.part != Part::Layer || now.contains_key(&spot) {
                        return true;
                    }
                    let copy = self.ed.doc.get(spot.1).and_then(instance_component);
                    now.insert(spot, copy);
                    if self.armed.get(&spot) != Some(&copy) {
                        let delays = prototype_of(&self.ed.doc, spot.1);
                        for r in &delays.reactions {
                            if let Trigger::AfterDelay { delay_ms } = r.trigger {
                                new.push(Timer { at: from + f64::from(delay_ms), spot, reaction: r.clone(), hovered: false, held: false });
                            }
                        }
                    }
                    true
                });
            }
        }
        let same =
            |t: &Timer| now.contains_key(&t.spot) && (!matches!(t.reaction.trigger, Trigger::AfterDelay { .. }) || self.armed.get(&t.spot) == now.get(&t.spot));
        self.timers.retain(same);
        self.timers.extend(new);
        self.armed = now;
        self.hovered.retain(|s| self.armed.contains_key(s));
    }

    // ----- what to draw

    /// The frame and the overlays as they are without any transition.
    fn sheets(&self) -> Vec<Sheet> {
        let (doc, size) = (&self.ed.doc, self.size());
        let layers = |shown: &Shown, slot: u32, at: &dyn Fn(Vec2) -> Vec2| {
            let film = self.films.get(&shown.visit);
            let time = film.map(|f| match f.linked {
                true => {
                    let range = self.area(shown.frame).range.y;
                    let done = if range > 0. { self.scroll_of(shown.frame).y / range } else { 0. };
                    done * f.line.duration_ms as f32
                }
                false => f.line.playback_time((self.now - f.begin).max(0.) as f32),
            });
            let mut t = stage::layers(doc, shown.frame, slot, Some(size), time, &|id| self.scroll_of(id))?;
            let p = at(t.node.size);
            t.node.transform = Affine::translate(p.x, p.y);
            Some(t)
        };
        let middle = |s: Vec2| Vec2::new(((size.x - s.x) / 2.).max(0.), ((size.y - s.y) / 2.).max(0.));
        let mut out = vec![Sheet { visit: self.base.visit, trees: layers(&self.base, 0, &middle).into_iter().collect() }];
        for (i, o) in self.overlays.iter().enumerate() {
            let slot = i as u32 + 1;
            let mut trees: Vec<Tree> = o.background.map(|c| stage::dimmer(slot, o.shown.frame, size, c)).into_iter().collect();
            trees.extend(layers(&o.shown, slot, &|s| stage::overlay_origin(o.position, o.offset, s, size, o.trigger)));
            out.push(Sheet { visit: o.shown.visit, trees });
        }
        out
    }

    fn progress(&self, m: &Motion) -> f32 {
        ease(&m.easing, progress(m.start, m.end, self.now))
    }

    /// The sheets on the way of a smart transition, the ones that leave on top.
    fn blended(&self, m: &Motion) -> Vec<Sheet> {
        let (p, live) = (self.progress(m), self.sheets());
        let mut out = Vec::new();
        for (i, to) in live.iter().enumerate() {
            let from = if i == 0 { m.from.first() } else { m.from.iter().skip(1).find(|s| s.visit == to.visit) };
            let mut trees = Vec::new();
            match (from.and_then(Sheet::root), to.root()) {
                (Some(a), Some(b)) => {
                    let behind = |s: &Sheet| s.trees.split_last().map(|(_, rest)| rest.to_vec()).unwrap_or_default();
                    trees = smart::blend(&from.map(behind).unwrap_or_default(), &behind(to), p);
                    smart::between(a, b, p, &mut trees);
                }
                _ => trees.extend(to.trees.iter().map(|t| t.clone().faded(p))),
            }
            out.push(Sheet { visit: to.visit, trees });
        }
        for s in m.from.iter().skip(1).filter(|s| live.iter().skip(1).all(|l| l.visit != s.visit)) {
            out.push(Sheet { visit: s.visit, trees: s.trees.iter().filter_map(|t| t.leaving(1. - p)).collect() });
        }
        out
    }

    fn drawn(&self) -> Vec<Tree> {
        let Some(m) = &self.motion else { return self.sheets().into_iter().flat_map(|s| s.trees).collect() };
        let smart = m.kind == TransitionKind::SmartAnimate;
        if smart && m.reach != Reach::Overlays {
            return self.blended(m).into_iter().flat_map(|s| s.trees).collect();
        }
        let (p, size, live) = (self.progress(m), self.size(), self.sheets());
        let whole = Rect::new(0., 0., size.x, size.y);
        let old = |trees: &[Tree]| trees.iter().filter_map(|t| t.leaving(1.)).collect::<Vec<_>>();
        if m.reach != Reach::Overlays {
            let kind = if m.reach == Reach::Inside { TransitionKind::Dissolve } else { m.kind };
            let (mut out, into, over) = stage::poses(kind, p, size, whole, whole);
            // What is covered in the end can stay as it is until then.
            if kind == TransitionKind::Dissolve && live.first().and_then(Sheet::root).is_some_and(|t| stage::covers(t, size)) {
                out.opacity = 1.;
            }
            let from: Vec<Tree> = m.from.iter().flat_map(|s| old(&s.trees)).collect();
            let from = stage::bundle(Part::Out, size, out, from);
            let to = stage::bundle(Part::In, size, into, live.into_iter().flat_map(|s| s.trees).collect());
            return if over { vec![from, to] } else { vec![to, from] };
        }
        let same = m.from.iter().zip(&live).take_while(|(a, b)| a.visit == b.visit).count();
        let mut trees: Vec<Tree> = live[..same].iter().flat_map(|s| s.trees.clone()).collect();
        let (gone, new) = (&m.from[same..], &live[same..]);
        if smart && let ([a], [b]) = (gone, new) {
            trees.extend(smart::blend(&a.trees[..a.trees.len().max(1) - 1], &b.trees[..b.trees.len().max(1) - 1], p));
            if let (Some(a), Some(b)) = (a.root(), b.root()) {
                smart::between(a, b, p, &mut trees);
            }
            return trees;
        }
        let place = |s: &[Sheet]| s.last().map(Sheet::rect).unwrap_or_default();
        let (out, into, over) = stage::poses(m.kind, p, size, place(gone), place(new));
        // The dimmer stays where it is and only fades, unless the other one has it too.
        let swap = !gone.is_empty() && !new.is_empty();
        let group = |part, pose: Pose, sheets: &[Sheet], dim: f32| {
            let mut dimmers = Vec::new();
            let mut roots = Vec::new();
            for t in sheets.iter().flat_map(|s| &s.trees) {
                let t = if part == Part::Out { t.leaving(1.) } else { Some(t.clone()) };
                match t {
                    Some(t) if t.key.part == Part::Backdrop => dimmers.push(t.faded(dim)),
                    t => roots.extend(t),
                }
            }
            (dimmers, (!roots.is_empty()).then(|| stage::bundle(part, size, pose, roots)))
        };
        let (dim_out, out) = group(Part::Out, out, gone, if swap { 0. } else { 1. - p });
        let (dim_in, into) = group(Part::In, into, new, if swap { 1. } else { p });
        trees.extend(dim_out.into_iter().chain(dim_in));
        trees.extend(if over { [out, into] } else { [into, out] }.into_iter().flatten());
        trees
    }

    /// The layers to draw now. Layers keep their ids from one scene to the next.
    pub fn scene(&mut self) -> &Scene {
        let scene = match self.scene.take() {
            Some(scene) => scene,
            None => self.build(),
        };
        self.scene.insert(scene)
    }

    fn build(&mut self) -> Scene {
        let (trees, size) = (self.drawn(), self.size());
        let color = self.ed.doc.prototype_device.background.unwrap_or(Color::BLACK);
        let mut doc = Document::new("Prototype");
        doc.images = self.ed.doc.images.clone();
        let page = doc.add_page("Prototype");
        if let Some(p) = doc.get_mut(page) {
            p.kind = NodeKind::Page { background: color };
        }
        let mut screen = stage::bundle(Part::Layer, size, Pose { offset: Vec2::ZERO, opacity: 1. }, trees);
        screen.node.name = "Screen".into();
        screen.node.kind = NodeKind::Frame(vds_doc::FrameProps { clips_content: true, ..Default::default() });
        if self.device.is_some() {
            screen.node.fills = vec![Paint::solid(color)];
        }
        self.put(&mut doc, screen, page);
        Scene { doc, page, size, rev: self.rev }
    }

    fn put(&mut self, doc: &mut Document, tree: Tree, parent: NodeId) {
        let next = NodeId(self.ids.len() as u64 + FIRST_ID);
        let id = *self.ids.entry((tree.key, tree.old)).or_insert(next);
        stage::insert(doc, tree.node, id, parent);
        for kid in tree.kids {
            self.put(doc, kid, id);
        }
    }

    /// The screen as pixels, `scale` pixels for each unit.
    pub fn render(&mut self, scale: f32) -> Option<Pixmap> {
        let scale = if scale.is_finite() { scale.clamp(0.05, 8.) } else { 1. };
        let size = self.size();
        let (w, h) = ((size.x * scale).round().max(1.), (size.y * scale).round().max(1.));
        if (w * h).is_nan() || w * h > MAX_PIXELS {
            return None;
        }
        let mut pixels = Pixmap::new(w as u32, h as u32)?;
        let scene = self.scene();
        vds_render::render_page(&scene.doc, scene.page, &vds_render::Viewport { offset: Vec2::ZERO, zoom: scale, dpr: 1. }, &mut pixels);
        Some(pixels)
    }
}

fn is_click(t: &Trigger) -> bool {
    matches!(t, Trigger::OnClick | Trigger::OnDrag | Trigger::WhilePressing | Trigger::MouseDown { .. } | Trigger::MouseUp { .. })
}

/// How long a transition takes, in milliseconds. A spring takes as long as it needs to come to rest.
pub fn length(t: &Transition) -> f64 {
    match t.easing {
        Easing::Spring { mass, stiffness, damping } if t.duration_ms > 0 => f64::from(motion::spring_settle_secs(mass, stiffness, damping)) * 1000.,
        _ => f64::from(t.duration_ms),
    }
}

fn progress(start: f64, end: f64, now: f64) -> f32 {
    if end > start { ((now - start) / (end - start)).clamp(0., 1.) as f32 } else { 1. }
}

/// The control points of a curve as CSS has them. Springs and straight lines have none.
pub fn control_points(e: &Easing) -> Option<[f32; 4]> {
    Some(match e {
        Easing::Linear | Easing::Spring { .. } => return None,
        Easing::EaseIn => [0.42, 0., 1., 1.],
        Easing::EaseOut => [0., 0., 0.58, 1.],
        Easing::EaseInOut => [0.42, 0., 0.58, 1.],
        Easing::EaseInBack => [0.36, 0., 0.66, -0.56],
        Easing::EaseOutBack => [0.34, 1.56, 0.64, 1.],
        Easing::EaseInOutBack => [0.68, -0.6, 0.32, 1.6],
        Easing::Bezier(c) => *c,
    })
}

/// How far along the curve is at `t` from 0 to 1. May go past the ends.
pub fn ease(e: &Easing, t: f32) -> f32 {
    let t = if t.is_finite() { t.clamp(0., 1.) } else { 1. };
    if t <= 0. || t >= 1. {
        return t;
    }
    let v = match e {
        Easing::Spring { mass, stiffness, damping } => {
            motion::spring_at(*mass, *stiffness, *damping, t * motion::spring_settle_secs(*mass, *stiffness, *damping))
        }
        e => control_points(e).map_or(t, |c| motion::cubic_bezier(c, t)),
    };
    if v.is_finite() { v } else { t }
}

#[cfg(test)]
mod tests;
