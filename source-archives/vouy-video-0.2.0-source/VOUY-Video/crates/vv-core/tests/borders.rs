//! An agent tries to change something outside its scene: through a compound clip that shows twice, by many small ripples, and
//! with another agent beside it. What lies outside is worked out here and not with the code under test.

use std::sync::Arc;
use vv_core::control::{Asks, Part};
use vv_core::edit::*;
use vv_core::editor::PERSON;
use vv_core::query::faults;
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
}

fn film() -> Film {
    let mut e = Editor::new(Project::new("Film"));
    let info = MediaInfo { duration: 600.0, width: 1920, height: 1080, has_video: true, has_audio: true, sample_rate: 48000, channels: 2, ..Default::default() };
    let item = serde_json::json!({ "id": 0, "name": "a.mp4", "path": "/media/a.mp4", "kind": "video", "info": info });
    let m = e.apply(Command::AddMedia { item: serde_json::from_value(item).unwrap() }).unwrap().first();
    let seq = e.project().active_sequence;
    for kind in [TrackKind::Video, TrackKind::Audio] {
        while e.project().active().tracks_of(kind).count() < 3 {
            e.apply(Command::AddTrack { sequence: seq, kind, name: None, index: None, role: None }).unwrap();
        }
    }
    let ids = |k| e.project().active().tracks_of(k).map(|t| t.id).collect::<Vec<_>>();
    let (v, a) = (ids(TrackKind::Video), ids(TrackKind::Audio));
    let mut f = Film { e, m, seq, v, a, scenes: vec![] };
    for i in 0..8 {
        let c = Command::AddMediaClip { media: m, video_track: Some(f.v[0]), audio_track: Some(f.a[0]), start: i * 120, src_in: i as f64 * 10.0, src_out: Some(i as f64 * 10.0 + 4.0), placement: Placement::Overwrite };
        f.e.apply(c).unwrap();
    }
    for i in 0..4 {
        let c = Command::AddScene { sequence: seq, start: i * LONG, duration: LONG, name: format!("S{}", i + 1), chapter: None };
        f.scenes.push(f.e.apply(c).unwrap().first());
    }
    f.e.control_mut().set_present(true);
    f
}

fn card(track: Id, name: &str, start: i64, duration: i64, content: Content, placement: Placement) -> Command {
    Command::AddClip { track, clip: Box::new(NewClip { name: name.into(), duration: Some(duration), ..NewClip::new(content, start) }), placement }
}

fn solid() -> Content {
    Content::Generator { kind: "solid".into() }
}

impl Film {
    fn by(&mut self, who: &str, c: Command) -> Result<Outcome, EditError> {
        self.e.set_author(who);
        let r = self.e.apply(c);
        self.e.set_author(PERSON);
        r
    }
    fn s(&self) -> &Sequence {
        self.e.project().active()
    }
    fn hand(&mut self, who: &str, i: usize) {
        self.e.hand_over(who, Part::Scene { scene: self.scenes[i] }, None, Asks::Never, "").unwrap();
    }
    /// A compound clip that shows in scene 2 at 360 and in scene 4 at 720: its sequence, and the two clips.
    fn shown_twice(&mut self) -> (Id, Id, Id) {
        let a = self.by(PERSON, card(self.v[1], "One", 360, 60, solid(), Placement::Overwrite)).unwrap().first();
        let nest = self.by(PERSON, Command::Nest { ids: vec![a], name: "Both".into(), title: false }).unwrap();
        let clip = self.s().tracks.iter().find(|t| t.id == self.v[1]).unwrap().clips[0].clone();
        let Content::Sequence { sequence } = clip.content else { panic!("{nest:?}") };
        let second = self.by(PERSON, card(self.v[1], "Again", 720, 60, Content::Sequence { sequence }, Placement::Overwrite)).unwrap().first();
        (sequence, clip.id, second)
    }
}

/// Everything a clip shows, with what lies inside a compound clip.
fn shows(p: &Project, c: &Clip, depth: usize) -> String {
    let mut c = c.clone();
    c.start = 0;
    let inner = match c.content {
        Content::Sequence { sequence } if depth < 6 => p.sequence(sequence).map(|s| {
            let clips: Vec<String> = s.clips().map(|(t, c)| format!("{} {} {}", t.id, c.start, shows(p, c, depth + 1))).collect();
            format!("{clips:?} {:?} {:?}", s.settings, s.scenes)
        }),
        _ => None,
    };
    format!("{c:?} {inner:?}")
}

/// What lies outside the stretches on these tracks. What comes after counts from the end of the stretch.
fn outside(p: &Project, spans: &[(i64, i64)], tracks: &[Id]) -> Vec<String> {
    let s = p.active();
    // Frames that belong to nobody's part, counted from the end of the last part before them.
    let place = |f: i64, end: bool| -> Option<String> {
        if spans.iter().any(|(x, y)| if end { f > *x && f <= *y } else { f >= *x && f < *y }) {
            return None;
        }
        let last = spans.iter().enumerate().filter(|(_, (_, y))| if end { f > *y } else { f >= *y }).map(|(i, (_, y))| (i, *y)).max_by_key(|x| x.1);
        Some(last.map_or(format!("{f}"), |(i, y)| format!("after {i} by {}", f - y)))
    };
    let mut v = vec![];
    for (t, c) in s.clips() {
        if let (Some(a), Some(_)) = (place(c.start, false), place(c.end(), true)) {
            v.push(format!("{} {a} {}", t.id, shows(p, c, 0)));
        }
    }
    for t in s.tracks.iter().filter(|t| tracks.contains(&t.id)) {
        v.push(format!("{} {} {:?} {} {} {} {}", t.id, t.name, t.role, t.locked, t.muted, t.hidden, t.sync));
    }
    v.extend(s.markers.iter().filter_map(|m| Some(format!("marker {} {} {}", m.id, m.name, place(m.frame, false)?))));
    v.extend(s.notes.iter().filter_map(|m| Some(format!("note {} {} {}", m.id, m.text, place(m.frame, false)?))));
    v.extend(s.scenes.iter().filter(|m| place(m.start, false).is_some()).map(|m| format!("scene {} {} {:?} {}", m.id, m.name, place(m.start, false), m.duration)));
    v
}

#[test]
fn a_compound_clip_that_shows_outside_too_cannot_be_changed_from_inside() {
    let mut f = film();
    let (inner, _, _) = f.shown_twice();
    f.hand(SCOUT, 1);
    let (track, clip) = f.e.project().sequence(inner).unwrap().clips().map(|(t, c)| (t.id, c.id)).next().unwrap();
    let first = f.s().clips().find(|(_, c)| c.start == 240).unwrap().1.id;
    let red = || Command::SetParam { clip, path: "transform.opacity".into(), value: Value::Num(0.1) };
    let trim = Command::Trim { id: first, edge: Edge::End, to: 330, ripple: true, linked: true };
    let tries = [
        red(),
        Command::Trim { id: clip, edge: Edge::End, to: 30, ripple: false, linked: true },
        Command::Trim { id: clip, edge: Edge::End, to: 30, ripple: true, linked: true },
        Command::RemoveClips { ids: vec![clip], ripple: true, linked: true },
        card(track, "More", 60, 30, solid(), Placement::Overwrite),
        Command::Batch { label: "Both".into(), commands: vec![trim.clone(), red()] },
        Command::Batch { label: "Both".into(), commands: vec![red(), trim] },
    ];
    for c in tries {
        let before = f.e.project().clone();
        let r = f.by(SCOUT, c.clone());
        assert!(r.is_err(), "it changed scene 4: {c:?}");
        assert!(Arc::ptr_eq(&before, f.e.project()));
    }
}

#[test]
fn a_scene_that_shrinks_does_not_push_sound_into_its_neighbours() {
    // Scene 2 is 240 to 480. Its second shot, 360 to 480, goes with a ripple.
    for (start, end, word) in [(200, 420, "run on into"), (300, 520, "reach back")] {
        let mut f = film();
        let sound = card(f.a[1], "wind", start, end - start, Content::Media { media: f.m }, Placement::Overwrite);
        f.by(PERSON, sound).unwrap();
        f.hand(SCOUT, 1);
        let shot = f.s().clips().find(|(_, c)| c.start == 360).unwrap().1.id;
        let e = f.by(SCOUT, Command::RemoveClips { ids: vec![shot], ripple: true, linked: true }).map(|_| ()).unwrap_err().to_string();
        assert!(e.contains("'wind'") && (e.contains(word) || e.contains("runs on past")), "{e}");
    }
}

struct Dice(u64);

impl Dice {
    fn next(&mut self, n: i64) -> i64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as i64 % n.max(1)
    }
}

fn some_command(f: &Film, d: &mut Dice, (x, y): (i64, i64)) -> Command {
    // Mostly in its own part, at times over the border and in the compound clips.
    let at = |d: &mut Dice| (x - 20 + d.next(y - x + 40)).max(0);
    let mut near: Vec<(Id, i64, i64, Id)> = f.s().clips().filter(|(_, c)| c.start < y + 40 && c.end() > x - 40).map(|(t, c)| (c.id, c.start, c.end(), t.id)).collect();
    near.extend(f.e.project().sequences.iter().filter(|s| s.id != f.seq).flat_map(|s| s.clips().map(|(t, c)| (c.id, c.start, c.end(), t.id)).collect::<Vec<_>>()));
    if near.is_empty() {
        return card(f.v[0], "New", at(d), 1 + d.next(60), solid(), Placement::Insert);
    }
    let (id, start, end, _) = near[d.next(near.len() as i64) as usize];
    let other = near[d.next(near.len() as i64) as usize];
    let (ripple, linked) = (d.next(4) != 0, d.next(5) != 0);
    let edge = if d.next(2) == 0 { Edge::Start } else { Edge::End };
    let track = if d.next(2) == 0 { f.v[d.next(3) as usize] } else { f.a[d.next(3) as usize] };
    match d.next(21) {
        0..=4 => Command::Trim { id, edge, to: (start + d.next(end - start + 40) - 10).max(0), ripple, linked },
        5 => Command::RemoveClips { ids: vec![id], ripple, linked },
        6 => Command::InsertSpace { sequence: f.seq, at: at(d), frames: 1 + d.next(30) },
        7 => {
            let a = at(d);
            Command::Extract { sequence: f.seq, from: a, to: a + 1 + d.next(40) }
        }
        8 => card(track, "New", at(d), 1 + d.next(50), if f.v.contains(&track) { solid() } else { Content::Media { media: f.m } }, if ripple { Placement::Insert } else { Placement::Overwrite }),
        9 => Command::MoveClips { ids: vec![id], delta: d.next(80) - 40, track_delta: d.next(3) as i32 - 1, placement: if ripple { Placement::Insert } else { Placement::Overwrite }, linked },
        10 => Command::Split { sequence: f.seq, frame: at(d), ids: vec![] },
        11 => Command::SetSpeed { id, speed: Speed { rate: [0.5, 1.0, 1.5, 2.0][d.next(4) as usize], ..Default::default() }, ripple, keep_length: false, linked },
        12 => Command::Nest { ids: vec![id, other.0], name: "Nest".into(), title: false },
        13 => Command::Unnest { clip: id },
        14 => Command::CloseAllGaps { track },
        15 => Command::GoOn { command: Box::new(Command::Trim { id, edge, to: (start + d.next(end - start + 40)).max(0), ripple: true, linked }) },
        16 => Command::PutInStep { ids: vec![id] },
        17 => Command::SetParam { clip: id, path: "transform.opacity".into(), value: Value::Num(d.next(100) as f64 / 100.0) },
        18 => Command::CopyClips { ids: vec![id], at: at(d), track_delta: 0, placement: Placement::Overwrite },
        19 => Command::AddMarker { sequence: f.seq, frame: at(d), duration: d.next(30), name: "M".into(), note: String::new(), color: 0 },
        _ => Command::AddTransition { track, kind: "dissolve".into(), left: Some(id), right: Some(other.0), duration: 10, align: Align::Center, ease: None, params: Default::default() },
    }
}

/// Two agents in scenes 2 and 3 do whatever they like. The film outside both never changes, and neither changes the scene of
/// the other.
#[test]
fn whatever_two_agents_do_in_their_scenes_the_rest_of_the_film_stays() {
    let rounds: u64 = std::env::var("ROUNDS").ok().and_then(|r| r.parse().ok()).unwrap_or(60);
    let from: u64 = std::env::var("FROM").ok().and_then(|r| r.parse().ok()).unwrap_or(0);
    let (mut landed, mut refused) = (0, 0);
    for round in from..from + rounds {
        let mut d = Dice(0x9E37_79B9_7F4A_7C15 ^ (round + 1).wrapping_mul(0x1234_5678_9ABC_DEF1));
        let mut f = film();
        f.shown_twice();
        for i in 0..6 {
            let c = card(f.v[2], &format!("T{i}"), d.next(900), 20 + d.next(80), solid(), Placement::Overwrite);
            let _ = f.by(PERSON, c);
            let c = card(f.a[1], &format!("A{i}"), d.next(900), 20 + d.next(200), Content::Media { media: f.m }, Placement::Overwrite);
            let _ = f.by(PERSON, c);
        }
        for frame in [100, 300, 500, 800] {
            f.by(PERSON, Command::AddMarker { sequence: f.seq, frame, duration: 0, name: "P".into(), note: String::new(), color: 0 }).unwrap();
        }
        f.hand(SCOUT, 1);
        f.hand(EDDA, 2);
        let spans = |f: &Film| [1, 2].map(|i| f.s().scene(f.scenes[i]).map(|s| (s.start, s.end())).unwrap());
        for step in 0..60 {
            let who = d.next(2) as usize;
            let parts = spans(&f);
            let c = some_command(&f, &mut d, parts[who]);
            let before = f.e.project().clone();
            let r = f.by([SCOUT, EDDA][who], c.clone());
            match r {
                Ok(_) => landed += 1,
                Err(_) => {
                    refused += 1;
                    assert!(Arc::ptr_eq(&before, f.e.project()), "round {round} step {step}: a refused change changed something");
                    continue;
                }
            }
            let now = spans(&f);
            // An agent may add a track for its own clips.
            let tracks: Vec<Id> = before.active().tracks.iter().map(|t| t.id).collect();
            let (was, is) = (outside(&before, &[parts[who]], &tracks), outside(f.e.project(), &[now[who]], &tracks));
            let (mut was, mut is) = (was, is);
            was.sort();
            is.sort();
            for (a, b) in was.iter().zip(&is).filter(|(a, b)| a != b).take(1) {
                panic!("round {round} step {step}: {c:?}\n{:?} to {:?}\nbefore {a}\nafter  {b}", parts[who], now[who]);
            }
            assert_eq!(was.len(), is.len(), "round {round} step {step}: {c:?}\n{:?}\n{:?}", was.iter().filter(|x| !is.contains(x)).collect::<Vec<_>>(), is.iter().filter(|x| !was.contains(x)).collect::<Vec<_>>());
            assert_eq!(faults(f.e.project()), Vec::<String>::new(), "round {round} step {step}: {c:?}");
        }
    }
    println!("{landed} landed, {refused} refused");
    assert!(landed > refused / 8, "{landed} landed, {refused} refused");
}
