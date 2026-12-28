//! A held scene, and a held range, may grow and shrink: what comes after moves along as a whole, and nothing else outside
//! changes.

use std::collections::BTreeMap;
use std::sync::Arc;
use vv_core::control::{Asks, Defaults, Gets, Part, Verdict};
use vv_core::edit::*;
use vv_core::query::{out_of_step, problems};
use vv_core::editor::PERSON;
use vv_core::*;

const SCOUT: &str = "Scout";
const EDDA: &str = "Edda";
const LONG: i64 = 240;

struct Film {
    e: Editor,
    m: Id,
    seq: Id,
    v: Vec<Id>,
    a: Vec<Id>,
    scenes: Vec<Id>,
    /// Two shots for each scene, picture and sound.
    shots: Vec<(Id, Id)>,
}

/// Four scenes of eight seconds with two shots each, on `pairs` picture tracks and as many sound tracks.
fn film(pairs: usize, scenes: bool) -> Film {
    let mut e = Editor::new(Project::new("Film"));
    let info = MediaInfo { duration: 600.0, width: 1920, height: 1080, has_video: true, has_audio: true, sample_rate: 48000, channels: 2, ..Default::default() };
    let item = serde_json::json!({ "id": 0, "name": "a.mp4", "path": "/media/a.mp4", "kind": "video", "info": info });
    let m = e.apply(Command::AddMedia { item: serde_json::from_value(item).unwrap() }).unwrap().first();
    let seq = e.project().active_sequence;
    for kind in [TrackKind::Video, TrackKind::Audio] {
        while e.project().active().tracks_of(kind).count() < pairs {
            e.apply(Command::AddTrack { sequence: seq, kind, name: None, index: None, role: None }).unwrap();
        }
    }
    let ids = |k| e.project().active().tracks_of(k).map(|t| t.id).collect::<Vec<_>>();
    let (v, a) = (ids(TrackKind::Video), ids(TrackKind::Audio));
    let mut f = Film { e, m, seq, v, a, scenes: vec![], shots: vec![] };
    for i in 0..8 {
        let c = Command::AddMediaClip { media: m, video_track: Some(f.v[0]), audio_track: Some(f.a[0]), start: i * 120, src_in: i as f64 * 10.0, src_out: Some(i as f64 * 10.0 + 4.0), placement: Placement::Overwrite };
        let o = f.e.apply(c).unwrap();
        f.shots.push((o.created[0], o.created[1]));
    }
    for i in (0..4).filter(|_| scenes) {
        let c = Command::AddScene { sequence: seq, start: i * LONG, duration: LONG, name: format!("S{}", i + 1), chapter: None };
        f.scenes.push(f.e.apply(c).unwrap().first());
    }
    f.e.control_mut().set_present(true);
    f
}

impl Film {
    fn by(&mut self, who: &str, c: Command) -> Result<Outcome, EditError> {
        self.e.set_author(who);
        let r = self.e.apply(c);
        self.e.set_author(PERSON);
        r
    }
    fn no(&mut self, who: &str, c: Command) -> String {
        let before = self.e.project().clone();
        let text = self.by(who, c).unwrap_err().to_string();
        assert!(Arc::ptr_eq(&before, self.e.project()), "a refused change changed something");
        text
    }
    fn hand(&mut self, who: &str, part: Part) -> u64 {
        let id = self.e.hand_over(who, part, None, Asks::Never, "").unwrap();
        self.said(who);
        id
    }
    fn scene(&mut self, who: &str, i: usize) -> u64 {
        self.hand(who, Part::Scene { scene: self.scenes[i] })
    }
    fn said(&mut self, who: &str) -> String {
        self.e.control_mut().take_messages(who).join(" | ")
    }
    fn s(&self) -> &Sequence {
        self.e.project().active()
    }
    fn span(&self, id: Id) -> (i64, i64) {
        let c = self.s().find_clip(id).unwrap().1;
        (c.start, c.end())
    }
    fn borders(&self) -> Vec<(i64, i64)> {
        self.s().scenes.iter().map(|x| (x.start, x.end())).collect()
    }
    fn alone(&mut self, track: Id, name: &str, start: i64, end: i64) -> Id {
        let c = self.sound(track, name, start, end - start, Placement::Overwrite);
        self.by(PERSON, c).unwrap().first()
    }
    fn sound(&self, track: Id, name: &str, start: i64, duration: i64, placement: Placement) -> Command {
        let clip = NewClip { name: name.into(), duration: Some(duration), src_in: 300.0, ..NewClip::new(Content::Media { media: self.m }, start) };
        Command::AddClip { track, clip: Box::new(clip), placement }
    }
    fn ok(&self) {
        assert_eq!(problems(self.e.project()), Vec::<String>::new());
        assert_eq!(out_of_step(self.s()), []);
    }
}

fn card(track: Id, name: &str, start: i64, duration: i64, placement: Placement) -> Command {
    let clip = NewClip { name: name.into(), duration: Some(duration), ..NewClip::new(Content::Generator { kind: "solid".into() }, start) };
    Command::AddClip { track, clip: Box::new(clip), placement }
}

fn trim(id: Id, edge: Edge, to: i64) -> Command {
    Command::Trim { id, edge, to, ripple: true, linked: true }
}

/// What lies outside `[x, y)`, worked out here and not with the code under test: everything with its place, where what comes
/// after counts from the end of the stretch.
fn outside(s: &Sequence, x: i64, y: i64) -> Vec<String> {
    let mut v = vec![];
    let place = |start: i64, end: i64| if start >= y { Some(format!("end+{}", start - y)) } else if end <= x { Some(start.to_string()) } else { None };
    for (t, c) in s.clips() {
        let at = match (c.start < x, c.end() > y) {
            _ if c.start >= y || c.end() <= x => place(c.start, c.end()).unwrap(),
            (true, false) => c.start.to_string(),
            (false, true) => format!("end-{}", y - c.start),
            (true, true) => format!("{} to end-{}", c.start, c.end() - y),
            _ => continue,
        };
        v.push(format!("{} {} {at} {} {:?} {}", t.id, c.id, c.duration, c.link, c.src_in));
    }
    v.extend(s.markers.iter().filter_map(|m| Some(format!("marker {} {} {}", m.id, m.name, place(m.frame, m.frame + 1)?))));
    v.extend(s.notes.iter().filter_map(|m| Some(format!("note {} {} {}", m.id, m.text, place(m.frame, m.frame + 1)?))));
    v.extend(s.scenes.iter().filter_map(|m| Some(format!("scene {} {} {} {}", m.id, m.name, place(m.start, m.end())?, m.duration))));
    v
}

#[test]
fn a_held_scene_grows_and_shrinks_and_the_scenes_after_it_move_along() {
    let mut f = film(2, true);
    let marker = f.by(PERSON, Command::AddMarker { sequence: f.seq, frame: 500, duration: 0, name: "Turn".into(), note: String::new(), color: 0 }).unwrap().first();
    let job = f.scene(SCOUT, 1);
    let (a, b, next) = (f.shots[2].0, f.shots[3].0, f.shots[4].0);
    f.by(SCOUT, trim(a, Edge::End, 330)).unwrap();
    assert_eq!((f.span(a), f.span(b), f.span(next)), ((240, 330), (330, 450), (450, 570)));
    assert_eq!(f.borders(), [(0, 240), (240, 450), (450, 690), (690, 930)]);
    assert_eq!(f.s().markers.iter().find(|m| m.id == marker).unwrap().frame, 470);
    f.by(SCOUT, trim(b, Edge::End, 500)).unwrap();
    assert_eq!((f.span(b), f.borders()[1..3].to_vec()), ((330, 500), vec![(240, 500), (500, 740)]));
    f.by(SCOUT, card(f.v[0], "New", 330, 60, Placement::Insert)).unwrap();
    f.by(SCOUT, Command::InsertSpace { sequence: f.seq, at: 300, frames: 10 }).unwrap();
    f.by(SCOUT, Command::Extract { sequence: f.seq, from: 290, to: 320 }).unwrap();
    f.by(SCOUT, Command::RemoveClips { ids: vec![b], ripple: true, linked: true }).unwrap();
    f.by(SCOUT, Command::SetSpeed { id: a, speed: Speed { rate: 2.0, ..Default::default() }, ripple: true, keep_length: false, linked: true }).unwrap();
    assert_eq!(f.borders()[0], (0, 240));
    f.ok();
    // The list of what it did names its own scene and nothing else, with how far the film moved.
    let since = f.e.control().since(job, f.e.project()).unwrap();
    assert!(since.changes.iter().all(|c| c.scene == Some(f.scenes[1])), "{:?}", since.changes);
    let (_, end) = f.borders()[1];
    assert!(since.changes.iter().flat_map(|c| &c.ranges).all(|r| r.0 >= 240 && r.1 <= end.max(570)), "{:?}", since.changes);
    assert_eq!(since.changes.iter().take(2).map(|c| c.moved_by).collect::<Vec<_>>(), [-30, 50]);
    assert_eq!(f.e.control().view(f.e.project()).of(SCOUT).unwrap().pieces.iter().map(|p| (p.start, p.end)).collect::<Vec<_>>(), [(240, end)]);
    // Everything goes back, step by step, as it was.
    for _ in 0..7 {
        f.e.undo_by(SCOUT).unwrap().unwrap();
    }
    assert_eq!((f.borders(), f.span(next)), (vec![(0, 240), (240, 480), (480, 720), (720, 960)], (480, 600)));
    f.ok();
}

#[test]
fn a_ripple_in_a_scene_of_someone_else_is_refused_and_says_what_would_change() {
    let mut f = film(2, true);
    f.scene(SCOUT, 1);
    let e = f.no(SCOUT, trim(f.shots[4].0, Edge::End, 560));
    assert!(e.contains("You hold scene 2, 'S2'") && e.contains("Nothing was changed"), "{e}");
    f.no(SCOUT, trim(f.shots[0].0, Edge::End, 60));
    f.no(SCOUT, Command::InsertSpace { sequence: f.seq, at: 100, frames: 10 });
    f.no(SCOUT, Command::Extract { sequence: f.seq, from: 400, to: 500 });
    f.no(SCOUT, Command::RemoveClips { ids: vec![f.shots[2].0, f.shots[3].0], ripple: true, linked: true });
    // Two ripples as one step count together: a change outside is found also when the length comes out right.
    let two = vec![trim(f.shots[2].0, Edge::End, 330), trim(f.shots[4].0, Edge::End, 600)];
    f.no(SCOUT, Command::Batch { label: "Two".into(), commands: two });
    let two = vec![trim(f.shots[2].0, Edge::End, 330), trim(f.shots[3].0, Edge::End, 500)];
    f.by(SCOUT, Command::Batch { label: "Two".into(), commands: two }).unwrap();
    assert_eq!(f.borders()[1], (240, 500));
    f.ok();
}

#[test]
fn music_across_the_border() {
    // (start, end, the frame the ripple works at, may it land)
    for (start, end, to, lands) in [(100, 700, 330, false), (300, 700, 330, false), (100, 300, 330, true), (400, 700, 330, true), (500, 700, 330, true), (0, 240, 330, true)] {
        let mut f = film(3, true);
        let music = f.alone(f.a[1], "music", start, end);
        f.scene(SCOUT, 1);
        let c = trim(f.shots[2].0, Edge::End, to);
        if lands {
            f.by(SCOUT, c).unwrap_or_else(|e| panic!("{start} to {end}: {e}"));
            let by = if start >= 360 { -30 } else { 0 };
            assert_eq!((f.span(music), f.borders()[2]), ((start + by, end + by), (450, 690)), "{start} to {end}");
        } else {
            let e = f.no(SCOUT, c);
            assert!(e.contains("'music' on track 'A2'") && e.contains("runs on past") && e.contains("30 frames"), "{start} to {end}: {e}");
        }
        f.ok();
        // On a locked track nothing moves. Music there that lies after the scene would lose its place under the picture.
        let mut f = film(3, true);
        f.alone(f.a[1], "music", start, end);
        f.by(PERSON, Command::UpdateTrack { id: f.a[1], patch: TrackPatch { locked: Some(true), ..Default::default() } }).unwrap();
        f.scene(SCOUT, 1);
        assert_eq!(f.by(SCOUT, trim(f.shots[2].0, Edge::End, to)).is_ok(), end <= 480, "locked, {start} to {end}");
    }
}

#[test]
fn a_transition_at_the_border_stays_or_the_change_is_refused() {
    let mut f = film(2, true);
    let (last, first) = (f.shots[3].0, f.shots[4].0);
    f.by(PERSON, Command::Trim { id: last, edge: Edge::End, to: 460, ripple: true, linked: true }).unwrap();
    f.by(PERSON, Command::AddTransition { track: f.v[0], left: Some(last), right: Some(first), kind: "cross_dissolve".into(), duration: 20, align: Align::Center, ease: None, params: Default::default() }).unwrap();
    let border = f.borders()[1].1;
    f.scene(SCOUT, 1);
    // The cut moves with the border, and the transition on it.
    f.by(SCOUT, trim(last, Edge::End, border - 40)).unwrap();
    assert_eq!((f.span(last).1, f.span(first).0, f.s().track(f.v[0]).unwrap().transitions[0].duration), (border - 40, border - 40, 20));
    f.by(SCOUT, trim(f.shots[2].0, Edge::End, 330)).unwrap();
    assert_eq!(f.s().track(f.v[0]).unwrap().transitions.len(), 1);
    // Without its last shot the scene would take half of the transition away from the next one.
    let e = f.no(SCOUT, Command::RemoveClips { ids: vec![last], ripple: true, linked: true });
    assert!(e.contains("the transition at") && e.contains("would change"), "{e}");
    let t = f.s().track(f.v[0]).unwrap().transitions[0].id;
    f.no(SCOUT, Command::RemoveTransition { id: t });
    f.ok();
}

#[test]
fn a_shot_can_go_in_at_the_first_and_at_the_last_frame_of_the_scene() {
    let mut f = film(2, true);
    f.scene(SCOUT, 1);
    let first = f.by(SCOUT, card(f.v[0], "First", 240, 40, Placement::Insert)).unwrap().first();
    assert_eq!((f.span(first), f.borders()[..3].to_vec()), ((240, 280), vec![(0, 240), (240, 520), (520, 760)]));
    let last = f.by(SCOUT, card(f.v[0], "Last", 520, 30, Placement::Insert)).unwrap().first();
    assert_eq!((f.span(last), f.borders()[..3].to_vec()), ((520, 550), vec![(0, 240), (240, 550), (550, 790)]));
    // At the same frame the person's own insert goes to the earlier scene, as ever.
    f.by(PERSON, card(f.v[0], "Mine", 240, 10, Placement::Insert)).unwrap();
    assert_eq!(f.borders()[..2], [(0, 250), (250, 560)]);
    f.ok();
    // The last scene of the film grows at its end too.
    let mut f = film(2, true);
    f.scene(SCOUT, 3);
    f.by(SCOUT, trim(f.shots[7].0, Edge::End, 1000)).unwrap();
    f.by(SCOUT, card(f.v[0], "End card", 1000, 90, Placement::Insert)).unwrap();
    assert_eq!(f.borders()[3], (720, 1090));
    f.by(SCOUT, trim(f.shots[7].0, Edge::End, 900)).unwrap();
    assert_eq!(f.borders()[3], (720, 990));
    f.ok();
}

#[test]
fn two_agents_in_neighbouring_scenes_both_ripple_and_each_takes_its_own_back() {
    let mut f = film(2, true);
    let start = f.e.project().clone();
    f.scene(SCOUT, 1);
    f.scene(EDDA, 2);
    f.by(SCOUT, trim(f.shots[2].0, Edge::End, 330)).unwrap();
    let told = f.said(EDDA);
    assert!(told.contains("Scout made its part 30 frames shorter") && told.contains("moved by -30 frames"), "{told}");
    assert_eq!(f.said(SCOUT), "");
    // Edda's scene went with its footage, so she goes on in it, and not in the one before.
    f.by(EDDA, trim(f.shots[4].0, Edge::End, 510)).unwrap();
    assert_eq!(f.borders(), [(0, 240), (240, 450), (450, 630), (630, 870)]);
    assert_eq!(f.said(SCOUT), "", "what comes after a part does not concern it");
    f.no(EDDA, trim(f.shots[3].0, Edge::End, 400));
    f.no(SCOUT, trim(f.shots[4].0, Edge::End, 500));
    let holds = |f: &Film, who: &str| f.e.control().view(f.e.project()).of(who).unwrap().pieces.iter().map(|p| (p.start, p.end)).collect::<Vec<_>>();
    assert_eq!((holds(&f, SCOUT), holds(&f, EDDA)), (vec![(240, 450)], vec![(450, 630)]));
    // Scout's step moved the film under Edda's, so hers goes first. The sentence says so.
    let e = f.e.undo_by(SCOUT).unwrap_err().to_string();
    assert!(e.contains("cannot be taken back alone") && e.contains("Edda"), "{e}");
    f.e.undo_by(EDDA).unwrap().unwrap();
    f.e.undo_by(SCOUT).unwrap().unwrap();
    assert_eq!(f.e.project().active(), start.active());
    f.e.redo_by(SCOUT).unwrap().unwrap();
    f.e.redo_by(EDDA).unwrap().unwrap();
    assert_eq!(f.borders(), [(0, 240), (240, 450), (450, 630), (630, 870)]);
    f.ok();
    // The person's own undo stays apart from both.
    f.e.undo_by(EDDA).unwrap().unwrap();
    f.e.undo_by(SCOUT).unwrap().unwrap();
    assert_eq!(f.e.undo(), Some("Add scene".into()));
}

#[test]
fn a_held_range_grows_and_shrinks_with_its_footage() {
    let mut f = film(2, false);
    f.hand(SCOUT, Part::Range { start: 720, end: 960 });
    f.hand(EDDA, Part::Range { start: 240, end: 480 });
    let part = |f: &Film, who: &str| match f.e.control().job_of(who).unwrap().part { Part::Range { start, end } => (start, end), _ => unreachable!() };
    // At the end of the film nothing lies outside, so the range grows with what is put there.
    f.by(SCOUT, trim(f.shots[7].0, Edge::End, 1000)).unwrap();
    assert_eq!(part(&f, SCOUT), (720, 1000));
    let end = f.by(SCOUT, card(f.v[0], "End card", 1000, 90, Placement::Append)).unwrap().first();
    assert_eq!((f.span(end), part(&f, SCOUT)), ((1000, 1090), (720, 1090)));
    f.by(SCOUT, trim(f.shots[6].0, Edge::End, 780)).unwrap();
    assert_eq!(f.span(end), (940, 1030));
    // In the middle of the film what comes after moves along, and the other range with it.
    f.by(EDDA, trim(f.shots[2].0, Edge::End, 300)).unwrap();
    assert_eq!((part(&f, EDDA), part(&f, SCOUT).0, f.span(f.shots[6].0)), ((240, 420), 660, (660, 720)));
    assert!(f.said(SCOUT).contains("Edda made its part 60 frames shorter"));
    f.by(SCOUT, trim(f.shots[6].0, Edge::End, 700)).unwrap();
    f.no(EDDA, trim(f.shots[4].0, Edge::End, 460));
    f.no(SCOUT, card(f.v[0], "Early", 600, 30, Placement::Insert));
    f.ok();
    let mut f = film(2, false);
    f.hand(EDDA, Part::Range { start: 240, end: 480 });
    f.by(EDDA, trim(f.shots[2].0, Edge::End, 300)).unwrap();
    f.e.undo_by(EDDA).unwrap().unwrap();
    assert_eq!(part(&f, EDDA), (240, 480));
}

#[test]
fn an_agent_with_the_whole_film_works_around_a_scene_the_person_took() {
    let mut f = film(2, true);
    f.hand(SCOUT, Part::Film);
    f.by(PERSON, trim(f.shots[4].0, Edge::End, 580)).unwrap();
    f.said(SCOUT);
    let own = outside(f.s(), 0, 480).len();
    f.by(SCOUT, trim(f.shots[0].0, Edge::End, 100)).unwrap();
    f.by(SCOUT, trim(f.shots[6].0, Edge::End, f.span(f.shots[6].0).1 - 10)).unwrap();
    assert_eq!((f.borders()[2], outside(f.s(), 0, 460).len()), ((460, 680), own));
    let e = f.no(SCOUT, trim(f.shots[4].0, Edge::End, 500));
    assert!(e.contains("without one place that the person edited since"), "{e}");
    f.no(SCOUT, trim(f.shots[5].0, Edge::End, 660));
    f.ok();
}

#[test]
fn notes_and_markers_of_others_move_along_and_keep_their_words() {
    let mut f = film(2, true);
    let note = |f: &mut Film, frame: i64, text: &str| f.by(PERSON, Command::AddNote { sequence: f.seq, frame, text: text.into(), by: PERSON.into() }).unwrap().first();
    let (before, inside, cut, after) = (note(&mut f, 100, "before"), note(&mut f, 400, "inside"), note(&mut f, 340, "cut"), note(&mut f, 700, "after"));
    f.scene(SCOUT, 1);
    f.by(SCOUT, trim(f.shots[2].0, Edge::End, 330)).unwrap();
    let at = |f: &Film, id: Id| f.s().note(id).unwrap().frame;
    assert_eq!([before, inside, cut, after].map(|n| at(&f, n)), [100, 370, 330, 670]);
    // A note in time that is cut out lies at the cut, inside the scene, and never on the next one.
    let edge = note(&mut f, 445, "edge");
    f.scene(SCOUT, 1);
    f.by(SCOUT, trim(f.shots[3].0, Edge::End, 420)).unwrap();
    assert_eq!((f.borders()[1], at(&f, edge)), ((240, 420), 420));
    f.ok();
}

#[test]
fn the_person_takes_a_change_that_moved_the_film_back_as_a_whole() {
    let mut f = film(2, true);
    let start = f.e.project().clone();
    let job = f.scene(SCOUT, 1);
    f.by(SCOUT, trim(f.shots[2].0, Edge::End, 330)).unwrap();
    f.by(SCOUT, trim(f.shots[3].0, Edge::End, 420)).unwrap();
    let ids: Vec<u64> = f.e.control().since(job, f.e.project()).unwrap().changes.iter().map(|c| c.id).collect();
    let e = f.e.undo_change(ids[0]).unwrap_err().to_string();
    assert!(e.contains("cannot be taken back alone"), "{e}");
    f.e.undo_change(ids[1]).unwrap();
    assert_eq!((f.span(f.shots[3].0), f.borders()[1]), ((330, 450), (240, 450)));
    assert_eq!(f.e.control().change(ids[1]).unwrap().1.verdict, Verdict::Undone);
    f.e.undo().unwrap();
    // All of a hand-over goes back at once while nobody else made a step.
    let mut f = film(2, true);
    let job = f.scene(SCOUT, 1);
    f.by(SCOUT, trim(f.shots[2].0, Edge::End, 330)).unwrap();
    f.by(SCOUT, card(f.v[1], "Sign", 300, 50, Placement::Overwrite)).unwrap();
    f.by(SCOUT, trim(f.shots[3].0, Edge::End, 420)).unwrap();
    assert_eq!(f.e.undo_job(job).unwrap(), (3, 0));
    assert_eq!(f.borders(), start.active().scenes.iter().map(|x| (x.start, x.end())).collect::<Vec<_>>());
    assert_eq!(f.span(f.shots[7].0), (840, 960));
    f.ok();
}

#[test]
fn a_new_agent_that_ripples_in_a_scene_asks_for_that_scene() {
    let mut f = film(2, true);
    f.e.control_mut().set_defaults(Defaults { gets: Gets::Scene, asks: Asks::Never });
    let e = f.no(SCOUT, trim(f.shots[2].0, Edge::End, 330));
    assert!(e.contains("The person was asked to hand you scene 2, 'S2'"), "{e}");
    assert_eq!(f.e.control().requests()[0].part, Part::Scene { scene: f.scenes[1] });
    f.no(EDDA, Command::RemoveScene { id: f.scenes[2] });
    assert_eq!(f.e.control().requests()[1].part, Part::Film);
}

#[test]
fn a_trial_run_says_the_same_and_leaves_no_trace() {
    let mut f = film(2, true);
    f.scene(SCOUT, 1);
    f.e.set_author(SCOUT);
    let before = f.e.project().clone();
    assert!(f.e.judge(&[trim(f.shots[2].0, Edge::End, 330)]).is_ok());
    assert!(f.e.judge(&[card(f.v[0], "First", 240, 40, Placement::Insert)]).is_ok());
    assert!(f.e.judge(&[trim(f.shots[4].0, Edge::End, 500)]).is_err());
    assert!(Arc::ptr_eq(&before, f.e.project()));
    // A change after it that moves nothing is not taken for the one that was tried.
    f.e.apply(card(f.v[1], "Sign", 300, 20, Placement::Overwrite)).unwrap();
    f.e.set_author(PERSON);
    let job = f.e.control().job_of(SCOUT).unwrap();
    assert_eq!((job.changes.len(), job.changes[0].moved_by, job.changes[0].ranges.clone()), (1, 0, vec![(300, 320)]));
}

/// Many ripples by three agents on thirty tracks. After every one of them all that lies outside the agent's part is where it
/// was, or moved by the one amount by which the part grew.
#[test]
fn nothing_outside_a_part_ever_changes_on_thirty_tracks() {
    let mut landed = 0;
    let mut refused: BTreeMap<String, usize> = BTreeMap::new();
    for seed in 1..=6u64 {
        let mut n = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut dice = move |most: i64| {
            n ^= n << 13;
            n ^= n >> 7;
            n ^= n << 17;
            (n % most.max(1) as u64) as i64
        };
        let mut f = film(15, true);
        for i in 0..60 {
            let (on, start, long) = (1 + dice(14) as usize, dice(940), 10 + dice(60));
            // Most clips lie in one scene, a few run across a border.
            let start = if i % 9 == 0 { start } else { start / LONG * LONG + dice(LONG - long) };
            let audio = dice(2) == 0;
            let c = if audio { f.sound(f.a[on], &format!("s{i}"), start, long, Placement::Strict) } else { card(f.v[on], &format!("p{i}"), start, long, Placement::Strict) };
            let _ = f.by(PERSON, c);
            let _ = f.by(PERSON, Command::AddMarker { sequence: f.seq, frame: dice(960), duration: 0, name: format!("m{i}"), note: String::new(), color: 0 });
        }
        let pair = Command::AddMediaClip { media: f.m, video_track: Some(f.v[1]), audio_track: Some(f.a[1]), start: 500, src_in: 0.0, src_out: Some(2.0), placement: Placement::Overwrite };
        f.by(PERSON, pair).unwrap();
        for (who, i) in [(SCOUT, 0), (EDDA, 1), ("Finn", 2)] {
            f.scene(who, i);
        }
        for step in 0..60 {
            let i = dice(3) as usize;
            let who = [SCOUT, EDDA, "Finn"][i];
            let scene = f.scenes[i];
            let Some((x, y)) = f.s().scene(scene).map(|s| (s.start, s.end())) else { continue };
            let inside: Vec<Id> = f.s().clips().filter(|(_, c)| c.start >= x && c.end() <= y).map(|(_, c)| c.id).collect();
            let Some(id) = inside.get(dice(inside.len() as i64) as usize).copied() else { continue };
            let (a, b) = f.span(id);
            let c = match dice(8) {
                0 | 1 => trim(id, Edge::End, a + 1 + dice(b - a + 30)),
                2 => trim(id, Edge::Start, a + dice(b - a)),
                3 => Command::RemoveClips { ids: vec![id], ripple: true, linked: true },
                4 => card(f.v[dice(15) as usize], &format!("n{step}"), x + dice(y - x + 1), 1 + dice(30), Placement::Insert),
                5 => Command::Extract { sequence: f.seq, from: x + dice(y - x), to: x + dice(y - x + 3) },
                6 => Command::InsertSpace { sequence: f.seq, at: x + dice(y - x + 1), frames: 1 + dice(20) },
                _ => Command::SetSpeed { id, speed: Speed { rate: 0.5 + dice(4) as f64 * 0.5, ..Default::default() }, ripple: true, keep_length: false, linked: true },
            };
            let (before, said) = (f.e.project().clone(), format!("seed {seed} step {step} {who}: {c:?}"));
            match f.by(who, c) {
                Ok(_) => {
                    landed += 1;
                    let now = f.s().scene(scene).unwrap();
                    assert_eq!(now.start, x, "{said}");
                    assert_eq!(outside(before.active(), x, y), outside(f.s(), x, now.end()), "{said}");
                    assert_eq!(problems(f.e.project()), Vec::<String>::new(), "{said}");
                    if dice(4) == 0 && !Arc::ptr_eq(&before, f.e.project()) {
                        f.e.undo_by(who).unwrap_or_else(|e| panic!("{said}: {e}"));
                        assert_eq!(f.e.project().active(), before.active(), "undo of {said}");
                    }
                }
                Err(e) => {
                    assert!(Arc::ptr_eq(&before, f.e.project()), "{said}");
                    *refused.entry(e.to_string().split(['\'', ':']).nth(3).unwrap_or("").chars().take(60).collect()).or_default() += 1;
                }
            }
        }
    }
    println!("{landed} landed, refused: {refused:?}");
    assert!(landed > 100, "only {landed} landed: {refused:?}");
}

#[test]
fn the_question_costs_little_on_a_long_film() {
    let mut f = film(15, false);
    let mut p = (**f.e.project()).clone();
    let ids: Vec<Id> = (0..5000).map(|_| p.new_id()).collect();
    let scenes: Vec<Id> = (0..40).map(|_| p.new_id()).collect();
    let s = Arc::make_mut(p.sequences.iter_mut().find(|s| s.id == f.seq).unwrap());
    let tracks: Vec<usize> = (0..s.tracks.len()).collect();
    s.tracks.iter_mut().for_each(|t| Arc::make_mut(t).clips.clear());
    for (i, id) in ids.iter().enumerate() {
        let c = Clip::new(*id, "c", Content::Generator { kind: "solid".into() }, (i / 30) as i64 * 60, 50);
        Arc::make_mut(&mut s.tracks[tracks[i % 30]]).clips.push(Arc::new(c));
    }
    s.scenes = scenes.iter().enumerate().map(|(i, id)| Scene { id: *id, name: format!("S{i}"), start: i as i64 * LONG, duration: LONG, chapter: None, note: String::new() }).collect();
    f.e = Editor::new(p);
    f.e.control_mut().set_present(true);
    f.scenes = scenes;
    f.scene(SCOUT, 3);
    let first = ids[12 * 30];
    let time = |f: &mut Film, who: &str| {
        let mut v: Vec<f64> = (0..15)
            .map(|i| {
                let c = Command::Batch { label: "All".into(), commands: (0..30).map(|k| Command::Trim { id: ids[12 * 30 + k], edge: Edge::End, to: if i % 2 == 0 { 760 } else { 770 }, ripple: k == 0, linked: false }).collect() };
                let t = std::time::Instant::now();
                f.by(who, c).unwrap();
                t.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        v.sort_by(f64::total_cmp);
        v[7]
    };
    let agent = time(&mut f, SCOUT);
    assert_eq!(f.span(first), (720, 760));
    let now = f.e.project().clone();
    f.e.control_mut().take_back(SCOUT, &now);
    let person = time(&mut f, PERSON);
    println!("a ripple on 5,000 clips: {agent:.1} ms by an agent in its scene, {person:.1} ms by the person");
    assert!(agent < person * 4.0 + 60.0, "{agent} ms against {person} ms");
}
