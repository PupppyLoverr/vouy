//! Thousands of random commands of every kind on random projects. Nothing may break the rules of a project,
//! undo and redo must be exact, and a saved project must come back as it was.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use vv_core::edit::*;
use vv_core::query::{faults, problems};
use vv_core::registry::{self, Def, ParamKind};
use vv_core::*;

mod reading;

struct Dice(u64);

impl Dice {
    fn n(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
    fn yes(&mut self) -> bool {
        self.n(2) == 0
    }
    fn rare(&mut self) -> bool {
        self.n(40) == 0
    }
    fn of<T: Clone>(&mut self, list: &[T]) -> Option<T> {
        (!list.is_empty()).then(|| list[self.n(list.len())].clone())
    }
    fn unit(&mut self) -> f64 {
        self.n(1_000_003) as f64 / 1_000_003.0
    }
    /// A frame number: mostly near the clips, sometimes absurd.
    fn frame(&mut self) -> i64 {
        if self.n(150) == 0 {
            return [i64::MIN, i64::MAX, i64::MAX / 2, -1, 1 << 40, i64::MIN + 1][self.n(6)];
        }
        self.n(900) as i64
    }
    fn step(&mut self) -> i64 {
        if self.n(150) == 0 { self.frame() } else { self.n(240) as i64 - 120 }
    }
    fn maybe<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> Option<T> {
        self.yes().then(|| f(self))
    }
}

fn item(d: &mut Dice, n: usize) -> MediaItem {
    let kind = [MediaKind::Video, MediaKind::Video, MediaKind::Audio, MediaKind::Image][d.n(4)];
    let words = (0..d.n(6)).map(|i| Word { text: format!("w{i}"), start: i as f64 * 0.7 + d.unit(), end: i as f64 * 0.7 + 1.0, confidence: d.unit() as f32, speaker: String::new() }).collect();
    let info = MediaInfo {
        duration: if kind == MediaKind::Image { 0.0 } else { [0.02, 0.3, 4.0, 20.0, 61.37][d.n(5)] * (1.0 + d.unit()) },
        width: 1920,
        height: 1080,
        rate: Rate::new(30000, 1001),
        has_video: kind != MediaKind::Audio,
        has_audio: kind == MediaKind::Audio || kind == MediaKind::Video && d.n(3) > 0,
        ..Default::default()
    };
    MediaItem {
        id: 0,
        name: format!("m{n}"),
        path: format!("/media/{n}/ü {n}.mp4"),
        kind,
        info,
        bin: None,
        tags: vec!["a \"tag\"\n".into()],
        rating: 3,
        label: 0,
        proxy: None,
        transcript: d.maybe(|_| Arc::new(Transcript { language: "en".into(), words, engine: "test".into() })),
        analysis: d.maybe(|d| Arc::new(Analysis { shots: vec![Shot { end: d.unit(), score: d.unit() as f32, ..Default::default() }], beats: vec![d.unit(), 1.0 / 3.0], ..Default::default() })),
        credit: None,
        waiting: None,
        input: None,
        offset: 0.0,
        rights: None,
    }
}

fn value(d: &mut Dice, kind: &ParamKind) -> Value {
    match kind {
        ParamKind::Number { min, max, .. } => (min + (max - min) * d.unit()).into(),
        ParamKind::Bool { .. } => d.yes().into(),
        ParamKind::Point { .. } => [d.unit(), -d.unit()].into(),
        ParamKind::Color { .. } => if d.yes() { "#ff8800".into() } else { vec![d.unit(), d.unit(), 0.1].into() },
        ParamKind::Choice { options, .. } => d.of(options).unwrap().into(),
        ParamKind::Text { .. } | ParamKind::File { .. } => ["", "null", "12", "a\nb \u{1F600}", "[1,2]", "#fff"][d.n(6)].into(),
        ParamKind::Curve => vec![0.0, d.unit(), 1.0, 1.0].into(),
        ParamKind::Track => (d.n(9) as f64).into(),
    }
}

fn ease(d: &mut Dice) -> Ease {
    match d.n(4) {
        0 => Ease::Bezier([d.unit(), d.unit(), d.unit(), 1.5]),
        1 => Ease::Spring { stiffness: 100.0 * d.unit(), damping: 10.0 },
        _ => Ease::PRESETS[d.n(13)].1,
    }
}

fn some_params(d: &mut Dice, def: &Def) -> ParamMap {
    let mut m = ParamMap::new();
    for _ in 0..d.n(4) {
        let Some(q) = d.of(&def.params) else { break };
        let mut p = Param::from(value(d, &q.kind));
        if q.can_animate() && d.yes() {
            for _ in 0..1 + d.n(3) {
                p.set_key(d.n(90) as i64, value(d, &q.kind), Some(ease(d)));
            }
        }
        m.insert(q.key.into(), p);
    }
    m
}

fn speed(d: &mut Dice) -> Speed {
    let ramp = (d.n(4) == 0).then(|| {
        let mut p = Param::from(1.0);
        for i in 0..1 + d.n(3) {
            p.set_key(i as i64 * 20, (0.2 + d.unit() * 3.0).into(), Some(ease(d)));
        }
        p
    });
    Speed {
        rate: if d.rare() { [0.0, -1.0, 1e-12, 100.0, 1e9][d.n(5)] } else { 0.1 + d.unit() * 4.0 },
        reverse: d.n(3) == 0,
        freeze: d.n(6) == 0,
        ramp,
        fill: [FrameFill::Nearest, FrameFill::Blend, FrameFill::OpticalFlow][d.n(3)],
        keep_pitch: d.yes(),
    }
}

fn shape(d: &mut Dice, clip: Id) -> MaskShape {
    match d.n(5) {
        0 => MaskShape::Rectangle,
        1 => MaskShape::Ellipse,
        2 => MaskShape::Path { points: vec![[d.unit(), 0.1, 0.0, 0.0, 0.0, 0.0]; 3], closed: true },
        3 => MaskShape::Matte { clip, luma: d.yes() },
        _ => MaskShape::Subject,
    }
}

/// Everything in a project that a command can name.
struct Names {
    media: Vec<Id>,
    bins: Vec<Id>,
    sequences: Vec<Id>,
    tracks: Vec<Id>,
    clips: Vec<Id>,
    effects: Vec<Id>,
    masks: Vec<Id>,
    transitions: Vec<Id>,
    markers: Vec<Id>,
    cams: Vec<Id>,
    scenes: Vec<Id>,
    chapters: Vec<Id>,
}

fn names(p: &Project) -> Names {
    let tracks: Vec<_> = p.sequences.iter().flat_map(|s| &s.tracks).collect();
    let clips: Vec<_> = tracks.iter().flat_map(|t| &t.clips).collect();
    Names {
        media: p.media.iter().map(|m| m.id).collect(),
        bins: p.bins.iter().map(|m| m.id).collect(),
        sequences: p.sequences.iter().map(|m| m.id).collect(),
        tracks: tracks.iter().map(|m| m.id).collect(),
        clips: clips.iter().map(|c| c.id).collect(),
        effects: clips.iter().flat_map(|c| c.effects.iter().chain(&c.audio.effects)).chain(tracks.iter().flat_map(|t| &t.channel.effects)).map(|e| e.id).collect(),
        masks: clips.iter().flat_map(|c| &c.masks).map(|m| m.id).collect(),
        transitions: tracks.iter().flat_map(|t| &t.transitions).map(|t| t.id).collect(),
        markers: p.sequences.iter().flat_map(|s| &s.markers).map(|m| m.id).collect(),
        cams: p.multicams.iter().map(|m| m.id).collect(),
        scenes: p.sequences.iter().flat_map(|s| &s.scenes).map(|m| m.id).collect(),
        chapters: p.sequences.iter().flat_map(|s| &s.chapters).map(|m| m.id).collect(),
    }
}

fn content(d: &mut Dice, n: &Names) -> Content {
    match d.n(9) {
        0 | 1 | 2 => Content::Media { media: d.of(&n.media).unwrap_or(1) },
        3 | 4 => Content::Generator { kind: d.of(&registry::GENERATORS).unwrap().kind.into() },
        5 => Content::Sequence { sequence: d.of(&n.sequences).unwrap_or(1) },
        6 => Content::Multicam { multicam: d.of(&n.cams).unwrap_or(1), angle: d.n(3) },
        7 => [Content::Adjustment, Content::Camera, Content::Null][d.n(3)].clone(),
        _ => Content::Caption { words: vec![] },
    }
}

fn param_path(d: &mut Dice, p: &Project, clip: Id) -> Option<(String, ParamKind)> {
    let c = p.find_clip(clip)?.2.clone();
    let mut list: Vec<(String, &'static Def)> = vec![("transform".into(), &registry::TRANSFORM), ("audio".into(), &registry::STRIP)];
    match &c.content {
        Content::Generator { kind } => list.push(("content".into(), registry::generator(kind)?)),
        Content::Camera => list.push(("content".into(), &registry::CAMERA)),
        _ => {}
    }
    list.extend(c.effects.iter().filter_map(|e| Some((format!("fx.{}", e.id), registry::effect(&e.kind)?))));
    list.extend(c.audio.effects.iter().filter_map(|e| Some((format!("audiofx.{}", e.id), registry::audio_effect(&e.kind)?))));
    list.extend(c.masks.iter().map(|m| (format!("mask.{}", m.id), &*registry::MASK)));
    if d.n(8) == 0 {
        return Some(("speed.rate".into(), ParamKind::Number { default: 1.0, min: 0.0, max: 10.0, unit: "" }));
    }
    let (group, def) = d.of(&list)?;
    let q = d.of(&def.params)?;
    Some((format!("{group}.{}", q.key), q.kind))
}

fn command(d: &mut Dice, p: &Project, deep: bool) -> Command {
    let n = names(p);
    // Now and then an id of the wrong kind.
    let any = d.n(p.next_id as usize + 3) as Id;
    let wrong = d.rare();
    let pick = |d: &mut Dice, l: &[Id]| if wrong { any } else { d.of(l).unwrap_or(any) };
    let s = p.sequence(pick(d, &n.sequences)).unwrap_or(p.active()).clone();
    let sequence = s.id;
    let track = pick(d, &n.tracks);
    let clip = pick(d, &n.clips);
    let ids: Vec<Id> = (0..1 + d.n(3)).map(|_| pick(d, &n.clips)).collect();
    let placement = [Placement::Overwrite, Placement::Overwrite, Placement::Insert, Placement::Append, Placement::Strict][d.n(5)];
    let edge = if d.yes() { Edge::Start } else { Edge::End };
    let (linked, ripple) = (d.n(3) > 0, d.yes());
    let other = pick(d, &n.clips);
    let target = match d.n(4) {
        0 | 1 => Target::Clip { id: clip },
        2 => if d.yes() { Target::ClipAudio { id: clip } } else { Target::Master { id: sequence } },
        _ => Target::Track { id: track },
    };
    let picture = matches!(target, Target::Clip { .. });
    let fx = d.of(if picture { &registry::EFFECTS } else { &registry::AUDIO_EFFECTS }).unwrap();
    let path = param_path(d, p, clip);
    match d.n(94) {
        0 => Command::RenameProject { name: format!("p{}", d.n(9)) },
        1 => Command::SetNotes { notes: "a\u{0}b".into() },
        2 | 3 => Command::AddMedia { item: Box::new(item(d, p.media.len() + (any % 3) as usize)) },
        4 => Command::UpdateMedia {
            id: pick(d, &n.media),
            patch: Box::new(MediaPatch {
                name: d.maybe(|_| "new".into()),
                bin: d.maybe(|d| d.of(&n.bins).unwrap_or(0)),
                info: d.maybe(|d| MediaInfo { duration: d.unit() * 30.0, has_audio: true, has_video: true, ..Default::default() }),
                rating: Some(9),
                ..Default::default()
            }),
        },
        5 => if d.n(3) == 0 { Command::RemoveMedia { id: pick(d, &n.media) } } else { Command::RemoveMarker { id: pick(d, &n.markers) } },
        6 => Command::AddBin { name: "b".into(), parent: d.maybe(|d| d.of(&n.bins)).flatten() },
        7 => if d.yes() { Command::RemoveBin { id: pick(d, &n.bins) } } else { Command::RenameBin { id: pick(d, &n.bins), name: "x".into() } },
        8 => Command::AddSequence {
            name: "s".into(),
            settings: d.maybe(|d| SequenceSettings { rate: [Rate::new(1, 1), Rate::new(24000, 1001), Rate::new(60, 1), Rate::new(12, 1), Rate::new(240, 1), Rate::new(0, 0)][d.n(6)], ..Default::default() }),
        },
        9 => if p.sequences.len() < 9 { Command::DuplicateSequence { id: sequence, name: None } } else { Command::RemoveSequence { id: sequence } },
        10 => if d.n(3) == 0 { Command::RemoveSequence { id: sequence } } else { Command::SetActiveSequence { id: sequence } },
        11 => Command::RenameSequence { id: sequence, name: String::new() },
        12 => Command::SetSequenceSettings { id: sequence, settings: SequenceSettings { rate: [Rate::new(25, 1), Rate::new(30000, 1001), Rate::new(5, 1), Rate::new(30, 1)][d.n(4)], ..s.settings.clone() } },
        13 => Command::SetMarks { sequence, mark_in: d.maybe(|d| d.frame()), mark_out: d.maybe(|d| d.frame()) },
        14 => Command::AddMarker { sequence, frame: d.frame(), name: "m".into(), note: String::new(), color: 3, duration: d.frame() },
        15 => Command::UpdateMarker { id: pick(d, &n.markers), frame: d.maybe(|d| d.frame()), name: None, note: None, color: None, duration: d.maybe(|d| d.frame()) },
        16 => Command::AddTrack { sequence, kind: [TrackKind::Video, TrackKind::Audio, TrackKind::Caption][d.n(3)], name: None, index: d.maybe(|d| d.n(5)), role: None },
        17 => if d.n(4) == 0 { Command::RemoveTrack { id: track } } else { Command::MoveTrack { id: track, index: d.n(6) } },
        18 => Command::UpdateTrack { id: track, patch: TrackPatch { locked: Some(d.n(5) == 0), sync: d.maybe(|d| d.yes()), height: Some(1e9), style: d.maybe(|d| some_params(d, registry::generator("caption").unwrap())), ..Default::default() } },
        19..=23 => {
            let content = content(d, &n);
            let params = match &content {
                Content::Generator { kind } => some_params(d, registry::generator(kind).unwrap()),
                Content::Camera => some_params(d, &registry::CAMERA),
                _ => ParamMap::new(),
            };
            let c = NewClip {
                name: String::new(),
                start: d.frame(),
                duration: d.maybe(|d| if d.rare() { d.frame() } else { 1 + d.n(200) as i64 }),
                src_in: if d.yes() { 0.0 } else { d.unit() * 10.0 },
                params,
                transform: some_params(d, &registry::TRANSFORM),
                blend: Blend::ALL[d.n(31)],
                speed: (d.n(4) == 0).then(|| speed(d)),
                note: String::new(),
                content,
                made: None,
            };
            Command::AddClip { track, clip: Box::new(c), placement }
        }
        24..=30 => Command::AddMediaClip { media: pick(d, &n.media), video_track: None, audio_track: None, start: d.frame(), src_in: d.unit() * 8.0, src_out: d.maybe(|d| 1.0 + d.unit() * 20.0), placement },
        31 => Command::RemoveClips { ids, ripple, linked },
        32..=34 => Command::MoveClips { ids, delta: d.step(), track_delta: d.n(5) as i32 - 2, placement, linked },
        35 | 36 => Command::CopyClips { ids, at: d.frame(), track_delta: d.n(5) as i32 - 2, placement },
        37..=39 => Command::Split { sequence, frame: d.frame(), ids: if d.yes() { ids } else { vec![] } },
        40..=42 => Command::Trim { id: clip, edge, to: d.frame(), ripple, linked },
        43 => Command::Roll { left: clip, to: d.frame(), linked },
        44 => Command::Slip { id: clip, seconds: if d.rare() { 1e300 } else { d.unit() * 4.0 - 2.0 }, linked },
        45 => Command::Slide { id: clip, delta: d.step(), linked },
        46 => Command::Extract { sequence, from: d.frame(), to: d.frame() },
        47 => Command::Lift { sequence, from: d.frame(), to: d.frame(), tracks: if d.yes() { vec![track] } else { vec![] } },
        48 => if d.yes() { Command::CloseGap { track, frame: d.frame() } } else { Command::CloseAllGaps { track } },
        49 => Command::InsertSpace { sequence, at: d.frame(), frames: d.step() },
        50 | 51 => Command::UpdateClips {
            ids,
            patch: Box::new(ClipPatch { parent: d.maybe(|d| if d.rare() { 0 } else { d.of(&n.clips).unwrap_or(0) }), content: (d.n(4) == 0).then(|| content(d, &n)), three_d: Some(d.yes()), ..Default::default() }),
        },
        52 | 53 => Command::SetSpeed { id: clip, speed: speed(d), ripple, keep_length: d.yes(), linked },
        54 => if d.yes() { Command::Group { ids } } else { Command::Ungroup { ids } },
        55 => if d.yes() { Command::Link { ids } } else { Command::Unlink { ids } },
        56 => if p.sequences.len() < 9 { Command::Nest { ids, name: String::new(), title: false } } else { Command::RemoveSequence { id: sequence } },
        57 => Command::PasteAttributes { from: clip, to: ids, parts: if d.yes() { vec![] } else { vec![["transform", "blend", "effects", "audio", "style"][d.n(5)].into()] } },
        58 => match path {
            Some((path, kind)) => Command::SetParam { clip, path, value: value(d, &kind) },
            None => Command::SetParam { clip, path: "transform.nope".into(), value: 1.0.into() },
        },
        59 | 60 => match path {
            Some((path, kind)) => Command::SetKey { clip, path, frame: if d.rare() { d.frame() } else { d.n(90) as i64 }, value: value(d, &kind), ease: d.maybe(ease) },
            None => Command::RemoveKey { clip, path: "fx.1.x".into(), frame: 3 },
        },
        61 => {
            let keyed = p.find_clip(clip).and_then(|(_, _, c)| c.transform.iter().find_map(|(k, q)| q.keys.first().map(|x| (format!("transform.{k}"), x.t))));
            let (path, from) = keyed.unwrap_or(("transform.opacity".into(), 0));
            match d.n(4) {
                0 => Command::RemoveKey { clip, path, frame: from },
                1 => Command::MoveKey { clip, path, from, to: d.frame() },
                2 => Command::SetEase { clip, path, frame: None, ease: ease(d) },
                _ => Command::ClearKeys { clip, path },
            }
        }
        62 => Command::SetExpression { clip, path: ["transform.rotation", "transform.position", "transform.fit"][d.n(3)].into(), expression: d.maybe(|_| "wiggle(2, 5)".into()) },
        63 => {
            let volume = d.yes();
            Command::SetStripParam { target, path: if volume { "volume".into() } else { "pan".into() }, value: d.unit().into(), frame: d.maybe(|d| d.frame()), ease: None }
        }
        64..=66 => Command::AddEffect { target, kind: fx.kind.into(), params: some_params(d, &fx), index: d.maybe(|d| d.n(4)) },
        67 => {
            let effect = pick(d, &n.effects);
            match d.n(4) {
                0 => Command::RemoveEffect { effect },
                1 => Command::MoveEffect { effect, index: d.n(5) },
                2 => Command::EnableEffect { effect, enabled: d.yes() },
                _ => Command::SetEffectMasks { effect, masks: vec![pick(d, &n.masks)] },
            }
        }
        68 | 69 => Command::AddMask { clip, shape: shape(d, other), params: some_params(d, &registry::MASK), patch: MaskPatch { invert: d.maybe(|d| d.yes()), shape: (d.n(9) == 0).then(|| MaskShape::Matte { clip: any, luma: false }), ..Default::default() } },
        70 => if d.yes() { Command::RemoveMask { id: pick(d, &n.masks) } } else { Command::UpdateMask { id: pick(d, &n.masks), patch: MaskPatch { shape: Some(shape(d, other)), ..Default::default() } } },
        71 => {
            let node = |id, kind, inputs| Node { id, kind, params: ParamMap::new(), inputs, position: [d.0 as f32, 0.5] };
            let nodes = vec![node(1, NodeKind::Source, vec![]), node(2, NodeKind::Effect("glow".into()), vec![Some(1)]), node(3, NodeKind::Merge, vec![Some(2), None, Some(1)])];
            Command::SetGraph { clip, graph: d.maybe(|d| Arc::new(Graph { nodes, output: 1 + d.n(4) as Id })) }
        }
        72 | 73 => {
            let t = s.tracks.iter().find(|t| t.clips.iter().any(|c| c.id == clip));
            let right = t.and_then(|t| t.clips.iter().find(|c| t.clips.iter().any(|o| o.id == clip && o.end() == c.start))).map(|c| c.id);
            let kind = d.of(&registry::TRANSITIONS).unwrap().kind.into();
            Command::AddTransition { track: t.map_or(track, |t| t.id), kind, left: d.maybe(|_| clip).or(right.is_none().then_some(clip)), right, duration: d.frame(), align: [Align::Center, Align::Start, Align::End][d.n(3)], ease: None, params: Default::default() }
        }
        74 => if d.yes() { Command::UpdateTransition { id: pick(d, &n.transitions), kind: d.maybe(|d| d.of(&registry::TRANSITIONS).unwrap().kind.into()), duration: Some(d.frame()), align: None, ease: None, params: None } } else { Command::RemoveTransition { id: pick(d, &n.transitions) } },
        75 => {
            let angles: Vec<Angle> = (0..d.n(4)).map(|i| Angle { name: format!("a{i}"), media: pick(d, &n.media), offset: d.unit() * 3.0, sure: d.maybe(|d| d.unit() as f32) }).collect();
            if d.yes() { Command::AddMulticam { name: "cam".into(), angles, audio_angle: d.maybe(|d| d.n(3)) } } else { Command::UpdateMulticam { id: pick(d, &n.cams), angles: Some(angles), audio_angle: d.maybe(|d| d.maybe(|d| d.n(3))) } }
        }
        76 => match d.n(3) {
            0 => Command::SwitchAngle { clip, frame: d.frame(), angle: d.n(3) },
            1 => Command::SetCaptionText { clip, text: "one two\nthree".into() },
            _ => {
                let lines = (0..d.n(6)).map(|_| CaptionLine { start: d.frame(), duration: d.frame(), text: "Hello there".into(), words: vec![] }).collect();
                Command::SetCaptions { sequence, track: d.maybe(|_| track), name: None, lines, style: ParamMap::new() }
            }
        },
        78 | 79 => Command::AddScene { sequence, start: d.frame(), duration: if d.rare() { d.frame() } else { 1 + d.n(200) as i64 }, name: String::new(), chapter: d.maybe(|d| pick(d, &n.chapters)).filter(|_| d.n(3) == 0) },
        80 | 81 => {
            let chapter = match d.n(4) {
                0 => Some(None),
                1 => Some(Some(pick(d, &n.chapters))),
                _ => None,
            };
            Command::UpdateScene { id: pick(d, &n.scenes), patch: ScenePatch { name: d.maybe(|_| "x".into()), start: d.maybe(|d| d.frame()), duration: d.maybe(|d| 1 + d.n(300) as i64), chapter, note: d.maybe(|_| "note".into()) } }
        }
        82 => if d.yes() { Command::RemoveScene { id: pick(d, &n.scenes) } } else { Command::JoinScenes { first: pick(d, &n.scenes) } },
        83 => Command::SplitScene { id: pick(d, &n.scenes), frame: d.frame() },
        84 | 85 => match d.n(4) {
            0 => Command::RemoveChapter { id: pick(d, &n.chapters) },
            1 => Command::UpdateChapter { id: pick(d, &n.chapters), name: if d.rare() { String::new() } else { "c".into() } },
            _ => Command::AddChapter { sequence, name: String::new(), first_scene: pick(d, &n.scenes) },
        },
        86 => {
            let chapters: Vec<Chapter> = (0..d.n(3)).map(|i| Chapter { id: i as Id + 1, name: String::new() }).collect();
            let mut at = 0;
            let scenes = (0..d.n(6))
                .map(|_| {
                    let start = at + d.n(40) as i64 - if d.rare() { 80 } else { 0 };
                    let duration = 1 + d.n(120) as i64;
                    at = start + duration;
                    Scene { id: if d.yes() { 0 } else { pick(d, &n.scenes) }, name: String::new(), start, duration, chapter: d.maybe(|d| 1 + d.n(3) as Id).filter(|_| d.yes()), note: String::new() }
                })
                .collect();
            Command::SetScenes { sequence, chapters, scenes }
        }
        87 => {
            let layers = (0..d.n(4))
                .map(|_| {
                    let kind = if d.yes() { "title".to_string() } else { d.of(&registry::GENERATORS).unwrap().kind.to_string() };
                    let mut clip = NewClip::new(Content::Generator { kind: kind.clone() }, d.n(30) as i64);
                    (clip.duration, clip.params) = (d.maybe(|d| 1 + d.n(90) as i64), some_params(d, registry::generator(&kind).unwrap()));
                    TitleLayer { track: d.n(3), clip }
                })
                .collect();
            Command::AddTitle { track, start: d.frame(), name: String::new(), layers, placement }
        }
        88 => if d.yes() { Command::Unnest { clip } } else { Command::Nest { ids, name: String::new(), title: true } },
        89 => Command::SetTitleText { clip, text: "New words".into(), layer: d.maybe(|d| pick(d, &n.clips)).filter(|_| d.n(3) == 0) },
        90 | 91 => {
            let command = match d.n(8) {
                0 | 1 => Command::Trim { id: clip, edge, to: d.frame(), ripple: true, linked },
                2 => Command::Extract { sequence, from: d.frame(), to: d.frame() },
                3 => Command::CloseGap { track, frame: d.frame() },
                4 => Command::CloseAllGaps { track },
                5 => Command::InsertSpace { sequence, at: d.frame(), frames: d.step() },
                6 => Command::SetSpeed { id: clip, speed: speed(d), ripple: true, keep_length: false, linked },
                _ => Command::RemoveClips { ids, ripple: true, linked },
            };
            Command::GoOn { command: Box::new(command) }
        }
        92 => Command::PutInStep { ids },
        93 => Command::MoveClips { ids, delta: d.n(30) as i64 - 15, track_delta: 0, placement: Placement::Overwrite, linked: false },
        _ if deep => Command::Batch { label: "Several".into(), commands: (0..1 + d.n(4)).map(|_| command(d, p, false)).collect() },
        _ => Command::SetNotes { notes: "n".into() },
    }
}

/// True when a clip may read past its source: the source got shorter under it, or it did so before.
fn loose(before: &Project, after: &Project, several: bool) -> bool {
    let shorter = |c: &Clip| after.source_duration(&c.content).is_some_and(|a| before.source_duration(&c.content).map_or(several, |b| a < b));
    !problems(before).is_empty() || after.sequences.iter().flat_map(|s| s.clips()).any(|(_, c)| shorter(c))
}

/// By how many frames linked clips of one source are apart, worked out here from where each would begin its source. With
/// `meet` only clips that are seen and heard at the same time.
fn apart(p: &Project, meet: bool) -> Vec<(i64, Id, Id)> {
    let mut v = vec![];
    for s in &p.sequences {
        let fps = s.settings.rate.fps();
        // Slow footage is as far apart as its source is: a part of a source frame can last many frames there.
        let zero = |c: &Clip| (c.start as f64 - c.src_in / c.speed.rate * fps) * c.speed.rate.min(1.0);
        let all: Vec<&Arc<Clip>> = s.clips().map(|(_, c)| c).filter(|c| c.link.is_some() && matches!(c.content, Content::Media { .. }) && p.source_duration(&c.content).is_some() && c.speed.ramp.is_none() && !c.speed.freeze && !c.speed.reverse).collect();
        for (i, a) in all.iter().enumerate() {
            for b in all[i + 1..].iter().filter(|b| b.link == a.link && b.content == a.content && b.speed == a.speed && (!meet || a.start < b.end() && b.start < a.end())) {
                v.push(((zero(a) - zero(b)).abs().round() as i64, a.id, b.id));
            }
        }
    }
    v
}

/// A command that adds, cuts, trims or removes, with a ripple or without, puts no picture out of step with its sound.
fn slipped(c: &Command, before: &Project, after: &Project) -> Vec<String> {
    use Command::*;
    if !matches!(c, AddClip { .. } | AddMediaClip { .. } | CopyClips { .. } | AddTitle { .. } | RemoveClips { .. } | Split { .. } | Trim { .. } | Extract { .. } | Lift { .. } | CloseGap { .. } | CloseAllGaps { .. } | InsertSpace { .. }) {
        return vec![];
    }
    // A ripple at the start of a clip that is to change alone leaves what belongs to it behind: the caller asked for that.
    if matches!(c, Trim { edge: Edge::Start, ripple: true, linked: false, .. }) {
        return vec![];
    }
    let was = apart(before, false);
    // A pair that is cut leaves two pairs that are as far apart as it was. Whole frames may round the other way.
    let mut new: Vec<_> = apart(after, true).into_iter().filter(|r| r.0 > 1 && !was.iter().any(|o| (o.0 - r.0).abs() <= 2)).collect();
    // Two that did not even meet in time belong together only by name.
    let met = apart(before, true);
    let far = |r: &(i64, Id, Id)| was.iter().any(|o| (o.1, o.2) == (r.1, r.2)) && !met.iter().any(|o| (o.1, o.2) == (r.1, r.2));
    if std::env::var("TELL").is_ok() {
        new.iter().filter(|r| far(r)).for_each(|r| println!("{} and {} did not meet before: {} apart now", r.1, r.2, r.0));
    }
    new.retain(|r| !far(r));
    if std::env::var("TELL").is_ok() {
        for (name, p) in [("before", before), ("after", after)] {
            let row = |t: &Track, c: &Clip| format!("{name}: clip {} link {:?} on {} (locked {}, sync {}) {}..{} from {:.3} at {}", c.id, c.link, t.id, t.locked, t.sync, c.start, c.end(), c.src_in, c.speed.rate);
            p.sequences.iter().flat_map(|s| s.clips()).filter(|(_, c)| new.iter().any(|r| [r.1, r.2].contains(&c.id))).for_each(|(t, c)| println!("{}", row(t, c)));
        }
    }
    new.first().map(|r| format!("puts clips {} and {} out of step by {}", r.1, r.2, r.0)).into_iter().collect()
}

/// Rules beyond `faults` that only matter to the person who made the project.
fn check(before: &Project, p: &Project, said: &str) -> Vec<String> {
    // Another camera can end before the clip does.
    let mut v = if said.contains("SwitchAngle") || loose(before, p, said.starts_with("Batch")) { faults(p) } else { problems(p) };
    // One frame cannot get shorter, so such a clip can lie past the end of its source already. It keeps that end when it grows.
    for s in &before.sequences {
        for (_, c) in s.clips().filter(|(_, c)| c.duration == 1 && before.source_duration(&c.content).is_some_and(|t| c.src_in + c.source_span(s.settings.rate) > t + 0.05)) {
            v.retain(|x| !x.starts_with(&format!("clip {} reads", c.id)));
        }
    }
    for s in &p.sequences {
        for (t, c) in s.clips() {
            if let Some(q) = c.parent.filter(|q| s.find_clip(*q).is_none()) {
                v.push(format!("clip {} follows {q}, which is not there", c.id));
            }
            for m in &c.masks {
                if let MaskShape::Matte { clip, .. } = m.shape
                    && (clip == c.id || s.find_clip(clip).is_none())
                {
                    v.push(format!("mask {} of clip {} uses {clip}, which is not there", m.id, c.id));
                }
            }
            if let Some(m) = c.effects.iter().flat_map(|e| &e.masks).find(|m| !c.masks.iter().any(|o| o.id == **m)) {
                v.push(format!("an effect of clip {} names mask {m}, which is not there", c.id));
            }
            let mut at = c.parent;
            for _ in 0..500 {
                at = at.and_then(|q| s.find_clip(q)).and_then(|q| q.1.parent);
            }
            if at.is_some() {
                v.push(format!("the parents of clip {} go round in a circle", c.id));
            }
            if c.link.is_some_and(|l| p.sequences.iter().filter(|o| o.id != s.id).flat_map(|o| o.clips()).any(|o| o.1.link == Some(l))) {
                v.push(format!("clip {} on '{}' is linked to another sequence", c.id, t.name));
            }
        }
    }
    v
}

/// Commands to run, from the environment for long runs.
fn amount(name: &str, default: usize) -> usize {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

#[test]
fn random_commands_of_every_kind() {
    let dir = std::env::temp_dir().join(format!("vv-random-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("random.vvproj");
    let (mut ran, mut worked) = (0, 0);
    let mut faults: std::collections::BTreeMap<String, (usize, String)> = Default::default();
    let first = amount("ROUND", 0);
    for round in first..first + amount("ROUNDS", 40) {
        let mut d = Dice(0x9e37_79b9_7f4a_7c15 ^ (round as u64 + 1).wrapping_mul(0x2545_f491_4f6c_dd1d));
        let mut e = Editor::new(Project::new("Random"));
        let start = e.project().clone();
        for i in 0..5 {
            let m = item(&mut d, i);
            e.apply(Command::AddMedia { item: Box::new(m) }).unwrap();
        }
        let mut states = vec![];
        for step in 0..amount("STEPS", 300) {
            let before = e.project().clone();
            let c = command(&mut d, &before, true);
            let said = format!("{c:?}");
            let kind = said.split([' ', '{']).next().unwrap().to_string();
            let asked = c.clone();
            let mut fault = |what: String| {
                let what = what.split(|c: char| c.is_ascii_digit()).collect::<Vec<_>>().join("#");
                let f = faults.entry(format!("{kind}: {}", what.chars().take(110).collect::<String>())).or_insert((0, String::new()));
                f.0 += 1;
                if f.1.is_empty() || said.len() < f.1.len() {
                    f.1 = format!("round {round} step {step}: {}", said.chars().take(700).collect::<String>());
                }
            };
            ran += 1;
            let r = match catch_unwind(AssertUnwindSafe(|| e.apply(c))) {
                Ok(r) => r,
                Err(x) => {
                    let text = x.downcast_ref::<String>().cloned().or_else(|| x.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
                    fault(format!("panic {text}"));
                    break;
                }
            };
            let after = e.project().clone();
            if r.is_err() {
                assert_eq!(*after, *before, "a refused command changed something");
                continue;
            }
            worked += 1;
            let bad = check(&before, &after, &said);
            if std::env::var("TELL").is_ok() {
                for what in &bad {
                    println!("{said}\n{what}");
                    for id in what.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse::<Id>().ok()).take(1) {
                        [&before, &after].iter().filter_map(|p| p.find_clip(id)).for_each(|(_, _, c)| println!("{}..{} from {} span {} {:?}", c.start, c.end(), c.src_in, c.source_span(Rate::new(30, 1)), c.speed));
                    }
                }
            }
            let mut stop = !bad.is_empty();
            bad.into_iter().chain(reading::check(&before, &after)).chain(slipped(&asked, &before, &after)).for_each(&mut fault);
            if *after != *before {
                states.push((before.clone(), after.clone()));
                e.undo();
                assert_eq!(**e.project(), *before, "undo of {said}");
                e.redo();
                assert_eq!(**e.project(), *after, "redo of {said}");
            }
            if step % 10 == 0 && !stop {
                persist::save(&after, &file).unwrap();
                match persist::load(&file) {
                    Ok(p) if p == *after => {}
                    Ok(_) => {
                        fault("was saved and came back different".into());
                        stop = true;
                    }
                    Err(x) => {
                        fault(format!("cannot be opened again: {}", x.to_string().split(": ").last().unwrap()));
                        stop = true;
                    }
                }
            }
            if stop {
                break;
            }
        }
        // All the way back and all the way forward.
        for (before, _) in states.iter().rev() {
            assert!(e.undo().is_some());
            assert_eq!(**e.project(), **before);
        }
        for (_, after) in &states {
            assert!(e.redo().is_some());
            assert_eq!(**e.project(), **after);
        }
        assert!(states.is_empty() || *start != **e.project());
    }
    std::fs::remove_dir_all(dir).unwrap();
    println!("{ran} commands, {worked} of them worked");
    let list: Vec<String> = faults.iter().map(|(k, (n, x))| format!("{n} x {k}\n      {x}")).collect();
    assert!(list.is_empty(), "{} faults\n{}", list.len(), list.join("\n"));
    assert!(worked * 3 > ran, "most commands should work: {worked} of {ran}");
}
