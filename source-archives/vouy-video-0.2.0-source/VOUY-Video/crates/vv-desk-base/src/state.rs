//! What all parts share: the open session, a snapshot of the project, the selection, the tool and how the frame stands.
//!
//! There is one [`AppState`], reached with [`app`]. A panel observes it with `cx.observe(&state, ..)` and reads the
//! project from `state.read(cx).project`. The snapshot is replaced as a whole on every change, so it is cheap to keep
//! and compare.
//!
//! Edits go through [`AppState::edit`] and [`AppState::edit_all`], which run on the session and show errors to the user.
//! Values that change while something is dragged go through [`AppState::slide`]; one drag is one undo step.
//!
//! The playhead lives in [`Transport`], because it changes on every frame of playback and most panels need not redraw
//! for it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use futures::StreamExt;
use gpui::{App, AppContext, Context, Entity, EventEmitter, Global, SharedString};
use vv_core::model::{Clip, Content, MediaItem, Sequence, Track, TrackKind, TrackRole};
use vv_core::editor::PERSON;
use vv_core::{Command, Id, Outcome, ParamMap, Project, StepInfo, Value};
use vv_engine::ai::Focus;
use vv_engine::{Event, ExportJob, JobInfo, Session};

use crate::prefs;
use crate::registry::Selected;
use crate::ui::{Phase, Tone, stale_message, toast};

/// What the pointer does in the timeline.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tool {
    #[default]
    Select,
    Blade,
    Ripple,
    Roll,
    Slip,
    Slide,
    /// Picks ripple, roll, slip or slide from where the pointer is on a clip.
    Trim,
    Range,
    Hand,
    Zoom,
}

impl Tool {
    /// Name, icon and the command that picks it, in toolbar order.
    pub const ALL: [(Tool, &'static str, &'static str, &'static str); 10] = [
        (Tool::Select, "Selection", "pointer", "tool.select"),
        (Tool::Trim, "Smart trim", "tool-trim", "tool.trim"),
        (Tool::Blade, "Blade", "blade", "tool.blade"),
        (Tool::Ripple, "Ripple trim", "tool-ripple", "tool.ripple"),
        (Tool::Roll, "Roll", "tool-roll", "tool.roll"),
        (Tool::Slip, "Slip", "tool-slip", "tool.slip"),
        (Tool::Slide, "Slide", "tool-slide", "tool.slide"),
        (Tool::Range, "Range", "tool-range", "tool.range"),
        (Tool::Hand, "Hand", "hand", "tool.hand"),
        (Tool::Zoom, "Zoom", "zoom-in", "tool.zoom"),
    ];
}

/// What can be dragged from a panel onto the timeline or a clip. Start one with `.on_drag(Dragged::Media(ids), ..)`; the
/// timeline accepts all of them.
#[derive(Clone, Debug, PartialEq)]
pub enum Dragged {
    Media(Vec<Id>),
    /// A part of one file, in seconds of that file: a moment that a search found. A photo has no part.
    Part {
        media: Id,
        from: f64,
        to: f64,
    },
    /// A title, shape or other drawn clip, by its kind in `vv_core::registry::GENERATORS`.
    Generator {
        kind: String,
        params: ParamMap,
    },
    Effect {
        kind: String,
        params: ParamMap,
    },
    Transition {
        kind: String,
        params: ParamMap,
    },
    /// Anything else a panel can put somewhere: on a clip, or at a time for `seconds`.
    Other {
        id: String,
        on_clip: bool,
        seconds: f64,
        run: Land,
        /// What it is called, and the group of tracks it will lie in, to draw it before the drop.
        name: String,
        role: Option<TrackRole>,
        /// What the drop will do, for things that need no fetching first.
        plan: Option<Plan>,
    },
}

/// The commands a drop will run. Gets the id of the thing, the clip it is over and the frame. Run them on a copy of
/// the film to draw the true clip before the drop.
#[derive(Clone, Copy)]
pub struct Plan(pub fn(&str, Option<Id>, i64, &App) -> Vec<Command>);

impl PartialEq for Plan {
    fn eq(&self, _: &Plan) -> bool {
        true
    }
}

impl std::fmt::Debug for Plan {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Plan")
    }
}

/// Puts a dropped thing in its place. Gets its id, the clip it fell on and the frame.
#[derive(Clone, Copy)]
pub struct Land(pub fn(&str, Option<Id>, i64, &mut App));

impl PartialEq for Land {
    fn eq(&self, _: &Land) -> bool {
        true
    }
}

impl std::fmt::Debug for Land {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Land")
    }
}

// NEXT: goes when `commands.rs`, `registry.rs`, the picture and the comparison of Colour ask for the open tool.
/// What the five workspaces of 0.1.0 were. The one frame has tools in their place; this follows the open tool.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Workspace {
    #[default]
    Edit,
    Colour,
    Sound,
    Motion,
    Deliver,
}

impl Workspace {
    pub const ALL: [Workspace; 5] = [Workspace::Edit, Workspace::Colour, Workspace::Sound, Workspace::Motion, Workspace::Deliver];

    /// The tool that stands where this workspace was.
    pub fn tool(self) -> Option<&'static str> {
        [None, Some("colour"), Some("sound"), Some("movement"), Some("export")][self as usize]
    }

    fn of_tool(tool: Option<&str>) -> Workspace {
        Workspace::ALL.into_iter().find(|w| w.tool() == tool).unwrap_or_default()
    }
}

/// The list the left side opens with.
pub const FIRST_LIST: &str = "footage";

/// What the large picture put away, to bring it back with the same key.
#[derive(Clone, Debug, PartialEq)]
pub struct Large {
    left: bool,
    right: bool,
    timeline: Option<f32>,
    groups: Option<Vec<String>>,
}

/// How the one frame stands: what is open in it (3.2, 3.11, 6.0). Kept for each film.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    /// The open list of the left side.
    pub list: SharedString,
    /// The list may take the keys when it opens. False for a list that came or went with a tool: there the keys
    /// belong to the tool.
    pub asked: bool,
    pub left: bool,
    pub right: bool,
    /// A pinned side stays open in the large picture.
    pub pin_left: bool,
    pub pin_right: bool,
    /// The tool that has taken the place of the timeline.
    pub tool: Option<SharedString>,
    /// The left side as it was before a tool brought its own list: the list, and whether the side was open.
    before_tool: Option<(SharedString, bool)>,
    /// The height the person gave the timeline. `None` is its resting height.
    pub timeline: Option<f32>,
    /// The groups of the timeline that are open. `None` until somebody says.
    pub groups: Option<Vec<String>>,
    /// "Taller tracks" and "Lower tracks" by group (5.3): below zero all rows, above zero all large.
    pub heights: std::collections::BTreeMap<String, i8>,
    /// Set while the large picture is on.
    pub large: Option<Large>,
    /// The whole film is shown between the top bar and the bottom line.
    pub whole_film: bool,
    /// Two frames stand in the place of the picture, as in a trim.
    pub two: bool,
}

impl Default for Frame {
    fn default() -> Self {
        Self {
            list: FIRST_LIST.into(),
            asked: false,
            left: true,
            right: true,
            pin_left: false,
            pin_right: false,
            tool: None,
            before_tool: None,
            timeline: None,
            groups: None,
            heights: Default::default(),
            large: None,
            whole_film: false,
            two: false,
        }
    }
}

impl Frame {
    /// What the sums of the frame need to know.
    pub fn state(&self, size: crate::theme::SizeChoice) -> crate::layout::FrameState {
        crate::layout::FrameState { timeline: self.timeline, left: self.left, right: self.right, two: self.two, tool: self.tool.is_some(), size }
    }

    fn kept(&self) -> prefs::FilmFrame {
        // The large picture is a visit. What is kept is the frame it will give back.
        let (left, right, timeline, groups) = match &self.large {
            Some(l) => (l.left, l.right, l.timeline, l.groups.clone()),
            None => (self.left, self.right, self.timeline, self.groups.clone()),
        };
        let (list, left) = match &self.before_tool {
            Some((list, open)) if self.tool.as_deref() == Some("library") => (list.to_string(), *open),
            Some((list, _)) => (list.to_string(), left),
            None => (self.list.to_string(), left),
        };
        prefs::FilmFrame { list, left, right, pin_left: self.pin_left, pin_right: self.pin_right, tool: self.tool.as_ref().map(|t| t.to_string()), timeline, groups, heights: self.heights.clone(), seen: 0 }
    }

    fn from_kept(k: &prefs::FilmFrame) -> Frame {
        Frame {
            list: if k.list.is_empty() { FIRST_LIST.into() } else { k.list.clone().into() },
            left: k.left,
            right: k.right,
            pin_left: k.pin_left,
            pin_right: k.pin_right,
            timeline: k.timeline,
            groups: k.groups.clone(),
            heights: k.heights.clone(),
            ..Default::default()
        }
    }

    fn turn_list(&mut self, id: &str) {
        // The whole film has no sides, so the key of a list leaves it.
        let covered = std::mem::take(&mut self.whole_film);
        if self.left && self.list == id && !covered {
            self.left = false;
        } else {
            (self.list, self.left) = (id.to_string().into(), true);
        }
        // The person chose, so a tool that closes later leaves the side alone.
        self.before_tool = None;
        self.asked = self.left;
    }

    fn show_list(&mut self, id: &str) {
        if self.whole_film || !(self.left && self.list == id) {
            self.turn_list(id);
        }
    }

    /// Opens a tool. `list` is the list that goes with it; the library closes the left side instead.
    fn show_tool(&mut self, id: &str, list: Option<&str>) {
        if self.tool.as_deref() == Some(id) {
            return;
        }
        // What the tool before this one brought goes back first.
        self.leave_tool();
        self.tool = Some(id.to_string().into());
        self.whole_film = false;
        if id == "library" {
            if !self.pin_left && self.left {
                self.before_tool = Some((self.list.clone(), true));
                self.left = false;
            }
        } else if let Some(list) = list.filter(|l| self.list != *l) {
            self.before_tool = Some((self.list.clone(), self.left));
            self.list = list.to_string().into();
            self.asked = false;
        }
    }

    fn leave_tool(&mut self) {
        let library = self.tool.take().as_deref() == Some("library");
        if let Some((list, open)) = self.before_tool.take() {
            self.list = list;
            self.asked = false;
            if library {
                self.left = open;
            }
        }
    }

    fn turn_large(&mut self) {
        match self.large.take() {
            Some(l) => (self.left, self.right, self.timeline, self.groups) = (l.left, l.right, l.timeline, l.groups),
            None => {
                self.large = Some(Large { left: self.left, right: self.right, timeline: self.timeline, groups: self.groups.clone() });
                self.left &= self.pin_left;
                self.right &= self.pin_right;
                // The sums take the least height for anything lower.
                self.timeline = Some(0.);
                self.groups = Some(vec![]);
            }
        }
    }
}

/// Which page fills the window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    /// New, open and recent projects.
    #[default]
    Start,
    Editor,
}

/// What is selected. Clips, a transition, a gap and a marker never are at the same time; media in the browser is its own
/// selection.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    /// Clips of the open sequence. The last one is the primary: inspectors show its values.
    pub clips: Vec<Id>,
    pub transition: Option<Id>,
    pub marker: Option<Id>,
    /// The empty space on a track that contains this frame.
    pub gap: Option<(Id, i64)>,
    /// The scene that was picked last by its name.
    pub scene: Option<Id>,
    /// The track whose header was clicked last.
    pub track: Option<Id>,
    /// Items in the media browser. The last one is the primary.
    pub media: Vec<Id>,
    /// Keyframes, as clip, param path and frame inside the clip.
    pub keys: Vec<(Id, String, i64)>,
}

impl Selection {
    pub fn has(&self, clip: Id) -> bool {
        self.clips.contains(&clip)
    }

    fn timeline_is_empty(&self) -> bool {
        self.clips.is_empty() && self.transition.is_none() && self.marker.is_none() && self.gap.is_none() && self.scene.is_none() && self.keys.is_empty()
    }
}

/// How a click changes the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// Only this.
    Only,
    /// This as well, or no longer.
    Toggle,
    /// This as well.
    Add,
}

/// Something that is on its way into the timeline, such as music that is still being composed. The timeline shows it
/// where it will land.
#[derive(Clone, Debug, PartialEq)]
pub struct Coming {
    /// What the placeholder says.
    pub label: String,
    pub kind: vv_core::model::TrackKind,
    /// The track it lands on. None when it gets a new one.
    pub track: Option<Id>,
    pub start: i64,
    pub frames: i64,
}

/// Everything that is on its way, each with a number to take it off the list again.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Arrivals {
    last: u64,
    list: Vec<(u64, Coming)>,
}

impl Arrivals {
    pub fn expect(&mut self, coming: Coming) -> u64 {
        self.last += 1;
        self.list.push((self.last, coming));
        self.last
    }

    /// It is there, or it will not come.
    pub fn arrived(&mut self, id: u64) {
        self.list.retain(|(n, _)| *n != id);
    }

    /// Another project is open. The numbers go on, so that late work does not take a newer placeholder away.
    pub fn clear(&mut self) {
        self.list.clear();
    }

    pub fn all(&self) -> impl Iterator<Item = &Coming> {
        self.list.iter().map(|(_, c)| c)
    }
}

/// The gesture that [`AppState::slide`] has open.
struct Slide {
    label: String,
    /// What the drag does at the place where the pointer is now.
    last: Vec<Command>,
}

impl Slide {
    /// Someone else edited while the drag is open. Their edit is in the project below the drag, so the drag is run again
    /// on top of it. Where that is not possible any more, the clip waits where it was until the pointer moves on.
    fn show_again(&self, session: &Session) {
        if session.in_gesture() {
            let _ = session.gesture(&self.last);
        }
    }
}

/// Things that happen once, for views that need more than a redraw.
#[derive(Clone, Debug)]
pub enum AppEvent {
    /// Another project is open.
    Opened,
    /// The project changed. `who` is "user", "assistant" or an agent's name.
    Changed {
        who: String,
        label: String,
    },
    Saved(PathBuf),
    /// Pictures, sound data or details of this media item are ready.
    Media(Id),
    Job(JobInfo),
    Export(ExportJob),
    /// The timeline should bring this frame into view.
    Reveal(i64),
    /// The media browser should show these items.
    RevealMedia(Vec<Id>),
}

/// One line of the undo history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PastStep {
    pub label: String,
    /// Who made it, as the engine names an AI. `None` for the person.
    pub who: Option<String>,
    /// How many steps of the person are in place once the film is taken to this line: what [`AppState::go_to_step`]
    /// wants. Only a step of the person can be gone to.
    pub own: usize,
    /// It was taken back and can be done again.
    pub ahead: bool,
}

/// `undo` comes oldest first, `redo` with the next one first.
fn past(undo: Vec<StepInfo>, redo: Vec<StepInfo>) -> Vec<PastStep> {
    let done = undo.len();
    let mut own = 0;
    let line = |(i, s): (usize, StepInfo)| {
        let person = s.who == PERSON;
        own += usize::from(person);
        PastStep { label: s.label, who: (!person).then_some(s.who), own, ahead: i >= done }
    };
    undo.into_iter().chain(redo).enumerate().map(line).collect()
}

pub struct AppState {
    pub session: Arc<Session>,
    /// The project as it is now. Replaced on every change, never changed in place.
    pub project: Arc<Project>,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    pub selection: Selection,
    pub tool: Tool,
    /// The tool to go back to when a held key is let go.
    pub tool_before: Option<Tool>,
    pub workspace: Workspace,
    /// How the one frame stands.
    pub frame: Frame,
    pub page: Page,
    /// The panel that was used last. Delete, Copy and Select all go there.
    pub area: SharedString,
    pub jobs: Vec<JobInfo>,
    pub exports: Vec<ExportJob>,
    /// What is being fetched or composed for the timeline.
    pub coming: Arrivals,
    /// When the project last changed, and when the newest automatic copy of unsaved work was written.
    changed: SystemTime,
    copied: Option<SystemTime>,
    places: Places,
    /// The tracks that new clips go to.
    pub target_video: Option<Id>,
    pub target_audio: Option<Id>,
    // NEXT: goes with the command "Maximise the panel" in `commands.rs`. The frame has the large picture instead.
    /// The size and the frames a second the film had when it was opened. While they stand, nobody chose them.
    pub first_format: (u32, u32, vv_core::Rate),
    pub maximised: Option<SharedString>,
    /// Only the picture is shown, on the whole screen.
    pub cinema: bool,
    /// What Undo and Redo would do.
    /// The person's own last step, which Undo takes back, and the one that Redo brings back. Steps of an AI are not
    /// undone here (7.7).
    pub undo_label: Option<String>,
    pub redo_label: Option<String>,
    slide: Option<Slide>,
    busy: usize,
}

impl EventEmitter<AppEvent> for AppState {}

struct Handle(Entity<AppState>, Entity<Transport>);

impl Global for Handle {}

/// The shared state.
pub fn app(cx: &App) -> Entity<AppState> {
    cx.global::<Handle>().0.clone()
}

/// The playhead and everything about playing.
pub fn transport(cx: &App) -> Entity<Transport> {
    cx.global::<Handle>().1.clone()
}

/// Tells a view that the playhead moved or playback changed, and not of each new picture of the same frame. Whoever is told
/// is drawn again, and with it the whole window.
pub fn on_playhead<T: 'static>(cx: &mut Context<T>, then: impl Fn(&mut T, &mut Context<T>) + 'static) {
    let now = |p: &Transport| (p.frame, p.playing, p.looping, p.muted, [p.speed, p.quality as f64, p.volume as f64]);
    let of = transport(cx);
    let mut last = now(of.read(cx));
    cx.observe(&of, move |s, t, cx| {
        if std::mem::replace(&mut last, now(t.read(cx))) != last {
            then(s, cx);
        }
    })
    .detach();
}

/// Makes the shared state for a session and follows its events.
pub fn start(session: Arc<Session>, cx: &mut App) {
    let (tx, mut rx) = futures::channel::mpsc::unbounded();
    let guard = session.subscribe(move |e| {
        tx.unbounded_send(e.clone()).ok();
    });
    let transport = cx.new(|_| Transport::new(session.clone()));
    let state = cx.new(|cx| AppState::new(session, cx));
    cx.set_global(Handle(state.clone(), transport.clone()));
    let folder = state.read(cx).session.folders().data.join("autosave");
    let watched = state.downgrade();
    cx.spawn(async move |cx| {
        let _guard = guard;
        while let Some(first) = rx.next().await {
            // Dragging and playback send many events; only the state after the last of them needs to be shown.
            let mut batch = vec![first];
            while let Ok(e) = rx.try_recv() {
                batch.push(e);
            }
            let timing = batch.iter().any(|e| matches!(e, Event::Picture { .. } | Event::Playing { .. } | Event::Opened | Event::Project { .. }));
            if timing {
                transport.update(cx, |t, cx| t.sync(state.read(cx).frame.tool.is_some(), cx));
            }
            state.update(cx, |s, cx| s.take_events(batch, cx));
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let folder = folder.clone();
            let newest = cx.background_executor().spawn(async move { newest_in(&folder) }).await;
            let there = watched.update(cx, |s, cx| {
                if s.copied != newest {
                    s.copied = newest;
                    cx.notify();
                }
            });
            if there.is_err() {
                break;
            }
        }
    })
    .detach();
}

/// Where the picture goes when a tool opens for a clip that is not in it: to the beginning for what is worked on through
/// time, and into the middle for how the clip looks. Colour goes there by itself, and the other tools are not about one clip.
fn place_for(tool: &str, c: &Clip) -> Option<i64> {
    match tool {
        "masks" | "movement" => Some(c.start),
        "effects" | "settings" => Some(c.start + c.duration / 2),
        _ => None,
    }
}

fn newest_in(folder: &Path) -> Option<SystemTime> {
    std::fs::read_dir(folder).ok()?.flatten().filter_map(|f| f.metadata().ok()?.modified().ok()).max()
}

impl AppState {
    fn new(session: Arc<Session>, _: &mut Context<Self>) -> Self {
        let project = session.project();
        Self {
            path: session.path(),
            dirty: session.is_dirty(),
            project,
            session,
            selection: Selection::default(),
            tool: Tool::Select,
            tool_before: None,
            workspace: Workspace::Edit,
            frame: Frame::default(),
            page: Page::Start,
            area: "timeline".into(),
            jobs: vec![],
            exports: vec![],
            coming: Arrivals::default(),
            changed: SystemTime::now(),
            copied: None,
            places: Places::default(),
            target_video: None,
            target_audio: None,
            first_format: (0, 0, vv_core::Rate::new(30, 1)),
            maximised: None,
            cinema: false,
            undo_label: None,
            redo_label: None,
            slide: None,
            busy: 0,
        }
    }

    fn take_events(&mut self, events: Vec<Event>, cx: &mut Context<Self>) {
        let mut redraw = false;
        for e in events {
            match e {
                Event::Project { who, label, .. } => {
                    if let Some(slide) = self.slide.as_ref().filter(|_| who != "user") {
                        slide.show_again(&self.session);
                    }
                    redraw |= self.refresh();
                    self.changed = SystemTime::now();
                    cx.emit(AppEvent::Changed { who, label });
                }
                Event::Opened => {
                    self.selection = Selection::default();
                    (self.target_video, self.target_audio) = (None, None);
                    self.slide = None;
                    self.coming.clear();
                    // Also when an agent opened it.
                    self.page = Page::Editor;
                    self.refresh();
                    let f = &self.sequence().settings;
                    self.first_format = (f.width, f.height, f.rate);
                    self.recall_frame(cx);
                    self.follow_trim(cx);
                    self.changed = SystemTime::now();
                    cx.emit(AppEvent::Opened);
                    redraw = true;
                }
                Event::Saved { path } => {
                    self.refresh();
                    cx.emit(AppEvent::Saved(path));
                    redraw = true;
                }
                Event::Job { job } => {
                    match self.jobs.iter_mut().find(|j| j.id == job.id) {
                        Some(j) => *j = job.clone(),
                        None => self.jobs.push(job.clone()),
                    }
                    if job.state.is_over() && self.jobs.len() > 60 {
                        self.jobs.remove(0);
                    }
                    if let Some(error) = job.error.clone() {
                        toast(Tone::Bad, format!("{} did not finish. {error}", job.title), cx);
                    }
                    cx.emit(AppEvent::Job(job));
                    redraw = true;
                }
                Event::Export { job } => {
                    match self.exports.iter_mut().find(|j| j.id == job.id) {
                        Some(j) => *j = job.clone(),
                        None => self.exports.push(job.clone()),
                    }
                    cx.emit(AppEvent::Export(job));
                    redraw = true;
                }
                Event::Media { media } => {
                    self.refresh();
                    cx.emit(AppEvent::Media(media));
                    redraw = true;
                }
                Event::Focus { focus } => {
                    self.look_at(focus, cx);
                    redraw = true;
                }
                // A file went away or came back: the lists mark it.
                Event::Missing { .. } => redraw = true,
                Event::Picture { .. } | Event::Playing { .. } | Event::Control { .. } => {}
            }
        }
        if redraw {
            cx.notify();
        }
    }

    /// Takes the newest snapshot. True when it is a different one.
    fn refresh(&mut self) -> bool {
        let now = self.session.project();
        self.path = self.session.path();
        self.dirty = self.session.is_dirty();
        let (undo, redo) = self.session.steps();
        // What can be undone comes oldest first, what can be done again comes with the next one first.
        let own = |s: &&StepInfo| s.who == PERSON;
        self.undo_label = undo.iter().rev().find(own).map(|s| s.label.clone());
        self.redo_label = redo.iter().find(own).map(|s| s.label.clone());
        if Arc::ptr_eq(&now, &self.project) {
            return false;
        }
        let (was, is) = (self.project.active_sequence, now.active_sequence);
        self.project = now;
        self.tidy();
        if let Some(to) = self.places.turned(self.session.seen().project, was, is, self.playhead()) {
            self.session.player().seek(to);
        }
        true
    }

    /// Takes over what the session has now, without waiting for its events. For code that edits the session directly and
    /// goes on with the result.
    pub fn sync(&mut self, cx: &mut Context<Self>) {
        self.refresh();
        cx.notify();
    }

    /// Forgets selected things that are gone.
    fn tidy(&mut self) {
        let s = self.project.active();
        let sel = &mut self.selection;
        if !sel.clips.is_empty() || !sel.keys.is_empty() {
            // This runs with every move of a drag. A few clips are found faster than all are listed.
            let few = sel.clips.len() + sel.keys.len() <= 16;
            let all: HashSet<Id> = if few { HashSet::new() } else { s.clips().map(|(_, c)| c.id).collect() };
            let there = |id: Id| if few { s.find_clip(id).is_some() } else { all.contains(&id) };
            sel.clips.retain(|id| there(*id));
            // The layers of a title have keyframes too.
            let project = &self.project;
            let inside = |id: Id| project.sequences.iter().any(|q| q.title && q.find_clip(id).is_some());
            sel.keys.retain(|k| there(k.0) || inside(k.0));
        }
        sel.transition = sel.transition.filter(|id| s.tracks.iter().any(|t| t.transitions.iter().any(|x| x.id == *id)));
        sel.marker = sel.marker.filter(|id| s.markers.iter().any(|m| m.id == *id));
        sel.scene = sel.scene.filter(|id| s.scene(*id).is_some());
        sel.track = sel.track.filter(|id| s.track(*id).is_some());
        sel.gap = sel.gap.filter(|(t, f)| s.track(*t).is_some_and(|t| t.clip_at(*f).is_none()));
        if !sel.media.is_empty() {
            let there: HashSet<Id> = self.project.media.iter().map(|m| m.id).collect();
            sel.media.retain(|id| there.contains(id));
        }
        self.target_video = self.target_video.filter(|id| s.track(*id).is_some());
        self.target_audio = self.target_audio.filter(|id| s.track(*id).is_some());
    }

    /// Goes where an agent or the assistant points.
    fn look_at(&mut self, f: Focus, cx: &mut Context<Self>) {
        if f.sequence != 0 && f.sequence != self.project.active_sequence {
            self.edit(Command::SetActiveSequence { id: f.sequence }, cx);
        }
        if !f.clips.is_empty() {
            self.selection = Selection { clips: f.clips, media: self.selection.media.clone(), ..Default::default() };
        }
        if !f.media.is_empty() {
            self.selection.media = f.media.clone();
            cx.emit(AppEvent::RevealMedia(f.media));
        }
        self.tidy();
        self.session.player().seek(f.playhead);
        cx.emit(AppEvent::Reveal(f.playhead));
    }

    // Reading

    /// The open sequence.
    pub fn sequence(&self) -> &Arc<Sequence> {
        self.project.active()
    }

    /// The clip whose values an inspector shows, with its track.
    pub fn primary(&self) -> Option<(&Arc<Track>, &Arc<Clip>)> {
        self.sequence().find_clip(*self.selection.clips.last()?)
    }

    /// All selected clips with their tracks, in the order they were selected.
    pub fn selected_clips(&self) -> Vec<(&Arc<Track>, &Arc<Clip>)> {
        if self.selection.clips.len() < 8 {
            return self.selection.clips.iter().filter_map(|id| self.sequence().find_clip(*id)).collect();
        }
        let want: HashSet<Id> = self.selection.clips.iter().copied().collect();
        self.sequence().clips().filter(|(_, c)| want.contains(&c.id)).collect()
    }

    /// One file by its name, several by their number.
    fn selected_files(&self, last: &MediaItem) -> (Selected, String, String) {
        match self.selection.media.len() {
            0 | 1 => (Selected::File, last.name.clone(), crate::names::file_line(last)),
            n => (Selected::File, format!("{n} files"), "Footage".into()),
        }
    }

    pub fn primary_media(&self) -> Option<&Arc<MediaItem>> {
        self.project.media(*self.selection.media.last()?)
    }

    /// True while a hand drags an edit that is not finished.
    pub fn is_sliding(&self) -> bool {
        self.slide.is_some()
    }

    pub fn playhead(&self) -> i64 {
        self.session.player().state().frame
    }

    /// The width of the film divided by its height.
    pub fn shape(&self) -> f32 {
        let set = &self.sequence().settings;
        set.width.max(1) as f32 / set.height.max(1) as f32
    }

    pub fn has_clips(&self) -> bool {
        self.sequence().duration() > 0
    }

    /// What is selected, as the right side tells kinds apart, with its name and one line that says what it is.
    pub fn selected(&self) -> (Selected, String, String) {
        // A file of the footage is shown while its list was used last, whatever is selected in the timeline.
        if let Some(file) = self.primary_media().filter(|_| self.area == "media") {
            return self.selected_files(file);
        }
        if let Some(small) = self.selected_beside_clips() {
            return small;
        }
        let mut clips = self.selected_clips();
        // A picture and its own sound count as one: the one that was clicked.
        if let Some((_, main)) = clips.last().filter(|(_, c)| c.link.is_some() && clips.len() == 2)
            && clips.iter().all(|(_, c)| c.link == main.link)
        {
            clips = clips.split_off(1);
        }
        match clips.as_slice() {
            [] => match (self.selection.track.and_then(|id| self.sequence().track(id)), self.primary_media()) {
                (Some(track), _) => (Selected::Track, track.name.clone(), "Track".into()),
                // A tool works on the film or on the clip at the playhead then, never on the file.
                (None, Some(file)) if self.frame.tool.is_none() => self.selected_files(file),
                (None, _) => (Selected::Nothing, self.project.name.clone(), "Film settings".into()),
            },
            [(track, clip)] => {
                let role = self.project.clip_role(track, clip);
                let kind = match (&clip.content, role) {
                    (Content::Multicam { .. }, _) => Selected::Camera,
                    (_, TrackRole::Caption) => Selected::Caption,
                    (_, TrackRole::Title) => Selected::Title,
                    (_, TrackRole::Look) => Selected::Look,
                    (_, TrackRole::Picture) => Selected::Picture,
                    (_, TrackRole::Voice | TrackRole::Music | TrackRole::Sound) => Selected::Sound,
                };
                let what = match (&clip.content, kind) {
                    (Content::Media { media }, _) => self.project.media(*media).map(|m| crate::names::file_line(m)).unwrap_or_default(),
                    (_, Selected::Camera) => "Camera clip".into(),
                    (_, Selected::Caption) => "Caption".into(),
                    (_, Selected::Title) => "Title".into(),
                    (_, Selected::Look) => "Look".into(),
                    (Content::Sequence { .. }, _) => "Nested clip".into(),
                    _ => "Clip".into(),
                };
                let name = Some(crate::names::clip_name(&self.project, clip)).filter(|n| !n.is_empty()).unwrap_or_else(|| what.clone());
                (kind, name, what)
            }
            many => (Selected::Several, format!("{} clips", many.len()), String::new()),
        }
    }

    /// A selected transition, gap, marker or scene, as [`Self::selected`] tells it.
    fn selected_beside_clips(&self) -> Option<(Selected, String, String)> {
        let (s, sel) = (self.sequence(), &self.selection);
        let rate = s.settings.rate;
        let long = |frames: i64| crate::names::time_name(rate.seconds(frames));
        if let Some((track, x)) = sel.transition.and_then(|id| s.tracks.iter().find_map(|t| Some((t, t.transitions.iter().find(|x| x.id == id)?)))) {
            let name = vv_core::registry::transition(&x.kind).map_or(x.kind.clone(), |d| d.name.to_string());
            return Some((Selected::Transition, name, format!("Transition on {}", track.name)));
        }
        if let Some((track, frame)) = sel.gap.and_then(|(id, f)| Some((s.track(id)?, f))) {
            let (a, b) = vv_core::query::gaps(track).into_iter().find(|(a, b)| (*a..*b).contains(&frame))?;
            return Some((Selected::Gap, "Gap".into(), format!("{} empty on {}", long(b - a), track.name)));
        }
        if let Some(m) = sel.marker.and_then(|id| s.markers.iter().find(|m| m.id == id)) {
            let name = if m.name.trim().is_empty() { "Marker".into() } else { m.name.clone() };
            return Some((Selected::Marker, name, format!("Marker at {}", rate.timecode(m.frame))));
        }
        let scene = sel.scene.and_then(|id| s.scene(id))?;
        let chapter = s.chapter_of(scene).map_or(String::new(), |c| format!(" in {}", c.name));
        Some((Selected::Scene, format!("{} {}", s.scene_number(scene.id)?, scene.name), format!("Scene{chapter}, {}", long(scene.duration))))
    }

    /// The sequences of the film that are not titles: id, name, and whether it is the open one.
    pub fn sequences(&self) -> Vec<(Id, String, bool)> {
        self.project.sequences.iter().filter(|s| !s.title).map(|s| (s.id, s.name.clone(), s.id == self.project.active_sequence)).collect()
    }

    pub fn open_sequence(&mut self, id: Id, cx: &mut Context<Self>) {
        if id != self.project.active_sequence {
            self.edit(Command::SetActiveSequence { id }, cx);
        }
    }

    /// The scene under the playhead: the name of its chapter, its number and its name. `None` in a film without
    /// scenes.
    pub fn scene_now(&self) -> Option<(Option<String>, usize, String)> {
        let sequence = self.sequence();
        // At the end of the film it is the last one.
        let at = self.playhead();
        let scene = sequence.scene_at(at).or_else(|| sequence.scenes.iter().rev().find(|x| x.start <= at)).or_else(|| sequence.scenes.first())?;
        let chapter = sequence.chapter_of(scene).map(|c| c.name.clone());
        Some((chapter, sequence.scene_number(scene.id)?, scene.name.clone()))
    }

    /// The marked range, or `None` when neither end is set. A missing end is the start or end of the sequence.
    pub fn marked(&self) -> Option<(i64, i64)> {
        let s = self.sequence();
        if s.mark_in.is_none() && s.mark_out.is_none() {
            return None;
        }
        let (a, b) = (s.mark_in.unwrap_or(0), s.mark_out.unwrap_or(s.duration()));
        (b > a).then_some((a, b))
    }

    /// What the assistant should know about where the user is.
    pub fn focus(&self) -> Focus {
        Focus {
            sequence: self.project.active_sequence,
            playhead: self.playhead(),
            clips: self.selection.clips.clone(),
            media: self.selection.media.clone(),
            range: self.marked().map(|(a, b)| [a, b]),
        }
    }

    /// Whether the automatic copy has everything that is not saved yet.
    pub fn is_copied(&self) -> bool {
        self.dirty && self.copied.is_some_and(|c| c >= self.changed)
    }

    pub fn can_undo(&self) -> bool {
        self.undo_label.is_some()
    }

    pub fn can_redo(&self) -> bool {
        self.redo_label.is_some()
    }

    pub fn is_busy(&self) -> bool {
        self.busy > 0
    }

    pub fn running_jobs(&self) -> impl Iterator<Item = &JobInfo> {
        self.jobs.iter().filter(|j| !j.state.is_over())
    }

    // Editing

    /// Runs one edit. Shows the reason when it is not possible, and returns `None`.
    pub fn edit(&mut self, command: Command, cx: &mut Context<Self>) -> Option<Outcome> {
        stale_message(cx);
        let r = self.session.apply("user", command);
        self.after(r, cx)
    }

    /// Runs several edits as one undo step called `label`. All of them happen, or none.
    pub fn edit_all(&mut self, label: &str, commands: Vec<Command>, cx: &mut Context<Self>) -> Option<Outcome> {
        if commands.is_empty() {
            return None;
        }
        stale_message(cx);
        let r = self.session.apply_all("user", label, commands);
        self.after(r, cx)
    }

    fn after(&mut self, r: vv_core::editor::EditResult<Outcome>, cx: &mut Context<Self>) -> Option<Outcome> {
        self.refresh();
        cx.notify();
        match r {
            Ok(o) => {
                if let Some(n) = o.notes.first() {
                    let rate = self.sequence().settings.rate;
                    toast(Tone::Info, in_time(n, rate), cx);
                }
                Some(o)
            }
            Err(e) => {
                let rate = self.sequence().settings.rate;
                toast(Tone::Warn, in_time(&e.to_string(), rate), cx);
                None
            }
        }
    }

    /// Runs the commands of a drag. `Live` calls replace each other, always starting from the state before the drag;
    /// `Done` keeps the last result as one undo step called `label`; `Cancel` puts everything back. `Done` without a
    /// `Live` before it is a plain edit.
    ///
    /// Returns the outcome, or the reason why this position is not possible. That is not shown to the user, since a drag
    /// passes over many places.
    pub fn slide(&mut self, label: &str, commands: Vec<Command>, phase: Phase, cx: &mut Context<Self>) -> Result<Outcome, String> {
        // Another drag ends this one and keeps it. Giving up is not another drag, whatever name it comes with.
        if phase != Phase::Cancel && self.slide.as_ref().is_some_and(|s| s.label != label) {
            self.session.end_gesture();
            self.slide = None;
        }
        if self.slide.is_none() && phase != Phase::Cancel {
            stale_message(cx);
        }
        let out = match phase {
            Phase::Cancel => {
                if self.slide.take().is_some() {
                    self.session.cancel_gesture();
                }
                Ok(Outcome::default())
            }
            Phase::Live | Phase::Done => {
                if self.slide.is_none() && phase == Phase::Done {
                    let r = if commands.is_empty() { Ok(Outcome::default()) } else { self.session.apply_all("user", label, commands) };
                    self.refresh();
                    cx.notify();
                    if let Err(e) = &r {
                        toast(Tone::Warn, e.to_string(), cx);
                    }
                    return r.map_err(|e| e.to_string());
                }
                if self.slide.is_none() {
                    crate::trimming::begin(self.sequence().clone(), cx);
                    self.session.begin_gesture(label);
                }
                let r = self.session.gesture(&commands).map_err(|e| e.to_string());
                self.slide = Some(Slide { label: label.into(), last: commands });
                if phase == Phase::Done {
                    self.slide = None;
                    self.session.end_gesture();
                }
                r
            }
        };
        self.refresh();
        self.follow_trim(cx);
        cx.notify();
        out
    }

    /// Tells the picture what the open drag trims. Nothing once there is no drag.
    fn follow_trim(&mut self, cx: &mut Context<Self>) {
        let two = crate::trimming::follow(self.slide.as_ref().map(|s| &s.last[..]), self.sequence(), cx);
        self.set_two(two, cx);
    }

    /// The command that changes a setting of a clip the way people expect: a setting with keyframes gets one at the
    /// playhead, any other is just set. `path` is such as `transform.position`.
    pub fn param_command(&self, clip: Id, path: &str, value: Value) -> Command {
        let c = self.sequence().find_clip(clip).map(|(_, c)| c);
        let animated = c.and_then(|c| vv_core::ops::read_param(c, path)).is_some_and(|p| !p.keys.is_empty());
        match c.filter(|_| animated) {
            Some(c) => Command::SetKey { clip, path: path.into(), frame: (self.playhead() - c.start).clamp(0, (c.duration - 1).max(0)), value, ease: None },
            None => Command::SetParam { clip, path: path.into(), value },
        }
    }

    /// Ends an open drag and keeps what it did.
    pub fn end_slide(&mut self, cx: &mut Context<Self>) {
        if self.slide.take().is_some() {
            self.session.end_gesture();
            self.refresh();
            self.follow_trim(cx);
            cx.notify();
        }
    }

    /// Takes back the person's own last step. Steps of an AI stay, also those that came after it. Where one of them
    /// changed the same part, a line says so and nothing happens.
    pub fn undo(&mut self, cx: &mut Context<Self>) {
        self.step_own(true, cx);
    }

    pub fn redo(&mut self, cx: &mut Context<Self>) {
        self.step_own(false, cx);
    }

    /// False when there was no step, or when it could not be taken alone.
    fn step_own(&mut self, back: bool, cx: &mut Context<Self>) -> bool {
        self.end_slide(cx);
        stale_message(cx);
        let done = if back { self.session.undo_as(PERSON) } else { self.session.redo_as(PERSON) };
        self.refresh();
        cx.notify();
        match done {
            Ok(label) => label.is_some(),
            Err(e) => {
                toast(Tone::Warn, e.to_string(), cx);
                false
            }
        }
    }

    /// Why Undo is off. The steps of an AI are undone where they are listed.
    pub fn nothing_to_undo(&self) -> SharedString {
        let others = self.session.steps().0.iter().any(|s| s.who != PERSON);
        if others { "Nothing of yours is left to undo. What an AI did is undone in Since" } else { "Nothing was changed yet" }.into()
    }

    /// The steps that were made, oldest first, and after them those that can be done again, the next one first.
    pub fn history(&self) -> Vec<PastStep> {
        let (undo, redo) = self.session.steps();
        past(undo, redo)
    }

    /// Goes back or forward until `own` steps of the person are in place. What others did stays as it is.
    pub fn go_to_step(&mut self, own: usize, cx: &mut Context<Self>) {
        loop {
            let now = self.session.steps().0.iter().filter(|s| s.who == PERSON).count();
            if now == own || !self.step_own(now > own, cx) {
                break;
            }
        }
    }

    // Selection

    /// Selects a clip, and with linking on also the picture or sound that belongs to it.
    pub fn pick_clip(&mut self, clip: Id, how: Pick, alone: bool, cx: &mut Context<Self>) {
        self.leave_footage();
        let mut ids = if alone { vec![clip] } else { self.with_partners(&[clip], prefs::get(cx).linking) };
        // The clip that was clicked is the primary one.
        ids.retain(|id| *id != clip);
        ids.push(clip);
        let was = self.selection.has(clip);
        let mut now = match how {
            Pick::Only => vec![],
            _ => std::mem::take(&mut self.selection.clips),
        };
        now.retain(|id| !ids.contains(id));
        if how != Pick::Toggle || !was {
            now.extend(ids);
        }
        self.set_clips(now, cx);
    }

    /// The clips themselves, everything in their groups and, with `linked`, the picture and sound that belong together.
    pub fn with_partners(&self, clips: &[Id], linked: bool) -> Vec<Id> {
        let s = self.sequence();
        let want: HashSet<Id> = clips.iter().copied().collect();
        let (mut links, mut groups) = (HashSet::new(), HashSet::new());
        for (_, c) in s.clips().filter(|(_, c)| want.contains(&c.id)) {
            links.extend(c.link.filter(|_| linked));
            groups.extend(c.group);
        }
        let mut out = clips.to_vec();
        if !links.is_empty() || !groups.is_empty() {
            out.extend(
                s.clips()
                    .filter(|(_, c)| !want.contains(&c.id) && (c.link.is_some_and(|l| links.contains(&l)) || c.group.is_some_and(|g| groups.contains(&g))))
                    .map(|(_, c)| c.id),
            );
        }
        out
    }

    /// Selects exactly these clips.
    pub fn set_clips(&mut self, clips: Vec<Id>, cx: &mut Context<Self>) {
        // A clip that is chosen now is what the hand is on, not the file that was chosen in the footage before it.
        if !clips.is_empty() && clips != self.selection.clips {
            self.leave_footage();
        }
        let next = Selection { clips, track: self.selection.track, media: std::mem::take(&mut self.selection.media), ..Default::default() };
        self.set_selection(next, cx);
    }

    /// Keys and the right side turn from the files of the footage to the timeline.
    fn leave_footage(&mut self) {
        if self.area == "media" {
            self.area = "timeline".into();
        }
    }

    /// Replaces the selection as a whole.
    pub fn set_selection(&mut self, selection: Selection, cx: &mut Context<Self>) {
        if self.selection != selection {
            self.selection = selection;
        }
        cx.notify();
    }

    pub fn select_media(&mut self, media: Vec<Id>, cx: &mut Context<Self>) {
        self.selection.media = media;
        cx.notify();
    }

    /// Selects nothing in the timeline. False when nothing was selected.
    pub fn clear_selection(&mut self, cx: &mut Context<Self>) -> bool {
        if self.selection.timeline_is_empty() {
            return false;
        }
        self.set_clips(vec![], cx);
        true
    }

    // Tools and pages

    pub fn set_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        self.tool = tool;
        self.tool_before = None;
        cx.notify();
    }

    // NEXT: goes with `Workspace`.
    pub fn set_workspace(&mut self, w: Workspace, cx: &mut Context<Self>) {
        match w.tool() {
            Some(tool) => self.show_tool(tool, cx),
            None => self.leave_tool(cx),
        }
    }

    // The frame

    /// The name the frame of this film is kept under: its file.
    fn film(&self) -> Option<String> {
        self.path.as_ref().map(|p| p.to_string_lossy().into_owned())
    }

    /// Takes the frame as it was when this film was last open.
    fn recall_frame(&mut self, cx: &mut Context<Self>) {
        let kept = self.film().and_then(|f| prefs::get(cx).films.get(&f).cloned());
        self.frame = kept.as_ref().map(Frame::from_kept).unwrap_or_default();
        self.workspace = Workspace::Edit;
        // The tool comes back when its region is in this build.
        if let Some(tool) = kept.and_then(|k| k.tool).filter(|t| crate::registry::tool(t, cx).is_some()) {
            self.show_tool(&tool, cx);
        }
    }

    /// Changes the frame, keeps it for the film and draws again.
    pub fn frame(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Frame)) {
        let before = self.frame.clone();
        change(&mut self.frame);
        if self.frame == before {
            return;
        }
        self.workspace = Workspace::of_tool(self.frame.tool.as_deref());
        if let Some(film) = self.film() {
            let kept = self.frame.kept();
            prefs::set(cx, |p| p.keep_film(film, kept));
        }
        cx.notify();
    }

    /// The key of a list: it closes the side when that list is open, and opens the list otherwise.
    pub fn turn_list(&mut self, id: &str, cx: &mut Context<Self>) {
        self.frame(cx, |f| f.turn_list(id));
    }

    pub fn show_list(&mut self, id: &str, cx: &mut Context<Self>) {
        self.frame(cx, |f| f.show_list(id));
    }

    /// Opens or closes a side.
    pub fn turn_side(&mut self, left: bool, cx: &mut Context<Self>) {
        self.frame(cx, |f| {
            // The whole film has no sides, so the key of a side leaves it and shows that side.
            if std::mem::take(&mut f.whole_film) {
                *(if left { &mut f.left } else { &mut f.right }) = false;
            }
            if left {
                f.left = !f.left;
                f.asked = f.left;
                f.before_tool = None;
            } else {
                f.right = !f.right;
            }
        });
    }

    pub fn show_side(&mut self, left: bool, cx: &mut Context<Self>) {
        if !(if left { self.frame.left } else { self.frame.right }) {
            self.turn_side(left, cx);
        }
    }

    /// Pins a side, or lets it go.
    pub fn turn_pin(&mut self, left: bool, cx: &mut Context<Self>) {
        self.frame(cx, |f| if left { f.pin_left = !f.pin_left } else { f.pin_right = !f.pin_right });
    }

    /// Puts a tool in the place of the timeline, with the list that goes with it.
    pub fn show_tool(&mut self, id: &str, cx: &mut Context<Self>) {
        let list = crate::registry::tool(id, cx).and_then(|t| t.list);
        // A tool works on the clip, whatever file was chosen before.
        self.leave_footage();
        let opens = self.frame.tool.as_deref() != Some(id);
        self.frame(cx, |f| f.show_tool(id, list));
        if opens && matches!(id, "masks" | "movement" | "effects") && self.selection.clips.is_empty() {
            // Nothing was chosen, so the picture that is seen is meant.
            if let Some(id) = self.seen() {
                self.set_clips(vec![id], cx);
            }
        }
        if let Some(at) = self.elsewhere().filter(|_| opens).and_then(|c| place_for(id, &c)) {
            cx.defer(move |cx| transport(cx).update(cx, |t, cx| t.seek(at, cx)));
        }
    }

    /// The topmost clip with a picture of its own at the playhead. Titles and looks over it are passed over.
    pub(crate) fn seen(&self) -> Option<Id> {
        let own = |c: &Clip| c.enabled && matches!(c.content, Content::Media { .. } | Content::Multicam { .. } | Content::Sequence { .. });
        let shown = self.sequence().tracks.iter().rev().filter(|t| t.kind == TrackKind::Video && !t.hidden);
        shown.filter_map(|t| t.clip_at(self.playhead())).find(|c| own(c)).map(|c| c.id)
    }

    /// The one selected clip with a picture, when the playhead stands elsewhere.
    fn elsewhere(&self) -> Option<Arc<Clip>> {
        let mut all = self.selected_clips().into_iter().filter(|(t, _)| t.kind == TrackKind::Video);
        let (_, clip) = all.next()?;
        (all.next().is_none() && !clip.contains(self.playhead())).then(|| clip.clone())
    }

    /// Back to the timeline.
    pub fn leave_tool(&mut self, cx: &mut Context<Self>) {
        self.frame(cx, |f| {
            f.leave_tool();
            f.whole_film = false;
        });
    }

    /// The key of a tool: it closes the tool when it is open, and goes to it otherwise.
    pub fn turn_tool(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.frame.tool.as_deref() == Some(id) { self.leave_tool(cx) } else { self.show_tool(id, cx) }
    }

    /// The large picture, and back.
    pub fn turn_large(&mut self, cx: &mut Context<Self>) {
        self.frame(cx, Frame::turn_large);
    }

    /// The height of the timeline as the person wants it. `None` is the resting height.
    pub fn set_timeline_height(&mut self, height: Option<f32>, cx: &mut Context<Self>) {
        self.frame(cx, |f| f.timeline = height);
    }

    /// Which groups of the timeline are open.
    pub fn set_groups(&mut self, groups: Vec<String>, cx: &mut Context<Self>) {
        self.frame(cx, |f| f.groups = Some(groups));
    }

    /// Shows two frames in the place of the picture, or one again.
    pub fn set_two(&mut self, two: bool, cx: &mut Context<Self>) {
        if self.frame.two != two {
            self.frame.two = two;
            cx.notify();
        }
    }

    pub fn turn_whole_film(&mut self, cx: &mut Context<Self>) {
        self.frame(cx, |f| f.whole_film = !f.whole_film);
    }

    pub fn set_page(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        if page == Page::Start {
            self.session.player().pause();
        }
        cx.notify();
    }

    /// Notes which panel is in use. Panels call it when they are clicked.
    pub fn set_area(&mut self, area: impl Into<SharedString>, cx: &mut Context<Self>) {
        let area = area.into();
        if self.area != area {
            self.area = area;
            cx.notify();
        }
    }

    // Long work

    /// Runs `work` on another thread with the session, then `then` on the window thread. The title bar shows that
    /// something is going on.
    pub fn run<T: Send + 'static>(
        &mut self,
        work: impl FnOnce(&Session) -> T + Send + 'static,
        then: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.busy += 1;
        cx.notify();
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let out = cx.background_executor().spawn(async move { work(&session) }).await;
            this.update(cx, |s, cx| {
                s.busy -= 1;
                s.refresh();
                then(s, out, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Like `run`, for work that ends with a clip in the timeline: a placeholder shows where it will land until then.
    pub fn run_for<T: Send + 'static>(
        &mut self,
        coming: Coming,
        work: impl FnOnce(&Session) -> T + Send + 'static,
        then: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let waiting = self.coming.expect(coming);
        self.run(
            work,
            move |s, out, cx| {
                s.coming.arrived(waiting);
                then(s, out, cx);
            },
            cx,
        );
    }

    /// Adds files and folders to the footage, and says which of them did not work. Tables are asked for their chart.
    pub fn import(
        &mut self,
        paths: Vec<PathBuf>,
        bin: Option<Id>,
        then: impl FnOnce(&mut Self, Vec<Id>, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        if let Some(d) = paths.first().and_then(|p| p.parent()) {
            let d = d.to_path_buf();
            prefs::set(cx, |p| p.last_folder = Some(d));
        }
        // A table is no footage. It is asked for its chart.
        let (tables, paths): (Vec<PathBuf>, Vec<PathBuf>) = paths.into_iter().partition(|p| crate::tool_call::is_table(p));
        if !tables.is_empty() {
            cx.defer(move |cx| {
                let Some(window) = cx.windows().first().copied() else { return };
                window.update(cx, |_, window, cx| crate::asks::tables::open(tables, window, cx)).ok();
            });
            if paths.is_empty() {
                return then(self, vec![], cx);
            }
        }
        self.run(
            move |s| s.import("user", &paths, bin),
            |s, out, cx| {
                match out.failed.as_slice() {
                    [] => {}
                    [(p, why)] => toast(Tone::Bad, format!("{} could not be added. {why}", file_name(p)), cx),
                    many => {
                        toast(Tone::Bad, format!("{} files could not be added. The first one: {}. {}", many.len(), file_name(&many[0].0), many[0].1), cx)
                    }
                }
                if out.added.is_empty() && !out.existing.is_empty() && out.failed.is_empty() {
                    toast(Tone::Info, "These files are in the film already.", cx);
                }
                let mut ids = out.added;
                ids.extend(out.existing);
                if !ids.is_empty() {
                    s.selection.media = ids.clone();
                    cx.emit(AppEvent::RevealMedia(ids.clone()));
                }
                then(s, ids, cx);
            },
            cx,
        );
    }
}

/// The last part of a path, for messages.
pub fn file_name(p: &Path) -> String {
    p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned()
}

/// The playhead, playback settings and sound levels.
pub struct Transport {
    session: Arc<Session>,
    pub frame: i64,
    pub playing: bool,
    /// 1 is normal, negative plays backwards.
    pub speed: f64,
    pub looping: bool,
    /// Part of the full size: 1, 0.5, 0.25, or 0 for automatic.
    pub quality: f32,
    pub volume: f32,
    pub muted: bool,
    pub dropped: u64,
    /// The size really drawn now, as a part of the full size.
    pub scale: f32,
    /// The sound output in use, or `None` when there is none.
    pub output: Option<String>,
    /// Bumped with every new picture; read it with `session.player().picture()`.
    pub picture: u64,
    ticking: bool,
}

/// The player may have a new picture.
pub struct NewPicture;

impl EventEmitter<NewPicture> for Transport {}

impl Transport {
    fn new(session: Arc<Session>) -> Self {
        let mut t = Self {
            session,
            frame: 0,
            playing: false,
            speed: 1.,
            looping: false,
            quality: 0.,
            volume: 1.,
            muted: false,
            dropped: 0,
            scale: 1.,
            output: None,
            picture: 0,
            ticking: false,
        };
        t.read();
        t
    }

    fn read(&mut self) -> bool {
        let s = self.session.player().state();
        let changed = (s.frame, s.playing, s.speed, s.looping, s.quality) != (self.frame, self.playing, self.speed, self.looping, self.quality);
        (self.frame, self.playing, self.speed, self.looping, self.quality) = (s.frame, s.playing, s.speed, s.looping, s.quality);
        if !self.muted {
            self.volume = s.volume;
        }
        (self.dropped, self.scale, self.output) = (s.dropped, s.scale, s.output);
        changed
    }

    /// Every notice draws the whole window again. The tools look at each new picture; elsewhere only the view that shows it
    /// is told, with [`NewPicture`].
    fn sync(&mut self, tool: bool, cx: &mut Context<Self>) {
        let changed = self.read();
        self.picture += 1;
        cx.emit(NewPicture);
        if changed || tool {
            cx.notify();
        }
        self.tick(cx);
    }

    /// Follows the clock while playing, also when pictures come late.
    fn tick(&mut self, cx: &mut Context<Self>) {
        if self.ticking || !self.playing {
            return;
        }
        self.ticking = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(16)).await;
                let go = this.update(cx, |t, cx| {
                    if t.read() {
                        cx.notify();
                    }
                    t.ticking = t.playing;
                    t.playing
                });
                if !go.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Moves the playhead. Negative frames mean the start.
    pub fn seek(&mut self, frame: i64, cx: &mut Context<Self>) {
        self.session.player().seek(frame.max(0));
        self.read();
        cx.notify();
    }

    /// The same for the person's own hand: dragging the playhead or stepping by a frame. While the film stands, the sound under
    /// the new place is heard once. Agents, edits and undo use [`Transport::seek`], which is silent.
    pub fn scrub(&mut self, frame: i64, cx: &mut Context<Self>) {
        self.session.player().scrub(frame.max(0));
        self.read();
        cx.notify();
    }

    pub fn play(&mut self, speed: f64, cx: &mut Context<Self>) {
        let p = self.session.player();
        p.set_speed(speed);
        p.play();
        self.read();
        self.tick(cx);
        cx.notify();
    }

    pub fn pause(&mut self, cx: &mut Context<Self>) {
        self.session.player().pause();
        self.session.player().set_speed(1.);
        self.read();
        cx.notify();
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.playing { self.pause(cx) } else { self.play(1., cx) }
    }

    /// The L and J keys: each press goes one step faster that way.
    pub fn shuttle(&mut self, forward: bool, cx: &mut Context<Self>) {
        // The player starts over when it is at its end. These keys must not jump, so they stay there.
        let last = self.session.project().active().duration() - 1;
        if !self.playing && !self.looping && nowhere_to_go(self.frame, last, forward) {
            return;
        }
        self.play(shuttle_speed(if self.playing { self.speed } else { 0. }, forward), cx);
    }

    pub fn set_looping(&mut self, on: bool, cx: &mut Context<Self>) {
        self.session.player().set_looping(on);
        self.read();
        cx.notify();
    }

    pub fn set_quality(&mut self, quality: f32, cx: &mut Context<Self>) {
        self.session.player().set_quality(quality);
        self.read();
        cx.notify();
    }

    pub fn set_volume(&mut self, volume: f32, cx: &mut Context<Self>) {
        self.volume = volume.clamp(0., 2.);
        self.muted = false;
        self.session.player().set_volume(self.volume);
        cx.notify();
    }

    pub fn set_muted(&mut self, muted: bool, cx: &mut Context<Self>) {
        self.muted = muted;
        self.session.player().set_volume(if muted { 0. } else { self.volume });
        cx.notify();
    }
}

/// Where the playhead stood in each sequence of the film: a sequence that is opened again is found as it was left.
#[derive(Default)]
struct Places {
    film: u64,
    at: HashMap<Id, i64>,
}

impl Places {
    /// The frame to go to when another sequence of the same film was opened. One that was never open begins at its start.
    fn turned(&mut self, film: u64, was: Id, is: Id, playhead: i64) -> Option<i64> {
        if self.film != film {
            *self = Self { film, at: HashMap::new() };
            return None;
        }
        (was != is).then(|| {
            self.at.insert(was, playhead);
            self.at.get(&is).copied().unwrap_or(0)
        })
    }
}

/// The next speed of the J and L keys.
pub fn shuttle_speed(now: f64, forward: bool) -> f64 {
    let sign = if forward { 1. } else { -1. };
    if now * sign <= 0. { sign } else { (now.abs() * 2.).clamp(1., 8.) * sign }
}

/// True at the end that this direction leads to.
fn nowhere_to_go(frame: i64, last: i64, forward: bool) -> bool {
    if forward { frame >= last } else { frame <= 0 }
}

/// A note of an edit counts in frames, since agents do. A person reads the time that the ruler shows.
fn in_time(note: &str, rate: vv_core::time::Rate) -> String {
    let mut out = String::new();
    for (i, part) in note.split("frame ").enumerate() {
        let digits = part.bytes().take_while(u8::is_ascii_digit).count();
        match part[..digits].parse() {
            Ok(f) if i > 0 => out += &(rate.timecode(f) + &part[digits..]),
            _ => out += &(if i > 0 { "frame ".to_owned() } else { String::new() } + part),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_of_an_edit_are_read_in_time() {
        let rate = vv_core::time::Rate::new(24, 1);
        assert_eq!(in_time("Nothing after frame 3657 moved: 'A frame here' is in the way at frame 48.", rate), "Nothing after 00:02:32:09 moved: 'A frame here' is in the way at 00:00:02:00.");
        assert_eq!(in_time("Nothing was changed.", rate), "Nothing was changed.");
    }

    #[test]
    fn the_key_of_a_list_leaves_the_whole_film() {
        let mut f = Frame { left: true, whole_film: true, ..Default::default() };
        f.turn_list("looks");
        assert!(!f.whole_film && f.left && f.list == "looks");
        f.whole_film = true;
        f.turn_list("looks");
        assert!(!f.whole_film && f.left, "the list was not in sight, so its key shows it and does not close it");
        f.turn_list("looks");
        assert!(!f.left);
    }

    #[test]
    fn a_sequence_is_found_as_it_was_left() {
        let mut p = Places::default();
        assert_eq!(p.turned(1, 5, 5, 0), None, "a film was opened");
        assert_eq!(p.turned(1, 5, 5, 900), None, "an edit moves nothing");
        assert_eq!(p.turned(1, 5, 8, 900), Some(0));
        assert_eq!(p.turned(1, 8, 5, 40), Some(900));
        assert_eq!(p.turned(1, 5, 8, 910), Some(40));
        assert_eq!(p.turned(2, 8, 5, 40), None, "another film with the same numbers");
    }

    #[test]
    fn undo_and_its_button_speak_of_the_persons_own_last_step() {
        use vv_core::edit::{NewClip, Placement};
        use vv_core::model::TrackKind;
        let dir = std::env::temp_dir().join(format!("vv-own-steps-{}", std::process::id()));
        let session = Session::new(vv_engine::Folders::inside(&dir));
        let film = session.project().active().tracks_of(TrackKind::Video).next().unwrap().id;
        let add = |start| {
            let clip = NewClip { duration: Some(50), ..NewClip::new(Content::Generator { kind: "solid".into() }, start) };
            Command::AddClip { track: film, clip: Box::new(clip), placement: Placement::Overwrite }
        };
        session.apply_all(PERSON, "First", vec![add(0)]).unwrap();
        session.apply_all(PERSON, "Second", vec![add(100)]).unwrap();
        session.apply_all("Claude", "Third", vec![add(200)]).unwrap();
        let lines = || {
            let (undo, redo) = session.steps();
            past(undo, redo)
        };
        let short = |l: &PastStep| (l.label.clone(), l.who.clone(), l.own, l.ahead);
        let of = |label: &str, who: Option<&str>, own, ahead| (label.to_string(), who.map(String::from), own, ahead);
        assert_eq!(lines().iter().map(short).collect::<Vec<_>>(), [of("First", None, 1, false), of("Second", None, 2, false), of("Third", Some("Claude"), 2, false)]);
        // What Ctrl Z does.
        assert_eq!(session.undo_as(PERSON).unwrap().as_deref(), Some("Second"), "not the step of the AI, though it is the last");
        assert_eq!(lines().iter().map(short).collect::<Vec<_>>(), [of("First", None, 1, false), of("Third", Some("Claude"), 1, false), of("Second", None, 2, true)]);
        assert_eq!(session.undo_as(PERSON).unwrap().as_deref(), Some("First"));
        // The next one to do again comes first, and that is the one Redo names.
        let (_, redo) = session.steps();
        assert_eq!(redo.iter().find(|s| s.who == PERSON).map(|s| s.label.as_str()), Some("First"));
        assert_eq!(session.redo_as(PERSON).unwrap().as_deref(), Some("First"));
        assert_eq!(session.undo_as("Claude").unwrap().as_deref(), Some("Third"), "an AI takes back its own");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shuttle_keys_stay_at_the_ends() {
        assert!(nowhere_to_go(0, 99, false) && nowhere_to_go(99, 99, true) && nowhere_to_go(150, 99, true));
        assert!(!nowhere_to_go(0, 99, true) && !nowhere_to_go(99, 99, false));
        assert!(nowhere_to_go(0, -1, true), "an empty sequence has nothing to play");
    }

    #[test]
    fn shuttle_keys_speed_up_and_turn_around() {
        assert_eq!(shuttle_speed(0., true), 1.);
        assert_eq!(shuttle_speed(1., true), 2.);
        assert_eq!(shuttle_speed(8., true), 8.);
        assert_eq!(shuttle_speed(4., false), -1.);
        assert_eq!(shuttle_speed(-1., false), -2.);
    }

    #[test]
    fn a_drag_goes_on_and_ends_as_one_step_when_an_agent_edits_meanwhile() {
        use vv_core::edit::{NewClip, Placement};
        use vv_core::model::{Content, TrackKind};
        let dir = std::env::temp_dir().join(format!("vv-drag-{}", std::process::id()));
        let session = Session::new(vv_engine::Folders::inside(&dir));
        let film = session.project().active().tracks_of(TrackKind::Video).next().unwrap().id;
        let add = |start| {
            let clip = NewClip { duration: Some(50), ..NewClip::new(Content::Generator { kind: "solid".into() }, start) };
            Command::AddClip { track: film, clip: Box::new(clip), placement: Placement::Overwrite }
        };
        let clip = session.apply("user", add(0)).unwrap().first();
        let start = |id| session.project().active().find_clip(id).map(|(_, c)| c.start);
        let before = session.steps().0.len();
        let drag = |delta| vec![Command::MoveClips { ids: vec![clip], delta, track_delta: 0, placement: Placement::default(), linked: true }];
        session.begin_gesture("Move clip");
        session.gesture(&drag(30)).unwrap();
        // The mouse is down, and an agent adds a clip further on.
        let other = session.apply("Cutter", add(500)).unwrap().first();
        assert!(session.in_gesture(), "the drag is still open");
        Slide { label: "Move clip".into(), last: drag(30) }.show_again(&session);
        assert_eq!((start(clip), start(other)), (Some(30), Some(500)), "the clip is under the pointer, and the edit is there");
        session.gesture(&drag(80)).unwrap();
        session.end_gesture();
        assert_eq!((start(clip), start(other)), (Some(80), Some(500)));
        let made: Vec<(String, String)> = session.steps().0[before..].iter().map(|s| (s.who.clone(), s.label.clone())).collect();
        assert_eq!(made.len(), 2, "one step for the agent and one for the whole drag: {made:?}");
        assert_eq!((made[0].0.as_str(), made[1].0.as_str(), made[1].1.as_str()), ("Cutter", "user", "Move clip"));
        // Undo takes the whole drag back and leaves what the agent did.
        session.undo();
        assert_eq!((start(clip), start(other)), (Some(0), Some(500)));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn what_is_on_its_way_is_listed_until_it_arrives() {
        let coming = |label: &str| Coming { label: label.into(), kind: vv_core::model::TrackKind::Audio, track: None, start: 0, frames: 90 };
        let mut a = Arrivals::default();
        let (first, second) = (a.expect(coming("Composing First light")), a.expect(coming("Adding Whoosh")));
        assert_eq!(a.all().count(), 2);
        a.arrived(first);
        assert_eq!(a.all().map(|c| c.label.as_str()).collect::<Vec<_>>(), ["Adding Whoosh"]);
        a.arrived(first);
        a.arrived(second);
        assert_eq!(a.all().count(), 0);
        a.clear();
        assert_ne!(a.expect(coming("Again")), second, "numbers are not used twice");
    }

    #[test]
    fn the_key_of_the_open_list_closes_the_side() {
        let mut f = Frame::default();
        assert!(f.left && f.list == FIRST_LIST);
        f.turn_list("looks");
        assert!(f.left && f.list == "looks");
        f.turn_list("looks");
        assert!(!f.left && f.list == "looks");
        f.turn_list("looks");
        assert!(f.left);
        f.show_list("looks");
        assert!(f.left, "showing never closes");
    }

    #[test]
    fn a_tool_brings_its_list_and_gives_the_old_one_back() {
        let mut f = Frame::default();
        f.show_tool("colour", Some("looks"));
        assert_eq!((f.tool.as_deref(), f.list.as_ref()), (Some("colour"), "looks"));
        f.leave_tool();
        assert_eq!((f.tool.clone(), f.list.as_ref()), (None, FIRST_LIST));

        // Another tool closes the open one, so its list goes back first. All settings leaves the list as it was.
        f.turn_list("notes");
        f.show_tool("sound", Some("sound"));
        f.show_tool("settings", None);
        assert_eq!((f.tool.as_deref(), f.list.as_ref()), (Some("settings"), "notes"));
        f.show_tool("colour", Some("looks"));
        f.show_tool("movement", Some("effects"));
        assert_eq!(f.list.as_ref(), "effects");
        f.leave_tool();
        assert_eq!((f.tool.clone(), f.list.as_ref()), (None, "notes"));
        f.turn_list("footage");

        // Unless the person chose another list meanwhile.
        f.show_tool("colour", Some("looks"));
        f.turn_list("notes");
        f.leave_tool();
        assert_eq!(f.list.as_ref(), "notes");
    }

    #[test]
    fn the_library_closes_the_left_side_unless_it_is_pinned() {
        let mut f = Frame::default();
        f.show_tool("library", None);
        assert!(!f.left);
        f.leave_tool();
        assert!(f.left && f.list == FIRST_LIST);
        f.pin_left = true;
        f.show_tool("library", None);
        assert!(f.left);
    }

    #[test]
    fn the_large_picture_gives_everything_back() {
        let mut f = Frame { timeline: Some(400.), groups: Some(vec!["picture".into()]), pin_right: true, ..Default::default() };
        let before = f.clone();
        f.turn_large();
        assert!(!f.left && f.right, "a pinned side stays");
        assert_eq!((f.timeline, f.groups.clone()), (Some(0.), Some(vec![])));
        assert_eq!(f.kept().timeline, Some(400.), "what is kept is the frame it gives back");
        f.turn_large();
        assert_eq!(f, before);
    }

    #[test]
    fn a_frame_is_kept_and_comes_back() {
        let mut f = Frame { pin_left: true, right: false, timeline: Some(300.), ..Default::default() };
        f.turn_list("titles");
        assert!(f.asked, "a list the person opens takes the keys");
        f.turn_list(FIRST_LIST);
        f.show_tool("colour", Some("looks"));
        assert!(!f.asked, "a list that comes with a tool does not");
        let kept = f.kept();
        assert_eq!((kept.list.as_str(), kept.tool.as_deref()), (FIRST_LIST, Some("colour")), "the list is the one the tool will give back");
        let back = Frame::from_kept(&kept);
        assert_eq!((back.pin_left, back.right, back.timeline, back.list.as_ref()), (true, false, Some(300.), FIRST_LIST));
        assert_eq!(Frame::from_kept(&prefs::FilmFrame::default()), Frame::default());
    }

    #[test]
    fn the_tools_stand_where_the_workspaces_were() {
        for w in Workspace::ALL {
            assert_eq!(Workspace::of_tool(w.tool()), w);
        }
        assert_eq!(Workspace::of_tool(Some("words")), Workspace::Edit);
    }
}
