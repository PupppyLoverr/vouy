//! Footage: the files of the film as cards in their folders, and what is said and seen in them (3.6, item 10).

mod facts;
pub mod list;
mod menus;
pub mod moments;
pub mod still;

use std::cell::RefCell;
use std::collections::{BTreeSet, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, AppContext, Context, DragMoveEvent, Entity, ExternalPaths, Global, HighlightStyle, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    Render, SharedString, StyledText, WeakEntity, Window, div, prelude::*, px,
};
use vv_core::model::{MediaItem, MediaKind, Project};
use vv_core::{Id, query};

use crate::commands;
use crate::edits::Place as Put;
use crate::names::length_name;
use crate::pictures::Thumbs;
use crate::prefs;
use crate::registry::{ListDef, Registry, Selected, SideFace};
use crate::shelf::{self, Desk, Flow, Measures, Shelf, Take};
use crate::state::{AppEvent, Dragged, app, transport};
use crate::theme::{R_BTN, R_CLIP, Sizes, Theme};
use crate::trial::{self, Reel};
use crate::ui::{
    DragGhost, Place, button, card, drop_place, frame_line, h, icon_button, key_cap, less_motion, list_row, nth, placeholder, presses, section, spacer, v,
};
use list::{Filter, Folder, Sort, Want, Words, listed, parts};
use moments::{Coming, GROUPS, MOST, Moment, MomentKind, Moments};
use still::{At, kind_icon, still};

/// Its id among the areas of the window, as commands know it.
pub const AREA: &str = "media";

pub fn register(r: &mut Registry) {
    crate::asks::browser::answer(crate::asks::browser::Answers { remove_selected, select_all, rename_selected, focus_search: shelf::focus_search, over_picture: trial::over_picture });
    r.list(ListDef { id: "footage", name: "Footage", icon: "photo-video", key: "list.footage", make: |window, cx| cx.new(|cx| Footage::new(window, cx)).into() });
    r.side_face(SideFace { selected: Selected::File, make: |window, cx| cx.new(|cx| facts::Facts::new(window, cx)).into() });
}

struct Current(WeakEntity<Footage>);
impl Global for Current {}

pub fn footage(cx: &App) -> Option<Entity<Footage>> {
    cx.try_global::<Current>()?.0.upgrade()
}

pub use menus::{remove_selected, rename_selected};

/// Everything that is listed becomes selected.
pub fn select_all(cx: &mut App) {
    let Some(f) = footage(cx) else { return };
    let ids = f.read(cx).files().map(|m| m.id).collect();
    app(cx).update(cx, |s, cx| s.select_media(ids, cx));
}

/// One line of the list, or one card.
#[derive(Clone)]
enum Line {
    Folder { folder: Folder, count: usize },
    /// The head of a group of moments, or of the files whose names fit.
    Group { key: &'static str, name: &'static str, count: usize },
    File(Arc<MediaItem>),
    Moment(Rc<Moment>),
    /// Something that is said in one line.
    Say(SharedString),
    Coming(Coming),
    /// A command as the last row.
    Do(&'static str),
}

/// What the lines were made of. They are made again only when some of it changed.
struct Made {
    project: Arc<Project>,
    words: String,
    want: Want,
    turn: u64,
}

pub struct Footage {
    desk: Desk,
    want: Want,
    /// The paths of the folders, and the groups, that are folded.
    folded: BTreeSet<String>,
    known: Words,
    thumbs: Rc<RefCell<Thumbs>>,
    lines: Vec<Line>,
    flow: Flow,
    measures: Option<(Measures, bool)>,
    made: Option<Made>,
    turn: u64,
    /// How many things the list shows, folded ones too.
    count: usize,
    found: Moments,
    /// The words that `found` answers.
    answers: String,
    asking: bool,
    /// The chosen line, when it is not a file. Files are chosen in the state of the window.
    cursor: Option<usize>,
    /// Where a range began.
    anchor: Option<Id>,
    /// The file under the pointer and how far along it the pointer is.
    over: Option<(Id, f32)>,
    /// The moment under the pointer, which plays, and since when.
    resting: Option<(usize, Instant)>,
    dropping: bool,
}

impl Footage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.set_global(Current(cx.weak_entity()));
        let state = app(cx);
        // The first search is quick when the reading of long footage has begun by then.
        vv_engine::moments::Finder::of(&state.read(cx).session);
        cx.observe(&state, |_, s, cx| {
            // A drag in the film changes no file.
            if !s.read(cx).is_sliding() {
                cx.notify();
            }
        })
        .detach();
        cx.subscribe(&state, |f: &mut Self, s, e: &AppEvent, cx| match e {
            AppEvent::Opened => {
                let there = s.read(cx).project.media.iter().map(|m| m.id).collect();
                f.thumbs.borrow_mut().keep(&there, cx);
                vv_engine::moments::Finder::of(&s.read(cx).session);
                (f.want, f.anchor, f.cursor, f.known) = (Want::default(), None, None, Words::default());
                f.desk.search.update(cx, |i, cx| i.clear(cx));
                f.turn += 1;
                cx.notify();
            }
            AppEvent::Media(_) => {
                f.thumbs.borrow_mut().recheck();
                if f.want.filter == Filter::Offline {
                    f.turn += 1;
                }
                f.ask_later(cx);
                cx.notify();
            }
            AppEvent::Changed { .. } | AppEvent::Job(_) => f.ask_later(cx),
            AppEvent::RevealMedia(ids) => f.reveal(ids, cx),
            _ => {}
        })
        .detach();
        let mut desk = Desk::new(Some("footage"), "Search footage", window, cx);
        desk.area = AREA;
        Self {
            desk,
            want: Want::default(),
            folded: prefs::get(cx).note("footage.folded").unwrap_or_default(),
            known: Words::default(),
            thumbs: Rc::new(RefCell::new(Thumbs::new(180))),
            lines: vec![],
            flow: Flow::default(),
            measures: None,
            made: None,
            turn: 0,
            count: 0,
            found: Moments::default(),
            answers: String::new(),
            asking: false,
            cursor: None,
            anchor: None,
            over: None,
            resting: None,
            dropping: false,
        }
    }

    fn files(&self) -> impl Iterator<Item = &Arc<MediaItem>> {
        self.lines.iter().filter_map(|l| if let Line::File(m) = l { Some(m) } else { None })
    }

    /// Asks the engine for the moments of what is typed. The answer comes a moment later.
    fn ask(&mut self, cx: &mut Context<Self>) {
        let words = self.desk.words(cx);
        if words.is_empty() {
            (self.found, self.answers) = (Moments::default(), words);
            self.turn += 1;
            return cx.notify();
        }
        let session = app(cx).read(cx).session.clone();
        let asked = words.clone();
        let look = cx.background_executor().spawn(async move {
            let mut found = session.moments(&words, MOST);
            found.coming.unheard = found.coming.unheard.min(moments::unheard(&session.project()).len());
            found
        });
        cx.spawn(async move |me, cx| {
            let found = look.await;
            me.update(cx, |f, cx| {
                if f.desk.words(cx) != asked {
                    return;
                }
                let more = found.coming.reading > 0;
                if f.found != found || f.answers != asked {
                    (f.found, f.answers) = (found, asked);
                    f.turn += 1;
                    cx.notify();
                }
                if more {
                    f.ask_later(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Asks again when the film or its files changed, four times a second at most.
    fn ask_later(&mut self, cx: &mut Context<Self>) {
        if self.asking || self.desk.words(cx).is_empty() {
            return;
        }
        self.asking = true;
        cx.spawn(async move |me, cx| {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            me.update(cx, |f, cx| {
                f.asking = false;
                f.ask(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Makes the lines again when something they are made of changed, and places them for the width there is.
    fn prepare(&mut self, cx: &mut App) {
        let state = app(cx);
        let project = state.read(cx).project.clone();
        let words = self.desk.words(cx);
        let same = self.made.as_ref().is_some_and(|m| {
            m.turn == self.turn && m.want == self.want && m.words == words && (Arc::ptr_eq(&m.project, &project) || self.same_files(&m.project, &project))
        });
        if !same {
            let session = state.read(cx).session.clone();
            let files = listed(&project, &words, self.want, &mut self.known, |id| self.thumbs.borrow_mut().offline(&session, id));
            self.lines = self.line_up(&project, files, &words);
            self.made = Some(Made { project: project.clone(), words, want: self.want, turn: self.turn });
            self.measures = None;
            if self.cursor.is_some_and(|c| !self.lines.get(c).is_some_and(|l| !matches!(l, Line::File(_)))) {
                self.cursor = None;
            }
        }
        let s = *Sizes::get(cx);
        let f = |p: gpui::Pixels| f32::from(p);
        let (width, rows) = (self.desk.width.get(), prefs::get(cx).browser_list);
        let columns = (shelf::columns(px(width)) as isize + menus::across(prefs::get(cx).browser_size)).max(1) as usize;
        let gap = 8.;
        let wide = ((width - gap * (columns - 1) as f32) / columns as f32).floor();
        let card = (wide / ratio(&project)).round() + 4. + f(s.h_name);
        let measures = Measures { width, columns, gap, under: 6., card, head: f(s.h_row), air: f(s.gap_rows) };
        if self.measures != Some((measures, rows)) {
            self.measures = Some((measures, rows));
            let take = |l: &Line| match l {
                Line::Folder { .. } | Line::Group { .. } => Take::Head,
                Line::File(_) if rows => Take::Row(f(s.h_list)),
                Line::File(_) => Take::Card,
                // Words without a picture take the lines they need.
                Line::Moment(m) if m.media.is_none() && (moments::line(m).0.chars().count() as f32) < width / letter(&s) - 4. => Take::Row(f(s.label.line) * 2. + 8.),
                Line::Moment(_) => Take::Row(f(s.label.line) * 3. + 8.),
                Line::Say(_) | Line::Coming(_) => Take::Line(f(s.h_row)),
                Line::Do(_) => Take::Row(f(s.h_row)),
            };
            self.flow = Flow::new(self.lines.iter().map(take), &measures);
        }
    }

    /// Edits of the film leave its files alone most of the time.
    fn same_files(&self, a: &Project, b: &Project) -> bool {
        self.want.filter != Filter::Unused && a.bins == b.bins && a.media.len() == b.media.len() && a.media.iter().zip(&b.media).all(|(a, b)| Arc::ptr_eq(a, b))
    }

    fn line_up(&mut self, p: &Project, files: Vec<Arc<MediaItem>>, words: &str) -> Vec<Line> {
        let fits: Option<HashSet<Id>> = (self.want.filter != Filter::All && !words.is_empty()).then(|| listed(p, "", self.want, &mut self.known, |_| false).iter().map(|m| m.id).collect());
        let found = (self.answers == words).then_some(&self.found);
        let (lines, count) = lines(p, files, words, self.want, &self.folded, found, |m| fits.as_ref().is_none_or(|f| m.media.is_some_and(|id| f.contains(&id))));
        self.count = count;
        lines
    }

    fn fold(&mut self, key: &str, open: bool, cx: &mut Context<Self>) {
        if open {
            self.folded.remove(key);
        } else {
            self.folded.insert(key.to_string());
        }
        self.turn += 1;
        let all = self.folded.clone();
        prefs::set(cx, |p| p.remember("footage.folded", all));
        cx.notify();
    }

    /// Opens the folder of the first of these files and goes there.
    fn reveal(&mut self, ids: &[Id], cx: &mut Context<Self>) {
        let state = app(cx);
        let Some(m) = ids.first().and_then(|id| state.read(cx).project.media(*id).cloned()) else { return };
        self.desk.search.update(cx, |i, cx| i.clear(cx));
        self.want = Want { filter: Filter::All, ..self.want };
        if let Some(f) = list::folders(&state.read(cx).project).into_iter().find(|f| Some(f.id) == m.bin) {
            self.folded.remove(&f.path);
        }
        self.turn += 1;
        self.prepare(cx);
        if let Some(i) = self.lines.iter().position(|l| matches!(l, Line::File(x) if x.id == m.id)) {
            self.show(i);
        }
        state.update(cx, |s, cx| s.show_list("footage", cx));
        cx.notify();
    }

    /// Goes to a folder, also when nothing is in it yet.
    fn show_folder(&mut self, id: Id, cx: &mut Context<Self>) {
        self.desk.search.update(cx, |i, cx| i.clear(cx));
        self.want = Want { filter: Filter::All, ..self.want };
        self.turn += 1;
        self.prepare(cx);
        if let Some(i) = self.lines.iter().position(|l| matches!(l, Line::Folder { folder, .. } if folder.id == id)) {
            self.show(i);
        }
        cx.notify();
    }

    fn show(&mut self, i: usize) {
        let Some(spot) = self.flow.clear(i) else { return };
        let handle = &self.desk.scroller.handle;
        let (view, now) = (f32::from(handle.bounds().size.height), handle.offset());
        handle.set_offset(gpui::point(now.x, px(shelf::offset_for(spot, view, now.y.into()))));
    }

    /// The press on a file chooses it, so that a drag that follows takes everything that is chosen.
    fn press(&mut self, id: Id, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.desk.focus, cx);
        let state = app(cx);
        let now = state.read(cx).selection.media.clone();
        let next = if e.modifiers.secondary(cx) {
            if now.contains(&id) { now.into_iter().filter(|x| *x != id).collect() } else { now.into_iter().chain([id]).collect() }
        } else if let Some(from) = self.anchor.filter(|_| e.modifiers.shift) {
            self.range(from, id)
        } else if now.contains(&id) {
            // Kept, so that several files can be dragged. A click without a drag chooses only this one.
            now
        } else {
            vec![id]
        };
        if !e.modifiers.shift {
            self.anchor = Some(id);
        }
        self.cursor = None;
        trial::moved_to(&key(id), cx);
        state.update(cx, |s, cx| {
            s.set_area(AREA, cx);
            s.select_media(next, cx);
        });
    }

    fn range(&self, from: Id, to: Id) -> Vec<Id> {
        let all: Vec<Id> = self.files().map(|m| m.id).collect();
        match (all.iter().position(|x| *x == from), all.iter().position(|x| *x == to)) {
            (Some(a), Some(b)) => all[a.min(b)..=a.max(b)].to_vec(),
            _ => vec![to],
        }
    }

    /// A click on a moment: to its place in the film, or else it plays.
    fn go_to(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Line::Moment(m)) = self.lines.get(i).cloned() else { return };
        self.choose(i, false, window, cx);
        let Some(place) = m.place else { return self.try_it(window, cx) };
        let state = app(cx);
        state.update(cx, |s, cx| {
            if s.project.active_sequence != place.sequence {
                s.edit(vv_core::Command::SetActiveSequence { id: place.sequence }, cx);
            }
            if let Some(c) = place.clip {
                s.set_clips(vec![c], cx);
                s.set_area(AREA, cx);
            }
            cx.emit(AppEvent::Reveal(place.start));
        });
        transport(cx).update(cx, |t, cx| t.seek(place.start, cx));
    }

    fn put(&mut self, i: usize, cx: &mut Context<Self>) {
        let state = app(cx);
        match self.lines.get(i) {
            Some(Line::File(_)) => {
                let ids = state.read(cx).selection.media.clone();
                state.update(cx, |s, cx| s.place_media(&ids, Put::Insert, None, cx));
            }
            Some(Line::Moment(m)) => {
                let Some(media) = m.media else { return };
                let part = (media, moments::stretch(m));
                state.update(cx, |s, cx| s.place_parts(&[part], Put::Insert, None, cx));
            }
            _ => {}
        }
        state.update(cx, |s, cx| s.set_area(AREA, cx));
    }

    fn file(&self, m: &Arc<MediaItem>, rows: bool, cx: &mut Context<Self>) -> AnyElement {
        let state = app(cx);
        let s = state.read(cx);
        let (session, chosen) = (s.session.clone(), s.selection.media.contains(&m.id) && self.cursor.is_none());
        let id = m.id;
        let missing = self.thumbs.borrow_mut().offline(&session, id);
        let along = self.over.filter(|o| o.0 == id).map(|o| o.1);
        let at = along.map_or(At::Rest, At::Along);
        let fact = match (self.want.sort, m.kind) {
            (Sort::Rating, _) => (m.rating > 0).then(|| format!("{} of 5", m.rating)),
            (_, MediaKind::Image) => None,
            _ => Some(length_name(along.map_or(m.info.duration, |x| x as f64 * m.info.duration))),
        };
        let playing = trial::at(&key(id), cx);
        let picture = div()
            .relative()
            .size_full()
            .when(!missing, |d| d.child(still(m.clone(), session, self.thumbs.clone(), at)))
            .children(playing.map(|p| bar(p, cx)));
        let el = if rows {
            let row = list_row(nth("file", id), m.name.clone()).picture(picture).chosen(chosen).missing(missing);
            fact.into_iter().fold(row, |r, f| r.fact(f)).into_any_element()
        } else {
            let c = card(nth("file", id), picture, m.name.clone()).ratio(ratio(&s.project)).chosen(chosen).missing(missing);
            fact.into_iter().fold(c, |c, f| c.fact(f)).into_any_element()
        };
        // The press chooses before the drag begins, so by then this holds everything that is chosen.
        let ids = if s.selection.media.contains(&id) { s.selection.media.clone() } else { vec![id] };
        let (label, sign): (SharedString, _) = (m.name.clone().into(), kind_icon(m.kind));
        let room = Rc::new(std::cell::Cell::new(gpui::Bounds::default()));
        let me = cx.entity();
        div()
            .id(nth("file-box", id))
            .relative()
            .child(crate::ui::measure(room.clone()))
            .child(el)
            .on_mouse_down(MouseButton::Left, cx.listener(move |f, e, window, cx| f.press(id, e, window, cx)))
            .on_click(cx.listener(move |f, e: &gpui::ClickEvent, window, cx| {
                if !presses(e) || e.modifiers().secondary(cx) || e.modifiers().shift {
                    return;
                }
                app(cx).update(cx, |s, cx| s.select_media(vec![id], cx));
                if e.click_count() == 2 {
                    f.add(window, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |f, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    f.cursor = None;
                    menus::file(id, e.position, window, cx);
                }),
            )
            .on_mouse_move(cx.listener(move |f, e: &MouseMoveEvent, _, cx| {
                let room = room.get();
                let at = ((e.position.x - room.left()) / room.size.width.max(px(1.))).clamp(0., 1.);
                if f.over != Some((id, at)) {
                    f.over = Some((id, at));
                    cx.notify();
                }
            }))
            .on_hover(cx.listener(move |f, on: &bool, _, cx| {
                if !*on && f.over.is_some_and(|o| o.0 == id) {
                    f.over = None;
                    cx.notify();
                }
            }))
            .on_drag(Dragged::Media(ids), move |what, at, _, cx| {
                me.update(cx, |f, _| f.over = None);
                let count = if let Dragged::Media(ids) = what { ids.len() } else { 1 };
                let label = if count > 1 { "Files".into() } else { label.clone() };
                cx.new(|_| DragGhost { label, icon: sign, count, at })
            })
            .into_any_element()
    }

    fn moment(&self, i: usize, m: &Rc<Moment>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let state = app(cx);
        let s = state.read(cx);
        let file = m.media.and_then(|id| s.project.media(id).cloned());
        let session = s.session.clone();
        let chosen = self.cursor == Some(i);
        // While the pointer rests on it, its stretch plays in the small picture.
        let second = self.resting.filter(|r| r.0 == i && m.to > m.from).map_or(m.still, |r| m.from + (r.1.elapsed().as_secs_f64() % (m.to - m.from)));
        let high = f32::from(z.label.line) * 3.;
        let across = if file.is_some() { (high * 16. / 9.).round().min(96.) } else { 0. };
        // A word at the end of a line may leave some room free.
        let letters = (self.desk.width.get() - across - 8.) / letter(&z);
        let (text, found) = moments::short(m, (letters * 2. - 8.).max(24.) as usize);
        let mark = HighlightStyle { color: Some(t.text), font_weight: Some(gpui::FontWeight::MEDIUM), background_color: Some(if chosen { t.line2 } else { t.hover }), ..Default::default() };
        let words = StyledText::new(text).with_default_highlights(&window.text_style(), found.into_iter().map(|r| (r, mark)));
        let time = file.as_ref().is_none_or(|f| f.kind != MediaKind::Image || m.kind == MomentKind::Film);
        let time = time.then(|| length_name(moments::second(m, s.sequence().settings.rate.fps())));
        let name = file.as_ref().map_or_else(|| m.why.clone(), |f| f.name.clone());
        let file_kind = file.as_ref().map(|f| f.kind);
        let picture = file.map(|f| {
            div()
                .relative()
                .flex_none()
                .w(px(across))
                .h(px(high))
                .rounded(R_CLIP)
                .overflow_hidden()
                .bg(t.black)
                .child(still(f, session, self.thumbs.clone(), At::Second((second * 4.).floor() / 4.)))
                .children(trial::at(&moment_key(m), cx).map(|p| bar(p, cx)))
        });
        let drag = m.media.map(|media| match moments::stretch(m) {
            Some((from, to)) => Dragged::Part { media, from, to },
            None => Dragged::Media(vec![media]),
        });
        let label: SharedString = name.clone().into();
        let sign = file_kind.map_or("movie", kind_icon);
        h().id(nth("moment", i as u64))
            .size_full()
            .relative()
            .px(px(8.))
            .gap(px(8.))
            .rounded(R_BTN)
            .when(chosen, |d| d.bg(t.raise))
            .hover(move |s| s.bg(if chosen { t.hover } else { t.raise }))
            .children(picture)
            .child(
                v().flex_1()
                    .min_w_0()
                    .child(z.label.on(div()).max_h(z.label.line * 2.).overflow_hidden().text_color(t.dim).line_clamp(2).child(words))
                    .child(
                        z.label
                            .on(h())
                            .gap(px(6.))
                            .text_color(t.dim)
                            .child(div().flex_1().min_w_0().truncate().child(name))
                            .when(m.place.is_some() && m.kind != MomentKind::Film, |d| d.child(div().flex_none().size(px(5.)).rounded_full().bg(t.dim)))
                            .children(time.map(|x| z.label.number().on(div()).flex_none().child(x))),
                    ),
            )
            .when(m.place.is_some() && m.kind != MomentKind::Film, |d| d.tooltip(crate::ui::tip("In the film. A click goes there.", None)))
            .on_click(cx.listener(move |f, e: &gpui::ClickEvent, window, cx| {
                if !presses(e) {
                    return;
                }
                if e.click_count() == 2 { f.add(window, cx) } else { f.go_to(i, window, cx) }
            }))
            .on_hover(cx.listener(move |f, on: &bool, _, cx| f.rest(on.then_some(i), i, cx)))
            .when_some(drag, |d, what| {
                d.on_drag(what, move |_, at, _, cx| {
                    let label = label.clone();
                    cx.new(|_| DragGhost { label, icon: sign, count: 1, at })
                })
            })
            .into_any_element()
    }

    /// The pointer came over a moment or left it. While it rests there the small picture plays.
    fn rest(&mut self, on: Option<usize>, i: usize, cx: &mut Context<Self>) {
        match on {
            Some(i) if !less_motion(cx) => {
                let since = Instant::now();
                self.resting = Some((i, since));
                cx.spawn(async move |me, cx| {
                    loop {
                        cx.background_executor().timer(Duration::from_millis(125)).await;
                        let on = me.update(cx, |f, cx| {
                            cx.notify();
                            f.resting == Some((i, since))
                        });
                        if !on.unwrap_or(false) {
                            return;
                        }
                    }
                })
                .detach();
            }
            _ if self.resting.is_some_and(|r| r.0 == i) => self.resting = None,
            _ => {}
        }
        cx.notify();
    }

    fn line(&mut self, i: usize, rows: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        match self.lines[i].clone() {
            Line::File(m) => self.file(&m, rows, cx),
            Line::Moment(m) => self.moment(i, &m, window, cx),
            Line::Folder { folder, count } => {
                let (id, path) = (folder.id, folder.path.clone());
                let me = cx.entity();
                let head = section(nth("folder", id), folder.path.clone())
                    .open(!self.folded.contains(&folder.path))
                    .fact(count.to_string())
                    .first()
                    .on_toggle(move |open, _, cx| me.update(cx, |f, cx| f.fold(&path, open, cx)));
                div()
                    .id(nth("folder-box", id))
                    .rounded(R_BTN)
                    .drag_over::<Dragged>(move |s, what, _, _| if matches!(what, Dragged::Media(_)) { s.bg(t.hover) } else { s })
                    .drag_over::<ExternalPaths>(move |s, _, _, _| s.bg(t.hover))
                    .on_drop(move |what: &Dragged, _, cx| {
                        if let Dragged::Media(ids) = what {
                            menus::move_to(Some(id), ids, cx);
                        }
                    })
                    .on_drop(cx.listener(move |f, paths: &ExternalPaths, _, cx| {
                        cx.stop_propagation();
                        f.bring(paths, Some(id), cx);
                    }))
                    .on_mouse_down(MouseButton::Right, move |e: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        menus::folder(&folder, e.position, window, cx);
                    })
                    .child(head)
                    .into_any_element()
            }
            Line::Group { key, name, count } => {
                let me = cx.entity();
                section(key, name)
                    .open(!self.folded.contains(key))
                    .fact(count.to_string())
                    .first()
                    .on_toggle(move |open, _, cx| me.update(cx, |f, cx| f.fold(key, open, cx)))
                    .into_any_element()
            }
            Line::Say(text) => z.body.on(h()).h_full().text_color(t.dim).truncate().child(text).into_any_element(),
            Line::Coming(c) => {
                let Some((text, work)) = moments::coming_line(&c) else { return div().into_any_element() };
                if work.is_none() {
                    return h().size_full().child(crate::ui::busy_line(text, Some(c.part as f32), cx).text_color(t.dim)).into_any_element();
                }
                z.body
                    .on(h())
                    .size_full()
                    .gap(px(8.))
                    .text_color(t.dim)
                    .child(div().flex_1().min_w_0().truncate().child(text))
                    .children(work.map(|w| {
                        let start = button("work", w.name()).small().ghost().on_click(move |_, _, cx| {
                            let session = app(cx).read(cx).session.clone();
                            cx.background_executor().spawn(async move { w.start(&session) }).detach();
                        });
                        div().flex_none().mr(px(-8.)).child(start)
                    }))
                    .into_any_element()
            }
            Line::Do(id) => command_row(id, self.cursor == Some(i), cx),
        }
    }

    fn bring(&mut self, paths: &ExternalPaths, folder: Option<Id>, cx: &mut Context<Self>) {
        self.dropping = false;
        let paths = paths.paths().to_vec();
        app(cx).update(cx, |s, cx| s.import(paths, folder, |_, _, _| {}, cx));
        cx.notify();
    }

    /// The one invitation of an empty film (8.1).
    fn invite(&self, cx: &App) -> AnyElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let place = drop_place("", self.dropping, cx).flex_col().h(px(if z.small { 124. } else { 148. })).gap(px(6.));
        let place = place
            .child(z.body.medium().on(div()).text_color(t.text).child("Drop footage here"))
            .child(z.label.on(div()).child("Video, pictures, sound, or a folder"));
        let rows = ["file.import", "file.import_folder", "sound.record"].map(|id| command_row(id, false, cx));
        v().size_full().pt(px(6.)).gap(px(12.)).child(place).child(v().mx(px(-8.)).children(rows)).into_any_element()
    }
}

/// The lines of the list and how many things it shows, those in a folded folder too. `found` is what was said and seen,
/// once the answer for these words is there.
fn lines(p: &Project, mut files: Vec<Arc<MediaItem>>, words: &str, want: Want, folded: &BTreeSet<String>, found: Option<&Moments>, fits: impl Fn(&Moment) -> bool) -> (Vec<Line>, usize) {
    let mut out = vec![];
    let mut count = files.len();
    if words.is_empty() {
        for part in parts(p, files, want.filter == Filter::All) {
            let mut open = true;
            if let Some(folder) = part.folder {
                open = !folded.contains(&folder.path);
                out.push(Line::Folder { folder, count: part.files.len() });
            }
            if open {
                out.extend(part.files.into_iter().map(Line::File));
            }
        }
        if !p.media.is_empty() {
            if count == 0 && want.filter != Filter::All {
                out.push(Line::Say("No file fits. Show everything again.".into()));
            }
            out.extend([Line::Do("file.import"), Line::Do("assistant.generate")]);
        }
        return (out, count);
    }
    for (i, (kind, name)) in GROUPS.into_iter().enumerate() {
        if i == 2 && !files.is_empty() {
            out.push(Line::Group { key: "Names", name: "Names", count: files.len() });
            if !folded.contains("Names") {
                out.extend(std::mem::take(&mut files).into_iter().map(Line::File));
            }
        }
        let here: Vec<Rc<Moment>> = found.iter().flat_map(|f| &f.moments).filter(|m| m.kind == kind && fits(m)).cloned().map(Rc::new).collect();
        count += here.len();
        if here.is_empty() {
            continue;
        }
        out.push(Line::Group { key: name, name, count: here.len() });
        if !folded.contains(name) {
            out.extend(here.into_iter().map(Line::Moment));
        }
    }
    if let Some(found) = found {
        if out.is_empty() {
            out.push(Line::Say(format!("Nothing said, seen or named \u{201c}{words}\u{201d}.").into()));
        }
        if moments::coming_line(&found.coming).is_some() {
            out.push(Line::Coming(found.coming));
        }
    }
    (out, count)
}

fn key(id: Id) -> String {
    format!("file:{id}")
}

fn moment_key(m: &Moment) -> String {
    format!("moment:{}:{:.2}", m.media.unwrap_or(0), m.from)
}

/// The shape of the small pictures: that of the film, but never so tall or so flat that a card says nothing.
fn ratio(p: &Project) -> f32 {
    let s = &p.active().settings;
    (s.width as f32 / s.height.max(1) as f32).clamp(1.2, 2.4)
}

/// About how wide a letter of a sentence is.
fn letter(z: &Sizes) -> f32 {
    f32::from(z.label.size) * 0.47
}

pub use crate::trial::bar;

/// A command as a row of a list, with its key.
pub fn command_row(id: &'static str, chosen: bool, cx: &App) -> AnyElement {
    command_named(id, commands::name(id, cx), chosen, cx)
}

/// The same with words that fit the list better than the name of the command.
pub fn command_named(id: &'static str, name: impl Into<SharedString>, chosen: bool, cx: &App) -> AnyElement {
    let row = list_row(id, name).chosen(chosen).off(commands::why(id, cx)).on_click(move |_, window, cx| commands::run(id, window, cx));
    match crate::ui::command_key(id, cx) {
        Some(key) => row.trailing(key_cap(key, cx)).into_any_element(),
        None => row.into_any_element(),
    }
}

impl Shelf for Footage {
    fn desk(&mut self) -> &mut Desk {
        &mut self.desk
    }

    fn flow(&self) -> &Flow {
        &self.flow
    }

    fn stands(&self, i: usize) -> bool {
        matches!(self.lines.get(i), Some(Line::File(_) | Line::Moment(_) | Line::Do(_)))
    }

    fn name(&self, i: usize) -> String {
        match &self.lines[i] {
            Line::File(m) => m.name.clone(),
            Line::Moment(m) => moments::line(m).0,
            _ => String::new(),
        }
    }

    fn at(&self, cx: &App) -> Option<usize> {
        self.cursor.or_else(|| {
            let last = *app(cx).read(cx).selection.media.last()?;
            self.lines.iter().position(|l| matches!(l, Line::File(m) if m.id == last))
        })
    }

    fn choose(&mut self, i: usize, more: bool, _: &mut Window, cx: &mut Context<Self>) {
        let state = app(cx);
        let Some(Line::File(m)) = self.lines.get(i) else {
            self.cursor = Some(i);
            let key = if let Some(Line::Moment(m)) = self.lines.get(i) { moment_key(m) } else { String::new() };
            trial::moved_to(&key, cx);
            state.update(cx, |s, cx| s.select_media(vec![], cx));
            return cx.notify();
        };
        let id = m.id;
        self.cursor = None;
        trial::moved_to(&key(id), cx);
        let mut ids = match self.anchor.filter(|_| more) {
            Some(from) => self.range(from, id),
            None => vec![id],
        };
        // The one the cursor is on comes last.
        ids.retain(|x| *x != id);
        ids.push(id);
        if !more {
            self.anchor = Some(id);
        }
        state.update(cx, |s, cx| {
            s.set_area(AREA, cx);
            s.select_media(ids, cx);
        });
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        trial::stop(cx);
        let Some(i) = self.at(cx) else { return };
        if let Some(Line::Do(id)) = self.lines.get(i) {
            return commands::run(id, window, cx);
        }
        self.put(i, cx);
    }

    fn try_it(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let project = app(cx).read(cx).project.clone();
        let (key, name, media, part) = match self.at(cx).and_then(|i| self.lines.get(i)) {
            Some(Line::File(m)) => (key(m.id), m.name.clone(), Some(m.clone()), None),
            Some(Line::Moment(m)) => {
                let file = m.media.and_then(|id| project.media(id).cloned());
                (moment_key(m), file.as_ref().map_or_else(String::new, |f| f.name.clone()), file, moments::stretch(m))
            }
            _ => return,
        };
        let Some(m) = media else { return };
        trial::turn(&key, name, window, cx, move |_| Reel::file(&project, &m, part));
    }

    fn searched(&mut self, cx: &mut Context<Self>) {
        self.cursor = None;
        self.resting = None;
        self.ask(cx);
        cx.notify();
    }

    fn beside_search(&mut self, _: &mut Context<Self>) -> Option<AnyElement> {
        let order = icon_button("options", "adjustments").tip("Show and order").active(self.want != Want::default());
        let order = order.on_open(|b, window, cx| menus::options(Place::BelowEnd(b), window, cx));
        Some(h().flex_none().child(order).child(icon_button("add", "plus").command("file.import")).into_any_element())
    }

    fn takes(&mut self, command: &'static str, _: &mut Window, _: &mut Context<Self>) -> bool {
        // Space on nothing plays the film, as everywhere.
        command.is_empty()
    }
}

impl Render for Footage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.desk.drawn(window, cx);
        self.prepare(cx);
        shelf::say_count("footage", self.count, cx);
        {
            let mut thumbs = self.thumbs.borrow_mut();
            thumbs.end(cx);
            thumbs.begin();
        }
        let later = cx.weak_entity();
        window.on_next_frame(move |_, cx| {
            let again = |f: &mut Self, cx: &mut Context<Self>| {
                if std::mem::take(&mut f.thumbs.borrow_mut().waiting) {
                    cx.notify();
                }
            };
            later.update(cx, again).ok();
        });
        let holds = app(cx).read(cx).project.media.len();
        let rows = prefs::get(cx).browser_list;
        let nothing = holds == 0 && app(cx).read(cx).project.bins.is_empty();
        let body = if nothing {
            self.invite(cx)
        } else {
            let seen = shelf::seen(&self.flow, &self.desk.scroller, window);
            let made: Vec<(usize, AnyElement)> = seen.map(|i| (i, self.line(i, rows, window, cx))).collect();
            shelf::shelf("footage", &self.flow, &self.desk.scroller, &self.desk.width, made, cx)
        };
        let only = Filter::ALL.iter().find(|f| f.0 == self.want.filter && f.0 != Filter::All).map(|f| f.2);
        let note = only.map(|words| {
            let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
            h().flex_none().h(z.h_row).pb(px(4.)).child(z.body.on(div()).truncate().text_color(t.dim).child(words)).child(spacer()).child(
                div().flex_none().mr(px(-8.)).child(button("all", "Show all").small().ghost().on_click(cx.listener(|f, _, _, cx| {
                    f.want.filter = Filter::All;
                    cx.notify();
                }))),
            )
        });
        let body = v().size_full().children(note).child(div().flex_1().min_h_0().child(body)).into_any_element();
        let over = self.dropping && !nothing;
        let t = *Theme::get(cx);
        shelf::frame(self, holds, body, window, cx)
            .relative()
            .on_mouse_down(MouseButton::Right, |e, window, cx| menus::ground(e.position, window, cx))
            .on_drag_move(cx.listener(|f, e: &DragMoveEvent<ExternalPaths>, _, cx| {
                let on = e.bounds.contains(&e.event.position);
                if on != f.dropping {
                    f.dropping = on;
                    cx.notify();
                }
            }))
            .on_drop(cx.listener(|f, paths: &ExternalPaths, _, cx| f.bring(paths, None, cx)))
            .when(over, |d| d.child(frame_line(R_BTN, px(4.), px(2.), t.hand)))
            .when(holds == 0 && !nothing, |d| d.child(placeholder("The folders are empty. Drop footage on one.", None, cx)))
    }
}

/// How often the film uses a file.
pub fn used(p: &Project, media: Id) -> usize {
    p.sequences.iter().flat_map(|q| q.clips()).filter(|(_, c)| matches!(c.content, vv_core::model::Content::Media { media: m } if m == media)).count()
}

/// Whether the film uses a file at all, for the filter.
pub fn is_unused(p: &Project, media: Id) -> bool {
    query::unused_media(p).contains(&media)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sentence a search found: seconds 12 to 15.5 of a file.
    fn moment(media: Id, kind: MomentKind) -> Moment {
        let (text, why) = ("The light goes over the wall".to_string(), "Says \u{201c}light\u{201d}".to_string());
        Moment { kind, media: Some(media), from: 12., to: 15.5, score: 1., why, text, found: vec![[4, 9]], still: 12.4, place: None }
    }

    #[test]
    fn the_count_is_the_number_of_things_shown() {
        let mut p = Project::new("Film");
        let bin = p.new_id();
        p.bins.push(vv_core::model::Bin { id: bin, name: "Harbour".into(), parent: None });
        for (i, name) in ["Light on a wall", "Gull", "Rope"].iter().enumerate() {
            let id = p.new_id();
            let mut m = crate::sample::file(id, name, MediaKind::Video, 40.);
            m.bin = (i > 0).then_some(bin);
            p.media.push(Arc::new(m));
        }
        let things = |l: &[Line]| l.iter().filter(|l| matches!(l, Line::File(_) | Line::Moment(_))).count();
        let (want, open) = (Want::default(), BTreeSet::new());
        let (all, n) = lines(&p, listed(&p, "", want, &mut Words::default(), |_| false), "", want, &open, None, |_| true);
        assert_eq!((things(&all), n), (3, 3));
        let folded = BTreeSet::from(["Harbour".to_string()]);
        let (less, n) = lines(&p, listed(&p, "", want, &mut Words::default(), |_| false), "", want, &folded, None, |_| true);
        assert_eq!((things(&less), n), (1, 3), "a folded folder still counts");
        assert!(less.iter().any(|l| matches!(l, Line::Folder { count: 2, .. })));

        let id = p.media[0].id;
        let found = Moments { moments: vec![moment(id, MomentKind::Said), moment(id, MomentKind::Seen)], ..Default::default() };
        let names = || listed(&p, "light", want, &mut Words::default(), |_| false);
        let (hits, n) = lines(&p, names(), "light", want, &open, Some(&found), |_| true);
        assert_eq!((things(&hits), n), (3, 3), "said, seen and one name");
        let groups: Vec<&str> = hits.iter().filter_map(|l| if let Line::Group { name, .. } = l { Some(*name) } else { None }).collect();
        assert_eq!(groups, ["Said", "Seen", "Names"]);
        let film = Moments { moments: vec![moment(id, MomentKind::Said), moment(id, MomentKind::Film)], ..Default::default() };
        let (hits, _) = lines(&p, names(), "light", want, &open, Some(&film), |_| true);
        let groups: Vec<&str> = hits.iter().filter_map(|l| if let Line::Group { name, .. } = l { Some(*name) } else { None }).collect();
        assert_eq!(groups, ["Said", "Names", "In the film"], "the footage first, then the film");
        assert_eq!(lines(&p, names(), "light", want, &open, None, |_| true).1, 1, "the names stand before the answer comes");
        let (none, n) = lines(&p, vec![], "zebra", want, &open, Some(&Moments::default()), |_| true);
        assert!(n == 0 && matches!(none[..], [Line::Say(_)]));
    }

    #[test]
    fn a_moment_becomes_a_clip_with_that_in_and_out() {
        let mut p = Project::new("Film");
        let id = p.new_id();
        p.media.push(Arc::new(crate::sample::file(id, "Speech", MediaKind::Video, 40.)));
        let rate = p.active().settings.rate;
        let m = moment(id, MomentKind::Said);
        let (commands, end) = crate::edits::part_placements(&p, &[(id, moments::stretch(&m))], Put::Insert, 24, 4., None, None);
        for c in &commands {
            vv_core::ops::apply(&mut p, c).unwrap();
        }
        let clips: Vec<_> = p.active().clips().map(|(_, c)| c.clone()).collect();
        assert_eq!(clips.len(), 2, "its picture and its sound");
        for c in clips {
            assert_eq!((c.start, c.end(), c.src_in), (24, end, 12.));
            assert_eq!(c.duration, rate.frames(3.5));
        }
    }
}
