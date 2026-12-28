//! Picture and sound stay in step: ripples that stop at what is in the way, clips that are out of step and the way back, and
//! what things stick to while they are moved.

use std::sync::Arc;
use std::time::Instant;
use vv_core::edit::*;
use vv_core::query::{self, SnapKind, out_of_step, problems};
use vv_core::*;

struct T {
    e: Editor,
    m: Id,
    seq: Id,
    v: Vec<Id>,
    a: Vec<Id>,
}

fn media(name: &str, seconds: f64, video: bool, analysis: Option<serde_json::Value>) -> MediaItem {
    let info = MediaInfo { duration: seconds, width: 1920, height: 1080, has_video: video, has_audio: true, sample_rate: 48000, channels: 2, ..Default::default() };
    let kind = if video { "video" } else { "audio" };
    serde_json::from_value(serde_json::json!({ "id": 0, "name": name, "path": format!("/media/{name}"), "kind": kind, "info": info, "analysis": analysis })).unwrap()
}

/// `pairs` picture tracks and as many sound tracks, at 30 frames a second.
fn setup(pairs: usize) -> T {
    let mut e = Editor::new(Project::new("Test"));
    let m = e.apply(Command::AddMedia { item: Box::new(media("a.mp4", 600.0, true, None)) }).unwrap().first();
    let seq = e.project().active_sequence;
    for kind in [TrackKind::Video, TrackKind::Audio] {
        while e.project().active().tracks_of(kind).count() < pairs {
            e.apply(Command::AddTrack { sequence: seq, kind, name: None, index: None, role: None }).unwrap();
        }
    }
    let ids = |k| e.project().active().tracks_of(k).map(|t| t.id).collect::<Vec<_>>();
    let (v, a) = (ids(TrackKind::Video), ids(TrackKind::Audio));
    T { e, m, seq, v, a }
}

impl T {
    fn run(&mut self, c: Command) -> Outcome {
        self.e.apply(c).unwrap()
    }
    /// A picture with its sound.
    fn pair(&mut self, on: usize, start: i64, frames: i64, src: f64) -> (Id, Id) {
        let (v, a) = (self.v[on], self.a[on]);
        let o = self.run(Command::AddMediaClip { media: self.m, video_track: Some(v), audio_track: Some(a), start, src_in: src, src_out: Some(src + frames as f64 / 30.0), placement: Placement::Overwrite });
        (o.created[0], o.created[1])
    }
    fn alone(&mut self, track: Id, name: &str, start: i64, end: i64) -> Id {
        let clip = NewClip { duration: Some(end - start), name: name.into(), ..NewClip::new(Content::Media { media: self.m }, start) };
        self.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite }).first()
    }
    fn s(&self) -> &Sequence {
        self.e.project().active()
    }
    fn span(&self, id: Id) -> (i64, i64) {
        let c = self.s().find_clip(id).unwrap().1;
        (c.start, c.end())
    }
    fn link(&self, id: Id) -> Option<Id> {
        self.s().find_clip(id).unwrap().1.link
    }
    fn track(&mut self, id: Id, patch: TrackPatch) {
        self.run(Command::UpdateTrack { id, patch });
    }
    fn slide(&mut self, id: Id, delta: i64) {
        self.run(Command::MoveClips { ids: vec![id], delta, track_delta: 0, placement: Placement::Overwrite, linked: false });
    }
    fn apart(&self) -> Vec<(Id, Id, i64)> {
        out_of_step(self.s()).iter().map(|r| (r.clip, r.other, r.frames)).collect()
    }
    fn ok(&self) {
        assert_eq!(problems(self.e.project()), Vec::<String>::new());
    }
}

fn trim(id: Id, to: i64) -> Command {
    Command::Trim { id, edge: Edge::End, to, ripple: true, linked: true }
}

#[test]
fn a_ripple_stops_at_the_clip_in_the_way_and_names_it() {
    let mut t = setup(2);
    let (a, aa) = t.pair(0, 0, 60, 0.0);
    let (b, ba) = t.pair(0, 60, 60, 5.0);
    let voice = t.alone(t.a[1], "voice", 30, 70);
    let next = t.alone(t.a[1], "next line", 75, 90);
    let o = t.run(trim(a, 40));
    // The line that has to move with its picture has five frames of room, so everything goes five frames.
    assert_eq!((t.span(a), t.span(aa), t.span(b), t.span(ba), t.span(next)), ((0, 55), (0, 55), (55, 115), (55, 115), (70, 85)));
    assert_eq!(t.span(voice), (30, 70));
    let block = &o.blocked[0];
    assert_eq!((o.blocked.len(), block.sequence, block.at, block.wanted, block.moved, block.went_on), (1, t.seq, 60, -20, -5, false));
    let w = &block.clips[0];
    assert_eq!((w.clip, w.name.as_str(), w.track, w.frame, w.stuck, w.room, w.why), (Some(voice), "voice", t.a[1], 70, next, 5, Why::NoRoom));
    assert_eq!(o.notes, ["What comes after moved 5 of 20 frames, so that all stays in step: 'voice' on Sound is in the way at 0:02."]);
    assert_eq!(t.apart(), []);
    t.ok();
    // The answer to a program carries it, and says nothing when nothing was in the way.
    let json = serde_json::to_value(&o).unwrap();
    assert_eq!((&json["blocked"][0]["clips"][0]["clip"], &json["blocked"][0]["clips"][0]["why"]), (&serde_json::json!(voice), &serde_json::json!("no_room")));
    let free = t.run(trim(a, 70));
    assert_eq!((free.blocked.len(), serde_json::to_value(&free).unwrap().get("blocked")), (0, None));
    assert_eq!(t.span(next), (85, 100));
}

#[test]
fn the_caller_can_choose_to_go_on() {
    let mut t = setup(2);
    let (a, _) = t.pair(0, 0, 60, 0.0);
    let (b, ba) = t.pair(0, 60, 60, 5.0);
    let voice = t.alone(t.a[1], "voice", 30, 70);
    let next = t.alone(t.a[1], "next line", 75, 90);
    let o = t.run(Command::GoOn { command: Box::new(trim(a, 40)) });
    assert_eq!((t.span(a), t.span(b), t.span(ba), t.span(voice), t.span(next)), ((0, 40), (40, 100), (40, 100), (30, 70), (70, 85)));
    assert_eq!((o.blocked[0].went_on, o.blocked[0].moved, o.blocked[0].clips[0].clip), (true, -20, Some(voice)));
    assert!(o.notes[0].contains("15 frames too late"), "{:?}", o.notes);
    // The choice reaches into several commands as one step, and ends with them.
    t.e.undo();
    let two = Command::Batch { label: "Tighten".into(), commands: vec![trim(a, 40)] };
    assert_eq!(Command::GoOn { command: Box::new(two.clone()) }.label(), "Tighten");
    assert!(t.run(Command::GoOn { command: Box::new(two.clone()) }).blocked[0].went_on);
    t.e.undo();
    assert!(!t.run(two).blocked[0].went_on);
    let json = serde_json::json!({ "op": "go_on", "command": { "op": "trim", "id": a, "edge": "end", "to": 30, "ripple": true, "linked": true } });
    assert!(serde_json::from_value::<Command>(json).is_ok());
}

#[test]
fn a_gap_closes_only_as_far_as_there_is_room() {
    let mut t = setup(2);
    let (a, _) = t.pair(0, 0, 60, 0.0);
    let (b, ba) = t.pair(0, 60, 60, 5.0);
    let (c, _) = t.pair(0, 120, 60, 9.0);
    let voice = t.alone(t.a[1], "voice", 0, 100);
    let next = t.alone(t.a[1], "next line", 130, 160);
    let o = t.run(Command::RemoveClips { ids: vec![b], ripple: true, linked: true });
    assert_eq!((t.span(a), t.span(c), t.span(next), t.span(voice)), ((0, 60), (90, 150), (100, 130), (0, 100)));
    assert_eq!((o.blocked[0].wanted, o.blocked[0].moved, o.blocked[0].clips[0].clip), (-60, -30, Some(voice)));
    assert!(t.s().find_clip(ba).is_none(), "the clip itself is gone");
    // The rest of the gap has no room at all. That is said, and nothing changes.
    let before = t.e.project().clone();
    let o = t.run(Command::CloseGap { track: t.v[0], frame: 70 });
    assert_eq!((o.blocked[0].moved, o.blocked[0].clips[0].frame), (0, 100));
    assert!(o.notes[0].starts_with("Nothing after 0:03 moved"), "{:?}", o.notes);
    assert_eq!(**t.e.project(), *before);
    // The start of the film is a wall too.
    let mut t = setup(2);
    let (a, _) = t.pair(0, 0, 60, 0.0);
    t.pair(0, 60, 60, 5.0);
    t.alone(t.a[1], "wind", 62, 200);
    let o = t.run(Command::RemoveClips { ids: vec![a], ripple: true, linked: true });
    assert_eq!(o.blocked, []);
    t.e.undo();
    t.run(Command::MoveClips { ids: vec![a], delta: 0, track_delta: 1, placement: Placement::Overwrite, linked: false });
    t.ok();
}

#[test]
fn what_belongs_to_a_clip_that_moves_and_cannot_go_along_stops_the_ripple() {
    for lock in [true, false] {
        let mut t = setup(3);
        let (a, _) = t.pair(0, 0, 60, 0.0);
        let (b, _) = t.pair(0, 60, 60, 5.0);
        // The sound of the second picture lies on another track, which does not move with the others.
        let sound = t.s().clips().find(|(_, c)| c.id != b && c.link == t.link(b)).unwrap().1.id;
        t.run(Command::MoveClips { ids: vec![sound], delta: 0, track_delta: 1, placement: Placement::Overwrite, linked: false });
        let music = t.alone(t.a[2], "music", 0, 600);
        t.track(t.a[1], if lock { TrackPatch { locked: Some(true), ..Default::default() } } else { TrackPatch { sync: Some(false), ..Default::default() } });
        t.track(t.a[2], TrackPatch { locked: Some(true), ..Default::default() });
        for to in [40, 90] {
            let o = t.run(trim(a, to));
            assert_eq!((t.span(a), t.span(b), t.span(sound)), ((0, 60), (60, 120), (60, 120)), "to {to}");
            let w = &o.blocked[0].clips[0];
            assert_eq!((o.blocked[0].moved, w.clip, w.frame, w.stuck, w.why), (0, Some(sound), 60, b, if lock { Why::Locked } else { Why::Apart }));
        }
        // Room inside the pair would tear it apart, so there is none, and the sentence names the clip.
        for at in [60, 80] {
            let e = t.e.apply(Command::InsertSpace { sequence: t.seq, at, frames: 30 }).unwrap_err().to_string();
            assert!(e.contains(&format!("There can be no room at 0:0{}", at / 30)) && e.contains("is locked") == lock, "{e}");
        }
        // What is linked to nothing that moves stays where it is and stops nothing, as before.
        t.track(t.a[1], TrackPatch { locked: Some(false), sync: Some(true), ..Default::default() });
        t.run(trim(a, 40));
        assert_eq!((t.span(b), t.span(sound), t.span(music)), ((40, 100), (40, 100), (0, 600)));
        assert_eq!(t.apart(), []);
        t.ok();
    }
}

#[test]
fn sound_that_begins_before_its_picture_moves_with_it() {
    let mut t = setup(2);
    let (a, aa) = t.pair(0, 0, 60, 0.0);
    let (b, ba) = t.pair(0, 60, 60, 5.0);
    // A J cut: the sound of the second shot begins under the end of the first.
    t.run(Command::Trim { id: aa, edge: Edge::End, to: 40, ripple: false, linked: false });
    t.run(Command::Trim { id: ba, edge: Edge::Start, to: 45, ripple: false, linked: false });
    assert_eq!((t.span(ba), t.apart()), ((45, 120), vec![]));
    t.run(Command::Trim { id: a, edge: Edge::End, to: 80, ripple: true, linked: false });
    assert_eq!((t.span(b), t.span(ba), t.apart()), ((80, 140), (65, 140), vec![]));
    // On the way back the first sound is in the way after 25 frames, so both stop there.
    let o = t.run(Command::Trim { id: a, edge: Edge::End, to: 30, ripple: true, linked: false });
    assert_eq!((t.span(a), t.span(b), t.span(ba), t.apart()), ((0, 55), (55, 115), (40, 115), vec![]));
    assert_eq!((o.blocked[0].moved, o.blocked[0].clips[0].clip, o.blocked[0].clips[0].frame), (-25, Some(aa), 40));
    t.ok();
}

#[test]
fn a_ripple_at_the_start_of_a_split_edit_keeps_it_in_step() {
    // The sound begins before its picture, or after it.
    for edge in [50, 70] {
        let mut t = setup(2);
        let (_, first) = t.pair(0, 0, 60, 0.0);
        let (b, sound) = t.pair(0, 60, 60, 5.0);
        let (c, _) = t.pair(0, 120, 60, 9.0);
        let alone = |id, edge, to| Command::Trim { id, edge, to, ripple: false, linked: false };
        if edge < 60 {
            t.run(alone(first, Edge::End, edge));
        }
        t.run(alone(sound, Edge::Start, edge));
        if edge > 60 {
            t.run(alone(first, Edge::End, edge));
        }
        let o = t.run(Command::Trim { id: b, edge: Edge::Start, to: 80, ripple: true, linked: true });
        assert_eq!((o.blocked, t.span(b), t.span(sound), t.span(c)), (vec![], (60, 100), (edge, 100), (100, 160)), "sound from {edge}");
        assert_eq!(t.apart(), []);
        t.run(Command::Trim { id: b, edge: Edge::Start, to: 40, ripple: true, linked: true });
        assert_eq!((t.span(b), t.span(sound), t.span(c)), ((60, 120), (edge, 120), (120, 180)));
        assert_eq!(t.apart(), []);
        t.ok();
    }
}

#[test]
fn a_stretch_taken_out_of_a_pair_leaves_two_pairs() {
    for lift in [false, true] {
        let mut t = setup(2);
        let (v, a) = t.pair(0, 0, 300, 0.0);
        let music = t.alone(t.a[1], "music", 0, 300);
        t.run(if lift { Command::Lift { sequence: t.seq, from: 100, to: 150, tracks: vec![] } } else { Command::Extract { sequence: t.seq, from: 100, to: 150 } });
        let on = |t: &T, id: Id| t.s().track(id).unwrap().clips.iter().map(|c| c.id).collect::<Vec<_>>();
        let (v2, a2, m2) = (on(&t, t.v[0])[1], on(&t, t.a[0])[1], on(&t, t.a[1])[1]);
        assert_eq!((t.link(v), t.link(v2)), (t.link(a), t.link(a2)));
        assert!(t.link(v2).is_some() && t.link(v2) != t.link(v));
        assert_eq!((t.link(music), t.link(m2)), (None, None));
        t.run(Command::Trim { id: v, edge: Edge::End, to: 80, ripple: true, linked: false });
        assert_eq!(t.apart(), []);
        t.ok();
    }
}

#[test]
fn closing_all_gaps_of_a_track_takes_the_sound_along() {
    let mut t = setup(2);
    let (a, aa) = t.pair(0, 10, 50, 0.0);
    let (b, ba) = t.pair(0, 100, 50, 5.0);
    let (c, ca) = t.pair(0, 200, 50, 9.0);
    let title = t.alone(t.v[1], "title", 100, 120);
    t.run(Command::CloseAllGaps { track: t.v[0] });
    assert_eq!([a, aa, b, ba, c, ca].map(|x| t.span(x).0), [0, 0, 50, 50, 100, 100]);
    assert_eq!((t.span(title), t.apart()), ((100, 120), vec![]), "nothing else moves");
    t.e.undo();
    // The sound of the third shot has a clip before it that leaves 20 frames of room.
    let wind = t.alone(t.a[0], "wind", 155, 180);
    let o = t.run(Command::CloseAllGaps { track: t.v[0] });
    assert_eq!([a, aa, b, ba, c, ca].map(|x| t.span(x).0), [0, 0, 50, 50, 180, 180]);
    assert_eq!((o.blocked[0].clips[0].clip, o.blocked[0].clips[0].frame, o.blocked[0].clips[0].stuck), (Some(wind), 180, ca));
    assert!(o.notes[0].starts_with("One gap stays open"), "{:?}", o.notes);
    t.track(t.a[0], TrackPatch { locked: Some(true), ..Default::default() });
    let o = t.run(Command::CloseAllGaps { track: t.v[0] });
    assert_eq!((t.span(c).0, o.blocked[0].clips[0].why, t.apart()), (180, Why::Locked, vec![]));
    t.ok();
}

#[test]
fn a_pair_that_is_apart_is_found_and_put_back() {
    let mut t = setup(2);
    let (a, aa) = t.pair(0, 100, 60, 3.0);
    let (b, ba) = t.pair(0, 160, 60, 10.0);
    assert_eq!(t.apart(), []);
    t.slide(aa, -7);
    // The gap that the slide left is behind the first sound, so the second is moved into it and past its own edge.
    t.slide(ba, 4);
    assert_eq!(t.apart(), [(aa, a, -7), (ba, b, 4)]);
    let o = t.run(Command::PutInStep { ids: vec![b] });
    assert_eq!((t.apart(), t.span(b), t.span(ba), o.notes), (vec![(aa, a, -7)], (160, 220), (160, 220), vec![]));
    // Any clip of the pair names it.
    t.run(Command::PutInStep { ids: vec![aa] });
    assert_eq!((t.apart(), t.span(a), t.span(aa)), (vec![], (100, 160), (100, 160)));
    // A pair in step stays so, after a cut, a trim and another speed too.
    t.run(Command::Split { sequence: t.seq, frame: 130, ids: vec![a] });
    t.run(Command::Trim { id: ba, edge: Edge::End, to: 200, ripple: false, linked: false });
    t.run(Command::SetSpeed { id: b, speed: Speed { rate: 1.5, ..Default::default() }, ripple: false, keep_length: false, linked: true });
    assert_eq!(t.apart(), []);
    let steps = t.e.steps_made();
    let o = t.run(Command::PutInStep { ids: vec![b] });
    assert_eq!((o.notes, t.e.steps_made()), (vec!["These clips are in step already.".to_string()], steps));
    t.ok();
}

#[test]
fn the_clip_that_nothing_holds_is_the_one_that_moves() {
    // The sound touches the next sound, the picture stands alone: the picture goes.
    let mut t = setup(2);
    let (v, a) = t.pair(0, 100, 60, 3.0);
    t.slide(v, 9);
    t.alone(t.a[0], "next", 160, 200);
    t.run(Command::PutInStep { ids: vec![v] });
    assert_eq!((t.span(v), t.span(a), t.apart()), ((100, 160), (100, 160), vec![]));
    // The sound is on a locked track: the picture goes.
    t.slide(a, -5);
    t.track(t.a[0], TrackPatch { locked: Some(true), ..Default::default() });
    t.run(Command::PutInStep { ids: vec![v] });
    assert_eq!((t.span(v), t.span(a), t.apart()), ((95, 155), (95, 155), vec![]));
    // Neither can go: the answer names what is in the way, and nothing changes.
    t.track(t.a[0], TrackPatch { locked: Some(false), ..Default::default() });
    t.slide(a, -20);
    t.alone(t.a[0], "door", 136, 150);
    t.alone(t.v[0], "sign", 80, 95);
    let before = t.e.project().clone();
    let e = t.e.apply(Command::PutInStep { ids: vec![a] }).unwrap_err().to_string();
    assert_eq!(e, "'a.mp4' stays 20 frames earlier than 'a.mp4', because 'door' on Sound is in the way at 0:04.");
    assert_eq!(**t.e.project(), *before);
}

#[test]
fn every_pair_of_thirty_tracks_goes_back_in_step() {
    let mut t = setup(15);
    let mut pictures = vec![];
    for on in 0..15 {
        for i in 0..8 {
            let (v, a) = t.pair(on, i * 200, 100, i as f64 * 10.0);
            t.slide(a, (on as i64 * 7 + i * 5) % 41 - 20);
            pictures.push(v);
        }
    }
    let rows = out_of_step(t.s());
    assert!(rows.len() > 100 && rows.is_sorted_by_key(|r| r.start));
    for r in &rows {
        let (_, c) = t.s().find_clip(r.clip).unwrap();
        assert_eq!(c.start - t.span(r.other).0, r.frames);
    }
    t.run(Command::PutInStep { ids: pictures.clone() });
    assert_eq!(t.apart(), []);
    // A ripple through all of it, with a line of speech on one track in the way, tears nothing apart.
    let speech = t.alone(t.a[3], "speech", 90, 190);
    let o = t.run(trim(pictures[0], 40));
    assert_eq!((o.blocked[0].wanted, o.blocked[0].moved, o.blocked[0].clips[0].clip), (-60, -10, Some(speech)));
    assert_eq!((o.blocked[0].clips.len(), t.apart()), (1, vec![]));
    t.ok();
}

#[test]
fn things_stick_to_scene_borders_and_to_the_beats_of_the_music() {
    let mut t = setup(2);
    let beats: Vec<f64> = (0..120).map(|i| 0.5 + i as f64 * 0.5).collect();
    let music = |t: &mut T, sure: f64| t.run(Command::AddMedia { item: Box::new(media(&format!("{sure}.wav"), 60.0, false, Some(serde_json::json!({ "beats": beats, "beat_confidence": sure })))) }).first();
    let (song, talk) = (music(&mut t, 0.8), music(&mut t, 0.1));
    let place = |t: &mut T, media: Id, on: usize, start: i64, src: f64| {
        let clip = NewClip { duration: Some(60), src_in: src, ..NewClip::new(Content::Media { media }, start) };
        t.run(Command::AddClip { track: t.a[on], clip: Box::new(clip), placement: Placement::Overwrite }).first()
    };
    let c = place(&mut t, song, 0, 100, 10.2);
    place(&mut t, talk, 1, 300, 10.2);
    t.run(Command::AddScene { sequence: t.seq, start: 0, duration: 130, name: "One".into(), chapter: None });
    let of = |t: &T, kind: SnapKind, except: &[Id]| query::snap_points_in(t.e.project(), t.s(), Some(17), except).iter().filter(|p| p.1 == kind).map(|p| p.0).collect::<Vec<_>>();
    // Beats at 10.5, 11.0, 11.5 and 12.0 seconds of the song, which begins at frame 100 with its second 10.2.
    assert_eq!(of(&t, SnapKind::Beat, &[]), [109, 124, 139, 154]);
    assert_eq!(of(&t, SnapKind::Scene, &[]), [130]);
    assert_eq!(of(&t, SnapKind::Playhead, &[]), [17]);
    assert_eq!(of(&t, SnapKind::Beat, &[c]), [] as [i64; 0], "a clip does not stick to itself");
    // The old call has the scene borders and no beats, so a window that knows no beats goes on as it was.
    let old = query::snap_points(t.s(), None, &[]);
    assert!(old.contains(&(130, SnapKind::Scene)) && old.iter().all(|p| p.1 != SnapKind::Beat));
    // Twice as fast, and backwards.
    let speed = |t: &mut T, rate: f64, reverse: bool| t.run(Command::SetSpeed { id: c, speed: Speed { rate, reverse, ..Default::default() }, ripple: false, keep_length: true, linked: false });
    speed(&mut t, 2.0, false);
    assert_eq!(of(&t, SnapKind::Beat, &[])[..3], [105, 112, 120]);
    speed(&mut t, 1.0, true);
    let back = of(&t, SnapKind::Beat, &[]);
    let (_, clip) = t.s().find_clip(c).unwrap();
    let map = clip.time_map(t.s().settings.rate);
    assert!(back.len() >= 3 && back.iter().all(|f| beats.iter().any(|b| (map.at((f - clip.start) as f64) - b).abs() <= 0.5 / 30.0 + 1e-6)), "{back:?}");
    speed(&mut t, 1.0, false);
    // A speed curve: each beat is where the clip plays that moment.
    let key = |t: i64, v: f64| Key { t, v: v.into(), ease: Default::default() };
    let ramp = Param { keys: vec![key(0, 0.5), key(59, 2.0)], ..Param::from(1.0) };
    t.run(Command::SetSpeed { id: c, speed: Speed { ramp: Some(ramp), ..Default::default() }, ripple: false, keep_length: true, linked: false });
    let (_, clip) = t.s().find_clip(c).unwrap();
    let map = clip.time_map(t.s().settings.rate);
    let curve = of(&t, SnapKind::Beat, &[]);
    assert!(curve.len() >= 3 && curve.iter().all(|f| beats.iter().any(|b| (map.at((f - clip.start) as f64) - b).abs() <= 1.1 / 30.0)), "{curve:?}");
}

#[test]
fn a_long_film_costs_little() {
    let mut p = Project::new("Long");
    let beats: Vec<f64> = (0..1200).map(|i| i as f64 * 0.5).collect();
    let mut item = media("song.wav", 600.0, true, Some(serde_json::json!({ "beats": beats, "beat_confidence": 0.9 })));
    item.id = p.new_id();
    let m = item.id;
    p.media.push(Arc::new(item));
    let sid = p.active_sequence;
    let ids: Vec<Id> = (0..5000).map(|_| p.new_id()).collect();
    let links: Vec<Id> = (0..2500).map(|_| p.new_id()).collect();
    let s = Arc::make_mut(p.sequences.iter_mut().find(|s| s.id == sid).unwrap());
    let kinds: Vec<usize> = [TrackKind::Video, TrackKind::Audio].iter().map(|k| s.tracks.iter().position(|t| t.kind == *k).unwrap()).collect();
    for i in 0..2500usize {
        for (k, at) in kinds.iter().enumerate() {
            let late = if k == 1 && i % 100 == 7 { 3 } else { 0 };
            let mut c = Clip::new(ids[i * 2 + k], "c", Content::Media { media: m }, i as i64 * 60 + late, 50);
            (c.link, c.src_in) = (Some(links[i]), (i % 500) as f64);
            Arc::make_mut(&mut s.tracks[*at]).clips.push(Arc::new(c));
        }
    }
    let mut e = Editor::new(p);
    let median = |mut f: Box<dyn FnMut() + '_>| {
        let mut v: Vec<f64> = (0..9).map(|_| { let t = Instant::now(); f(); t.elapsed().as_secs_f64() * 1e3 }).collect();
        v.sort_by(f64::total_cmp);
        v[4]
    };
    let p = e.project().clone();
    let moving: Vec<Id> = ids[..1000].to_vec();
    let points = median(Box::new(|| assert!(query::snap_points_in(&p, p.active(), Some(5), &moving).len() > 8000)));
    let rows = median(Box::new(|| assert_eq!(out_of_step(p.active()).len(), 25)));
    let mut long = true;
    let first = ids[0];
    let ripple = median(Box::new(|| {
        long = !long;
        e.apply(trim(first, if long { 50 } else { 40 })).unwrap();
    }));
    println!("5,000 clips: snap points {points:.2} ms, out of step {rows:.2} ms, ripple trim {ripple:.2} ms");
    assert!(points < 60.0 && rows < 60.0 && ripple < 400.0, "snap points {points} ms, out of step {rows} ms, ripple trim {ripple} ms");
    let t = Instant::now();
    e.apply(Command::PutInStep { ids: ids.clone() }).unwrap();
    println!("25 pairs put back in {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    assert_eq!(out_of_step(e.project().active()), []);
}
