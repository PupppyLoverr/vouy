//! What the window and the agents need from the core: a drag that leaves the rest of the film alone, and names and sentences
//! that a person can read.

use std::sync::Arc;
use vv_core::control::*;
use vv_core::edit::*;
use vv_core::editor::PERSON;
use vv_core::papers::*;
use vv_core::time::Rate;
use vv_core::*;

const SCOUT: &str = "Scout";

fn solid(track: Id, name: &str, start: i64, duration: i64) -> Command {
    let clip = NewClip { name: name.into(), duration: Some(duration), ..NewClip::new(Content::Generator { kind: "solid".into() }, start) };
    Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite }
}

fn first_track(p: &Project, sequence: Id) -> Id {
    p.sequence(sequence).unwrap().tracks_of(TrackKind::Video).next().unwrap().id
}

fn dissolve(track: Id, left: Id, right: Id, duration: i64) -> Command {
    Command::AddTransition { track, kind: "cross_dissolve".into(), left: Some(left), right: Some(right), duration, align: Align::Center, ease: None, params: Default::default() }
}

/// A film of `scenes` sequences that lie in the first one, each with shots and a transition at every cut.
fn long_film(scenes: usize, shots: i64) -> (Editor, Id, Vec<Id>) {
    let mut e = Editor::new(Project::new("Long"));
    let film = e.project().active_sequence;
    let track = first_track(e.project(), film);
    let mut hosts = vec![];
    for i in 0..scenes {
        let s = e.apply(Command::AddSequence { name: format!("Scene {}", i + 1), settings: None }).unwrap().first();
        let t = first_track(e.project(), s);
        let shot = |k: i64| solid(t, "Shot", k * 50, 50);
        let ids = e.apply(Command::Batch { label: "Shots".into(), commands: (0..shots).map(shot).collect() }).unwrap().created;
        e.apply(Command::Batch { label: "Cuts".into(), commands: ids.windows(2).map(|w| dissolve(t, w[0], w[1], 10)).collect() }).unwrap();
        let clip = NewClip { duration: Some(shots * 50), ..NewClip::new(Content::Sequence { sequence: s }, i as i64 * shots * 50) };
        hosts.push(e.apply(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite }).unwrap().first());
    }
    e.apply(Command::SetActiveSequence { id: film }).unwrap();
    (e, film, hosts)
}

#[test]
fn a_drag_copies_no_scene_and_no_track_that_it_does_not_change() {
    let (mut e, film, hosts) = long_film(5, 4);
    let above = e.apply(Command::AddTrack { sequence: film, kind: TrackKind::Video, name: None, index: None, role: None }).unwrap().first();
    let card = e.apply(solid(above, "Card", 0, 40)).unwrap().first();
    let below = first_track(e.project(), film);
    e.apply(dissolve(below, hosts[0], hosts[1], 10)).unwrap();
    let before = e.project().clone();
    e.begin_gesture("Move");
    for delta in [3, 7] {
        e.gesture(&[Command::MoveClips { ids: vec![card], delta, track_delta: 0, placement: Placement::Overwrite, linked: false }]).unwrap();
        let now = e.project();
        for b in before.sequences.iter().filter(|s| s.id != film) {
            assert!(Arc::ptr_eq(b, now.sequence(b.id).unwrap()), "'{}' was copied", b.name);
        }
        let same = |id: Id| Arc::ptr_eq(before.tracks_by_id(id), now.tracks_by_id(id));
        assert!(same(below) && !same(above), "only the track of the card is new");
    }
    e.end_gesture();
}

trait Tracks {
    fn tracks_by_id(&self, id: Id) -> &Arc<Track>;
}

impl Tracks for Project {
    fn tracks_by_id(&self, id: Id) -> &Arc<Track> {
        self.sequences.iter().flat_map(|s| &s.tracks).find(|t| t.id == id).unwrap()
    }
}

#[test]
fn transitions_still_shrink_and_go_with_their_cut() {
    let (mut e, _, _) = long_film(1, 4);
    let s = e.project().sequences.iter().find(|s| s.name == "Scene 1").unwrap().id;
    let t = first_track(e.project(), s);
    let clips: Vec<Id> = e.project().tracks_by_id(t).clips.iter().map(|c| c.id).collect();
    e.apply(Command::Trim { id: clips[1], edge: Edge::Start, to: 97, ripple: false, linked: false }).unwrap();
    let now = e.project().tracks_by_id(t);
    assert_eq!(now.transitions.iter().map(|x| (x.left, x.right, x.duration)).collect::<Vec<_>>(), [(Some(clips[1]), Some(clips[2]), 6), (Some(clips[2]), Some(clips[3]), 10)], "the first cut has a gap, the second a clip of three frames");
    e.apply(Command::RemoveClips { ids: vec![clips[2]], ripple: false, linked: false }).unwrap();
    assert!(e.project().tracks_by_id(t).transitions.iter().all(|x| x.left != Some(clips[2]) && x.right != Some(clips[2])));
    assert_eq!(vv_core::query::problems(e.project()), Vec::<String>::new());
}

#[test]
fn a_change_of_a_track_says_which_track() {
    let mut e = Editor::new(Project::new("Film"));
    let seq = e.project().active_sequence;
    let sound = e.project().active().tracks_of(TrackKind::Audio).next().unwrap().id;
    let v = first_track(e.project(), seq);
    e.apply(solid(v, "Card", 0, 100)).unwrap();
    e.control_mut().set_present(true);
    let job = e.hand_over(SCOUT, Part::Film, None, Asks::Never, "").unwrap();
    e.set_author(SCOUT);
    e.apply(Command::UpdateTrack { id: sound, patch: TrackPatch { muted: Some(true), ..Default::default() } }).unwrap();
    let mixed = vec![Command::UpdateTrack { id: sound, patch: TrackPatch { muted: Some(false), ..Default::default() } }, solid(v, "Next", 100, 50)];
    e.apply(Command::Batch { label: "Both".into(), commands: mixed }).unwrap();
    let made = e.apply(Command::AddTrack { sequence: seq, kind: TrackKind::Audio, name: None, index: None, role: None }).unwrap().first();
    e.set_author(PERSON);
    let s = e.control().since(job, e.project()).unwrap();
    assert_eq!((s.changes[0].tracks.clone(), s.changes[0].ranges.len(), s.changes[0].what.as_str()), (vec![sound], 0, "Change track"));
    assert_eq!(s.changes[1].tracks, [v], "a change with a place names only the tracks of that place, because undo brings back just those");
    assert_eq!(s.changes[2].tracks, [made]);
    let e = e.change_back_error(s.changes[0].id);
    assert!(e.contains("it has no place on a track"), "{e}");
}

trait Back {
    fn change_back_error(&mut self, id: u64) -> String;
}

impl Back for Editor {
    fn change_back_error(&mut self, id: u64) -> String {
        self.undo_change(id).unwrap_err().to_string()
    }
}

#[test]
fn the_history_uses_the_words_of_the_window() {
    let id = 1;
    let label = |c: Command| c.label();
    assert_eq!(label(Command::SetActiveSequence { id }), "Go to another sequence");
    assert_eq!(label(Command::UpdateClips { ids: vec![id], patch: Default::default() }), "Change clips");
    assert_eq!(label(Command::UpdateTrack { id, patch: Default::default() }), "Change track");
    assert_eq!(label(Command::Nest { ids: vec![id], name: String::new(), title: false }), "Put clips into a sequence");
    assert_eq!(label(Command::Nest { ids: vec![id], name: String::new(), title: true }), "Make one title");
    assert_eq!(label(Command::Unnest { clip: id }), "Take clips out of a sequence");
    assert_eq!(label(Command::RemoveClips { ids: vec![id], ripple: false, linked: false }), "Remove clips");
}

#[test]
fn shown_names_are_british_and_those_of_the_tool() {
    assert_eq!([Blend::ColorBurn, Blend::ColorDodge, Blend::DarkerColor, Blend::Color].map(Blend::label), ["Colour burn", "Colour dodge", "Darker colour", "Colour"]);
    assert_eq!(Blend::ColorBurn.key(), "color_burn", "what is stored stays");
    let name = |kind: &str| registry::effect(kind).unwrap().name;
    assert_eq!([name("hue_curves"), name("qualifier"), name("lut")], ["By hue", "One colour", "From a file (.cube)"]);
    for d in registry::EFFECTS.iter() {
        assert!(!d.name.to_lowercase().split(' ').any(|w| ["color", "gray", "center"].contains(&w)), "{}", d.name);
    }
}

#[test]
fn the_name_of_a_caption_ends_with_a_whole_word() {
    let mut e = Editor::new(Project::new("Film"));
    let sequence = e.project().active_sequence;
    let line = |text: &str, start| CaptionLine { start, duration: 50, text: text.into(), words: vec![] };
    let long = "It left the star and\ncrossed a hundred and fifty million kilometres.";
    let ids = e.apply(Command::SetCaptions { sequence, track: None, name: None, lines: vec![line(long, 0), line("Short.", 50), line(&"a".repeat(60), 100)], style: Default::default() }).unwrap().created;
    let track = e.project().tracks_by_id(ids[0]).clone();
    let names: Vec<&str> = track.clips.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names[..2], ["It left the star and crossed a hundred…", "Short."]);
    assert_eq!(names[2], format!("{}…", "a".repeat(39)), "a word that is too long alone is cut");
    e.apply(Command::SetCaptionText { clip: track.clips[1].id, text: "Exactly forty letters stand in this line".into() }).unwrap();
    assert_eq!(e.project().find_clip(track.clips[1].id).unwrap().2.name, "Exactly forty letters stand in this line");
}

#[test]
fn a_title_named_by_an_earlier_version_still_follows_its_words() {
    let mut e = Editor::new(Project::new("Film"));
    let seq = e.project().active_sequence;
    let track = first_track(e.project(), seq);
    let words = "The crossing of a hundred and fifty million kilometres";
    let mut text = NewClip { duration: Some(50), ..NewClip::new(Content::Generator { kind: "title".into() }, 0) };
    text.params.insert("text".into(), words.into());
    let clip = e.apply(Command::AddTitle { track, start: 0, name: String::new(), layers: vec![TitleLayer { track: 0, clip: text }], placement: Placement::Overwrite }).unwrap().first();
    let name = |e: &Editor| e.project().find_clip(clip).unwrap().2.name.clone();
    assert_eq!(name(&e), "The crossing of a hundred and fifty…");
    let old: String = words.chars().take(40).collect();
    e.apply(Command::UpdateClips { ids: vec![clip], patch: Box::new(ClipPatch { name: Some(old), ..Default::default() }) }).unwrap();
    e.apply(Command::SetTitleText { clip, text: "Home".into(), layer: None }).unwrap();
    assert_eq!(name(&e), "Home");
}

#[test]
fn a_gathered_title_keeps_what_it_was_made_from() {
    let mut e = Editor::new(Project::new("Film"));
    let seq = e.project().active_sequence;
    let below = first_track(e.project(), seq);
    let above = e.project().active().tracks_of(TrackKind::Video).nth(1).unwrap().id;
    let tracks = [below, above];
    let mut place = |start: i64, second: Option<u16>| {
        for (i, layer) in [Some(0), second].into_iter().enumerate() {
            let made = layer.map(|l| Arc::new(Made { asset: "title/plain".into(), frames: 50, size: [1920, 1080], layer: Some(l), ..Default::default() }));
            let kind = if i == 0 { "solid" } else { "title" };
            let mut c = NewClip { duration: Some(50), made, ..NewClip::new(Content::Generator { kind: kind.into() }, start) };
            if i == 1 {
                c.params.insert("text".into(), "Words".into());
            }
            e.apply(Command::AddClip { track: tracks[i], clip: Box::new(c), placement: Placement::Overwrite }).unwrap();
        }
    };
    place(0, Some(1));
    place(100, None);
    for c in ops::gather_titles(e.project(), seq) {
        e.apply(c).unwrap();
    }
    let p = e.project();
    let titles: Vec<_> = p.active().clips().map(|(_, c)| c.clone()).filter(|c| p.title_of(c).is_some()).collect();
    assert_eq!(titles.len(), 2);
    let made = titles[0].made.as_deref().expect("the first title remembers");
    assert_eq!((made.asset.as_str(), made.layer), ("title/plain", None));
    assert!(p.title_of(&titles[0]).unwrap().clips().all(|(_, c)| c.made.is_none()), "one memory, on the clip of the title");
    assert!(titles[1].made.is_none(), "a layer that nobody noted was not part of that design");
}

fn film(name: &str, seconds: f64) -> Command {
    let info = MediaInfo { duration: seconds, has_video: true, has_audio: true, width: 1920, height: 1080, ..Default::default() };
    let item = serde_json::json!({ "id": 0, "name": name, "path": format!("/m/{name}"), "kind": "video", "info": info });
    Command::AddMedia { item: Box::new(serde_json::from_value(item).unwrap()) }
}

#[test]
fn the_sound_of_cameras_can_follow_the_picture_again() {
    let mut e = Editor::new(Project::new("Film"));
    let (a, b) = (e.apply(film("a.mp4", 10.0)).unwrap().first(), e.apply(film("b.mp4", 2.0)).unwrap().first());
    let angles = vec![Angle { name: "A".into(), media: a, offset: 0.0, sure: None }, Angle { name: "B".into(), media: b, offset: 0.0, sure: Some(0.8) }];
    let id = e.apply(Command::AddMulticam { name: "Talk".into(), angles, audio_angle: Some(1) }).unwrap().first();
    let mut say = |json: String| {
        let c: Command = serde_json::from_str(&json).unwrap();
        assert_eq!(serde_json::from_str::<Command>(&serde_json::to_string(&c).unwrap()).unwrap(), c, "it survives being written down");
        e.apply(c).map(|_| e.project().multicam(id).unwrap().audio_angle)
    };
    assert_eq!(say(format!(r#"{{"op":"update_multicam","id":{id}}}"#)).unwrap(), Some(1), "left out, it stays");
    assert_eq!(say(format!(r#"{{"op":"update_multicam","id":{id},"audio_angle":null}}"#)).unwrap(), None, "null follows the picture");
    assert_eq!(say(format!(r#"{{"op":"update_multicam","id":{id},"audio_angle":0}}"#)).unwrap(), Some(0));
    assert!(say(format!(r#"{{"op":"update_multicam","id":{id},"audio_angle":7}}"#)).is_err());

    // A camera that runs out keeps its last picture, and the note says so.
    let track = first_track(e.project(), e.project().active_sequence);
    let c = NewClip { duration: Some(200), ..NewClip::new(Content::Multicam { multicam: id, angle: 0 }, 0) };
    let clip = e.apply(Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite }).unwrap().first();
    let notes = e.apply(Command::SwitchAngle { clip, frame: 0, angle: 1 }).unwrap().notes;
    assert_eq!(notes, ["This camera ends before the clip does. Its last picture stands still from there."]);
}

#[test]
fn how_sure_a_match_and_a_track_are_is_kept_with_the_film() {
    let mut e = Editor::new(Project::new("Film"));
    let (a, b) = (e.apply(film("a.mp4", 10.0)).unwrap().first(), e.apply(film("b.mp4", 10.0)).unwrap().first());
    let angle = |media, sure| Angle { name: "A".into(), media, offset: 0.0, sure };
    e.apply(Command::AddMulticam { name: "Talk".into(), angles: vec![angle(a, None), angle(b, Some(0.75))], audio_angle: None }).unwrap();
    assert!(e.apply(Command::AddMulticam { name: "Bad".into(), angles: vec![angle(a, None), angle(b, Some(7.0))], audio_angle: None }).is_err());
    let track = first_track(e.project(), e.project().active_sequence);
    let clip = e.apply(solid(track, "Card", 0, 100)).unwrap().first();
    let mask = e.apply(Command::AddMask { clip, shape: MaskShape::Ellipse, params: Default::default(), patch: Default::default() }).unwrap().first();
    let plain = serde_json::to_string(e.project()).unwrap();
    assert_eq!(plain.matches("\"sure\"").count(), 1, "what is not known is not written");
    let patch = MaskPatch { sure: Some(vec![(50, 0.4), (0, 1.0), (20, 3.0), (30, f32::NAN)]), ..Default::default() };
    e.apply(Command::UpdateMask { id: mask, patch }).unwrap();
    let sure = |p: &Project, id: Id| p.find_clip(id).unwrap().2.masks[0].sure.clone();
    assert_eq!(sure(e.project(), clip), [(0, 1.0), (20, 1.0), (50, 0.4)]);
    let back: Project = serde_json::from_str(&serde_json::to_string(e.project()).unwrap()).unwrap();
    assert_eq!(back, **e.project());
    assert_eq!(back.multicams[0].angles.iter().map(|a| a.sure).collect::<Vec<_>>(), [None, Some(0.75)]);
    // The frames are those of the clip, so a trim at its start moves them with the keyframes.
    e.apply(Command::Trim { id: clip, edge: Edge::Start, to: 10, ripple: false, linked: false }).unwrap();
    assert_eq!(sure(e.project(), clip), [(-10, 1.0), (10, 1.0), (40, 0.4)]);
    e.apply(Command::UpdateMask { id: mask, patch: MaskPatch { sure: Some(vec![]), ..Default::default() } }).unwrap();
    assert!(sure(e.project(), clip).is_empty());
}

#[test]
fn times_and_tracks_in_sentences_are_those_of_the_window() {
    let rate = Rate::new(30000, 1001);
    assert_eq!([0, 179, 180, 30 * 60 * 12 + 900, 108_000].map(|f| rate.clock(f)), ["0:00", "0:05", "0:06", "12:30", "1:00:03"]);
    for (name, role, shown) in [("V1", None, "Pictures"), ("A2", Some(TrackRole::Voice), "Voice"), ("Interview", None, "Interview")] {
        let kind = if role.is_some() { TrackKind::Audio } else { TrackKind::Video };
        let mut e = Editor::new(Project::new("Film"));
        let id = e.apply(Command::AddTrack { sequence: e.project().active_sequence, kind, name: Some(name.into()), index: None, role }).unwrap().first();
        assert_eq!(e.project().tracks_by_id(id).shown_name(), shown);
    }
}

#[test]
fn papers_go_with_a_new_cut_of_the_film() {
    let mut e = Editor::new(Project::new("Film"));
    let old = e.project().active_sequence;
    assert!(e.apply(Command::MovePapers { sequence: old }).is_err(), "there are none yet");
    let scene = |e: &mut Editor, sequence, start, name: &str| e.apply(Command::AddScene { sequence, start, duration: 100, name: name.into(), chapter: None }).unwrap().first();
    let track = first_track(e.project(), old);
    let shot = e.apply(solid(track, "Shot", 0, 100)).unwrap().first();
    let (open, end) = (scene(&mut e, old, 0, "Opening"), scene(&mut e, old, 100, "End"));
    for (id, name) in [(open, "Opening"), (end, "End")] {
        let clip = (id == open).then_some(shot);
        let shots = vec![ShotCard { text: "Wide".into(), clip, ..Default::default() }];
        e.apply(Command::card(CardPatch::Scene(SceneCardPatch { name: Some(name.into()), scene: Some(Some(id)), shots: Some(shots), state: Some(SceneState::Laid), ..Default::default() }), 0)).unwrap();
    }
    let new = e.apply(Command::AddSequence { name: "Second cut".into(), settings: None }).unwrap().first();
    let t = first_track(e.project(), new);
    let copy = e.apply(solid(t, "Shot", 0, 100)).unwrap().first();
    let opening = scene(&mut e, new, 0, "Opening");
    let notes = e.apply(Command::MovePapers { sequence: new }).unwrap().notes;
    let papers = e.project().papers.clone().unwrap();
    assert_eq!(papers.sequence, new);
    let at = |i: usize| (papers.scenes[i].scene, papers.scenes[i].state, papers.scenes[i].shots[0].clip);
    assert_eq!(at(0), (Some(opening), SceneState::Laid, Some(copy)));
    assert_eq!(at(1), (None, SceneState::Planned, None));
    assert_eq!(notes, ["1 of 2 cards have no scene of that name in 'Second cut', so they are planned again."]);
    assert_eq!(vv_core::query::problems(e.project()), Vec::<String>::new());
    e.undo().unwrap();
    assert_eq!(e.project().papers.as_ref().unwrap().sequence, old);
}

/// Measures the steps of a drag. Set VV_LONG_FILM to a project file, or leave it out for a made-up film of 90 scenes.
#[test]
#[ignore]
fn a_step_of_a_drag_in_a_long_film_takes_little_time() {
    let mut e = match std::env::var("VV_LONG_FILM") {
        Ok(path) => Editor::new(persist::load(std::path::Path::new(&path)).unwrap()),
        Err(_) => long_film(90, 56).0,
    };
    let p = e.project().clone();
    let clips = p.sequences.iter().map(|s| s.clips().count()).sum::<usize>();
    let with = p.sequences.iter().filter(|s| s.tracks.iter().any(|t| !t.transitions.is_empty())).count();
    let id = p.active().tracks.iter().filter(|t| !t.locked).max_by_key(|t| t.clips.len()).unwrap().clips.last().unwrap().id;
    e.begin_gesture("Move");
    let mut times: Vec<f64> = (0..401)
        .map(|i| {
            let began = std::time::Instant::now();
            e.gesture(&[Command::MoveClips { ids: vec![id], delta: 1 + i % 50, track_delta: 0, placement: Placement::Overwrite, linked: true }]).unwrap();
            began.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    times.sort_by(f64::total_cmp);
    let copied = p.sequences.iter().filter(|s| !Arc::ptr_eq(s, e.project().sequence(s.id).unwrap())).count();
    println!("{} sequences, {with} with transitions, {clips} clips. A step: median {:.0} us, slowest tenth from {:.0} us. {copied} sequences copied", p.sequences.len(), times[200], times[360]);
}
