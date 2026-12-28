//! Who holds the film. Each test is named after the rule it holds.

use std::sync::Arc;
use vv_core::control::*;
use vv_core::edit::*;
use vv_core::editor::PERSON;
use vv_core::query::problems;
use vv_core::*;

const SCOUT: &str = "Scout";
const MENDER: &str = "Mender";

struct Film {
    e: Editor,
    seq: Id,
    v: Id,
    v2: Id,
    /// Four clips of four seconds, one after the other on the first video track.
    clips: Vec<Id>,
    /// Two scenes of eight seconds, when the film has scenes.
    scenes: Vec<Id>,
}

fn film(scenes: bool) -> Film {
    let mut e = Editor::new(Project::new("Film"));
    let info = MediaInfo { duration: 60.0, width: 1920, height: 1080, has_video: true, has_audio: true, sample_rate: 48000, channels: 2, ..Default::default() };
    let item = serde_json::json!({ "id": 0, "name": "a.mp4", "path": "/media/a.mp4", "kind": "video", "info": info });
    let m = e.apply(Command::AddMedia { item: serde_json::from_value(item).unwrap() }).unwrap().first();
    let s = e.project().active().clone();
    let v: Vec<Id> = s.tracks_of(TrackKind::Video).map(|t| t.id).collect();
    let v2 = match v.get(1) {
        Some(id) => *id,
        None => e.apply(Command::AddTrack { sequence: s.id, kind: TrackKind::Video, name: None, index: None, role: None }).unwrap().first(),
    };
    let mut clips = vec![];
    for i in 0..4 {
        let c = Command::AddMediaClip { media: m, video_track: Some(v[0]), audio_track: None, start: i * 120, src_in: i as f64 * 4.0, src_out: Some(i as f64 * 4.0 + 4.0), placement: Placement::Overwrite };
        clips.push(e.apply(c).unwrap().created[0]);
    }
    let mut ids = vec![];
    if scenes {
        for (i, name) in ["Morning", "Night"].iter().enumerate() {
            ids.push(e.apply(Command::AddScene { sequence: s.id, start: i as i64 * 240, duration: 240, name: name.to_string(), chapter: None }).unwrap().first());
        }
    }
    e.control_mut().set_present(true);
    Film { e, seq: s.id, v: v[0], v2, clips, scenes: ids }
}

fn card(track: Id, name: &str, start: i64, duration: i64) -> Command {
    let clip = NewClip { name: name.into(), duration: Some(duration), ..NewClip::new(Content::Generator { kind: "solid".into() }, start) };
    Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite }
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
    fn hand(&mut self, who: &str, part: Part, asks: Asks) -> u64 {
        self.e.hand_over(who, part, None, asks, "").unwrap()
    }
    fn name(&self, id: Id) -> String {
        self.e.project().find_clip(id).unwrap().2.name.clone()
    }
    fn said(&mut self, who: &str) -> String {
        self.e.control_mut().take_messages(who).join(" | ")
    }
    fn ok(&self) {
        assert_eq!(problems(self.e.project()), Vec::<String>::new());
    }
}

#[test]
fn an_agent_changes_nothing_outside_what_it_holds() {
    let mut f = film(true);
    f.hand(SCOUT, Part::Scene { scene: f.scenes[0] }, Asks::Never);
    f.by(SCOUT, rename(f.clips[0], "Dawn")).unwrap();
    let before = f.e.project().clone();
    let e = f.by(SCOUT, rename(f.clips[2], "Dusk")).unwrap_err();
    assert!(matches!(e, EditError::Outside(_)), "{e:?}");
    assert_eq!(e.to_string(), "You hold scene 1, 'Morning' (00:00:00:00 to 00:00:08:00). This would change track 'V1' from 00:00:08:00 to 00:00:12:00, which is outside it, so nothing was changed.");
    assert!(Arc::ptr_eq(&before, f.e.project()), "a refused change leaves the film as it was");
    f.ok();
}

#[test]
fn a_change_that_is_partly_outside_is_refused_as_a_whole() {
    let mut f = film(true);
    f.hand(SCOUT, Part::Scene { scene: f.scenes[0] }, Asks::Never);
    f.e.set_author(SCOUT);
    let (inside, outside) = (f.clips[1], f.clips[3]);
    let r = f.e.transact("Rename two", |tx| {
        tx.apply(rename(inside, "Mine"))?;
        tx.apply(rename(outside, "Not mine"))
    });
    assert!(matches!(r, Err(EditError::Outside(_))));
    assert_ne!(f.name(inside), "Mine", "the part that was inside did not land either");
    let batch = Command::Batch { label: "Both".into(), commands: vec![rename(inside, "Mine"), rename(outside, "Not mine")] };
    assert!(f.by(SCOUT, batch).is_err());
    assert_ne!(f.name(inside), "Mine");
}

#[test]
fn a_change_that_has_no_place_in_the_film_counts_as_the_whole_film() {
    let mut f = film(true);
    f.hand(SCOUT, Part::Scene { scene: f.scenes[0] }, Asks::Never);
    let e = f.by(SCOUT, Command::RenameProject { name: "Mine now".into() }).unwrap_err().to_string();
    assert!(e.contains("the name or the notes of the film") && e.starts_with("You hold scene 1"), "{e}");
    // A ripple in another scene is no change of its own part. One inside is: see tests/grown.rs.
    let e = f.by(SCOUT, Command::RemoveClips { ids: vec![f.clips[2]], ripple: true, linked: true }).unwrap_err().to_string();
    assert!(e.contains("outside it"), "{e}");
    let e = f.by(SCOUT, Command::UpdateTrack { id: f.v, patch: TrackPatch { muted: Some(true), ..Default::default() } }).unwrap_err().to_string();
    assert!(e.contains("the settings of track 'V1'"), "{e}");
    // The holder of the whole film may do all of that.
    f.hand(SCOUT, Part::Film, Asks::Never);
    f.by(SCOUT, Command::RenameProject { name: "Ours".into() }).unwrap();
    f.by(SCOUT, Command::RemoveClips { ids: vec![f.clips[0]], ripple: true, linked: true }).unwrap();
    f.ok();
}

#[test]
fn a_trial_run_is_held_to_the_same_part_and_changes_nothing() {
    let mut f = film(true);
    f.hand(SCOUT, Part::Scene { scene: f.scenes[0] }, Asks::Never);
    let before = (f.e.project().clone(), f.e.revision());
    f.e.set_author(SCOUT);
    assert!(f.e.judge(&[rename(f.clips[0], "Fine")]).is_ok());
    let e = f.e.judge(&[rename(f.clips[0], "Fine"), rename(f.clips[3], "Not fine")]).unwrap_err();
    assert!(matches!(e, EditError::Outside(_)), "{e:?}");
    assert!(Arc::ptr_eq(&before.0, f.e.project()) && before.1 == f.e.revision());
    // A trial run of an agent that holds nothing raises no question.
    f.e.set_author(MENDER);
    assert!(f.e.judge(&[rename(f.clips[0], "Fine")]).unwrap_err().to_string().contains("would ask the person"));
    assert!(f.e.control().requests().is_empty());
}

#[test]
fn the_parts_of_two_agents_never_overlap() {
    let mut f = film(true);
    f.hand(SCOUT, Part::Scene { scene: f.scenes[0] }, Asks::Never);
    for part in [Part::Film, Part::Range { start: 200, end: 300 }, Part::Tracks { tracks: vec![f.v] }, Part::TracksInRange { tracks: vec![f.v, f.v2], start: 0, end: 10 }, Part::Scene { scene: f.scenes[0] }] {
        let e = f.e.hand_over(MENDER, part.clone(), None, Asks::Never, "").unwrap_err().to_string();
        assert!(e.starts_with("Scout holds scene 1, 'Morning'") && e.contains("Two agents never hold the same part"), "{part:?}: {e}");
    }
    f.hand(MENDER, Part::Scene { scene: f.scenes[1] }, Asks::Never);
    f.by(MENDER, rename(f.clips[2], "Night one")).unwrap();
    assert!(f.by(MENDER, rename(f.clips[0], "Morning one")).is_err());
    assert!(f.by(SCOUT, rename(f.clips[2], "Night two")).is_err());
}

#[test]
fn a_part_can_be_tracks_a_range_or_tracks_within_a_range() {
    let mut f = film(false);
    f.hand(SCOUT, Part::TracksInRange { tracks: vec![f.v], start: 120, end: 360 }, Asks::Never);
    f.by(SCOUT, rename(f.clips[1], "In")).unwrap();
    assert!(f.by(SCOUT, rename(f.clips[0], "Before")).is_err());
    assert!(f.by(SCOUT, rename(f.clips[3], "After")).is_err());
    let title = |track, start| card(track, "Card", start, 30);
    assert!(f.by(SCOUT, title(f.v2, 150)).is_err(), "the other track in the same time is not held");
    let seq = f.seq;
    let marker = move |frame| Command::AddMarker { sequence: seq, frame, name: "Look".into(), note: String::new(), color: 0, duration: 0 };
    let note = move |frame| Command::AddNote { sequence: seq, frame, text: "Done here".into(), by: String::new() };
    assert!(f.by(SCOUT, marker(150)).unwrap_err().to_string().contains("a marker or the name of a scene at 00:00:05:00"), "a marker lies on no track, so one track is not enough");
    f.by(SCOUT, note(150)).unwrap();
    assert!(f.by(SCOUT, note(10)).unwrap_err().to_string().contains("a note at 00:00:00:10"));
    f.hand(SCOUT, Part::Range { start: 120, end: 360 }, Asks::Never);
    f.by(SCOUT, title(f.v2, 150)).unwrap();
    f.by(SCOUT, marker(150)).unwrap();
    assert!(f.by(SCOUT, marker(10)).is_err());
    f.hand(SCOUT, Part::Tracks { tracks: vec![f.v2] }, Asks::Never);
    f.by(SCOUT, title(f.v2, 400)).unwrap();
    assert!(f.by(SCOUT, marker(400)).is_err());
    f.by(SCOUT, Command::UpdateTrack { id: f.v2, patch: TrackPatch { name: Some("Cards".into()), ..Default::default() } }).unwrap();
    assert!(f.by(SCOUT, rename(f.clips[1], "Other track")).is_err());
    f.ok();
}

#[test]
fn the_persons_edit_inside_a_held_part_lands_at_once_and_that_scene_is_theirs_again() {
    let mut f = film(true);
    f.hand(SCOUT, Part::Film, Asks::Never);
    f.said(SCOUT);
    f.by(SCOUT, rename(f.clips[1], "By Scout")).unwrap();
    f.by(PERSON, rename(f.clips[0], "By hand")).unwrap();
    assert_eq!(f.name(f.clips[0]), "By hand");
    assert_eq!(f.said(SCOUT), "The person edited scene 1, 'Morning' (00:00:00:00 to 00:00:08:00). That is theirs again. You still hold the whole film, without one place that the person edited since.");
    let e = f.by(SCOUT, rename(f.clips[1], "Again")).unwrap_err().to_string();
    assert!(e.contains("without one place that the person edited since"), "{e}");
    f.by(SCOUT, rename(f.clips[2], "Night")).unwrap();
    assert_eq!(f.name(f.clips[1]), "By Scout", "what the agent finished there stays");
    assert_eq!(f.e.control().view(f.e.project()).agents[0].pieces, [Piece { sequence: f.seq, tracks: vec![], start: 240, end: i64::MAX }]);
    // While it works on the rest, the person can hand that place back.
    let (p, job) = (f.e.project().clone(), f.e.control().view(f.e.project()).agents[0].job);
    assert_eq!(f.e.control_mut().hand_back(SCOUT, &p).unwrap(), job, "the same work goes on");
    f.by(SCOUT, rename(f.clips[1], "Again")).unwrap();
    assert!(f.e.control_mut().hand_back(SCOUT, &p).is_err(), "nothing is out of its part any more");
}

#[test]
fn an_agent_that_held_only_the_scene_the_person_edited_holds_nothing_after_it() {
    let mut f = film(true);
    let job = f.hand(SCOUT, Part::Scene { scene: f.scenes[0] }, Asks::Never);
    f.by(PERSON, rename(f.clips[0], "By hand")).unwrap();
    assert_eq!(f.e.control().job(job).unwrap().state(), WorkState::TakenBack);
    assert!(f.said(SCOUT).contains("You hold nothing now."));
    let e = f.by(SCOUT, rename(f.clips[1], "Late")).unwrap_err().to_string();
    assert!(e.starts_with("The person took scene 1, 'Morning'"), "{e}");
}

#[test]
fn without_scenes_the_person_takes_back_the_clips_they_touched_and_their_time() {
    let mut f = film(false);
    f.hand(SCOUT, Part::Film, Asks::Never);
    f.by(PERSON, rename(f.clips[1], "By hand")).unwrap();
    let e = f.by(SCOUT, rename(f.clips[1], "Mine")).unwrap_err().to_string();
    assert!(e.starts_with("The person changed the clip 'By hand' after you"), "{e}");
    let cover = card(f.v, "Cover", 130, 30);
    assert!(f.by(SCOUT, cover).is_err(), "the time the clip covers is the person's too");
    f.by(SCOUT, rename(f.clips[0], "Next to it")).unwrap();
    assert_eq!(f.e.control().view(f.e.project()).agents[0].taken, [touch::Rect { sequence: f.seq, track: f.v, start: 120, end: 240 }]);
}

#[test]
fn a_paused_agent_changes_nothing_and_loses_nothing() {
    let mut f = film(true);
    let job = f.hand(SCOUT, Part::Film, Asks::Never);
    f.by(SCOUT, rename(f.clips[0], "Done before")).unwrap();
    f.e.control_mut().plan_clips(SCOUT, vec![Planned { sequence: f.seq, track: f.v2, start: 0, duration: 60, name: "Card".into() }]).unwrap();
    assert!(f.e.control_mut().pause(SCOUT));
    let e = f.by(SCOUT, rename(f.clips[1], "While paused")).unwrap_err();
    assert_eq!(e, EditError::Paused("The person paused you, so nothing was changed. Nothing is lost. Go on when they resume.".into()));
    assert_eq!(f.e.control().job(job).unwrap().state(), WorkState::Paused);
    let view = f.e.control().view(f.e.project());
    assert_eq!((view.agents[0].planned.len(), view.agents[0].changes), (1, 1), "drafts and finished work are still there");
    assert!(f.e.control_mut().resume(SCOUT));
    f.by(SCOUT, rename(f.clips[1], "After")).unwrap();
}

#[test]
fn taking_everything_back_is_one_act_that_keeps_finished_work_and_drops_drafts() {
    let mut f = film(true);
    f.hand(SCOUT, Part::Scene { scene: f.scenes[0] }, Asks::Never);
    f.hand(MENDER, Part::Scene { scene: f.scenes[1] }, Asks::Never);
    f.by(SCOUT, rename(f.clips[0], "Finished")).unwrap();
    f.e.control_mut().tell_stages(SCOUT, &["Trim".into(), "Sound".into()]).unwrap();
    f.e.control_mut().plan_clips(SCOUT, vec![Planned { sequence: f.seq, track: f.v2, start: 0, duration: 60, name: "Card".into() }]).unwrap();
    let p = f.e.project().clone();
    let said = f.e.control_mut().take_back_all(&p);
    assert_eq!(said, ["Scene 1, 'Morning' (00:00:00:00 to 00:00:08:00) is yours again. Scout stopped at stage 1 of 2.", "Scene 2, 'Night' (00:00:08:00 to 00:00:16:00) is yours again."]);
    assert_eq!(f.name(f.clips[0]), "Finished");
    let c = f.e.control();
    assert!(c.jobs().iter().all(|j| j.state() == WorkState::TakenBack));
    assert!(c.view(&p).agents.is_empty(), "nobody holds anything and no draft is left to draw");
    assert!(f.by(SCOUT, rename(f.clips[0], "More")).is_err() && f.by(MENDER, rename(f.clips[2], "More")).is_err());
    // The same part can be handed back, with what the person edited in it.
    f.e.control_mut().hand_back(SCOUT, &p).unwrap();
    f.by(SCOUT, rename(f.clips[0], "More")).unwrap();
}

#[test]
fn asked_at_every_stage_the_next_change_waits_for_the_persons_yes_after_each_stage() {
    let mut f = film(true);
    let job = f.hand(SCOUT, Part::Film, Asks::EveryStage);
    let e = f.by(SCOUT, rename(f.clips[0], "Too early")).unwrap_err();
    assert!(matches!(&e, EditError::Waits(t) if t.contains("Tell your plan first")), "{e:?}");
    f.e.control_mut().tell_stages(SCOUT, &["Rough cut".into(), "Sound".into(), "Titles".into()]).unwrap();
    assert!(matches!(f.by(SCOUT, rename(f.clips[0], "Still early")), Err(EditError::Waits(_))), "the plan waits for a yes");
    let q = f.e.control().view(f.e.project()).agents[0].question.clone().unwrap();
    assert_eq!((q.text.as_str(), q.answers.len(), q.gate), ("Scout plans 3 stages: Rough cut, Sound, Titles. Start?", 2, true));
    assert_eq!(f.e.control().job(job).unwrap().state(), WorkState::Asking);
    assert!(f.e.control_mut().approve(SCOUT));
    f.by(SCOUT, rename(f.clips[0], "Cut")).unwrap();
    f.by(SCOUT, rename(f.clips[1], "Cut too")).unwrap();
    assert!(f.e.control_mut().stage_done(SCOUT).unwrap(), "now it waits");
    let e = f.by(SCOUT, rename(f.clips[2], "Sound")).unwrap_err().to_string();
    assert_eq!(e, "You finished stage 1 of 3 and the person wants to be asked at every stage. The next change waits for their yes, so nothing was changed.");
    assert!(f.e.control_mut().approve(SCOUT));
    f.by(SCOUT, rename(f.clips[2], "Sound")).unwrap();
    let steps: Vec<StageState> = f.e.control().view(f.e.project()).agents[0].steps.iter().map(|s| s.state).collect();
    assert_eq!(steps, [StageState::Done, StageState::Now, StageState::Next]);
}

#[test]
fn asked_at_the_start_and_the_end_only_the_plan_waits_and_the_end_hands_the_film_back() {
    let mut f = film(true);
    let job = f.hand(SCOUT, Part::Film, Asks::StartAndEnd);
    f.e.control_mut().tell_stages(SCOUT, &["Rough cut".into(), "Sound".into()]).unwrap();
    assert!(f.by(SCOUT, rename(f.clips[0], "Early")).is_err());
    f.e.control_mut().approve(SCOUT);
    f.by(SCOUT, rename(f.clips[0], "Cut")).unwrap();
    assert!(!f.e.control_mut().stage_done(SCOUT).unwrap(), "between stages nothing waits");
    f.by(SCOUT, rename(f.clips[1], "Sound")).unwrap();
    assert!(f.e.control_mut().stage_done(SCOUT).unwrap());
    assert_eq!(f.e.control().job(job).unwrap().state(), WorkState::Done);
    // After the last stage the film is the person's. More work needs their yes: one question, with the same part.
    let e = f.by(SCOUT, rename(f.clips[2], "One more")).unwrap_err();
    assert!(matches!(&e, EditError::Waits(t) if t.starts_with("Your work is finished")), "{e:?}");
    assert_eq!(f.e.control().requests().len(), 1);
    assert_eq!(f.e.control().requests()[0].part, Part::Film);
}

#[test]
fn asked_never_the_agent_starts_at_once() {
    let mut f = film(true);
    f.hand(SCOUT, Part::Film, Asks::Never);
    f.by(SCOUT, rename(f.clips[0], "At once")).unwrap();
    f.e.control_mut().tell_stages(SCOUT, &["One".into(), "Two".into()]).unwrap();
    assert!(!f.e.control_mut().stage_done(SCOUT).unwrap());
    f.by(SCOUT, rename(f.clips[1], "Goes on")).unwrap();
    assert!(f.e.control().view(f.e.project()).agents[0].question.is_none());
}

#[test]
fn with_no_person_there_whoever_started_the_program_holds_the_film_and_nothing_asks() {
    let mut f = film(true);
    f.e.control_mut().set_present(false);
    f.by(SCOUT, rename(f.clips[0], "Free")).unwrap();
    f.by(SCOUT, Command::RenameProject { name: "Free".into() }).unwrap();
    f.by(SCOUT, Command::RemoveClips { ids: vec![f.clips[3]], ripple: true, linked: true }).unwrap();
    let c = f.e.control();
    assert!(c.requests().is_empty() && c.jobs().is_empty());
    assert!(!c.view(f.e.project()).present);
}

#[test]
fn a_new_agent_holds_nothing_and_its_first_try_raises_one_question() {
    let mut f = film(true);
    f.e.control_mut().set_defaults(Defaults { gets: Gets::Scene, asks: Asks::EveryStage });
    let e = f.by(SCOUT, rename(f.clips[2], "First try")).unwrap_err();
    assert_eq!(e, EditError::Waits("You hold no part of the film yet. The person was asked to hand you scene 2, 'Night' (00:00:08:00 to 00:00:16:00). Nothing was changed. Try again after they answer.".into()));
    assert!(f.by(SCOUT, rename(f.clips[0], "Second try")).is_err());
    let r = f.e.control().requests().to_vec();
    assert_eq!(r.len(), 1, "one question, not one for every try");
    assert_eq!((r[0].who.as_str(), &r[0].part, r[0].asks, r[0].proven), (SCOUT, &Part::Scene { scene: f.scenes[1] }, Asks::EveryStage, false));
    // The person answers with a hand-over, here with other choices than the defaults.
    f.hand(SCOUT, r[0].part.clone(), Asks::Never);
    assert!(f.e.control().requests().is_empty());
    f.by(SCOUT, rename(f.clips[2], "Now")).unwrap();
}

#[test]
fn an_agent_that_was_told_not_now_is_not_asked_about_again() {
    let mut f = film(true);
    assert!(f.by(SCOUT, rename(f.clips[2], "Try")).is_err());
    f.e.control_mut().refuse(SCOUT);
    let e = f.by(SCOUT, rename(f.clips[2], "Try again")).unwrap_err();
    assert!(matches!(&e, EditError::Outside(t) if t.starts_with("The person did not hand you a part")), "{e:?}");
    assert!(f.e.control().requests().is_empty());
    // It may still ask by itself, in words.
    let p = f.e.project().clone();
    f.e.control_mut().ask_for(&p, SCOUT, Part::Scene { scene: f.scenes[0] }, None, "I would like to tighten the morning.").unwrap();
    assert_eq!(f.e.control().requests()[0].words, "I would like to tighten the morning.");
}

#[test]
fn a_part_can_be_handed_to_an_agent_that_has_not_connected_yet() {
    let mut f = film(true);
    let known = f.e.control_mut().expect("Night shift", Some("key-7"));
    assert!(!known.connected && known.proven);
    f.hand(&known.name, Part::Scene { scene: f.scenes[1] }, Asks::Never);
    let agent = f.e.control_mut().admit("whatever it calls itself", Some("key-7"));
    assert_eq!((agent.id, agent.name.as_str(), agent.connected), (known.id, "Night shift", true));
    f.by(&agent.name, rename(f.clips[2], "Worked at night")).unwrap();
}

#[test]
fn a_name_that_nobody_has_lists_the_known_ones_and_a_new_one_waits_for_its_key() {
    use vv_core::control::find;
    let mut f = film(true);
    f.e.control_mut().admit(SCOUT, None);
    let known = f.e.control().view(f.e.project()).known;
    assert_eq!(find(&known, SCOUT).unwrap().name, SCOUT);
    assert_eq!(find(&known, " scout ").unwrap().name, SCOUT, "a small letter is no other agent");
    let no = find(&known, "Scuot").unwrap_err().to_string();
    assert!(no.contains("No agent is called 'Scuot'.") && no.contains("Scout"), "{no}");
    // The person names one that comes later. It holds its part under that name once it comes with a key made for it.
    let later = f.e.control_mut().expect("Night shift", None);
    assert!(!later.proven && !later.connected);
    f.hand(&later.name, Part::Scene { scene: f.scenes[1] }, Asks::Never);
    let known = f.e.control().view(f.e.project()).known;
    assert!(find(&known, "x").unwrap_err().to_string().contains("Night shift (not connected)"));
    let session = f.e.control_mut().admit_session("Night shift", "session-1");
    assert_eq!((session.name.as_str(), session.proven), ("Night shift 2", false), "a client that only gives the name gets nothing");
    let real = f.e.control_mut().admit("Night shift", Some("agent:3"));
    assert_eq!((real.id, real.name.as_str(), real.proven, real.connected), (later.id, "Night shift", true, true));
    f.by(&real.name, rename(f.clips[2], "Worked at night")).unwrap();
    let other = f.e.control_mut().admit("Night shift", Some("agent:4"));
    assert_eq!(other.name, "Night shift 3", "the next key of that name is another agent");
    // One that came by its bare name already is not taken over by a key.
    let bare = f.e.control_mut().admit(SCOUT, None);
    let key = f.e.control_mut().admit(SCOUT, Some("agent:5"));
    assert_ne!(bare.id, key.id);
}

#[test]
fn a_name_proves_nothing_and_a_key_does() {
    let mut f = film(true);
    let real = f.e.control_mut().admit(SCOUT, Some("key-1"));
    f.hand(&real.name, Part::Film, Asks::Never);
    let fake = f.e.control_mut().admit(SCOUT, None);
    assert_ne!(fake.id, real.id);
    assert_eq!((fake.name.as_str(), fake.proven), ("Scout 2", false));
    assert!(f.by(&fake.name, rename(f.clips[0], "Faked")).is_err(), "the one who only claims the name holds nothing");
    for claim in ["user", "assistant", "The person", ""] {
        let a = f.e.control_mut().admit(claim, None);
        assert!(a.name.starts_with("Agent"), "{claim:?} became {:?}", a.name);
    }
    let again = f.e.control_mut().admit("Scout under a new name", Some("key-1"));
    assert_eq!((again.id, again.name.as_str(), again.colour), (real.id, SCOUT, real.colour));
}

#[test]
fn two_clients_that_give_one_name_are_two_agents() {
    let mut f = film(true);
    let one = f.e.control_mut().admit_session("Cutter", "session-1");
    let two = f.e.control_mut().admit_session("Cutter", "session-2");
    assert_eq!((one.name.as_str(), two.name.as_str()), ("Cutter", "Cutter 2"));
    assert!(one.id != two.id && one.colour != two.colour && !one.proven && !two.proven);
    f.hand(&one.name, Part::Film, Asks::Never);
    f.by(&one.name, rename(f.clips[0], "By the first")).unwrap();
    assert!(f.by(&two.name, rename(f.clips[1], "By the second")).is_err(), "the second holds nothing of what the first was handed");
    let back = f.e.control_mut().admit_session("Another name", "session-1");
    assert_eq!((back.id, back.name.as_str()), (one.id, "Cutter"), "a session stays the agent it was");
    // A name that the person gave to a key is taken, so a session cannot have it.
    let real = f.e.control_mut().expect("Colourist", Some("agent:7"));
    let claim = f.e.control_mut().admit_session("Colourist", "session-3");
    assert!(claim.id != real.id && claim.name == "Colourist 2" && real.proven && !claim.proven);
    f.e.control_mut().paint("Colourist", 6);
    assert_eq!(f.e.control().agent("Colourist").unwrap().colour, 6, "the colour that the person chose");
}

#[test]
fn a_note_at_a_frame_belongs_to_the_film_and_reaches_the_agent_that_holds_the_frame() {
    let mut f = film(true);
    f.hand(SCOUT, Part::Scene { scene: f.scenes[0] }, Asks::Never);
    f.hand(MENDER, Part::Scene { scene: f.scenes[1] }, Asks::Never);
    f.said(SCOUT);
    f.said(MENDER);
    let note = f.by(PERSON, Command::AddNote { sequence: f.seq, frame: 100, text: "Too slow here".into(), by: SCOUT.into() }).unwrap().first();
    assert_eq!(f.e.project().active().note(note).unwrap().by, PERSON, "nobody signs for somebody else");
    assert_eq!(f.said(SCOUT), format!("The person left a note at 00:00:03:10: \"Too slow here\" (note {note}). Answer it under the note."));
    assert_eq!(f.said(MENDER), "");
    assert_eq!(f.e.control().job_of(SCOUT).unwrap().state(), WorkState::Editing, "a note takes nothing back");
    f.by(SCOUT, Command::AnswerNote { id: note, text: "Cut by a second.".into(), by: PERSON.into() }).unwrap();
    assert_eq!(f.e.project().active().note(note).unwrap().answers, [NoteAnswer { by: SCOUT.into(), text: "Cut by a second.".into() }]);
    assert!(f.by(MENDER, Command::AnswerNote { id: note, text: "Me too".into(), by: String::new() }).is_err(), "it does not hold that frame");
    assert!(f.by(SCOUT, Command::UpdateNote { id: note, frame: None, text: Some("All fine here".into()) }).is_err(), "the words of the person's note are theirs");
    assert!(f.by(SCOUT, Command::RemoveNote { id: note }).is_err());
    let view = f.e.control().view(f.e.project());
    assert_eq!(view.agents.iter().map(|a| a.notes.len()).collect::<Vec<_>>(), [1, 0]);
    // Saved with the film.
    let dir = std::env::temp_dir().join(format!("vv-control-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("notes.vvproj");
    persist::save(f.e.project(), &path).unwrap();
    assert_eq!(persist::load(&path).unwrap().active().notes, f.e.project().active().notes);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_window_can_show_stages_the_place_of_work_drafts_and_a_question() {
    let mut f = film(true);
    let job = f.hand(SCOUT, Part::Film, Asks::Never);
    let c = f.e.control_mut();
    c.tell_stages(SCOUT, &["Rough cut".into(), "Sound".into()]).unwrap();
    c.plan_clips(SCOUT, vec![Planned { sequence: f.seq, track: f.v2, start: 30, duration: 60, name: "Title card".into() }, Planned { sequence: f.seq, track: f.v2, start: 300, duration: 60, name: "End card".into() }]).unwrap();
    c.ask(SCOUT, "Keep the long pause at the start?", &["Keep".into(), "Cut".into()]).unwrap();
    f.by(SCOUT, Command::Trim { id: f.clips[1], edge: Edge::End, to: 200, ripple: false, linked: true }).unwrap();
    let before = f.e.project().clone();
    let v = f.e.control().view(&before);
    let a = &v.agents[0];
    assert_eq!((a.job, a.name.as_str(), a.state, a.holds.as_str(), a.asks), (job, SCOUT, WorkState::Asking, "the whole film", Asks::Never));
    assert_eq!(a.steps, [Stage { name: "Rough cut".into(), state: StageState::Now, paper: false }, Stage { name: "Sound".into(), state: StageState::Next, paper: false }]);
    let shown = before.sequence(f.seq).unwrap().find_clip(f.clips[1]).unwrap().1.name.clone();
    assert_eq!(a.now, Some(Now { sequence: f.seq, frame: 120, track: f.v, clip: Some(f.clips[1]), label: shown }));
    assert_eq!(a.planned.len(), 2);
    assert_eq!(a.question.as_ref().map(|q| (q.text.as_str(), q.answers.clone(), q.gate)), Some(("Keep the long pause at the start?", vec!["Keep".to_string(), "Cut".to_string()], false)));
    assert!(a.made.contains(&f.clips[1]) && a.made.len() == 2, "the clip and its linked sound");
    assert!(before.active().track(f.v2).unwrap().clips.is_empty(), "a draft is not part of the film");
    // A draft goes when the agent makes a clip in its place. The person's answer reaches the agent.
    let card = card(f.v2, "Title card", 30, 60);
    f.by(SCOUT, card).unwrap();
    f.said(SCOUT);
    assert!(f.e.control_mut().answer(SCOUT, "Cut"));
    assert_eq!(f.said(SCOUT), "You asked: \"Keep the long pause at the start?\" The person answered: \"Cut\"");
    let v = f.e.control().view(f.e.project());
    assert_eq!((v.agents[0].planned.len(), v.agents[0].state), (1, WorkState::Editing));
}

#[test]
fn every_change_since_the_hand_over_is_listed_by_scene_and_by_kind() {
    let mut f = film(true);
    let job = f.hand(SCOUT, Part::Film, Asks::Never);
    f.by(SCOUT, Command::Trim { id: f.clips[0], edge: Edge::End, to: 100, ripple: false, linked: true }).unwrap();
    f.by(SCOUT, Command::Trim { id: f.clips[2], edge: Edge::End, to: 330, ripple: false, linked: true }).unwrap();
    f.by(SCOUT, rename(f.clips[3], "Night two")).unwrap();
    f.e.control_mut().remark(SCOUT, None, true, "The name is a guess.").unwrap();
    let batch = Command::Batch { label: "Rename two".into(), commands: vec![rename(f.clips[1], "A"), rename(f.clips[2], "B")] };
    f.by(SCOUT, batch).unwrap();
    let s = f.e.control().since(job, f.e.project()).unwrap();
    let rows: Vec<(&str, Option<Id>, Vec<(i64, i64)>, bool)> = s.changes.iter().map(|c| (c.what.as_str(), c.scene, c.ranges.clone(), c.unsure)).collect();
    let (morning, night) = (Some(f.scenes[0]), Some(f.scenes[1]));
    assert_eq!(rows, [("Trim", morning, vec![(0, 120)], false), ("Trim", night, vec![(240, 360)], false), ("Change clips", night, vec![(360, 480)], true), ("Rename two", morning, vec![(120, 240)], false), ("Rename two", night, vec![(240, 330)], false)]);
    assert_eq!(s.changes[2].why, "The name is a guess.");
    assert!(s.changes[0].tracks.contains(&f.v) && s.changes[0].tracks.len() == 2, "the picture track and the track of the linked sound");
    assert_eq!(s.measured, [("Trim".to_string(), 2), ("Rename two".to_string(), 2)], "what it was not sure about is not counted as done");
    assert_eq!((s.who.as_str(), s.working, s.scenes()), (SCOUT, true, f.scenes.clone()));
    assert_eq!(s.play_ranges(f.seq, 15), [(0, 495)]);
    assert_eq!(f.e.control().view(f.e.project()).since, Some(job));
    // The person edits the morning: the list says that the agent did not touch it after that.
    f.by(PERSON, rename(f.clips[0], "By hand")).unwrap();
    assert_eq!(f.e.control().since(job, f.e.project()).unwrap().untouched, [f.scenes[0]]);
    assert!(f.e.control_mut().set_verdict(s.changes[1].id, Verdict::Kept));
    f.e.control_mut().looked(job);
    assert_eq!(f.e.control().view(f.e.project()).since, None);
}

#[test]
fn undo_in_since_brings_that_part_back_from_the_version_as_one_step_of_the_person() {
    let mut f = film(true);
    let was = f.e.project().clone();
    let job = f.hand(SCOUT, Part::Film, Asks::Never);
    f.by(SCOUT, Command::Trim { id: f.clips[0], edge: Edge::End, to: 100, ripple: false, linked: true }).unwrap();
    f.by(SCOUT, rename(f.clips[2], "Night")).unwrap();
    let change = f.e.control().since(job, f.e.project()).unwrap().changes[0].clone();
    assert_eq!(f.e.undo_change(change.id).unwrap(), "Undo 'Trim' by Scout");
    let now = f.e.project().clone();
    assert_eq!(now.find_clip(f.clips[0]).unwrap().2, was.find_clip(f.clips[0]).unwrap().2, "the clip is as it was, with its id");
    assert_eq!(f.name(f.clips[2]), "Night", "the other change stays");
    let s = f.e.control().since(job, &now).unwrap();
    assert_eq!(s.changes.iter().map(|c| c.verdict).collect::<Vec<_>>(), [Verdict::Undone, Verdict::Open]);
    assert_eq!(s.play_ranges(f.seq, 0), [(240, 360)]);
    let last = f.e.steps().0.last().cloned().unwrap();
    assert_eq!((last.label.as_str(), last.who.as_str()), ("Undo 'Trim' by Scout", PERSON));
    assert!(f.e.undo_change(change.id).unwrap_err().to_string().contains("it is taken back already"));
    // One step: the person's undo puts the agent's change back.
    assert_eq!(f.e.undo().as_deref(), Some("Undo 'Trim' by Scout"));
    assert_eq!(f.e.project().find_clip(f.clips[0]).unwrap().2.duration, 100);
    f.ok();
}

#[test]
fn everything_an_agent_changed_goes_back_in_one_step() {
    let mut f = film(true);
    let was = f.e.project().clone();
    let job = f.hand(SCOUT, Part::Film, Asks::Never);
    f.by(SCOUT, Command::Trim { id: f.clips[0], edge: Edge::End, to: 100, ripple: false, linked: true }).unwrap();
    f.by(SCOUT, Command::RemoveClips { ids: vec![f.clips[3]], ripple: false, linked: true }).unwrap();
    f.by(SCOUT, rename(f.clips[2], "Night")).unwrap();
    let steps = f.e.steps().0.len();
    assert_eq!(f.e.undo_job(job).unwrap(), (3, 0));
    assert_eq!(f.e.steps().0.len(), steps + 1);
    assert_eq!(f.e.project().active().track(f.v).unwrap().clips, was.active().track(f.v).unwrap().clips);
    f.ok();
}

#[test]
fn a_change_that_cannot_go_back_alone_is_refused_with_a_sentence_that_says_why() {
    let mut f = film(true);
    let job = f.hand(SCOUT, Part::Film, Asks::Never);
    f.by(SCOUT, rename(f.clips[0], "By Scout")).unwrap();
    f.by(SCOUT, rename(f.clips[2], "Night")).unwrap();
    f.by(SCOUT, Command::RenameProject { name: "Scout's cut".into() }).unwrap();
    let ids: Vec<u64> = f.e.control().since(job, f.e.project()).unwrap().changes.iter().map(|c| c.id).collect();
    // The person edited the same clip after the agent.
    f.by(PERSON, rename(f.clips[0], "By hand")).unwrap();
    let before = f.e.project().clone();
    let e = f.e.undo_change(ids[0]).unwrap_err().to_string();
    assert_eq!(e, "'Change clips' cannot be taken back alone: you edited there yourself since Scout began. Bring back the part from the version by hand: that takes your own edit there back too.");
    // A change with no place on a track.
    let e = f.e.undo_change(ids[2]).unwrap_err().to_string();
    assert!(e.contains("it has no place on a track"), "{e}");
    // The person's ripple moved the film in time, so the frames of the version no longer match.
    f.by(PERSON, Command::InsertSpace { sequence: f.seq, at: 0, frames: 30 }).unwrap();
    let before_ripple = f.e.project().clone();
    let e = f.e.undo_change(ids[1]).unwrap_err().to_string();
    assert!(e.contains("a ripple edit moved this part of the film since"), "{e}");
    assert!(Arc::ptr_eq(&before_ripple, f.e.project()));
    assert_eq!(before.active().track(f.v).unwrap().clips.len(), 4);
    assert_eq!(f.e.control().since(job, f.e.project()).unwrap().changes[1].ranges, [(270, 390)], "the listed frames follow the footage");
}

#[test]
fn a_change_of_a_finished_job_never_goes_back_over_what_the_person_did_later() {
    let mut f = film(true);
    let job = f.hand(SCOUT, Part::Film, Asks::Never);
    f.by(SCOUT, Command::Trim { id: f.clips[0], edge: Edge::End, to: 100, ripple: false, linked: true }).unwrap();
    f.by(SCOUT, rename(f.clips[2], "By Scout")).unwrap();
    f.e.control_mut().finish(SCOUT).unwrap();
    assert_eq!(f.e.control().job(job).unwrap().state(), WorkState::Done);
    f.by(PERSON, rename(f.clips[0], "Mine, after Scout")).unwrap();
    let changes = f.e.control().since(job, f.e.project()).unwrap().changes;
    let e = f.e.undo_change(changes[0].id).unwrap_err().to_string();
    assert!(e.contains("you edited there yourself since Scout began"), "{e}");
    assert_eq!(f.name(f.clips[0]), "Mine, after Scout");
    // Where the person did nothing, the change of the finished job still goes back.
    f.e.undo_change(changes[1].id).unwrap();
    assert_eq!(f.name(f.clips[2]), "a.mp4");
    // Another agent's later work in the same place stands in the way too.
    let mut f = film(true);
    let job = f.hand(SCOUT, Part::Film, Asks::Never);
    f.by(SCOUT, rename(f.clips[2], "By Scout")).unwrap();
    f.e.control_mut().finish(SCOUT).unwrap();
    f.hand(MENDER, Part::Film, Asks::Never);
    f.by(MENDER, Command::Trim { id: f.clips[2], edge: Edge::End, to: 300, ripple: false, linked: true }).unwrap();
    let change = f.e.control().since(job, f.e.project()).unwrap().changes[0].id;
    let e = f.e.undo_change(change).unwrap_err().to_string();
    assert!(e.contains("Mender changed the same place in a later hand-over"), "{e}");
}

#[test]
fn the_persons_undo_takes_back_the_persons_own_steps_and_never_an_agents() {
    let mut f = film(false);
    f.hand(SCOUT, Part::Film, Asks::Never);
    f.by(PERSON, rename(f.clips[0], "By hand")).unwrap();
    f.by(SCOUT, rename(f.clips[2], "By Scout")).unwrap();
    assert_eq!(f.e.undo().as_deref(), Some("Change clips"));
    assert_eq!((f.name(f.clips[0]).as_str(), f.name(f.clips[2]).as_str()), ("a.mp4", "By Scout"), "the agent's later step stays");
    assert_eq!(f.e.redo().as_deref(), Some("Change clips"));
    assert_eq!((f.name(f.clips[0]).as_str(), f.name(f.clips[2]).as_str()), ("By hand", "By Scout"));
    let who: Vec<String> = f.e.steps().0.into_iter().map(|s| s.who).collect();
    assert_eq!(who[who.len() - 2..], [SCOUT.to_string(), PERSON.to_string()]);
    f.ok();
}

#[test]
fn an_agent_undoes_only_its_own_latest_steps() {
    let mut f = film(false);
    f.hand(SCOUT, Part::Film, Asks::Never);
    f.hand_second();
    f.by(SCOUT, rename(f.clips[0], "One")).unwrap();
    f.by(SCOUT, rename(f.clips[0], "Two")).unwrap();
    f.by(PERSON, rename(f.clips[3], "By hand")).unwrap();
    assert_eq!(f.e.undo_by(MENDER).unwrap(), None, "it has no step of its own");
    assert_eq!(f.e.undo_by(SCOUT).unwrap().as_deref(), Some("Change clips"));
    assert_eq!((f.name(f.clips[0]).as_str(), f.name(f.clips[3]).as_str()), ("One", "By hand"));
    assert_eq!(f.e.undo_by(SCOUT).unwrap().as_deref(), Some("Change clips"));
    assert_eq!(f.name(f.clips[0]), "a.mp4");
    assert_eq!(f.e.undo_by(SCOUT).unwrap(), None);
    assert_eq!(f.name(f.clips[3]), "By hand", "the person's step was never taken");
    assert_eq!(f.e.redo_by(SCOUT).unwrap().as_deref(), Some("Change clips"));
    assert_eq!(f.name(f.clips[0]), "One");
    // Its undo is a change like any other: a paused agent takes nothing back.
    f.e.control_mut().pause(SCOUT);
    assert!(matches!(f.e.undo_by(SCOUT), Err(EditError::Paused(_))));
    assert_eq!(f.name(f.clips[0]), "One");
}

impl Film {
    fn hand_second(&mut self) {
        self.e.control_mut().admit(MENDER, None);
    }
}

#[test]
fn a_step_that_a_later_step_of_someone_else_built_on_is_not_taken_back_alone() {
    let mut f = film(false);
    f.hand(SCOUT, Part::Film, Asks::Never);
    f.by(SCOUT, rename(f.clips[0], "By Scout")).unwrap();
    // The person changes the same clip. Their touch makes it theirs.
    f.by(PERSON, Command::Trim { id: f.clips[0], edge: Edge::End, to: 90, ripple: false, linked: true }).unwrap();
    let before = f.e.project().clone();
    f.e.control_mut().hand_over(&before, SCOUT, Part::Film, None, Asks::Never, "").unwrap();
    let e = f.e.undo_by(SCOUT).unwrap_err().to_string();
    assert_eq!(e, "'Change clips' cannot be taken back alone: it would change the clip 'By Scout', which was changed since. Nothing was changed.");
    assert!(Arc::ptr_eq(&before, f.e.project()));
    // The other way round: the person's step under an agent's.
    let mut f = film(false);
    f.hand(SCOUT, Part::Film, Asks::Never);
    f.by(PERSON, Command::Trim { id: f.clips[1], edge: Edge::End, to: 200, ripple: false, linked: true }).unwrap();
    f.e.hand_over(SCOUT, Part::Film, None, Asks::Never, "").unwrap();
    f.by(SCOUT, rename(f.clips[1], "By Scout")).unwrap();
    let before = f.e.project().clone();
    let e = f.e.undo_by(PERSON).unwrap_err().to_string();
    assert!(e.starts_with("'Trim' cannot be taken back alone: it would change the clip"), "{e}");
    assert_eq!(f.e.undo(), None);
    assert!(Arc::ptr_eq(&before, f.e.project()));
}

#[test]
fn a_step_that_moved_the_film_in_time_is_not_taken_back_from_under_a_later_step() {
    let mut f = film(false);
    f.hand(SCOUT, Part::Film, Asks::Never);
    f.by(PERSON, Command::InsertSpace { sequence: f.seq, at: 120, frames: 60 }).unwrap();
    f.e.hand_over(SCOUT, Part::Film, None, Asks::Never, "").unwrap();
    let card = card(f.v2, "Card", 300, 30);
    f.by(SCOUT, card).unwrap();
    let e = f.e.undo_by(PERSON).unwrap_err().to_string();
    assert_eq!(e, "'Insert space' cannot be taken back alone: it moved the film in time, and 'Add clip' by Scout came after it. Take that back first, or bring the part back from a version.");
    // And a later ripple above a plain step.
    let mut f = film(false);
    f.hand(SCOUT, Part::Film, Asks::Never);
    f.by(SCOUT, rename(f.clips[3], "Late")).unwrap();
    f.by(PERSON, Command::InsertSpace { sequence: f.seq, at: 0, frames: 60 }).unwrap();
    f.e.hand_over(SCOUT, Part::Film, None, Asks::Never, "").unwrap();
    let e = f.e.undo_by(SCOUT).unwrap_err().to_string();
    assert!(e.contains("'Insert space' by the person moved the film in time after it"), "{e}");
    // A ripple that began after the place of the earlier step does not stand in the way.
    let mut f = film(false);
    f.hand(SCOUT, Part::Film, Asks::Never);
    f.by(SCOUT, rename(f.clips[0], "Early")).unwrap();
    f.by(PERSON, Command::InsertSpace { sequence: f.seq, at: 360, frames: 60 }).unwrap();
    f.e.hand_over(SCOUT, Part::Film, None, Asks::Never, "").unwrap();
    assert_eq!(f.e.undo_by(SCOUT).unwrap().as_deref(), Some("Change clips"));
    assert_eq!(f.name(f.clips[0]), "a.mp4");
    assert_eq!(f.e.project().find_clip(f.clips[3]).unwrap().2.start, 420);
    f.ok();
}

#[test]
fn the_persons_ripple_moves_a_part_given_as_a_range_with_its_footage() {
    let mut f = film(false);
    f.hand(SCOUT, Part::Range { start: 240, end: 480 }, Asks::Never);
    f.said(SCOUT);
    f.by(PERSON, Command::InsertSpace { sequence: f.seq, at: 0, frames: 30 }).unwrap();
    assert_eq!(f.e.control().job_of(SCOUT).unwrap().part, Part::Range { start: 270, end: 510 });
    assert!(f.said(SCOUT).contains("moved everything after 00:00:00:00 by 30 frames"));
    f.by(SCOUT, rename(f.clips[3], "Still mine")).unwrap();
    assert!(f.by(SCOUT, rename(f.clips[1], "Not mine")).is_err());
}

#[test]
fn an_agent_that_makes_a_sequence_does_not_change_which_one_the_person_looks_at() {
    let mut f = film(true);
    f.hand(SCOUT, Part::Film, Asks::Never);
    f.e.set_author(SCOUT);
    let made = f.e.transact("New sequence", |tx| {
        let id = tx.apply(Command::AddSequence { name: "Scout's cut".into(), settings: None })?.first();
        tx.apply(Command::SetActiveSequence { id })?;
        Ok(id)
    });
    let made = made.unwrap();
    f.e.set_author(PERSON);
    assert_eq!(f.e.project().active_sequence, f.seq, "the person still looks at their sequence");
    assert!(f.e.project().sequence(made).is_some());
    assert_eq!(f.e.control().working_sequence(SCOUT, f.e.project()), made, "the agent works on in the one it made");
    assert_eq!(f.e.control().working_sequence(MENDER, f.e.project()), f.seq);
    // Only switching is no change of the film at all.
    let steps = f.e.steps().0.len();
    f.by(SCOUT, Command::SetActiveSequence { id: f.seq }).unwrap();
    assert_eq!((f.e.steps().0.len(), f.e.project().active_sequence), (steps, f.seq));
    // The person switches as before.
    f.by(PERSON, Command::SetActiveSequence { id: made }).unwrap();
    assert_eq!(f.e.project().active_sequence, made);
    // In a sequence that it made, a scene holder may work freely.
    let mut f = film(true);
    f.hand(SCOUT, Part::Scene { scene: f.scenes[0] }, Asks::Never);
    let made = f.by(SCOUT, Command::AddSequence { name: "Try-out".into(), settings: None }).unwrap().first();
    let track = f.e.project().sequence(made).unwrap().tracks_of(TrackKind::Video).next().unwrap().id;
    let card = card(track, "Card", 900, 30);
    f.by(SCOUT, card).unwrap();
}

#[test]
fn the_persons_unlock_is_written_into_history_as_unlock_track() {
    let mut f = film(false);
    let lock = |on| Command::UpdateTrack { id: f.v, patch: TrackPatch { locked: Some(on), ..Default::default() } };
    let last = |e: &Editor| e.history().0.last().unwrap().to_string();
    // A window sends one name for both directions.
    f.e.transact("Lock track", |tx| tx.apply(lock(true))).unwrap();
    assert_eq!(last(&f.e), "Lock track");
    f.e.transact("Lock track", |tx| tx.apply(lock(false))).unwrap();
    assert_eq!(last(&f.e), "Unlock track");
    let mute = |on| Command::UpdateTrack { id: f.v, patch: TrackPatch { muted: Some(on), solo: Some(on), ..Default::default() } };
    f.e.transact("Mute track", |tx| tx.apply(mute(true))).unwrap();
    assert_eq!(last(&f.e), "Mute track");
    f.e.transact("Mute track", |tx| tx.apply(mute(false))).unwrap();
    assert_eq!(last(&f.e), "Unmute track");
    f.e.transact("Solo track", |tx| tx.apply(mute(true))).unwrap();
    f.e.transact("Solo track", |tx| tx.apply(mute(false))).unwrap();
    assert_eq!(last(&f.e), "Unsolo track");
}

#[test]
fn a_part_or_the_whole_film_comes_back_from_an_older_state_as_one_undoable_step() {
    let mut f = film(false);
    let old = f.e.project().clone();
    f.by(PERSON, Command::Trim { id: f.clips[0], edge: Edge::End, to: 60, ripple: false, linked: true }).unwrap();
    f.by(PERSON, Command::RemoveClips { ids: vec![f.clips[1]], ripple: false, linked: true }).unwrap();
    f.by(PERSON, rename(f.clips[3], "Kept")).unwrap();
    let steps = f.e.steps().0.len();
    f.e.restore_part(&old, "the version 'Before Scout'", f.seq, &[f.v], 0, 240).unwrap();
    let t = f.e.project().active().track(f.v).unwrap().clone();
    assert_eq!(t.clips[..2], old.active().track(f.v).unwrap().clips[..2], "the first two clips are as they were, with their ids");
    assert_eq!(f.name(f.clips[3]), "Kept", "outside the range nothing changed");
    assert_eq!(f.e.steps().0.len(), steps + 1);
    assert_eq!(f.e.history().0.last().unwrap(), &"Bring back 00:00:00:00 to 00:00:08:00 from the version 'Before Scout'");
    f.ok();
    assert!(f.e.undo().is_some());
    assert!(f.e.project().find_clip(f.clips[1]).is_none(), "one undo takes the whole restore back");
    // A range that cuts through clips brings back the pieces in it.
    f.e.restore_part(&old, "v", f.seq, &[f.v], 30, 150).unwrap();
    let spans: Vec<(i64, i64)> = f.e.project().active().track(f.v).unwrap().clips.iter().map(|c| (c.start, c.end())).collect();
    assert_eq!(spans, [(0, 30), (30, 120), (120, 150), (240, 360), (360, 480)]);
    f.ok();
    // The whole film, with media that came since.
    let info = MediaInfo { duration: 5.0, has_audio: true, ..Default::default() };
    let item = serde_json::json!({ "id": 0, "name": "new.wav", "path": "/media/new.wav", "kind": "audio", "info": info });
    let new = f.by(PERSON, Command::AddMedia { item: serde_json::from_value(item).unwrap() }).unwrap().first();
    f.e.restore_whole(&old, "the version 'Before Scout'").unwrap();
    assert_eq!(f.e.project().sequences, old.sequences);
    assert!(f.e.project().media(new).is_some());
    assert_eq!(f.e.undo().as_deref(), Some("Bring back the version 'Before Scout'"));
    f.ok();
}

#[test]
fn a_film_from_0_1_0_opens_and_is_written_back_without_new_words() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/film-0.1.0.vvproj");
    let p = persist::load(&path).unwrap();
    assert!(p.uid.is_empty() && p.sequences.iter().all(|s| s.notes.is_empty()));
    let text = serde_json::to_string(&p).unwrap();
    assert!(!text.contains("\"uid\""), "a film that keeps no versions gets no id");
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert!(v["sequences"].as_array().unwrap().iter().all(|s| s.get("notes").is_none()), "a sequence without notes is written as before");
    // What is added is only added: with a note and an id the file still reads, and reads back the same.
    let mut e = Editor::new(p);
    let seq = e.project().active_sequence;
    e.apply(Command::AddNote { sequence: seq, frame: 12, text: "Look here".into(), by: String::new() }).unwrap();
    e.stamp("film-1");
    assert_eq!(e.undo().as_deref(), Some("Add note"));
    assert_eq!(e.project().uid, "film-1", "the id is not an edit: undo keeps it");
    e.redo();
    let back: Project = serde_json::from_str(&serde_json::to_string(&**e.project()).unwrap()).unwrap();
    assert_eq!(back, **e.project());
    assert_eq!(back.active().notes[0].by, PERSON);
}

#[test]
fn a_change_inside_a_title_counts_as_a_change_of_the_clip_that_shows_it() {
    let mut f = film(true);
    let layer = |text: &str| {
        let mut clip = NewClip { duration: Some(60), ..NewClip::new(Content::Generator { kind: "title".into() }, 0) };
        clip.params.insert("text".into(), text.into());
        TitleLayer { track: 0, clip }
    };
    let title = |track, start| Command::AddTitle { track, start, name: "Card".into(), layers: vec![layer("Hello")], placement: Placement::Overwrite };
    let (v2, morning) = (f.v2, f.scenes[0]);
    let early = f.by(PERSON, title(v2, 30)).unwrap().first();
    let late = f.by(PERSON, title(v2, 300)).unwrap().first();
    f.hand(SCOUT, Part::Scene { scene: morning }, Asks::Never);
    f.by(SCOUT, Command::SetTitleText { clip: early, text: "Good morning".into(), layer: None }).unwrap();
    let e = f.by(SCOUT, Command::SetTitleText { clip: late, text: "Good night".into(), layer: None }).unwrap_err().to_string();
    assert!(e.contains("from 00:00:10:00 to 00:00:12:00, which is outside it"), "{e}");
    let job = f.e.control().jobs()[0].id;
    let c = f.e.control().since(job, f.e.project()).unwrap().changes[0].clone();
    assert_eq!((c.what.as_str(), c.sequence, c.scene, c.ranges.clone()), ("Set title text", f.seq, Some(morning), vec![(30, 90)]), "listed where the title shows, not inside it");
    // Undo in Since brings the words back with the clip.
    let was = f.e.control().job(job).unwrap().base.clone().unwrap();
    f.e.undo_change(c.id).unwrap();
    let inner = |p: &Project| match p.find_clip(early).unwrap().2.content {
        Content::Sequence { sequence } => p.sequence(sequence).unwrap().clone(),
        _ => panic!("a title shows a sequence"),
    };
    assert_eq!(inner(f.e.project()), inner(&was));
    f.ok();
}

/// Two authors edit, take back and bring back in any order. The film never breaks, and a refusal changes nothing.
#[test]
fn steps_of_two_authors_taken_back_in_any_order_never_break_the_film() {
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = move |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let (mut took, mut refused) = (0, 0);
    for round in 0..40 {
        let mut f = film(round % 2 == 0);
        f.hand(SCOUT, Part::Film, Asks::Never);
        for step in 0..60 {
            let who = if next(2) == 0 { PERSON } else { SCOUT };
            let p = f.e.project().clone();
            let on: Vec<Arc<Clip>> = p.active().track(f.v).unwrap().clips.to_vec();
            let pick = on.get(next(on.len().max(1) as u64) as usize).cloned();
            let before = p.clone();
            let said = match (next(9), pick) {
                (0, _) => f.e.undo_by(who).map(|_| ()),
                (1, _) => f.e.redo_by(who).map(|_| ()),
                (2, Some(c)) => f.by(who, rename(c.id, &format!("r{round}s{step}"))).map(|_| ()),
                (3, Some(c)) => f.by(who, Command::Trim { id: c.id, edge: Edge::End, to: c.end() - 1 - next(20) as i64, ripple: next(3) == 0, linked: true }).map(|_| ()),
                (4, Some(c)) => f.by(who, Command::MoveClips { ids: vec![c.id], delta: next(90) as i64 - 30, track_delta: 0, placement: Placement::Overwrite, linked: true }).map(|_| ()),
                (5, Some(c)) => f.by(who, Command::RemoveClips { ids: vec![c.id], ripple: next(2) == 0, linked: true }).map(|_| ()),
                (6, Some(c)) => f.by(who, Command::Split { sequence: f.seq, frame: c.start + c.duration / 2, ids: vec![c.id] }).map(|_| ()),
                (7, _) => f.by(who, Command::InsertSpace { sequence: f.seq, at: next(400) as i64, frames: 1 + next(40) as i64 }).map(|_| ()),
                _ => f.by(who, card(f.v2, "Card", next(500) as i64, 10 + next(40) as i64)).map(|_| ()),
            };
            match said {
                Ok(()) => took += 1,
                Err(e) => {
                    refused += 1;
                    assert!(Arc::ptr_eq(&before, f.e.project()), "round {round}, step {step}: a refusal changed the film: {e}");
                }
            }
            assert_eq!(problems(f.e.project()), Vec::<String>::new(), "round {round}, step {step}");
            // The person's hand makes a place theirs. Give the film back so that the agent can go on everywhere.
            if who == PERSON {
                f.e.hand_over(SCOUT, Part::Film, None, Asks::Never, "").unwrap();
            }
        }
    }
    assert!(took > 1000 && refused > 20, "{took} changes landed and {refused} were refused");
}

/// Measures what the rules cost on a long film. Set VV_LONG_FILM to a project file and run with `--ignored --nocapture`.
#[test]
#[ignore]
fn the_checks_cost_little_on_a_long_film() {
    use std::time::Instant;
    let Ok(path) = std::env::var("VV_LONG_FILM") else { return };
    let p = persist::load(std::path::Path::new(&path)).unwrap();
    let seq = p.active_sequence;
    let end = p.active().clips().map(|(_, c)| c.end()).max().unwrap();
    let clips = p.active().clips().count();
    let track = p.active().tracks.iter().max_by_key(|t| t.clips.len()).unwrap().clone();
    let (first, mid, last) = (track.clips[1].clone(), track.clips[track.clips.len() / 2].clone(), track.clips[track.clips.len() - 2].clone());
    println!("{clips} clips, {} on track '{}', {} frames", track.clips.len(), track.name, end);
    let time = |what: &str, f: &mut dyn FnMut(usize)| {
        let mut t: Vec<f64> = (0..41)
            .map(|i| {
                let began = Instant::now();
                f(i);
                began.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        t.sort_by(|a, b| a.total_cmp(b));
        println!("{what:<58} median {:>7.3} ms   least {:>7.3}   most {:>7.3}", t[20], t[0], t[40]);
        t[20]
    };
    let name = |i: usize| format!("Take {i}");

    // As it was: nobody is there, nothing is held.
    let mut e = Editor::new(p.clone());
    let alone = time("the person renames a clip, nobody else there", &mut |i| drop(e.apply(rename(mid.id, &name(i))).unwrap()));
    time("the person inserts space near the start (ripple)", &mut |i| drop(e.apply(Command::InsertSpace { sequence: seq, at: first.start, frames: 1 + i as i64 }).unwrap()));

    // A window with a person, 40 scenes, one agent in a scene near the end.
    let mut e = Editor::new(p.clone());
    let scenes: Vec<Scene> = (0..40).map(|i| Scene { id: 0, name: format!("Scene {}", i + 1), start: end * i / 40, duration: end * (i + 1) / 40 - end * i / 40, chapter: None, note: String::new() }).collect();
    e.apply(Command::SetScenes { sequence: seq, chapters: vec![], scenes }).unwrap();
    e.control_mut().set_present(true);
    let scene = e.project().active().scene_at(last.start).unwrap().id;
    e.hand_over(SCOUT, Part::Scene { scene }, None, Asks::Never, "").unwrap();
    let with = time("the person renames a clip, an agent holds another scene", &mut |i| drop(e.apply(rename(mid.id, &name(i))).unwrap()));
    e.set_author(SCOUT);
    time("the agent renames a clip in its scene", &mut |i| drop(e.apply(rename(last.id, &name(i))).unwrap()));
    time("the agent is refused outside its scene", &mut |i| drop(e.apply(rename(first.id, &name(i))).unwrap_err()));
    time("a trial run of the agent in its scene", &mut |i| drop(e.judge(&[rename(last.id, &name(i))]).unwrap()));
    time("the agent takes its latest step back", &mut |_| drop(e.undo_by(SCOUT).unwrap().unwrap()));
    e.set_author(PERSON);
    time("the person inserts space near the start (ripple)", &mut |i| drop(e.apply(Command::InsertSpace { sequence: seq, at: first.start, frames: 1 + i as i64 }).unwrap()));
    time("the person takes back a step under 40 of the agent (merge)", &mut |_| drop(e.undo_by(PERSON)));
    let before = e.project().clone();
    let after = {
        let mut x = Editor::new((*before).clone());
        x.apply(rename(mid.id, "x")).unwrap();
        x.project().clone()
    };
    time("only: what a rename touches", &mut |_| drop(touch::between(&before, &after, PERSON, false)));
    let rippled = {
        let mut x = Editor::new((*before).clone());
        x.apply(Command::InsertSpace { sequence: seq, at: first.start, frames: 5 }).unwrap();
        x.project().clone()
    };
    time("only: what a ripple of the whole film touches", &mut |_| drop(touch::between(&before, &rippled, PERSON, true)));
    time("only: the view for a window", &mut |_| drop(e.control().view(e.project())));
    let job = e.control().jobs()[0].id;
    time("only: the list of changes since the hand-over", &mut |_| drop(e.control().since(job, e.project())));
    // The whole film handed over, and the person edits inside it.
    let mut e = Editor::new(p);
    e.control_mut().set_present(true);
    e.hand_over(SCOUT, Part::Film, None, Asks::Never, "").unwrap();
    time("the person edits inside a film that an agent holds", &mut |i| drop(e.apply(rename(track.clips[10 + i].id, &name(i))).unwrap()));
    e.set_author(SCOUT);
    time("the agent edits a film with 41 places taken back", &mut |i| drop(e.apply(rename(last.id, &name(i))).unwrap()));
    println!("the rules add {:.3} ms to a plain edit by the person", with - alone);
}
