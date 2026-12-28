//! What can be done with scenes and chapters, apart from the pointer.

use gpui::{App, FocusHandle, SharedString, Window};
use vv_core::Id;
use vv_core::edit::{Command, ScenePatch};
use vv_core::model::{Scene, Sequence};

use crate::cells::{chosen, film_end};
use crate::moving::{beside, move_scene, said};
use crate::registry::Registry;
use crate::state::{app, transport};
use crate::typing::{self, Part, What};
use crate::ui::{Tone, toast};
use crate::{asks, commands, papers, treatment};

/// The scene under the playhead, or the one before it.
pub fn here(cx: &App) -> Option<Scene> {
    let frame = transport(cx).read(cx).frame;
    let s = app(cx).read(cx).sequence();
    chosen(s, frame).map(|i| s.scenes[i].clone())
}

fn none(cx: &App) -> bool {
    app(cx).read(cx).sequence().scenes.is_empty()
}

const NO_SCENES: &str = "This film has no scenes yet";

/// The whole-film view is open or not. This is not one of the edits, so it has no undo step.
pub fn show_film(on: bool, cx: &mut App) {
    app(cx).update(cx, |s, cx| {
        if s.frame.whole_film != on {
            s.turn_whole_film(cx);
        }
    });
}

/// Closes the whole-film view and shows a scene in the timeline from its first to its last frame.
pub fn open(scene: Id, window: &mut Window, cx: &mut App) {
    let Some((from, to)) = app(cx).read(cx).sequence().scene(scene).map(|x| (x.start as f64, x.end() as f64)) else { return };
    app(cx).update(cx, |s, cx| s.leave_tool(cx));
    asks::timeline::show(cx, from, to);
    // The timeline gets its width when it is drawn again.
    window.on_next_frame(move |window, _| window.on_next_frame(move |_, cx| asks::timeline::show(cx, from, to)));
}

pub fn seek(frame: i64, cx: &mut App) {
    let t = transport(cx);
    if t.read(cx).frame != frame {
        t.update(cx, |t, cx| t.scrub(frame, cx));
    }
}

/// Moves a scene with everything on it. One undo step.
pub fn move_to(scene: Id, to: i64, chapter: Option<Id>, cx: &mut App) {
    let a = app(cx);
    let (project, sequence) = (a.read(cx).project.clone(), a.read(cx).project.active_sequence);
    let m = match move_scene(&project, sequence, scene, to, chapter) {
        Ok(m) => m,
        Err(why) => return toast(Tone::Warn, why, cx),
    };
    if m.commands.is_empty() {
        return;
    }
    let note = said(&m);
    if a.update(cx, |s, cx| s.edit_all("Move a scene", m.commands, cx)).is_none() {
        return;
    }
    if let Some(at) = a.read(cx).sequence().scene(scene).map(|x| x.start) {
        transport(cx).update(cx, |t, cx| t.seek(at, cx));
    }
    if let Some(note) = note {
        toast(Tone::Info, note, cx);
    }
}

fn step(later: bool, cx: &mut App) {
    let Some(x) = here(cx) else { return };
    if let Some((to, chapter)) = beside(&app(cx).read(cx).sequence().scenes.clone(), x.id, later) {
        move_to(x.id, to, chapter, cx);
    }
}

fn can_step(later: bool, cx: &App) -> bool {
    here(cx).is_some_and(|x| beside(&app(cx).read(cx).sequence().scenes, x.id, later).is_some())
}

/// Scenes at the places where the film itself has a border: long pauses, titles, another sound.
pub fn propose(cx: &mut App) {
    let a = app(cx);
    let commands = vv_core::ops::propose_scenes(&a.read(cx).project, a.read(cx).project.active_sequence);
    if commands.is_empty() {
        return toast(Tone::Info, "No borders were found to make scenes from.", cx);
    }
    if a.update(cx, |s, cx| s.edit_all("Propose scenes", commands, cx)).is_none() {
        return;
    }
    show_film(true, cx);
    let s = a.read(cx).sequence().clone();
    toast(Tone::Info, proposed(s.scenes.len(), s.chapters.len()), cx);
}

fn proposed(scenes: usize, chapters: usize) -> String {
    let count = |n: usize, one: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") };
    let chapters = if chapters > 0 { format!(" in {}", count(chapters, "chapter")) } else { String::new() };
    format!("{}{chapters}, as a proposal. Rename, move or join them as you like.", count(scenes, "scene"))
}

/// Renames in the map where it is open, and in a small form elsewhere.
pub fn rename(what: What, back: Option<FocusHandle>, window: &mut Window, cx: &mut App) {
    match back.or_else(|| crate::whole_film::focus(cx)).filter(|_| app(cx).read(cx).frame.whole_film) {
        Some(back) => typing::start(what, back, window, cx),
        None => typing::ask(what, window, cx),
    }
}

pub fn remove(what: What, cx: &mut App) {
    let (label, command) = match what {
        What::Scene(id) => ("Remove a scene", Command::RemoveScene { id }),
        What::Chapter(id) => ("Remove a chapter", Command::RemoveChapter { id }),
        What::Note(_) | What::Card(..) => return,
    };
    app(cx).update(cx, |s, cx| _ = s.edit_all(label, vec![command], cx));
}

/// Gives the scene to the AI: the sheet of the hand-over finds it chosen.
pub fn hand(scene: Id, window: &mut Window, cx: &mut App) {
    app(cx).update(cx, |s, cx| {
        let mut chosen = s.selection.clone();
        chosen.scene = Some(scene);
        s.set_selection(chosen, cx);
    });
    commands::run("ai.hand", window, cx);
}

pub fn hand_label(cx: &App) -> SharedString {
    format!("Hand this scene to {}", crate::ai_state::built_in(cx)).into()
}

/// The two edits that put the border after cell `left` to a frame. The scene that gets shorter comes first, because
/// two scenes may never overlap.
pub fn border(s: &Sequence, left: Option<Id>, right: Option<Id>, to: i64) -> Vec<Command> {
    let one = |id: Option<Id>, make: &dyn Fn(&Scene) -> ScenePatch| {
        let x = s.scene(id?)?;
        Some((x.clone(), Command::UpdateScene { id: x.id, patch: make(x) }))
    };
    let a = one(left, &|x| ScenePatch { duration: Some(to - x.start), ..Default::default() });
    let b = one(right, &|x| ScenePatch { start: Some(to), duration: Some(x.end() - to), ..Default::default() });
    let later = a.as_ref().map_or_else(|| b.as_ref().is_some_and(|b| to > b.0.start), |a| to > a.0.end());
    let (a, b) = (a.map(|a| a.1), b.map(|b| b.1));
    if later { [b, a] } else { [a, b] }.into_iter().flatten().collect()
}

pub fn register(r: &mut Registry) {
    use commands::command;
    r.command(command("scene.propose", "Propose scenes", "Mark", "layout-grid", |_, cx| propose(cx)).needs_so(
        |cx| film_end(app(cx).read(cx).sequence()) > 0 && none(cx),
        |cx| if none(cx) { "Put footage in the timeline first".into() } else { "The film has scenes already".into() },
    ));
    let papers_here = |cx: &App| app(cx).read(cx).page == crate::state::Page::Editor && !papers::elsewhere(&app(cx).read(cx).project);
    let why_not = |cx: &App| if app(cx).read(cx).page == crate::state::Page::Editor { papers::ELSEWHERE.into() } else { "Open a film first".into() };
    r.command(command("film.treatment", "Treatment", "Mark", "file-text", |w, cx| treatment::open(w, cx)).needs_so(papers_here, why_not));
    r.command(command("card.new", "New scene card", "Mark", "", |_, cx| papers::add_planned(cx)).needs_so(papers_here, why_not));
    let card = |cx: &App| app(cx).read(cx).frame.whole_film && papers::picked(cx).is_some();
    const NO_CARD: &str = "Choose a planned scene in the whole film first";
    r.command(command("card.rename", "Rename the planned scene", "Mark", "", |w, cx| {
        if let Some(id) = papers::picked(cx) {
            rename(What::Card(id, Part::Name), None, w, cx)
        }
    })
    .needs(card, NO_CARD));
    r.command(command("card.lay", "Lay it into the film", "Mark", "", |_, cx| {
        if let Some(id) = papers::picked(cx) {
            papers::lay(id, cx)
        }
    })
    .needs_so(
        |cx| app(cx).read(cx).frame.whole_film && papers::picked(cx).is_some() && !papers::laying(cx),
        |cx| if papers::laying(cx) { "A scene is being laid already".into() } else { NO_CARD.into() },
    ));
    r.command(command("card.earlier", "Move the planned scene earlier", "Mark", "", |_, cx| papers::step(false, cx)).needs_so(
        |cx| papers::can_move(false, cx),
        |cx| if papers::picked(cx).is_none() { NO_CARD.into() } else { "This is the first planned scene".into() },
    ));
    r.command(command("card.later", "Move the planned scene later", "Mark", "", |_, cx| papers::step(true, cx)).needs_so(
        |cx| papers::can_move(true, cx),
        |cx| if papers::picked(cx).is_none() { NO_CARD.into() } else { "This is the last planned scene".into() },
    ));
    r.command(command("card.remove", "Remove the planned scene", "Mark", "", |_, cx| {
        if let Some(id) = papers::picked(cx) {
            papers::remove(id, cx)
        }
    })
    .needs(card, NO_CARD));
    r.command(command("scene.open", "Show the scene in the timeline", "Mark", "", |w, cx| {
        if let Some(x) = here(cx) {
            open(x.id, w, cx)
        }
    })
    .needs(|cx| !none(cx), NO_SCENES));
    r.command(command("scene.rename", "Rename the scene", "Mark", "", |w, cx| {
        if let Some(x) = here(cx) {
            rename(What::Scene(x.id), None, w, cx)
        }
    })
    .needs(|cx| !none(cx), NO_SCENES));
    r.command(command("scene.earlier", "Move the scene earlier", "Mark", "", |_, cx| step(false, cx)).needs_so(
        |cx| can_step(false, cx),
        |cx| if none(cx) { NO_SCENES.into() } else { "This is the first scene".into() },
    ));
    r.command(command("scene.later", "Move the scene later", "Mark", "", |_, cx| step(true, cx)).needs_so(
        |cx| can_step(true, cx),
        |cx| if none(cx) { NO_SCENES.into() } else { "This is the last scene".into() },
    ));
    r.command(command("scene.remove", "Remove the scene, keep its clips", "Mark", "", |_, cx| {
        if let Some(x) = here(cx) {
            remove(What::Scene(x.id), cx)
        }
    })
    .needs(|cx| !none(cx), NO_SCENES));
    let chapter = |cx: &App| here(cx).is_some_and(|x| x.chapter.is_some());
    r.command(command("chapter.rename", "Rename the chapter", "Mark", "", |w, cx| {
        if let Some(id) = here(cx).and_then(|x| x.chapter) {
            rename(What::Chapter(id), None, w, cx)
        }
    })
    .needs(chapter, "Put the playhead in a chapter first"));
    r.command(command("chapter.remove", "Remove the chapter, keep its scenes", "Mark", "", |_, cx| {
        if let Some(id) = here(cx).and_then(|x| x.chapter) {
            remove(What::Chapter(id), cx)
        }
    })
    .needs(chapter, "Put the playhead in a chapter first"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cells::tests::film;
    use vv_core::model::Project;

    fn with(s: Sequence) -> (Project, Id) {
        let mut p = Project::new("Test");
        let id = p.active_sequence;
        let mut s = s;
        s.id = id;
        *p.sequences.iter_mut().find(|x| x.id == id).unwrap() = std::sync::Arc::new(s);
        p.next_id = 1_000;
        (p, id)
    }

    #[test]
    fn a_border_moves_both_ways_and_nothing_overlaps_on_the_way() {
        let (p, seq) = with(film(&[(None, 0, 100), (None, 100, 100), (None, 200, 100)]));
        let s = p.sequence(seq).unwrap().clone();
        let ids: Vec<Id> = s.scenes.iter().map(|x| x.id).collect();
        for to in [60, 140, 1, 199] {
            let mut q = p.clone();
            for c in border(&s, Some(ids[0]), Some(ids[1]), to) {
                vv_core::ops::apply(&mut q, &c).unwrap();
            }
            let n = &q.sequence(seq).unwrap().scenes;
            assert_eq!((n[0].start, n[0].end(), n[1].start, n[1].end()), (0, to, to, 200));
            assert_eq!((n[2].start, n[2].end()), (200, 300));
        }
        // At a stretch without a scene only the one beside it changes.
        assert_eq!(border(&s, None, Some(ids[0]), 40).len(), 1);
        assert_eq!(border(&s, Some(ids[2]), None, 280).len(), 1);
        assert!(border(&s, None, None, 5).is_empty());
    }

    #[test]
    fn a_proposal_says_how_much_it_made() {
        assert!(proposed(40, 7).starts_with("40 scenes in 7 chapters, as a proposal."));
        assert!(proposed(1, 0).starts_with("1 scene, as a proposal."));
    }
}
