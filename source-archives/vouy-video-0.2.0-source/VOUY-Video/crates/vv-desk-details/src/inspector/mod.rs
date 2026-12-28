//! The settings of what is selected: the rows of the right side (`docs/design.md`, 3.8) and the tool All settings (6.1).
//! Rows come from the registry, so a new effect or setting shows up here without new code.

mod cards;
mod commands;
mod facts;
mod fonts;
mod groups;
mod inputs;
mod kinds;
mod near;
mod pad;
mod paste;
pub use crate::presets;
mod ramps;
mod rows;
mod settings;
mod side;
mod speed;
pub mod spot;
mod stack;
mod time;

use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{AnyView, App, Context, Entity, FocusHandle, Global, Render, StyleRefinement, WeakEntity, Window, canvas, div, prelude::*};
use serde::{Deserialize, Serialize};
use vv_core::model::{Clip, Project, Sequence, TrackKind};
use vv_core::{Id, ops, registry};

use self::inputs::Inputs;
use self::near::find_clip;
use self::spot::{Owner, Spot, spots};
use crate::commands::Do;
use crate::pictures::Thumbs;
use crate::prefs;
use crate::registry::{Registry, Selected, SideFace, ToolDef, ToolHead};
use crate::state::{AppEvent, AppState, Pick, app, transport};
use crate::theme::Theme;
use crate::ui::*;

const NOTE: &str = "inspector";
/// The tool All settings.
const TOOL: &str = "settings";

pub fn register(r: &mut Registry) {
    crate::asks::inspector::answer(crate::asks::inspector::Answers {
        type_text,
        type_over,
        keeps_shape,
        show_effects,
        paste_settings: |window, cx| paste::open(Place::Upper, window, cx),
        effect_columns: |window, cx| Some(effect_columns(window, cx)),
        effect_side: |window, cx| Some(rows_only(Mode::Effect, window, cx)),
        rows: |of, window, cx| Some(rows_only(Mode::Rows(of), window, cx)),
    });
    use Selected as S;
    for selected in [
        S::Nothing, S::Picture, S::Title, S::Caption, S::Sound, S::Look, S::Camera, S::Track, S::Several, S::Transition, S::Gap, S::Marker, S::Scene,
    ] {
        r.side_face(SideFace { selected, make: side_view });
    }
    r.tool(ToolDef {
        id: TOOL,
        name: "All settings",
        key: "open.settings",
        list: None,
        head: |cx| ToolHead { on: app(cx).read(cx).selected().1.into(), facts: "".into() },
        make: |window, cx| view(Mode::Settings, window, cx),
        side: None,
    });
    r.tool_head(TOOL, |head, _, cx| {
        let paste = named_command_button("edit.paste_attributes", cx).ghost().with_key();
        head.fact(paste.on_open(|place, window, cx| paste::open(Place::BelowEnd(place), window, cx)))
    });
    commands::register(r);
}

fn side_view(window: &mut Window, cx: &mut App) -> AnyView {
    view(Mode::Side, window, cx)
}

/// The effects of what is selected as columns, one for each effect, with a column that adds one at the end: the inside of
/// the tool Effects. It follows the selection and the playhead by itself. A column starts at the margin, and the view
/// needs the whole width and height under the head of the tool.
///
/// A click on the head of a column chooses it, a drag on its name changes the order, the switch turns it on and off, Del
/// takes the chosen one out, and a [`crate::state::Dragged::Effect`] that is dropped goes in at that place.
/// `asks::inspector::effect_columns` gives the same view to a region that does not know this crate.
pub fn effect_columns(window: &mut Window, cx: &mut App) -> AnyView {
    view(Mode::Effects, window, cx)
}

/// The settings that a view asks for: the clip, the path, and another name for it where it has one.
type Of = fn(&App) -> Vec<(Id, String, Option<&'static str>)>;

/// Rows as high as they are, one under the other. They need not know their room.
fn rows_only(mode: Mode, window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| Body::new(mode, window, cx)).into()
}

fn view(mode: Mode, window: &mut Window, cx: &mut App) -> AnyView {
    let body = cx.new(|cx| Body::new(mode, window, cx));
    if mode == Mode::Settings {
        cx.set_global(Settings(body.downgrade()));
    }
    cx.new(|_| Still { body }).into()
}

/// Keeps the rows still while the rest of the window redraws, such as during playback, and tells them how much room they
/// have.
struct Still {
    body: Entity<Body>,
}

impl Render for Still {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let body = self.body.clone();
        let room = canvas(
            move |b, window, cx| {
                let now = (f32::from(b.size.width), f32::from(b.size.height));
                let was = body.read(cx).room;
                if (was.0 - now.0).abs() > 0.5 || (was.1 - now.1).abs() > 0.5 {
                    let body = body.clone();
                    window.defer(cx, move |_, cx| {
                        body.update(cx, |b, cx| {
                            b.room = now;
                            cx.notify();
                        })
                    });
                }
            },
            |_, _, _, _| {},
        );
        div()
            .relative()
            .size_full()
            .child(AnyView::from(self.body.clone()).cached(StyleRefinement::default().size_full()))
            .child(room.absolute().inset_0())
    }
}

/// The open tool All settings, so that others can move it to a part.
struct Settings(WeakEntity<Body>);

impl Global for Settings {}

/// What a view shows.
#[derive(Clone, Copy)]
enum Mode {
    /// The rows of the right side: the first ones that fit.
    Side,
    /// Every setting, in columns.
    Settings,
    /// The effects only, in columns.
    Effects,
    /// The settings of the effect that is chosen there.
    Effect,
    /// The settings that another part of the window asks for.
    Rows(Of),
}

impl PartialEq for Mode {
    fn eq(&self, other: &Self) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}

/// The clip whose text gets the cursor as soon as its field is there. True when the text is a stand-in that typing
/// replaces.
struct Typing(Id, bool);

impl Global for Typing {}

/// True while a change of the size changes width and height together.
pub fn keeps_shape(cx: &App) -> bool {
    kept(cx).linked
}

/// Selects a title or a caption and puts the cursor into its text.
pub fn type_text(clip: Id, cx: &mut App) {
    app(cx).update(cx, |s, cx| s.pick_clip(clip, Pick::Only, true, cx));
    crate::window::show_panel("inspector", cx);
    cx.set_global(Typing(clip, false));
    app(cx).update(cx, |_, cx| cx.notify());
}

/// Like `type_text` for a clip that was just made: its text is selected, so what is typed next replaces it.
pub fn type_over(clip: Id, cx: &mut App) {
    type_text(clip, cx);
    cx.set_global(Typing(clip, true));
}

/// The clip whose text waits for the cursor.
pub fn waits_for_cursor(cx: &App) -> Option<Id> {
    cx.try_global::<Typing>().map(|t| t.0)
}

/// Gives the cursor to `input` when somebody asked for it.
fn take_cursor(clips: &[Id], input: &Entity<TextInput>, window: &mut Window, cx: &mut App) {
    if let Some(over) = cx.try_global::<Typing>().filter(|t| clips.contains(&t.0)).map(|t| t.1) {
        cx.remove_global::<Typing>();
        let input = input.clone();
        window.defer(cx, move |window, cx| input.update(cx, |i, cx| if over { i.focus_over(window, cx) } else { i.focus_all(window, cx) }));
    }
}

/// Moves All settings to the effects, after one was added elsewhere. Does nothing while it is closed.
pub fn show_effects(sound: bool, cx: &mut App) {
    go_to(if sound { "sound effects" } else { "effects" }, cx);
}

/// Moves All settings to one of its columns, if it is open.
fn go_to(column: &'static str, cx: &mut App) {
    if let Some(b) = cx.try_global::<Settings>().and_then(|c| c.0.upgrade()) {
        b.update(cx, |b, cx| {
            b.wanted = Some(column);
            cx.notify();
        });
    }
}

/// What stays between sessions, for all views together.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    /// Width and height of the size go together.
    linked: bool,
    /// A change of speed moves the clips behind.
    ripple: bool,
}

impl Global for Kept {}

impl Default for Kept {
    fn default() -> Self {
        Kept { linked: true, ripple: true }
    }
}

fn kept(cx: &App) -> Kept {
    cx.try_global::<Kept>().copied().unwrap_or_else(|| prefs::get(cx).note(NOTE).unwrap_or_default())
}

fn keep(cx: &mut App, change: impl FnOnce(&mut Kept)) {
    let mut now = kept(cx);
    change(&mut now);
    cx.set_global(now);
    cx.defer(move |cx| prefs::set(cx, |p| p.remember(NOTE, now)));
    app(cx).update(cx, |_, cx| cx.notify());
}

/// What the rows are about.
#[derive(Clone, Debug, PartialEq, Hash)]
enum Subject {
    /// Picture clips and sound clips. The sound that is linked to a selected picture is part of it.
    Clips {
        picture: Vec<Id>,
        sound: Vec<Id>,
    },
    Transition(Id),
    /// A track, and a frame inside the gap.
    Gap(Id, i64),
    Marker(Id),
    Scene(Id),
    Track(Id),
    Files(Vec<Id>),
    Film,
}

impl Subject {
    /// The same choice as the head of the right side makes.
    fn of(s: &AppState) -> Self {
        let sel = &s.selection;
        let files = || sel.media.iter().copied().filter(|m| s.project.media(*m).is_some()).collect();
        match s.selected().0 {
            Selected::Nothing => Subject::Film,
            Selected::File => Subject::Files(files()),
            Selected::Transition => sel.transition.map_or(Subject::Film, Subject::Transition),
            Selected::Gap => sel.gap.map_or(Subject::Film, |(track, frame)| Subject::Gap(track, frame)),
            Selected::Marker => sel.marker.map_or(Subject::Film, Subject::Marker),
            Selected::Scene => sel.scene.map_or(Subject::Film, Subject::Scene),
            Selected::Track => sel.track.map_or(Subject::Film, Subject::Track),
            _ => {
                let (picture, sound) = parts(s);
                Subject::Clips { picture, sound }
            }
        }
    }
}

/// The selected clips by what they give, with the sound that is linked to a selected picture.
fn parts(s: &AppState) -> (Vec<Id>, Vec<Id>) {
    let q = s.sequence();
    let is_sound = |id: Id| find_clip(q, id).is_some_and(|(t, _)| t.kind == TrackKind::Audio);
    let (mut sound, picture): (Vec<Id>, Vec<Id>) = s.selected_clips().iter().map(|(_, c)| c.id).partition(|id| is_sound(*id));
    if sound.is_empty() && !picture.is_empty() {
        sound = s.with_partners(&picture, true).into_iter().filter(|id| is_sound(*id)).collect();
    }
    (picture, sound)
}

/// The clips that count: a picture and its own sound are one.
fn each(q: &Sequence, picture: &[Id], sound: &[Id]) -> Vec<Id> {
    let link = |id: &Id| find_clip(q, *id).and_then(|(_, c)| c.link);
    let links: HashSet<Id> = picture.iter().filter_map(link).collect();
    let own = sound.iter().filter(|id| link(id).is_none_or(|l| !links.contains(&l)));
    own.chain(picture).copied().collect()
}

/// Whether something is not the same in all of these clips.
fn differ<T: PartialEq>(p: &Project, clips: &[Id], of: impl Fn(&Clip) -> T) -> bool {
    let mut all = clips.iter().filter_map(|id| clip_of(p, *id)).map(|c| of(c));
    all.next().is_some_and(|first| all.any(|other| other != first))
}

fn clip_of(p: &Project, id: Id) -> Option<&Arc<Clip>> {
    find_clip(p.active(), id).map(|(_, c)| c)
}

pub struct Body {
    mode: Mode,
    focus: FocusHandle,
    inputs: Inputs,
    /// Rows whose formula is open though they have none yet.
    exprs: HashSet<String>,
    /// The formula that was just opened and takes the keyboard.
    write: Option<String>,
    /// Something shown changes with the playhead.
    moving: bool,
    /// The playhead was over the clip when this was drawn.
    under: bool,
    frame: i64,
    drawn: Instant,
    /// The clips that lay over each other at the playhead when this was drawn.
    over: Vec<Id>,
    about: u64,
    room: (f32, f32),
    across: Scroller,
    /// The column that comes into sight with the next frame.
    wanted: Option<&'static str>,
    thumbs: Thumbs,
    pad: pad::Pad,
    /// The speed curve while a point of it is dragged.
    held: Option<speed::Held>,
    /// Which text of a title the rows are about.
    layer: Option<Id>,
    often: stack::Often,
}

impl Body {
    fn new(mode: Mode, _: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&app(cx), |b, _, cx| {
            if b.mode == Mode::Effects {
                stack::tell(cx);
            }
            cx.notify()
        })
        .detach();
        cx.subscribe(&app(cx), |b, _, e: &AppEvent, cx| match e {
            AppEvent::Media(_) => {
                b.thumbs.recheck();
                cx.notify();
            }
            AppEvent::Job(_) => cx.notify(),
            _ => {}
        })
        .detach();
        let drawn = crate::stills::stills(cx);
        cx.observe(&drawn, |b, _, cx| {
            if b.over.len() > 1 {
                cx.notify();
            }
        })
        .detach();
        cx.observe(&transport(cx), |b, t, cx| {
            let (frame, playing) = (t.read(cx).frame, t.read(cx).playing);
            if frame == b.frame {
                return;
            }
            let s = app(cx).read(cx);
            let under = s.primary().is_some_and(|(_, c)| c.contains(frame));
            let due = b.moving && (!playing || b.drawn.elapsed() > Duration::from_millis(90));
            if due || under != b.under || crate::arrange::pictures_at(&s.project, frame) != b.over {
                cx.notify();
            }
        })
        .detach();
        Self {
            mode,
            focus: cx.focus_handle(),
            inputs: Inputs::default(),
            exprs: HashSet::new(),
            write: None,
            moving: false,
            under: false,
            frame: -1,
            drawn: Instant::now(),
            over: vec![],
            about: 0,
            room: (0., 0.),
            across: Scroller::new(),
            wanted: None,
            thumbs: Thumbs::new(180),
            pad: pad::Pad::default(),
            held: None,
            layer: None,
            often: stack::Often::default(),
        }
    }

    /// Del takes the chosen effect out. Without one it means the clip, as everywhere.
    fn act(&mut self, a: &Do, _: &mut Window, cx: &mut Context<Self>) {
        if !matches!(a.0, "edit.delete" | "edit.ripple_delete") || !self.drop_chosen(cx) {
            cx.propagate();
        }
    }

    /// Where a setting is in each of the clips that have it. The last one is shown.
    fn spots_for(&self, key: &str, clips: &[Id], group: &str, p: &Project) -> Vec<Spot> {
        let mut out = spots(clips, group, key);
        // Every clip has a place in the frame and a level, whatever it shows.
        let all = match group {
            "transform" => registry::TRANSFORM.param(key).is_some(),
            "audio" => registry::STRIP.param(key).is_some(),
            _ => false,
        };
        if !all {
            out.retain(|s| matches!(s.owner, Owner::Clip(id) if clip_of(p, id).is_some_and(|c| ops::param_def(c, &s.path).is_ok())));
        }
        out
    }
}

/// Rows under each other, in a list that scrolls or at their own height.
fn stacked(lines: Vec<rows::Line>, scrolls: bool, cx: &App) -> gpui::AnyElement {
    let gap = crate::theme::Sizes::get(cx).gap_rows;
    let rows = lines.into_iter().enumerate().map(move |(i, l)| div().w_full().when(l.gap && i > 0, |d| d.pt(gap)).child(l.el));
    // The controls stand out of the column by the room around their text.
    if !scrolls {
        return v().w_full().children(rows).into_any_element();
    }
    let list = v().pl(gpui::px(8.)).pr(gpui::px(8. - rows::OUT)).pt(gap).children(rows);
    div().h_full().mx(gpui::px(-8.)).child(scroll_area("chosen").on(Theme::get(cx).stage).child(list)).into_any_element()
}

impl Render for Body {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *Theme::get(cx);
        let state = app(cx);
        let s = state.read(cx);
        let subject = Subject::of(s);
        self.frame = s.playhead();
        self.under = s.primary().is_some_and(|(_, c)| c.contains(self.frame));
        self.over = crate::arrange::pictures_at(&s.project, self.frame);
        self.moving = false;
        self.drawn = Instant::now();
        // Rows of different things must not share their fields.
        let about = {
            let mut all = std::hash::DefaultHasher::new();
            subject.hash(&mut all);
            all.finish()
        };
        if about != self.about {
            self.about = about;
            self.pad.leave();
            self.exprs.clear();
            (self.layer, self.held) = (None, None);
        }
        self.inputs.begin();
        self.thumbs.begin();
        let inside = match self.mode {
            // Nothing is known about the room before the first frame.
            Mode::Effect => {
                let lines = self.effect_rows(window, cx);
                stacked(lines, true, cx)
            }
            Mode::Rows(of) => {
                let mut lines = vec![];
                for (clip, path, name) in of(cx) {
                    let def = clip_of(&app(cx).read(cx).project, clip).and_then(|c| ops::param_def(c, &path).ok());
                    let Some(def) = def else { continue };
                    let spots = vec![Spot::clip(clip, path)];
                    lines.push(match name {
                        Some(name) => self.setting_as(name, def, spots, window, cx),
                        None => self.setting(def, spots, window, cx),
                    });
                }
                stacked(lines, false, cx)
            }
            _ if self.room.1 < 1. => div().into_any_element(),
            Mode::Side => self.side(subject, window, cx),
            Mode::Settings | Mode::Effects => self.settings(subject, window, cx),
        };
        self.inputs.end();
        self.thumbs.end(cx);
        div()
            .id(("about", about))
            .map(|d| if matches!(self.mode, Mode::Rows(_)) { d.w_full() } else { d.size_full() })
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::act))
            // A press on a number or a switch leaves a text field, which would take the next keys otherwise. A press on
            // the field itself gives it the keyboard back at once.
            .capture_any_mouse_down(cx.listener(|b, _, window, cx| {
                if window.context_stack().iter().any(|c| c.contains("TextInput")) {
                    window.focus(&b.focus, cx);
                }
            }))
            .text_color(t.text)
            .child(inside)
    }
}

/// Runs commands as one step, for the tests.
#[cfg(test)]
fn all_at_once(e: &mut vv_core::Editor, list: Vec<vv_core::Command>) {
    e.transact("Test", |t| list.into_iter().try_for_each(|c| t.apply(c).map(|_| ()))).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_kept_reads_back() {
        let k = Kept { linked: false, ripple: true };
        assert_eq!(serde_json::from_value::<Kept>(serde_json::to_value(k).unwrap()).unwrap(), k);
        let old: Kept = serde_json::from_str(r#"{"page":"speed","folds":{"a":true},"ripple":false}"#).unwrap();
        assert_eq!(old, Kept { linked: true, ripple: false }, "what 0.1.0 kept is read too");
    }

    #[test]
    fn switches_and_choices_tell_when_the_clips_differ() {
        use vv_core::edit::{ClipPatch, NewClip, Placement};
        use vv_core::{Command, Content, Editor};
        let mut e = Editor::new(Project::new("Test"));
        let track = e.project().active().tracks_of(TrackKind::Video).next().unwrap().id;
        let ids: Vec<Id> = [0, 100, 200]
            .map(|start| {
                let mut c = NewClip::new(Content::Generator { kind: "solid".into() }, start);
                c.duration = Some(50);
                e.apply(Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite }).unwrap().created[0]
            })
            .to_vec();
        let mixed = |e: &Editor, ids: &[Id]| differ(e.project(), ids, |c| c.enabled);
        assert!(!mixed(&e, &ids) && !mixed(&e, &[]));
        let off = Box::new(ClipPatch { enabled: Some(false), ..Default::default() });
        e.apply(Command::UpdateClips { ids: ids[1..2].to_vec(), patch: off }).unwrap();
        assert!(mixed(&e, &ids) && !mixed(&e, &ids[1..2]));
    }
}
