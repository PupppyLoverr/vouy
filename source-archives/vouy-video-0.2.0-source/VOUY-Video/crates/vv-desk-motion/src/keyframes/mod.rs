//! The tool Movement: the layers of what is selected with their settings, and the keyframes of those as rows of marks or as
//! curves.

mod curves;
mod draw;
pub mod ease;
pub mod fields;
pub mod follow;
pub mod keys;
mod list;
pub mod path;
pub mod side;
pub mod view;
pub mod work;

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, Bounds, Context, CursorStyle, DispatchPhase, Entity, FocusHandle, Focusable, Global, IntoElement, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, ScrollEvent, SharedString, WeakEntity, Window, canvas, deferred, div, fill, point, prelude::*, px,
};
use vv_core::model::Sequence;
use vv_core::{Command, Ease, Id, query};

use self::curves::Shape;
use self::draw::Hit;
use self::fields::At;
use self::keys::{Copied, KeyId, Line};
use self::view::{Axis, EDGE, LINE, SCALE, Span};
use self::work::{Work, work};
use crate::commands::{Do, command};
use crate::hand::{self, Hand, Take};
use crate::registry::Registry;
use crate::state::{AppEvent, Page, app, transport};
use crate::theme::{R_BTN, Sizes, Theme};
use crate::ui::{
    Choose, Item, Phase, Place, Tone, ToolHead, begin_drag, button, choice, command_item, drag_tip, end_drag, h, icon_button, item, key_cap, open_menu,
    open_picker, placeholder, segmented, splitter, submenu, toast, v,
};
use crate::prefs;

const REACH: f64 = 8.;
/// The list with the space after it, as wide as the left side.
const NAMES: f32 = 354.;

const A_KEYFRAME: &str = "Select a keyframe first";
const MOVES: &str = "Select a clip that moves first";
const A_CLIP: &str = "Select a clip first";

pub fn register(r: &mut Registry) {
    crate::asks::keyframes::answer(crate::asks::keyframes::Answers {
        path_overlay: path::overlay,
        toggle_here,
        key_times: |clip, path| keys::keys_of(clip, path).iter().map(|k| k.t).collect(),
        touched: fields::touched,
        reset: fields::reset,
        control: fields::control,
    });
    let g = "Keyframes";
    r.command(command("keys.toggle", "Add or remove a keyframe", g, "keyframe", |_, cx| toggle_here(None, cx)).needs(has_clips, A_CLIP));
    r.command(command("keys.previous", "Go to the previous keyframe", g, "chevron-left", |_, cx| go(false, cx)).needs(moves, MOVES));
    r.command(command("keys.next", "Go to the next keyframe", g, "chevron-right", |_, cx| go(true, cx)).needs(moves, MOVES));
    r.command(command("keys.animate", "Animate a setting", g, "circle-plus", |window, cx| add_menu(None, Place::Upper, window, cx)).needs(has_clips, A_CLIP));
    r.command(command("keys.eases", "Choose how a keyframe moves on", g, "ease-in-out", |window, cx| ease::open(Place::Upper, window, cx)).needs(has_keys, A_KEYFRAME));
    r.command(command("keys.linear", "Make keyframes linear", g, "chart-line", |_, cx| set_ease(Ease::Linear, Phase::Done, cx)).needs(has_keys, A_KEYFRAME));
    r.command(command("keys.ease", "Ease in and out of keyframes", g, "ease-in-out", |_, cx| set_ease(Ease::EaseInOut, Phase::Done, cx)).needs(has_keys, A_KEYFRAME));
    r.command(command("keys.hold", "Hold until the next keyframe", g, "square", |_, cx| set_ease(Ease::Hold, Phase::Done, cx)).needs(has_keys, A_KEYFRAME));
    r.command(command("keys.flat", "Flatten the curve at keyframes", g, "minus", |_, cx| reshape(Shape::Flat, "Flatten keyframes", cx)).needs(has_keys, A_KEYFRAME));
    r.command(command("keys.smooth", "Smooth the curve at keyframes", g, "vector-spline", |_, cx| reshape(Shape::Smooth, "Smooth keyframes", cx)).needs(has_keys, A_KEYFRAME));
    r.command(command("keys.join", "Join or break the handles of keyframes", g, "link", |_, cx| with(cx, |k, cx| k.join(cx))).needs(has_keys, A_KEYFRAME));
    r.command(command("keys.reverse", "Reverse keyframes in time", g, "switch-horizontal", |_, cx| reverse(cx)).needs(has_keys, A_KEYFRAME));
    r.command(command("keys.select_all", "Select all keyframes of the clips", g, "select-all", |_, cx| select_all(cx)).needs(moves, MOVES));
    r.command(command("keys.graph", "Show curves instead of rows", g, "vector-bezier", |_, cx| with(cx, |k, cx| k.set_graph(!k.graph, cx))).checked(|cx| is(cx, "keys.graph")));
    r.command(
        command("keys.speed", "Show the speed of the curves", g, "gauge", |_, cx| with(cx, |k, cx| k.set_speed(!k.speed, cx)))
            .checked(|cx| is(cx, "keys.graph") && is(cx, "keys.speed")),
    );
    r.command(command("keys.fit", "Fit all keyframes in the view", g, "arrow-autofit-width", |_, cx| with(cx, |k, cx| k.fit(cx))).needs(moves, MOVES));
}

/// What stands in the head of the tool: Rows or Curves, how a keyframe is added, and what has no place elsewhere.
pub fn head(head: ToolHead, _: &mut Window, cx: &mut App) -> ToolHead {
    let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
    let rows = segmented("rows-or-curves", vec![choice("Rows"), choice("Curves").command("keys.graph")], usize::from(is(cx, "keys.graph")), |i, _, cx| {
        with(cx, |k, cx| k.set_graph(i == 1, cx))
    });
    let ctrl = if cfg!(target_os = "macos") { "Cmd click" } else { "Ctrl click" };
    let hint = h().flex_none().gap(px(8.)).child(z.body.on(div()).text_color(t.dim).child("Add a keyframe")).child(key_cap(ctrl, cx));
    head.choices(rows).fact(hint).fact(icon_button("more-movement", "dots").tip("More for keyframes").on_open(|b, window, cx| {
        let items = more(cx);
        open_menu(Place::BelowEnd(b), items, window, cx);
    }))
}

/// What works on the whole tool.
fn more(cx: &App) -> Vec<Item> {
    let mut out: Vec<Item> = ["keys.animate", "keys.select_all", "keys.eases", "keys.reverse"].map(|c| command_item(c, cx)).into();
    out.push(Item::Line);
    out.extend(["keys.speed", "timeline.snap", "keys.fit"].map(|c| command_item(c, cx)));
    out.push(Item::Line);
    out.push(submenu("Add above everything", Some("plus"), crate::layers::adding(cx)));
    out
}

struct Current(WeakEntity<Keyframes>);

/// The look of the tool as it is remembered. Asked while the tool is drawn, so it does not look into the tool itself.
fn is(cx: &App, note: &str) -> bool {
    prefs::get(cx).note(note).unwrap_or(false)
}

impl Global for Current {}

/// Keyframes taken with Copy.
#[derive(Default)]
struct Clipboard(Copied);

impl Global for Clipboard {}

/// What was chosen in the tool. The picture shows the path of the layer, and the right side its settings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chosen {
    layer: Option<Id>,
    /// The settings drawn as curves. The last one leads.
    settings: Vec<(Id, String)>,
    /// The number of it that leads, such as the second one of a place.
    dim: Option<usize>,
}

impl Global for Chosen {}

fn chosen(cx: &App) -> Chosen {
    cx.try_global::<Chosen>().cloned().unwrap_or_default()
}

fn choose(c: Chosen, cx: &mut App) {
    if chosen(cx) != c {
        cx.set_global(c);
        cx.refresh_windows();
    }
}

/// The layer that is worked on: the one that was chosen, that of the selected keyframes, or the first that moves.
pub fn layer(cx: &App) -> Option<Id> {
    let w = work(cx);
    let first = || w.clips.iter().find(|id| w.find(**id).is_some_and(|c| !keys::animated(c).is_empty())).or(w.clips.first()).copied();
    chosen(cx).layer.filter(|id| w.clips.contains(id)).or_else(|| {
        let (first, sel) = (first(), &app(cx).read(cx).selection.keys);
        // Several keyframes do not lead away from where one is.
        if sel.iter().any(|k| Some(k.0) == first) { first } else { sel.last().map(|k| k.0).filter(|id| w.clips.contains(id)).or(first) }
    })
}

/// The setting that leads: the one chosen last, that of the selected keyframes, or the first of the layer that moves.
pub fn lead(cx: &App) -> Option<(Id, String)> {
    let (w, id) = (work(cx), layer(cx)?);
    let c = w.find(id)?;
    if let Some(s) = chosen(cx).settings.last().filter(|s| s.0 == id && keys::def_of(c, &s.1).is_some()) {
        return Some(s.clone());
    }
    let main = keys::main_settings(c, false);
    let mut all = keys::animated(c).into_iter().flat_map(|g| g.2).filter(|(_, d)| keys::dims(d) > 0).map(|(p, _)| p);
    let first = main.iter().find(|p| !keys::keys_of(c, p).is_empty()).map(|p| p.to_string()).or_else(|| all.next());
    let sel = &app(cx).read(cx).selection.keys;
    let here = |k: &&KeyId| k.0 == id && Some(&k.1) == first.as_ref();
    let key = sel.iter().find(here).or(sel.iter().rev().find(|k| k.0 == id)).map(|k| k.1.clone());
    key.or(first).map(|p| (id, p))
}

/// A click on a layer means all of it, until one of its settings is chosen.
fn whole(cx: &App) -> bool {
    let c = chosen(cx);
    c.settings.is_empty() && c.layer.is_some() && c.layer == layer(cx)
}

fn current(cx: &App) -> Option<Entity<Keyframes>> {
    cx.try_global::<Current>()?.0.upgrade()
}

fn with(cx: &mut App, f: impl FnOnce(&mut Keyframes, &mut Context<Keyframes>)) {
    if let Some(k) = current(cx) {
        k.update(cx, f);
    }
}

fn has_clips(cx: &App) -> bool {
    let s = app(cx).read(cx);
    s.page == Page::Editor && !s.selection.clips.is_empty()
}

fn has_keys(cx: &App) -> bool {
    app(cx).read(cx).page == Page::Editor && !app(cx).read(cx).selection.keys.is_empty()
}

fn moves(cx: &App) -> bool {
    let w = work(cx);
    app(cx).read(cx).page == Page::Editor && w.clips.iter().any(|id| w.find(*id).is_some_and(|c| !keys::animated(c).is_empty()))
}

fn select(keys: Vec<KeyId>, cx: &mut App) {
    app(cx).update(cx, |s, cx| {
        if s.selection.keys != keys {
            s.selection.keys = keys;
            cx.notify();
        }
    });
}

/// Adds or removes keyframes at the playhead: for one setting, in the tool for the one that is marked in the list, or for
/// all of the layer that move.
pub fn toggle_here(only: Option<(Id, String)>, cx: &mut App) {
    let here = app(cx).read(cx).frame.tool.as_deref() == Some("movement") && !whole(cx);
    let only = only.or_else(|| lead(cx).filter(|_| here));
    let clips = match &only {
        Some(o) => vec![o.0],
        None => layer(cx).into_iter().collect(),
    };
    let w = work(cx);
    let state = app(cx);
    let s = state.read(cx);
    // A clip that is not worked on is one that another panel asks for.
    let q = if clips.iter().all(|id| w.find(*id).is_some()) { &w.seq } else { s.sequence() };
    let (list, added) = keys::toggle(q, &clips, only.as_ref(), s.playhead(), q.settings.rate.fps());
    if list.is_empty() {
        return toast(Tone::Info, "Put the playhead on the clip to add a keyframe.", cx);
    }
    state.update(cx, |s, cx| _ = s.edit_all(if added { "Add keyframe" } else { "Remove keyframe" }, list, cx));
}

/// Goes to the keyframe before or after the playhead and selects it: of the setting that leads, or else of any that is
/// listed.
fn go(on: bool, cx: &mut App) {
    let w = work(cx);
    let at = app(cx).read(cx).playhead();
    let own: Vec<KeyId> = lead(cx).filter(|_| !whole(cx)).map(|(id, p)| keys::keys_in(&w.seq, id, Some(&p))).unwrap_or_default();
    let all = if own.is_empty() { keys::all_keys(&w.seq, &w.clips) } else { own };
    let place = |k: &KeyId| w.find(k.0).map_or(0, |c| c.start) + k.2;
    let Some(f) = keys::next_of(all.iter().map(place), at, on) else { return };
    let here: Vec<KeyId> = all.iter().filter(|k| place(k) == f).cloned().collect();
    transport(cx).update(cx, |t, cx| t.scrub(f, cx));
    select(here, cx);
}

/// Gives the selected keyframes an ease.
pub fn set_ease(ease: Ease, phase: Phase, cx: &mut App) {
    let state = app(cx);
    let list =
        state.read(cx).selection.keys.iter().map(|(clip, path, t)| Command::SetEase { clip: *clip, path: path.clone(), frame: Some(*t), ease }).collect();
    state.update(cx, |s, cx| _ = s.slide("Change ease", list, phase, cx));
}

fn dims_of(s: &Sequence, clip: Id, path: &str) -> usize {
    s.find_clip(clip).and_then(|(_, c)| keys::def_of(c, path)).map_or(1, keys::dims)
}

fn reshape(how: Shape, label: &'static str, cx: &mut App) {
    let w = work(cx);
    let state = app(cx);
    let list = curves::shape(&w.seq, &state.read(cx).selection.keys, how, |c, p| dims_of(&w.seq, c, p));
    state.update(cx, |s, cx| _ = s.edit_all(label, list, cx));
}

fn reverse(cx: &mut App) {
    let w = work(cx);
    let state = app(cx);
    let s = state.read(cx);
    let list = keys::reverse(&w.seq, &s.selection.keys);
    let mirrored = mirrored(&s.selection.keys);
    state.update(cx, |s, cx| _ = s.edit_all("Reverse keyframes", list, cx));
    select(mirrored, cx);
}

/// Where the selected keys are after they were reversed, each setting around its own middle.
fn mirrored(list: &[KeyId]) -> Vec<KeyId> {
    list.iter()
        .map(|(c, p, t)| {
            let own = || list.iter().filter(|k| k.0 == *c && k.1 == *p).map(|k| k.2);
            (*c, p.clone(), own().min().unwrap_or(*t) + own().max().unwrap_or(*t) - t)
        })
        .collect()
}

/// All keyframes of the setting that is marked in the list, then all there are.
fn select_all(cx: &mut App) {
    let w = work(cx);
    let all = keys::all_keys(&w.seq, &w.clips);
    let one = lead(cx).filter(|_| !whole(cx)).map(|(id, p)| keys::keys_in(&w.seq, id, Some(&p))).filter(|k| !k.is_empty());
    let had = app(cx).read(cx).selection.keys.clone();
    select(one.filter(|k| k.iter().any(|k| !had.contains(k))).unwrap_or(all), cx);
}

/// Lists every setting of a layer that can move. Picking one gives it its first keyframe.
pub fn add_menu(of: Option<Id>, place: Place, window: &mut Window, cx: &mut App) {
    let w = work(cx);
    let Some(c) = of.or_else(|| layer(cx)).and_then(|id| w.find(id)) else {
        return toast(Tone::Info, "Select a clip to animate one of its settings.", cx);
    };
    let (mut list, mut paths) = (vec![], vec![]);
    for g in keys::groups(c) {
        for p in g.def.params.iter().filter(|p| p.can_animate()) {
            let path = format!("{}.{}", g.prefix, p.key);
            let on = !keys::keys_of(c, &path).is_empty();
            let name = if g.prefix.contains('.') { p.name.to_string() } else { keys::called(&g.name, &g.prefix, p) };
            list.push(Choose { label: name.into(), group: Some(g.name.clone().into()), note: on.then(|| "Moves".into()), icon: None });
            paths.push(path);
        }
    }
    let clip = c.id;
    open_picker(
        place,
        Rc::new(list),
        None,
        px(260.),
        Rc::new(move |i, _, cx| {
            let path = paths[i].clone();
            let there = fields::find(clip, cx, |c, at, _| keys::keys_of(c, &path).iter().any(|k| k.t == at)).unwrap_or(true);
            choose(Chosen { layer: Some(clip), settings: vec![(clip, path.clone())], dim: None }, cx);
            with(cx, |k, cx| {
                k.open.insert(clip, true);
                cx.notify();
            });
            if !there {
                toggle_here(Some((clip, path)), cx);
            }
        }),
        window,
        cx,
    );
}

#[derive(Clone, Debug, PartialEq)]
enum Doing {
    Scrub,
    /// Moves keyframes in time, and in the graph also the value of one number.
    Move {
        held: KeyId,
        dim: Option<usize>,
    },
    Stretch {
        fixed: i64,
        held: i64,
    },
    Handle {
        clip: Id,
        path: String,
        at: i64,
        arrives: bool,
        dim: usize,
    },
    Box,
    Pan,
}

impl Doing {
    /// The sentence of the bottom line, and the keys that do something else.
    fn says(&self, keys: usize) -> Option<(SharedString, &'static [Take])> {
        const MOVE: &[Take] = &[hand::key("Shift", "one direction"), hand::key("Ctrl", "finer, without snapping")];
        const PLACE: &[Take] = &[hand::key("Ctrl", "without snapping")];
        const HANDLE: &[Take] = &[hand::key("Shift", "level"), hand::key("Alt", "this side only"), hand::key("Ctrl", "finer")];
        const SCRUB: &[Take] = &[hand::key("Shift", "stop at keyframes and cuts")];
        const NONE: &[Take] = &[];
        let many = if keys == 1 { "a keyframe".into() } else { format!("{keys} keyframes") };
        Some(match self {
            Doing::Move { dim, .. } => (format!("Moving {many}.").into(), if dim.is_some() { MOVE } else { PLACE }),
            Doing::Stretch { .. } => (format!("Stretching {many}.").into(), PLACE),
            Doing::Handle { .. } => ("Shaping the curve.".into(), HANDLE),
            Doing::Box => ("Selecting keyframes.".into(), NONE),
            Doing::Scrub => ("Moving the playhead.".into(), SCRUB),
            Doing::Pan => return None,
        })
    }
}

struct Drag {
    doing: Doing,
    base: Arc<Work>,
    keys: Vec<KeyId>,
    start: Point<Pixels>,
    at: Point<Pixels>,
    modifiers: Modifiers,
    moved: bool,
    /// Frames of the film that keyframes stop at.
    points: Vec<i64>,
    snap: Option<i64>,
    /// The keyframes that stay selected when the pointer never moves.
    on_click: Option<Vec<KeyId>>,
    view: (Span, Axis, f32),
}

pub struct Keyframes {
    focus: FocusHandle,
    graph: bool,
    speed: bool,
    span: Span,
    /// The heights that all curves share: each has its own range from 0 to 1.
    axis: Axis,
    /// The heights follow the curves until they are moved by hand.
    auto: bool,
    /// The range of every curve. It stands still while something is dragged.
    ranges: HashMap<(Id, String, usize), (f64, f64)>,
    y: f32,
    /// The layers that were opened or folded by hand.
    open: HashMap<Id, bool>,
    /// Keyframes whose two handles go their own ways.
    broken: HashSet<KeyId>,
    names: f32,
    names_from: Option<f32>,
    /// The height of the ruler.
    ruler: f32,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    over: Option<Hit>,
    drag: Option<Drag>,
    /// The clips that were shown last, to fit the view when others are picked.
    seen: Vec<Id>,
    /// The tool was opened and has not been drawn yet.
    opened: bool,
    back: bool,
    head: Entity<Head>,
    frame: i64,
}

impl Focusable for Keyframes {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Keyframes {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.set_global(Current(cx.weak_entity()));
        let mut there = true;
        cx.observe(&app(cx), move |k, a, cx| {
            let now = a.read(cx).frame.tool.as_deref() == Some("movement");
            k.opened |= now && !there;
            there = now;
            k.changed(cx)
        })
        .detach();
        cx.observe(&transport(cx), |k, t, cx| {
            let (frame, playing) = (t.read(cx).frame, t.read(cx).playing);
            // While it plays only the line moves. The numbers follow when it stops.
            if playing && prefs::get(cx).follow {
                let x = k.span.at(frame as f64);
                if x > k.span.width || x < 0. {
                    k.span.from = frame as f64 - (k.span.lead + 16.) as f64 / k.span.ppf;
                    cx.notify();
                }
            } else if !playing && frame != k.frame {
                k.frame = frame;
                cx.notify();
            }
        })
        .detach();
        cx.subscribe(&app(cx), |k: &mut Self, _, e: &AppEvent, cx| {
            if matches!(e, AppEvent::Opened) {
                k.open.clear();
                k.broken.clear();
                k.seen.clear();
                cx.defer(|cx| choose(Chosen::default(), cx));
            }
        })
        .detach();
        let me = cx.weak_entity();
        let more = prefs::get(cx);
        let graph = more.note("keys.graph").unwrap_or(false);
        Self {
            focus: cx.focus_handle(),
            graph,
            speed: more.note("keys.speed").unwrap_or(false),
            span: Span { lead: if graph { SCALE } else { EDGE }, ..Default::default() },
            axis: Axis::default(),
            auto: true,
            ranges: HashMap::new(),
            y: 0.,
            open: HashMap::new(),
            broken: HashSet::new(),
            names: more.note("keys.names").unwrap_or(NAMES),
            names_from: None,
            ruler: 26.,
            bounds: Rc::default(),
            over: None,
            drag: None,
            seen: vec![],
            opened: true,
            back: false,
            head: cx.new(|cx| Head::new(me, cx)),
            frame: 0,
        }
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        let w = work(cx);
        if w.clips != self.seen {
            // Keyframes were copied: another clip is chosen to take them, so the keyboard comes back.
            self.back = !self.seen.is_empty() && cx.try_global::<Clipboard>().is_some_and(|c| !c.0.items.is_empty());
            self.seen = w.clips.clone();
            self.y = 0.;
            self.fit(cx);
        }
        if self.drag.is_none() {
            let sel = &app(cx).read(cx).selection.keys;
            // Keyframes that are gone, or of clips that are not shown any more, are not selected any more.
            let there = keys::alive(&w.seq, sel);
            if there.len() != sel.len() {
                cx.defer(move |cx| select(there, cx));
            }
        }
        cx.notify();
    }

    /// Whether a layer shows its settings. Until somebody says, only the one that is worked on does.
    fn is_open(&self, id: Id, first: Option<Id>) -> bool {
        self.open.get(&id).copied().unwrap_or(Some(id) == first)
    }

    fn lines(&self, cx: &App) -> Vec<Line> {
        let w = work(cx);
        let first = w.clips.iter().find(|id| w.find(**id).is_some_and(|c| !keys::animated(c).is_empty())).or(w.clips.first()).copied();
        let titled: HashSet<Id> = if w.layers.is_empty() {
            HashSet::new()
        } else {
            let p = &app(cx).read(cx).project;
            w.clips.iter().copied().filter(|id| !w.layers.contains(id) && w.find(*id).is_some_and(|c| p.title_of(c).is_some())).collect()
        };
        keys::lines(&w.seq, &w.clips, |id| self.is_open(id, first), |t, c| work::kind(t.kind, c, titled.contains(&c.id)))
    }

    fn set_graph(&mut self, on: bool, cx: &mut Context<Self>) {
        self.graph = on;
        self.span.lead = if on { SCALE } else { EDGE };
        prefs::set(cx, |p| p.remember("keys.graph", on));
        self.fit(cx);
        cx.refresh_windows();
    }

    fn set_speed(&mut self, on: bool, cx: &mut Context<Self>) {
        self.speed = on;
        prefs::set(cx, |p| p.remember("keys.speed", on));
        self.set_graph(true, cx);
    }

    /// Shows all of the clips in time, and all values. Curves are those of one layer, so its clip fills the view.
    fn fit(&mut self, cx: &mut Context<Self>) {
        let w = work(cx);
        let one = layer(cx).filter(|_| self.graph);
        let own: Vec<_> = match one.and_then(|id| w.outer(id)) {
            Some(c) => vec![(c.start, c.end())],
            None => w.clips.iter().filter_map(|id| w.outer(*id)).map(|c| (c.start, c.end())).collect(),
        };
        if let (Some(a), Some(b)) = (own.iter().map(|c| c.0).min(), own.iter().map(|c| c.1).max()) {
            self.span.show(a as f64, b as f64);
        }
        self.auto = true;
        cx.notify();
    }

    /// Brings the layer whose curves are shown into view when hardly anything of it can be seen.
    fn find_layer(&mut self, cx: &mut Context<Self>) {
        let w = work(cx);
        let Some(c) = layer(cx).filter(|_| self.graph && self.drag.is_none() && self.span.width > 1.).and_then(|id| w.outer(id).cloned()) else { return };
        let (a, b) = (self.span.at(c.start as f64).max(self.span.lead), self.span.at(c.end() as f64).min(self.span.width));
        if b - a < 60. {
            self.span.show(c.start as f64, c.end() as f64);
        }
    }

    /// Pixels from the left of the lanes and from their top, below the ruler.
    fn local(&self, p: Point<Pixels>) -> (f32, f32) {
        let b = self.bounds.get();
        ((p.x - b.left()).into(), f32::from(p.y - b.top()) - self.ruler)
    }

    /// The height for rows. Rows that do not fit leave the last one to the words that say how many follow.
    fn room(&self, rows: usize) -> f32 {
        let room = (f32::from(self.bounds.get().size.height) - self.ruler).max(0.);
        // Whole rows, so that none is cut in half above those words.
        if rows as f32 * LINE > room { ((room / LINE).floor() - 1.).max(1.) * LINE } else { room }
    }

    fn keep_scroll(&mut self, rows: usize) {
        let room = self.room(rows);
        self.y = self.y.clamp(0., (rows as f32 * LINE - room).max(0.));
    }

    // The pointer

    fn press(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.prevent_default();
        window.focus(&self.focus, cx);
        let state = app(cx);
        state.update(cx, |s, cx| s.set_area("keyframes", cx));
        if e.button == MouseButton::Middle {
            return self.begin(Doing::Pan, vec![], None, e, cx);
        }
        let (x, y) = self.local(e.position);
        let hit = self.hit(x, y, cx);
        if let Some(Hit::End { first }) = hit {
            let sel = state.read(cx).selection.keys.clone();
            let Some((a, b)) = keys::reach(&work(cx).seq, &sel) else { return };
            self.over = hit;
            return self.begin(if first { Doing::Stretch { fixed: b, held: a } } else { Doing::Stretch { fixed: a, held: b } }, sel, None, e, cx);
        }
        if y < 0. {
            self.begin(Doing::Scrub, vec![], None, e, cx);
            return self.drag_to(cx);
        }
        self.over = hit.clone();
        let plus = e.modifiers.secondary(cx);
        let w = work(cx);
        let mut sel = state.read(cx).selection.keys.clone();
        let place = |k: &KeyId| w.find(k.0).map_or(0, |c| c.start) + k.2;
        match hit {
            Some(Hit::Handle { clip, path, at, arrives, dim }) => self.begin(Doing::Handle { clip, path, at, arrives, dim }, vec![], None, e, cx),
            Some(Hit::Keys { keys, dim }) if !plus => {
                let held = keys[0].clone();
                if e.click_count == 2 {
                    let f = place(&held);
                    return transport(cx).update(cx, |t, cx| t.scrub(f, cx));
                }
                let was = keys.iter().all(|k| sel.contains(k));
                let mut on_click = None;
                if e.modifiers.shift {
                    if was {
                        sel.retain(|k| !keys.contains(k));
                    } else {
                        sel.extend(keys.iter().filter(|k| !sel.contains(k)).cloned().collect::<Vec<_>>());
                    }
                } else if !was {
                    sel = keys.clone();
                } else {
                    on_click = Some(keys.clone());
                }
                if let Some(first) = keys.first().filter(|f| keys.iter().all(|k| k.1 == f.1)) {
                    self.lead_with(first.0, &first.1, dim, cx);
                }
                select(sel.clone(), cx);
                if sel.is_empty() || !sel.contains(&held) {
                    return;
                }
                // Alt takes the selection by one end and stretches it from the other.
                let (lo, hi) = (sel.iter().map(place).min().unwrap_or(0), sel.iter().map(place).max().unwrap_or(0));
                let at = place(&held);
                let doing = if e.modifiers.alt && hi > lo {
                    Doing::Stretch { fixed: if at * 2 > lo + hi { lo } else { hi }, held: at }
                } else {
                    Doing::Move { held, dim }
                };
                self.begin(doing, sel, on_click, e, cx);
            }
            hit => {
                let (at, dim) = self.setting_at(&hit, plus, cx);
                if let Some((clip, path)) = at.clone()
                    && (plus || e.click_count == 2)
                {
                    self.lead_with(clip, &path, dim, cx);
                    let Some(k) = self.add_at(clip, &path, x, cx) else { return };
                    // It stays in the hand, so that one press puts it where it should be.
                    return self.begin(Doing::Move { held: k.clone(), dim: dim.filter(|_| self.graph) }, vec![k], None, e, cx);
                }
                if let (Some((clip, path)), Some(Hit::Curve { .. })) = (at, &hit) {
                    self.lead_with(clip, &path, dim, cx);
                }
                if !e.modifiers.shift {
                    select(vec![], cx);
                    sel.clear();
                }
                self.begin(Doing::Box, sel, None, e, cx);
            }
        }
    }

    /// The setting that a press on something means. In empty lanes a new keyframe goes to the curve that leads.
    fn setting_at(&self, hit: &Option<Hit>, plus: bool, cx: &App) -> (Option<(Id, String)>, Option<usize>) {
        match hit {
            Some(Hit::Curve { clip, path, dim }) => (Some((*clip, path.clone())), Some(*dim)),
            Some(Hit::Row(i)) => match self.lines(cx).get(*i) {
                Some(Line::Setting { clip, path, .. }) => (Some((*clip, path.clone())), None),
                _ => (None, None),
            },
            Some(Hit::Keys { keys, dim }) => (keys.first().map(|k| (k.0, k.1.clone())), *dim),
            _ if self.graph && plus => (lead(cx), self.lead_dim(cx)),
            _ => (None, None),
        }
    }

    /// Makes a setting the one that leads. Others that were picked beside it stay when it is one of them.
    fn lead_with(&mut self, clip: Id, path: &str, dim: Option<usize>, cx: &mut Context<Self>) {
        let mut c = chosen(cx);
        let one = (clip, path.to_string());
        if c.settings.contains(&one) {
            c.settings.retain(|s| *s != one);
        } else {
            c.settings.clear();
        }
        c.dim = dim.or(c.dim.filter(|_| c.settings.last() == Some(&one)));
        c.settings.push(one);
        c.layer = Some(clip);
        cx.defer(move |cx| choose(c, cx));
    }

    /// A keyframe where the pointer is, with the value the setting has there.
    fn add_at(&mut self, clip: Id, path: &str, x: f32, cx: &mut Context<Self>) -> Option<KeyId> {
        let w = work(cx);
        let c = w.find(clip)?;
        let frame = (self.span.frame(x).round() as i64 - c.start).clamp(0, c.duration);
        let k: KeyId = (clip, path.into(), frame);
        if !keys::keys_of(c, path).iter().any(|k| k.t == frame) {
            let list = keys::insert(c, path, frame, w.seq.settings.rate.fps());
            app(cx).update(cx, |s, cx| s.edit_all("Add keyframe", list, cx))?;
        }
        select(vec![k.clone()], cx);
        Some(k)
    }

    fn begin(&mut self, doing: Doing, keys: Vec<KeyId>, on_click: Option<Vec<KeyId>>, e: &MouseDownEvent, cx: &mut Context<Self>) {
        let state = app(cx);
        let s = state.read(cx);
        let base = work(cx);
        let mut points = vec![];
        if !matches!(doing, Doing::Pan | Doing::Box | Doing::Handle { .. }) {
            let head = (!matches!(doing, Doing::Scrub)).then(|| s.playhead());
            points.extend(query::snap_points(s.sequence(), head, &[]).iter().map(|p| p.0));
            points.extend(keys::beats(&s.project, s.sequence()));
            let own: HashSet<&KeyId> = keys.iter().collect();
            points.extend(keys::all_keys(&base.seq, &base.clips).iter().filter(|k| !own.contains(k)).filter_map(|k| Some(base.find(k.0)?.start + k.2)));
            points.sort_unstable();
            points.dedup();
        }
        self.drag = Some(Drag {
            doing,
            base,
            keys,
            start: e.position,
            at: e.position,
            modifiers: e.modifiers,
            moved: false,
            points,
            snap: None,
            on_click,
            view: (self.span, self.axis, self.y),
        });
        let me = cx.weak_entity();
        begin_drag(move |_, cx| _ = me.update(cx, |k, cx| k.give_up(cx)), cx);
        cx.notify();
    }

    fn follow(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(d) = &mut self.drag else { return };
        (d.at, d.modifiers) = (e.position, e.modifiers);
        d.moved |= (d.at - d.start).magnitude() > 3.;
        if d.moved || d.doing == Doing::Scrub {
            if let Some((says, takes)) = d.doing.says(d.keys.len()) {
                hand::set(Some(Hand::Other(says)), takes, cx);
            }
            self.drag_to(cx);
        }
    }

    fn release(&mut self, e: &MouseUpEvent, cx: &mut Context<Self>) {
        let Some(mut d) = self.drag.take() else { return };
        end_drag(cx);
        hand::set(None, &[], cx);
        d.at = e.position;
        if d.moved {
            self.step(&mut d, Phase::Done, cx);
            app(cx).update(cx, |s, cx| s.end_slide(cx));
        } else if let Some(k) = d.on_click {
            select(k, cx);
        }
        self.changed(cx);
    }

    fn give_up(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.drag.take() else { return };
        hand::set(None, &[], cx);
        match d.doing {
            Doing::Move { .. } | Doing::Stretch { .. } | Doing::Handle { .. } if d.moved => {
                app(cx).update(cx, |s, cx| _ = s.slide("", vec![], Phase::Cancel, cx));
                select(d.keys, cx);
            }
            Doing::Pan => (self.span, self.axis, self.y) = d.view,
            _ => {}
        }
        cx.notify();
    }

    fn drag_to(&mut self, cx: &mut Context<Self>) {
        if let Some(mut d) = self.drag.take() {
            self.step(&mut d, Phase::Live, cx);
            self.drag = Some(d);
        }
        cx.notify();
    }

    fn step(&mut self, d: &mut Drag, phase: Phase, cx: &mut Context<Self>) {
        let (dx, dy): (f32, f32) = ((d.at.x - d.start.x).into(), (d.at.y - d.start.y).into());
        let fine = d.modifiers.secondary(cx);
        let snapping = prefs::get(cx).snapping && !fine;
        let reach = if snapping { (REACH / self.span.ppf).ceil() as i64 } else { -1 };
        let base = d.base.clone();
        let place = |k: &KeyId| base.find(k.0).map_or(0, |c| c.start) + k.2;
        match d.doing.clone() {
            Doing::Scrub => {
                // Shift makes the playhead stop at keyframes, cuts, markers and beats.
                let to = (self.span.frame(self.local(d.at).0).round() as i64).max(0);
                let (by, snap) = if d.modifiers.shift { keys::snap(&[to], &d.points, 0, ((REACH / self.span.ppf).ceil() as i64).max(1)) } else { (0, None) };
                d.snap = snap;
                transport(cx).update(cx, |t, cx| t.scrub(to + by, cx));
            }
            Doing::Pan => {
                (self.span, self.axis, self.y) = d.view;
                self.span.from -= dx as f64 / self.span.ppf;
                self.span.keep();
                if self.graph {
                    self.auto = false;
                    self.axis.mid += dy as f64 / self.axis.ppu;
                } else {
                    self.y -= dy;
                    self.keep_scroll(self.lines(cx).len());
                }
            }
            Doing::Box => {
                let hits = self.in_box(d.start, d.at, cx);
                let mut sel = d.keys.clone();
                sel.extend(hits.into_iter().filter(|k| !d.keys.contains(k)));
                select(sel, cx);
            }
            Doing::Move { held, dim } => {
                // Shift keeps to one direction once it is clear which one is meant.
                let (mut dx, mut dy) = (dx, dy);
                if d.modifiers.shift && dim.is_some() {
                    if dx.abs() >= dy.abs() { dy = 0. } else { dx = 0. }
                }
                if fine {
                    dy /= 10.;
                }
                let want = (dx as f64 / self.span.ppf).round() as i64;
                let frames: Vec<i64> = d.keys.iter().map(place).collect();
                let (want, snap) = if want == 0 { (0, None) } else { keys::snap(&frames, &d.points, want, reach) };
                let by = keys::allowed(&base.seq, &d.keys, want);
                let end = (by != want).then(|| SharedString::from(if want < 0 { "The clip begins here." } else { "The clip ends here." }));
                hand::stop(end, cx);
                d.snap = snap.filter(|p| frames.iter().any(|f| f + by == *p));
                let (mut list, now) = keys::retime(&base.seq, &d.keys, |_, t| t + by);
                if let Some(dim) = dim.filter(|_| !self.speed && dy != 0.) {
                    list.extend(self.lift(&base, &d.keys, &held, dim, by, dy, crate::asks::inspector::keeps_shape(cx)));
                }
                self.slide("Move keyframes", list, phase, cx);
                select(now, cx);
            }
            Doing::Stretch { fixed, held } => {
                let by = (dx as f64 / self.span.ppf).round() as i64;
                let (by, snap) = keys::snap(&[held], &d.points, by, reach);
                d.snap = snap;
                // The far end never passes the fixed one.
                let to = if held > fixed { (held + by).max(fixed + 1) } else { (held + by).min(fixed - 1) };
                let (list, now) = keys::stretched(&base.seq, &d.keys, fixed, held, to);
                self.slide("Stretch keyframes", list, phase, cx);
                select(now, cx);
            }
            Doing::Handle { clip, path, at, arrives, dim } => {
                let by = if fine { 0.1 } else { 1. };
                let list = self.pull(d, clip, &path, at, arrives, dim, (dx * by, dy * by));
                self.slide("Shape curve", list, phase, cx);
            }
        }
    }

    fn slide(&self, label: &str, list: Vec<Command>, phase: Phase, cx: &mut Context<Self>) {
        app(cx).update(cx, |s, cx| _ = s.slide(label, list, phase, cx));
    }

    // Keys

    fn act(&mut self, a: &Do, cx: &mut Context<Self>) {
        let state = app(cx);
        let sel = state.read(cx).selection.keys.clone();
        match a.0 {
            "edit.copy" | "edit.cut" if !sel.is_empty() => {
                cx.set_global(Clipboard(keys::copy(&work(cx).seq, &sel)));
                if a.0 == "edit.cut" {
                    state.update(cx, |s, cx| s.delete(false, cx));
                }
            }
            "edit.paste" if cx.try_global::<Clipboard>().is_some_and(|c| !c.0.items.is_empty()) => self.paste(cx),
            "edit.duplicate" if !sel.is_empty() => {
                cx.set_global(Clipboard(keys::copy(&work(cx).seq, &sel)));
                self.paste(cx);
            }
            "edit.select_all" => select_all(cx),
            "edit.select_none" if !sel.is_empty() => select(vec![], cx),
            "clip.nudge_left" if !sel.is_empty() => self.nudge(-1, cx),
            "clip.nudge_right" if !sel.is_empty() => self.nudge(1, cx),
            "clip.nudge_left_more" if !sel.is_empty() => self.nudge(-prefs::get(cx).nudge_frames.max(1), cx),
            "clip.nudge_right_more" if !sel.is_empty() => self.nudge(prefs::get(cx).nudge_frames.max(1), cx),
            "clip.track_up" if !sel.is_empty() => self.raise(1., cx),
            "clip.track_down" if !sel.is_empty() => self.raise(-1., cx),
            "timeline.zoom_in" => self.zoom_middle(1.5, cx),
            "timeline.zoom_out" => self.zoom_middle(1. / 1.5, cx),
            "timeline.fit" => self.fit(cx),
            "keys.previous" => go(false, cx),
            "keys.next" => go(true, cx),
            "play.prev_edit" => self.walk(false, cx),
            "play.next_edit" => self.walk(true, cx),
            "group.open" | "group.fold" => {
                if let Some(id) = layer(cx) {
                    self.open.insert(id, a.0 == "group.open");
                    cx.notify();
                }
            }
            _ => cx.propagate(),
        }
    }

    /// Goes to the next row of the list, or to the one before.
    fn walk(&mut self, down: bool, cx: &mut Context<Self>) {
        let lines = self.lines(cx);
        let (id, setting) = (layer(cx), if whole(cx) { None } else { lead(cx) });
        let at = lines.iter().position(|l| match (l, &setting) {
            (Line::Setting { clip, path, .. }, Some(s)) => *clip == s.0 && *path == s.1,
            (Line::Layer { clip, .. }, None) => Some(*clip) == id,
            _ => false,
        });
        let to = match at {
            None => 0,
            Some(i) if down => (i + 1).min(lines.len().saturating_sub(1)),
            Some(i) => i.saturating_sub(1),
        };
        let Some(l) = lines.get(to) else { return };
        let next = match l {
            Line::Layer { clip, .. } => Chosen { layer: Some(*clip), ..Default::default() },
            Line::Setting { clip, path, .. } => Chosen { layer: Some(*clip), settings: vec![(*clip, path.clone())], dim: None },
        };
        // The row is brought into view.
        let (top, room) = (to as f32 * LINE, self.room(lines.len()));
        self.y = self.y.min(top).max(top + LINE - room);
        self.keep_scroll(lines.len());
        cx.defer(move |cx| choose(next, cx));
        cx.notify();
    }

    fn zoom_middle(&mut self, by: f64, cx: &mut Context<Self>) {
        let head = self.span.at(transport(cx).read(cx).frame as f64);
        let x = if (0. ..=self.span.width).contains(&head) { head } else { self.span.width / 2. };
        self.span.zoom(by, x);
        cx.notify();
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        let from = cx.global::<Clipboard>().0.clone();
        let state = app(cx);
        let s = state.read(cx);
        // A layer of a title takes them itself. Otherwise they go to every selected clip.
        let to = match layer(cx).filter(|id| !s.selection.clips.contains(id)) {
            Some(id) => vec![id],
            None => s.selection.clips.clone(),
        };
        let own = work(cx);
        let all = if to.iter().all(|id| own.find(*id).is_some()) { own } else { Arc::new(work::gather(&s.project, &to)) };
        let (list, now) = keys::paste(&all.seq, &from, &to, s.playhead());
        if list.is_empty() {
            return toast(Tone::Info, "The selected clip has no setting like the copied ones.", cx);
        }
        state.update(cx, |s, cx| _ = s.edit_all("Paste keyframes", list, cx));
        select(now, cx);
    }

    fn nudge(&mut self, by: i64, cx: &mut Context<Self>) {
        let w = work(cx);
        let state = app(cx);
        let s = state.read(cx);
        let by = keys::allowed(&w.seq, &s.selection.keys, by);
        let (list, now) = keys::retime(&w.seq, &s.selection.keys, |_, t| t + by);
        if !list.is_empty() {
            state.update(cx, |s, cx| _ = s.edit_all("Move keyframes", list, cx));
            select(now, cx);
        }
    }

    /// Changes the leading number of the selected keyframes by a step.
    fn raise(&mut self, steps: f64, cx: &mut Context<Self>) {
        let w = work(cx);
        let state = app(cx);
        let sel = state.read(cx).selection.keys.clone();
        let Some((id, path)) = lead(cx).filter(|l| sel.iter().any(|k| k.0 == l.0 && k.1 == l.1)) else {
            return toast(Tone::Info, "Select a keyframe of the marked setting first.", cx);
        };
        let (Some(c), shape) = (w.find(id), crate::asks::inspector::keeps_shape(cx)) else { return };
        let Some(def) = keys::def_of(c, &path).filter(|d| keys::dims(d) > 0) else { return };
        let m = fields::measure(def, w.seq.settings.rate.fps());
        let (by, dim) = (steps * m.step.max(1.) / m.factor, self.lead_dim(cx).unwrap_or(0).min(keys::dims(def) - 1));
        let list = sel
            .iter()
            .filter(|k| k.0 == id && k.1 == path)
            .filter_map(|k| {
                let old = keys::keys_of(c, &path).iter().find(|q| q.t == k.2)?;
                let to = (curves::part(&old.v, dim) + by).clamp(m.min / m.factor, m.max / m.factor);
                Some(Command::SetKey { clip: id, path: path.clone(), frame: k.2, value: draw::placed(def, &old.v, dim, to, shape), ease: Some(old.ease) })
            })
            .collect();
        state.update(cx, |s, cx| _ = s.edit_all("Change keyframes", list, cx));
    }

    fn wheel(&mut self, e: &ScrollEvent, list: bool, cx: &mut Context<Self>) {
        let d = e.delta.pixel_delta(px(48.));
        let (dx, dy): (f32, f32) = (d.x.into(), d.y.into());
        let (x, y) = self.local(e.position);
        let factor = 1.0035_f64.powf((dx + dy) as f64);
        let graph = self.graph && !list;
        if e.modifiers.alt && graph {
            self.auto = false;
            self.axis.zoom(factor, y - LINE);
        } else if (e.modifiers.secondary(cx) || e.modifiers.alt) && !list {
            self.span.zoom(factor, x);
        } else {
            let rows = self.lines(cx).len();
            let fits = rows as f32 * LINE <= self.room(rows);
            // Without anything above or below, the wheel goes through time.
            let across = !list && (e.modifiers.shift || (dx == 0. && if graph { self.auto } else { fits }));
            let (dx, dy) = if across { (dx + dy, 0.) } else { (dx, dy) };
            if !list {
                self.span.from -= dx as f64 / self.span.ppf;
                self.span.keep();
            }
            if graph {
                self.axis.mid += dy as f64 / self.axis.ppu;
            } else {
                self.y -= dy;
                self.keep_scroll(rows);
            }
        }
        cx.notify();
    }

    fn menu(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        window.prevent_default();
        let (x, y) = self.local(e.position);
        let hit = self.hit(x, y, cx);
        if let Some(Hit::Keys { keys, .. }) = &hit
            && !keys.iter().any(|k| app(cx).read(cx).selection.keys.contains(k))
        {
            select(keys.clone(), cx);
        }
        let mut items: Vec<Item> = vec![];
        let me = cx.weak_entity();
        if matches!(hit, Some(Hit::Keys { .. } | Hit::Handle { .. })) {
            let ease = |(name, e): &(&'static str, Ease)| {
                let e = *e;
                item(*name, move |_, cx| set_ease(e, Phase::Done, cx)).into()
            };
            let mut eases: Vec<Item> = Ease::PRESETS.iter().map(ease).collect();
            eases.extend([Item::Line, command_item("keys.eases", cx)]);
            items.push(submenu("Moves on", Some("ease-in-out"), eases));
            items.extend(["keys.linear", "keys.hold", "keys.flat", "keys.smooth", "keys.join"].map(|c| command_item(c, cx)));
            items.push(Item::Line);
            let run = move |id: &'static str| {
                let me = me.clone();
                move |_: &mut Window, cx: &mut App| _ = me.update(cx, |k, cx| k.act(&Do(id), cx))
            };
            items.push(item("Copy", run("edit.copy")).icon("copy").into());
            items.push(item("Duplicate at the playhead", run("edit.duplicate")).icon("copy-plus").into());
            items.push(command_item("keys.reverse", cx));
            items.push(Item::Line);
            items.push(item("Delete", |_, cx| app(cx).update(cx, |s, cx| s.delete(false, cx))).icon("trash").danger().into());
        } else {
            if let (Some((clip, path)), _) = self.setting_at(&hit, false, cx) {
                let (me, p) = (me.clone(), path.clone());
                items.push(item("Add a keyframe here", move |_, cx| _ = me.update(cx, |k, cx| _ = k.add_at(clip, &p, x, cx))).icon("keyframe").into());
                items.push(item("Remove its keyframes", move |_, cx| clear(clip, &path, cx)).icon("eraser").into());
                items.push(Item::Line);
            }
            let some = cx.try_global::<Clipboard>().is_some_and(|c| !c.0.items.is_empty());
            let paste = item("Paste at the playhead", move |_, cx| _ = me.update(cx, |k, cx| k.paste(cx))).icon("clipboard");
            items.push(paste.off((!some).then(|| "Copy a keyframe first".into())).into());
            items.extend(more(cx));
        }
        open_menu(Place::At(e.position), items, window, cx);
    }

    /// Whether the two handles of a keyframe move together.
    fn joined(&self, s: &Sequence, k: &KeyId) -> bool {
        let Some((_, c)) = s.find_clip(k.0) else { return false };
        let list = keys::keys_of(c, &k.1);
        !self.broken.contains(k) && list.iter().position(|q| q.t == k.2).is_some_and(|i| curves::is_joined(list, i, dims_of(s, k.0, &k.1)))
    }

    fn join(&mut self, cx: &mut Context<Self>) {
        let w = work(cx);
        let sel = app(cx).read(cx).selection.keys.clone();
        if sel.iter().any(|k| self.joined(&w.seq, k)) {
            self.broken.extend(sel);
        } else {
            sel.iter().for_each(|k| _ = self.broken.remove(k));
            reshape(Shape::Unify, "Join handles", cx);
        }
        cx.notify();
    }

    fn cursor(&self) -> CursorStyle {
        match (self.drag.as_ref().map(|d| &d.doing), &self.over) {
            (Some(Doing::Pan), _) => CursorStyle::ClosedHand,
            (Some(Doing::Stretch { .. }), _) => CursorStyle::ResizeLeftRight,
            (Some(Doing::Move { dim: Some(_), .. } | Doing::Handle { .. }), _) => CursorStyle::PointingHand,
            (Some(Doing::Move { .. }), _) | (None, Some(Hit::End { .. })) => CursorStyle::ResizeLeftRight,
            (None, Some(Hit::Keys { .. } | Hit::Handle { .. } | Hit::Curve { .. })) => CursorStyle::PointingHand,
            _ => CursorStyle::Arrow,
        }
    }
}

/// Takes all keyframes of a setting away. It keeps the value it has at the playhead.
fn clear(clip: Id, path: &str, cx: &mut App) {
    let value = fields::now(clip, path, cx);
    let list = vec![Command::SetParam { clip, path: path.into(), value }];
    app(cx).update(cx, |s, cx| _ = s.edit_all("Remove keyframes", list, cx));
}

impl Render for Keyframes {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        self.ruler = z.h_ruler.into();
        // Opened with its key, the tool has the keyboard, unless somebody is writing.
        let (opened, back) = (std::mem::take(&mut self.opened), std::mem::take(&mut self.back));
        if (opened || back) && !window.context_stack().iter().any(|c| c.contains("TextInput")) {
            let focus = self.focus.clone();
            window.on_next_frame(move |window, cx| {
                window.focus(&focus, cx);
                // The list at the left stands at its moves.
                if opened && app(cx).read(cx).frame.list.as_ref() == "effects" {
                    crate::commands::run("effects.show_motion", window, cx);
                }
            });
        }
        if self.seen != work(cx).clips {
            self.changed(cx);
        }
        self.find_layer(cx);
        let lines = self.lines(cx);
        self.keep_scroll(lines.len());
        let frame = v()
            .track_focus(&self.focus)
            .key_context("Keyframes")
            .capture_any_mouse_down(cx.listener(|p, _, window, cx| {
                if !p.focus.contains_focused(window, cx) {
                    window.focus(&p.focus, cx);
                }
            }))
            .on_action(cx.listener(|k, a: &Do, _, cx| k.act(a, cx)))
            .size_full()
            .bg(t.bg)
            .overflow_hidden();
        if lines.is_empty() {
            return frame.child(placeholder("Select a clip or a title to see how it moves.", None, cx));
        }
        let still = !moves(cx);
        let me = cx.entity();
        let grip = splitter("names", true, px(8.), {
            let me = me.clone();
            move |by, phase, _, cx| {
                me.update(cx, |k, cx| {
                    let from = *k.names_from.get_or_insert(k.names);
                    k.names = (from + by).clamp(240., 560.);
                    if phase != Phase::Live {
                        k.names_from = None;
                        let w = k.names;
                        prefs::set(cx, |p| p.remember("keys.names", w));
                    }
                    cx.notify();
                })
            }
        })
        .on_reset({
            let me = me.clone();
            move |_, cx| {
                me.update(cx, |k, cx| {
                    k.names = NAMES;
                    prefs::set(cx, |p| p.remember("keys.names", NAMES));
                    cx.notify();
                })
            }
        });
        let tip = self.drag.as_ref().filter(|d| d.moved).and_then(|d| Some((self.says(d, cx)?, d.at)));
        let lanes = {
            let measured = self.bounds.clone();
            let (sized, painted) = (me.clone(), me.clone());
            div()
                .id("lanes")
                .relative()
                .flex_1()
                .min_w_0()
                .h_full()
                .cursor(self.cursor())
                .on_mouse_down(MouseButton::Left, cx.listener(|k, e, window, cx| k.press(e, window, cx)))
                .on_mouse_down(MouseButton::Middle, cx.listener(|k, e, window, cx| k.press(e, window, cx)))
                .on_mouse_down(MouseButton::Right, cx.listener(|k, e, window, cx| k.menu(e, window, cx)))
                .on_mouse_move(cx.listener(|k, e: &MouseMoveEvent, _, cx| {
                    if k.drag.is_none() {
                        let (x, y) = k.local(e.position);
                        let hit = k.hit(x, y, cx);
                        if hit != k.over {
                            k.over = hit;
                            cx.notify();
                        }
                    }
                }))
                .on_hover(cx.listener(|k, on: &bool, _, cx| {
                    if !*on && k.over.take().is_some() {
                        cx.notify();
                    }
                }))
                .on_scroll(cx.listener(|k, e, _, cx| k.wheel(e, false, cx)))
                .child(
                    canvas(
                        move |b, _, cx| {
                            measured.set(b);
                            sized.update(cx, |k, cx| k.resize(b, cx));
                        },
                        move |b, _, window, cx| {
                            painted.update(cx, |k, cx| k.paint(b, window, cx));
                            let on = painted.clone();
                            window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                                if phase == DispatchPhase::Capture && on.read(cx).drag.is_some() {
                                    on.update(cx, |k, cx| k.follow(e, cx));
                                }
                            });
                            window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                                if phase == DispatchPhase::Capture && painted.read(cx).drag.is_some() {
                                    painted.update(cx, |k, cx| k.release(e, cx));
                                }
                            });
                        },
                    )
                    .size_full(),
                )
                .child(div().absolute().inset_0().child(self.head.clone()))
                .when(still, |d| {
                    let act = button("first", "Animate a setting").icon("plus").on_open(|b, window, cx| add_menu(None, Place::Below(b), window, cx));
                    // Its ground hides the line of the playhead behind the words.
                    let words = placeholder("Nothing moves yet. A setting gets its first keyframe at the playhead.", Some(act.into_any_element()), cx);
                    d.child(div().absolute().top(px(self.ruler + LINE)).left(px(self.span.lead)).right(px(EDGE)).bottom(px(if self.graph { 0. } else { EDGE })).rounded(R_BTN).bg(t.lane).child(words))
                })
        };
        // Where the one curve that is meant is made by a formula, the graph says why it is empty.
        let ruled = self.graph && !still && lead(cx).is_some_and(|(id, path)| work(cx).find(id).is_some_and(|c| keys::ruled(c, &path) && !keys::keys_of(c, &path).is_empty()));
        let lanes = lanes.when(ruled, |d| {
            let words = Sizes::get(cx).body.on(div()).text_color(t.dim).child("A formula makes this value, not its keyframes.");
            d.child(h().absolute().bottom_0().left(px(self.span.lead)).right(px(EDGE)).justify_center().child(div().px(px(8.)).bg(t.lane).child(words)))
        });
        let origin = self.bounds.get().origin;
        let lanes = lanes.when_some(tip, |d, (says, at)| d.child(deferred(drag_tip(says, at - origin, cx))));
        let names = self.names(&lines, cx);
        frame.child(h().size_full().px(z.margin - px(EDGE)).pb(px(EDGE)).items_stretch().child(names).child(grip).child(lanes))
    }
}

/// The playhead, on a layer of its own so that playing does not draw the rows again.
struct Head {
    panel: WeakEntity<Keyframes>,
}

impl Head {
    fn new(panel: WeakEntity<Keyframes>, cx: &mut Context<Self>) -> Self {
        cx.observe(&transport(cx), |_, _, cx| cx.notify()).detach();
        Self { panel }
    }
}

impl Render for Head {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (panel, color) = (self.panel.clone(), Theme::get(cx).hand);
        canvas(
            |_, _, _| {},
            move |b, _, window, cx| {
                let Some(k) = panel.upgrade() else { return };
                let (x, first, ruler) = {
                    let k = k.read(cx);
                    (k.span.at(transport(cx).read(cx).frame as f64).round(), k.span.lead, k.ruler)
                };
                if x < first - 1. || px(x) > b.size.width {
                    return;
                }
                let (x, top) = (b.left() + px(x), b.top());
                // The head stands clear of the ticks, as in the timeline.
                let from = top + px(ruler - 21.);
                window.paint_quad(fill(Bounds::new(point(x - px(1.), from + px(2.)), gpui::size(px(2.), b.bottom() - from - px(2.))), color));
                let round = gpui::Corners { top_left: px(2.), top_right: px(2.), bottom_left: px(5.), bottom_right: px(5.) };
                window.paint_quad(fill(Bounds::new(point(x - px(6.), from), gpui::size(px(12.), px(9.))), color).corner_radii(round));
            },
        )
        .size_full()
    }
}
