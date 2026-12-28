//! What the window reads and writes of the papers of a film: the treatment and the scene cards.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Global, IntoElement, SharedString, Styled, canvas, point, px};
use vv_core::Id;
use vv_core::edit::Command;
use vv_core::model::{Project, Sequence};
use vv_core::papers::{CardPatch, How, Mark, Papers, SceneCard, SceneCardPatch, SceneState, ShotPatch, Sign};

use crate::names::{ago, length_name};
use crate::state::{app, transport};
use crate::ui::{Scroller, Tone, toast};

/// The papers, where they speak of the sequence that is open.
pub fn of(p: &Project) -> Option<&Papers> {
    p.papers.as_deref().filter(|x| x.sequence == p.active_sequence)
}

/// True where the papers belong to another sequence, so that nothing may be written from here.
pub fn elsewhere(p: &Project) -> bool {
    p.papers.is_some() && of(p).is_none()
}

pub const ELSEWHERE: &str = "The treatment and the cards belong to another sequence of this film";

/// The cards without a scene in the film, in the order of the film.
pub fn planned(p: &Project) -> Vec<&Arc<SceneCard>> {
    of(p).into_iter().flat_map(|x| &x.scenes).filter(|c| c.scene.is_none()).collect()
}

/// The planned card that was chosen in place of a scene.
#[derive(Default)]
pub struct Picked(Option<Id>);

impl Global for Picked {}

/// The chosen planned card. A film that has cards and no scenes yet always has one.
pub fn picked(cx: &App) -> Option<Id> {
    let p = &app(cx).read(cx).project;
    let all = planned(p);
    let now = cx.try_global::<Picked>().and_then(|x| x.0).filter(|id| all.iter().any(|c| c.id == *id));
    now.or_else(|| all.first().filter(|_| p.active().scenes.is_empty()).map(|c| c.id))
}

pub fn pick(card: Option<Id>, cx: &mut App) {
    if cx.try_global::<Picked>().is_none_or(|p| p.0 != card) {
        cx.set_global(Picked(card));
    }
}

/// "45", "45 s", "1:20" or "1:02:03" in seconds.
pub fn seconds_of(text: &str) -> Option<f64> {
    let text = text.trim().trim_end_matches(|c: char| c == 's' || c.is_whitespace()).replace(',', ".");
    let parts: Vec<f64> = text.split(':').map(|x| x.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.)).collect::<Option<_>>()?;
    (parts.len() <= 3).then(|| parts.iter().fold(0., |all, x| all * 60. + x))
}

/// "You wrote this 5 minutes ago."
pub fn written(mark: &Mark, built_in: &str) -> Option<String> {
    if mark.rev == 0 {
        return None;
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let who = match mark.by.as_str() {
        "user" | "" => "You",
        "assistant" => built_in,
        by => by,
    };
    let when = ago(mark.time, now);
    let when = if mark.time == 0 { String::new() } else { format!(" {}{}", when[..1].to_lowercase(), &when[1..]) };
    Some(format!("{who} wrote this{when}."))
}

/// How much is planned: "28 scenes, 12:40".
pub fn total(cards: &[&Arc<SceneCard>]) -> String {
    let n = cards.len();
    format!("{n} scene{}, {}", if n == 1 { "" } else { "s" }, length_name(cards.iter().map(|c| c.seconds).sum()))
}

pub fn write_card(patch: SceneCardPatch) -> Command {
    Command::card(CardPatch::Scene(patch), 0)
}

pub fn write_shot(patch: ShotPatch) -> Command {
    Command::card(CardPatch::Shot(patch), 0)
}

fn edit(label: &str, command: Command, cx: &mut App) -> Option<vv_core::editor::Outcome> {
    let a = app(cx);
    a.update(cx, |s, cx| s.edit_all(label, vec![command], cx))
}

/// The card of a scene that is in the film.
pub fn for_scene(q: &Sequence, scene: Id) -> Option<SceneCardPatch> {
    let x = q.scene(scene)?;
    let chapter = x.chapter.and_then(|c| q.chapter(c)).map(|c| c.name.clone());
    let seconds = q.settings.rate.seconds(x.duration);
    Some(SceneCardPatch { scene: Some(Some(scene)), name: Some(x.name.clone()), chapter, seconds: Some(seconds), state: Some(SceneState::Cut), ..Default::default() })
}

pub fn add_for(scene: Id, cx: &mut App) {
    if let Some(patch) = for_scene(app(cx).read(cx).sequence(), scene) {
        edit("Add a scene card", write_card(patch), cx);
    }
}

/// A new planned scene, after the chosen one or at the end.
pub fn add_planned(cx: &mut App) {
    let p = app(cx).read(cx).project.clone();
    let all = planned(&p);
    let at = picked(cx).and_then(|id| all.iter().position(|c| c.id == id));
    let next = at.and_then(|i| all.get(i + 1)).map(|c| c.id);
    let chapter = at.map(|i| all[i].chapter.clone());
    let patch = SceneCardPatch { ahead_of: next, name: Some("New scene".into()), chapter, seconds: Some(10.), ..Default::default() };
    if let Some(id) = edit("Add a scene card", write_card(patch), cx).and_then(|o| o.created.first().copied()) {
        crate::acts::show_film(true, cx);
        pick(Some(id), cx);
    }
}

pub fn remove(card: Id, cx: &mut App) {
    let p = app(cx).read(cx).project.clone();
    let all = planned(&p);
    let next = all.iter().position(|c| c.id == card).and_then(|i| all.get(i + 1).or_else(|| all.get(i.checked_sub(1)?))).map(|c| c.id);
    if edit("Remove a scene card", Command::RemoveCard { id: card, seen: 0, sign: Sign::default() }, cx).is_some() && next.is_some() {
        pick(next, cx);
    }
}

/// A planned scene is being put into the film now.
#[derive(Default)]
struct Laying(bool);

impl Global for Laying {}

pub fn laying(cx: &App) -> bool {
    cx.try_global::<Laying>().is_some_and(|l| l.0)
}

/// Puts a planned scene into the film, by the tool that an agent uses for it. The playhead goes to the scene.
pub fn lay(card: Id, cx: &mut App) {
    let p = app(cx).read(cx).project.clone();
    if laying(cx) || of(&p).and_then(|x| x.scene(card)).is_none() {
        return;
    }
    let film = crate::agents::app(cx).session.project_id();
    cx.set_global(Laying(true));
    let done = move |s: &mut crate::state::AppState, out: Result<serde_json::Value, String>, cx: &mut gpui::Context<crate::state::AppState>| {
        cx.set_global(Laying(false));
        let out = match out {
            Ok(v) => v,
            Err(why) if why.is_empty() => return,
            Err(why) => return toast(Tone::Warn, why, cx),
        };
        if s.session.project_id() != film {
            return;
        }
        let q = s.sequence();
        let start = of(&s.project).and_then(|x| x.scene(card)).and_then(|c| q.scene(c.scene?)).map(|x| x.start);
        let says = laid(&out);
        cx.defer(move |cx| {
            if let Some(at) = start {
                pick(None, cx);
                crate::acts::seek(at, cx);
            }
            toast(if start.is_some() { Tone::Good } else { Tone::Info }, says, cx);
        });
    };
    crate::tool_call::run("Laying the scene", "scene_lay", serde_json::json!({ "card": card }), done, cx);
}

/// That the scene is in the film, and the first thing that is still missing in the words of the tool.
fn laid(out: &serde_json::Value) -> String {
    let first = out["warnings"][0].as_str().filter(|w| !w.is_empty());
    format!("The scene is in the film.{}", first.map(|w| format!(" {w}")).unwrap_or_default())
}

pub fn remove_shot(shot: Id, cx: &mut App) {
    edit("Remove a shot", Command::RemoveCard { id: shot, seen: 0, sign: Sign::default() }, cx);
}

pub fn remove_words(card: Id, at: usize, cx: &mut App) {
    let p = app(cx).read(cx).project.clone();
    let Some(c) = of(&p).and_then(|x| x.scene(card)) else { return };
    let mut words = c.words.clone();
    if at < words.len() {
        words.remove(at);
        edit("Remove words of a scene", write_card(SceneCardPatch { id: card, words: Some(words), ..Default::default() }), cx);
    }
}

/// What moves a planned card one place. Next to another chapter it goes into that chapter first, and past its neighbour then.
pub fn moved(papers: &Papers, card: Id, later: bool) -> Option<Command> {
    let planned: Vec<usize> = (0..papers.scenes.len()).filter(|i| papers.scenes[*i].scene.is_none()).collect();
    let at = planned.iter().position(|i| papers.scenes[*i].id == card)?;
    let to = at.checked_add_signed(if later { 1 } else { -1 }).filter(|i| *i < planned.len())?;
    let (own, next) = (&papers.scenes[planned[at]], &papers.scenes[planned[to]]);
    if own.chapter != next.chapter {
        return Some(write_card(SceneCardPatch { id: card, chapter: Some(next.chapter.clone()), ..Default::default() }));
    }
    let mut ids: Vec<Id> = papers.scenes.iter().map(|c| c.id).collect();
    ids.swap(planned[at], planned[to]);
    Some(Command::OrderScenes { ids, sign: Sign::default() })
}

pub fn can_move(later: bool, cx: &App) -> bool {
    let p = &app(cx).read(cx).project;
    picked(cx).zip(of(p)).is_some_and(|(id, x)| moved(x, id, later).is_some())
}

pub fn step(later: bool, cx: &mut App) {
    let p = app(cx).read(cx).project.clone();
    let Some(card) = picked(cx) else { return };
    if let Some(command) = of(&p).and_then(|x| moved(x, card, later)) {
        pick(Some(card), cx);
        edit("Move a scene card", command, cx);
    }
}

/// The card that the column shows: the chosen planned one, or that of the scene under the playhead.
pub fn shown(cx: &App) -> Option<Id> {
    let a = app(cx).read(cx);
    picked(cx).or_else(|| {
        let q = a.sequence();
        let i = crate::cells::chosen(q, transport(cx).read(cx).frame)?;
        Some(of(&a.project)?.of_scene(q.scenes[i].id)?.id)
    })
}

/// How the words of a scene reach the film.
pub fn spoken(how: How) -> SharedString {
    match how {
        How::Narration => "For the voice",
        How::Dialogue => "Said in the footage",
        How::OnScreen => "On the screen",
    }
    .into()
}

/// Which control was last brought into sight.
pub type Last = Rc<Cell<u64>>;

/// Lies in a control inside a scroll area: when the keyboard comes to it, it scrolls into sight.
pub fn follow(focused: bool, key: u64, last: &Last, at: &Scroller) -> impl IntoElement + use<> {
    let (last, at) = (last.clone(), at.clone());
    let paint = move |b: gpui::Bounds<gpui::Pixels>, _: (), window: &mut gpui::Window, _: &mut App| {
        if !focused || last.replace(key) == key {
            return;
        }
        let view = at.handle.bounds();
        let by = if b.top() < view.top() + px(8.) { view.top() + px(8.) - b.top() } else { (view.bottom() - px(8.) - b.bottom()).min(px(0.)) };
        if by != px(0.) {
            let now = at.handle.offset();
            let most = at.handle.max_offset().y;
            at.handle.set_offset(point(now.x, (now.y + by).clamp(-most, px(0.))));
            window.refresh();
        }
    };
    canvas(|_, _, _| {}, paint).absolute().inset_0()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::cells::tests::film;
    use crate::typing::{Part, What};

    /// A film of two scenes, and four cards: the first for scene 1, the others planned.
    pub fn with_cards() -> Project {
        let mut p = Project::new("Test");
        let mut s = film(&[(Some(1), 0, 100), (Some(1), 100, 100)]);
        s.id = p.active_sequence;
        p.sequences = vec![Arc::new(s)];
        p.next_id = 1_000;
        let first = for_scene(p.active(), 100).unwrap();
        write(&mut p, write_card(first));
        for (name, long) in [("Harbour", 20.), ("Night", 30.), ("Home", 40.)] {
            write(&mut p, write_card(SceneCardPatch { name: Some(name.into()), seconds: Some(long), ..Default::default() }));
        }
        p
    }

    fn write(p: &mut Project, c: Command) {
        vv_core::ops::apply(p, &c).unwrap();
    }

    fn names(p: &Project) -> Vec<String> {
        planned(p).iter().map(|c| c.name.clone()).collect()
    }

    #[test]
    fn a_planned_card_moves_past_its_neighbour_and_not_past_the_end() {
        let mut p = with_cards();
        assert_eq!(names(&p), ["Harbour", "Night", "Home"]);
        assert_eq!(total(&planned(&p)), "3 scenes, 1:30");
        let ids: Vec<Id> = planned(&p).iter().map(|c| c.id).collect();
        assert!(moved(of(&p).unwrap(), ids[0], false).is_none() && moved(of(&p).unwrap(), ids[2], true).is_none());
        let order = moved(of(&p).unwrap(), ids[0], true).unwrap();
        write(&mut p, order);
        assert_eq!(names(&p), ["Night", "Harbour", "Home"]);
        assert_eq!(of(&p).unwrap().of_scene(100).unwrap().name, "Scene 1", "the card of a scene stays its own");
        // Beside another chapter it goes into that one first.
        write(&mut p, write_card(SceneCardPatch { id: ids[2], chapter: Some("End".into()), ..Default::default() }));
        let c = moved(of(&p).unwrap(), ids[0], true).unwrap();
        write(&mut p, c);
        assert_eq!((names(&p).join(" "), planned(&p)[1].chapter.as_str()), ("Night Harbour Home".into(), "End"));
    }

    #[test]
    fn papers_of_another_sequence_are_not_shown() {
        let mut p = with_cards();
        assert!(!elsewhere(&p));
        let mut papers = Papers::clone(p.papers.as_ref().unwrap());
        papers.sequence = 77;
        p.papers = Some(Arc::new(papers));
        assert!(elsewhere(&p) && planned(&p).is_empty());
    }

    #[test]
    fn what_is_typed_on_a_card_lands_in_its_field() {
        let mut p = with_cards();
        let id = planned(&p)[0].id;
        let mut say = |part: Part, text: &str, p: &mut Project| {
            let c = What::Card(id, part).change(p, text.into());
            c.is_some_and(|c| {
                write(p, c.1);
                true
            })
        };
        assert!(say(Part::Purpose, "Shows where she lives", &mut p));
        assert!(say(Part::Length, "1:20", &mut p) && !say(Part::Length, "soon", &mut p));
        assert!(!say(Part::Name, " ", &mut p), "a name is never empty");
        assert!(say(Part::NewWords(How::Narration), "The sea was quiet.", &mut p) && say(Part::NewWords(How::OnScreen), "1984", &mut p));
        assert!(!say(Part::NewWords(How::Narration), "", &mut p));
        assert!(say(Part::NewShot, "Boats from above", &mut p));
        let c = of(&p).unwrap().scene(id).unwrap().clone();
        assert_eq!((c.name.as_str(), c.purpose.as_str(), c.seconds, c.words.len(), c.shots.len()), ("Harbour", "Shows where she lives", 80., 2, 1));
        assert!(say(Part::Shot(c.shots[0].id), "Boats at dawn", &mut p) && say(Part::Words(0), "", &mut p));
        let c = of(&p).unwrap().scene(id).unwrap().clone();
        assert_eq!((c.shots[0].text.as_str(), c.words.len(), c.words[0].text.as_str()), ("Boats at dawn", 1, "1984"));
    }

    #[test]
    fn words_that_moved_while_somebody_typed_are_found_again() {
        let mut p = with_cards();
        let id = planned(&p)[0].id;
        for t in ["One", "Two"] {
            let c = What::Card(id, Part::NewWords(How::Narration)).change(&p, t.into()).unwrap().1;
            write(&mut p, c);
        }
        let second = What::Card(id, Part::Words(1));
        let c = What::Card(id, Part::Words(0)).change(&p, "".into()).unwrap().1;
        write(&mut p, c);
        assert_eq!(second.found(&p, "Two"), What::Card(id, Part::Words(0)));
        assert_eq!(second.found(&p, "Three"), What::Card(id, Part::NewWords(How::Narration)), "a line that is gone comes back as a new one");
    }

    #[test]
    fn a_length_is_read_as_people_write_it() {
        assert_eq!(["45", "45 s", "1:20", "0:07.5", "1:02:03"].map(seconds_of), [Some(45.), Some(45.), Some(80.), Some(7.5), Some(3723.)]);
        assert_eq!(["", "soon", "-4", "1:2:3:4"].map(seconds_of), [None; 4]);
    }
}
