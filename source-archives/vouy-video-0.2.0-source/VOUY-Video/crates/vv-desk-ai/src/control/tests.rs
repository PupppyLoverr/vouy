//! What the window shows of the AIs against the engine itself: every state is made by the acts that make it in the
//! running program.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use vv_core::control::{ASSISTANT, AtWork, Part};
use vv_core::edit::{ClipPatch, Command, NewClip, Placement};
use vv_core::editor::PERSON;
use vv_core::model::{Content, TrackKind};
use vv_core::{Id, control};
use vv_engine::{Folders, Session};

use super::live::{self, Waiting};
use super::messages::compare;
use super::{Reply, meant, taken_back};
use crate::ai_state::{self, About, AgentAtWork, AiView, Area, StepState, Taken, WorkState};

const SCOUT: &str = "Scout";

struct Film {
    session: Arc<Session>,
    dir: PathBuf,
    clips: Vec<Id>,
    scenes: Vec<Id>,
}

impl Drop for Film {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.dir).ok();
    }
}

/// Four clips of 100 frames, and a scene for each when asked. The person is there.
fn film(name: &str, scenes: bool) -> Film {
    let dir = std::env::temp_dir().join(format!("vv-control-{name}-{}", std::process::id()));
    let session = Session::new(Folders::inside(&dir));
    let p = session.project();
    let (sequence, track) = (p.active_sequence, p.active().tracks_of(TrackKind::Video).next().unwrap().id);
    let mut out = Film { session, dir, clips: vec![], scenes: vec![] };
    for i in 0..4 {
        let clip = NewClip { name: format!("Clip {i}"), duration: Some(100), ..NewClip::new(Content::Generator { kind: "solid".into() }, i * 100) };
        out.clips.push(out.session.apply(PERSON, Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite }).unwrap().created[0]);
        if scenes {
            let scene = Command::AddScene { sequence, start: i * 100, duration: 100, name: format!("Scene {i}"), chapter: None };
            out.scenes.push(out.session.apply(PERSON, scene).unwrap().created[0]);
        }
    }
    out.session.set_person_present(true);
    out
}

impl Film {
    fn rename(&self, who: &str, clip: usize) -> Result<(), String> {
        let patch = Box::new(ClipPatch { name: Some(format!("By {who}")), ..Default::default() });
        self.session.apply(who, Command::UpdateClips { ids: vec![self.clips[clip]], patch }).map(drop).map_err(|e| e.to_string())
    }

    fn view(&self, waiting: &[Waiting]) -> AiView {
        let v = self.session.control_view();
        let since = v.since.and_then(|job| self.session.since(job));
        live::view(&v, since.as_ref(), waiting, &self.session.project(), "Claude")
    }

    fn working(&self) -> Vec<AtWork> {
        self.session.control_view().agents.into_iter().filter(super::live_job).collect()
    }

    fn told(&self, before: &[AtWork], finished: &[Id]) -> Vec<String> {
        let list = compare(before, &self.session.control_view().agents, &HashSet::from_iter(finished.iter().copied()), &self.session.project(), "Claude");
        list.into_iter().map(|b| b.text).collect()
    }

    fn hand(&self, who: &str, part: Part, asks: control::Asks) -> Id {
        self.session.hand_over(who, part, None, asks, "Tighten it").unwrap().job
    }
}

#[test]
fn nobody_at_work_and_an_empty_film_show_nothing() {
    assert_eq!(film("nobody", false).view(&[]), AiView::default());
}

#[test]
fn a_hand_over_is_shown_as_the_engine_holds_it() {
    let f = film("shown", true);
    f.hand(ASSISTANT, Part::Scene { scene: f.scenes[1] }, control::Asks::Never);
    f.session.tell_stages(ASSISTANT, &["Read it".into(), "Trim".into(), "Sound".into()]).unwrap();
    f.session.stage_done(ASSISTANT).unwrap();
    f.rename(ASSISTANT, 1).unwrap();
    let v = f.view(&[]);
    let (p, a) = (f.session.project(), &v.agents[0]);
    assert_eq!((a.name.as_str(), a.who.as_str(), a.request.as_str(), a.unproven), ("Claude", ASSISTANT, "Tighten it", false));
    assert_eq!((a.says(p.active()), a.step(), a.changes), ("Claude edits scene 2".into(), Some((2, 3)), 1));
    assert_eq!(a.steps.iter().map(|s| s.state).collect::<Vec<_>>(), [StepState::Done, StepState::Now, StepState::Next]);
    assert_eq!((a.made.as_slice(), a.stretches(p.active())), (&[f.clips[1]][..], vec![(100, 200)]));
    assert!(f.rename(ASSISTANT, 0).is_err(), "it edits only its part");
    let since = v.since.expect("what it changed is listed while it works");
    assert_eq!((since.who.as_str(), since.changes.len(), since.working), ("Claude", 1, true));
    // An agent without a key says so wherever its name is.
    f.hand(SCOUT, Part::Scene { scene: f.scenes[3] }, control::Asks::Never);
    let v = f.view(&[]);
    assert_eq!(v.agents.iter().map(|a| (a.name.as_str(), a.unproven)).collect::<Vec<_>>(), [("Claude", false), (SCOUT, true)]);
}

#[test]
fn the_hand_of_the_person_wins_and_the_part_is_cut_around_it() {
    let f = film("hand", true);
    f.hand(ASSISTANT, Part::Film, control::Asks::Never);
    let before = f.working();
    assert!(f.told(&before, &[]).is_empty(), "nothing came back yet");
    f.rename(PERSON, 1).unwrap();
    let (p, v) = (f.session.project(), f.view(&[]));
    assert_eq!(v.agents[0].taken, [Taken { track: None, start: 100, end: 200 }]);
    assert_eq!(v.agents[0].stretches(p.active()), [(0, 100), (200, 400)]);
    assert_eq!(f.told(&before, &[]), ["Scene 2 is yours again. Claude goes on with the rest."]);
    assert!(f.rename(ASSISTANT, 1).is_err() && f.rename(ASSISTANT, 2).is_ok());

    // Without scenes it is the clip and its time on that track.
    let f = film("hand-clips", false);
    f.hand(ASSISTANT, Part::Film, control::Asks::Never);
    let before = f.working();
    f.rename(PERSON, 1).unwrap();
    let a = &f.view(&[]).agents[0];
    assert!(matches!(a.taken.as_slice(), [Taken { track: Some(_), start: 100, end: 200 }]), "{:?}", a.taken);
    assert_eq!(f.told(&before, &[]), ["What you touched is yours again. Claude goes on with the rest."]);
}

#[test]
fn taking_back_is_told_with_the_step_it_stopped_at_and_an_end_by_itself_is_not() {
    let f = film("back", true);
    f.hand(ASSISTANT, Part::Scene { scene: f.scenes[2] }, control::Asks::Never);
    f.session.tell_stages(ASSISTANT, &["Read it".into(), "Trim".into()]).unwrap();
    let before = f.working();
    f.session.take_back(ASSISTANT).unwrap();
    assert_eq!(f.told(&before, &[]), ["Scene 3 is yours again. Claude stopped at step 1 of 2."]);
    // Handed back, and the person takes it by editing there.
    f.session.hand_back(ASSISTANT).unwrap();
    f.session.approve(ASSISTANT);
    let before = f.working();
    f.rename(PERSON, 2).unwrap();
    assert_eq!(f.told(&before, &[]), ["Scene 3 is yours again. Claude stopped at step 1 of 2."]);
    // It ends by itself with a change: that is something to look at. Without one there is nothing to say.
    let job = f.hand(ASSISTANT, Part::Film, control::Asks::Never);
    f.rename(ASSISTANT, 0).unwrap();
    let before = f.working();
    f.session.finish(ASSISTANT).unwrap();
    assert!(f.told(&before, &[]).is_empty());
    assert_eq!(f.view(&[]).agents[0].state, WorkState::Done);
    // While another still edits, the switch speaks of that one. So this one is told.
    let ended = |after: &[AtWork]| super::messages::finished(&before, after, &f.session.project(), "Claude");
    assert!(ended(&f.session.control_view().agents).is_empty());
    f.hand(SCOUT, Part::Scene { scene: f.scenes[3] }, control::Asks::Never);
    assert_eq!(ended(&f.session.control_view().agents), ["Claude is done with the whole film."]);
    f.session.take_back(SCOUT).unwrap();
    // Its changes still wait for a look when the next part is taken back. That is told all the same.
    f.hand(ASSISTANT, Part::Scene { scene: f.scenes[1] }, control::Asks::Never);
    let next = f.working();
    f.session.take_back(ASSISTANT).unwrap();
    assert_eq!(f.told(&next, &[]), ["Scene 2 is yours again. Claude stopped."]);
    f.session.looked(job);
    assert!(f.told(&before, &[job]).is_empty() && f.view(&[]).agents.is_empty());
}

#[test]
fn a_question_is_asked_in_the_shown_name_and_one_outside_the_film_comes_first() {
    let f = film("asks", true);
    f.hand(ASSISTANT, Part::Film, control::Asks::EveryStage);
    let a = f.view(&[]).agents[0].clone();
    assert_eq!((a.state, a.plans, a.question.is_none()), (WorkState::Editing, true, true), "it reads, and has told no plan yet");
    assert_eq!(a.says(f.session.project().active()), "Claude plans the whole film");
    assert!(f.rename(ASSISTANT, 0).is_err());
    f.session.tell_stages(ASSISTANT, &["Rough cut".into(), "Sound".into()]).unwrap();
    let a = f.view(&[]).agents[0].clone();
    let q = a.question.unwrap();
    assert_eq!((a.state, a.plans, q.answers.len()), (WorkState::Asking, false, 2));
    assert_eq!((q.text.as_str(), q.about), ("Claude plans 2 stages: Rough cut, Sound. Start?", About::Stage));
    let outside = Waiting { who: ASSISTANT.into(), text: "Claude wants to write a file: Desktop/a.png".into(), answers: vec!["Allow once".into(), "No".into()], about: About::Outside(7) };
    assert_eq!(f.view(&[outside]).agents[0].question.clone().unwrap().about, About::Outside(7));
    f.session.approve(ASSISTANT);
    assert_eq!(f.view(&[]).agents[0].state, WorkState::Editing);
    f.session.pause(ASSISTANT);
    assert_eq!(f.view(&[]).agents[0].state, WorkState::Paused);
}

#[test]
fn what_another_ai_holds_is_not_offered() {
    let f = film("free", true);
    f.hand(SCOUT, Part::Scene { scene: f.scenes[2] }, control::Asks::Never);
    f.hand(ASSISTANT, Part::Scene { scene: f.scenes[0] }, control::Asks::Never);
    let (v, p) = (f.view(&[]), f.session.project());
    let free = |a: Area| super::gets::holder(&a, ASSISTANT, &v.agents, p.active()).is_none();
    assert!(!free(Area::Film) && !free(Area::Scene(f.scenes[2])) && !free(Area::Range { start: 150, end: 201 }));
    assert!(free(Area::Scene(f.scenes[1])) && free(Area::Range { start: 100, end: 200 }));
    assert!(free(Area::Scene(f.scenes[0])), "what the built-in AI holds itself it can be given again");
    let asks = |a: Area| super::gets::holder(&a, "Codex", &v.agents, p.active()).map(|a| a.who.as_str());
    assert_eq!(asks(Area::Scene(f.scenes[0])), Some(ASSISTANT), "another one is told who holds it before the press");
}

#[test]
fn a_part_goes_to_the_engine_and_comes_back_as_it_was() {
    let f = film("parts", true);
    let p = f.session.project();
    let track = p.active().tracks[0].id;
    for area in [Area::Film, Area::Scene(f.scenes[1]), Area::Tracks(vec![track]), Area::Range { start: 10, end: 90 }, Area::TracksInRange { tracks: vec![track], start: 10, end: 90 }] {
        assert_eq!(live::area(&live::part(&area).unwrap(), p.active_sequence, &p), area);
    }
    let gone = live::area(&Part::Range { start: 0, end: 9 }, 999_999, &p);
    assert!(matches!(&gone, Area::Elsewhere(w) if w.contains("gone")) && live::part(&gone).is_none());
}

#[test]
fn the_time_of_day_is_a_clock() {
    let text = live::time_of_day(1_700_000_000);
    assert!(text.len() == 5 && text.as_bytes()[2] == b':', "{text}");
}

#[test]
fn an_agent_from_outside_with_the_name_of_the_built_in_ai_is_told_apart() {
    assert_eq!(live::shown_name(ASSISTANT, "Claude"), "Claude");
    assert_eq!(live::shown_name("Claude", "Claude"), "Claude (outside)");
    assert_eq!(live::shown_name("claude", "Claude"), "claude (outside)");
    assert_eq!((live::shown_name("Claude Code", "Claude"), live::shown_name("Claude", "GPT")), ("Claude Code".into(), "Claude".into()));
    let f = film("same name", true);
    f.hand(ASSISTANT, Part::Scene { scene: f.scenes[1] }, control::Asks::Never);
    f.hand("Claude", Part::Scene { scene: f.scenes[3] }, control::Asks::Never);
    let (v, p) = (f.view(&[]), f.session.project());
    assert_eq!(v.agents.iter().map(|a| a.tab(p.active())).collect::<Vec<_>>(), ["Claude, scene 2", "Claude (outside), scene 4"]);
}

#[test]
fn a_message_says_that_an_ai_goes_on_only_when_it_does() {
    let f = film("goes on", true);
    f.hand(ASSISTANT, Part::Film, control::Asks::Never);
    let before = f.working();
    f.session.pause(ASSISTANT);
    f.rename(PERSON, 1).unwrap();
    assert_eq!(f.told(&before, &[]), ["Scene 2 is yours again. Claude keeps the rest."]);
    f.session.resume(ASSISTANT);
    for i in [0, 2, 3] {
        f.rename(PERSON, i).unwrap();
    }
    assert_eq!(f.told(&before, &[]), ["4 scenes are yours again. Claude has nothing left to edit."]);
}

#[test]
fn a_scene_that_was_deleted_is_not_edited() {
    let f = film("deleted", true);
    f.hand(ASSISTANT, Part::Scene { scene: f.scenes[1] }, control::Asks::Never);
    let gone = f.scenes[1];
    f.session.apply(PERSON, Command::RemoveScene { id: gone }).unwrap();
    let v = f.view(&[]);
    assert_eq!(v.agents[0].says(f.session.project().active()), "Claude holds a scene that is gone");
}

#[test]
fn a_job_that_changed_nothing_is_known_as_one() {
    let f = film("no change", true);
    let since = |job| live::without_change(&f.session.since(job).unwrap());
    let job = f.hand(ASSISTANT, Part::Film, control::Asks::Never);
    assert!(!since(job), "it still goes on");
    f.session.finish(ASSISTANT).unwrap();
    assert!(since(job));
    let job = f.hand(ASSISTANT, Part::Film, control::Asks::Never);
    f.rename(ASSISTANT, 0).unwrap();
    f.session.finish(ASSISTANT).unwrap();
    assert!(!since(job));
}

#[test]
fn the_answer_key_answers_only_what_is_in_sight() {
    let of = |id: Id, about: About| AgentAtWork { id, question: Some(ai_state::Question { text: "Start?".into(), answers: vec!["Start".into(), "Not yet".into()], about }), ..Default::default() };
    let both = [of(1, About::Stage), of(2, About::Work)];
    assert_eq!(meant(&both, Some(2), true, true), Reply::Answer(2), "the one the person reads, before all others");
    assert_eq!(meant(&both, None, true, false), Reply::Sheet);
    assert_eq!(meant(&both, None, false, true), Reply::Outside);
    assert_eq!(meant(&both, None, false, false), Reply::Show(1), "the first press shows it");
    // Money and files are answered on their sheet, where the cost and the whole path stand.
    assert_eq!(meant(&[of(3, About::Outside(9))], Some(3), false, true), Reply::Outside);
    assert_eq!(meant(&[], None, false, false), Reply::Nothing);
}

#[test]
fn take_back_stops_the_talk_also_beside_an_earlier_job() {
    let f = film("taken", true);
    let hand = || f.hand(ASSISTANT, Part::Scene { scene: f.scenes[1] }, control::Asks::Never);
    for earlier in [false, true] {
        if earlier {
            hand();
            f.rename(ASSISTANT, 1).unwrap();
            let before = f.working();
            f.session.finish(ASSISTANT).unwrap();
            assert!(!taken_back(&before, &f.session.control_view().agents, &HashSet::new()), "what it says at its own end is still heard");
        }
        hand();
        let before = f.working();
        assert!(!taken_back(&before, &before, &HashSet::new()));
        f.session.take_back(ASSISTANT);
        let after = f.session.control_view().agents;
        assert_eq!(after.len(), usize::from(earlier), "the changes of the earlier job wait to be looked at");
        assert!(taken_back(&before, &after, &HashSet::new()), "earlier job: {earlier}");
    }
}

#[test]
fn a_stage_that_was_left_open_is_not_shown_as_the_present_one() {
    let f = film("open-stage", true);
    f.hand(ASSISTANT, Part::Scene { scene: f.scenes[1] }, control::Asks::Never);
    f.session.tell_stages(ASSISTANT, &["Trim".into(), "Sound".into()]).unwrap();
    f.rename(ASSISTANT, 1).unwrap();
    assert_eq!(f.view(&[]).agents[0].steps[0].state, StepState::Now);
    f.session.finish(ASSISTANT).unwrap();
    let a = &f.view(&[]).agents[0];
    assert_eq!(a.state, WorkState::Done);
    assert!(a.steps.iter().all(|s| s.state != StepState::Now));
}
