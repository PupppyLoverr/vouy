//! The right column of the whole film while Since is open: the sentence, "Play what changed", the choices, the other
//! changes by kind, and the versions of the film.

use std::sync::Arc;

use futures::StreamExt;
use gpui::{
    AnyElement, Context, Entity, FocusHandle, IntoElement, ListAlignment, ListState, MouseButton, Render, SharedString, Window, div, list, prelude::*, px,
};
use vv_core::Id;
use vv_core::model::Project;
use vv_engine::{Event, VersionInfo};

use super::acts;
use super::model::{self, Changes, Kind, Row};
use super::play::Play;
use super::shots::{NOW, OLD, Shot, Shots, drawn};
use crate::ai_state::{self, Verdict};
use crate::control::live;
use crate::hand::place;
use crate::state::{AppEvent, app, transport};
use crate::theme::{BW, R_BTN, R_CLIP, Sizes, Theme};
use crate::ui::{GRID, GridMove, GridOpen, ai_mark, button, command_key, h, heading, icon, list_foot, nth, outline, spacer, v};

/// The rows reach this far over both edges of the words.
const PAD: gpui::Pixels = px(8.);

/// One line of the list under the button.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Choices,
    /// The place of a change in [`Changes::rows`].
    Change(usize),
    Others,
    /// The place of a kind in [`Column::kinds`].
    Kind(usize),
    Untouched,
    UndoAll,
    Versions,
    /// The place of a version in [`Column::versions`].
    Version(usize),
    Foot,
}

/// What Up and Down move: a change, or a version of the film.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cursor {
    Change(u64),
    Version(u64),
}

/// The film as it was at the hand-over.
#[derive(Clone, Default)]
enum Old {
    #[default]
    Unknown,
    /// It is being read.
    Coming,
    /// Why there is none.
    Gone(SharedString),
    There(Arc<Project>),
}

/// A version that is looked at, and where the film is another one now.
struct Kept {
    id: u64,
    film: Old,
    differs: Vec<(i64, i64)>,
}

pub struct Column {
    pub focus: FocusHandle,
    list: ListState,
    /// The open row is new, so its height is not known yet.
    measure: bool,
    job: Option<u64>,
    pub changes: Option<Changes>,
    /// The film the changes were read with.
    film: Option<Arc<Project>>,
    choices: Vec<usize>,
    kinds: Vec<Kind>,
    /// The kind whose changes are listed and marked on the map.
    kind: Option<String>,
    pub versions: Vec<VersionInfo>,
    items: Vec<Item>,
    cursor: Option<Cursor>,
    old: Old,
    kept: Option<Kept>,
    shots: Entity<Shots>,
    pub play: Option<Play>,
    frame: i64,
}

impl Column {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let state = app(cx);
        cx.observe(&state, |c, a, cx| {
            let same = c.film.as_ref().is_some_and(|f| Arc::ptr_eq(f, &a.read(cx).project));
            if !same && super::is_open(cx) {
                c.read(cx);
            }
        })
        .detach();
        cx.subscribe(&state, |c, _, e, cx| {
            if matches!(e, AppEvent::Opened) {
                (c.play, c.job, c.changes, c.kept, c.old) = (None, None, None, None, Old::Unknown);
                c.shots.update(cx, |s, cx| s.clear(cx));
            }
        })
        .detach();
        cx.observe(&transport(cx), |c, t, cx| {
            let (frame, playing) = (t.read(cx).frame, t.read(cx).playing);
            if c.play.is_some() {
                c.follow(cx);
            } else if c.kept.is_some() && frame != c.frame && !playing && super::is_open(cx) {
                cx.notify();
            }
            c.frame = frame;
        })
        .detach();
        // An answer to a change is no step of the film, so it comes by itself.
        let (tell, mut told) = futures::channel::mpsc::unbounded::<()>();
        let guard = state.read(cx).session.subscribe(move |e| {
            if matches!(e, Event::Control { .. }) {
                tell.unbounded_send(()).ok();
            }
        });
        cx.spawn(async move |me, cx| {
            let _guard = guard;
            while told.next().await.is_some() {
                while told.try_recv().is_ok() {}
                let on = me.update(cx, |c, cx| {
                    if super::is_open(cx) {
                        c.read(cx);
                    }
                });
                if on.is_err() {
                    return;
                }
            }
        })
        .detach();
        let shots = cx.new(|_| Shots::default());
        cx.observe(&shots, |_, _, cx| cx.notify()).detach();
        cx.observe_global::<Theme>(|c, cx| {
            c.list.remeasure();
            cx.notify();
        })
        .detach();
        Self {
            focus: cx.focus_handle(),
            list: ListState::new(0, ListAlignment::Top, px(400.)),
            measure: false,
            job: None,
            changes: None,
            film: None,
            choices: vec![],
            kinds: vec![],
            kind: None,
            versions: vec![],
            items: vec![],
            cursor: None,
            old: Old::Unknown,
            kept: None,
            shots,
            play: None,
            frame: 0,
        }
    }

    /// Shows a hand-over, or the latest one with a change, with the first open choice under the cursor.
    pub fn show(&mut self, job: Option<u64>, cx: &mut Context<Self>) {
        let job = job.or_else(|| model::latest(cx));
        if job != self.job {
            self.old = Old::Unknown;
            self.shots.update(cx, |s, cx| s.clear(cx));
        }
        (self.job, self.cursor, self.kept, self.kind, self.play) = (job, None, None, None, None);
        self.read(cx);
        if let Some(c) = &self.changes {
            let first = self.choices.iter().copied().find(|i| c.rows[*i].verdict == Verdict::Open).or(self.choices.first().copied());
            let first = first.or_else(|| self.kinds.first().and_then(|k| k.rows.first().copied()));
            if let Some(i) = first {
                self.go(Cursor::Change(c.rows[i].id), cx);
            }
        }
        self.list.scroll_to(gpui::ListOffset { item_ix: 0, offset_in_item: px(0.) });
        self.looked(cx);
    }

    /// Reads the history of the engine again. The cursor and what is open stay.
    pub fn read(&mut self, cx: &mut Context<Self>) {
        self.film = Some(app(cx).read(cx).project.clone());
        self.changes = self.job.and_then(|j| model::read(j, cx)).filter(|c| c.count() > 0);
        (self.choices, self.kinds) = self.changes.as_ref().map(|c| (c.choices(), c.kinds())).unwrap_or_default();
        self.versions = if ai_state::made_up(cx) { vec![] } else { app(cx).read(cx).session.versions() };
        self.versions.sort_by_key(|v| std::cmp::Reverse((v.time, v.id)));
        if self.cursor.is_some_and(|c| !self.has(c)) {
            self.cursor = None;
        }
        if self.kept.as_ref().is_some_and(|k| !self.versions.iter().any(|v| v.id == k.id)) {
            self.kept = None;
        }
        self.build(cx);
    }

    fn has(&self, c: Cursor) -> bool {
        match c {
            Cursor::Change(id) => self.changes.as_ref().is_some_and(|x| x.rows.iter().any(|r| r.id == id)),
            Cursor::Version(id) => self.versions.iter().any(|v| v.id == id),
        }
    }

    fn build(&mut self, cx: &mut Context<Self>) {
        let items = self.lines(cx);
        if items == self.items {
            self.list.remeasure();
        } else {
            let top = self.list.logical_scroll_top();
            self.items = items;
            self.list.reset(self.items.len());
            self.list.scroll_to(top);
        }
        let marks = self.marks(cx);
        super::set_marks(marks, cx);
        cx.notify();
    }

    fn lines(&self, cx: &gpui::App) -> Vec<Item> {
        let mut out = vec![];
        if let Some(c) = &self.changes {
            if !self.choices.is_empty() {
                out.push(Item::Choices);
                out.extend(self.choices.iter().map(|i| Item::Change(*i)));
            }
            if !self.kinds.is_empty() {
                out.push(Item::Others);
                for (i, k) in self.kinds.iter().enumerate() {
                    out.push(Item::Kind(i));
                    if self.kind.as_ref() == Some(&k.name) {
                        out.extend(k.rows.iter().map(|i| Item::Change(*i)));
                    }
                }
            }
            if c.untouched(app(cx).read(cx).sequence()).is_some() {
                out.push(Item::Untouched);
            }
            out.push(Item::UndoAll);
        }
        if !self.versions.is_empty() {
            out.push(Item::Versions);
            out.extend((0..self.versions.len()).map(Item::Version));
        }
        out.push(Item::Foot);
        out
    }

    /// The stretches on the map: those of the version that is looked at, of the open kind, or of all changes.
    fn marks(&self, cx: &gpui::App) -> Vec<(i64, i64)> {
        if let Some(k) = &self.kept {
            return k.differs.clone();
        }
        let Some(c) = &self.changes else { return vec![] };
        let only = self.kind.as_ref().and_then(|n| self.kinds.iter().find(|k| k.name == *n)).map(|k| k.rows.as_slice());
        c.stretches(app(cx).read(cx).project.active_sequence, only)
    }

    pub fn at(&self) -> Option<Cursor> {
        self.cursor
    }

    /// The change under the cursor.
    pub fn row(&self) -> Option<&Row> {
        let Some(Cursor::Change(id)) = self.cursor else { return None };
        self.changes.as_ref()?.rows.iter().find(|r| r.id == id)
    }

    /// Everything the cursor can stand on, from the top.
    fn order(&self) -> Vec<Cursor> {
        let rows = self.changes.as_ref().map(|c| c.rows.as_slice()).unwrap_or_default();
        let changes = self.choices.iter().chain(self.kinds.iter().flat_map(|k| k.rows.iter())).map(|i| Cursor::Change(rows[*i].id));
        changes.chain(self.versions.iter().map(|v| Cursor::Version(v.id))).collect()
    }

    pub fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        if self.play.is_some() {
            return self.jump(by, cx);
        }
        let all = self.order();
        if all.is_empty() {
            return;
        }
        let now = self.cursor.and_then(|c| all.iter().position(|x| *x == c));
        let to = now.map_or(0, |i| i.saturating_add_signed(by).min(all.len() - 1));
        self.go(all[to], cx);
    }

    /// Puts the cursor somewhere and shows it: in the list, on the map and in the picture.
    pub fn go(&mut self, to: Cursor, cx: &mut Context<Self>) {
        self.point(to, cx);
        if let Some(r) = self.row()
            && r.sequence == app(cx).read(cx).project.active_sequence
            && let Some(f) = r.frame()
        {
            transport(cx).update(cx, |t, cx| t.seek(f, cx));
        }
    }

    /// The same without moving the playhead.
    pub fn point(&mut self, to: Cursor, cx: &mut Context<Self>) {
        self.cursor = Some(to);
        match to {
            Cursor::Change(_) => {
                self.kept = None;
                self.kind = self.row().filter(|r| !r.unsure).map(|r| r.what.clone());
            }
            Cursor::Version(id) => {
                self.kind = None;
                self.look(id, cx);
            }
        }
        self.build(cx);
        self.reveal();
        self.measure = true;
    }

    fn reveal(&self) {
        let at = self.items.iter().position(|i| match (i, self.cursor) {
            (Item::Change(r), Some(Cursor::Change(id))) => self.changes.as_ref().is_some_and(|c| c.rows[*r].id == id),
            (Item::Version(v), Some(Cursor::Version(id))) => self.versions[*v].id == id,
            _ => false,
        });
        if let Some(i) = at {
            // The label over the first row stays in sight.
            let label = i > 0 && matches!(self.items[i - 1], Item::Choices | Item::Kind(_) | Item::Versions);
            if label {
                self.list.scroll_to_reveal_item(i - 1);
            }
            self.list.scroll_to_reveal_item(i);
        }
    }

    /// After an answer: the next choice that waits, or the next line.
    pub fn next(&mut self, cx: &mut Context<Self>) {
        let Some(c) = &self.changes else { return };
        let now = self.row().map(|r| (r.id, r.unsure));
        let open = |i: &&usize| c.rows[**i].verdict == Verdict::Open;
        let after = now.and_then(|(id, _)| self.choices.iter().position(|i| c.rows[*i].id == id)).map_or(0, |i| i + 1);
        let next = self.choices[after.min(self.choices.len())..].iter().find(open).or_else(|| self.choices.iter().find(open)).map(|i| c.rows[*i].id);
        match (now, next) {
            (Some((_, true)), Some(id)) => self.go(Cursor::Change(id), cx),
            (Some((_, false)), _) => self.step(1, cx),
            _ => self.build(cx),
        }
    }

    /// Tells the engine that the person has seen the changes, once no choice waits for a word. The switch over the film
    /// is theirs again then.
    pub fn looked(&mut self, cx: &mut Context<Self>) {
        if let Some(c) = self.changes.as_ref().filter(|c| c.open() == 0)
            && !ai_state::made_up(cx)
        {
            app(cx).read(cx).session.clone().looked(c.job);
        }
    }

    /// Why there is nothing to play.
    pub fn no_play(&self, cx: &gpui::App) -> Option<SharedString> {
        let Some(c) = &self.changes else { return Some(super::NONE_YET.into()) };
        if c.standing() == 0 {
            return Some("Every change is undone".into());
        }
        c.play(app(cx).read(cx).sequence()).is_empty().then(|| "No change has a place in the film that is open".into())
    }

    /// Reads the film as it was at the hand-over, once a picture of it is wanted.
    fn old(&mut self, cx: &mut Context<Self>) -> Old {
        let Some(c) = self.changes.as_ref().filter(|_| matches!(self.old, Old::Unknown)) else { return self.old.clone() };
        if ai_state::made_up(cx) {
            self.old = Old::There(app(cx).read(cx).project.clone());
            return self.old.clone();
        }
        self.old = Old::Coming;
        let (job, session) = (c.job, app(cx).read(cx).session.clone());
        let task = cx.background_executor().spawn(async move { session.since_before(job) });
        cx.spawn(async move |me, cx| {
            let film = task.await;
            me.update(cx, |c, cx| {
                if c.job == Some(job) {
                    c.old = film.map_or_else(|e| Old::Gone(e.into()), Old::There);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        Old::Coming
    }

    /// Looks at a version: the film as it was then beside the film as it is, and on the map where they differ.
    fn look(&mut self, id: u64, cx: &mut Context<Self>) {
        self.kept = Some(Kept { id, film: Old::Coming, differs: vec![] });
        let a = app(cx).read(cx);
        let (session, sequence) = (a.session.clone(), a.project.active_sequence);
        let task = cx.background_executor().spawn(async move {
            let (_, film) = session.version(id)?;
            Ok::<_, String>((film, session.differs_from_version(id)?.ranges(sequence)))
        });
        cx.spawn(async move |me, cx| {
            let got = task.await;
            me.update(cx, |c, cx| {
                let Some(k) = c.kept.as_mut().filter(|k| k.id == id) else { return };
                match got {
                    Ok((film, differs)) => (k.film, k.differs) = (Old::There(film), differs),
                    Err(e) => k.film = Old::Gone(e.into()),
                }
                c.build(cx);
            })
            .ok();
        })
        .detach();
    }

    // Drawing

    fn shot(&self, film: u64, of: &Arc<Project>, sequence: Id, frame: i64, height: f32, window: &Window, cx: &mut Context<Self>) -> Option<Arc<gpui::RenderImage>> {
        let height = (height * window.scale_factor()).round() as u32;
        self.shots.update(cx, |s, cx| s.get(Shot { film, sequence, frame, height }, of, cx))
    }

    /// The list ends 12 beside the words and a row 8, so that its outline has room.
    fn item(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        div().w_full().px(px(4.)).child(self.inner(i, window, cx)).into_any_element()
    }

    fn inner(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let Some(item) = self.items.get(i).cloned() else { return div().into_any_element() };
        let label = |text: &'static str, count: Option<usize>| {
            h().w_full()
                .px(PAD)
                .pt(px(if i > 0 { 20. } else { 0. }))
                .pb(px(4.))
                .gap(px(8.))
                .child(heading(text, cx))
                .children(count.map(|n| s.label.number().on(div()).text_color(t.faint).child(n.to_string())))
        };
        match item {
            Item::Choices => label("Choices it was not sure about", Some(self.choices.len())).into_any_element(),
            Item::Others => label(if self.choices.is_empty() { "Changes" } else { "The other changes" }, Some(self.kinds.iter().map(|k| k.rows.len()).sum())).into_any_element(),
            Item::Change(i) => self.change(i, window, cx),
            Item::Kind(i) => {
                let k = &self.kinds[i];
                let (name, open) = (k.name.clone(), self.kind.as_ref() == Some(&k.name));
                let count = s.label.number().on(div()).text_color(t.faint).child(k.rows.len().to_string());
                let first = k.rows.first().and_then(|i| self.changes.as_ref().map(|c| c.rows[*i].id));
                div()
                    .w_full()
                    .child(
                        button(nth("since-kind", i as u64), name.clone())
                            .ghost()
                            .wide()
                            .align_start()
                            .active(open)
                            .icon(if open { "chevron-down" } else { "chevron-right" })
                            .trailing(h().flex_1().justify_end().child(count))
                            .tip(if open { "Show all changes on the map" } else { "Show only these on the map" })
                            .on_click(cx.listener(move |c, _, window, cx| {
                                window.focus(&c.focus, cx);
                                match first.filter(|_| !open) {
                                    Some(id) => c.go(Cursor::Change(id), cx),
                                    None => {
                                        (c.kind, c.cursor) = (None, None);
                                        c.build(cx);
                                    }
                                }
                            })),
                    )
                    .into_any_element()
            }
            Item::Untouched => {
                let text = self.changes.as_ref().and_then(|c| c.untouched(app(cx).read(cx).sequence())).unwrap_or_default();
                div().w_full().px(PAD).pt(px(16.)).text_color(t.dim).child(text).into_any_element()
            }
            Item::UndoAll => {
                let n = self.changes.as_ref().map_or(0, |c| c.standing());
                let label = match n {
                    0 => "Undo all changes".to_string(),
                    1 => "Undo the change".into(),
                    n => format!("Undo all {n} changes"),
                };
                let off = (n == 0).then(|| SharedString::from("Everything is undone already"));
                h().px(PAD).pt(px(16.)).child(button("since-undo-all", label).off(off).tip("One step. Ctrl Z brings them back").on_click(cx.listener(|c, _, _, cx| acts::undo_all(c, cx)))).into_any_element()
            }
            Item::Versions => {
                let keep = button("since-keep-version", "Keep one now").ghost().tip("Keeps the film as it is now, to come back to").on_click(cx.listener(|c, _, _, cx| acts::keep_version(c, cx)));
                h().w_full().px(PAD).pt(px(24.)).pb(px(4.)).child(div().flex_1().min_w_0().child(heading("Versions of the film", cx))).child(keep).into_any_element()
            }
            Item::Version(i) => self.version(i, window, cx),
            Item::Foot => list_foot().into_any_element(),
        }
    }

    /// The surface of a row that can be open: a click puts the cursor on it.
    fn row_box(&self, id: gpui::ElementId, to: Cursor, name: SharedString, window: &Window, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let t = *Theme::get(cx);
        let on = self.cursor == Some(to);
        let by_key = on && self.focus.is_focused(window) && window.last_input_was_keyboard();
        v().id(id)
            .role(gpui::Role::ListItem)
            .aria_label(name)
            .relative()
            .px(PAD)
            .rounded(R_BTN)
            .when(!on, |d| d.hover(move |s| s.bg(t.raise)))
            .when(by_key, |d| d.child(outline(R_BTN, window, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |c, _, window, cx| {
                    window.focus(&c.focus, cx);
                    if c.cursor != Some(to) {
                        c.play = None;
                        c.go(to, cx);
                    }
                    cx.stop_propagation();
                }),
            )
    }

    fn change(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let Some(r) = self.changes.as_ref().and_then(|c| c.rows.get(i)).cloned() else { return div().into_any_element() };
        let project = app(cx).read(cx).project.clone();
        let place = r.place(&project);
        let on = self.cursor == Some(Cursor::Change(r.id));
        let what = r.subject(&project).map_or_else(|| r.what.clone(), |c| format!("{}: {c}", r.what));
        let weak = if on { t.dim } else { t.faint };
        let word = |w: &'static str| s.label.on(div()).flex_none().text_color(t.dim).child(w).into_any_element();
        let state = match r.verdict {
            Verdict::Open => None,
            Verdict::Kept => Some(icon("check", 16., t.dim).into_any_element()),
            Verdict::Undone => Some(word("Undone")),
            Verdict::Asked => Some(word("Asked")),
        };
        let said = match r.verdict {
            Verdict::Open => "",
            Verdict::Kept => ", kept",
            Verdict::Undone => ", undone",
            Verdict::Asked => ", asked",
        };
        let thumb = r.frame().filter(|_| r.sequence != 0).map(|f| self.shot(NOW, &project, r.sequence, f, s.h_list_thumb.into(), window, cx));
        let head = h()
            .w_full()
            .min_h(s.h_list)
            .py(px(6.))
            .gap(px(8.))
            .when(r.unsure, |d| d.child(ai_mark(cx)))
            .children(thumb.map(|image| div().flex_none().w(s.w_list_thumb).h(s.h_list_thumb).rounded(R_CLIP).overflow_hidden().bg(t.black).child(drawn(image, true, R_CLIP))))
            .child(
                v().flex_1()
                    .min_w_0()
                    .child(div().w_full().line_clamp(2).when(r.verdict == Verdict::Undone, |d| d.text_color(t.dim)).child(what.clone()))
                    .child(s.label.on(div()).w_full().truncate().text_color(weak).child(place.clone())),
            )
            .children(state);
        let name = format!("{what}, {place}{said}{}", if r.unsure { ", it was not sure" } else { "" });
        let row = self.row_box(nth("since-change", r.id), Cursor::Change(r.id), name.into(), window, cx).child(head);
        if !on {
            return row.into_any_element();
        }
        let two = self.two(&r, &project, window, cx);
        let gone = (r.verdict == Verdict::Undone).then(|| SharedString::from("It is undone already"));
        let act = |id: &'static str, label: &'static str, command: &'static str| button(id, label).tip(label).command(command).off(gone.clone());
        row.child(
            v().w_full()
                .pt(px(2.))
                .pb(px(10.))
                .gap(px(10.))
                .children(two)
                .when(!r.why.trim().is_empty(), |d| d.child(div().w_full().text_color(t.dim).child(r.why.clone())))
                .child(h().gap(px(8.)).children([act("since-keep", "Keep", "since.keep"), act("since-undo", "Undo", "since.undo"), act("since-ask", "Ask", "since.ask")])),
        )
        .into_any_element()
    }

    /// The two pictures "Before" and "Now", or a sentence where a picture would tell nothing.
    fn two(&mut self, r: &Row, project: &Arc<Project>, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = *Theme::get(cx);
        let say = |text: &str| Some(div().w_full().text_color(t.dim).child(SharedString::from(text.to_string())).into_any_element());
        let frame = r.frame().filter(|_| r.sequence != 0)?;
        if r.is_sound(project) {
            return say("Only sound changed here. Space plays it.");
        }
        if r.moved {
            return say("The film moved in time here since, so there is no picture from before.");
        }
        match self.old(cx) {
            Old::Unknown => None,
            Old::Gone(why) => say(&why),
            // The made-up state has no older film. Its picture from before is the frame before the change.
            Old::There(old) if ai_state::made_up(cx) => Some(self.pair(OLD, Some((old, r.spans.first().map_or(frame, |x| (x.0 - 1).max(0)))), project, r.sequence, frame, window, cx)),
            Old::There(old) => {
                let frame = r.telling(&old, project).unwrap_or(frame);
                Some(self.pair(OLD, Some((old, frame)), project, r.sequence, frame, window, cx))
            }
            Old::Coming => Some(self.pair(OLD, None, project, r.sequence, frame, window, cx)),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn pair(&self, film: u64, old: Option<(Arc<Project>, i64)>, now: &Arc<Project>, sequence: Id, frame: i64, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let shape = now.sequence(sequence).map_or(16. / 9., |q| q.settings.width.max(1) as f32 / q.settings.height.max(1) as f32);
        let wide = (f32::from(s.w_column) - 8.) / 2.;
        let high = (wide / shape).min(wide);
        let before = old.as_ref().and_then(|(f, at)| self.shot(film, f, sequence, *at, high, window, cx));
        let after = self.shot(NOW, now, sequence, frame, high, window, cx);
        let one = |label: &'static str, image| {
            v().flex_1().min_w_0().gap(px(4.)).child(s.label.on(div()).text_color(t.dim).child(label)).child(
                div().w_full().h(px(high)).rounded(R_CLIP).overflow_hidden().border(BW).border_color(t.line).bg(t.black).child(drawn(image, false, R_CLIP)),
            )
        };
        h().w_full().gap(px(8.)).items_start().child(one("Before", before)).child(one("Now", after)).into_any_element()
    }

    fn version(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let info = self.versions[i].clone();
        let to = Cursor::Version(info.id);
        let on = self.cursor == Some(to);
        let name = version_name(&info, &ai_state::built_in(cx));
        let when = acts::when(info.time);
        let head = h()
            .w_full()
            .h(s.h_row)
            .gap(px(8.))
            .child(div().flex_1().min_w_0().truncate().child(name.clone()))
            .child(s.label.number().on(div()).flex_none().text_color(if on { t.dim } else { t.faint }).child(when.clone()));
        let row = self.row_box(nth("since-version", info.id), to, format!("{name}, {when}").into(), window, cx).child(head);
        let Some(k) = self.kept.as_ref().filter(|k| on && k.id == info.id) else { return row.into_any_element() };
        let (film, places) = (k.film.clone(), k.differs.len());
        let a = app(cx).read(cx);
        let (project, sequence) = (a.project.clone(), a.project.active_sequence);
        let frame = transport(cx).read(cx).frame;
        let (two, says, off): (Option<AnyElement>, SharedString, Option<SharedString>) = match film {
            Old::There(f) => {
                let says = match places {
                    0 => "The film is the same now.".to_string(),
                    n => format!("The film is another one now in {}. The map shows where.", model::some(n, "place")),
                };
                let two = f.sequence(sequence).is_some().then(|| self.pair(OLD + info.id, Some((f, frame)), &project, sequence, frame, window, cx));
                (two, says.into(), (places == 0).then(|| "The film is the same now".into()))
            }
            Old::Gone(why) => (None, why.clone(), Some(why)),
            _ => (None, "Reading the version.".into(), Some("It is being read".into())),
        };
        let other = info.job.filter(|j| Some(*j) != self.job && self.changes.as_ref().is_none_or(|c| c.version != Some(info.id))).filter(|j| {
            let session = &app(cx).read(cx).session;
            session.since(*j).is_some_and(|x| x.version == Some(info.id) && !x.changes.is_empty())
        });
        let id = info.id;
        row.child(
            v().w_full().pt(px(2.)).pb(px(10.)).gap(px(10.)).children(two).child(div().w_full().text_color(t.dim).child(says)).child(
                h().gap(px(8.))
                    .child(button("since-go-back", "Go back to it").off(off).tip("The film becomes as it was. Ctrl Z takes that back").on_click(cx.listener(move |c, _, _, cx| acts::go_back(c, id, cx))))
                    .children(other.map(|job| button("since-other", "Show what changed").on_click(cx.listener(move |c, _, _, cx| c.show(Some(job), cx))))),
            ),
        )
        .into_any_element()
    }

    /// The name of what plays, over the lower edge of the picture.
    fn over_picture(&self, cx: &gpui::App) -> Option<impl IntoElement + use<>> {
        let c = self.changes.as_ref().filter(|_| self.play.is_some())?;
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let text = c.label(app(cx).read(cx).sequence(), transport(cx).read(cx).frame);
        let label = s.label.on(h()).h(s.h_cap).px(px(8.)).rounded(R_CLIP).bg(t.pop).text_color(t.text).truncate().child(SharedString::from(text));
        Some(h().absolute().left(px(8.)).right(px(8.)).top(-(s.h_transport + s.h_cap + px(8.))).child(label))
    }

    fn top(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let col = v().flex_none().w_full().pt(s.gap_side).gap(px(4.));
        let Some(c) = &self.changes else {
            let words = if app(cx).read(cx).session.control_view().agents.is_empty() { "No AI has changed this film since it was opened." } else { "An AI holds a part of the film and has changed nothing yet." };
            return col.child(s.title.on(div()).child("Since")).child(div().text_color(t.dim).child(words)).when(self.versions.is_empty(), |d| {
                d.child(h().pt(px(12.)).child(button("since-hand", format!("Hand to {}", ai_state::built_in(cx))).command("ai.hand")))
            });
        };
        let q = app(cx).read(cx).sequence().clone();
        let frames: i64 = c.play(&q).iter().map(|(a, b)| b - a).sum();
        let length = crate::names::length_name(q.settings.rate.seconds(frames));
        let playing = self.play.is_some();
        let key = command_key("since.play", cx);
        let quiet = |text: SharedString| s.body.number().on(div()).text_color(t.on_solid2).child(text);
        let facts = h().flex_1().min_w_0().gap(px(8.)).children((!playing).then(|| quiet(length.into()))).child(spacer()).children(key.map(quiet));
        let play = button("since-play", if playing { "Stop" } else { "Play what changed" })
            .primary()
            .large()
            .wide()
            .align_start()
            .icon(if playing { "stop" } else { "play" })
            .command("since.play")
            .off(self.no_play(cx))
            .tip("Two seconds before and after each change play with it")
            .trailing(facts);
        col.child(s.title.on(div()).child(SharedString::from(format!("Since {}", c.from))))
            .child(div().w_full().text_color(t.dim).child(SharedString::from(c.sentence(&q))))
            .child(div().w_full().pt(px(12.)).pb(px(8.)).child(play))
    }
}

/// "Before Claude". The person names a version of their own, or leaves it to the program.
pub fn version_name(v: &VersionInfo, built_in: &str) -> SharedString {
    match v.job {
        Some(_) => format!("Before {}", live::shown_name(&v.who, built_in)).into(),
        None if v.name.trim().is_empty() => "Kept by you".into(),
        None => v.name.clone().into(),
    }
}

impl Render for Column {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // How high the open row is, is known once it was drawn. Then all of it comes into sight.
        if std::mem::take(&mut self.measure) {
            let me = cx.entity().downgrade();
            window.on_next_frame(move |_, cx| {
                _ = me.update(cx, |c, cx| {
                    c.reveal();
                    cx.notify();
                })
            });
        }
        self.shots.update(cx, |s, _| s.begin());
        let me = cx.entity();
        let body = list(self.list.clone(), move |i, window, cx| me.update(cx, |c, cx| c.item(i, window, cx)));
        v().id("since")
            .role(gpui::Role::List)
            .aria_label("What changed")
            .relative()
            .size_full()
            .track_focus(&self.focus.clone().tab_index(0).tab_stop(true))
            .key_context(format!("{} {GRID}", place::SINCE).as_str())
            .on_action(cx.listener(|c, m: &GridMove, _, cx| c.step(m.0 + m.1, cx)))
            .on_action(cx.listener(|c, _: &GridOpen, _, cx| match c.at() {
                Some(Cursor::Change(_)) => acts::keep(c, cx),
                Some(Cursor::Version(id)) => acts::go_back(c, id, cx),
                None => {}
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(|c, _, window, cx| window.focus(&c.focus, cx)))
            .child(self.top(cx))
            // The rows reach eight pixels over both edges, so that their words stand under the title.
            .child(div().flex_1().min_h_0().mx(px(-12.)).pt(px(12.)).child(body.size_full()))
            .children(self.over_picture(cx))
    }
}
