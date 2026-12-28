//! Changes of an agent that the person takes back, and brings in again.

use vv_core::control::*;
use vv_core::edit::*;
use vv_core::editor::PERSON;
use vv_core::query::problems;
use vv_core::*;

const SCOUT: &str = "Scout";
const MENDER: &str = "Mender";

struct Film {
    e: Editor,
    clips: Vec<Id>,
    scenes: Vec<Id>,
}

/// Four clips of four seconds, one after the other, in two scenes.
fn film() -> Film {
    let mut e = Editor::new(Project::new("Film"));
    let info = MediaInfo { duration: 60.0, width: 1920, height: 1080, has_video: true, has_audio: true, sample_rate: 48000, channels: 2, ..Default::default() };
    let item = serde_json::json!({ "id": 0, "name": "a.mp4", "path": "/media/a.mp4", "kind": "video", "info": info });
    let m = e.apply(Command::AddMedia { item: serde_json::from_value(item).unwrap() }).unwrap().first();
    let s = e.project().active().clone();
    let v = s.tracks_of(TrackKind::Video).next().unwrap().id;
    let clips = (0..4)
        .map(|i| {
            let at = i as f64 * 4.0;
            let c = Command::AddMediaClip { media: m, video_track: Some(v), audio_track: None, start: i * 120, src_in: at, src_out: Some(at + 4.0), placement: Placement::Overwrite };
            e.apply(c).unwrap().created[0]
        })
        .collect();
    let scenes = ["Morning", "Night"].iter().enumerate().map(|(i, name)| e.apply(Command::AddScene { sequence: s.id, start: i as i64 * 240, duration: 240, name: name.to_string(), chapter: None }).unwrap().first()).collect();
    e.control_mut().set_present(true);
    Film { e, clips, scenes }
}

fn rename(ids: &[Id], name: &str) -> Command {
    Command::UpdateClips { ids: ids.to_vec(), patch: Box::new(ClipPatch { name: Some(name.into()), ..Default::default() }) }
}

impl Film {
    fn by(&mut self, who: &str, c: Command) {
        self.e.set_author(who);
        self.e.apply(c).unwrap();
        self.e.set_author(PERSON);
    }
    fn hand(&mut self, who: &str) -> u64 {
        self.e.hand_over(who, Part::Film, None, Asks::Never, "").unwrap()
    }
    fn names(&self) -> Vec<String> {
        self.clips.iter().map(|c| self.e.project().find_clip(*c).unwrap().2.name.clone()).collect()
    }
    fn changes(&self, job: u64) -> Vec<Change> {
        self.e.control().since(job, self.e.project()).unwrap().changes
    }
    fn verdicts(&self, job: u64) -> Vec<Verdict> {
        self.changes(job).iter().map(|c| c.verdict).collect()
    }
}

#[test]
fn a_change_that_comes_back_with_ctrl_z_is_listed_as_there_and_can_go_again() {
    let mut f = film();
    let job = f.hand(SCOUT);
    f.by(SCOUT, rename(&[f.clips[0]], "One"));
    f.by(SCOUT, rename(&[f.clips[2]], "Three"));
    let id = f.changes(job)[0].id;
    f.e.control_mut().set_verdict(id, Verdict::Asked);
    for _ in 0..2 {
        f.e.undo_change(id).unwrap();
        assert_eq!((f.names()[0].as_str(), f.verdicts(job)), ("a.mp4", vec![Verdict::Undone, Verdict::Open]));
        f.e.undo().unwrap();
        assert_eq!((f.names()[0].as_str(), f.verdicts(job)), ("One", vec![Verdict::Asked, Verdict::Open]), "the film has it again, and the list says so");
    }
    f.e.redo().unwrap();
    assert_eq!((f.names()[0].as_str(), f.verdicts(job)), ("a.mp4", vec![Verdict::Undone, Verdict::Open]));
    assert_eq!(problems(f.e.project()), Vec::<String>::new());
}

#[test]
fn all_changes_go_back_in_one_step_that_can_be_repeated() {
    let mut f = film();
    let job = f.hand(SCOUT);
    for (i, name) in ["One", "Two", "Three"].iter().enumerate() {
        f.by(SCOUT, rename(&[f.clips[i]], name));
    }
    f.e.control_mut().finish(SCOUT).unwrap();
    let steps = f.e.steps().0.len();
    assert_eq!(f.e.undo_job(job).unwrap(), (3, 0));
    assert_eq!((f.e.steps().0.len(), f.verdicts(job)), (steps + 1, vec![Verdict::Undone; 3]));
    f.e.undo().unwrap();
    assert_eq!((f.names()[..3].to_vec(), f.verdicts(job)), (vec!["One".to_string(), "Two".into(), "Three".into()], vec![Verdict::Open; 3]));
    f.e.redo().unwrap();
    assert_eq!((f.names()[..3].to_vec(), f.verdicts(job)), (vec!["a.mp4".to_string(); 3], vec![Verdict::Undone; 3]));
}

#[test]
fn taking_a_change_back_is_no_edit_of_the_persons_own_in_that_scene() {
    let mut f = film();
    let job = f.hand(SCOUT);
    f.by(SCOUT, rename(&[f.clips[0]], "One"));
    f.by(SCOUT, rename(&[f.clips[2]], "Three"));
    let id = f.changes(job)[0].id;
    f.e.undo_change(id).unwrap();
    let untouched = |f: &Film| f.e.control().since(job, f.e.project()).unwrap().untouched;
    assert_eq!(untouched(&f), Vec::<Id>::new(), "the agent did touch the morning");
    let mut f = film();
    let job = f.hand(SCOUT);
    f.by(SCOUT, rename(&[f.clips[2]], "Three"));
    f.by(PERSON, rename(&[f.clips[0]], "Mine"));
    assert_eq!(f.e.control().since(job, f.e.project()).unwrap().untouched, [f.scenes[0]]);
}

#[test]
fn a_change_that_others_stand_on_goes_back_with_them() {
    let mut f = film();
    let job = f.hand(SCOUT);
    // Both lie on the second clip, and neither holds the other.
    f.by(SCOUT, rename(&[f.clips[0], f.clips[1]], "First two"));
    f.by(SCOUT, rename(&[f.clips[1], f.clips[2]], "Middle two"));
    f.by(SCOUT, rename(&[f.clips[3]], "Last"));
    let all = f.changes(job);
    let morning = all.iter().find(|c| c.what == f.changes(job)[0].what && c.scene == Some(f.scenes[0])).unwrap().id;
    let with = f.e.control().goes_with(morning);
    assert!(f.e.control().goes_with(all.last().unwrap().id).is_empty(), "nothing stands on the last one");
    if with.is_empty() {
        f.e.undo_change(morning).unwrap();
    } else {
        assert!(f.e.undo_change(morning).unwrap_err().to_string().contains("lies partly on the same place"));
        let steps = f.e.steps().0.len();
        assert_eq!(f.e.undo_together(morning, false).unwrap().1, with.len() + 1);
        assert_eq!(f.e.steps().0.len(), steps + 1, "one step");
    }
    assert_eq!((f.names()[0].as_str(), f.names()[3].as_str()), ("a.mp4", "Last"));
    f.e.undo().unwrap();
    assert_eq!(f.names(), ["First two", "Middle two", "Middle two", "Last"]);
    assert!(f.verdicts(job).iter().all(|v| *v == Verdict::Open));
}

#[test]
fn a_later_hand_over_on_the_same_place_goes_back_first() {
    let mut f = film();
    let first = f.hand(SCOUT);
    f.by(SCOUT, rename(&[f.clips[0]], "By Scout"));
    f.e.control_mut().finish(SCOUT).unwrap();
    let second = f.hand(MENDER);
    f.by(MENDER, rename(&[f.clips[0]], "By Mender"));
    f.by(MENDER, rename(&[f.clips[2]], "Also Mender"));
    let (a, b) = (f.changes(first)[0].id, f.changes(second)[0].id);
    assert_eq!(f.e.control().goes_with(a), [b]);
    assert_eq!(f.e.undo_together(a, false).unwrap(), ("Undo 2 changes by several AIs".to_string(), 2));
    assert_eq!(f.names(), ["a.mp4", "a.mp4", "Also Mender", "a.mp4"]);
    assert_eq!((f.verdicts(first), f.verdicts(second)), (vec![Verdict::Undone], vec![Verdict::Undone, Verdict::Open]));
}

#[test]
fn what_the_person_edited_there_is_never_taken_along() {
    let mut f = film();
    let first = f.hand(SCOUT);
    f.by(SCOUT, rename(&[f.clips[0]], "By Scout"));
    f.e.control_mut().finish(SCOUT).unwrap();
    f.hand(MENDER);
    f.by(MENDER, rename(&[f.clips[0]], "By Mender"));
    f.by(PERSON, rename(&[f.clips[0]], "Mine"));
    let a = f.changes(first)[0].id;
    assert!(f.e.control().is_edited_over(a));
    let e = f.e.undo_together(a, false).unwrap_err().to_string();
    assert!(e.contains("you edited there yourself"), "{e}");
    assert_eq!(f.names()[0], "Mine");
    // Unless the person says so. One step brings all of it in again.
    assert_eq!(f.e.undo_together(a, true).unwrap().1, 2);
    assert_eq!((f.names()[0].as_str(), f.verdicts(first)), ("a.mp4", vec![Verdict::Undone]));
    f.e.undo().unwrap();
    assert_eq!((f.names()[0].as_str(), f.verdicts(first)), ("Mine", vec![Verdict::Open]));
}

#[test]
fn going_back_to_a_version_counts_the_changes_after_it_as_taken_back() {
    let mut f = film();
    let was = f.e.project().clone();
    let job = f.hand(SCOUT);
    f.by(SCOUT, rename(&[f.clips[0]], "One"));
    f.e.restore_kept(&was, "the version from 14:06", Some(job), 0).unwrap();
    assert_eq!((f.names()[0].as_str(), f.verdicts(job)), ("a.mp4", vec![Verdict::Undone]));
    f.e.undo().unwrap();
    assert_eq!((f.names()[0].as_str(), f.verdicts(job)), ("One", vec![Verdict::Open]), "nothing that came after is lost");
    // A version the person kept by hand: only what came after its time is gone.
    let later = f.changes(job)[0].time + 1;
    let now = f.e.project().clone();
    f.e.restore_kept(&now, "the version 'Mine'", None, later).unwrap();
    assert_eq!(f.verdicts(job), [Verdict::Open]);
    f.e.restore_kept(&was, "the version 'Older'", None, 0).unwrap();
    assert_eq!(f.verdicts(job), [Verdict::Undone]);
}
