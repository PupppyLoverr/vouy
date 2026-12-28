//! The papers of a film: who may write them, what the app fills in, undo by author, versions, scenes that come back, files.

use serde_json::{Value as Json, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use vv_core::consent::Consent;
use vv_core::control::*;
use vv_core::edit::*;
use vv_core::editor::PERSON;
use vv_core::papers::*;
use vv_core::persist::{Autosave, LoadError, load, save};
use vv_core::*;

const SCOUT: &str = "Scout";
const MENDER: &str = "Mender";

struct Film {
    e: Editor,
    seq: Id,
    /// Picture, voice and music.
    v: Id,
    a: Id,
    music: Id,
    media: Id,
    song: Id,
    clips: Vec<Id>,
    /// Three scenes of eight seconds, each of two clips.
    scenes: Vec<Id>,
}

fn file(e: &mut Editor, name: &str, kind: &str, seconds: f64) -> Id {
    let info = MediaInfo { duration: seconds, width: 1920, height: 1080, has_video: kind == "video", has_audio: true, sample_rate: 48000, channels: 2, ..Default::default() };
    let item = json!({ "id": 0, "name": name, "path": format!("/media/{name}"), "kind": kind, "info": info });
    e.apply(Command::AddMedia { item: serde_json::from_value(item).unwrap() }).unwrap().first()
}

fn film() -> Film {
    let mut e = Editor::new(Project::new("Harbour"));
    let media = file(&mut e, "a.mp4", "video", 600.0);
    let song = file(&mut e, "song.wav", "audio", 600.0);
    let s = e.project().active().clone();
    let v = s.tracks_of(TrackKind::Video).next().unwrap().id;
    let a = s.tracks_of(TrackKind::Audio).next().unwrap().id;
    let music = e.apply(Command::AddTrack { sequence: s.id, kind: TrackKind::Audio, name: Some("Music".into()), index: None, role: Some(TrackRole::Music) }).unwrap().first();
    let mut clips = vec![];
    for i in 0..6 {
        let c = Command::AddMediaClip { media, video_track: Some(v), audio_track: Some(a), start: i * 120, src_in: i as f64 * 10.0, src_out: Some(i as f64 * 10.0 + 4.0), placement: Placement::Overwrite };
        clips.push(e.apply(c).unwrap().created[0]);
    }
    e.apply(Command::AddMediaClip { media: song, video_track: None, audio_track: Some(music), start: 0, src_in: 0.0, src_out: Some(24.0), placement: Placement::Overwrite }).unwrap();
    let scenes = (0..3).map(|i| e.apply(Command::AddScene { sequence: s.id, start: i * 240, duration: 240, name: format!("Scene {}", i + 1), chapter: None }).unwrap().first()).collect();
    e.control_mut().set_present(true);
    Film { e, seq: s.id, v, a, music, media, song, clips, scenes }
}

fn scene_card(name: &str) -> SceneCardPatch {
    SceneCardPatch { name: Some(name.into()), ..Default::default() }
}

fn from_json(v: Json) -> Result<Command, String> {
    serde_json::from_value(v).map_err(|e| e.to_string())
}

impl Film {
    fn by(&mut self, who: &str, c: Command) -> Result<Outcome, String> {
        self.e.set_author(who);
        let r = self.e.apply(c);
        self.e.set_author(PERSON);
        r.map_err(|e| e.to_string())
    }
    /// As `apply_commands` does it: any JSON becomes a command.
    fn send(&mut self, who: &str, v: Json) -> Result<Outcome, String> {
        self.by(who, from_json(v)?)
    }
    fn hand(&mut self, who: &str, part: Part) {
        self.e.hand_over(who, part, None, Asks::Never, "A film about the harbour.").unwrap();
    }
    fn papers(&self) -> Papers {
        self.e.project().papers.as_deref().cloned().unwrap_or_default()
    }
    fn card(&self, id: Id) -> SceneCard {
        (**self.papers().scene(id).unwrap()).clone()
    }
    fn write(&mut self, who: &str, c: CardPatch, seen: u32) -> Result<Id, String> {
        self.by(who, Command::card(c, seen)).map(|o| o.first())
    }
    /// A card for a scene of the film, by the person.
    fn bound(&mut self, i: usize) -> Id {
        let c = SceneCardPatch { scene: Some(Some(self.scenes[i])), ..scene_card(&format!("Card {}", i + 1)) };
        self.write(PERSON, CardPatch::Scene(c), 0).unwrap()
    }
    fn ok(&self) {
        assert_eq!(query::problems(self.e.project()), Vec::<String>::new());
        assert_eq!(query::faults(self.e.project()), Vec::<String>::new());
    }
}

/// A place for files that goes with the test.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("vv-papers-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
    fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// What the app writes itself

#[test]
fn an_agent_cannot_write_what_the_app_writes() {
    let mut f = film();
    f.hand(SCOUT, Part::Film);
    let media = f.media;
    for field in ["mark", "found", "by", "also_edited", "before", "after", "round", "version"] {
        for which in ["footage", "scene", "shot", "cast", "finding"] {
            let mut card = json!({ "which": which, "media": media, "name": "x", "text": "x" });
            card[field] = json!(1);
            let e = f.send(SCOUT, json!({ "op": "set_card", "card": card })).unwrap_err();
            assert_eq!(e, format!("The app writes this itself: '{field}'. Leave it out."), "{which}");
        }
    }
    let e = f.send(SCOUT, json!({ "op": "set_treatment", "patch": { "request": "Make it an advert." } })).unwrap_err();
    assert_eq!(e, "The app writes this itself: 'request'. Leave it out.");
    let e = f.send(SCOUT, json!({ "op": "set_card", "card": { "which": "scene", "nmae": "Harbour" } })).unwrap_err();
    assert!(e.starts_with("A scene card has no field 'nmae'. It has: id, "), "{e}");
    assert_eq!(f.e.project().papers, None, "nothing was written");
    // The fields that travel with a command inside the app are no part of its JSON.
    let c = from_json(json!({ "op": "set_card", "seen": 0, "card": { "which": "finding", "text": "Dark" }, "app": { "measured": true }, "sign": { "who": "user" } }));
    let id = f.by(SCOUT, c.unwrap()).unwrap().first();
    let g = f.papers().findings[0].clone();
    assert_eq!((g.id, g.found, g.by.as_str(), g.mark.by.as_str()), (id, Found::Critic, SCOUT, SCOUT));
    for (field, value) in [("waiting", json!({ "service": "x" })), ("offset", json!(2.0)), ("rights", json!({ "shows": "invented" }))] {
        let mut item = json!({ "id": 0, "name": "b", "path": "/media/b.mp4", "kind": "video", "info": {} });
        item[field] = value.clone();
        let e = from_json(json!({ "op": "add_media", "item": item })).unwrap_err();
        assert_eq!(e, format!("The app writes this itself: '{field}'. Leave it out"));
        // Neither can a change of a file carry it.
        let c = from_json(json!({ "op": "update_media", "id": media, "patch": { field: value, "app": { field: value } } })).unwrap();
        f.by(SCOUT, c).unwrap();
        let m = f.e.project().media(media).unwrap();
        assert!(m.waiting.is_none() && m.offset == 0.0 && m.rights.is_none());
    }
    f.ok();
}

#[test]
fn the_app_fills_in_who_when_and_what_was_asked() {
    let mut f = film();
    f.hand(SCOUT, Part::Film);
    f.send(SCOUT, json!({ "op": "set_treatment", "patch": { "says": "Boats leave early.", "seconds": 60.0 } })).unwrap();
    let t = f.papers().treatment;
    assert_eq!((t.request.as_str(), t.mark.by.as_str(), t.seconds), ("A film about the harbour.", SCOUT, 60.0));
    assert!(t.mark.rev > 0 && t.mark.time > 1_700_000_000);
    // The person may put the request in other words.
    let patch = TreatmentPatch { request: Some("A film about the harbour at night.".into()), ..Default::default() };
    f.by(PERSON, Command::treatment(patch, t.mark.rev)).unwrap();
    let t = f.papers().treatment;
    assert_eq!((t.request.as_str(), t.says.as_str(), t.mark.by.as_str()), ("A film about the harbour at night.", "Boats leave early.", PERSON));
}

#[test]
fn a_finding_says_when_the_finder_cut_the_scene() {
    let mut f = film();
    let cards: Vec<Id> = (0..2).map(|i| f.bound(i)).collect();
    f.hand(SCOUT, Part::Film);
    let clip = f.clips[0];
    f.by(SCOUT, Command::UpdateClips { ids: vec![clip], patch: Box::new(ClipPatch { name: Some("Cut".into()), ..Default::default() }) }).unwrap();
    for (card, own) in [(cards[0], true), (cards[1], false)] {
        let g = f.send(SCOUT, json!({ "op": "set_card", "card": { "which": "finding", "card": card, "text": "The cut comes late." } })).unwrap().first();
        assert_eq!(f.papers().findings.iter().find(|x| x.id == g).unwrap().also_edited, own);
    }
    // A finding by time and not by scene.
    let g = f.send(SCOUT, json!({ "op": "set_card", "card": { "which": "finding", "from": 1.0, "to": 2.0, "text": "Dark." } })).unwrap().first();
    assert!(f.papers().findings.iter().find(|x| x.id == g).unwrap().also_edited);
}

#[test]
fn findings_of_others_are_answered_and_not_rewritten() {
    let mut f = film();
    f.hand(SCOUT, Part::Film);
    let measured = Command::card(CardPatch::Finding(FindingPatch { text: Some("Loudness is -9.".into()), kind: Some("loudness".into()), ..Default::default() }), 0);
    let id = f.by(SCOUT, measured.by_app(ByApp { measured: true, before: Some(-9.0), round: Some(1), ..Default::default() })).unwrap().first();
    let g = f.papers().findings[0].clone();
    assert_eq!((g.found, g.before, g.round), (Found::Measured, Some(-9.0), 1));
    let mut set = |v: Json| {
        let mut card = json!({ "which": "finding", "id": id });
        card.as_object_mut().unwrap().extend(v.as_object().unwrap().clone());
        let seen = f.papers().findings[0].mark.rev;
        f.send(SCOUT, json!({ "op": "set_card", "card": card, "seen": seen })).map(|_| ())
    };
    assert_eq!(set(json!({ "text": "All is well." })).unwrap_err(), "This finding was measured. You can change its 'state', 'why' and 'fix'.");
    assert_eq!(set(json!({ "state": "left" })).unwrap_err(), "A finding that is left needs a reason in 'why'.");
    assert!(set(json!({ "state": "refused" })).unwrap_err().starts_with("Only the person refuses a finding."));
    set(json!({ "state": "left", "why": "It is a shout." })).unwrap();
    let e = f.send(SCOUT, json!({ "op": "remove_card", "id": id })).unwrap_err();
    assert!(e.starts_with("Only the person can take away a finding"), "{e}");
    f.write(PERSON, CardPatch::Finding(FindingPatch { id, state: Some(FindingState::Refused), ..Default::default() }), 0).unwrap();
    let e = f.send(SCOUT, json!({ "op": "set_card", "card": { "which": "finding", "id": id, "state": "open" }, "seen": f.papers().findings[0].mark.rev })).unwrap_err();
    assert_eq!(e, "The person refused this finding, so it stays as it is.");
}

// Two hands on one paper

#[test]
fn nobody_overwrites_what_they_have_not_read() {
    let mut f = film();
    f.hand(SCOUT, Part::Film);
    let id = f.write(SCOUT, CardPatch::Scene(scene_card("Harbour")), 0).unwrap();
    let read = f.card(id).mark.rev;
    let purpose = |t: &str| CardPatch::Scene(SceneCardPatch { id, purpose: Some(t.into()), ..Default::default() });
    // Its own later writing does not make its reading old.
    f.write(SCOUT, purpose("Show the place."), read).unwrap();
    f.write(SCOUT, purpose("Show the boats."), read).unwrap();
    f.write(PERSON, purpose("Show the people."), 0).unwrap();
    let e = f.write(SCOUT, purpose("Show the sea."), read).unwrap_err();
    assert_eq!(e, "The person changed the card 'Harbour' after you read it. Nothing was written. Read it again with paper_get.");
    assert_eq!(f.card(id).purpose, "Show the people.");
    let e = f.by(SCOUT, Command::RemoveCard { id, seen: 0, sign: Default::default() }).unwrap_err();
    assert!(e.starts_with("The person changed the card 'Harbour'"), "{e}");
    let rev = f.card(id).mark.rev;
    f.write(SCOUT, purpose("Show the sea."), rev).unwrap();
    // A number is never given out twice, also not after an undo.
    let last = f.card(id).mark.rev;
    f.e.undo_by(SCOUT).unwrap();
    assert_eq!(f.card(id).purpose, "Show the people.");
    f.write(PERSON, purpose("Show the light."), 0).unwrap();
    assert!(f.card(id).mark.rev > last);
    assert!(f.write(SCOUT, purpose("Show the sea."), last).is_err(), "what was read has another number");
}

#[test]
fn undo_by_author_keeps_the_paper_of_the_person() {
    let mut f = film();
    f.hand(SCOUT, Part::Film);
    let theirs = f.write(SCOUT, CardPatch::Scene(scene_card("Night")), 0).unwrap();
    let mine = f.write(PERSON, CardPatch::Scene(scene_card("Morning")), 0).unwrap();
    f.by(PERSON, Command::treatment(TreatmentPatch { says: Some("Slow.".into()), ..Default::default() }, 0)).unwrap();
    let anna = f.write(SCOUT, CardPatch::Cast(CastPatch { name: Some("Anna".into()), ..Default::default() }), 0).unwrap();
    f.e.undo_by(SCOUT).unwrap().unwrap();
    f.e.undo_by(SCOUT).unwrap().unwrap();
    let p = f.papers();
    assert_eq!((p.scenes.len(), p.scenes[0].id, p.cast.len(), p.treatment.says.as_str()), (1, mine, 0, "Slow."));
    f.e.redo_by(SCOUT).unwrap().unwrap();
    f.e.redo_by(SCOUT).unwrap().unwrap();
    assert_eq!(f.papers().scenes.iter().map(|c| c.id).collect::<Vec<_>>(), [theirs, mine]);
    assert_eq!(f.papers().cast[0].id, anna);
    // The person's undo takes back the person's step only.
    f.e.undo().unwrap();
    assert_eq!((f.papers().treatment.says.as_str(), f.papers().scenes.len()), ("", 2));
    // What the person changed since does not go back with the agent's step.
    f.write(SCOUT, CardPatch::Scene(SceneCardPatch { id: theirs, purpose: Some("Dark.".into()), ..Default::default() }), 0).unwrap();
    f.write(PERSON, CardPatch::Scene(SceneCardPatch { id: theirs, seconds: Some(9.0), ..Default::default() }), 0).unwrap();
    let e = f.e.undo_by(SCOUT).unwrap_err().to_string();
    assert!(e.contains("the card 'Night', which was changed since"), "{e}");
    f.ok();
}

#[test]
fn a_link_that_went_with_its_clip_is_in_nobodys_way() {
    let mut f = film();
    let card = f.bound(1);
    let clip = f.clips[2];
    let shot = ShotCard { text: "A boat".into(), clip: Some(clip), ..Default::default() };
    f.write(PERSON, CardPatch::Scene(SceneCardPatch { id: card, shots: Some(vec![shot]), state: Some(SceneState::Laid), ..Default::default() }), 0).unwrap();
    // Whoever holds a track takes the clip out. The card loses its link, and that is no writing on the card.
    f.hand(SCOUT, Part::Tracks { tracks: vec![f.v, f.a] });
    f.by(SCOUT, Command::RemoveClips { ids: vec![clip], ripple: false, linked: true }).unwrap();
    assert_eq!((f.card(card).shots[0].clip, f.card(card).state), (None, SceneState::Laid));
    f.write(PERSON, CardPatch::Scene(SceneCardPatch { id: card, purpose: Some("Arrive.".into()), ..Default::default() }), 0).unwrap();
    f.e.undo_by(SCOUT).unwrap().unwrap();
    assert_eq!((f.card(card).shots[0].clip, f.card(card).purpose.as_str()), (Some(clip), "Arrive."));
    // The scene goes: the card is planned again, and keeps its words.
    f.e.apply(Command::RemoveScene { id: f.scenes[1] }).unwrap();
    assert_eq!((f.card(card).scene, f.card(card).state, f.card(card).purpose.as_str()), (None, SceneState::Planned, "Arrive."));
    f.e.undo().unwrap();
    assert_eq!((f.card(card).scene, f.card(card).state), (Some(f.scenes[1]), SceneState::Laid));
    f.e.apply(Command::RemoveMedia { id: f.media }).unwrap();
    f.ok();
}

// Who holds what

/// One change of every new field, with the place it needs: nothing, the scene 1, or the whole film.
fn changes(f: &Film, cards: &[Id]) -> Vec<(&'static str, bool, Command)> {
    let patch = |v: Json| Box::new(serde_json::from_value::<MediaPatch>(v).unwrap());
    let app = |a: MediaByApp| Command::UpdateMedia { id: f.media, patch: Box::new(MediaPatch { app: Some(Box::new(a)), ..Default::default() }) };
    let made = Arc::new(Made { asset: "lower-third".into(), ..Default::default() });
    let new_clip = NewClip { made: Some(made.clone()), duration: Some(24), ..NewClip::new(Content::Generator { kind: "solid".into() }, 0) };
    let inside = |c: Command| (true, c);
    let film = |c: Command| (false, c);
    let list = [
        ("treatment", film(Command::treatment(TreatmentPatch { says: Some("x".into()), ..Default::default() }, 0))),
        ("footage", film(Command::card(CardPatch::Footage(FootagePatch { media: f.media, about: Some("x".into()), ..Default::default() }), 0))),
        ("a card without a scene", film(Command::card(CardPatch::Scene(scene_card("x")), 0))),
        ("the card of scene 1", inside(Command::card(CardPatch::Scene(SceneCardPatch { id: cards[0], purpose: Some("x".into()), ..Default::default() }), f.card(cards[0]).mark.rev))),
        ("a shot of scene 1", inside(Command::card(CardPatch::Shot(ShotPatch { card: Some(cards[0]), text: Some("x".into()), ..Default::default() }), f.card(cards[0]).mark.rev))),
        ("the card of scene 2", film(Command::card(CardPatch::Scene(SceneCardPatch { id: cards[1], purpose: Some("x".into()), ..Default::default() }), f.card(cards[1]).mark.rev))),
        ("scene 1 taken from its card", film(Command::card(CardPatch::Scene(SceneCardPatch { id: cards[0], scene: Some(None), ..Default::default() }), f.card(cards[0]).mark.rev))),
        ("state by the app", inside(Command::card(CardPatch::Scene(SceneCardPatch { id: cards[0], ..Default::default() }), 0).by_app(ByApp { version: Some(Some(4)), ..Default::default() }))),
        ("cast", film(Command::card(CardPatch::Cast(CastPatch { name: Some("Anna".into()), ..Default::default() }), 0))),
        ("a finding in scene 1", inside(Command::card(CardPatch::Finding(FindingPatch { card: Some(Some(cards[0])), text: Some("x".into()), ..Default::default() }), 0))),
        ("a finding at a time in scene 1", inside(Command::card(CardPatch::Finding(FindingPatch { from: Some(1.0), to: Some(2.0), text: Some("x".into()), ..Default::default() }), 0))),
        ("a finding in scene 2", film(Command::card(CardPatch::Finding(FindingPatch { from: Some(9.0), to: Some(10.0), text: Some("x".into()), ..Default::default() }), 0))),
        ("remove a card", inside(Command::RemoveCard { id: cards[0], seen: f.card(cards[0]).mark.rev, sign: Default::default() })),
        ("the order", film(Command::OrderScenes { ids: cards.iter().rev().copied().collect(), sign: Default::default() })),
        ("brand", film(Command::SetBrand { brand: Some(Box::new(Brand { name: "x".into(), ..Default::default() })) })),
        ("main", film(Command::SetMain { sequence: f.seq, main: Some(Origin { sequence: other(f), ..Default::default() }) })),
        ("input", film(Command::UpdateMedia { id: f.media, patch: patch(json!({ "input": "slog3_sgamut3_cine" })) })),
        ("waiting", film(app(MediaByApp { waiting: Some(Some(Arc::new(Waiting::default()))), ..Default::default() }))),
        ("offset", film(app(MediaByApp { offset: Some(1.0), ..Default::default() }))),
        ("rights", film(app(MediaByApp { rights: Some(Some(Rights { shows: Likeness::Invented, consent: None })), ..Default::default() }))),
        ("made", inside(Command::UpdateClips { ids: vec![f.clips[0]], patch: Box::new(ClipPatch { made: Some(Some(made)), ..Default::default() }) })),
        ("a new clip that is made", inside(Command::AddClip { track: f.v, clip: Box::new(new_clip), placement: Placement::Overwrite })),
    ];
    list.into_iter().map(|(name, (inside, c))| (name, inside, c)).collect()
}

fn other(f: &Film) -> Id {
    f.e.project().sequences.iter().find(|s| s.id != f.seq).unwrap().id
}

/// A film with a second sequence and three cards.
fn full() -> (Film, Vec<Id>) {
    let mut f = film();
    f.e.apply(Command::AddSequence { name: "Other".into(), settings: None }).unwrap();
    f.e.apply(Command::SetActiveSequence { id: f.seq }).unwrap();
    let cards = (0..3).map(|i| f.bound(i)).collect();
    (f, cards)
}

#[test]
fn no_new_field_changes_without_a_part() {
    let (f, cards) = full();
    let all = changes(&f, &cards);
    for (name, inside, c) in all {
        // Whoever holds nothing changes nothing.
        let (mut f, _) = full();
        let before = f.e.project().clone();
        let e = f.by(SCOUT, c.clone()).unwrap_err();
        assert!(e.starts_with("You hold no part of the film yet."), "{name}: {e}");
        assert_eq!(*f.e.project(), before, "{name}");
        // The one with scene 1 writes what belongs to scene 1.
        let (mut f, _) = full();
        f.hand(SCOUT, Part::Scene { scene: f.scenes[0] });
        let r = f.by(SCOUT, c.clone());
        match inside {
            true => assert!(r.is_ok(), "{name}: {r:?}"),
            false => assert!(r.as_ref().is_err_and(|e| e.starts_with("You hold scene 1") && e.ends_with("so nothing was changed.")), "{name}: {r:?}"),
        }
        // The one with a track writes no papers.
        let (mut f, _) = full();
        f.hand(SCOUT, Part::Tracks { tracks: vec![f.v] });
        assert_eq!(f.by(SCOUT, c.clone()).is_ok(), name.contains("made"), "{name}");
        // The one with the film may do all of it, and one step takes it back.
        let (mut f, _) = full();
        f.hand(SCOUT, Part::Film);
        let before = f.e.project().clone();
        f.by(SCOUT, c).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_ne!(*f.e.project(), before, "{name} did something");
        assert!(!touch::account(&before, f.e.project(), 100).is_empty(), "{name} is told");
        f.ok();
        // Also when a later step of the person stands on the film.
        f.e.apply(Command::SetNotes { notes: "later".into() }).unwrap();
        f.e.undo_by(SCOUT).unwrap().unwrap();
        f.e.undo().unwrap();
        let (mut now, mut was) = ((**f.e.project()).clone(), (*before).clone());
        (now.next_id, was.next_id) = (0, 0);
        assert_eq!(now, was, "{name} went back whole");
    }
}

#[test]
fn a_second_agent_in_another_scene_is_held_to_it() {
    let (mut f, cards) = full();
    f.hand(SCOUT, Part::Scene { scene: f.scenes[0] });
    f.hand(MENDER, Part::Scene { scene: f.scenes[1] });
    let write = |id| CardPatch::Scene(SceneCardPatch { id, purpose: Some("x".into()), ..Default::default() });
    let rev = |f: &Film, i: usize| f.card(cards[i]).mark.rev;
    let (r0, r1) = (rev(&f, 0), rev(&f, 1));
    f.write(SCOUT, write(cards[0]), r0).unwrap();
    f.write(MENDER, write(cards[1]), r1).unwrap();
    let r0 = rev(&f, 0);
    let e = f.write(MENDER, write(cards[0]), r0).unwrap_err();
    assert!(e.contains("This would change the card 'Card 1', which is outside it"), "{e}");
    // A card cannot be pulled over to a scene that somebody else holds.
    let (r1, scene) = (rev(&f, 1), f.scenes[2]);
    f.e.apply(Command::RemoveCard { id: cards[2], seen: 0, sign: Default::default() }).unwrap();
    assert!(f.write(MENDER, CardPatch::Scene(SceneCardPatch { id: cards[1], scene: Some(Some(scene)), ..Default::default() }), r1).is_err());
}

// Limits and links

#[test]
fn what_is_too_long_is_refused_with_the_number() {
    let mut f = film();
    f.hand(SCOUT, Part::Film);
    let words = |n: usize| CardPatch::Scene(SceneCardPatch { words: Some(vec![Said { text: "ä".repeat(n), ..Default::default() }]), ..scene_card("Talk") });
    assert_eq!(f.write(SCOUT, words(23_410), 0).unwrap_err(), "The words of a scene hold up to 20,000 characters. These are 23,410. Split the scene.");
    f.write(SCOUT, words(20_000), 0).unwrap();
    let says = |n: usize| Command::treatment(TreatmentPatch { says: Some("x".repeat(n)), ..Default::default() }, 0);
    assert_eq!(f.by(SCOUT, says(8_001)).unwrap_err(), "'says' holds up to 8,000 characters. This has 8,001. Make it shorter.");
    f.by(SCOUT, says(8_000)).unwrap();
    let purpose = CardPatch::Scene(SceneCardPatch { purpose: Some("x".repeat(2_001)), ..Default::default() });
    assert!(f.write(SCOUT, purpose, 0).unwrap_err().contains("2,000 characters. This has 2,001."));
    let shots = CardPatch::Scene(SceneCardPatch { shots: Some(vec![ShotCard::default(); 61]), ..Default::default() });
    assert!(f.write(SCOUT, shots, 0).is_err());
    let batch = |n: usize, c: CardPatch| Command::Batch { label: "Cards".into(), commands: vec![Command::card(c, 0); n] };
    let e = f.by(SCOUT, batch(500, CardPatch::Scene(scene_card("x")))).unwrap_err();
    assert!(e.ends_with("There is room for 500 scene cards in a film. These are 501."), "{e}");
    f.by(SCOUT, batch(499, CardPatch::Scene(scene_card("x")))).unwrap();
    f.by(SCOUT, batch(200, CardPatch::Cast(CastPatch { name: Some("x".into()), ..Default::default() }))).unwrap();
    assert!(f.write(SCOUT, CardPatch::Cast(CastPatch { name: Some("x".into()), ..Default::default() }), 0).is_err());
    let finding = || CardPatch::Finding(FindingPatch { text: Some("x".into()), ..Default::default() });
    f.by(SCOUT, batch(2_000, finding())).unwrap();
    assert!(f.write(SCOUT, finding(), 0).is_err());
    for bad in [json!({ "seconds": -1.0 }), json!({ "state": "cut" }), json!({ "scene": 9_999 }), json!({ "cast": [9_999] }), json!({ "shots": [{ "id": 0, "text": "", "from": { "media": f.media, "at": 1.0 } }] }), json!({ "shots": [{ "clip": 9_999 }] })] {
        let id = f.papers().scenes[0].id;
        let mut card = json!({ "which": "scene", "id": id });
        card.as_object_mut().unwrap().extend(bad.as_object().unwrap().clone());
        let seen = f.card(id).mark.rev;
        assert!(f.send(SCOUT, json!({ "op": "set_card", "card": card, "seen": seen })).is_err(), "{bad}");
    }
}

#[test]
fn a_voice_needs_a_yes_that_holds() {
    let mut f = film();
    f.hand(SCOUT, Part::Film);
    let anna = |consent| CardPatch::Cast(CastPatch { name: Some("Anna".into()), voice: Some(Some(Voice { id: "copy-1".into(), consent })), ..Default::default() });
    let no = "Nobody has allowed this voice yet. Only the person can record it, in the window.";
    assert_eq!(f.write(SCOUT, anna(Some(7)), 0).unwrap_err(), no);
    let yes = Consent { id: 7, person: "Anna Berg".into(), given: "2026-12-24".into(), until: Some("2027-12-24".into()), languages: vec!["en".into()], ..Default::default() };
    let steps = f.e.steps_made();
    f.e.set_consents(vec![yes.clone()]);
    assert_eq!(f.e.steps_made(), steps, "no undo step");
    f.write(SCOUT, anna(Some(7)), 0).unwrap();
    f.e.set_consents(vec![Consent { withdrawn: Some("2027-01-02".into()), ..yes.clone() }]);
    assert_eq!(f.write(SCOUT, anna(Some(7)), 0).unwrap_err(), no);
    f.e.undo_by(SCOUT).unwrap();
    assert!(f.e.project().consents[0].withdrawn.is_some(), "undo does not bring a yes back");
    assert!(yes.holds_on("2026-12-24") && yes.holds_on("2027-12-24") && !yes.holds_on("2027-12-25") && !yes.holds_on("2026-12-23"));
    assert!(yes.covers("en-GB") && !yes.covers("es"));
}

#[test]
fn the_run_makes_no_step_and_outlives_undo() {
    let mut f = film();
    let id = f.write(PERSON, CardPatch::Scene(scene_card("Harbour")), 0).unwrap();
    let steps = f.e.steps_made();
    let run = Run { stage: 3, who: SCOUT.into(), began: 1, ..Default::default() };
    f.e.set_run(run.clone());
    assert_eq!((f.e.steps_made(), f.papers().run.stage), (steps, 3));
    f.e.undo().unwrap();
    assert_eq!((f.papers().run, f.papers().scenes.len()), (run.clone(), 0));
    f.e.redo().unwrap();
    assert_eq!((f.papers().run, f.papers().scenes[0].id), (run, id));
    assert!(from_json(json!({ "op": "set_run", "run": { "stage": 6 } })).is_err());
    f.hand(SCOUT, Part::Film);
    assert!(f.send(SCOUT, json!({ "op": "set_treatment", "patch": { "run": { "stage": 6 } } })).is_err());
}

// Versions

#[test]
fn a_whole_version_keeps_todays_papers() {
    let mut f = film();
    f.e.apply(Command::SetBrand { brand: Some(Box::new(Brand { name: "Old".into(), ..Default::default() })) }).unwrap();
    let card = f.bound(2);
    let old = f.e.project().clone();
    f.e.apply(Command::SetBrand { brand: None }).unwrap();
    f.write(PERSON, CardPatch::Scene(SceneCardPatch { id: card, purpose: Some("New words.".into()), ..Default::default() }), 0).unwrap();
    let s4 = f.e.apply(Command::AddScene { sequence: f.seq, start: 720, duration: 100, name: "Late".into(), chapter: None }).unwrap().first();
    let late = f.write(PERSON, CardPatch::Scene(SceneCardPatch { scene: Some(Some(s4)), state: Some(SceneState::Cut), ..scene_card("Late") }), 0).unwrap();
    f.e.set_consents(vec![Consent { id: 1, person: "Anna".into(), ..Default::default() }]);
    f.e.restore_whole(&old, "the old one").unwrap();
    assert_eq!((f.card(card).purpose.as_str(), f.card(card).scene), ("New words.", Some(f.scenes[2])));
    assert_eq!((f.card(late).scene, f.card(late).state), (None, SceneState::Planned), "its scene is not in that version");
    assert_eq!((f.e.project().consents.len(), f.e.project().brand.as_ref().unwrap().name.as_str()), (1, "Old"));
    f.ok();
}

/// What a scene shows at each of its frames, on tracks that are not music: which file and which second of it.
fn frames(p: &Project, seq: Id, scene: Id, music: Id) -> Vec<Vec<(Id, Content, i64)>> {
    let s = p.sequence(seq).unwrap();
    let x = s.scene(scene).unwrap();
    let rate = s.settings.rate;
    (x.start..x.end())
        .map(|n| {
            let on = |t: &Arc<Track>| t.clip_at(n).map(|c| (t.id, c.content.clone(), ((c.src_in + rate.seconds(n - c.start)) * 1000.0).round() as i64));
            s.tracks.iter().filter(|t| t.id != music).filter_map(on).collect()
        })
        .collect()
}

#[test]
fn a_scene_comes_back_after_the_one_before_it_grew() {
    let mut f = film();
    let old = f.e.project().clone();
    let (s1, s2, s3) = (f.scenes[0], f.scenes[1], f.scenes[2]);
    let want = frames(&old, f.seq, s3, f.music);
    assert!(want.len() == 240 && want.iter().all(|x| x.len() == 2), "picture and sound at every frame");
    // Scene 1 becomes two seconds longer, everything after it moves. Scene 3 is cut to pieces.
    let more = NewClip { duration: Some(60), ..NewClip::new(Content::Generator { kind: "solid".into() }, 240) };
    f.e.apply(Command::AddClip { track: f.v, clip: Box::new(more), placement: Placement::Insert }).unwrap();
    let place = f.e.project().sequence(f.seq).unwrap().scene(s1).unwrap().clone();
    assert_eq!((place.start, place.duration), (0, 300));
    f.e.apply(Command::RemoveClips { ids: vec![f.clips[4]], ripple: true, linked: true }).unwrap();
    f.e.apply(Command::MoveClips { ids: vec![f.clips[5]], delta: 30, track_delta: 0, placement: Placement::Overwrite, linked: true }).unwrap();
    let song = f.e.project().sequence(f.seq).unwrap().track(f.music).unwrap().clone();
    let two = frames(f.e.project(), f.seq, s2, f.music);
    let today = f.e.project().clone();
    assert_ne!(frames(&today, f.seq, s3, f.music), want);

    let notes = f.e.restore_scene(&old, "version 1", f.seq, s3, false).unwrap();
    let p = f.e.project().clone();
    let s = p.sequence(f.seq).unwrap();
    assert_eq!((s.scene(s3).unwrap().start, s.scene(s3).unwrap().duration), (540, 240), "at today's place, with its old length");
    assert_eq!(frames(&p, f.seq, s3, f.music), want, "every frame is the old scene 3");
    assert_eq!(frames(&p, f.seq, s2, f.music), two, "scene 2 stays");
    assert_eq!(*s.track(f.music).unwrap(), song, "the music is today's");
    assert_eq!(notes, ["The music and the looks stay as they are now."]);
    // The pieces still belong together.
    let linked = |t: Id| s.track(t).unwrap().clips.iter().filter(|c| c.start >= 540).map(|c| c.link).collect::<Vec<_>>();
    assert_eq!(linked(f.v), linked(f.a));
    assert!(linked(f.v).iter().all(|l| l.is_some()));
    f.ok();
    // `part` alone would have brought a piece of scene 2.
    let mut wrong = (*today).clone();
    restore::part(&mut wrong, &old, f.seq, &[f.v, f.a], 540, 780).unwrap();
    assert_ne!(frames(&p, f.seq, s3, f.music), frames(&wrong, f.seq, s3, f.music));
    // One step, and it goes back whole.
    f.e.undo().unwrap();
    assert_eq!(*f.e.project(), today);
}

#[test]
fn a_scene_in_the_middle_moves_what_follows() {
    let mut f = film();
    let old = f.e.project().clone();
    let (s2, s3) = (f.scenes[1], f.scenes[2]);
    let (two, three) = (frames(&old, f.seq, s2, f.music), frames(&old, f.seq, s3, f.music));
    let m = f.e.apply(Command::AddMarker { sequence: f.seq, frame: 600, name: "m".into(), note: String::new(), color: 0, duration: 0 }).unwrap().first();
    // Scene 2 loses a clip with its time.
    f.e.apply(Command::RemoveClips { ids: vec![f.clips[2]], ripple: true, linked: true }).unwrap();
    let marker = |f: &Film| f.e.project().active().markers.iter().find(|x| x.id == m).unwrap().frame;
    assert_eq!((f.e.project().active().scene(s2).unwrap().duration, marker(&f)), (120, 480));
    f.hand(SCOUT, Part::Scene { scene: s3 });
    f.e.restore_scene(&old, "version 1", f.seq, s2, false).unwrap();
    assert_eq!((frames(f.e.project(), f.seq, s2, f.music), frames(f.e.project(), f.seq, s3, f.music)), (two.clone(), three.clone()));
    assert_eq!(marker(&f), 600);
    f.ok();
    // Back again with a clip of the scene that lives elsewhere now: it gets a new id, picture and sound stay linked.
    f.e.undo().unwrap();
    f.e.undo().unwrap();
    f.e.apply(Command::MoveClips { ids: vec![f.clips[2]], delta: 1000, track_delta: 0, placement: Placement::Overwrite, linked: true }).unwrap();
    f.e.restore_scene(&old, "version 1", f.seq, s2, true).unwrap();
    let s = f.e.project().active().clone();
    assert_eq!(frames(f.e.project(), f.seq, s2, f.music), two);
    let (v, a) = (s.track(f.v).unwrap().clip_at(240).unwrap(), s.track(f.a).unwrap().clip_at(240).unwrap());
    assert!(v.id != f.clips[2] && v.link.is_some() && v.link == a.link && v.link != s.find_clip(f.clips[2]).unwrap().1.link);
    f.ok();
}

#[test]
fn a_scene_that_cannot_come_back_says_why() {
    let mut f = film();
    let old = f.e.project().clone();
    let new = f.e.apply(Command::AddScene { sequence: f.seq, start: 720, duration: 60, name: "Epilogue".into(), chapter: None }).unwrap().first();
    let back = |f: &mut Film, scene| f.e.restore_scene(&old, "version 1", f.seq, scene, false).unwrap_err().to_string();
    assert_eq!(back(&mut f, new), "That version has no scene 'Epilogue'.");
    let gone = f.scenes[0];
    f.e.apply(Command::RemoveScene { id: gone }).unwrap();
    assert_eq!(back(&mut f, gone), format!("There is no scene with id {gone}."));
    f.e.apply(Command::UpdateTrack { id: f.v, patch: TrackPatch { locked: Some(true), ..Default::default() } }).unwrap();
    let before = f.e.project().clone();
    let scene = f.scenes[1];
    assert!(back(&mut f, scene).contains("is locked"));
    assert_eq!(*f.e.project(), before);
}

#[test]
fn looks_and_music_end_where_they_should_when_a_scene_changes_its_length() {
    let mut f = film();
    let look = f.e.apply(Command::AddTrack { sequence: f.seq, kind: TrackKind::Video, name: Some("Looks".into()), index: None, role: Some(TrackRole::Look) }).unwrap().first();
    let adjust = |start, duration| Command::AddClip { track: look, clip: Box::new(NewClip { duration: Some(duration), ..NewClip::new(Content::Adjustment, start) }), placement: Placement::Overwrite };
    let old = f.e.project().clone();
    f.e.apply(Command::RemoveClips { ids: vec![f.clips[2]], ripple: true, linked: true }).unwrap();
    let over = f.e.apply(adjust(100, 200)).unwrap().first();
    let after = f.e.apply(adjust(400, 50)).unwrap().first();
    let song = f.e.project().active().track(f.music).unwrap().clips[0].clone();
    f.e.restore_scene(&old, "version 1", f.seq, f.scenes[1], false).unwrap();
    let s = f.e.project().active().clone();
    let at = |id| s.find_clip(id).map(|(_, c)| (c.start, c.end())).unwrap();
    assert_eq!(at(over), (100, 300), "it ends inside the scene, so it stays");
    assert_eq!(at(after), (520, 570), "it moved with what is under it");
    assert_eq!(at(song.id), (song.start, song.end()));
    f.ok();
}

// Files

/// The rule of an app that knows format 1 only, as it stands in version 0.1.0.
fn opens_in_0_1_0(path: &Path) -> bool {
    let v: Json = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    v["version"].as_u64().unwrap() <= u64::from(FORMAT_VERSION)
}

#[test]
fn old_films_are_written_byte_for_byte() {
    let dir = Dir::new("old");
    let own = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/film-0.1.0.vvproj");
    // More films for a run by hand: a list of paths with ':' between them.
    let more = std::env::var("OLD_FILMS").unwrap_or_default();
    for film in std::iter::once(own).chain(more.split(':').filter(|x| !x.is_empty()).map(PathBuf::from)) {
        let text = std::fs::read_to_string(&film).unwrap();
        let p = load(&film).unwrap();
        let out = dir.at("same.vvproj");
        save(&p, &out).unwrap();
        // Only where the file lies is different: the folder, and the paths that are read from there. Two fields of the sound
        // came after 0.1.0 and before the papers.
        let known = ["\"folder\":", "\"path\":", "\"downbeats\": []", "\"beat_confidence\": null"];
        let plain = |t: &str| t.lines().filter(|l| !known.iter().any(|k| l.trim_start().starts_with(k))).map(|l| l.trim_end_matches(',').to_string()).collect::<Vec<_>>();
        assert_eq!(plain(&std::fs::read_to_string(&out).unwrap()), plain(&text), "{}", film.display());
        assert!(opens_in_0_1_0(&out));
        println!("{} is the same, {} bytes", film.display(), text.len());
    }
}

#[test]
fn a_film_with_papers_is_refused_by_an_older_app() {
    let dir = Dir::new("format");
    let mut f = film();
    let path = dir.at("film.vvproj");
    save(f.e.project(), &path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(opens_in_0_1_0(&path));
    for key in ["\"papers\"", "consents", "brand", "\"main\"", "\"made\"", "waiting", "\"input\"", "offset\":", "rights"] {
        assert!(!text.contains(key), "{key} is written for a film without it");
    }
    // Papers that came and went leave no trace.
    let id = f.bound(0);
    assert_eq!(f.e.project().version, FORMAT_VERSION, "in memory the number never changes");
    save(f.e.project(), &path).unwrap();
    assert!(!opens_in_0_1_0(&path));
    let back = load(&path).unwrap();
    assert_eq!(back, **f.e.project());
    f.e.apply(Command::RemoveCard { id, seen: 0, sign: Default::default() }).unwrap();
    save(f.e.project(), &path).unwrap();
    assert!(opens_in_0_1_0(&path));
    f.e.set_consents(vec![Consent { id: 1, person: "Anna".into(), ..Default::default() }]);
    save(f.e.project(), &path).unwrap();
    assert!(!opens_in_0_1_0(&path), "a yes would be dropped too");
    // The copies of unsaved work follow the same rule.
    let auto = Autosave::new(dir.at("auto"), 3);
    let copy = auto.write("s", f.e.project(), None).unwrap();
    let v: Json = serde_json::from_slice(&std::fs::read(&copy).unwrap()).unwrap();
    assert_eq!(v["project"]["version"], 2);
    assert_eq!(auto.leftovers().len(), 1);
    assert_eq!(Autosave::recover(&copy).unwrap().0, **f.e.project());
    // And this app refuses what is newer still, with the words an older one has for this film.
    std::fs::write(&path, std::fs::read_to_string(&path).unwrap().replacen("\"version\": 2", "\"version\": 3", 1)).unwrap();
    let e = load(&path).unwrap_err();
    assert!(matches!(e, LoadError::Newer { found: 3, known: 2, .. }), "{e}");
    assert!(e.to_string().ends_with("was saved by a newer version (format 3, this app reads up to 2). Update the app to open it."), "{e}");
}

#[test]
fn damaged_papers_are_put_right_when_a_film_is_opened() {
    let dir = Dir::new("damaged");
    let mut f = film();
    let (a, b) = (f.bound(0), f.bound(1));
    let who = f.write(PERSON, CardPatch::Cast(CastPatch { name: Some("Anna".into()), ..Default::default() }), 0).unwrap();
    f.write(PERSON, CardPatch::Scene(SceneCardPatch { id: b, cast: Some(vec![who]), ..Default::default() }), 0).unwrap();
    let path = dir.at("film.vvproj");
    save(f.e.project(), &path).unwrap();
    let mut v: Json = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    // The cast card has the id of a clip, both scene cards name one scene, one shot names a clip that is not there.
    v["papers"]["cast"][0]["id"] = json!(f.clips[0]);
    v["papers"]["scenes"][1]["cast"] = json!([f.clips[0], 9_999]);
    v["papers"]["scenes"][1]["scene"] = v["papers"]["scenes"][0]["scene"].clone();
    v["papers"]["scenes"][0]["shots"] = json!([{ "id": 0, "text": "x", "clip": 9_999 }]);
    std::fs::write(&path, v.to_string()).unwrap();
    let p = load(&path).unwrap();
    assert_eq!(query::faults(&p), Vec::<String>::new());
    let papers = p.papers.as_ref().unwrap();
    assert_eq!((papers.scenes[0].id, papers.scenes[0].scene, papers.scenes[1].scene), (a, Some(f.scenes[0]), None));
    assert_eq!(papers.scenes[1].cast, [papers.cast[0].id]);
    assert_ne!(papers.cast[0].id, f.clips[0]);
    assert_eq!(papers.scenes[0].shots[0].clip, None);
}

#[test]
fn every_kind_of_card_comes_back_from_a_file() {
    let dir = Dir::new("kinds");
    let mut f = film();
    let bodies = vec![
        json!({ "is": "statement" }),
        json!({ "is": "list", "items": ["Nets", "Ropes"] }),
        json!({ "is": "step", "n": 2 }),
        json!({ "is": "number", "value": "12,400", "label": "Visitors a year" }),
        json!({ "is": "quote", "who": "Anna" }),
        json!({ "is": "compare", "left": "Before", "right": "After" }),
        json!({ "is": "chart", "chart": { "form": "line", "labels": ["2024", "2025"], "series": [{ "name": "Boats", "values": [3.0, 4.5] }], "unit": "%", "source": "harbour.csv" } }),
        json!({ "is": "picture", "media": f.media, "crop": [0.1, 0.1, 0.5, 0.5] }),
        json!({ "is": "map", "places": ["Bergen, Norway"] }),
        json!({ "is": "end", "call": "Visit us", "handle": "@harbour" }),
    ];
    let shots: Vec<Json> = bodies.iter().map(|b| json!({ "text": "x", "seconds": 3.0, "body": b })).collect();
    let anna = f.send(PERSON, json!({ "op": "set_card", "card": { "which": "cast", "what": "person", "name": "Anna", "pictures": [f.media] } })).unwrap().first();
    let id = f.send(PERSON, json!({ "op": "set_card", "card": { "which": "scene", "name": "All", "shots": shots, "words": [{ "who": anna, "text": "We go out at four.", "how": "dialogue", "takes": [{ "media": f.media, "from": 1.0, "to": 3.5 }] }], "sound": [{ "from": 0.0, "to": 4.0, "mood": "calm", "media": f.song }] } })).unwrap().first();
    f.send(PERSON, json!({ "op": "set_card", "card": { "which": "footage", "media": f.media, "worth": "good", "looked": "pictures", "parts": [{ "from": 0.0, "to": 4.0, "shows": "A boat" }] } })).unwrap();
    f.send(PERSON, json!({ "op": "set_treatment", "patch": { "says": "x", "sources": [{ "what": "library", "wanted": true }], "open": ["How long?"] } })).unwrap();
    f.e.apply(Command::UpdateMedia { id: f.media, patch: Box::new(MediaPatch { input: Some(Some(InputColor::LogC3 { ei: 800 })), app: Some(Box::new(MediaByApp { offset: Some(-3.5), rights: Some(Some(Rights { shows: Likeness::RealPerson, consent: Some(3) })), waiting: Some(Some(Arc::new(Waiting { service: "s".into(), asked_for: AskedFor { files: vec![SentFile { role: FileRole::FirstPicture, media: 2, name: "a".into() }], ..Default::default() }, ..Default::default() }))) })), ..Default::default() }) }).unwrap();
    assert_eq!(f.card(id).shots.iter().map(|s| serde_json::to_value(&s.body).unwrap()["is"].clone()).collect::<Vec<_>>(), bodies.iter().map(|b| b["is"].clone()).collect::<Vec<_>>());
    let path = dir.at("film.vvproj");
    save(f.e.project(), &path).unwrap();
    assert_eq!(load(&path).unwrap(), **f.e.project());
    f.ok();
}

#[test]
fn copies_know_what_they_were_made_from() {
    let mut f = film();
    let print = f.e.project().print_of(f.seq);
    f.e.apply(Command::RenameSequence { id: f.seq, name: "Main".into() }).unwrap();
    f.e.apply(Command::SetMarks { sequence: f.seq, mark_in: Some(3), mark_out: Some(9) }).unwrap();
    assert_eq!(f.e.project().print_of(f.seq), print, "a name and a marked range show nothing");
    f.e.apply(Command::UpdateClips { ids: vec![f.clips[1]], patch: Box::new(ClipPatch { enabled: Some(false), ..Default::default() }) }).unwrap();
    assert_ne!(f.e.project().print_of(f.seq), print);
    assert!(f.e.apply(Command::SetMain { sequence: f.seq, main: Some(Origin { sequence: f.seq, ..Default::default() }) }).is_err());
    assert!(f.e.apply(Command::SetMain { sequence: f.seq, main: Some(Origin { sequence: 9_999, ..Default::default() }) }).is_err());
}

/// The person and an agent write at random, take back at random, and every state can be saved, opened and stepped through.
#[test]
fn papers_at_random() {
    let dir = Dir::new("random");
    for round in 0..30u64 {
        let mut x = 0x9e37_79b9_7f4a_7c15u64 ^ (round + 1).wrapping_mul(0x2545_f491_4f6c_dd1d);
        let mut n = |m: usize| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x % m as u64) as usize
        };
        let mut f = film();
        f.hand(SCOUT, Part::Film);
        let (mut worked, mut back) = (0, 0);
        for step in 0..200 {
            let p = f.papers();
            let who = [PERSON, SCOUT][n(2)];
            let id = |v: Vec<Id>, k: usize| if v.is_empty() { 0 } else { v[k % v.len()] };
            let s = f.e.project().sequence(f.seq).unwrap().clone();
            let (card, clip) = (id(p.scenes.iter().map(|c| c.id).collect(), n(50)), id(s.clips().map(|c| c.1.id).collect(), n(50)));
            let scene = id(s.scenes.iter().map(|c| c.id).collect(), n(50));
            let seen = p.scene(card).map_or(0, |c| c.mark.rev);
            let c = match n(14) {
                0 | 1 => Command::card(CardPatch::Scene(SceneCardPatch { scene: (n(2) == 0).then_some(Some(scene)), ..scene_card(&format!("c{step}")) }), 0),
                2 => Command::card(CardPatch::Scene(SceneCardPatch { id: card, purpose: Some(format!("p{step}")), ..Default::default() }), seen),
                3 | 4 => Command::card(CardPatch::Shot(ShotPatch { card: Some(card), text: Some(format!("s{step}")), clip: Some(Some(clip)), at: Some(n(4)), ..Default::default() }), seen),
                5 => Command::card(CardPatch::Cast(CastPatch { name: Some(format!("a{step}")), pictures: Some(vec![f.media]), ..Default::default() }), 0),
                6 => Command::card(CardPatch::Scene(SceneCardPatch { id: card, cast: Some(p.cast.iter().map(|c| c.id).collect()), ..Default::default() }), seen),
                7 => Command::card(CardPatch::Finding(FindingPatch { card: Some(Some(card)), text: Some("x".into()), ..Default::default() }), 0),
                8 => Command::RemoveCard { id: id(p.scenes.iter().map(|c| c.id).chain(p.cast.iter().map(|c| c.id)).collect(), n(50)), seen: 0, sign: Default::default() },
                9 => {
                    let mut ids: Vec<Id> = p.scenes.iter().map(|c| c.id).collect();
                    let k = n(ids.len().max(1)).min(ids.len());
                    ids.rotate_left(k);
                    Command::OrderScenes { ids, sign: Default::default() }
                }
                10 => Command::RemoveClips { ids: vec![clip], ripple: n(2) == 0, linked: true },
                11 => Command::Split { sequence: f.seq, frame: n(700) as i64, ids: vec![] },
                12 => Command::RemoveScene { id: scene },
                _ => Command::card(CardPatch::Footage(FootagePatch { media: f.media, about: Some(format!("f{step}")), ..Default::default() }), p.footage.first().map_or(0, |c| c.mark.rev)),
            };
            let said = format!("round {round} step {step} {who}: {c:?}");
            worked += f.by(who, c).is_ok() as usize;
            assert_eq!(query::faults(f.e.project()), Vec::<String>::new(), "{said}");
            if n(3) == 0 {
                let r = if n(2) == 0 { f.e.undo_by(who) } else { f.e.redo_by(who) };
                back += r.is_ok_and(|x| x.is_some()) as usize;
                assert_eq!(query::faults(f.e.project()), Vec::<String>::new(), "after undo or redo, {said}");
            }
            if step % 20 == 0 {
                save(f.e.project(), &dir.at("r.vvproj")).unwrap();
                assert_eq!(load(&dir.at("r.vvproj")).unwrap(), **f.e.project(), "{said}");
            }
        }
        assert!(worked > 90 && back > 15, "{worked} worked, {back} went back");
    }
}

/// To look at: the papers of a film of an hour with 40 scenes, 12 shots each and 300 files. `PAPERS_OUT` names a folder.
#[test]
fn the_size_of_an_hour() {
    let dir = Dir::new("hour");
    let mut e = Editor::new(Project::new("The harbour"));
    let files: Vec<Id> = (0..300).map(|i| file(&mut e, &format!("harbour-{i:03}.mp4"), "video", 90.0)).collect();
    save(e.project(), &dir.at("without.vvproj")).unwrap();
    let mut commands = vec![Command::treatment(
        TreatmentPatch {
            request: Some("An hour about the harbour and the people who work in it, for a local cinema.".into()),
            says: Some("The harbour lives because three people get up before everyone else.".into()),
            audience: Some("People who live in the town and have never been on a boat.".into()),
            seconds: Some(3600.0),
            order: Some("One day, from four in the morning to the last light. Each chapter follows one person.".into()),
            sources: Some(vec![Source { what: "own footage".into(), wanted: true, note: String::new() }]),
            open: Some(vec!["May the names of the boats be shown?".into()]),
            ..Default::default()
        },
        0,
    )];
    for (i, m) in files.iter().enumerate() {
        let parts = vec![Stretch { from: 4.0, to: 21.5, shows: "A man throws a rope to the quay and the boat turns in.".into(), good_for: "Arrival".into(), worth: Worth::Good }];
        commands.push(Command::card(CardPatch::Footage(FootagePatch { media: *m, worth: Some(if i % 7 == 0 { Worth::Poor } else { Worth::Good }), about: Some("The quay at first light, seen from the pilot boat.".into()), parts: Some(parts), looked: Some(Looked::Pictures), ..Default::default() }), 0));
    }
    for i in 0..40 {
        let shots = (0..12).map(|k| ShotCard { text: "Every rope on this quay was tied by the same two hands.".into(), size: "close".into(), movement: "still".into(), seconds: 7.5, from: Some(Taken { media: files[(i * 12 + k) % 300], at: 6.0 }), reason: "His hands on the rope are sharp and fill the picture.".into(), ..Default::default() }).collect();
        let words = vec![Said { text: "It is four in the morning, and the harbour is already awake. The first boat has left without a sound, and nobody on the hill has noticed. ".repeat(4), ..Default::default() }];
        let c = SceneCardPatch { chapter: Some(["Before light", "The day", "The market", "The way home"][i / 10].into()), purpose: Some("We learn who ties the boats, and why he never leaves.".into()), seconds: Some(90.0), words: Some(words), sound: Some(vec![Cue { from: 0.0, to: 90.0, mood: "calm".into(), ..Default::default() }]), shots: Some(shots), ..scene_card(&format!("Scene {}", i + 1)) };
        commands.push(Command::card(CardPatch::Scene(c), 0));
    }
    e.apply(Command::Batch { label: "Plan".into(), commands }).unwrap();
    save(e.project(), &dir.at("with.vvproj")).unwrap();
    let size = |n: &str| std::fs::metadata(dir.at(n)).unwrap().len();
    let (without, with) = (size("without.vvproj"), size("with.vvproj"));
    println!("40 scenes, 480 shots, 300 files: {without} bytes without papers, {with} with, {} more", with - without);
    assert!(with - without < 800_000, "{}", with - without);
    assert_eq!(load(&dir.at("with.vvproj")).unwrap(), **e.project());
    if let Ok(out) = std::env::var("PAPERS_OUT") {
        std::fs::copy(dir.at("with.vvproj"), Path::new(&out).join("forty-scenes.vvproj")).unwrap();
    }
}
