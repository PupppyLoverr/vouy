//! Scenes and chapters, track groups, and a title as one clip.

use std::sync::Arc;
use vv_core::edit::*;
use vv_core::ops::{gather_titles, propose_scenes};
use vv_core::persist::{load, save};
use vv_core::query::problems;
use vv_core::*;

const OLD_FILM: &str = include_str!("data/film-0.1.0.vvproj");

fn media(name: &str, seconds: f64) -> Command {
    let info = MediaInfo { duration: seconds, width: 1920, height: 1080, has_video: true, has_audio: true, sample_rate: 48000, channels: 2, ..Default::default() };
    Command::AddMedia {
        item: Box::new(MediaItem { id: 0, name: name.into(), path: format!("/media/{name}"), kind: MediaKind::Video, info, bin: None, tags: vec![], rating: 0, label: 0, proxy: None, transcript: None, analysis: None, credit: None, waiting: None, input: None, offset: 0.0, rights: None }),
    }
}

struct T {
    e: Editor,
    seq: Id,
}

fn setup() -> T {
    let e = Editor::new(Project::new("Test"));
    let seq = e.project().active().id;
    T { e, seq }
}

impl T {
    fn s(&self) -> Arc<Sequence> {
        self.e.project().sequence(self.seq).unwrap().clone()
    }
    fn run(&mut self, c: Command) -> Id {
        self.e.apply(c).unwrap().first()
    }
    fn scene(&mut self, start: i64, duration: i64, name: &str) -> Id {
        self.run(Command::AddScene { sequence: self.seq, start, duration, name: name.into(), chapter: None })
    }
    fn spans(&self) -> Vec<(i64, i64)> {
        self.s().scenes.iter().map(|x| (x.start, x.end())).collect()
    }
    fn names(&self) -> Vec<String> {
        self.s().scenes.iter().map(|x| x.name.clone()).collect()
    }
    fn chapters(&self) -> Vec<(String, Vec<String>)> {
        let s = self.s();
        s.chapters.iter().map(|c| (c.name.clone(), s.scenes.iter().filter(|x| x.chapter == Some(c.id)).map(|x| x.name.clone()).collect())).collect()
    }
    fn track(&self, kind: TrackKind, n: usize) -> Id {
        self.s().tracks_of(kind).nth(n).unwrap().id
    }
    fn clip(&mut self, media: Id, start: i64, seconds: f64, placement: Placement) -> Id {
        self.run(Command::AddMediaClip { media, video_track: None, audio_track: None, start, src_in: 0.0, src_out: Some(seconds), placement })
    }
    fn undo_steps(&self) -> usize {
        self.e.history().0.len()
    }
    fn ok(&self) {
        assert_eq!(problems(self.e.project()), Vec::<String>::new());
    }
}

fn text(words: &str, track: usize) -> TitleLayer {
    let mut clip = NewClip::new(Content::Generator { kind: "title".into() }, 0);
    clip.duration = Some(90);
    clip.params.insert("text".into(), words.into());
    TitleLayer { track, clip }
}

fn shape(kind: &str, track: usize, start: i64, frames: i64) -> TitleLayer {
    let mut clip = NewClip::new(Content::Generator { kind: kind.into() }, start);
    (clip.duration, clip.name) = (Some(frames), "Bar".into());
    TitleLayer { track, clip }
}

#[test]
fn scenes_stay_in_order_and_never_overlap() {
    let mut t = setup();
    let steps = t.undo_steps();
    let b = t.scene(100, 50, "Harbour");
    let a = t.scene(0, 100, "Dawn");
    let c = t.scene(200, 40, "");
    assert_eq!(t.undo_steps(), steps + 3, "each scene is one undo step");
    assert_eq!(t.spans(), [(0, 100), (100, 150), (200, 240)], "ordered by time, and a gap is allowed");
    assert_eq!(t.names(), ["Dawn", "Harbour", "Scene 3"]);
    let s = t.s();
    assert_eq!((s.scene_number(a), s.scene_number(b), s.scene_number(c)), (Some(1), Some(2), Some(3)));
    assert_eq!((s.scene_at(99).map(|x| x.id), s.scene_at(100).map(|x| x.id), s.scene_at(150).map(|x| x.id)), (Some(a), Some(b), None));
    assert_eq!(s.scenes_in(90, 210).iter().map(|x| x.id).collect::<Vec<_>>(), [a, b, c]);
    assert_eq!(s.scenes_in(150, 200).len(), 0);

    let over = t.e.apply(Command::AddScene { sequence: t.seq, start: 140, duration: 30, name: "Late".into(), chapter: None });
    assert!(over.unwrap_err().to_string().contains("overlap"), "a scene on top of another is refused");
    assert!(t.e.apply(Command::AddScene { sequence: t.seq, start: 300, duration: 0, name: "Empty".into(), chapter: None }).is_err());
    assert!(t.e.apply(Command::UpdateScene { id: a, patch: ScenePatch { duration: Some(101), ..Default::default() } }).is_err(), "a change may not run into the next scene");
    assert_eq!(t.spans(), [(0, 100), (100, 150), (200, 240)], "a refused edit changes nothing");
    t.e.undo();
    assert_eq!(t.spans(), [(0, 100), (100, 150)]);
    t.ok();
}

#[test]
fn a_scene_can_be_changed_cut_joined_and_removed() {
    let mut t = setup();
    let a = t.scene(0, 100, "Dawn");
    let b = t.scene(100, 50, "Harbour");
    t.run(Command::UpdateScene { id: b, patch: ScenePatch { name: Some("Boats".into()), start: Some(110), duration: Some(90), note: Some("Slow and wide".into()), ..Default::default() } });
    let s = t.s();
    assert_eq!((s.scenes[1].name.as_str(), s.scenes[1].start, s.scenes[1].end(), s.scenes[1].note.as_str()), ("Boats", 110, 200, "Slow and wide"));

    let steps = t.undo_steps();
    let part = t.run(Command::SplitScene { id: b, frame: 150 });
    assert_eq!(t.undo_steps(), steps + 1);
    assert_eq!((t.spans(), t.names()), (vec![(0, 100), (110, 150), (150, 200)], vec!["Dawn".to_string(), "Boats".into(), "Boats (2)".into()]));
    assert_eq!(t.s().scenes[2].id, part, "the second part is the new scene");
    assert!(t.e.apply(Command::SplitScene { id: b, frame: 110 }).is_err(), "a cut at the first frame makes no scene");
    assert!(t.e.apply(Command::SplitScene { id: b, frame: 150 }).is_err());

    t.run(Command::UpdateScene { id: part, patch: ScenePatch { note: Some("Closer".into()), ..Default::default() } });
    t.run(Command::JoinScenes { first: a });
    assert_eq!((t.spans(), t.names()), (vec![(0, 150), (150, 200)], vec!["Dawn".to_string(), "Boats (2)".into()]), "joined scenes also cover the gap between them");
    t.run(Command::JoinScenes { first: a });
    assert_eq!((t.spans(), t.s().scenes[0].note.clone()), (vec![(0, 200)], "Slow and wide\nCloser".to_string()));
    assert!(t.e.apply(Command::JoinScenes { first: a }).is_err(), "the last scene has nothing to join");

    t.run(Command::RemoveScene { id: a });
    assert!(t.s().scenes.is_empty());
    t.e.undo();
    assert_eq!(t.spans(), [(0, 200)]);
    t.ok();
}

#[test]
fn chapters_are_runs_of_neighbouring_scenes() {
    let mut t = setup();
    let ids: Vec<Id> = (0..5).map(|i| t.scene(i * 100, 100, &format!("S{}", i + 1))).collect();
    let steps = t.undo_steps();
    let one = t.run(Command::AddChapter { sequence: t.seq, name: "Arrival".into(), first_scene: ids[0] });
    assert_eq!(t.undo_steps(), steps + 1);
    assert_eq!(t.chapters(), [("Arrival".to_string(), vec!["S1".to_string(), "S2".into(), "S3".into(), "S4".into(), "S5".into()])], "a chapter runs to the next chapter or to the end");
    let two = t.run(Command::AddChapter { sequence: t.seq, name: "The storm".into(), first_scene: ids[3] });
    assert_eq!(t.chapters(), [("Arrival".to_string(), vec!["S1".to_string(), "S2".into(), "S3".into()]), ("The storm".to_string(), vec!["S4".to_string(), "S5".into()])]);
    let s = t.s();
    assert_eq!((s.chapter_range(one), s.chapter_range(two)), (Some((0, 300)), Some((300, 500))));
    assert_eq!(s.chapter_of(&s.scenes[4]).map(|c| c.name.as_str()), Some("The storm"));

    t.run(Command::UpdateChapter { id: two, name: "Storm".into() });
    assert_eq!(t.s().chapter(two).unwrap().name, "Storm");
    assert!(t.e.apply(Command::UpdateChapter { id: two, name: " ".into() }).is_err());

    let apart = t.e.apply(Command::UpdateScene { id: ids[0], patch: ScenePatch { chapter: Some(Some(two)), ..Default::default() } });
    assert!(apart.unwrap_err().to_string().contains("neighbours"), "a chapter never has a scene of another chapter in its middle");
    t.run(Command::UpdateScene { id: ids[2], patch: ScenePatch { chapter: Some(Some(two)), ..Default::default() } });
    assert_eq!(t.chapters()[1].1, ["S3", "S4", "S5"], "the scene at the border can change sides");
    t.run(Command::UpdateScene { id: ids[4], patch: ScenePatch { chapter: Some(None), ..Default::default() } });
    assert_eq!((t.chapters()[1].1.clone(), t.s().scenes[4].chapter), (vec!["S3".to_string(), "S4".into()], None), "a scene can stand outside every chapter");

    let between = t.run(Command::AddScene { sequence: t.seq, start: 1000, duration: 10, name: "Coda".into(), chapter: None });
    assert_eq!(t.s().scene(between).unwrap().chapter, None);
    t.run(Command::SplitScene { id: ids[3], frame: 350 });
    assert_eq!(t.chapters()[1].1, ["S3", "S4", "S4 (2)"], "both parts of a cut scene stay in its chapter");

    t.run(Command::RemoveChapter { id: two });
    assert_eq!(t.chapters(), [("Arrival".to_string(), vec!["S1".to_string(), "S2".into(), "S3".into(), "S4".into(), "S4 (2)".into()])], "its scenes go to the chapter before");
    t.run(Command::RemoveChapter { id: one });
    assert!(t.s().chapters.is_empty() && t.s().scenes.iter().all(|x| x.chapter.is_none()) && t.s().scenes.len() == 7);

    let last = t.run(Command::AddChapter { sequence: t.seq, name: String::new(), first_scene: between });
    assert_eq!(t.s().chapter(last).unwrap().name, "Chapter 1");
    t.run(Command::RemoveScene { id: between });
    assert!(t.s().chapters.is_empty(), "a chapter without scenes is gone");
    t.ok();
}

#[test]
fn all_scenes_can_be_set_at_once() {
    let mut t = setup();
    let keep = t.scene(0, 50, "Old");
    t.scene(50, 50, "Goes");
    let steps = t.undo_steps();
    let scene = |id, name: &str, start, duration, chapter| Scene { id, name: name.into(), start, duration, chapter, note: String::new() };
    let set = Command::SetScenes {
        sequence: t.seq,
        chapters: vec![Chapter { id: 1, name: "Opening".into() }, Chapter { id: 2, name: "Never used".into() }],
        scenes: vec![scene(0, "Second", 60, 40, Some(1)), scene(keep, "First", 0, 60, Some(1)), scene(0, "", 100, 20, None)],
    };
    let made = t.e.apply(set).unwrap().created;
    assert_eq!(t.undo_steps(), steps + 1);
    assert_eq!((t.spans(), t.names()), (vec![(0, 60), (60, 100), (100, 120)], vec!["First".to_string(), "Second".into(), "Scene 3".into()]));
    let s = t.s();
    assert_eq!(s.scenes[0].id, keep, "a scene that was there keeps its id");
    assert_eq!(made.len(), 4, "two chapters and two scenes are new");
    assert!(s.scenes.iter().chain(&[]).all(|x| x.id != 0) && s.scenes[1].id != s.scenes[2].id);
    assert_eq!(t.chapters(), [("Opening".to_string(), vec!["First".to_string(), "Second".into()])], "the chapter that has no scene is left out");
    t.ok();

    let bad = Command::SetScenes { sequence: t.seq, chapters: vec![], scenes: vec![scene(0, "A", 0, 60, None), scene(0, "B", 59, 10, None)] };
    assert!(t.e.apply(bad).is_err());
    let lost = Command::SetScenes { sequence: t.seq, chapters: vec![], scenes: vec![scene(0, "A", 0, 60, Some(77))] };
    assert!(t.e.apply(lost).is_err(), "a chapter that is not in the list is an error");
    t.e.undo();
    assert_eq!(t.names(), ["Old", "Goes"]);
    t.run(Command::SetScenes { sequence: t.seq, chapters: vec![], scenes: vec![] });
    assert!(t.s().scenes.is_empty());
}

#[test]
fn edits_that_move_time_move_and_resize_scenes() {
    let mut t = setup();
    let m = t.run(media("a.mp4", 60.0));
    let first = t.clip(m, 0, 4.0, Placement::Overwrite);
    let second = t.clip(m, 120, 4.0, Placement::Overwrite);
    let third = t.clip(m, 240, 4.0, Placement::Overwrite);
    let (a, b, c) = (t.scene(0, 120, "One"), t.scene(120, 120, "Two"), t.scene(240, 120, "Three"));
    let chapter = t.run(Command::AddChapter { sequence: t.seq, name: "End".into(), first_scene: c });
    let mark = t.run(Command::AddMarker { sequence: t.seq, frame: 240, name: "Third".into(), note: String::new(), color: 0, duration: 0 });
    let marker = |t: &T| t.s().markers.iter().find(|x| x.id == mark).unwrap().frame;

    // Insert: two seconds go in at the middle of the second scene.
    let steps = t.undo_steps();
    let new = t.clip(m, 180, 2.0, Placement::Insert);
    assert_eq!(t.undo_steps(), steps + 1);
    assert_eq!(t.spans(), [(0, 120), (120, 300), (300, 420)], "the scene that holds the new time grows, later scenes move");
    assert_eq!(marker(&t), 300, "the scene starts where its marker is");
    t.e.undo();
    assert_eq!((t.spans(), marker(&t)), (vec![(0, 120), (120, 240), (240, 360)], 240), "one undo brings clips and scenes back");
    t.e.redo();

    // New time at the border of two scenes belongs to the earlier one.
    t.run(Command::InsertSpace { sequence: t.seq, at: 300, frames: 30 });
    assert_eq!(t.spans(), [(0, 120), (120, 330), (330, 450)]);
    t.run(Command::Extract { sequence: t.seq, from: 300, to: 330 });
    assert_eq!(t.spans(), [(0, 120), (120, 300), (300, 420)]);

    // Ripple delete of the inserted clip and of the whole first scene.
    t.run(Command::RemoveClips { ids: vec![new], ripple: true, linked: true });
    assert_eq!((t.spans(), marker(&t)), (vec![(0, 120), (120, 240), (240, 360)], 240));
    t.run(Command::RemoveClips { ids: vec![first], ripple: true, linked: true });
    assert_eq!(t.spans(), [(0, 120), (120, 240)], "a scene that lost all its frames is gone");
    assert_eq!(t.names(), ["Two", "Three"]);
    assert!(t.s().scene(a).is_none() && t.s().scene(b).is_some());
    t.e.undo();
    assert_eq!(t.names(), ["One", "Two", "Three"]);

    // Ripple trim: the second clip, which the insert cut at 180, loses its last second, then gets it back.
    t.run(Command::Trim { id: second, edge: Edge::End, to: 150, ripple: true, linked: true });
    assert_eq!((t.spans(), marker(&t)), (vec![(0, 120), (120, 210), (210, 330)], 210));
    assert_eq!(t.e.project().find_clip(third).unwrap().2.start, 210);
    t.run(Command::Trim { id: second, edge: Edge::End, to: 180, ripple: true, linked: true });
    assert_eq!(t.spans(), [(0, 120), (120, 240), (240, 360)]);

    // A range that takes a whole chapter away takes the chapter with it.
    assert_eq!(t.s().chapter_range(chapter), Some((240, 360)));
    t.run(Command::Extract { sequence: t.seq, from: 200, to: 360 });
    assert_eq!((t.spans(), t.s().chapters.len()), (vec![(0, 120), (120, 200)], 0));
    t.ok();
}

#[test]
fn scenes_keep_their_time_when_the_frame_rate_changes_and_copies_get_their_own() {
    let mut t = setup();
    let a = t.scene(0, 90, "One");
    t.scene(90, 60, "Two");
    let chapter = t.run(Command::AddChapter { sequence: t.seq, name: "All".into(), first_scene: a });
    let copy = t.run(Command::DuplicateSequence { id: t.seq, name: None });
    let c = t.e.project().sequence(copy).unwrap().clone();
    assert_eq!(c.scenes.iter().map(|x| (x.start, x.end())).collect::<Vec<_>>(), [(0, 90), (90, 150)]);
    assert!(c.scenes.iter().all(|x| t.s().scene(x.id).is_none()) && c.chapters[0].id != chapter && c.scenes[0].chapter == Some(c.chapters[0].id));
    t.ok();

    let mut settings = t.s().settings.clone();
    settings.rate = Rate::new(60, 1);
    t.run(Command::SetSequenceSettings { id: t.seq, settings });
    assert_eq!(t.spans(), [(0, 180), (180, 300)]);
}

#[test]
fn scenes_are_proposed_from_the_cut() {
    let mut t = setup();
    assert!(propose_scenes(t.e.project(), t.seq).is_empty(), "an empty film has no scenes to propose");
    let (m1, m2, m3) = (t.run(media("harbour.mp4", 60.0)), t.run(media("market.mov", 60.0)), t.run(media("night.mp4", 60.0)));
    // Two takes of the harbour, a long market shot, a flash of night that is too short to be a scene, the market again.
    let mut at = 0;
    for (m, seconds) in [(m1, 4.0), (m1, 4.0), (m2, 10.0), (m3, 1.0), (m2, 6.0), (m3, 8.0)] {
        t.clip(m, at, seconds, Placement::Overwrite);
        at += (seconds * 30.0) as i64;
    }
    // A title above the film does not make scenes.
    let top = t.track(TrackKind::Video, 1);
    t.run(Command::AddTitle { track: top, start: 10, name: String::new(), layers: vec![text("Hello", 0)], placement: Placement::Overwrite });
    t.run(Command::AddMarker { sequence: t.seq, frame: 750, name: "Night walk".into(), note: String::new(), color: 0, duration: 240 });
    t.run(Command::AddMarker { sequence: t.seq, frame: 100, name: "Only a note".into(), note: String::new(), color: 0, duration: 0 });

    let plan = propose_scenes(t.e.project(), t.seq);
    assert_eq!(plan.len(), 1, "one command, so one undo step");
    assert!(t.s().scenes.is_empty(), "proposing changes nothing");
    let steps = t.undo_steps();
    t.e.apply(plan[0].clone()).unwrap();
    assert_eq!(t.undo_steps(), steps + 1);
    assert_eq!(t.names(), ["harbour", "market", "Night walk"]);
    assert_eq!(t.spans(), [(0, 240), (240, 750), (750, 990)], "source changes start scenes, the marker with a length is a scene of its own");
    assert!(propose_scenes(t.e.project(), t.seq).is_empty(), "a film that has scenes is left alone");
    t.ok();
}

#[test]
fn groups_are_stored_or_worked_out() {
    use TrackRole::*;
    assert_eq!(TrackRole::ORDER, [Caption, Title, Look, Picture, Voice, Music, Sound]);
    assert_eq!(TrackRole::ORDER.map(|r| r.name()), ["Captions", "Titles", "Looks", "Pictures", "Voice", "Music", "Sound"]);
    assert!(TrackRole::ORDER.iter().all(|r| TrackRole::from_key(r.key()) == Some(*r)));
    assert_eq!(serde_json::to_string(&Title).unwrap(), "\"title\"");

    let mut t = setup();
    let m = t.run(media("talk.mp4", 60.0));
    let add = |t: &mut T, kind, name: &str, role| t.run(Command::AddTrack { sequence: t.seq, kind, name: Some(name.into()), index: None, role });
    let group = |t: &T, id: Id| t.s().track(id).unwrap().group();

    // What the planners name their sound tracks is understood without a stored group.
    for (name, role) in [("Voice", Voice), ("Music", Music), ("Natural sound", Sound), ("Hits", Sound), ("Risers", Sound), ("Whooshes", Sound), ("Ambience", Sound)] {
        let id = add(&mut t, TrackKind::Audio, name, None);
        assert_eq!(group(&t, id), role, "{name}");
    }
    let (v1, a1) = (t.track(TrackKind::Video, 0), t.track(TrackKind::Audio, 0));
    assert_eq!((group(&t, v1), group(&t, a1)), (Picture, Sound), "empty tracks without a telling name");
    t.clip(m, 0, 4.0, Placement::Overwrite);
    assert_eq!((group(&t, v1), group(&t, a1)), (Picture, Voice), "the sound that came with the pictures");

    // Picture tracks by what they hold.
    let looks = add(&mut t, TrackKind::Video, "V3", None);
    t.run(Command::AddClip { track: looks, clip: Box::new(NewClip { duration: Some(60), ..NewClip::new(Content::Adjustment, 0) }), placement: Placement::Overwrite });
    let words = add(&mut t, TrackKind::Video, "V4", None);
    let word = t.run(Command::AddClip { track: words, clip: Box::new(text("Hello", 0).clip), placement: Placement::Overwrite });
    let mixed = add(&mut t, TrackKind::Video, "V5", None);
    t.run(Command::AddClip { track: mixed, clip: Box::new(text("Over", 0).clip), placement: Placement::Overwrite });
    t.run(Command::AddMediaClip { media: m, video_track: Some(mixed), audio_track: None, start: 200, src_in: 0.0, src_out: Some(2.0), placement: Placement::Overwrite });
    let captions = add(&mut t, TrackKind::Caption, "Captions", None);
    assert_eq!((group(&t, looks), group(&t, words), group(&t, mixed), group(&t, captions)), (Look, Title, Picture, Caption));
    let s = t.s();
    let on = |id: Id| s.track(id).unwrap();
    assert_eq!(clip_role(on(words), &on(words).clips[0]), Title);
    assert_eq!(clip_role(on(mixed), &on(mixed).clips[0]), Title, "a text clip is a title on any track");
    assert_eq!(clip_role(on(mixed), &on(mixed).clips[1]), Picture);
    assert_eq!(clip_role(on(looks), &on(looks).clips[0]), Look);
    assert_eq!(clip_role(on(a1), &on(a1).clips[0]), Voice);
    assert_eq!(t.e.project().find_clip(word).map(|(_, tr, c)| t.e.project().clip_role(tr, c)), Some(Title));

    // A stored group wins, in a new track or set later, and is taken away again with a null.
    let stored = add(&mut t, TrackKind::Audio, "A9", Some(Music));
    assert_eq!(group(&t, stored), Music);
    t.run(Command::UpdateTrack { id: v1, patch: TrackPatch { role: Some(Some(Look)), ..Default::default() } });
    assert_eq!(group(&t, v1), Look);
    let from_json: Command = serde_json::from_value(serde_json::json!({ "op": "update_track", "id": v1, "patch": { "role": null } })).unwrap();
    t.e.apply(from_json).unwrap();
    assert_eq!((t.s().track(v1).unwrap().role, group(&t, v1)), (None, Picture));
    let renamed: Command = serde_json::from_value(serde_json::json!({ "op": "update_track", "id": stored, "patch": { "name": "Score" } })).unwrap();
    t.e.apply(renamed).unwrap();
    assert_eq!(t.s().track(stored).unwrap().role, Some(Music), "a change that does not name the group leaves it");
    assert!(t.e.apply(Command::AddTrack { sequence: t.seq, kind: TrackKind::Audio, name: None, index: None, role: Some(Title) }).is_err(), "a sound track cannot be in a picture group");
    assert!(t.e.apply(Command::UpdateTrack { id: v1, patch: TrackPatch { role: Some(Some(Voice)), ..Default::default() } }).is_err());

    // Groups in the order of the timeline, each with its tracks from the top down.
    let s = t.s();
    let at = |id: Id| s.tracks.iter().position(|x| x.id == id).unwrap();
    let groups = s.groups();
    assert_eq!(groups.iter().map(|g| g.0).collect::<Vec<_>>(), [Caption, Title, Look, Picture, Voice, Music, Sound]);
    assert_eq!(groups[1].1, [at(words)]);
    assert_eq!(groups[3].1.first(), Some(&at(mixed)), "the highest picture track comes first");
    assert_eq!(groups[3].1.last(), Some(&at(v1)));
    assert_eq!(groups.iter().map(|g| g.1.len()).sum::<usize>(), s.tracks.len(), "every track is in one group");
    t.ok();
}

#[test]
fn the_tracks_used_in_a_range_are_listed() {
    let mut t = setup();
    let m = t.run(media("a.mp4", 60.0));
    t.clip(m, 0, 2.0, Placement::Overwrite);
    let top = t.track(TrackKind::Video, 1);
    t.run(Command::AddMediaClip { media: m, video_track: Some(top), audio_track: None, start: 100, src_in: 0.0, src_out: Some(1.0), placement: Placement::Overwrite });
    let s = t.s();
    let at = |kind, n| s.tracks.iter().position(|x| x.id == t.track(kind, n)).unwrap();
    let (v1, v2, a1) = (at(TrackKind::Video, 0), at(TrackKind::Video, 1), at(TrackKind::Audio, 0));
    let sorted = |mut v: Vec<usize>| {
        v.sort();
        v
    };
    assert_eq!(s.tracks_used(0, 60), sorted(vec![v1, a1]));
    assert_eq!(s.tracks_used(59, 101), sorted(vec![v1, a1, v2]));
    assert_eq!(s.tracks_used(60, 100), Vec::<usize>::new(), "a clip that ends where the range starts is not in it");
    assert_eq!(s.tracks_used(129, 500), sorted(vec![v2, a1]), "the sound of the second clip went to the first free sound track");
    assert_eq!(s.tracks_used(130, 500), Vec::<usize>::new());
}

#[test]
fn a_title_is_one_clip_with_its_layers_inside() {
    let mut t = setup();
    let track = t.run(Command::AddTrack { sequence: t.seq, kind: TrackKind::Video, name: None, index: None, role: None });
    let steps = t.undo_steps();
    let layers = vec![shape("rectangle", 0, 0, 90), text("Maya Okafor", 1), text("Harbour pilot", 2)];
    let made = t.e.apply(Command::AddTitle { track, start: 30, name: String::new(), layers, placement: Placement::Overwrite }).unwrap().created;
    assert_eq!(t.undo_steps(), steps + 1);
    let p = t.e.project().clone();
    let (s, on, clip) = p.find_clip(made[0]).unwrap();
    assert_eq!((s.id, on.id, on.clips.len(), clip.start, clip.end()), (t.seq, track, 1, 30, 120), "one clip on one track");
    let inner = p.title_of(clip).expect("the clip is a title");
    assert_eq!((inner.id, inner.title, inner.tracks.len(), inner.settings == s.settings), (made[1], true, 3, true));
    assert_eq!(made[2..].len(), 3, "the ids of the layers follow");
    assert_eq!((p.title_text(clip).as_deref(), p.layer_count(clip), clip.name.as_str()), (Some("Maya Okafor"), 3, "Maya Okafor"));
    assert_eq!(inner.tracks.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["Bar", "Maya Okafor", "Harbour pilot"], "layers are named after what they show");
    assert_eq!((on.role, on.group(), p.clip_role(on, clip)), (Some(TrackRole::Title), TrackRole::Title, TrackRole::Title));
    assert!(!p.sequences.iter().any(|x| x.id == t.seq && x.title));
    t.ok();

    // The words change in one call, and the name on the timeline follows.
    let steps = t.undo_steps();
    t.run(Command::SetTitleText { clip: made[0], text: "Ada Obi".into(), layer: None });
    assert_eq!(t.undo_steps(), steps + 1);
    let p = t.e.project().clone();
    let clip = p.find_clip(made[0]).unwrap().2;
    assert_eq!((p.title_text(clip).as_deref(), clip.name.as_str(), p.title_of(clip).unwrap().name.as_str()), (Some("Ada Obi"), "Ada Obi", "Ada Obi"));
    t.run(Command::SetTitleText { clip: made[0], text: "Captain".into(), layer: Some(made[4]) });
    let p = t.e.project().clone();
    assert_eq!(p.find_clip(made[4]).unwrap().2.text().as_deref(), Some("Captain"));
    assert_eq!(p.title_text(p.find_clip(made[0]).unwrap().2).as_deref(), Some("Ada Obi"), "another layer does not change the first words");
    assert!(t.e.apply(Command::SetTitleText { clip: made[0], text: "x".into(), layer: Some(made[2]) }).is_err(), "a shape has no words");

    // A plain text clip takes the same command; other clips refuse it.
    let plain = t.run(Command::AddClip { track, clip: Box::new(NewClip { start: 300, ..text("Plain", 0).clip }), placement: Placement::Overwrite });
    t.run(Command::SetTitleText { clip: plain, text: "Still plain".into(), layer: None });
    assert_eq!(t.e.project().find_clip(plain).unwrap().2.text().as_deref(), Some("Still plain"));
    let m = t.run(media("a.mp4", 9.0));
    let film = t.clip(m, 0, 2.0, Placement::Overwrite);
    assert!(t.e.apply(Command::SetTitleText { clip: film, text: "x".into(), layer: None }).is_err());

    // A copy has layers of its own. Removing the last clip of a title removes its layers from the project.
    let copy = t.run(Command::CopyClips { ids: vec![made[0]], at: 600, track_delta: 0, placement: Placement::Overwrite });
    t.run(Command::SetTitleText { clip: copy, text: "Second".into(), layer: None });
    let p = t.e.project().clone();
    assert_eq!((p.title_text(p.find_clip(copy).unwrap().2).as_deref(), p.title_text(p.find_clip(made[0]).unwrap().2).as_deref()), (Some("Second"), Some("Ada Obi")));
    assert_eq!(p.sequences.iter().filter(|x| x.title).count(), 2);
    t.run(Command::RemoveClips { ids: vec![made[0], copy], ripple: false, linked: true });
    assert_eq!(t.e.project().sequences.iter().filter(|x| x.title).count(), 0);
    t.e.undo();
    assert_eq!(t.e.project().sequences.iter().filter(|x| x.title).count(), 2, "undo brings the layers back");
    t.ok();

    assert!(t.e.apply(Command::AddTitle { track, start: 900, name: String::new(), layers: vec![], placement: Placement::Overwrite }).is_err());
    let sound = t.track(TrackKind::Audio, 0);
    assert!(t.e.apply(Command::AddTitle { track: sound, start: 900, name: String::new(), layers: vec![text("x", 0)], placement: Placement::Overwrite }).is_err());
}

#[test]
fn a_title_can_be_taken_apart_and_put_together_again() {
    let mut t = setup();
    let track = t.track(TrackKind::Video, 1);
    let layers = vec![shape("rectangle", 0, 0, 90), text("Maya Okafor", 1), shape("line", 2, 10, 80)];
    let title = t.run(Command::AddTitle { track, start: 30, name: String::new(), layers, placement: Placement::Overwrite });
    let tracks = t.s().tracks_of(TrackKind::Video).count();

    let steps = t.undo_steps();
    let out = t.e.apply(Command::Unnest { clip: title }).unwrap().created;
    assert_eq!((t.undo_steps(), out.len()), (steps + 1, 3));
    let p = t.e.project().clone();
    let s = t.s();
    assert!(p.find_clip(title).is_none() && !p.sequences.iter().any(|x| x.title), "the title and its sequence are gone");
    let video: Vec<_> = s.tracks_of(TrackKind::Video).collect();
    assert_eq!(video.len(), tracks + 2, "two tracks were added above for the upper layers");
    let got: Vec<(String, i64, i64)> = video[1..4].iter().map(|x| (x.clips[0].name.clone(), x.clips[0].start, x.clips[0].end())).collect();
    assert_eq!(got, [("Bar".to_string(), 30, 120), ("Maya Okafor".into(), 30, 120), ("Bar".into(), 40, 120)], "layers lie where they were shown, lowest first");
    assert!(video[1..4].iter().all(|x| x.group() == TrackRole::Title));
    t.ok();

    // Together again as a title, by the general command.
    let ids: Vec<Id> = video[1..4].iter().map(|x| x.clips[0].id).collect();
    let again = t.e.apply(Command::Nest { ids, name: String::new(), title: true }).unwrap().created;
    let p = t.e.project().clone();
    let clip = p.find_clip(again[1]).unwrap().2;
    assert_eq!((p.layer_count(clip), p.title_text(clip).as_deref(), clip.start, clip.end(), clip.name.as_str()), (3, Some("Maya Okafor"), 30, 120, "Maya Okafor"));
    assert_eq!(p.title_of(clip).unwrap().id, again[0]);
    t.ok();

    // A plain compound clip is not a title, and comes apart the same way.
    let m = t.run(media("a.mp4", 30.0));
    let (a, b) = (t.clip(m, 300, 2.0, Placement::Overwrite), t.clip(m, 360, 2.0, Placement::Overwrite));
    assert!(t.e.apply(Command::Nest { ids: vec![a], name: String::new(), title: true }).unwrap_err().to_string().contains("picture clips"), "a clip with linked sound cannot be a layer of a title");
    let nest = t.e.apply(Command::Nest { ids: vec![a, b], name: "Pair".into(), title: false }).unwrap().created;
    let p = t.e.project().clone();
    let compound = p.find_clip(nest[1]).unwrap().2;
    assert!(p.title_of(compound).is_none() && p.layer_count(compound) == 1 && p.sequence(nest[0]).is_some());
    let back = t.e.apply(Command::Unnest { clip: nest[1] }).unwrap().created;
    let p = t.e.project().clone();
    let spans: Vec<(i64, i64)> = back.iter().filter_map(|id| p.find_clip(*id)).filter(|x| x.1.kind == TrackKind::Video).map(|x| (x.2.start, x.2.end())).collect();
    assert_eq!(spans, [(300, 360), (360, 420)]);
    assert!(p.sequence(nest[0]).is_some(), "a compound sequence stays in the project");
    assert!(t.e.apply(Command::Unnest { clip: back[0] }).is_err(), "a plain clip has nothing inside");
    t.ok();
}

#[test]
fn a_new_clip_with_a_speed_curve_stops_at_the_end_of_its_source() {
    let mut t = setup();
    let m = t.run(media("a.mp4", 20.0));
    let track = t.track(TrackKind::Video, 0);
    let key = |at, rate: f64| Key { t: at, v: rate.into(), ease: Ease::Linear };
    let ramp = Param { value: 1.0.into(), keys: vec![key(0, 1.5), key(40, 2.8)], expr: None, from: 0 };
    let clip = NewClip { speed: Some(Speed { rate: 1.3, ramp: Some(ramp), ..Default::default() }), src_in: 1.6, ..NewClip::new(Content::Media { media: m }, 0) };
    let out = t.e.apply(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite }).unwrap();
    assert!(out.notes.iter().any(|n| n.contains("end of the source")), "{:?}", out.notes);
    t.ok();
}

fn old_film() -> (Editor, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("vv-shapes-{}-{:?}", std::process::id(), std::thread::current().id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("film.vvproj");
    std::fs::write(&path, OLD_FILM).unwrap();
    (Editor::new(load(&path).expect("a 0.1.0 file loads")), dir)
}

#[test]
fn a_file_of_version_0_1_0_loads_and_new_things_are_only_added() {
    // The file was written by the 0.1.0 program: three shots, a lower third of three clips, two markers.
    let (mut e, dir) = old_film();
    let p = e.project().clone();
    assert_eq!(problems(&p), Vec::<String>::new());
    let s = p.active().clone();
    assert_eq!((p.name.as_str(), s.duration(), s.markers.len(), s.clips().count()), ("Harbour film", 450, 2, 6));
    assert!(s.scenes.is_empty() && s.chapters.is_empty() && !s.title && s.tracks.iter().all(|t| t.role.is_none()), "nothing is made up on opening");
    let groups: Vec<TrackRole> = s.tracks_of(TrackKind::Video).map(|t| t.group()).collect();
    assert_eq!(groups, [TrackRole::Picture, TrackRole::Picture, TrackRole::Title, TrackRole::Title, TrackRole::Title], "groups are worked out for old tracks");

    // Saved again without a change, no new word is in the file.
    save(&p, &dir.join("same.vvproj")).unwrap();
    let same = std::fs::read_to_string(dir.join("same.vvproj")).unwrap();
    for word in ["\"scenes\"", "\"chapters\"", "\"role\"", "\"title\": true", "\"title\": false"] {
        assert!(!same.contains(word), "{word} in a file that uses nothing new");
    }

    // With scenes, a chapter, a group and a title of one clip, the file has the same version and reads back the same.
    let first = e.apply(propose_scenes(&p, s.id).remove(0)).unwrap().first();
    e.apply(Command::AddChapter { sequence: s.id, name: "Morning".into(), first_scene: first }).unwrap();
    e.apply(gather_titles(e.project(), s.id).remove(0)).unwrap();
    let sound = s.tracks_of(TrackKind::Audio).next().unwrap().id;
    e.apply(Command::UpdateTrack { id: sound, patch: TrackPatch { role: Some(Some(TrackRole::Music)), ..Default::default() } }).unwrap();
    save(e.project(), &dir.join("new.vvproj")).unwrap();
    let new = std::fs::read_to_string(dir.join("new.vvproj")).unwrap();
    assert!(["\"scenes\"", "\"chapters\"", "\"role\": \"music\"", "\"role\": \"title\"", "\"title\": true", "\"version\": 1"].iter().all(|w| new.contains(w)), "{new}");
    let back = load(&dir.join("new.vvproj")).unwrap();
    assert_eq!(back.sequences, e.project().sequences);
    assert_eq!(back.version, FORMAT_VERSION);
    assert_eq!(problems(&back), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn old_titles_of_several_clips_are_gathered_into_one_in_one_undo_step() {
    let (mut e, dir) = old_film();
    let _ = std::fs::remove_dir_all(dir);
    let before = e.project().clone();
    let s = before.active().clone();
    let plan = gather_titles(&before, s.id);
    assert_eq!(plan.len(), 1, "one command");
    assert_eq!(e.project().sequences, before.sequences, "finding them changes nothing");
    let steps = e.history().0.len();
    e.apply(plan[0].clone()).unwrap();
    assert_eq!(e.history().0.len(), steps + 1, "one undo step");

    let p = e.project().clone();
    let now = p.active().clone();
    assert_eq!(problems(&p), Vec::<String>::new());
    let video: Vec<_> = now.tracks_of(TrackKind::Video).collect();
    assert_eq!(video.len(), 3, "the two tracks that held only the upper layers are gone");
    let (track, clip) = now.clips().find(|(_, c)| p.title_of(c).is_some()).expect("one title clip");
    assert_eq!((track.clips.len(), track.group(), track.role), (1, TrackRole::Title, Some(TrackRole::Title)));
    assert_eq!((clip.start, clip.end(), p.layer_count(clip), p.title_text(clip).as_deref(), clip.name.as_str()), (30, 120, 3, Some("Maya Okafor"), "Maya Okafor"));
    let inner = p.title_of(clip).unwrap();
    let layers: Vec<(String, i64, i64)> = inner.clips().map(|(_, c)| (c.name.clone(), c.start, c.end())).collect();
    assert_eq!(layers, [("Bar".to_string(), 0, 90), ("Maya Okafor".into(), 4, 90), ("Harbour pilot".into(), 8, 90)], "each layer starts as late as it did");
    assert!(inner.clips().all(|(_, c)| c.group.is_none() || inner.clips().filter(|(_, o)| o.group == c.group).count() == 3));
    assert_eq!(now.clips().count(), 4, "three shots and one title");

    assert!(gather_titles(&p, now.id).is_empty(), "nothing is left to gather");
    e.undo();
    assert_eq!(e.project().sequences, before.sequences, "one undo brings the three clips and their tracks back");

    // A title with a picture between its layers, or with a blend mode, would not look the same and is left as it is.
    let ids: Vec<Id> = s.clips().filter(|(_, c)| c.group.is_some()).map(|(_, c)| c.id).collect();
    e.apply(Command::UpdateClips { ids: vec![ids[1]], patch: Box::new(ClipPatch { blend: Some(Blend::Screen), ..Default::default() }) }).unwrap();
    assert!(gather_titles(e.project(), s.id).is_empty());
}
