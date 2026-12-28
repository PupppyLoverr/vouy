//! Names and notes that are typed where they stand.

use gpui::{App, AppContext, Context, Entity, FocusHandle, Global, Subscription, Window};
use vv_core::edit::{Command, ScenePatch};
use vv_core::Id;
use vv_core::model::Project;
use vv_core::papers::{How, Said, SceneCardPatch, ShotPatch};

use crate::forms;
use crate::names::length_name;
use crate::papers::{self, seconds_of, write_card, write_shot};
use crate::state::app;
use crate::ui::{InputEvent, TextInput, Tone, toast};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Scene(Id),
    Chapter(Id),
    Note(Id),
    /// A field of a scene card.
    Card(Id, Part),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Name,
    Purpose,
    Length,
    Words(usize),
    NewWords(How),
    Shot(Id),
    NewShot,
}

impl What {
    pub fn text(self, p: &Project) -> Option<String> {
        let s = p.active();
        match self {
            What::Scene(id) => s.scene(id).map(|x| x.name.clone()),
            What::Chapter(id) => s.chapter(id).map(|c| c.name.clone()),
            What::Note(id) => s.scene(id).map(|x| x.note.clone()),
            What::Card(id, part) => {
                let c = papers::of(p)?.scene(id)?;
                match part {
                    Part::Name => Some(c.name.clone()),
                    Part::Purpose => Some(c.purpose.clone()),
                    Part::Length => Some(length_name(c.seconds)),
                    Part::Words(i) => c.words.get(i).map(|w| w.text.clone()),
                    Part::Shot(id) => c.shots.iter().find(|s| s.id == id).map(|s| s.text.clone()),
                    Part::NewWords(_) | Part::NewShot => Some(String::new()),
                }
            }
        }
    }

    /// Where the text that was opened stands now. Another hand may have moved or removed a line of the words since.
    pub fn found(self, p: &Project, was: &str) -> What {
        let What::Card(id, Part::Words(i)) = self else { return self };
        let Some(c) = papers::of(p).and_then(|x| x.scene(id)) else { return self };
        if c.words.get(i).is_some_and(|w| w.text == was) {
            return self;
        }
        What::Card(id, c.words.iter().position(|w| w.text == was).map_or(Part::NewWords(How::Narration), Part::Words))
    }

    /// The name of the undo step, and the edit.
    fn edit(self, p: &Project, text: String) -> Option<(&'static str, Command)> {
        Some(match self {
            What::Scene(id) => ("Rename a scene", Command::UpdateScene { id, patch: ScenePatch { name: Some(text), ..Default::default() } }),
            What::Chapter(id) => ("Rename a chapter", Command::UpdateChapter { id, name: text }),
            What::Note(id) => ("Change the note of a scene", Command::UpdateScene { id, patch: ScenePatch { note: Some(text), ..Default::default() } }),
            What::Card(id, part) => {
                let card = SceneCardPatch { id, ..Default::default() };
                let words = |change: &dyn Fn(&mut Vec<Said>)| {
                    let mut all = papers::of(p)?.scene(id)?.words.clone();
                    change(&mut all);
                    Some(write_card(SceneCardPatch { id, words: Some(all), ..Default::default() }))
                };
                match part {
                    Part::Name => ("Rename a scene card", write_card(SceneCardPatch { name: Some(text), ..card })),
                    Part::Purpose => ("Change what a scene is for", write_card(SceneCardPatch { purpose: Some(text), ..card })),
                    Part::Length => ("Change the length of a planned scene", write_card(SceneCardPatch { seconds: Some(seconds_of(&text)?), ..card })),
                    Part::Words(i) if text.is_empty() => ("Remove words of a scene", words(&|all| _ = all.remove(i))?),
                    Part::Words(i) => ("Change the words of a scene", words(&|all| all[i].text = text.clone())?),
                    Part::NewWords(how) => ("Add words to a scene", words(&|all| all.push(Said { text: text.clone(), how, ..Default::default() }))?),
                    Part::Shot(id) => ("Change a shot", write_shot(ShotPatch { id, text: Some(text), ..Default::default() })),
                    Part::NewShot => ("Add a shot", write_shot(ShotPatch { card: Some(id), text: Some(text), ..Default::default() })),
                }
            }
        })
    }

    fn can_be_empty(self) -> bool {
        matches!(self, What::Note(_) | What::Card(_, Part::Purpose | Part::Words(_) | Part::Shot(_)))
    }

    /// A name that is left empty stays as it was. A note can be emptied.
    pub fn change(self, p: &Project, text: String) -> Option<(&'static str, Command)> {
        let text = text.trim().to_string();
        let was = self.text(p)?;
        let kept = text == was || text.is_empty() && !self.can_be_empty();
        if kept { None } else { self.edit(p, text) }
    }

    /// What an empty field says, and how many rows it has at most: 1 for a field of one line.
    fn field(self) -> (&'static str, usize) {
        match self {
            What::Scene(_) | What::Chapter(_) | What::Card(_, Part::Name) => ("Name", 1),
            What::Note(_) => ("What this scene is about", 3),
            What::Card(_, Part::Purpose) => ("What this scene is for", 4),
            What::Card(_, Part::Length) => ("Such as 45 or 1:20", 1),
            What::Card(_, Part::Words(_) | Part::NewWords(How::Narration | How::Dialogue)) => ("What the voice says", 7),
            What::Card(_, Part::NewWords(How::OnScreen)) => ("What stands on the screen", 3),
            What::Card(_, Part::Shot(_) | Part::NewShot) => ("What this shot shows", 4),
        }
    }
}

/// What is being typed now. The map and the column show the field at its place.
#[derive(Default)]
pub struct Typing {
    now: Option<(What, Entity<TextInput>, [Subscription; 2])>,
    /// The text when the field was opened.
    was: String,
}

struct Shared(Entity<Typing>);

impl Global for Shared {}

pub fn typing(cx: &mut App) -> Entity<Typing> {
    if let Some(s) = cx.try_global::<Shared>() {
        return s.0.clone();
    }
    let new = cx.new(|_| Typing::default());
    cx.set_global(Shared(new.clone()));
    new
}

impl Typing {
    pub fn field(&self, what: What) -> Option<Entity<TextInput>> {
        self.now.as_ref().filter(|n| n.0 == what).map(|n| n.1.clone())
    }

    pub fn what(&self) -> Option<What> {
        self.now.as_ref().map(|n| n.0)
    }

    fn keep(&mut self, text: String, cx: &mut Context<Self>) {
        let Some((what, ..)) = self.now.take() else { return };
        cx.notify();
        if text.trim() == self.was.trim() {
            return;
        }
        if matches!(what, What::Card(_, Part::Length)) && !text.trim().is_empty() && seconds_of(&text).is_none() {
            return toast(Tone::Warn, "The length stays as it was. Write it such as 45 or 1:20.", cx);
        }
        let a = app(cx);
        let p = a.read(cx).project.clone();
        if let Some((label, command)) = what.found(&p, &self.was).change(&p, text) {
            a.update(cx, |s, cx| _ = s.edit_all(label, vec![command], cx));
        }
    }
}

/// Opens the field for a name or a note, with the text selected. `back` gets the keyboard afterwards.
pub fn start(what: What, back: FocusHandle, window: &mut Window, cx: &mut App) {
    let Some(text) = what.text(&app(cx).read(cx).project) else { return };
    typing(cx).update(cx, |t, cx| {
        // One field at a time: what stands in the last one is kept.
        if let Some(text) = t.now.as_ref().map(|n| n.1.read(cx).text().to_string()) {
            t.keep(text, cx);
        }
        t.was = text.clone();
        let (says, rows) = what.field();
        let input = cx.new(|cx| {
            let i = TextInput::new(says, cx).with_text(text);
            if rows > 1 { i.multiline().submit_on_enter().rows(rows) } else { i }
        });
        let events = cx.subscribe_in(&input, window, move |t, _, e: &InputEvent, window, cx| match e {
            InputEvent::Submit(text) => {
                t.keep(text.clone(), cx);
                window.focus(&back, cx);
            }
            InputEvent::Cancel => {
                t.now = None;
                window.focus(&back, cx);
                cx.notify();
            }
            InputEvent::Changed => {}
        });
        let handle = gpui::Focusable::focus_handle(input.read(cx), cx);
        let left = cx.on_blur(&handle, window, |t, _, cx| {
            if let Some(text) = t.now.as_ref().map(|n| n.1.read(cx).text().to_string()) {
                t.keep(text, cx);
            }
        });
        input.update(cx, |i, cx| i.focus_all(window, cx));
        t.now = Some((what, input, [events, left]));
        cx.notify();
    });
}

/// The same from the menu or the field "Do or find anything" while the map is not there.
pub fn ask(what: What, window: &mut Window, cx: &mut App) {
    let Some(text) = what.text(&app(cx).read(cx).project) else { return };
    let title = if matches!(what, What::Chapter(_)) { "Rename the chapter" } else { "Rename the scene" };
    forms::ask(title, "Name", &text, "Rename", window, cx, move |name, _, cx| {
        let a = app(cx);
        if let Some((label, command)) = what.change(&a.read(cx).project, name) {
            a.update(cx, |s, cx| _ = s.edit_all(label, vec![command], cx));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cells::tests::film;

    #[test]
    fn an_empty_name_keeps_the_old_one_and_an_empty_note_goes() {
        let mut s = film(&[(Some(1), 0, 100)]);
        let mut p = Project::new("Test");
        let id = s.scenes[0].id;
        s.scenes[0].note = "Old".into();
        let name = s.scenes[0].name.clone();
        s.id = p.active_sequence;
        p.sequences = vec![std::sync::Arc::new(s)];
        assert!(What::Scene(id).change(&p, " ".into()).is_none());
        assert!(What::Scene(id).change(&p, name).is_none());
        assert!(matches!(What::Scene(id).change(&p, " Osprey ".into()), Some((_, Command::UpdateScene { patch, .. })) if patch.name.as_deref() == Some("Osprey")));
        assert!(matches!(What::Note(id).change(&p, "".into()), Some((_, Command::UpdateScene { patch, .. })) if patch.note.as_deref() == Some("")));
        assert!(matches!(What::Chapter(1).change(&p, "Wing".into()), Some((_, Command::UpdateChapter { .. }))));
        assert!(What::Scene(999).change(&p, "Gone".into()).is_none());
    }
}
