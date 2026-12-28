use std::sync::Arc;
use vv_core::edit::*;
use vv_core::query::{self, problems};
use vv_core::*;

fn media(name: &str, seconds: f64, video: bool, audio: bool) -> MediaItem {
    MediaItem {
        id: 0,
        name: name.into(),
        path: format!("/media/{name}"),
        kind: if video { MediaKind::Video } else { MediaKind::Audio },
        info: MediaInfo { duration: seconds, width: 1920, height: 1080, has_video: video, has_audio: audio, sample_rate: 48000, channels: 2, ..Default::default() },
        bin: None,
        tags: vec![],
        rating: 0,
        label: 0,
        proxy: None,
        transcript: None,
        analysis: None,
        credit: None,
        waiting: None,
        input: None,
        offset: 0.0,
        rights: None,
    }
}

struct T {
    e: Editor,
    m: Id,
    seq: Id,
    v: Vec<Id>,
    a: Vec<Id>,
}

fn setup() -> T {
    let mut e = Editor::new(Project::new("Test"));
    let m = e.apply(Command::AddMedia { item: Box::new(media("a.mp4", 20.0, true, true)) }).unwrap().first();
    let s = e.project().active().clone();
    let ids = |k| s.tracks_of(k).map(|t| t.id).collect::<Vec<_>>();
    T { m, seq: s.id, v: ids(TrackKind::Video), a: ids(TrackKind::Audio), e }
}

impl T {
    fn add(&mut self, start: i64, src: f64, dur: f64) -> (Id, Id) {
        let o = self
            .e
            .apply(Command::AddMediaClip { media: self.m, video_track: None, audio_track: None, start, src_in: src, src_out: Some(src + dur), placement: Placement::Overwrite })
            .unwrap();
        (o.created[0], o.created[1])
    }
    fn c(&self, id: Id) -> Arc<Clip> {
        self.e.project().find_clip(id).unwrap().2.clone()
    }
    fn span(&self, id: Id) -> (i64, i64) {
        let c = self.c(id);
        (c.start, c.end())
    }
    fn layout(&self, t: Id) -> Vec<(i64, i64)> {
        self.e.project().active().track(t).unwrap().clips.iter().map(|c| (c.start, c.end())).collect()
    }
    fn ok(&self) {
        assert_eq!(problems(self.e.project()), Vec::<String>::new());
    }
}

#[test]
fn split_keeps_the_picture_in_place() {
    let mut t = setup();
    let (v, a) = t.add(0, 1.0, 4.0);
    let new = t.e.apply(Command::Split { sequence: t.seq, frame: 30, ids: vec![v] }).unwrap().created;
    assert_eq!(new.len(), 2, "the linked sound is cut too");
    assert_eq!((t.span(v), t.span(new[0])), ((0, 30), (30, 120)));
    assert!((t.c(new[0]).src_in - 2.0).abs() < 1e-9);
    assert_eq!(t.c(new[0]).link, t.c(new[1]).link);
    assert_ne!(t.c(new[0]).link, t.c(v).link);
    assert_eq!(t.c(v).link, t.c(a).link);
    t.ok();
}

#[test]
fn ripple_trim_moves_the_rest() {
    let mut t = setup();
    let (a, aa) = t.add(0, 0.0, 2.0);
    let (b, ba) = t.add(60, 5.0, 2.0);
    t.e.apply(Command::Trim { id: a, edge: Edge::End, to: 45, ripple: true, linked: true }).unwrap();
    assert_eq!((t.span(a), t.span(aa), t.span(b), t.span(ba)), ((0, 45), (0, 45), (45, 105), (45, 105)));
    t.e.apply(Command::Trim { id: b, edge: Edge::Start, to: 60, ripple: true, linked: true }).unwrap();
    assert_eq!((t.span(b), t.span(ba)), ((45, 90), (45, 90)));
    assert!((t.c(b).src_in - 5.5).abs() < 1e-9);
    t.e.apply(Command::Trim { id: a, edge: Edge::End, to: 90, ripple: true, linked: true }).unwrap();
    assert_eq!(t.span(b), (90, 135));
    t.ok();
}

#[test]
fn a_ripple_that_goes_on_without_room_is_late_only_until_the_next_gap() {
    let mut t = setup();
    let (a, _) = t.add(0, 0.0, 2.0);
    let (b, _) = t.add(60, 5.0, 4.0);
    let mut voice = |start: i64, end: i64| {
        let clip = NewClip { duration: Some(end - start), ..NewClip::new(Content::Media { media: t.m }, start) };
        t.e.apply(Command::AddClip { track: t.a[1], clip: Box::new(clip), placement: Placement::Overwrite }).unwrap();
    };
    voice(30, 70);
    voice(75, 90);
    voice(110, 130);
    let trim = Command::Trim { id: a, edge: Edge::End, to: 40, ripple: true, linked: true };
    let o = t.e.apply(Command::GoOn { command: Box::new(trim) }).unwrap();
    assert_eq!(t.span(b), (40, 160));
    assert_eq!(t.layout(t.a[1]), [(30, 70), (70, 85), (90, 110)], "the second line waits for the first, the third is with its picture");
    assert_eq!(o.notes.len(), 1, "{:?}", o.notes);
    assert!(o.notes[0].contains("15 frames"), "{:?}", o.notes);
    t.ok();
}

#[test]
fn trim_stops_at_neighbours_and_source() {
    let mut t = setup();
    let (a, _) = t.add(30, 0.5, 2.0);
    let (b, _) = t.add(100, 5.0, 2.0);
    t.e.apply(Command::Trim { id: a, edge: Edge::Start, to: 0, ripple: false, linked: true }).unwrap();
    assert_eq!(t.span(a).0, 15, "only half a second of source is left");
    t.e.apply(Command::Trim { id: a, edge: Edge::End, to: 500, ripple: false, linked: true }).unwrap();
    assert_eq!(t.span(a).1, 100);
    let o = t.e.apply(Command::Trim { id: b, edge: Edge::End, to: 5000, ripple: false, linked: true }).unwrap();
    assert_eq!(t.span(b).1, 100 + 15 * 30);
    assert!(!o.notes.is_empty());
    t.e.apply(Command::Trim { id: b, edge: Edge::End, to: -50, ripple: false, linked: true }).unwrap();
    assert_eq!(t.c(b).duration, 1);
    t.ok();
}

#[test]
fn roll_slip_and_slide() {
    let mut t = setup();
    let (a, _) = t.add(0, 1.0, 2.0);
    let (b, _) = t.add(60, 5.0, 2.0);
    let (c, _) = t.add(120, 10.0, 2.0);
    t.e.apply(Command::Roll { left: a, to: 75, linked: true }).unwrap();
    assert_eq!((t.span(a), t.span(b)), ((0, 75), (75, 120)));
    assert!((t.c(b).src_in - 5.5).abs() < 1e-9);
    t.e.apply(Command::Slip { id: b, seconds: 1.0, linked: true }).unwrap();
    assert!((t.c(b).src_in - 6.5).abs() < 1e-9);
    t.e.apply(Command::Slip { id: b, seconds: -100.0, linked: true }).unwrap();
    assert_eq!(t.c(b).src_in, 0.0);
    t.e.apply(Command::Slide { id: b, delta: 15, linked: true }).unwrap();
    assert_eq!((t.span(a), t.span(b), t.span(c)), ((0, 90), (90, 135), (135, 180)));
    assert!((t.c(c).src_in - 10.5).abs() < 1e-9);
    t.ok();
}

#[test]
fn insert_overwrite_and_strict() {
    let mut t = setup();
    let (a, _) = t.add(0, 0.0, 4.0);
    let v = t.v[0];
    let title = |start, d| Box::new(NewClip { duration: Some(d), ..NewClip::new(Content::Generator { kind: "title".into() }, start) });
    t.e.apply(Command::AddClip { track: v, clip: title(30, 30), placement: Placement::Overwrite }).unwrap();
    assert_eq!(t.layout(v), [(0, 30), (30, 60), (60, 120)]);
    t.e.undo();
    t.e.apply(Command::AddClip { track: v, clip: title(30, 30), placement: Placement::Insert }).unwrap();
    assert_eq!(t.layout(v), [(0, 30), (30, 60), (60, 150)]);
    t.e.undo();
    let err = t.e.apply(Command::AddClip { track: v, clip: title(30, 30), placement: Placement::Strict }).unwrap_err();
    assert!(err.to_string().contains("a.mp4"));
    assert_eq!(t.span(a), (0, 120));
    t.ok();
}

#[test]
fn ripple_delete_closes_the_gap_once() {
    let mut t = setup();
    let (a, _) = t.add(0, 0.0, 1.0);
    let (b, _) = t.add(30, 1.0, 1.0);
    let (c, ca) = t.add(60, 2.0, 1.0);
    t.e.apply(Command::RemoveClips { ids: vec![b], ripple: true, linked: true }).unwrap();
    assert_eq!((t.span(a), t.span(c), t.span(ca)), ((0, 30), (30, 60), (30, 60)));
    t.e.undo();
    t.e.apply(Command::RemoveClips { ids: vec![b], ripple: false, linked: true }).unwrap();
    assert_eq!(t.span(c), (60, 90));
    t.e.apply(Command::CloseGap { track: t.v[0], frame: 40 }).unwrap();
    assert_eq!((t.span(c), t.span(ca)), ((30, 60), (30, 60)));
    t.ok();
}

#[test]
fn extract_and_lift() {
    let mut t = setup();
    t.add(0, 0.0, 4.0);
    t.e.apply(Command::Extract { sequence: t.seq, from: 30, to: 60 }).unwrap();
    assert_eq!(t.layout(t.v[0]), [(0, 30), (30, 90)]);
    assert_eq!(t.layout(t.a[0]), [(0, 30), (30, 90)]);
    t.e.undo();
    t.e.apply(Command::Lift { sequence: t.seq, from: 30, to: 60, tracks: vec![] }).unwrap();
    assert_eq!(t.layout(t.v[0]), [(0, 30), (60, 120)]);
    t.ok();
}

#[test]
fn moving_between_tracks() {
    let mut t = setup();
    let (a, aa) = t.add(0, 0.0, 1.0);
    t.e.apply(Command::MoveClips { ids: vec![a], delta: 10, track_delta: 1, placement: Placement::Overwrite, linked: true }).unwrap();
    assert_eq!((t.layout(t.v[1]), t.layout(t.a[0])), (vec![(10, 40)], vec![(10, 40)]));
    t.e.apply(Command::MoveClips { ids: vec![a], delta: -500, track_delta: 1, placement: Placement::Overwrite, linked: true }).unwrap();
    assert_eq!((t.span(a), t.span(aa)), ((0, 30), (0, 30)));
    assert_eq!(t.e.project().active().tracks_of(TrackKind::Video).count(), 3, "moving past the top adds a track");
    t.ok();
}

#[test]
fn speed_and_reverse() {
    let mut t = setup();
    let (a, aa) = t.add(0, 2.0, 4.0);
    t.e.apply(Command::SetSpeed { id: a, speed: Speed { rate: 2.0, ..Default::default() }, ripple: true, keep_length: false, linked: true }).unwrap();
    assert_eq!((t.span(a), t.span(aa)), ((0, 60), (0, 60)));
    let r = Rate::new(30, 1);
    assert!((t.c(a).time_map(r).at(60.0) - 6.0).abs() < 1e-9);
    t.e.apply(Command::SetSpeed { id: a, speed: Speed { reverse: true, ..Default::default() }, ripple: true, keep_length: false, linked: true }).unwrap();
    let c = t.c(a);
    assert_eq!(c.duration, 120);
    let m = c.time_map(r);
    assert!(m.at(0.0) > 5.9 && m.at(119.0) >= 2.0 - 1e-9 && m.at(119.0) < 2.05, "{} {}", m.at(0.0), m.at(119.0));
    let before = m.at(60.0);
    let new = t.e.apply(Command::Split { sequence: t.seq, frame: 60, ids: vec![] }).unwrap().first();
    assert!((t.c(new).time_map(r).at(0.0) - before).abs() < 1e-6, "a cut in a reversed clip shows the same frame");
    t.ok();
}

#[test]
fn a_speed_curve_stays_on_its_footage_when_the_edges_move() {
    for reverse in [false, true] {
        let mut t = setup();
        let (a, _) = t.add(100, 5.0, 4.0);
        let mut ramp = Param::from(1.0);
        ramp.set_key(0, 0.5.into(), Some(Ease::Linear));
        ramp.set_key(60, 3.0.into(), Some(Ease::Linear));
        t.e.apply(Command::SetSpeed { id: a, speed: Speed { ramp: Some(ramp), reverse, ..Default::default() }, ripple: false, keep_length: true, linked: false }).unwrap();
        let rate = t.e.project().active().settings.rate;
        let shows = |c: &Clip, frame: i64| c.time_map(rate).at((frame - c.start) as f64);
        let (was, end) = (t.c(a), t.span(a).1);
        for (edge, to) in [(Edge::Start, 140), (Edge::Start, 100), (Edge::End, end - 50), (Edge::End, end)] {
            t.e.apply(Command::Trim { id: a, edge, to, ripple: false, linked: false }).unwrap();
            assert!((shows(&was, 145) - shows(&t.c(a), 145)).abs() < 1e-6, "{edge:?} to {to}, reverse {reverse}");
        }
        assert_eq!((t.span(a), (t.c(a).src_in - was.src_in).abs() < 1e-6), ((100, end), true));
        // It grows as far as the footage goes along the curve, and no further.
        t.e.apply(Command::Trim { id: a, edge: Edge::Start, to: 0, ripple: false, linked: false }).unwrap();
        t.e.apply(Command::Trim { id: a, edge: Edge::End, to: 9000, ripple: false, linked: false }).unwrap();
        t.ok();
    }
}

#[test]
fn speed_ramp_uses_the_whole_source_range() {
    let mut t = setup();
    let (a, _) = t.add(0, 0.0, 4.0);
    let mut ramp = Param::from(1.0);
    ramp.set_key(0, 2.0.into(), Some(Ease::Linear));
    ramp.set_key(60, 0.5.into(), Some(Ease::Linear));
    t.e.apply(Command::SetSpeed { id: a, speed: Speed { ramp: Some(ramp), ..Default::default() }, ripple: true, keep_length: false, linked: true }).unwrap();
    let c = t.c(a);
    let end = c.time_map(Rate::new(30, 1)).at(c.duration as f64);
    assert!((end - 4.0).abs() < 0.08, "ends at {end}");
    t.ok();
}

#[test]
fn transitions_follow_their_cut() {
    let mut t = setup();
    let (a, _) = t.add(0, 1.0, 2.0);
    let (b, _) = t.add(60, 5.0, 2.0);
    let add = Command::AddTransition { track: t.v[0], kind: "whip".into(), left: Some(a), right: Some(b), duration: 20, align: Align::Center, ease: None, params: Default::default() };
    t.e.apply(add).unwrap();
    let tr = |t: &T| t.e.project().active().track(t.v[0]).unwrap().transitions.clone();
    let track = t.e.project().active().track(t.v[0]).unwrap().clone();
    assert_eq!(track.transition_span(&track.transitions[0]), Some((50, 70)));
    let new = t.e.apply(Command::Split { sequence: t.seq, frame: 30, ids: vec![a] }).unwrap().first();
    assert_eq!(tr(&t)[0].left, Some(new));
    t.e.apply(Command::MoveClips { ids: vec![b], delta: 50, track_delta: 0, placement: Placement::Overwrite, linked: true }).unwrap();
    assert!(tr(&t).is_empty());
    let err = t.e.apply(Command::AddTransition { track: t.v[0], kind: "wip".into(), left: Some(new), right: None, duration: 20, align: Align::Center, ease: None, params: Default::default() }).unwrap_err();
    assert!(err.to_string().contains("wipe"), "{err}");
    t.ok();
}

#[test]
fn params_keys_and_expressions() {
    let mut t = setup();
    let (a, _) = t.add(0, 1.0, 4.0);
    let fx = t.e.apply(Command::AddEffect { target: Target::Clip { id: a }, kind: "gaussian_blur".into(), params: Default::default(), index: None }).unwrap().first();
    let path = format!("fx.{fx}.radius");
    t.e.apply(Command::SetKey { clip: a, path: path.clone(), frame: 0, value: 0.0.into(), ease: Some(Ease::Linear) }).unwrap();
    t.e.apply(Command::SetKey { clip: a, path: path.clone(), frame: 60, value: 60.0.into(), ease: None }).unwrap();
    let new = t.e.apply(Command::Split { sequence: t.seq, frame: 30, ids: vec![a] }).unwrap().first();
    let c = t.c(new);
    let q = ops::read_param(&c, &format!("fx.{}.radius", c.effects[0].id)).unwrap();
    assert_eq!(q.at(0.0, 30.0), Value::Num(30.0), "keys keep their place after a cut");
    assert!(t.e.apply(Command::SetParam { clip: a, path: "transform.nope".into(), value: 1.0.into() }).unwrap_err().to_string().contains("position"));
    t.e.apply(Command::SetExpression { clip: a, path: "transform.rotation".into(), expression: Some("wiggle(2, 5)".into()) }).unwrap();
    assert!(t.e.apply(Command::SetExpression { clip: a, path: "transform.rotation".into(), expression: Some("oops(".into()) }).is_err());
    t.e.apply(Command::SetParam { clip: a, path: "transform.opacity".into(), value: 900.0.into() }).unwrap();
    assert_eq!(ops::read_param(&t.c(a), "transform.opacity").unwrap().value, Value::Num(100.0));
}

#[test]
fn nesting_keeps_time_and_refuses_loops() {
    let mut t = setup();
    let (a, aa) = t.add(30, 1.0, 2.0);
    let o = t.e.apply(Command::Nest { ids: vec![a], name: "Intro".into(), title: false }).unwrap();
    let inner = o.created[0];
    assert_eq!(t.layout(t.v[0]), [(30, 90)]);
    assert_eq!(t.layout(t.a[0]), [(30, 90)]);
    let p = t.e.project().clone();
    assert_eq!(p.sequence(inner).unwrap().duration(), 60);
    assert_eq!(p.find_clip(aa).unwrap().0.id, inner);
    let track = p.sequence(inner).unwrap().tracks[0].id;
    let clip = Box::new(NewClip::new(Content::Sequence { sequence: t.seq }, 0));
    assert!(t.e.apply(Command::AddClip { track, clip, placement: Placement::Overwrite }).unwrap_err().to_string().contains("inside itself"));
    t.ok();
}

#[test]
fn multicam_switching() {
    let mut t = setup();
    let m2 = t.e.apply(Command::AddMedia { item: Box::new(media("b.mp4", 20.0, true, true)) }).unwrap().first();
    let angles = vec![Angle { name: "Wide".into(), media: t.m, offset: 0.0, sure: None }, Angle { name: "Close".into(), media: m2, offset: 1.5, sure: Some(0.9) }];
    let mc = t.e.apply(Command::AddMulticam { name: "Talk".into(), angles, audio_angle: Some(0) }).unwrap().first();
    let clip = Box::new(NewClip { duration: Some(300), ..NewClip::new(Content::Multicam { multicam: mc, angle: 0 }, 0) });
    let c = t.e.apply(Command::AddClip { track: t.v[0], clip, placement: Placement::Overwrite }).unwrap().first();
    let n = t.e.apply(Command::SwitchAngle { clip: c, frame: 100, angle: 1 }).unwrap().first();
    assert_eq!(t.c(n).content, Content::Multicam { multicam: mc, angle: 1 });
    assert_eq!(t.c(c).content, Content::Multicam { multicam: mc, angle: 0 });
    assert!(t.e.apply(Command::SwitchAngle { clip: c, frame: 10, angle: 9 }).is_err());
    t.ok();
}

#[test]
fn locked_tracks_refuse_edits() {
    let mut t = setup();
    let (a, _) = t.add(0, 0.0, 1.0);
    t.e.apply(Command::UpdateTrack { id: t.v[0], patch: TrackPatch { locked: Some(true), ..Default::default() } }).unwrap();
    let e = t.e.apply(Command::MoveClips { ids: vec![a], delta: 5, track_delta: 0, placement: Placement::Overwrite, linked: true }).unwrap_err();
    assert!(e.to_string().contains("locked"));
}

#[test]
fn batch_is_all_or_nothing_and_one_undo() {
    let mut t = setup();
    let (a, _) = t.add(0, 0.0, 2.0);
    let before = t.e.project().clone();
    let bad = Command::Batch { label: "Two steps".into(), commands: vec![Command::Split { sequence: t.seq, frame: 20, ids: vec![] }, Command::RemoveMarker { id: 999 }] };
    assert!(t.e.apply(bad).unwrap_err().to_string().contains("Step 2"));
    assert_eq!(**t.e.project(), *before);
    let good = Command::Batch { label: "Two steps".into(), commands: vec![Command::Split { sequence: t.seq, frame: 20, ids: vec![] }, Command::RemoveClips { ids: vec![a], ripple: true, linked: true }] };
    t.e.apply(good).unwrap();
    assert_eq!(t.layout(t.v[0]), [(0, 40)]);
    assert_eq!(t.e.undo().as_deref(), Some("Two steps"));
    assert_eq!(**t.e.project(), *before);
    t.e.redo();
    assert_eq!(t.layout(t.v[0]), [(0, 40)]);
}

#[test]
fn a_drag_is_one_undo_step() {
    let mut t = setup();
    let (a, _) = t.add(0, 0.0, 1.0);
    let n = t.e.history().0.len();
    t.e.begin_gesture("Move");
    for d in 1..40 {
        t.e.gesture(&[Command::MoveClips { ids: vec![a], delta: d, track_delta: 0, placement: Placement::Overwrite, linked: true }]).unwrap();
    }
    t.e.end_gesture();
    assert_eq!((t.span(a), t.e.history().0.len()), ((39, 69), n + 1));
    t.e.undo();
    assert_eq!(t.span(a), (0, 30));
    t.e.begin_gesture("Move");
    t.e.gesture(&[Command::MoveClips { ids: vec![a], delta: 9, track_delta: 0, placement: Placement::Overwrite, linked: true }]).unwrap();
    t.e.cancel_gesture();
    assert_eq!(t.span(a), (0, 30));
}

#[test]
fn changing_the_frame_rate_keeps_time() {
    let mut t = setup();
    let (a, _) = t.add(30, 1.0, 2.0);
    let (b, _) = t.add(90, 4.0, 2.0);
    let settings = SequenceSettings { rate: Rate::new(24, 1), ..Default::default() };
    t.e.apply(Command::SetSequenceSettings { id: t.seq, settings }).unwrap();
    assert_eq!((t.span(a), t.span(b)), ((24, 72), (72, 120)));
    t.ok();
}

#[test]
fn transcript_words_follow_the_cut() {
    let mut t = setup();
    let words = (0..10).map(|i| Word { text: format!("w{i}"), start: i as f64, end: i as f64 + 0.8, confidence: 1.0, speaker: String::new() }).collect();
    let patch = MediaPatch { transcript: Some(Arc::new(Transcript { language: "en".into(), words, engine: "test".into() })), ..Default::default() };
    t.e.apply(Command::UpdateMedia { id: t.m, patch: Box::new(patch) }).unwrap();
    t.add(0, 0.0, 10.0);
    let find = |t: &T| query::spoken_words(t.e.project(), t.e.project().active()).into_iter().map(|w| (w.text, w.start)).collect::<Vec<_>>();
    assert_eq!(find(&t).len(), 10);
    t.e.apply(Command::Extract { sequence: t.seq, from: 60, to: 120 }).unwrap();
    let w = find(&t);
    assert_eq!(w.len(), 8);
    assert_eq!(w[2], ("w4".to_string(), 60));
    let lines = query::caption_lines(t.e.project(), t.e.project().active(), &Default::default());
    t.e.apply(Command::SetCaptions { sequence: t.seq, track: None, name: None, lines, style: Default::default() }).unwrap();
    assert!(t.e.project().active().tracks_of(TrackKind::Caption).next().unwrap().clips.len() > 1);
    t.ok();
}

#[test]
fn save_load_and_recover() {
    let dir = std::env::temp_dir().join(format!("vv-core-{}", std::process::id()));
    let mut t = setup();
    t.add(0, 0.0, 2.0);
    let path = dir.join("demo.vvproj");
    persist::save(t.e.project(), &path).unwrap();
    assert_eq!(persist::load(&path).unwrap(), **t.e.project());
    let auto = persist::Autosave::new(dir.join("auto"), 3);
    for _ in 0..6 {
        auto.write("s1", t.e.project(), Some(&path)).unwrap();
    }
    let left = auto.leftovers();
    assert_eq!(left.len(), 1);
    assert_eq!(std::fs::read_dir(dir.join("auto")).unwrap().count(), 3);
    assert_eq!(persist::Autosave::recover(&left[0].file).unwrap().0, **t.e.project());
    auto.clear("s1");
    assert!(auto.leftovers().is_empty());
    std::fs::write(&path, "{\"version\": 99}").unwrap();
    assert!(persist::load(&path).unwrap_err().to_string().contains("newer"));
    std::fs::write(&path, "nope").unwrap();
    assert!(persist::load(&path).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn commands_round_trip_as_json() {
    let c: Command = serde_json::from_str(r#"{"op":"add_clip","track":3,"clip":{"content":{"type":"generator","kind":"title"},"start":0,"duration":90,"params":{"text":"Hi","size":{"keys":[{"t":0,"v":10},{"t":30,"v":100,"ease":"expo_out"}]}}},"placement":"insert"}"#).unwrap();
    assert_eq!(serde_json::from_str::<Command>(&serde_json::to_string(&c).unwrap()).unwrap(), c);
    let c: Command = serde_json::from_str(r#"{"op":"add_effect","target":{"on":"clip","id":4},"kind":"glow"}"#).unwrap();
    assert_eq!(c, Command::AddEffect { target: Target::Clip { id: 4 }, kind: "glow".into(), params: Default::default(), index: None });
}

/// Thousands of random edits must never break the rules of a project, and undo must restore each step.
#[test]
fn random_edits_never_break_a_project() {
    let mut s = 0x1234_5678u64;
    let mut r = move |n: i64| {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s % n.max(1) as u64) as i64
    };
    for round in 0..60 {
        let mut t = setup();
        for i in 0..6 {
            t.add(i * 70, i as f64, 2.0);
        }
        for step in 0..350 {
            let s = t.e.project().active().clone();
            let clips: Vec<Id> = s.clips().map(|(_, c)| c.id).collect();
            let id = clips.get(r(clips.len() as i64) as usize).copied().unwrap_or(1);
            let other = clips.get(r(clips.len() as i64) as usize).copied().unwrap_or(1);
            let (f, d) = (r(700), r(120) - 60);
            let yes = r(2) == 0;
            let placement = [Placement::Overwrite, Placement::Insert, Placement::Append, Placement::Strict][r(4) as usize];
            let edge = if yes { Edge::Start } else { Edge::End };
            let c = match r(20) {
                0 | 1 => Command::AddMediaClip { media: t.m, video_track: None, audio_track: None, start: f, src_in: r(15) as f64, src_out: None, placement },
                2 | 3 => Command::Split { sequence: t.seq, frame: f, ids: vec![] },
                4 | 5 => Command::Trim { id, edge, to: f, ripple: yes, linked: r(3) > 0 },
                6 => Command::Trim { id, edge, to: f, ripple: r(2) == 0, linked: true },
                7 => Command::Roll { left: id, to: f, linked: r(3) > 0 },
                8 => Command::Slip { id, seconds: d as f64 / 10.0, linked: true },
                9 => Command::Slide { id, delta: d, linked: true },
                10 | 11 => Command::MoveClips { ids: vec![id, other], delta: d, track_delta: r(3) as i32 - 1, placement, linked: r(3) > 0 },
                12 => Command::RemoveClips { ids: vec![id], ripple: yes, linked: r(3) > 0 },
                13 => Command::Extract { sequence: t.seq, from: f, to: f + r(40) + 1 },
                14 => Command::Lift { sequence: t.seq, from: f, to: f + r(40) + 1, tracks: vec![] },
                15 => Command::SetSpeed { id, speed: Speed { rate: 0.25 + r(30) as f64 / 8.0, reverse: yes, ..Default::default() }, ripple: r(2) == 0, keep_length: r(3) == 0, linked: true },
                16 => Command::CopyClips { ids: vec![id], at: f, track_delta: 0, placement },
                17 => Command::Nest { ids: vec![id], name: "n".into(), title: false },
                18 => {
                    let tr = s.tracks.iter().find(|t| t.clips.iter().any(|c| c.id == id)).unwrap_or(&s.tracks[0]);
                    let next = tr.clips.iter().find(|c| tr.clips.iter().any(|o| o.id == id && o.end() == c.start)).map(|c| c.id);
                    Command::AddTransition { track: tr.id, kind: "cross_dissolve".into(), left: Some(id), right: next, duration: r(40) + 1, align: Align::Center, ease: None, params: Default::default() }
                }
                _ => Command::InsertSpace { sequence: t.seq, at: f, frames: r(30) + 1 },
            };
            let before = t.e.project().clone();
            let said = format!("{c:?}");
            let r = t.e.apply(c);
            let bad = problems(t.e.project());
            assert!(bad.is_empty(), "round {round} step {step}: {said}\n{bad:?}");
            match r {
                Err(_) => assert_eq!(**t.e.project(), *before),
                Ok(_) if *before != **t.e.project() => {
                    let after = t.e.project().clone();
                    t.e.undo();
                    assert_eq!(**t.e.project(), *before);
                    t.e.redo();
                    assert_eq!(**t.e.project(), *after);
                }
                _ => {}
            }
        }
    }
}

#[test]
fn amended_facts_survive_undo() {
    let mut t = setup();
    let (a, _) = t.add(0, 0.0, 2.0);
    t.e.apply(Command::MoveClips { ids: vec![a], delta: 9, track_delta: 0, placement: Placement::Overwrite, linked: true }).unwrap();
    let patch = MediaPatch { proxy: Some("/p.mp4".into()), ..Default::default() };
    t.e.amend(&Command::UpdateMedia { id: t.m, patch: Box::new(patch) }).unwrap();
    assert_eq!(t.span(a).0, 9);
    t.e.undo();
    assert_eq!(t.span(a).0, 0);
    assert_eq!(t.e.project().media(t.m).unwrap().proxy.as_deref(), Some("/p.mp4"));
}

#[test]
fn space_cuts_the_link_too() {
    let mut t = setup();
    let (v, a) = t.add(0, 0.0, 4.0);
    t.e.apply(Command::InsertSpace { sequence: t.seq, at: 60, frames: 30 }).unwrap();
    let right: Vec<Id> = t.e.project().active().clips().filter(|(_, c)| c.start == 90).map(|(_, c)| c.id).collect();
    assert_eq!(right.len(), 2);
    assert_eq!(t.c(right[0]).link, t.c(right[1]).link);
    t.e.apply(Command::RemoveClips { ids: vec![right[0]], ripple: false, linked: true }).unwrap();
    assert_eq!((t.span(v), t.span(a)), ((0, 60), (0, 60)), "only the right half goes");
    t.ok();
}

#[test]
fn append_never_covers_a_clip() {
    let mut t = setup();
    let (a, _) = t.add(0, 0.0, 1.0);
    let (b, ba) = t.add(60, 2.0, 1.0);
    t.e.apply(Command::MoveClips { ids: vec![a], delta: 60, track_delta: 0, placement: Placement::Append, linked: true }).unwrap();
    assert_eq!((t.span(b), t.span(ba), t.span(a)), ((60, 90), (60, 90), (90, 120)));
    t.e.apply(Command::CopyClips { ids: vec![b, ba], at: 0, track_delta: 0, placement: Placement::Append }).unwrap();
    assert_eq!(t.layout(t.v[0]), [(60, 90), (90, 120), (120, 150)]);
    t.ok();
}

#[test]
fn copies_that_would_overlap_are_refused() {
    let mut t = setup();
    let (a, _) = t.add(0, 0.0, 1.0);
    let copy = |ids: Vec<Id>| Command::CopyClips { ids, at: 100, track_delta: -1, placement: Placement::Overwrite };
    let up = t.e.apply(Command::CopyClips { ids: vec![a], at: 0, track_delta: 1, placement: Placement::Overwrite }).unwrap().first();
    assert!(t.e.apply(copy(vec![a, up])).unwrap_err().to_string().contains("on top of each other"));
    assert!(t.e.apply(copy(vec![a, a])).is_err());
    t.ok();
}

#[test]
fn what_is_gone_is_not_named_any_more() {
    let mut t = setup();
    let null = |start| Box::new(NewClip { duration: Some(30), ..NewClip::new(Content::Null, start) });
    let add = |t: &mut T, track, start| t.e.apply(Command::AddClip { track, clip: null(start), placement: Placement::Overwrite }).unwrap().first();
    let (low, high) = (t.v[0], t.v[1]);
    let (a, b) = (add(&mut t, low, 0), add(&mut t, high, 0));
    let follow = |id, parent| Command::UpdateClips { ids: vec![id], patch: Box::new(ClipPatch { parent: Some(parent), ..Default::default() }) };
    t.e.apply(follow(a, b)).unwrap();
    t.e.apply(Command::AddMask { clip: a, shape: MaskShape::Matte { clip: b, luma: false }, params: Default::default(), patch: Default::default() }).unwrap();
    let before = t.e.project().clone();
    t.e.apply(Command::RemoveClips { ids: vec![b], ripple: false, linked: true }).unwrap();
    assert!(t.c(a).parent.is_none() && t.c(a).masks.is_empty());
    t.e.undo();
    assert_eq!(**t.e.project(), *before);
    let other = t.e.apply(Command::AddSequence { name: "Other".into(), settings: None }).unwrap().first();
    let track = t.e.project().sequence(other).unwrap().tracks[0].id;
    let far = add(&mut t, track, 0);
    assert!(t.e.apply(follow(a, far)).unwrap_err().to_string().contains("same sequence"));
    assert!(t.e.apply(Command::Link { ids: vec![a, far] }).is_err());
}

#[test]
fn absurd_numbers_are_refused_or_kept_in_reach() {
    let mut t = setup();
    let (a, _) = t.add(10, 0.0, 2.0);
    let title = |start, duration| Box::new(NewClip { duration: Some(duration), ..NewClip::new(Content::Generator { kind: "title".into() }, start) });
    let slow = |rate| Speed { rate, ..Default::default() };
    let (seq, track) = (t.seq, t.v[0]);
    let all = [
        Command::AddClip { track, clip: title(i64::MAX, 10), placement: Placement::Overwrite },
        Command::AddClip { track, clip: title(0, i64::MAX), placement: Placement::Insert },
        Command::AddClip { track, clip: Box::new(NewClip { speed: Some(slow(0.0)), ..*title(0, 10) }), placement: Placement::Overwrite },
        Command::AddClip { track, clip: Box::new(NewClip { src_in: f64::NAN, ..*title(0, 10) }), placement: Placement::Overwrite },
        Command::MoveClips { ids: vec![a], delta: i64::MAX, track_delta: 0, placement: Placement::Overwrite, linked: true },
        Command::CopyClips { ids: vec![a], at: i64::MAX, track_delta: 0, placement: Placement::Overwrite },
        Command::InsertSpace { sequence: seq, at: 0, frames: i64::MAX },
        Command::SetSpeed { id: a, speed: slow(1e-200), ripple: true, keep_length: false, linked: true },
    ];
    for c in all {
        assert!(t.e.apply(c.clone()).is_err(), "{c:?}");
    }
    for to in [i64::MIN, i64::MAX] {
        for c in [
            Command::Trim { id: a, edge: Edge::Start, to, ripple: true, linked: true },
            Command::Trim { id: a, edge: Edge::End, to, ripple: false, linked: true },
            Command::Slide { id: a, delta: to, linked: true },
            Command::Slip { id: a, seconds: to as f64 * 1e200, linked: true },
            Command::SetKey { clip: a, path: "transform.opacity".into(), frame: to, value: 5.0.into(), ease: None },
            Command::AddMarker { sequence: seq, frame: to, name: String::new(), note: String::new(), color: 0, duration: to },
            Command::Lift { sequence: seq, from: to, to: i64::MAX, tracks: vec![] },
            Command::Extract { sequence: seq, from: 5000, to },
            Command::InsertSpace { sequence: seq, at: 5, frames: 3 },
        ] {
            let _ = t.e.apply(c);
            t.ok();
        }
    }
}

#[test]
fn a_compound_clip_keeps_the_mix() {
    let mut t = setup();
    let (v, a) = t.add(0, 0.0, 2.0);
    let low = t.e.apply(Command::CopyClips { ids: vec![a], at: 0, track_delta: 1, placement: Placement::Overwrite }).unwrap().first();
    t.e.apply(Command::SetStripParam { target: Target::Track { id: t.a[1] }, path: "volume".into(), value: (-20.0).into(), frame: None, ease: None }).unwrap();
    t.e.apply(Command::AddEffect { target: Target::Track { id: t.a[1] }, kind: "ducking".into(), params: [("sidechain".to_string(), (t.a[0] as f64).into())].into(), index: None }).unwrap();
    let inner = t.e.apply(Command::Nest { ids: vec![v, low], name: String::new(), title: false }).unwrap().created[0];
    let s = t.e.project().sequence(inner).unwrap().clone();
    let audio: Vec<_> = s.tracks_of(TrackKind::Audio).collect();
    assert_eq!(audio[1].channel.params["volume"].value, Value::Num(-20.0));
    assert_eq!(audio[1].channel.effects[0].params["sidechain"].value, Value::Num(audio[0].id as f64));
    t.ok();
}

#[test]
fn a_clip_gets_shorter_with_a_shorter_file() {
    let mut t = setup();
    let short = t.e.apply(Command::AddMedia { item: Box::new(media("b.mp4", 1.0, true, true)) }).unwrap().first();
    let (v, _) = t.add(0, 5.0, 4.0);
    let o = t.e.apply(Command::UpdateClips { ids: vec![v], patch: Box::new(ClipPatch { content: Some(Content::Media { media: short }), ..Default::default() }) }).unwrap();
    assert_eq!((t.span(v), t.c(v).src_in), ((0, 30), 0.0));
    assert!(o.notes[0].contains("Shortened"));
    t.ok();
}

#[test]
fn a_new_frame_rate_keeps_fast_clips_inside_their_source() {
    let mut t = setup();
    let (v, _) = t.add(0, 0.0, 20.0);
    t.e.apply(Command::SetSpeed { id: v, speed: Speed { rate: 37.0, ..Default::default() }, ripple: false, keep_length: false, linked: true }).unwrap();
    for (n, d) in [(25, 1), (24, 1), (50, 1), (30000, 1001), (10, 1), (60, 1)] {
        let settings = SequenceSettings { rate: Rate::new(n, d), ..t.e.project().active().settings.clone() };
        t.e.apply(Command::SetSequenceSettings { id: t.seq, settings }).unwrap();
        t.ok();
    }
}

fn lock(track: Id, on: bool) -> Command {
    Command::UpdateTrack { id: track, patch: TrackPatch { locked: Some(on), ..Default::default() } }
}

#[test]
fn every_step_says_who_made_it_and_everyone_undoes_only_their_own() {
    let mut t = setup();
    let (v, _) = t.add(0, 0.0, 4.0);
    t.e.set_author("Scout");
    t.e.apply(Command::UpdateClips { ids: vec![v], patch: Box::new(ClipPatch { name: Some("By Scout".into()), ..Default::default() }) }).unwrap();
    t.e.set_author("user");
    t.e.begin_gesture("Move clips");
    t.e.gesture(&[Command::MoveClips { ids: vec![v], delta: 30, track_delta: 0, placement: Placement::Overwrite, linked: true }]).unwrap();
    let e = t.e.undo_by("Scout").unwrap_err().to_string();
    assert!(e.contains("drag"), "{e}");
    assert!(t.e.in_gesture(), "a refused undo leaves the drag alone");
    t.e.end_gesture();
    let who: Vec<String> = t.e.steps().0.into_iter().map(|s| s.who).collect();
    assert_eq!(who, ["user", "user", "Scout", "user"]);
    assert!(t.e.steps().0.iter().all(|s| s.time > 1_600_000_000));
    // Scout's step lies under the person's move of the same clip, so it cannot go back alone.
    let before = (t.e.revision(), t.span(v));
    let e = t.e.undo_by("Scout").unwrap_err().to_string();
    assert!(e.starts_with("'Change clips' cannot be taken back alone: it would change the clip 'By Scout'"), "{e}");
    assert_eq!((t.e.revision(), t.span(v)), before, "nothing changed");
    assert_eq!(t.e.undo_by("Mender").unwrap(), None, "Mender made no step");
    // The person takes back their own step and never Scout's.
    assert_eq!(t.e.undo().as_deref(), Some("Move clips"));
    assert_eq!((t.span(v), t.c(v).name.as_str()), ((0, 120), "By Scout"));
    assert_eq!(t.e.undo_by("Scout").unwrap().as_deref(), Some("Change clips"));
    assert_ne!(t.c(v).name, "By Scout");
    assert_eq!(t.e.redo_by("Mender").unwrap(), None);
    assert_eq!(t.e.redo_by("Scout").unwrap().as_deref(), Some("Change clips"));
    assert_eq!(t.e.redo().as_deref(), Some("Move clips"));
    assert_eq!((t.span(v), t.c(v).name.as_str()), ((30, 150), "By Scout"));
    t.ok();
}

#[test]
fn a_lock_of_the_person_holds_for_everyone_else() {
    let mut t = setup();
    let (v, _) = t.add(0, 0.0, 4.0);
    let track = t.v[0];
    t.e.apply(lock(track, true)).unwrap();
    assert_eq!(t.e.project().active().track(track).unwrap().locked_by, "");
    t.e.set_author("Scout");
    let e = t.e.apply(lock(track, false)).unwrap_err().to_string();
    assert_eq!(e, "Track 'V1' was locked by the person. Only they can unlock it, so it stays as it is.");
    // Not inside one step either, where the lock would be back at the end.
    let rev = t.e.revision();
    let r = t.e.transact("Sneak", |x| {
        x.apply(lock(track, false))?;
        x.apply(Command::RemoveClips { ids: vec![v], ripple: false, linked: true })?;
        x.apply(lock(track, true))
    });
    assert!(r.unwrap_err().to_string().contains("locked by the person"));
    assert_eq!(t.e.revision(), rev);
    assert!(t.e.project().find_clip(v).is_some());
    let seq = t.e.apply(Command::DuplicateSequence { id: t.seq, name: None }).unwrap().first();
    assert!(t.e.apply(Command::RemoveSequence { id: t.seq }).unwrap_err().to_string().contains("locked by the person"));
    // The copy is the agent's own, and so is a lock it sets itself.
    let copy = t.e.project().sequence(seq).unwrap().tracks_of(TrackKind::Video).next().unwrap().clone();
    assert_eq!((copy.locked, copy.locked_by.as_str()), (true, "Scout"));
    t.e.apply(lock(copy.id, false)).unwrap();
    let own = t.a[0];
    t.e.apply(lock(own, true)).unwrap();
    assert_eq!(t.e.project().active().track(own).unwrap().locked_by, "Scout");
    t.e.set_author("Mender");
    assert_eq!(t.e.apply(lock(own, false)).unwrap_err().to_string(), "Track 'A1' was locked by Scout. Only Scout or the person can unlock it, so it stays as it is.");
    t.e.set_author("Scout");
    t.e.apply(lock(own, false)).unwrap();
    assert_eq!(t.e.project().active().track(own).unwrap().locked_by, "");
    t.e.apply(lock(own, true)).unwrap();
    t.e.set_author("user");
    t.e.apply(lock(own, false)).unwrap();
    t.e.apply(lock(track, false)).unwrap();
    t.ok();
}

/// A curve that gets faster and then stays fast is cut at the last frame that the source has, not long before it.
#[test]
fn a_ramp_that_runs_out_ends_at_the_end_of_its_source() {
    for reverse in [false, true] {
        let mut t = setup();
        let (a, _) = t.add(0, 12.0, 8.0);
        t.add(240, 0.0, 2.0);
        let mut ramp = Param::from(1.0);
        ramp.set_key(0, 1.0.into(), Some(Ease::Linear));
        ramp.set_key(60, 9.0.into(), Some(Ease::Linear));
        let speed = Speed { ramp: Some(ramp), reverse, ..Default::default() };
        let o = t.e.apply(Command::SetSpeed { id: a, speed, ripple: false, keep_length: true, linked: true }).unwrap();
        // 1 s + 2 s * t gives 8 s of source after 1.766 s.
        let (c, rate) = (t.c(a), Rate::new(30, 1));
        assert_eq!(c.duration, 53, "reverse {reverse}");
        assert!((c.source_span(rate) - 8.0).abs() < 0.3, "uses {}", c.source_span(rate));
        assert!(o.notes.iter().any(|n| n == "The clip is 187 frames shorter, because its source ends there. That leaves a hole of 187 frames before the next clip."), "{:?}", o.notes);
        t.ok();
    }
    // One that fits says nothing.
    let mut t = setup();
    let (a, _) = t.add(0, 0.0, 2.0);
    let o = t.e.apply(Command::SetSpeed { id: a, speed: Speed { rate: 2.0, ..Default::default() }, ripple: false, keep_length: true, linked: true }).unwrap();
    assert_eq!((t.c(a).duration, o.notes), (60, vec![]));
}
