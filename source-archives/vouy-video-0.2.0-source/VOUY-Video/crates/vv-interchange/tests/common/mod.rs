#![allow(dead_code)]

use std::path::Path;
use std::sync::Arc;
use vv_core::*;
use vv_interchange::{Format, Report, export, import};

pub const RATES: [Rate; 6] = [Rate::new(24000, 1001), Rate::new(24, 1), Rate::new(25, 1), Rate::new(30000, 1001), Rate::new(60000, 1001), Rate::new(60, 1)];

pub fn media(p: &mut Project, path: &str, kind: MediaKind, seconds: f64, rate: Rate, size: (u32, u32), sound: bool) -> Id {
    let id = p.new_id();
    let info = MediaInfo {
        duration: seconds,
        width: size.0,
        height: size.1,
        rate,
        has_video: kind != MediaKind::Audio,
        has_audio: sound,
        channels: if sound { 2 } else { 0 },
        sample_rate: if sound { 48000 } else { 0 },
        ..MediaInfo::default()
    };
    let name = path.rsplit('/').next().unwrap().to_string();
    p.media.push(Arc::new(MediaItem {
        id,
        name,
        path: path.into(),
        kind,
        info,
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
    }));
    id
}

pub fn clip(p: &mut Project, name: &str, content: Content, start: i64, duration: i64, src_in: f64) -> Clip {
    let id = p.new_id();
    let mut c = Clip::new(id, name, content, start, duration);
    c.src_in = src_in;
    c
}

pub fn track(p: &mut Project, kind: TrackKind, name: &str, clips: Vec<Clip>) -> Track {
    let id = p.new_id();
    let mut t = Track::new(id, kind, name);
    t.clips = clips.into_iter().map(Arc::new).collect();
    t
}

pub fn transition(p: &mut Project, kind: &str, left: Option<Id>, right: Option<Id>, duration: i64, align: Align) -> Transition {
    let id = p.new_id();
    Transition { id, kind: kind.into(), left, right, duration, align, ease: Ease::Linear, params: ParamMap::new() }
}

pub fn marker(p: &mut Project, frame: i64, duration: i64, name: &str, note: &str, color: u8) -> Marker {
    Marker { id: p.new_id(), frame, duration, name: name.into(), note: note.into(), color }
}

pub fn keys(list: &[(i64, Value, Ease)]) -> Param {
    let mut q = Param::from(list[0].1.clone());
    for (t, v, e) in list {
        q.set_key(*t, v.clone(), Some(*e));
    }
    q
}

/// A plain cut: three linked shots, music, a dissolve, a gap and markers. Everything every format can hold.
pub fn simple(rate: Rate) -> Project {
    let mut p = Project::with_settings("Simple", SequenceSettings { rate, ..SequenceSettings::default() });
    let a = media(&mut p, "/footage/Day 1/A & B <1>.mov", MediaKind::Video, 120.0, rate, (1920, 1080), true);
    let b = media(&mut p, "/footage/Day 1/B cam é.mov", MediaKind::Video, 90.0, rate, (1920, 1080), true);
    let m = media(&mut p, "/music/Theme.wav", MediaKind::Audio, 200.0, rate, (0, 0), true);
    let (mut v, mut s) = (vec![], vec![]);
    for (media, name, start, dur, from) in [(a, "Shot 1", 0, 100, 48), (b, "Shot 2", 100, 77, 300), (a, "Shot 3", 200, 61, 1001)] {
        let link = p.new_id();
        for list in [&mut v, &mut s] {
            let mut c = clip(&mut p, name, Content::Media { media }, start, dur, rate.seconds(from));
            c.link = Some(link);
            list.push(c);
        }
    }
    let music = clip(&mut p, "Theme", Content::Media { media: m }, 10, 240, rate.seconds(12));
    let x = transition(&mut p, "cross_dissolve", Some(v[0].id), Some(v[1].id), 24, Align::Center);
    let mut v1 = track(&mut p, TrackKind::Video, "V1", v);
    v1.transitions.push(x);
    let (a1, a2) = (track(&mut p, TrackKind::Audio, "A1", s), track(&mut p, TrackKind::Audio, "A2", vec![music]));
    let markers = vec![marker(&mut p, 30, 0, "Beat", "", 1), marker(&mut p, 150, 0, "Fix the colour", "", 4)];
    let q = Arc::make_mut(&mut p.sequences[0]);
    q.tracks = vec![Arc::new(v1), Arc::new(a1), Arc::new(a2)];
    q.markers = markers;
    check(&p);
    p
}

/// Uses nearly every feature of the model.
pub fn rich(rate: Rate) -> Project {
    let mut p = simple(rate);
    p.name = "Rich".into();
    p.notes = "Notes with \"quotes\" & <tags>".into();
    let fps = rate.fps();
    let sec = |f: i64| rate.seconds(f);
    let (a, b) = (p.media[0].id, p.media[1].id);
    let film = media(&mut p, "/footage/film 24.mov", MediaKind::Video, 60.0, Rate::new(24000, 1001), (3840, 2160), false);
    let photo = media(&mut p, "/footage/photo.png", MediaKind::Image, 0.0, rate, (4000, 3000), false);
    let cam = media(&mut p, "/footage/cam 2.mov", MediaKind::Video, 80.0, rate, (1920, 1080), true);
    let bin = p.new_id();
    p.bins.push(Bin { id: bin, name: "Day 1".into(), parent: None });
    {
        let m = Arc::make_mut(&mut p.media[0]);
        (m.bin, m.rating, m.label) = (Some(bin), 4, 3);
        m.tags = vec!["tc=01:00:00:00".into(), "interview".into()];
        m.transcript = Some(Arc::new(Transcript {
            language: "en".into(),
            words: vec![Word { text: "Hello".into(), start: 0.1, end: 0.4, confidence: 0.9, speaker: "Ana".into() }],
            engine: "test".into(),
        }));
    }
    let mc = p.new_id();
    p.multicams.push(Arc::new(Multicam {
        id: mc,
        name: "Stage".into(),
        angles: vec![Angle { name: "Wide".into(), media: b, offset: sec(10), sure: None }, Angle { name: "Close".into(), media: cam, offset: sec(25), sure: None }],
        audio_angle: Some(0),
    }));
    // A nested sequence with its own clips.
    let inner_clip = clip(&mut p, "Inside", Content::Media { media: b }, 0, 150, sec(60));
    let inner_id = p.new_id();
    let t = track(&mut p, TrackKind::Video, "V1", vec![inner_clip]);
    let inner = Sequence {
        id: inner_id,
        name: "Nested".into(),
        settings: SequenceSettings { rate, ..SequenceSettings::default() },
        tracks: vec![Arc::new(t)],
        markers: vec![],
        mark_in: None,
        mark_out: None,
        master: ChannelStrip::default(),
        chapters: vec![],
        scenes: vec![],
        title: false,
        notes: vec![],
        main: None,
    };
    p.sequences.push(Arc::new(inner));

    let effect = |p: &mut Project, kind: &str| Effect { id: p.new_id(), kind: kind.into(), enabled: true, params: ParamMap::new(), masks: vec![] };
    // Main track: more shots after the simple ones.
    let mut slow = clip(&mut p, "Slow", Content::Media { media: a }, 300, 100, sec(500));
    slow.speed.rate = 0.5;
    let mut back = clip(&mut p, "Backwards", Content::Media { media: a }, 400, 60, sec(700));
    back.speed = Speed { rate: 2.0, reverse: true, ..Speed::default() };
    let mut freeze = clip(&mut p, "Freeze", Content::Media { media: b }, 460, 40, sec(200));
    freeze.speed.freeze = true;
    let mut ramp = clip(&mut p, "Ramp", Content::Media { media: a }, 500, 120, sec(900));
    ramp.speed.ramp = Some(keys(&[(0, 1.0.into(), Ease::EaseInOut), (40, 3.0.into(), Ease::Hold), (80, 0.5.into(), Ease::Linear)]));
    let nested = clip(&mut p, "Nest", Content::Sequence { sequence: inner_id }, 620, 90, sec(20));
    let mut multi = clip(&mut p, "Multi", Content::Multicam { multicam: mc, angle: 1 }, 710, 80, sec(100));
    multi.effects.push(effect(&mut p, "glow"));
    let still = clip(&mut p, "Photo", Content::Media { media: photo }, 790, 50, 0.0);
    let solid = clip(&mut p, "Card", Content::Generator { kind: "solid".into() }, 840, 30, 0.0);
    let ids: Vec<Id> = [&slow, &back, &still, &solid].iter().map(|c| c.id).collect();
    let xs = vec![
        transition(&mut p, "whip", Some(ids[0]), Some(ids[1]), 10, Align::Start),
        transition(&mut p, "cross_dissolve", None, Some(ids[0]), 12, Align::Center),
        transition(&mut p, "cross_dissolve", Some(ids[3]), None, 15, Align::Center),
    ];

    // Second track: a moving picture in picture, a title and a mixed rate shot.
    let mut pip = clip(&mut p, "PiP", Content::Media { media: cam }, 20, 80, sec(40));
    pip.transform.insert("position".into(), keys(&[(0, [-400.0, 120.0].into(), Ease::Linear), (40, [400.0, -90.0].into(), Ease::Linear)]));
    pip.transform.insert("scale".into(), Param::from([50.0, 50.0]));
    pip.transform.insert("rotation".into(), Param::from(12.0));
    pip.transform.insert("opacity".into(), keys(&[(0, 0.0.into(), Ease::EaseInOut), (20, 80.0.into(), Ease::Linear)]));
    pip.transform.insert("crop_left".into(), Param::from(10.0));
    pip.blend = Blend::Screen;
    pip.effects.push(effect(&mut p, "gaussian_blur"));
    let mask = Mask {
        id: p.new_id(),
        name: "Oval".into(),
        shape: MaskShape::Ellipse,
        mode: MaskMode::Add,
        invert: false,
        enabled: true,
        cuts_layer: true,
        params: ParamMap::new(),
        sure: vec![],
    };
    pip.masks.push(mask);
    pip.note = "Shows the product".into();
    pip.label = 5;
    let mut film = clip(&mut p, "Film", Content::Media { media: film }, 120, 60, Rate::new(24000, 1001).seconds(240));
    film.enabled = false;
    let mut title = clip(&mut p, "Heading", Content::Generator { kind: "title".into() }, 200, 90, 0.0);
    title.params.insert("text".into(), Param::from("Hello & <welcome>\nSecond line"));
    title.params.insert("size".into(), Param::from(96.0));
    title.params.insert("color".into(), Param::from("#ffcc00"));
    title.params.insert("weight".into(), Param::from(700.0));
    title.params.insert("anim_in".into(), Param::from("rise"));
    title.transform.insert("position".into(), Param::from([0.0, 300.0]));
    let mut expr = Param::from(0.0);
    expr.expr = Some("wiggle(2, 10)".into());
    title.transform.insert("rotation".into(), expr);
    let adjust = clip(&mut p, "Grade", Content::Adjustment, 300, 60, 0.0);

    let lines = [(0, 45, "Hello there"), (45, 60, "This is VOUY, isn't it?"), (130, 50, "Two\nlines")];
    let caps = lines
        .iter()
        .map(|(s, d, t)| {
            let mut c = clip(&mut p, &t.replace('\n', " "), Content::Caption { words: vv_core::captions::fit_words(t, sec(*d)) }, *s, *d, 0.0);
            c.params.insert("text".into(), Param::from(*t));
            c
        })
        .collect();

    let mut v2 = track(&mut p, TrackKind::Video, "Overlays", vec![pip, film, title, adjust]);
    v2.height = 90.0;
    let mut subs = track(&mut p, TrackKind::Caption, "English", caps);
    subs.style.insert("size".into(), Param::from(60.0));

    let q = Arc::make_mut(&mut p.sequences[0]);
    {
        let v1 = Arc::make_mut(&mut q.tracks[0]);
        v1.clips.extend([slow, back, freeze, ramp, nested, multi, still, solid].into_iter().map(Arc::new));
        v1.transitions.extend(xs);
        let a1 = Arc::make_mut(&mut q.tracks[1]);
        let c = Arc::make_mut(&mut a1.clips[0]);
        c.audio.params.insert("volume".into(), Param::from(-6.0));
        c.audio.params.insert("fade_in".into(), Param::from(10.0));
        let a2 = Arc::make_mut(&mut q.tracks[2]);
        a2.channel.params.insert("volume".into(), Param::from(-3.0));
        let c = Arc::make_mut(&mut a2.clips[0]);
        c.audio.params.insert("volume".into(), keys(&[(0, (-30.0).into(), Ease::Linear), (60, 0.0.into(), Ease::Linear)]));
        c.audio.params.insert("fade_out".into(), Param::from(30.0));
        c.audio.params.insert("pan".into(), Param::from(-0.5));
    }
    q.tracks.insert(1, Arc::new(v2));
    q.tracks.insert(2, Arc::new(subs));
    q.mark_in = Some(5);
    q.markers[0].note = "On the downbeat".into();
    q.markers[1].duration = 12;
    let _ = fps;
    check(&p);
    p
}

pub fn check(p: &Project) {
    let faults = query::problems(p);
    assert!(faults.is_empty(), "{}: {faults:?}", p.name);
}

/// Exports, prints the report and reads the text back.
pub fn trip(format: Format, p: &Project) -> (String, Report, Project, Report) {
    let (text, out) = export(format, p, p.active_sequence).unwrap_or_else(|e| panic!("{format:?}: {e}"));
    let (q, back) = import(&text, Path::new("/nowhere/timeline.x")).unwrap_or_else(|e| panic!("{format:?}: {e}\n{}", &text[..text.len().min(3000)]));
    check(&q);
    (text, out, q, back)
}

pub fn seq(p: &Project) -> &Sequence {
    p.active()
}

pub fn path_of<'a>(p: &'a Project, c: &Clip) -> &'a str {
    match &c.content {
        Content::Media { media } => p.media(*media).map(|m| m.path.as_str()).unwrap_or("?"),
        _ => "",
    }
}

/// Name, place, length and first source frame of every clip on the tracks of one kind.
pub fn rows(p: &Project, kind: TrackKind) -> Vec<(String, i64, i64, i64, String)> {
    let s = seq(p);
    let rate = s.settings.rate;
    s.tracks_of(kind).flat_map(|t| t.clips.iter().map(|c| (c.name.clone(), c.start, c.duration, rate.frames(c.src_in), path_of(p, c).to_string()))).collect()
}

/// Which picture each sound clip is linked to, by start frame.
pub fn links(p: &Project) -> Vec<(i64, i64)> {
    let s = seq(p);
    let mut v = vec![];
    for (_, a) in s.clips().filter(|(t, _)| t.kind == TrackKind::Audio) {
        for (_, c) in s.clips().filter(|(t, c)| t.kind == TrackKind::Video && c.link.is_some() && c.link == a.link) {
            v.push((c.start, a.start));
        }
    }
    v
}

pub fn find<'a>(p: &'a Project, name: &str) -> &'a Clip {
    seq(p).clips().find(|(_, c)| c.name == name).map(|(_, c)| &**c).unwrap_or_else(|| panic!("no clip named {name}"))
}

pub fn any(list: &[String], what: &str) -> bool {
    list.iter().any(|l| l.contains(what))
}
