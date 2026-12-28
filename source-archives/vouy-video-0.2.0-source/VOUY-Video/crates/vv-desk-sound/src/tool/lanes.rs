//! The film beside the rows of the tracks: the ruler with the pictures, a lane for each sound track with the waves and
//! levels of its clips, and the playhead over all of it. Only what is seen is drawn, however long the film is.

use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, Bounds, ContentMask, Context, CursorStyle, DragMoveEvent, Entity, Hsla, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, Render, ScrollDelta, ScrollEvent,
    SharedString, TextRun, Window, canvas, div, fill, font, outline, point, prelude::*, px,
};
use vv_core::model::{Clip, Content, MediaKind, Project, Sequence, Track, TrackKind, TrackRole};
use vv_core::{Command, Id};

use super::menus;
use super::sums::{self, Grip, Line, Place, View};
use super::waves;
use crate::draw::{area, wide};
use crate::edits::sounds_from;
use crate::hand::{self, Hand};
use crate::names::{clip_name, length_name};
use crate::pictures::Thumbs;
use crate::stills::{Scene, View as Shot, stills};
use crate::sound::place::{Draft, brought, drop_sounds, lands_on};
use crate::state::{AppEvent, Dragged, Pick, Selection, app, transport};
use crate::theme::{BW, BW_SEL, ClipLook, O_OFF, R_CLIP, R_SEL, Sizes, Theme, Type};
use crate::ui::{Phase, PointerAt, Tone, toast, Scroller, pointer_area};
use crate::ui::Track as Pointer;
use crate::waves::WaveStore;
use crate::{prefs, stretch};

type Area = Bounds<Pixels>;

/// From this height on a clip shows its name, and the name is so high.
const NAMED: f32 = 34.;
const NAME: f32 = 15.;
/// A wheel step in pixels.
const LINE: f32 = 40.;
/// How far from a line or a point the pointer still takes it.
const NEAR: f32 = 4.;
/// A drag of so many pixels takes a level through the whole scale. Lanes are low, so this is more than their height.
const PULL: f32 = 54.;

pub fn heights(cx: &App) -> (f32, f32, f32) {
    if Sizes::get(cx).small { (26., 20., 2.) } else { (34., 22., 4.) }
}

/// The ruler and the pictures under it, with the air below.
pub fn top_tall(cx: &App) -> f32 {
    let z = Sizes::get(cx);
    f32::from(z.h_ruler) + if z.small { 20. + 4. } else { 24. + 6. }
}

/// The wave of a clip in a lane: its top and height.
fn wave_area(tall: f32) -> (f32, f32) {
    if tall >= NAMED { (NAME, tall - NAME - 3.) } else { (3., tall - 6.) }
}

struct Held {
    grip: Grip,
    base: Arc<Sequence>,
    chosen: Vec<Id>,
    moved: bool,
    /// The place of the pointer and what it says there.
    at: Point<Pixels>,
    says: String,
}

/// A sound that is held over the lanes and not dropped yet.
struct Guest {
    /// The lane the pointer is on, and the lane it will lie on. Nothing when it gets a new track.
    on: Id,
    lane: Option<Id>,
    role: TrackRole,
    start: i64,
    frames: i64,
    name: SharedString,
    says: SharedString,
    refused: bool,
}

/// Moves a stretch so that its beginning or its end lies on the nearest of these frames, when one is near.
fn catch(points: impl Iterator<Item = i64>, at: i64, frames: i64, near: f64) -> i64 {
    let by = points.flat_map(|p| [p - at, p - at - frames]).filter(|d| d.abs() as f64 <= near && at + d >= 0).min_by_key(|d| d.abs());
    at + by.unwrap_or(0)
}

/// What the views of the tool share.
pub struct Board {
    pub view: View,
    pub places: Vec<Place>,
    pub folded: Vec<TrackRole>,
    pub scroller: Scroller,
    pub project: Arc<Project>,
    pub sequence: Arc<Sequence>,
    waves: WaveStore,
    thumbs: Thumbs,
    held: Option<Held>,
    guest: Option<Guest>,
    /// What the pointer is over: a line or a point.
    over: Option<Grip>,
    pub open: bool,
    frame: i64,
    /// The heights the places were worked out with.
    set: (f32, f32, f32),
    selected: Selection,
    pub shown_at: Rc<Cell<Bounds<Pixels>>>,
}

impl Board {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let state = app(cx);
        let s = state.read(cx);
        let (project, sequence) = (s.project.clone(), s.sequence().clone());
        let selected = s.selection.clone();
        cx.observe(&state, |b, _, cx| {
            if b.follow(cx) {
                cx.notify();
            }
        })
        .detach();
        cx.observe(&transport(cx), |b, t, cx| {
            let (frame, playing) = (t.read(cx).frame, t.read(cx).playing);
            if frame == b.frame {
                return;
            }
            b.frame = frame;
            if b.open && b.held.is_none() && b.view.reveal(frame, playing, b.sequence.duration()) {
                b.tell(cx);
                cx.notify();
            }
        })
        .detach();
        // A picture or the waves of a file became ready.
        cx.subscribe(&state, |b: &mut Self, _, e: &AppEvent, cx| if matches!(e, AppEvent::Media(_)) {
            b.waves.recheck();
            if b.open {
                cx.notify();
            }
        }).detach();
        cx.observe_global::<Theme>(|_, cx| cx.notify()).detach();
        let mut b = Self {
            view: View { ppf: 0., x: 0., width: 0. },
            places: vec![],
            folded: vec![],
            scroller: Scroller::new(),
            project,
            sequence,
            waves: WaveStore::default(),
            thumbs: Thumbs::new(48),
            held: None,
            guest: None,
            over: None,
            open: true,
            frame: transport(cx).read(cx).frame,
            set: (0., 0., 0.),
            selected,
            shown_at: Rc::default(),
        };
        b.arrange(cx);
        b
    }

    /// Takes a new look at the film. True when something here is different.
    fn follow(&mut self, cx: &mut Context<Self>) -> bool {
        let state = app(cx);
        let s = state.read(cx);
        let open = s.frame.tool.as_deref() == Some("sound");
        let fresh = open && !std::mem::replace(&mut self.open, open);
        if fresh {
            // It begins where the timeline stands.
            self.view.ppf = 0.;
        }
        if !open {
            return false;
        }
        let other = self.sequence.id != s.sequence().id;
        let same = Arc::ptr_eq(&self.sequence, s.sequence()) && self.selected == s.selection && !fresh;
        if same {
            return false;
        }
        if !Arc::ptr_eq(&self.project, &s.project) {
            if self.project.media.len() != s.project.media.len() || other {
                let there: HashSet<Id> = s.project.media.iter().map(|m| m.id).collect();
                self.waves.keep(&there);
            }
            self.thumbs.recheck();
        }
        (self.project, self.sequence, self.selected) = (s.project.clone(), s.sequence().clone(), s.selection.clone());
        if other {
            self.view.ppf = 0.;
        }
        self.arrange(cx);
        true
    }

    fn arrange(&mut self, cx: &App) {
        self.set = heights(cx);
        self.places = sums::lines(&self.sequence, &self.folded, self.set);
    }

    pub fn turn(&mut self, role: TrackRole, cx: &mut Context<Self>) {
        match self.folded.iter().position(|r| *r == role) {
            Some(i) => _ = self.folded.remove(i),
            None => self.folded.push(role),
        }
        self.arrange(cx);
        cx.notify();
    }

    /// Takes the room there is, and the first time the stretch that the timeline shows.
    fn fit(&mut self, width: f32, cx: &mut App) {
        let duration = self.sequence.duration();
        if self.view.width == width && self.view.ppf > 0. {
            return;
        }
        let first = self.view.ppf <= 0.;
        let (from, to) = if first {
            let fps = self.sequence.settings.rate.fps();
            let near = |f: f64| (f - 23. * fps, f + 23. * fps);
            // A timeline that shows nearly the whole film says nothing about the place that matters.
            match stretch::of("timeline", cx).filter(|s| s.length() > 0. && s.length() < 120. * fps && (s.from..s.to).contains(&(self.frame as f64))) {
                Some(s) => (s.from, s.to),
                None => near(self.frame as f64),
            }
        } else {
            (self.view.frame(0.), self.view.frame(self.view.width))
        };
        self.view.width = width;
        self.view.show(from.max(0.), to.max(1.) - from.min(0.), duration);
        self.tell(cx);
    }

    fn tell(&self, cx: &mut App) {
        let at = self.view.stretch(self.sequence.duration());
        cx.defer(move |cx| stretch::show("sound", at, cx));
    }

    pub fn wheel(&mut self, e: &ScrollEvent, left: Pixels, cx: &mut Context<Self>) {
        let (dx, dy) = match e.delta {
            ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y)),
            ScrollDelta::Lines(p) => (p.x * LINE, p.y * LINE),
        };
        let duration = self.sequence.duration();
        let still = self.scroller.handle.max_offset().y <= px(0.5);
        if e.modifiers.secondary(cx) {
            self.view.zoom(1.0035_f64.powf((dy + dx) as f64), f32::from(e.position.x - left).max(0.), duration);
        } else if e.modifiers.shift || dx.abs() > dy.abs() || still {
            // Where all tracks can be seen there is nothing to scroll but time.
            self.view.scroll(-(dx + dy) as f64, duration);
        } else {
            return;
        }
        cx.stop_propagation();
        self.tell(cx);
        cx.notify();
    }

    /// Zooms with a key around the playhead.
    pub fn zoom(&mut self, factor: f64, cx: &mut Context<Self>) {
        let x = self.view.at(self.frame as f64);
        let x = if (0. ..=self.view.width).contains(&x) { x } else { self.view.width / 2. };
        self.view.zoom(factor, x, self.sequence.duration());
        self.tell(cx);
        cx.notify();
    }

    pub fn whole(&mut self, cx: &mut Context<Self>) {
        let d = self.sequence.duration();
        self.view.show(0., d as f64, d);
        self.tell(cx);
        cx.notify();
    }

    fn track(&self, id: Id) -> Option<&Arc<Track>> {
        self.sequence.track(id)
    }

    /// The line under a height, with the clip at a place from the left.
    fn at(&self, x: f32, y: f32) -> Option<(&Place, Option<&Arc<Clip>>)> {
        let p = self.places.iter().find(|p| y >= p.top && y < p.top + p.tall)?;
        let frame = self.view.frame(x).floor() as i64;
        let clip = match &p.line {
            Line::Track { track, .. } => self.track(*track).and_then(|t| clip_at(t, frame, self.view.ppf)),
            Line::Folded { tracks, .. } => tracks.iter().filter_map(|id| self.track(*id)).find_map(|t| clip_at(t, frame, self.view.ppf)),
        };
        Some((p, clip))
    }

    /// The line or the point under the pointer. `far` is how far from the line it may be.
    fn grip(&self, x: f32, y: f32, far: f32) -> Option<Grip> {
        let (p, Some(c)) = self.at(x, y)? else { return None };
        let Line::Track { track, .. } = &p.line else { return None };
        if self.track(*track).is_none_or(|t| t.locked) || c.duration as f64 * self.view.ppf < 24. {
            return None;
        }
        let (top, tall) = wave_area(p.tall);
        let line = |db: f64| p.top + top + sums::level_place(db) * tall;
        let start = self.view.at(c.start as f64);
        let point = sums::volume_points(c)
            .map(|(t, db)| (t, (start + (t as f64 * self.view.ppf) as f32 - x).abs(), (line(db) - y).abs()))
            .filter(|p| p.1 <= NEAR + 2. && p.2 <= NEAR + 2.)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((at, ..)) = point {
            return Some(Grip::Point { clip: c.id, at, fresh: false });
        }
        let at = (self.view.frame(x).round() as i64 - c.start).clamp(0, (c.duration - 1).max(0));
        let db = sums::volume_at(c, at as f64, self.sequence.settings.rate.fps());
        ((line(db) - y).abs() <= far).then_some(Grip::Line { clip: c.id, at })
    }

    fn hover(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let over = self.grip(x, y, NEAR);
        // Along a line it is the same line.
        let same = match (over, self.over) {
            (Some(Grip::Line { clip: a, .. }), Some(Grip::Line { clip: b, .. })) => a == b,
            (a, b) => a == b,
        };
        if !same {
            self.over = over;
            let say = over.map(|g| match g {
                Grip::Line { .. } => "Drag the line to set the level. Ctrl and a click add a keyframe.",
                Grip::Point { .. } => "Drag the keyframe. Shift keeps its time. Ctrl and a click take it away.",
            });
            hand::set(say.map(|s| Hand::Other(s.into())), &[], cx);
            cx.notify();
        }
    }

    /// Something is dragged. It is drawn where it would lie.
    fn drag_over(&mut self, at: Point<Pixels>, what: &Dragged, cx: &mut Context<Self>) {
        let b = self.shown_at.get();
        let next = b.contains(&at).then(|| self.guest_at((at.x - b.left()).into(), (at.y - b.top()).into(), what, cx)).flatten();
        if next.is_some() || self.guest.is_some() {
            self.guest = next;
            cx.notify();
        }
    }

    fn guest_at(&self, x: f32, y: f32, what: &Dragged, cx: &App) -> Option<Guest> {
        // Between two lanes it is still over the one above.
        let p = self.places.iter().rev().find(|p| y >= p.top)?;
        let (on, role) = match &p.line {
            Line::Track { track, role, .. } => (*track, *role),
            Line::Folded { role, tracks } => (*tracks.first()?, *role),
        };
        let q = &self.sequence;
        let at = (self.view.frame(x).round() as i64).max(0);
        let none = |says: &'static str| Guest { on, lane: None, role, start: at, frames: 0, name: "".into(), says: says.into(), refused: true };
        let (role, frames, name) = match what {
            Dragged::Other { on_clip: false, seconds, name, role: Some(role), .. } if role.kind() == TrackKind::Audio => (*role, q.settings.rate.frames(*seconds).max(1), name.clone()),
            Dragged::Media(_) | Dragged::Part { .. } => {
                let Some(list) = brought(&self.project, what) else { return Some(none("It has no sound")) };
                let name = if let [one] = &list[..] { self.project.media(one.0).map_or(String::new(), |m| m.name.clone()) } else { format!("{} sounds", list.len()) };
                (role, list.iter().map(|x| x.2).sum(), name)
            }
            _ => return Some(none("Only sounds go here")),
        };
        let start = if prefs::get(cx).snapping && self.view.ppf > 0. {
            let edges = q.tracks.iter().flat_map(|t| t.clips.iter()).flat_map(|c| [c.start, c.end()]);
            catch(edges.chain([0, self.frame]), at, frames, 8. / self.view.ppf)
        } else {
            at
        };
        let lane = lands_on(&self.project, on, role, start, start + frames);
        let says = if lane.is_some() { q.settings.rate.timecode(start).into() } else { format!("New track in {}", sums::group_name(role)).into() };
        Some(Guest { on, lane, role, start, frames, name: name.into(), says, refused: false })
    }

    fn drop(&mut self, what: &Dragged, cx: &mut Context<Self>) {
        let Some(g) = self.guest.take() else { return };
        cx.notify();
        if g.refused {
            return toast(Tone::Info, format!("{}.", g.says), cx);
        }
        if let Dragged::Other { id, run, .. } = what {
            let (id, run) = (id.clone(), *run);
            return cx.defer(move |cx| (run.0)(&id, None, g.start, cx));
        }
        let Some(list) = brought(&self.project, what) else { return };
        app(cx).update(cx, |s, cx| {
            let mut d = Draft::new(&s.session.project());
            match drop_sounds(&mut d, &list, g.on, g.role, g.start) {
                Ok(made) => {
                    if s.edit_all("Add a sound", d.commands, cx).is_some() {
                        s.set_clips(made, cx);
                    }
                }
                Err(e) => toast(Tone::Bad, e, cx),
            }
        });
    }

    fn pointer(&mut self, e: Pointer, cx: &mut Context<Self>) {
        match e {
            Pointer::Down(p) => self.press(&p, cx),
            Pointer::Move(p) => self.pull(&p, Phase::Live, cx),
            Pointer::Up(p) => self.pull(&p, Phase::Done, cx),
            Pointer::Cancel => {
                if self.held.take().is_some_and(|h| h.moved) {
                    app(cx).update(cx, |s, cx| _ = s.slide("", vec![], Phase::Cancel, cx));
                }
                hand::set(None, &[], cx);
                cx.notify();
            }
        }
    }

    fn press(&mut self, p: &PointerAt, cx: &mut Context<Self>) {
        let (x, y) = local(p);
        let ctrl = p.modifiers.secondary(cx);
        let state = app(cx);
        let Some((place, clip)) = self.at(x, y).map(|(p, c)| (p.line.clone(), c.cloned())) else {
            return state.update(cx, |s, cx| _ = s.clear_selection(cx));
        };
        let Some(clip) = clip else {
            if let Line::Track { track, .. } = place {
                state.update(cx, |s, cx| s.set_selection(Selection { track: Some(track), ..Default::default() }, cx));
            }
            return;
        };
        // Ctrl and a click add a point anywhere on a clip, and take one away again.
        let grip = match (self.grip(x, y, if ctrl { f32::MAX } else { NEAR }), ctrl) {
            (Some(Grip::Point { clip, at, .. }), true) => {
                return state.update(cx, |s, cx| _ = s.edit_all("Remove a keyframe", vec![Command::RemoveKey { clip, path: sums::VOLUME.into(), frame: at }], cx));
            }
            (Some(Grip::Line { clip, at }), true) => Some(Grip::Point { clip, at, fresh: true }),
            (g, _) => g,
        };
        if p.modifiers.shift && grip.is_none() {
            return state.update(cx, |s, cx| s.pick_clip(clip.id, Pick::Toggle, false, cx));
        }
        if !state.read(cx).selection.has(clip.id) {
            // The sound alone, without the picture it belongs to: this is the place where sound is set.
            state.update(cx, |s, cx| s.pick_clip(clip.id, Pick::Only, true, cx));
        }
        let Some(grip) = grip else { return };
        let (base, chosen) = (self.sequence.clone(), state.read(cx).selection.clips.clone());
        self.held = Some(Held { grip, base, chosen, moved: false, at: p.pos, says: String::new() });
        if matches!(grip, Grip::Point { fresh: true, .. }) {
            self.pull(p, Phase::Live, cx);
        }
    }

    fn pull(&mut self, p: &PointerAt, phase: Phase, cx: &mut Context<Self>) {
        let ppf = self.view.ppf;
        let Some(h) = &mut self.held else { return };
        let fresh = matches!(h.grip, Grip::Point { fresh: true, .. });
        h.moved |= p.moved() || fresh;
        h.at = p.pos;
        if h.moved {
            let far = p.pos - p.start;
            let point = matches!(h.grip, Grip::Point { .. });
            // Shift keeps a point where it is in time, and takes larger steps on a line. Ctrl takes finer ones.
            let frames = if p.modifiers.shift || !p.moved() { 0 } else { (f32::from(far.x) as f64 / ppf).round() as i64 };
            let rough = if p.modifiers.shift && !point {
                1. / 3.
            } else if p.modifiers.secondary(cx) && !fresh {
                10.
            } else {
                1.
            };
            let down = if p.moved() { f32::from(far.y) } else { 0. };
            let list = sums::drag(h.grip, frames, down, &h.base, &h.chosen, PULL * rough);
            let (label, grip) = (h.grip.label(), h.grip);
            let key = list.iter().rev().find_map(|c| if let Command::SetKey { clip, path, frame, .. } = c { Some((*clip, path.clone(), *frame)) } else { None });
            let state = app(cx);
            state.update(cx, |s, cx| {
                _ = s.slide(label, list, phase, cx);
                if let (Grip::Point { clip, .. }, Phase::Done, Some(key)) = (grip, phase, key.clone()) {
                    s.set_selection(Selection { clips: vec![clip], keys: vec![key], ..Default::default() }, cx);
                }
            });
            self.say(grip, key.map(|k| k.2), cx);
        }
        if phase == Phase::Done {
            self.held = None;
            hand::set(None, &[], cx);
        }
        cx.notify();
    }

    /// What a drag says beside the pointer and in the bottom line.
    fn say(&mut self, grip: Grip, point: Option<i64>, cx: &mut Context<Self>) {
        let q = app(cx).read(cx).sequence().clone();
        let Some((_, c)) = q.find_clip(grip.clip()) else { return };
        let at = match grip {
            Grip::Line { at, .. } => at,
            Grip::Point { at, .. } => point.unwrap_or(at),
        };
        let level = sums::level_name(sums::volume_at(c, at as f64, q.settings.rate.fps()));
        let words = match grip {
            Grip::Line { .. } => format!("Level {level}."),
            Grip::Point { .. } => format!("Keyframe at {}, {level}.", q.settings.rate.timecode(c.start + at)),
        };
        if let Some(h) = &mut self.held {
            h.says = level;
        }
        hand::set(Some(Hand::Other(words.into())), &[], cx);
    }
}

/// The clip of a track at a frame. A clip narrower than a few pixels is caught beside it too.
fn clip_at(t: &Track, frame: i64, ppf: f64) -> Option<&Arc<Clip>> {
    let near = if ppf > 0. { (2. / ppf) as i64 } else { 0 };
    let i = t.clips.partition_point(|c| c.end() + near <= frame);
    t.clips[i..].iter().take(2).filter(|c| c.start - near <= frame).min_by_key(|c| if c.start <= frame && frame < c.end() { 0 } else { 1 })
}

fn local(p: &PointerAt) -> (f32, f32) {
    ((p.pos.x - p.bounds.left()).into(), (p.pos.y - p.bounds.top()).into())
}

fn write(s: impl Into<SharedString>, ty: Type, color: Hsla, (x, y): (f32, f32), room: f32, tall: f32, window: &mut Window, cx: &mut App) {
    let s: SharedString = s.into();
    let mut f = font(ty.family());
    f.weight = ty.weight;
    let run = |s: &SharedString| TextRun { len: s.len(), font: f.clone(), color, background_color: None, underline: None, strikethrough: None };
    let mut line = window.text_system().shape_line(s.clone(), ty.size, &[run(&s)], None);
    if f32::from(line.width) > room {
        let cut = line.index_for_x(px((room - 10.).max(0.))).unwrap_or(0);
        if cut == 0 {
            return;
        }
        let short: SharedString = format!("{}\u{2026}", s[..cut].trim_end()).into();
        line = window.text_system().shape_line(short.clone(), ty.size, &[run(&short)], None);
    }
    line.paint(point(px(x.round()), px(y.round())), px(tall), gpui::TextAlign::Left, None, window, cx).ok();
}

fn quad(b: Area, color: Hsla, window: &mut Window) {
    window.paint_quad(fill(b, color));
}

/// Whether nothing of a track is heard.
pub fn silent(s: &Sequence, track: &Track) -> bool {
    track.muted || (!track.solo && s.tracks_of(TrackKind::Audio).any(|o| o.solo))
}

/// The ruler with the pictures of the film under it.
pub struct Top {
    board: Entity<Board>,
}

impl Top {
    pub fn new(board: Entity<Board>, cx: &mut Context<Self>) -> Self {
        cx.observe(&board, |_, _, cx| cx.notify()).detach();
        let drawn = stills(cx);
        cx.observe(&drawn, |_, _, cx| cx.notify()).detach();
        Self { board }
    }
}

impl Render for Top {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let (paint, board) = (self.board.clone(), self.board.clone());
        div()
            .size_full()
            .relative()
            .child(canvas(|_, _, _| {}, move |b, _, window, cx| paint.update(cx, |p, cx| p.paint_top(b, &t, &z, window, cx))).absolute().inset_0())
            .child(pointer_area("ruler", CursorStyle::Arrow, move |e, _, cx| {
                if let Pointer::Down(p) | Pointer::Move(p) = e {
                    let (x, _) = local(&p);
                    let frame = (board.read(cx).view.frame(x).round() as i64).clamp(0, board.read(cx).sequence.duration());
                    transport(cx).update(cx, |t, cx| t.scrub(frame, cx));
                }
            }))
            .on_scroll({
                let board = self.board.clone();
                move |e, _, cx| {
                    board.update(cx, |b, cx| {
                        let left = b.shown_at.get().left();
                        b.wheel(e, left, cx);
                    })
                }
            })
    }
}

impl Board {
    fn paint_top(&mut self, b: Area, t: &Theme, z: &Sizes, window: &mut Window, cx: &mut Context<Self>) {
        self.fit(b.size.width.into(), cx);
        let (left, top): (f32, f32) = (b.left().into(), b.top().into());
        let v = self.view;
        let rate = self.sequence.settings.rate;
        let ruler: f32 = z.h_ruler.into();
        window.with_content_mask(Some(ContentMask { bounds: b }), |window| {
            let (step, parts) = sums::ruler_step(v.ppf, rate);
            let (from, to) = v.range();
            let small = (step / parts).max(1);
            let ty = z.label.number();
            let mut f = from.max(0).div_euclid(step) * step;
            while f <= to {
                let x = (left + v.at(f as f64)).round();
                let long = f % step == 0;
                quad(area(x, top + ruler - if long { 8. } else { 4. }, 1., if long { 8. } else { 4. }), t.line2, window);
                if long {
                    let fps = rate.nominal().max(1);
                    let words = length_name((f / fps) as f64);
                    let words = if f % fps == 0 { words } else { format!("{words}:{:02}", f % fps) };
                    if x + 8. + wide(words.clone(), &ty, window) <= left + v.width {
                        write(words, ty, t.faint, (x + 8., top + (ruler - 16.) / 2. - 1.), 200., 16., window, cx);
                    }
                }
                f += small;
            }
            let room = area(left, top + ruler, v.width, if z.small { 20. } else { 24. });
            quad(room, t.lane, window);
            self.thumbs.begin();
            self.paint_pictures(room, t, window, cx);
            self.thumbs.end(cx);
        });
        if self.thumbs.waiting {
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
    }

    /// The pictures as they are seen: a clip on a higher track lies over the lower ones.
    fn paint_pictures(&mut self, room: Area, t: &Theme, window: &mut Window, cx: &mut App) {
        let q = self.sequence.clone();
        let session = app(cx).read(cx).session.clone();
        let v = self.view;
        let (left, top, tall): (f32, f32, f32) = (room.left().into(), room.top().into(), room.size.height.into());
        let look = prefs::get(cx).clips;
        // What was asked for and is out of sight now need not be drawn any more.
        stills(cx).update(cx, |s, _| s.forget("lane "));
        let shape = (q.settings.width.max(1) as f32 / q.settings.height.max(1) as f32).clamp(0.4, 4.);
        for (role, list) in q.groups().into_iter().filter(|g| g.0 == TrackRole::Picture) {
            // The first of the list is the upper track.
            for track in list.iter().rev().map(|i| &q.tracks[*i]).filter(|track| !track.muted) {
                each_seen(track, &v, |c, a, z| {
                    let b = area(left + a, top, (z - a - 1.).max(1.), tall);
                    window.paint_quad(fill(b, t.clip_paint(Some(role), look).fill).corner_radii(R_CLIP));
                    if z - a < 6. {
                        return;
                    }
                    let Content::Media { media } = c.content else {
                        let each = (tall * shape).round();
                        let Some(img) = self.drawn(c, cx) else { return };
                        let start = left + v.at(c.start as f64);
                        let mut i = ((left - start) / each).floor().max(0.);
                        while start + i * each < (left + z).min(left + v.width) {
                            tile(img.clone(), area(start + i * each, top, each, tall), b, window);
                            i += 1.;
                        }
                        return;
                    };
                    let Some(m) = self.project.media(media).filter(|m| m.kind != MediaKind::Audio) else { return };
                    let each = (tall * m.info.width.max(1) as f32 / m.info.height.max(1) as f32).clamp(14., 200.).round();
                    let start = left + v.at(c.start as f64);
                    let mut i = ((left - start) / each).floor().max(0.);
                    while start + i * each < (left + z).min(left + v.width) {
                        let (from, to) = (i as f64 * each as f64 / v.ppf, (i as f64 + 1.) * each as f64 / v.ppf);
                        let moment = |x: f64, y: f64| vv_engine::media::moment(&self.project, q.settings.rate, c, x, y);
                        let span = || {
                            let at = |f: f64| moment(f, f).map_or(0, |m| m.frame);
                            (at(from).min(at(to)), at(from).max(at(to)))
                        };
                        if let Some(img) = moment(from, to).and_then(|m| self.thumbs.get_at(&session, m, span)) {
                            tile(img, area(start + i * each, top, each, tall), b, window);
                        }
                        i += 1.;
                    }
                });
            }
        }
    }
}

fn tile(img: Arc<gpui::RenderImage>, place: Area, clip: Area, window: &mut Window) {
    let part = place.intersect(&clip);
    if part.size.width > px(0.) {
        window.paint_image(part, place, gpui::Corners::default(), img, 0, false).ok();
    }
}

impl Board {
    /// What a clip without a file looks like: the film in its middle.
    fn drawn(&self, c: &Arc<Clip>, cx: &mut App) -> Option<Arc<gpui::RenderImage>> {
        let frame = c.start + c.duration / 2;
        let key = format!("lane {} {frame} {:x}", self.sequence.id, Arc::as_ptr(c) as usize);
        let (project, sequence) = (self.project.clone(), self.sequence.id);
        let scale = (72. / self.sequence.settings.height.max(1) as f32).min(1.);
        stills(cx).update(cx, |s, cx| s.get(&key, move |_| Some(Scene { project: (*project).clone(), sequence, frame, scale, view: Shot::Whole }), cx))
    }
}

/// The clips of a track that can be seen, with their left and right edge. Of clips that share a pixel only the first.
fn each_seen(t: &Track, v: &View, mut f: impl FnMut(&Arc<Clip>, f32, f32)) {
    let (from, to) = v.range();
    let mut i = t.clips.partition_point(|c| c.end() <= from);
    while let Some(c) = t.clips.get(i).filter(|c| c.start < to) {
        let (a, z) = (v.at(c.start as f64).round(), v.at(c.end() as f64).round());
        f(c, a, z.max(a + 1.));
        i += 1;
        if z - a < 1. {
            let next = v.frame(a + 1.).floor() as i64;
            i = i.max(t.clips.partition_point(|c| c.end() <= next));
        }
    }
}

/// The lanes of the sound tracks. As high as all of them, inside what scrolls.
pub struct Lanes {
    board: Entity<Board>,
}

impl Lanes {
    pub fn new(board: Entity<Board>, cx: &mut Context<Self>) -> Self {
        cx.observe(&board, |_, _, cx| cx.notify()).detach();
        Self { board }
    }
}

impl Render for Lanes {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let b = self.board.read(cx);
        let cursor = if b.over.is_some() || b.held.is_some() { CursorStyle::ResizeUpDown } else { CursorStyle::Arrow };
        let (paint, act, hover, menu, wheel) = (self.board.clone(), self.board.clone(), self.board.clone(), self.board.clone(), self.board.clone());
        let (over, drop) = (self.board.clone(), self.board.clone());
        let at = Rc::new(Cell::new(Area::default()));
        let (at_paint, at_menu, leave) = (at.clone(), at.clone(), self.board.clone());
        div()
            .id("lanes")
            .size_full()
            .relative()
            .child(
                canvas(
                    |_, _, _| {},
                    move |b, _, window, cx| {
                        at_paint.set(b);
                        paint.update(cx, |p, cx| {
                            p.shown_at.set(b);
                            p.paint_lanes(b, &t, &z, window, cx)
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
            .child(pointer_area("levels", cursor, move |e, _, cx| act.update(cx, |b, cx| b.pointer(e, cx))))
            .on_mouse_move(move |e: &MouseMoveEvent, _, cx| {
                let b = at.get();
                let (x, y) = ((e.position.x - b.left()).into(), (e.position.y - b.top()).into());
                hover.update(cx, |b, cx| {
                    if b.held.is_none() {
                        b.hover(x, y, cx);
                    }
                });
            })
            .on_hover(move |on, _, cx| {
                if !*on {
                    leave.update(cx, |b, cx| {
                        if b.held.is_none() && b.over.take().is_some() {
                            hand::set(None, &[], cx);
                            cx.notify();
                        }
                    })
                }
            })
            .on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, window, cx| {
                let b = at_menu.get();
                let (x, y) = ((e.position.x - b.left()).into(), (e.position.y - b.top()).into());
                let hit = menu.read(cx).at(x, y).map(|(p, c)| (p.line.clone(), c.map(|c| c.id)));
                menus::lane_menu(hit, e.position, window, cx);
                cx.stop_propagation();
            })
            .on_drag_move(move |e: &DragMoveEvent<Dragged>, _, cx| {
                let what = e.drag(cx).clone();
                over.update(cx, |b, cx| b.drag_over(e.event.position, &what, cx))
            })
            .on_drop(move |what: &Dragged, window, cx| {
                // The keys go with what was dropped, not back to the list it came from.
                window.blur(cx);
                drop.update(cx, |b, cx| b.drop(what, cx))
            })
            .on_scroll(move |e, _, cx| {
                wheel.update(cx, |b, cx| {
                    let left = b.shown_at.get().left();
                    b.wheel(e, left, cx);
                })
            })
    }
}

impl Board {
    fn paint_lanes(&mut self, b: Area, t: &Theme, z: &Sizes, window: &mut Window, cx: &mut Context<Self>) {
        self.fit(b.size.width.into(), cx);
        if self.set != heights(cx) {
            self.arrange(cx);
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        let mask = window.content_mask().bounds.intersect(&b);
        let (left, top): (f32, f32) = (b.left().into(), b.top().into());
        let session = app(cx).read(cx).session.clone();
        let q = self.sequence.clone();
        let (v, rate, look) = (self.view, q.settings.rate, prefs::get(cx).clips);
        let places = std::mem::take(&mut self.places);
        window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
            for p in &places {
                let room = area(left, top + p.top, v.width, p.tall);
                if room.bottom() < mask.top() || room.top() > mask.bottom() {
                    continue;
                }
                quad(room, t.lane, window);
                let (tracks, role, open) = match &p.line {
                    Line::Track { track, role, .. } => (vec![*track], *role, true),
                    Line::Folded { role, tracks } => (tracks.clone(), *role, false),
                };
                for track in tracks.iter().filter_map(|id| q.track(*id)) {
                    let off = silent(&q, track);
                    each_seen(track, &v, |c, a, zz| {
                        self.paint_clip(c, &session, (left, top + p.top, p.tall), (a, zz), role, open, off || !c.enabled, rate, look, t, z, window, cx);
                    });
                }
            }
            // A drag that was let go elsewhere, or taken back with Esc, leaves nothing behind.
            let guest = self.guest.as_ref().filter(|_| cx.has_active_drag());
            if let Some(g) = guest.filter(|g| !g.refused) {
                let (a, e) = ((left + v.at(g.start as f64)).round(), left + v.at((g.start + g.frames) as f64));
                let of = |p: &&Place| match &p.line {
                    Line::Track { track, .. } => g.lane == Some(*track),
                    Line::Folded { tracks, .. } => g.lane.is_some_and(|l| tracks.contains(&l)),
                };
                if let Some(p) = places.iter().find(of) {
                    let b = area(a, top + p.top, (e - a - 1.).max(2.), p.tall);
                    let paint = t.clip_paint(Some(g.role), look);
                    window.paint_quad(fill(b, paint.fill).corner_radii(R_CLIP));
                    if p.tall >= NAMED {
                        write(g.name.clone(), z.label, paint.text, (a + 8., top + p.top), e - a - 14., NAME, window, cx);
                    }
                    window.paint_quad(outline(b, t.hand, gpui::BorderStyle::Solid).corner_radii(R_SEL).border_widths(BW_SEL));
                } else {
                    quad(area(a, top, 2., b.size.height.into()), t.hand, window);
                }
            }
            let held = self.held.as_ref().filter(|h| !h.says.is_empty()).map(|h| (h.says.clone(), h.at));
            if let Some((says, at)) = guest.map(|g| (g.says.to_string(), window.mouse_position())).or(held) {
                let ty = z.label.number();
                let wide = wide(says.clone(), &ty, window) + 12.;
                let x = f32::from(at.x) + 12.;
                let x = if x + wide > left + v.width { f32::from(at.x) - wide - 12. } else { x };
                let tag = area(x, (f32::from(at.y) - 24.).max(mask.top().into()), wide, 20.);
                window.paint_quad(fill(tag, t.pop).corner_radii(R_CLIP).border_widths(BW).border_color(t.line2));
                write(says, ty, t.text, (f32::from(tag.left()) + 6., tag.top().into()), 400., 20., window, cx);
            }
        });
        self.places = places;
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_clip(
        &mut self, c: &Arc<Clip>, session: &vv_engine::Session, (left, top, tall): (f32, f32, f32), (a, z): (f32, f32), role: TrackRole, open: bool, off: bool,
        rate: vv_core::Rate, look: ClipLook, t: &Theme, sizes: &Sizes, window: &mut Window, cx: &mut App,
    ) {
        let v = self.view;
        let chosen = self.selected.has(c.id);
        let paint = t.clip_paint(Some(role), look);
        let w = (z - a - 1.).max(1.);
        let b = area(left + a, top, w, tall);
        window.paint_quad(fill(b, paint.fill).corner_radii(if w > 8. { R_CLIP } else { px(1.) }));
        let (wt, wave) = if open { wave_area(tall) } else { (4., tall - 8.) };
        let whole = area(left + v.at(c.start as f64), top + wt, (c.duration as f64 * v.ppf) as f32, wave);
        let seen = (f32::from(b.left()).max(left), f32::from(b.right()).min(left + v.width));
        if let (Some((media, later)), true) = (sounds_from(&self.project, c), w > 1.) {
            if let Some(s) = self.waves.steps(session, &self.project, media) {
                waves::paint(s, c, later, rate, v.ppf, whole, seen, paint.wave, window);
            }
        }
        if let (Some(edge), true) = (paint.edge, w > 3. && a >= -1.) {
            quad(area(left + a, top, 2., tall), edge, window);
        }
        if open && tall >= NAMED && w > 28. {
            let x = seen.0 + 8.;
            write(clip_name(&self.project, c), sizes.label, if chosen { paint.text } else { paint.dim }, (x, top), seen.1 - x - 6., NAME, window, cx);
        }
        if off {
            quad(b, t.lane.opacity(1. - O_OFF), window);
        }
        if open && w > 24. {
            self.paint_level(c, whole, seen, rate.fps(), off, t, window);
        }
        if chosen {
            window.paint_quad(outline(b.dilate(px(1.)), t.edge, gpui::BorderStyle::Solid).corner_radii(R_SEL + px(1.)).border_widths(BW));
            window.paint_quad(outline(b, t.hand, gpui::BorderStyle::Solid).corner_radii(R_SEL).border_widths(BW_SEL));
        }
    }

    /// The level of a clip as a line, with its points.
    #[allow(clippy::too_many_arguments)]
    fn paint_level(&self, c: &Clip, room: Area, (from, to): (f32, f32), fps: f64, off: bool, t: &Theme, window: &mut Window) {
        let (left, top, tall): (f32, f32, f32) = (room.left().into(), room.top().into(), room.size.height.into());
        let y = |db: f64| (top + sums::level_place(db) * tall).round();
        let held = self.held.as_ref().map(|h| h.grip).or(self.over).filter(|g| g.clip() == c.id);
        let color = if off { t.dim } else { t.text };
        let color = if held.is_some() { t.hand } else { color.opacity(0.8) };
        let thick = if held.is_some() { 2. } else { 1. };
        if !sums::moves(c) {
            return quad(area(from, y(sums::volume(c)), to - from, thick), color, window);
        }
        let at = |x: f32| y(sums::volume_at(c, (x - left) as f64 / self.view.ppf, fps));
        // Steps of one pixel, joined while they are level. A steep part becomes an upright line.
        let (mut x, mut start, mut last) = (from, from, at(from));
        while x < to {
            x += 1.;
            let now = at(x);
            if now != last {
                quad(area(start, last, x - start, thick), color, window);
                quad(area(x - 1., now.min(last), thick, (now - last).abs() + 1.), color, window);
                (start, last) = (x, now);
            }
        }
        quad(area(start, last, (to - start).max(0.), thick), color, window);
        let list = sums::volume_points(c).map(|(f, db)| (f, left + (f as f64 * self.view.ppf) as f32, db)).filter(|p| p.1 >= from - 4. && p.1 <= to + 4.);
        for (f, x, db) in list {
            let big = self.selected.keys.iter().any(|k| k.0 == c.id && k.1 == sums::VOLUME && k.2 == f) || matches!(held, Some(Grip::Point { at, .. }) if at == f);
            let size = if big { 9. } else { 5. };
            for (size, color) in [(size + 2., t.edge), (size, t.hand)] {
                window.paint_quad(fill(area(x - size / 2., y(db) + 0.5 - size / 2., size, size), color).corner_radii(px(size / 2.)));
            }
        }
    }
}

/// The playhead over the ruler and the lanes. It moves without them being drawn again.
pub struct Head {
    board: Entity<Board>,
    x: f32,
}

impl Head {
    pub fn new(board: Entity<Board>, cx: &mut Context<Self>) -> Self {
        cx.observe(&board, |h: &mut Self, _, cx| h.look(cx)).detach();
        cx.observe(&transport(cx), |h: &mut Self, _, cx| h.look(cx)).detach();
        Self { board, x: -1. }
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        let x = self.board.read(cx).view.at(transport(cx).read(cx).frame as f64).round();
        if x != self.x {
            self.x = x;
            cx.notify();
        }
    }
}

impl Render for Head {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let board = self.board.clone();
        canvas(
            |_, _, _| {},
            move |b, _, window, cx| {
                let v = board.read(cx).view;
                let x = v.at(transport(cx).read(cx).frame as f64);
                if v.ppf <= 0. || x < 0. || x > v.width {
                    return;
                }
                let x = f32::from(b.left()) + x.round();
                let head = f32::from(b.top() + z.h_ruler) - 21.;
                quad(area(x - 1., head + 2., 2., f32::from(b.bottom()) - head - 2.), t.hand, window);
                let corners = gpui::Corners { top_left: px(2.), top_right: px(2.), bottom_left: px(5.), bottom_right: px(5.) };
                window.paint_quad(fill(area(x - 6., head, 12., 9.), t.hand).corner_radii(corners));
            },
        )
        .size_full()
    }
}
