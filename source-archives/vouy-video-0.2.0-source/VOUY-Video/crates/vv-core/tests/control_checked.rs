//! Ways around "who holds the film" that a check found. Each test is named after the rule it holds.

use std::sync::Arc;
use vv_core::control::*;
use vv_core::edit::*;
use vv_core::editor::PERSON;
use vv_core::*;

const SCOUT: &str = "Scout";

struct Film {
    e: Editor,
    seq: Id,
    v: Id,
    v2: Id,
    /// Four clips of four seconds, one after the other on the first video track.
    clips: Vec<Id>,
    /// Two scenes of eight seconds.
    scenes: Vec<Id>,
}

fn film() -> Film {
    let mut e = Editor::new(Project::new("Film"));
    let info = MediaInfo { duration: 60.0, width: 1920, height: 1080, has_video: true, has_audio: true, sample_rate: 48000, channels: 2, ..Default::default() };
    let item = serde_json::json!({ "id": 0, "name": "a.mp4", "path": "/media/a.mp4", "kind": "video", "info": info });
    let m = e.apply(Command::AddMedia { item: serde_json::from_value(item).unwrap() }).unwrap().first();
    let s = e.project().active().clone();
    let v: Vec<Id> = s.tracks_of(TrackKind::Video).map(|t| t.id).collect();
    let mut clips = vec![];
    for i in 0..4 {
        let c = Command::AddMediaClip { media: m, video_track: Some(v[0]), audio_track: None, start: i * 120, src_in: i as f64 * 4.0, src_out: Some(i as f64 * 4.0 + 4.0), placement: Placement::Overwrite };
        clips.push(e.apply(c).unwrap().created[0]);
    }
    let mut scenes = vec![];
    for (i, name) in ["Morning", "Night"].iter().enumerate() {
        scenes.push(e.apply(Command::AddScene { sequence: s.id, start: i as i64 * 240, duration: 240, name: name.to_string(), chapter: None }).unwrap().first());
    }
    e.control_mut().set_present(true);
    Film { e, seq: s.id, v: v[0], v2: v[1], clips, scenes }
}

fn card(track: Id, content: Content, start: i64, duration: i64) -> Command {
    Command::AddClip { track, clip: Box::new(NewClip { name: "Card".into(), duration: Some(duration), ..NewClip::new(content, start) }), placement: Placement::Overwrite }
}

fn rename(id: Id, name: &str) -> Command {
    Command::UpdateClips { ids: vec![id], patch: Box::new(ClipPatch { name: Some(name.into()), ..Default::default() }) }
}

impl Film {
    fn by(&mut self, who: &str, c: Command) -> Result<Outcome, EditError> {
        self.e.set_author(who);
        let r = self.e.apply(c);
        self.e.set_author(PERSON);
        r
    }
    fn name(&self, id: Id) -> String {
        self.e.project().find_clip(id).unwrap().2.name.clone()
    }
    /// Another sequence of the person with one clip in it. Returns the sequence, its track and the clip.
    fn other_cut(&mut self) -> (Id, Id, Id) {
        let alt = self.by(PERSON, Command::AddSequence { name: "Alt cut".into(), settings: None }).unwrap().first();
        let track = self.e.project().sequence(alt).unwrap().tracks_of(TrackKind::Video).next().unwrap().id;
        let inner = self.by(PERSON, card(track, Content::Generator { kind: "solid".into() }, 0, 90)).unwrap().created[0];
        let seq = self.seq;
        self.by(PERSON, Command::SetActiveSequence { id: seq }).unwrap();
        (alt, track, inner)
    }
}

#[test]
fn an_agent_cannot_take_a_sequence_of_the_person_by_showing_it_in_a_clip_of_its_part() {
    let mut f = film();
    let (alt, _, inner) = f.other_cut();
    f.e.hand_over(SCOUT, Part::Scene { scene: f.scenes[0] }, None, Asks::Never, "").unwrap();
    assert!(f.by(SCOUT, rename(inner, "Direct")).is_err(), "the other sequence is not held");
    let before = f.e.project().clone();
    // In two steps: first the clip that shows it.
    let e = f.by(SCOUT, card(f.v2, Content::Sequence { sequence: alt }, 0, 60)).unwrap_err();
    assert!(matches!(&e, EditError::Outside(t) if t.contains("No clip shows the sequence 'Alt cut' yet and you did not make it")), "{e:?}");
    // In one step: the clip and the change inside.
    f.e.set_author(SCOUT);
    let v2 = f.v2;
    let r = f.e.transact("Nest and change", |tx| {
        tx.apply(card(v2, Content::Sequence { sequence: alt }, 0, 60))?;
        tx.apply(rename(inner, "Through the clip"))?;
        tx.apply(Command::RemoveClips { ids: vec![inner], ripple: false, linked: true })
    });
    f.e.set_author(PERSON);
    assert!(matches!(r, Err(EditError::Outside(_))), "{r:?}");
    assert!(Arc::ptr_eq(&before, f.e.project()), "nothing was changed");
    assert_eq!(f.name(inner), "Card");
}

#[test]
fn a_compound_clip_of_the_person_in_a_held_scene_can_still_be_changed_inside() {
    let mut f = film();
    let (alt, _, inner) = f.other_cut();
    f.by(PERSON, card(f.v2, Content::Sequence { sequence: alt }, 0, 60)).unwrap();
    f.e.hand_over(SCOUT, Part::Scene { scene: f.scenes[0] }, None, Asks::Never, "").unwrap();
    f.by(SCOUT, rename(inner, "Inside the compound")).unwrap();
    assert_eq!(f.name(inner), "Inside the compound");
    // It can remove the compound clip and take that step back, which shows the sequence again.
    let host = f.e.project().active().track(f.v2).unwrap().clips[0].id;
    f.by(SCOUT, Command::RemoveClips { ids: vec![host], ripple: false, linked: true }).unwrap();
    assert!(f.e.project().sequence(alt).is_some());
    assert_eq!(f.e.undo_by(SCOUT).unwrap().as_deref(), Some("Remove clips"));
    assert!(f.e.project().find_clip(host).is_some());
    // And a sequence that the agent made is its own to show.
    let made = f.by(SCOUT, Command::AddSequence { name: "Try-out".into(), settings: None }).unwrap().first();
    let track = f.e.project().sequence(made).unwrap().tracks_of(TrackKind::Video).next().unwrap().id;
    f.by(SCOUT, card(track, Content::Generator { kind: "solid".into() }, 0, 90)).unwrap();
    f.by(SCOUT, card(f.v2, Content::Sequence { sequence: made }, 120, 60)).unwrap();
}

#[test]
fn another_plan_after_the_persons_yes_is_asked_about_again() {
    let mut f = film();
    f.e.hand_over(SCOUT, Part::Film, None, Asks::StartAndEnd, "").unwrap();
    f.e.control_mut().tell_stages(SCOUT, &["Rename one clip".into()]).unwrap();
    assert!(f.e.control_mut().approve(SCOUT));
    f.by(SCOUT, rename(f.clips[0], "Renamed")).unwrap();
    // The same plan told again asks nothing.
    f.e.control_mut().tell_stages(SCOUT, &["Rename one clip".into()]).unwrap();
    f.by(SCOUT, rename(f.clips[0], "Renamed again")).unwrap();
    f.e.control_mut().tell_stages(SCOUT, &["Remove everything".into(), "Build it again".into()]).unwrap();
    let e = f.by(SCOUT, Command::RemoveClips { ids: vec![f.clips[1]], ripple: false, linked: true }).unwrap_err();
    assert!(matches!(&e, EditError::Waits(t) if t.starts_with("Your plan waits for the person's yes")), "{e:?}");
    let q = f.e.control().view(f.e.project()).agents[0].question.clone().unwrap();
    assert_eq!((q.text.as_str(), q.gate), ("Scout changed its plan to 2 stages: Remove everything, Build it again. Go on?", true));
    assert!(f.e.control_mut().approve(SCOUT));
    f.by(SCOUT, Command::RemoveClips { ids: vec![f.clips[1]], ripple: false, linked: true }).unwrap();
    // Asked never, a plan is only told.
    let mut f = film();
    f.e.hand_over(SCOUT, Part::Film, None, Asks::Never, "").unwrap();
    f.e.control_mut().tell_stages(SCOUT, &["One".into()]).unwrap();
    f.e.control_mut().tell_stages(SCOUT, &["Other".into()]).unwrap();
    f.by(SCOUT, rename(f.clips[0], "Free")).unwrap();
}

#[test]
fn a_stage_that_waits_for_the_yes_cannot_be_marked_as_done() {
    let mut f = film();
    f.e.hand_over(SCOUT, Part::Film, None, Asks::EveryStage, "").unwrap();
    f.e.control_mut().tell_stages(SCOUT, &["One".into(), "Two".into(), "Three".into()]).unwrap();
    f.e.control_mut().approve(SCOUT);
    assert!(f.e.control_mut().stage_done(SCOUT).unwrap());
    let e = f.e.control_mut().stage_done(SCOUT).unwrap_err();
    assert!(matches!(&e, EditError::Waits(t) if t.contains("has not begun")), "{e:?}");
    let q = f.e.control().view(f.e.project()).agents[0].question.clone().unwrap();
    assert_eq!(q.text, "Stage 1 of 3 is done: One. Go on with 'Two'?", "the person is asked about the stage that was done, not a later one");
}

#[test]
fn undoing_one_change_never_takes_half_of_another_change_of_the_same_hand_over_with_it() {
    let mut f = film();
    let job = f.e.hand_over(SCOUT, Part::Film, None, Asks::Never, "").unwrap();
    f.by(SCOUT, rename(f.clips[2], "By Scout")).unwrap();
    // The fourth clip moves two seconds earlier and cuts into the third: this change lies on both clips.
    f.by(SCOUT, Command::MoveClips { ids: vec![f.clips[3]], delta: -60, track_delta: 0, placement: Placement::Overwrite, linked: true }).unwrap();
    let ids: Vec<u64> = f.e.control().since(job, f.e.project()).unwrap().changes.iter().map(|c| c.id).collect();
    let before = f.e.project().clone();
    let e = f.e.undo_change(ids[0]).unwrap_err().to_string();
    assert_eq!(e, "'Change clips' cannot be taken back alone: 'Move clips' by Scout lies partly on the same place (00:00:08:00), and a part of it would go back too. Take that one back: this one goes with it.");
    assert!(Arc::ptr_eq(&before, f.e.project()), "nothing was changed");
    // The larger change goes back and takes the smaller one with it.
    f.e.undo_change(ids[1]).unwrap();
    let s = f.e.control().since(job, f.e.project()).unwrap();
    assert_eq!(s.changes.iter().map(|c| c.verdict).collect::<Vec<_>>(), [Verdict::Undone, Verdict::Undone]);
    assert_eq!(f.name(f.clips[2]), "a.mp4");
    let p = f.e.project().clone();
    let at = |id: Id| p.find_clip(id).map(|(_, _, c)| (c.start, c.duration)).unwrap();
    assert_eq!((at(f.clips[2]), at(f.clips[3])), ((240, 120), (360, 120)));
    // All of a hand-over goes back in one step, also when its changes lie on each other.
    let mut f = film();
    let job = f.e.hand_over(SCOUT, Part::Film, None, Asks::Never, "").unwrap();
    f.by(SCOUT, rename(f.clips[2], "By Scout")).unwrap();
    f.by(SCOUT, Command::MoveClips { ids: vec![f.clips[3]], delta: -60, track_delta: 0, placement: Placement::Overwrite, linked: true }).unwrap();
    assert_eq!(f.e.undo_job(job).unwrap(), (2, 0));
}

#[test]
fn the_refusal_after_the_persons_own_edit_does_not_send_them_to_an_undo_that_cannot_help() {
    let mut f = film();
    let job = f.e.hand_over(SCOUT, Part::Film, None, Asks::Never, "").unwrap();
    f.by(SCOUT, rename(f.clips[0], "By Scout")).unwrap();
    let change = f.e.control().since(job, f.e.project()).unwrap().changes[0].id;
    f.by(PERSON, rename(f.clips[0], "By hand")).unwrap();
    f.e.undo().unwrap();
    let e = f.e.undo_change(change).unwrap_err().to_string();
    assert!(e.contains("you edited there yourself since Scout began") && !e.contains("Undo your own change first"), "{e}");
}

#[test]
fn an_agent_is_shown_its_live_hand_over_and_not_an_older_one_that_is_done() {
    let mut f = film();
    let old = f.e.hand_over(SCOUT, Part::Scene { scene: f.scenes[0] }, None, Asks::StartAndEnd, "").unwrap();
    let new = f.e.hand_over(SCOUT, Part::Scene { scene: f.scenes[1] }, None, Asks::StartAndEnd, "").unwrap();
    f.e.control_mut().tell_stages(SCOUT, &["One".into()]).unwrap();
    let view = f.e.control().view(f.e.project());
    assert_eq!(view.agents.iter().map(|a| (a.job, a.state)).collect::<Vec<_>>(), [(old, WorkState::Done), (new, WorkState::Asking)]);
    let mine = view.of(SCOUT).unwrap();
    assert_eq!((mine.job, mine.question.is_some()), (new, true));
    let _ = f.v;
}
