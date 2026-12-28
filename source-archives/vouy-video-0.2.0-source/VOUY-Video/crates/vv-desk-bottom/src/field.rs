//! The field "Do or find anything" in the middle of the bottom line, with the list that opens over it (`docs/design.md`,
//! 4.5).

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{Anchor, App, Bounds, Context, Entity, FocusHandle, Focusable, Global, IntoElement, MouseButton, Pixels, Render, SharedString, WeakEntity, Window, anchored, deferred, div, point, prelude::*, px};
use vv_core::{Command, Id, Project};
use vv_engine::moments::{Finder, Moment};

use crate::find::{self, Act, Group, Index, Known, Pick, Places, ROWS, Row};
use crate::read::Use;
use crate::registry;
use crate::state::{AppEvent, Page, Selection, app, transport};
use crate::theme::{BW, R_POP, Sizes, Theme};
use crate::ui::{
    InputEvent, PickDown, PickEnter, PickUp, Shown, TextInput, Tone, chip, field, h, key_cap, lift_messages, list_row, measure, nth, stale_message, toast, v,
};
use crate::{ai_state, asks, commands, keymap, prefs, window};

/// The name of the note with the commands that were used last. Version 0.1.0 wrote it too.
const LATELY: &str = "palette";
/// Between the list and the field.
const APART: f32 = 8.;
/// The padding of the list.
const PAD: f32 = 4.;
/// The height of a label line over a group.
const LABEL: f32 = 24.;

/// Moments are asked for from this many letters on.
const LETTERS: usize = 2;

/// Who takes the words of the field in the place of the built-in AI.
type Send = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// One thing that the words are about, such as a change of an AI.
struct About {
    chip: SharedString,
    send: Send,
}

struct Current(WeakEntity<FindField>);

impl Global for Current {}

pub struct FindField {
    input: Entity<TextInput>,
    mode: Use,
    /// The sequence and the frame that a note is written for.
    place: Option<(Id, i64)>,
    about: Option<About>,
    rows: Vec<Row>,
    /// The chosen row. None in an empty field until the person goes to one, so that Enter there does nothing by surprise.
    at: Option<usize>,
    index: Option<(Arc<Project>, Index)>,
    /// What had the keyboard before the field.
    back: Option<FocusHandle>,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    chip_at: Rc<Cell<Bounds<Pixels>>>,
    open: bool,
    /// The words of a request that waits for a model stay when the caret leaves.
    waits: bool,
}

fn current(cx: &App) -> Option<Entity<FindField>> {
    cx.try_global::<Current>()?.0.upgrade()
}

/// Puts the caret into the field. In the full picture there is no field, so that ends first.
fn start(mode: Use, window: &mut Window, cx: &mut App) {
    if app(cx).read(cx).cinema {
        window::toggle_cinema(window, cx);
    }
    if let Some(f) = current(cx) {
        f.update(cx, |f, cx| f.start(mode, window, cx));
    }
}

pub fn open(window: &mut Window, cx: &mut App) {
    start(Use::Find, window, cx);
}

pub fn ask(window: &mut Window, cx: &mut App) {
    start(Use::Ask, window, cx);
}

pub fn note(window: &mut Window, cx: &mut App) {
    start(Use::Note, window, cx);
}

pub fn about((chip, words): (SharedString, SharedString), send: Send, window: &mut Window, cx: &mut App) {
    start(Use::Ask, window, cx);
    let Some(f) = current(cx) else { return };
    f.update(cx, |f, cx| {
        f.input.update(cx, |i, cx| {
            i.clear(cx);
            i.set_placeholder(words, cx);
        });
        f.about = Some(About { chip, send });
        f.search(true, cx);
    });
}

impl FindField {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextInput::new("Do or find anything", cx));
        let me = cx.weak_entity();
        input.update(cx, |i, _| {
            i.set_search(true);
            i.on_backspace_empty(move |_, cx| _ = me.update(cx, |f, cx| f.turn(Use::Find, cx)));
        });
        cx.subscribe_in(&input, window, |f: &mut Self, _, e: &InputEvent, window, cx| match e {
            InputEvent::Changed => f.search(true, cx),
            InputEvent::Cancel => f.leave(window, cx),
            InputEvent::Submit(_) => {}
        })
        .detach();
        let focus = input.focus_handle(cx);
        cx.on_focus(&focus, window, |f: &mut Self, _, cx| {
            stale_message(cx);
            f.open = true;
            f.search(true, cx);
        })
        .detach();
        // An open list follows the film.
        let state = app(cx);
        cx.subscribe(&state, |f: &mut Self, _, e: &AppEvent, cx| {
            if f.open && matches!(e, AppEvent::Changed { .. } | AppEvent::Opened | AppEvent::Media(_)) {
                f.search(false, cx);
            }
            if matches!(e, AppEvent::Opened) {
                crate::files::tell_missing(cx);
                f.index = None;
                f.listen(cx);
            }
        })
        .detach();
        cx.set_global(Current(cx.weak_entity()));
        let f = Self { input, mode: Use::Find, place: None, about: None, rows: vec![], at: None, index: None, back: None, bounds: Rc::default(), chip_at: Rc::default(), open: false, waits: false };
        f.listen(cx);
        f
    }

    /// Begins to read the footage, so that the first search for a moment has its words.
    fn listen(&self, cx: &App) {
        Finder::of(&app(cx).read(cx).session);
    }

    /// What the field is used for while it has the caret.
    pub fn used(&self, window: &Window, cx: &App) -> Option<Use> {
        self.input.focus_handle(cx).is_focused(window).then_some(self.mode)
    }

    /// Remembers what has the keyboard, so that it gets it back.
    pub fn watch(&mut self, window: &Window, cx: &App) {
        let now = window.focused(cx);
        if now.as_ref().is_some_and(|f| *f != self.input.focus_handle(cx)) {
            self.back = now;
        }
    }

    fn turn(&mut self, mode: Use, cx: &mut Context<Self>) {
        let changed = self.mode != mode;
        self.mode = mode;
        self.about = None;
        self.place = (mode == Use::Note).then(|| {
            let s = app(cx).read(cx);
            (s.project.active_sequence, transport(cx).read(cx).frame)
        });
        let ai = ai_state::built_in(cx);
        let words: SharedString = match mode {
            Use::Find => "Do or find anything".into(),
            Use::Ask if app(cx).read(cx).sequence().duration() == 0 => "Say what the film is about".into(),
            Use::Ask => format!("Ask {ai} for something").into(),
            Use::Note => match self.reader(cx) {
                Some(who) => format!("Write to {who} about this frame").into(),
                None => "Write a note at this frame".into(),
            },
        };
        self.input.update(cx, |i, cx| i.set_placeholder(words, cx));
        if changed && self.open {
            self.search(true, cx);
        }
        cx.notify();
    }

    fn start(&mut self, mode: Use, window: &mut Window, cx: &mut Context<Self>) {
        self.watch(window, cx);
        let had = self.mode;
        // Another use begins with an empty field. The same one takes up the text that is there.
        if had != mode {
            self.input.update(cx, |i, cx| i.clear(cx));
        }
        self.turn(mode, cx);
        self.input.update(cx, |i, cx| i.focus_all(window, cx));
        self.open = true;
        self.search(true, cx);
    }

    /// The caret has left. A request or a note that was begun stays, with what it is about. What was only searched goes,
    /// unless the words wait for a model.
    fn close(&mut self, cx: &mut Context<Self>) {
        self.open = false;
        if self.mode == Use::Find && !std::mem::take(&mut self.waits) {
            self.input.update(cx, |i, cx| i.clear(cx));
        }
        if self.input.read(cx).is_empty() {
            self.turn(Use::Find, cx);
        }
        lift_messages(px(0.), cx);
        cx.notify();
    }

    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close(cx);
        match self.back.take() {
            Some(f) => window.focus(&f, cx),
            None => window.blur(cx),
        }
    }

    /// Finds the rows for the text. A new text begins at the first row, a change of the film keeps the chosen one.
    fn search(&mut self, fresh: bool, cx: &mut Context<Self>) {
        let query = self.input.read(cx).text().trim().to_string();
        let chosen = self.at.and_then(|i| self.rows.get(i)).map(|r| r.act.clone()).filter(|_| !fresh);
        self.rows = match self.mode {
            Use::Note => vec![],
            Use::Ask if query.is_empty() => vec![],
            Use::Ask => {
                let name = if self.about.is_some() { format!("Ask: {query}") } else { format!("Ask {}: {query}", ai_state::built_in(cx)) };
                vec![Row { group: Group::Ask, name: name.into(), fact: "".into(), act: Act::Ask }]
            }
            Use::Find => self.found(&query, cx),
        };
        self.at = chosen.and_then(|a| self.rows.iter().position(|r| r.act == a)).or((!query.is_empty() && !self.rows.is_empty()).then_some(0));
        let tall = self.height(Sizes::get(cx));
        lift_messages(if self.open && tall > 0. { px(tall + APART - 8.) } else { px(0.) }, cx);
        cx.notify();
    }

    fn found(&mut self, query: &str, cx: &mut Context<Self>) -> Vec<Row> {
        let known: Vec<Known> = commands::all(cx)
            .iter()
            .filter(|c| c.id != "view.palette")
            .map(|c| Known { id: c.id, name: c.name, group: c.group, also: commands::also(c.id), possible: commands::works(c.id, cx) })
            .collect();
        let lately: Vec<String> = prefs::get(cx).note(LATELY).unwrap_or_default();
        let s = app(cx).read(cx);
        let (project, session, editor) = (s.project.clone(), s.session.clone(), s.page == Page::Editor);
        let empty = editor && s.sequence().duration() == 0;
        if query.is_empty() {
            return find::before(if empty { begin(cx) } else { vec![] }, &known, &lately);
        }
        if !editor {
            self.index = Some((project.clone(), Index::default()));
        } else if self.index.as_ref().is_none_or(|i| !Arc::ptr_eq(&i.0, &project)) {
            self.index = Some((project.clone(), Index::of(&project)));
        }
        let moments: Vec<Moment> = if editor && query.chars().count() >= LETTERS { session.moments(query, ROWS / 2).moments } else { vec![] };
        let pages: Vec<(&'static str, &'static str)> = PAGES.into_iter().chain(registry::settings_pages(cx).iter().map(|p| (p.id, p.name))).collect();
        // Before a film is open there is no clip to use them on.
        let named: Vec<_> = if editor { registry::finds(cx).iter().enumerate().flat_map(|(i, f)| (f.all)(cx).into_iter().map(move |n| (i, n))).collect() } else { vec![] };
        let index = &self.index.as_ref().expect("made above").1;
        let places =
            Places { known: &known, named: &named, lately: &lately, project: &project, index, moments: &moments, settings: registry::settings(cx), pages: &pages };
        let ai = ai_state::built_in(cx);
        let mut rows = find::find(query, &ai, &places);
        // The first row gets the scene at the playhead then.
        if !rows.is_empty() && asks::control::less_than_film(cx) && asks::assistant::connected(cx) {
            rows.push(Row { group: Group::Ask, name: format!("Ask {ai} about the whole film: {query}").into(), fact: "".into(), act: Act::AskFilm });
        }
        rows
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let n = self.rows.len() as isize;
        if n > 0 {
            self.at = Some(self.at.map_or(if by > 0 { 0 } else { n - 1 }, |i| (i as isize + by).rem_euclid(n)) as usize);
            cx.notify();
        }
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode == Use::Note {
            return self.pin(window, cx);
        }
        if let Some(i) = self.at {
            self.act(i, window, cx);
        }
    }

    /// Empties the field and gives the keyboard back.
    fn done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |i, cx| i.clear(cx));
        self.turn(Use::Find, cx);
        self.leave(window, cx);
    }

    fn pin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).text().trim().to_string();
        let Some((sequence, frame)) = self.place.filter(|_| !text.is_empty()) else { return };
        let state = app(cx);
        let pinned = state.update(cx, |s, cx| s.edit(Command::AddNote { sequence, frame, text, by: String::new() }, cx)).is_some();
        if pinned {
            let at = self.timecode(sequence, frame, cx);
            let read = self.reader(cx).map(|who| format!(" {who} reads it at its next step.")).unwrap_or_default();
            toast(Tone::Good, format!("The note stands at {at}.{read}"), cx);
            self.done(window, cx);
        }
    }

    /// The AI in whose part the note stands. It reads the note, and every other note is the person's own.
    fn reader(&self, cx: &App) -> Option<String> {
        let (_, frame) = self.place?;
        ai_state::current(cx).holder_at(app(cx).read(cx).sequence(), frame).map(|a| a.name.clone())
    }

    fn timecode(&self, sequence: Id, frame: i64, cx: &App) -> String {
        app(cx).read(cx).project.sequence(sequence).map(|s| s.settings.rate.timecode(frame)).unwrap_or_default()
    }

    fn act(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(act) = self.rows.get(i).map(|r| r.act.clone()) else { return };
        match act {
            Act::Write => return self.turn(Use::Ask, cx),
            Act::Ask => return self.send(window, cx),
            Act::AskFilm => {
                asks::control::ask_film(cx);
                return self.send(window, cx);
            }
            Act::Run(id) => {
                let lately = find::remember(prefs::get(cx).note(LATELY).unwrap_or_default(), id);
                prefs::set(cx, |p| p.remember(LATELY, &lately));
            }
            _ => {}
        }
        self.done(window, cx);
        // After the keyboard is back where it was, so that a command that takes it keeps it.
        window.defer(cx, move |window, cx| run(act, window, cx));
    }

    /// Sends the text to the built-in AI. Without a connection it stays here, and the settings open where one is made.
    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).text().trim().to_string();
        if text.is_empty() {
            return;
        }
        if let Some(send) = self.about.as_ref().map(|a| a.send.clone()) {
            self.done(window, cx);
            return window.defer(cx, move |window, cx| send(text, window, cx));
        }
        if !asks::assistant::connected(cx) {
            self.waits = true;
            self.leave(window, cx);
            window.defer(cx, |window, cx| {
                commands::run("connections.model", window, cx);
                toast(Tone::Info, "Connect a model first. Your words wait in the field.", cx);
            });
            return;
        }
        let selection = self.mode == Use::Ask;
        let me = cx.weak_entity();
        window.defer(cx, move |window, cx| {
            // The words stay in the field when the request did not begin.
            if asks::assistant::send(text, selection, window, cx) {
                _ = me.update(cx, |f, cx| f.done(window, cx));
            }
        });
    }

    /// How high the list is.
    fn height(&self, s: &Sizes) -> f32 {
        if self.rows.is_empty() {
            return 0.;
        }
        let labels = (0..self.rows.len()).filter(|&i| self.label(i).is_some()).count();
        self.rows.len() as f32 * f32::from(s.h_row) + labels as f32 * LABEL + 2. * PAD
    }

    /// The label line before a row, where a group begins.
    fn label(&self, i: usize) -> Option<&'static str> {
        let group = self.rows[i].group;
        (i == 0 || self.rows[i - 1].group != group).then(|| group.label()).flatten()
    }

    fn chip(&self, cx: &App) -> Option<String> {
        match self.mode {
            Use::Find => None,
            Use::Note => self.place.map(|(s, f)| format!("Note at {}", self.timecode(s, f, cx))),
            Use::Ask if self.about.is_some() => self.about.as_ref().map(|a| a.chip.to_string()),
            // What the AI gets for this request.
            Use::Ask => asks::control::goes_to(true, cx).map(|part| format!("To {}: {part}", ai_state::built_in(cx))),
        }
    }

    fn list(&self, window: &Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        if !self.open || self.rows.is_empty() || !self.input.focus_handle(cx).is_focused(window) {
            return None;
        }
        let me = cx.weak_entity();
        let connected = self.about.is_some() || self.rows.iter().any(|r| r.act == Act::Ask) && asks::assistant::connected(cx);
        let rows: Vec<_> = self
            .rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let command = match r.act {
                    Act::Run(id) => Some(id),
                    _ => None,
                };
                let why = command.and_then(|id| commands::why(id, cx));
                let fact = match r.act {
                    Act::Ask | Act::AskFilm if !connected => "No model is connected".into(),
                    // In the other use the chip says it.
                    Act::Ask if self.mode == Use::Find => asks::control::goes_to(false, cx).map_or(r.fact.clone(), |part| format!("It gets {part}").into()),
                    _ => r.fact.clone(),
                };
                // Only a time alone is written in the letters of numbers.
                let time = fact.chars().all(|c| c.is_ascii_digit() || c == ':');
                let (go, over) = (me.clone(), me.clone());
                // A row that is off says why without a pointer over it: here the keys choose.
                let reason = why.clone().map(|w| s.label.on(h()).absolute().top_0().bottom_0().right(px(8.)).w(gpui::relative(0.52)).justify_end().text_color(t.dim).child(div().min_w_0().truncate().child(w)));
                let row = list_row(nth("found", i as u64), r.name.clone())
                    .off(why)
                    .shown(if Some(i) == self.at { Shown::Hover } else { Shown::Rest })
                    .when(!fact.is_empty() && time, |d| d.fact(fact.clone()))
                    .when(!time, |d| d.trailing(s.label.on(div()).flex_none().text_color(t.dim).child(fact)))
                    .when_some(command.and_then(|id| keymap::label(id, cx)).filter(|_| command.is_some_and(|id| commands::works(id, cx))), |d, k| d.trailing(key_cap(k, cx)))
                    // The name ends where the reason begins.
                    .when(reason.is_some(), |d| d.trailing(div().flex_none().w(gpui::relative(0.5))))
                    .on_click(move |_, window, cx| _ = go.update(cx, |f, cx| f.act(i, window, cx)));
                let label = self.label(i).map(|l| s.label.on(h()).h(px(LABEL)).px(px(8.)).text_color(t.dim).child(l));
                v().children(label).child(div().id(nth("found-over", i as u64)).relative().child(row).children(reason).on_mouse_move(move |_, _, cx| {
                    _ = over.update(cx, |f, cx| {
                        if f.at != Some(i) && i < f.rows.len() {
                            f.at = Some(i);
                            cx.notify();
                        }
                    })
                }))
            })
            .collect();
        let surface = v()
            .w(s.w_field)
            .p(px(PAD))
            .rounded(R_POP)
            .bg(t.pop)
            .border(BW)
            .border_color(t.line2)
            .shadow(t.shadow_pop.boxes())
            .occlude()
            // A press here must not take the caret out of the field.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .children(rows);
        Some(deferred(anchored().attach(self.bounds.get(), Anchor::TopLeft).anchor(Anchor::BottomLeft).offset(point(px(0.), px(-APART))).child(surface)).with_priority(9))
    }
}

/// The pages of the settings that belong to no region.
const PAGES: [(&str, &str); 6] =
    [("shortcuts", "Keys"), ("look", "Look and size"), ("editing", "Editing"), ("sound", "Sound output"), ("storage", "Storage"), ("about", "About")];

/// The three ways to begin in an empty film (8.1).
fn begin(cx: &App) -> Vec<Row> {
    let row = |name: String, act: Act| Row { group: Group::Begin, name: name.into(), fact: "".into(), act };
    let ai = ai_state::built_in(cx);
    // Until a film can be handed over, its description goes to the built-in AI from this field.
    let hand = if commands::works("ai.hand", cx) { Act::Run("ai.hand") } else { Act::Write };
    vec![
        row("Record a voice".into(), Act::Run("sound.record")),
        row(format!("Say what the film is about and hand it to {ai}"), hand),
        row("Open a finished film and look inside".into(), Act::Run("file.open")),
    ]
}

/// Does what a row says, after the field has given the keyboard back.
fn run(act: Act, window: &mut Window, cx: &mut App) {
    match act {
        Act::Run(id) => commands::run(id, window, cx),
        Act::Use(region, id) => {
            if let Some(f) = registry::finds(cx).get(region) {
                (f.run)(&id, window, cx);
            }
        }
        Act::Page(page) => asks::settings::open(Some(page), window, cx),
        Act::File(id) => show_file(id, cx),
        Act::Open(id) => app(cx).update(cx, |s, cx| s.open_sequence(id, cx)),
        Act::Part { media, from, to } => {
            if !asks::trying::part(media, from, to, window, cx) {
                show_file(media, cx);
            }
        }
        Act::Go { sequence, frame, pick } => {
            app(cx).update(cx, |s, cx| {
                s.open_sequence(sequence, cx);
                match pick {
                    Pick::Clip(id) => s.set_clips(vec![id], cx),
                    Pick::Marker(id) => s.set_selection(Selection { marker: Some(id), ..Default::default() }, cx),
                    Pick::Scene(id) => s.set_selection(Selection { scene: Some(id), ..Default::default() }, cx),
                    Pick::Nothing => {}
                }
            });
            transport(cx).update(cx, |p, cx| p.seek(frame, cx));
            app(cx).update(cx, |_, cx| cx.emit(AppEvent::Reveal(frame)));
        }
        Act::Write | Act::Ask | Act::AskFilm => {}
    }
}

fn show_file(id: Id, cx: &mut App) {
    app(cx).update(cx, |s, cx| {
        s.show_list("footage", cx);
        s.select_media(vec![id], cx);
        cx.emit(AppEvent::RevealMedia(vec![id]));
    });
}

impl Render for FindField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let on = self.input.focus_handle(cx).is_focused(window);
        // The menu of the chip gives the caret back.
        if !on && (self.open || self.mode != Use::Find) && !crate::ui::blocked(cx) {
            cx.defer_in(window, |f, window, cx| {
                if (f.open || f.input.read(cx).is_empty()) && !f.input.focus_handle(cx).is_focused(window) {
                    f.close(cx);
                }
            });
        }
        let list = self.list(window, cx);
        let the_field = field(&self.input)
            .when(self.mode == Use::Find, |f| f.command("view.palette"))
            .when_some(self.chip(cx), |f, text| {
                let at = self.chip_at.clone();
                let gives = self.mode == Use::Ask && self.about.is_none() && asks::assistant::connected(cx);
                f.leading(div().id("chip").relative().flex_none().child(measure(at.clone())).child(chip(text, cx)).when(gives, |d| {
                    d.role(gpui::Role::Button)
                        .tooltip(crate::ui::tip("Change what it gets", None))
                        .on_mouse_down(MouseButton::Left, |_, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                        })
                        .on_click(move |_, window, cx| asks::control::choose_part(at.get(), window, cx))
                }))
            })
            .when(self.mode != Use::Find && on, |f| f.trailing(key_cap("Enter", cx)));
        div()
            .key_context("Picker")
            .relative()
            .w_full()
            .on_action(cx.listener(|f, _: &PickUp, _, cx| f.step(-1, cx)))
            .on_action(cx.listener(|f, _: &PickDown, _, cx| f.step(1, cx)))
            .on_action(cx.listener(|f, _: &PickEnter, window, cx| f.enter(window, cx)))
            .child(measure(self.bounds.clone()))
            .child(the_field)
            .children(list)
    }
}
