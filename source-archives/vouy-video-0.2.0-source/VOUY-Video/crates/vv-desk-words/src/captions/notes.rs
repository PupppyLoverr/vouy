//! The list Notes of the left side: markers and notes in the order of time, each with its answer (7.6).

use gpui::{AnyElement, Entity, Focusable, Subscription, App, ClickEvent, Context, IntoElement, MouseButton, MouseDownEvent, Render, SharedString, Window, div, prelude::*, px};
use vv_core::model::Sequence;
use vv_core::{Command, Id};

use crate::ai_state::{self, AiView};
use crate::shelf::{self, Desk, Flow, Measures, Shelf, Take};
use crate::names::length_name;
use crate::state::{AppEvent, Selection, app, transport};
use crate::theme::{Sizes, Theme};
use crate::ui::{InputEvent, Item, TextInput, field, Place, button, icon_button, item, list_row, open_menu, placeholder, presses, v};
use crate::{commands, files};

const LIST: &str = "notes";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Of {
    Marker(Id),
    /// A note kept in the film.
    Note(Id),
    /// One that an AI has and the film does not hold.
    Told(i64),
}

#[derive(Clone, Debug, PartialEq)]
struct Entry {
    of: Of,
    frame: i64,
    words: String,
    /// What a person wrote under the name of a marker.
    more: Option<String>,
    answer: Option<String>,
}

/// Every marker and note in the order of time.
fn entries(s: &Sequence, ai: &AiView, built_in: &str) -> Vec<Entry> {
    let markers = s.markers.iter().map(|m| {
        let (name, note) = (m.name.trim(), m.note.trim());
        let (words, more) = match (name.is_empty(), note.is_empty()) {
            (true, true) => ("Marker", None),
            (true, false) => (note, None),
            (false, true) => (name, None),
            _ => (name, Some(note.to_string())),
        };
        Entry { of: Of::Marker(m.id), frame: m.frame, words: words.into(), more, answer: None }
    });
    let mut out: Vec<Entry> = markers.collect();
    for n in &s.notes {
        let words = match n.by.as_str() {
            "user" | "" => n.text.clone(),
            "assistant" => format!("{built_in}: {}", n.text),
            by => format!("{by}: {}", n.text),
        };
        out.push(Entry { of: Of::Note(n.id), frame: n.frame, words, more: None, answer: n.answers.last().map(|a| a.text.clone()) });
    }
    for (_, n) in ai.notes() {
        if !out.iter().any(|e| e.frame == n.frame && e.words == n.text) {
            out.push(Entry { of: Of::Told(n.frame), frame: n.frame, words: n.text.clone(), more: None, answer: n.answer.clone() });
        }
    }
    out.sort_by_key(|e| e.frame);
    out
}

impl Entry {
    fn holds(&self, words: &str) -> bool {
        let has = |t: &str| t.to_lowercase().contains(words);
        words.is_empty() || has(&self.words) || self.more.as_deref().is_some_and(has) || self.answer.as_deref().is_some_and(has)
    }

    fn second(&self) -> usize {
        self.more.is_some() as usize + self.answer.is_some() as usize
    }
}

pub struct Notes {
    desk: Desk,
    all: usize,
    lines: Vec<Entry>,
    flow: Flow,
    on: Option<Of>,
    /// The note that is written in, in its place.
    writing: Option<(Id, Entity<TextInput>, Vec<Subscription>)>,
}

impl Notes {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let desk = Desk::new(Some(LIST), "Search notes", window, cx);
        cx.subscribe(&app(cx), |_, _, e: &AppEvent, cx| {
            if matches!(e, AppEvent::Changed { .. } | AppEvent::Opened) {
                cx.notify();
            }
        })
        .detach();
        Self { desk, all: 0, lines: vec![], flow: Flow::default(), on: None, writing: None }
    }

    fn prepare(&mut self, cx: &App) {
        let words = self.desk.words(cx).to_lowercase();
        let mut all = entries(app(cx).read(cx).sequence(), &ai_state::current(cx), &ai_state::built_in_first(cx));
        self.all = all.len();
        all.retain(|e| e.holds(&words));
        self.lines = all;
        let s = Sizes::get(cx);
        let f = |p: gpui::Pixels| f32::from(p);
        let m = Measures { width: self.desk.width.get(), columns: 1, gap: 0., under: 0., card: 0., head: f(s.h_row), air: 0. };
        let more = f(s.label.line) + 2.;
        self.flow = Flow::new(self.lines.iter().map(|e| {
            let open = self.writing.as_ref().is_some_and(|w| e.of == Of::Note(w.0));
            Take::Row(if open { f(s.h_field) + 4. } else { f(s.h_row) + e.second() as f32 * more })
        }), &m);
    }

    fn go(&self, i: usize, cx: &mut App) {
        let Some(e) = self.lines.get(i) else { return };
        transport(cx).update(cx, |t, cx| t.seek(e.frame, cx));
        app(cx).update(cx, |s, cx| match e.of {
            Of::Marker(id) => s.set_selection(Selection { marker: Some(id), ..Default::default() }, cx),
            _ => _ = s.clear_selection(cx),
        });
    }

    fn edit(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = self.lines.get(i) else { return };
        match e.of {
            Of::Marker(_) => {
                self.go(i, cx);
                files::edit_marker(window, cx)
            }
            Of::Note(id) => {
                let Some(text) = app(cx).read(cx).sequence().note(id).map(|n| n.text.clone()) else { return };
                let input = cx.new(|cx| TextInput::new("Note", cx).with_text(text));
                let done = cx.subscribe_in(&input, window, |n: &mut Self, _, e: &InputEvent, window, cx| {
                    match e {
                        InputEvent::Submit(_) => n.keep(cx),
                        InputEvent::Cancel => n.writing = None,
                        InputEvent::Changed => return,
                    }
                    window.focus(&n.desk.focus, cx);
                    cx.notify();
                });
                let left = cx.on_blur(&input.focus_handle(cx), window, |n, _, cx| n.keep(cx));
                input.update(cx, |i, cx| i.focus_all(window, cx));
                self.writing = Some((id, input, vec![done, left]));
                cx.notify();
            }
            Of::Told(_) => commands::complain(format!("{} has this note and it cannot be changed any more.", ai_state::built_in_first(cx)), cx),
        }
    }

    /// Keeps what was written in a note. An empty one stays as it was.
    fn keep(&mut self, cx: &mut Context<Self>) {
        let Some((id, input, _)) = self.writing.take() else { return };
        cx.notify();
        let text = input.read(cx).text().trim().to_string();
        app(cx).update(cx, |s, cx| {
            if !text.is_empty() && s.sequence().note(id).is_some_and(|n| n.text != text) {
                s.edit(Command::UpdateNote { id, frame: None, text: Some(text) }, cx);
            }
        });
    }

    fn remove(&mut self, i: usize, cx: &mut App) {
        let Some(e) = self.lines.get(i) else { return };
        let (command, label) = match e.of {
            Of::Marker(id) => (Command::RemoveMarker { id }, "Remove a marker"),
            Of::Note(id) => (Command::RemoveNote { id }, "Remove a note"),
            Of::Told(_) => return,
        };
        self.on = self.lines.get(i + 1).or(i.checked_sub(1).and_then(|k| self.lines.get(k))).map(|e| e.of);
        app(cx).update(cx, |s, cx| _ = s.edit_all(label, vec![command], cx));
    }

    fn menu(&mut self, i: usize, at: Place, window: &mut Window, cx: &mut Context<Self>) {
        let Some(of) = self.lines.get(i).map(|e| e.of) else { return };
        let told = matches!(of, Of::Told(_)).then(|| SharedString::from("The AI has this note already"));
        let (a, b, c) = (cx.entity(), cx.entity(), cx.entity());
        let items: Vec<Item> = vec![
            item("Go to its frame", move |_, cx| a.clone().update(cx, |n, cx| n.go(i, cx))).keys("Enter").into(),
            item("Change it", move |window, cx| b.clone().update(cx, |n, cx| n.edit(i, window, cx))).off(told.clone()).into(),
            Item::Line,
            item("Remove", move |_, cx| c.clone().update(cx, |n, cx| n.remove(i, cx))).keys("Del").off(told).into(),
        ];
        open_menu(at, items, window, cx);
    }

    fn line(&mut self, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let e = self.lines[i].clone();
        let time = length_name(app(cx).read(cx).sequence().settings.rate.seconds(e.frame).floor());
        if let Some((_, input, _)) = self.writing.as_ref().filter(|w| e.of == Of::Note(w.0)) {
            return div().size_full().child(field(input)).into_any_element();
        }
        let picture = if matches!(e.of, Of::Marker(_)) { "bookmark" } else { "flag" };
        let row = list_row(("note", i), e.words.clone()).icon(picture).fact(time).chosen(self.on == Some(e.of));
        let under = |text: String, color| z.label.on(div()).pl(px(22.)).pb(px(2.)).truncate().text_color(color).child(text);
        v().id(("note box", i))
            .size_full()
            .child(row)
            .children(e.more.map(|m| under(m, t.dim)))
            .children(e.answer.map(|a| under(a, t.ai)))
            .on_click(cx.listener(move |n, c: &ClickEvent, window, cx| {
                if !presses(c) {
                    return;
                }
                window.focus(&n.desk.focus, cx);
                n.choose(i, false, window, cx);
                n.go(i, cx);
                if c.click_count() == 2 {
                    n.edit(i, window, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |n, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    n.choose(i, false, window, cx);
                    n.menu(i, Place::At(e.position), window, cx)
                }),
            )
            .into_any_element()
    }
}

impl Shelf for Notes {
    fn desk(&mut self) -> &mut Desk {
        &mut self.desk
    }

    fn flow(&self) -> &Flow {
        &self.flow
    }

    fn stands(&self, i: usize) -> bool {
        i < self.lines.len()
    }

    fn name(&self, i: usize) -> String {
        self.lines.get(i).map(|e| e.words.clone()).unwrap_or_default()
    }

    fn at(&self, _: &App) -> Option<usize> {
        self.lines.iter().position(|e| Some(e.of) == self.on)
    }

    fn choose(&mut self, i: usize, _: bool, _: &mut Window, cx: &mut Context<Self>) {
        self.on = self.lines.get(i).map(|e| e.of);
        cx.notify();
    }

    fn add(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self.at(cx) {
            self.go(i, cx);
        }
    }

    fn enter_does(&self, cx: &App) -> Option<&'static str> {
        self.at(cx).map(|_| "go there")
    }

    fn space_does(&self, cx: &App) -> Option<&'static str> {
        Some(if transport(cx).read(cx).playing { "stop" } else { "play from there" })
    }

    /// Plays from the note.
    fn try_it(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let playing = transport(cx).read(cx).playing;
        if !playing && let Some(i) = self.at(cx) {
            self.go(i, cx);
        }
        transport(cx).update(cx, |t, cx| t.toggle(cx));
    }

    fn searched(&mut self, cx: &mut Context<Self>) {
        cx.notify();
    }

    fn beside_search(&mut self, _: &mut Context<Self>) -> Option<AnyElement> {
        Some(icon_button("add", "plus").command("mark.marker").into_any_element())
    }

    fn takes(&mut self, command: &'static str, _: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(i) = self.at(cx).filter(|_| matches!(command, "edit.delete" | "edit.ripple_delete")) else { return false };
        self.remove(i, cx);
        true
    }
}

impl Render for Notes {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.desk.drawn(window, cx);
        self.prepare(cx);
        shelf::say_count(LIST, self.lines.len(), cx);
        let words = self.desk.words(cx);
        let body = if self.lines.is_empty() {
            let (text, action) = if words.is_empty() {
                ("Markers and notes will be listed here, in the order of time.".to_string(), Some(button("new", "Add a marker").command("mark.marker").into_any_element()))
            } else {
                (format!("Nothing says \u{201c}{words}\u{201d}."), None)
            };
            placeholder(text, action, cx).into_any_element()
        } else {
            let made: Vec<(usize, AnyElement)> = shelf::seen(&self.flow, &self.desk.scroller, window).map(|i| (i, self.line(i, cx))).collect();
            shelf::shelf(LIST, &self.flow, &self.desk.scroller, &self.desk.width, made, cx)
        };
        shelf::frame(self, self.all, body, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_core::Project;

    #[test]
    fn notes_and_markers_stand_in_the_order_of_time_with_their_answers() {
        let mut p = Project::new("Film");
        let s = p.active_sequence;
        let mut run = |c| vv_core::ops::apply(&mut p, &c).unwrap();
        run(Command::AddNote { sequence: s, frame: 90, text: "hold this longer".into(), by: "user".into() });
        run(Command::AddMarker { sequence: s, frame: 40, name: "Chorus".into(), note: "cut on the beat".into(), color: 0, duration: 0 });
        run(Command::AddMarker { sequence: s, frame: 120, name: String::new(), note: String::new(), color: 0, duration: 0 });
        let id = p.active().notes[0].id;
        vv_core::ops::apply(&mut p, &Command::AnswerNote { id, text: "Done, 20 frames".into(), by: "assistant".into() }).unwrap();
        let all = entries(p.active(), &AiView::default(), "The AI");
        assert_eq!(all.iter().map(|e| (e.frame, e.words.as_str())).collect::<Vec<_>>(), [(40, "Chorus"), (90, "hold this longer"), (120, "Marker")]);
        assert_eq!(all[1].answer.as_deref(), Some("Done, 20 frames"));
        assert_eq!((all[0].second(), all[1].second(), all[2].second()), (1, 1, 0), "a line under the row for each");
        assert!(all[1].holds("20 frames") && !all[2].holds("frames"));
    }
}
