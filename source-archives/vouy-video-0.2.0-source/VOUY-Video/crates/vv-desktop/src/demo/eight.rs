//! "Eight minutes", the sample film of the design pictures 17 to 30, built again with the commands of today: a title
//! is one clip, every shot is a scene, and every track has its group. 5:02:14 at 24 frames a second, 8 chapters,
//! 26 tracks and 30 stills. The stills of the real film are not kept with the program, so these are drawn.

use serde_json::json;
use vv_core::edit::{ClipPatch, MaskPatch, Target};
use vv_core::model::{Angle, Chapter, Content, MaskShape, Scene, TrackRole};
use vv_core::{Command, Id, Rate, Value};
use vv_engine::Session;

use super::media::{self, Kind, Look, Voice, Want, look};
use super::{Making, said_in};

pub const FPS: f64 = 24.;
/// 5:02:14.
pub const FRAMES: i64 = 302 * 24 + 14;

fn frames(seconds: f64) -> i64 {
    (seconds * FPS).round() as i64
}

/// Chapters with the second each begins at.
pub const CHAPTERS: [(&str, f64); 8] =
    [("Space", 0.), ("Water", 43.6), ("Leaf", 88.4), ("Wing", 126.), ("Stone", 166.), ("Sand", 198.8), ("Night", 229.8), ("Morning", 258.2)];

/// The shots: name of the clip, name of its file, start and length in seconds, and how it is drawn. Each shot is a
/// scene. They lie on two tracks in turn and overlap a little.
pub const SHOTS: [(&str, &str, f64, f64, Look); 30] = [
    ("Dust", "dust-0300", 0., 8.4, look(Kind::Space, 0x050506, 0xf0a030, 0, 3)),
    ("Crossing", "crossing-0307", 6.6, 38., look(Kind::Space, 0x030305, 0, 0x2a5aa8, 6)),
    ("Lake", "lake-0314", 43.6, 14.4, look(Kind::Land, 0x7f9fd0, 0xe8eef6, 0x3a5a7a, 2)),
    ("Sea planet", "sea-0321", 56.8, 10.1, look(Kind::Space, 0x04060c, 0, 0x2f66c0, 9)),
    ("Print waves", "waves-0328", 66.9, 8.5, look(Kind::Water, 0x4a90b8, 0x103858, 0xe8f0f4, 14)),
    ("Villarrica", "villarrica-0335", 74.8, 7.2, look(Kind::Land, 0x9fc0e8, 0xe8f0f8, 0xf4f6fa, 5)),
    ("Delta", "delta-0342", 80.6, 9., look(Kind::Rows, 0x2a6a8a, 0x8ac0b0, 0xd8e8e0, 4)),
    ("Tea", "tea-0349", 88.4, 12.8, look(Kind::Rows, 0x2f6f2a, 0x8fc05a, 0xd8ecc8, 2)),
    ("Tea close", "tea-0356", 101.2, 8., look(Kind::Rows, 0x3f7f3a, 0xa8cc6a, 0xe0f0d0, 6)),
    ("Roraima", "roraima-0363", 108.4, 5., look(Kind::Land, 0xc8d8d8, 0xe8f0ec, 0x4a6a4a, 6)),
    ("Fields", "fields-0370", 113.4, 3.6, look(Kind::Rows, 0x1f4f24, 0x4f8f3a, 0xa8c8a0, 9)),
    ("Flower", "flower-0377", 117., 9.6, look(Kind::Bird, 0x4f8f4a, 0x9fc88a, 0x7a6ad8, 16)),
    ("Wren", "wren-0405", 126., 9.6, look(Kind::Bird, 0x8fb37a, 0xc6dca6, 0x7a5a3a, 12)),
    ("Shrike", "shrike-0447", 135.6, 4., look(Kind::Bird, 0x93b98a, 0xc4dbb0, 0x8a8f96, 4)),
    ("Under", "fish-0433", 139.6, 3.3, look(Kind::Water, 0x2f7f8f, 0x0c2a3a, 0xc8d8d0, 3)),
    ("Otters", "otters-0426", 142.9, 4.7, look(Kind::Water, 0x5f8f6a, 0x1f3a2c, 0x5a4030, 6)),
    ("Osprey", "osprey-0412", 147.6, 4.8, look(Kind::Bird, 0x9fc4e6, 0xc3dbef, 0x4a3b2c, 2)),
    ("Heron", "heron-0419", 152.4, 4.6, look(Kind::Bird, 0x7fa39a, 0xb4cbc2, 0x7d8a96, 6)),
    ("Anhinga", "anhinga-0440", 157., 9.6, look(Kind::Bird, 0x6f9a7a, 0xa8c8a4, 0x1f2326, 10)),
    ("Colosseum", "colosseum-0474", 166., 10.6, look(Kind::Wall, 0xc8a878, 0x2a1e16, 0x8fb8e0, 2)),
    ("Courtyard", "courtyard-0481", 176.6, 7.8, look(Kind::Wall, 0xd8c8a8, 0x3a2e22, 0xa8c8e8, 5)),
    ("Facade", "facade-0495", 184.4, 6., look(Kind::Wall, 0xb89878, 0x1e1812, 0x9fc0e4, 8)),
    ("Tower", "tower-0488", 190.4, 9.2, look(Kind::Wall, 0xa89888, 0x2a2622, 0x7fa8d8, 11)),
    ("Dry valley", "vale-0454", 198.8, 10., look(Kind::Land, 0xc0d4ea, 0xf4e4c4, 0xb88850, 13)),
    ("The dune", "dune-0461", 208.8, 10.6, look(Kind::Dune, 0x6f9fd8, 0xf0c8a0, 0xe0702a, 3)),
    ("Spices", "spices-0468", 219.4, 10.4, look(Kind::Heaps, 0xd9a11e, 0xb8321e, 0xe07a1a, 2)),
    ("Sunset", "sunset-0502", 229.8, 8.2, look(Kind::Land, 0x2a3060, 0xf08a4a, 0x1a1a2a, 7)),
    ("City", "city-0509", 241.4, 11.2, look(Kind::City, 0x101830, 0x3a2a4a, 0xf0c060, 3)),
    ("Tunnel", "tunnel-0516", 252.6, 6.8, look(Kind::City, 0x04060c, 0x0a1020, 0x60a0f0, 8)),
    ("Night earth", "earth-0523", 258.2, 26.8, look(Kind::Space, 0x020204, 0, 0x1a2a4a, 11)),
];

/// The other three cameras on the dune, for the film of picture 26: name and how each is drawn.
const CAMERAS: [(&str, &str, Look); 3] = [
    ("Ridge", "dune-0462", look(Kind::Dune, 0x78a8dc, 0xf2ccaa, 0xd8642a, 8)),
    ("Walkers", "dune-0463", look(Kind::Dune, 0x6898d0, 0xeec4a0, 0xe87a30, 12)),
    ("Sand", "dune-0464", look(Kind::Dune, 0xa8b8c8, 0xe0d0c0, 0xc85a26, 17)),
];

/// What is said: start and length in seconds, and the line.
pub const LINES: [(f64, f64, &str); 37] = [
    (2.7, 3.7, "Eight minutes ago, this light was somewhere else."),
    (9.0, 7.0, "It left the surface of a star, and crossed a hundred and fifty million kilometres of almost nothing."),
    (18.6, 1.8, "Nothing to touch."),
    (21.0, 1.8, "Nothing to warm."),
    (24.9, 3.8, "And then, by chance, there was a planet in the way."),
    (49.4, 2.8, "The first thing it finds is water."),
    (53.0, 4.4, "Most of this world is covered in it, and water is dark."),
    (58.4, 3.3, "It keeps nearly all the light it is given."),
    (62.0, 2.1, "That light becomes heat."),
    (64.5, 2.3, "The heat becomes wind."),
    (67.5, 2.6, "The wind becomes waves."),
    (76.0, 5.2, "And rivers carry the mountains, one grain at a time, down to the sea."),
    (94.2, 2.6, "Then it finds something green."),
    (97.6, 3.3, "A leaf is a small machine that eats light."),
    (102.2, 3.8, "It takes air and water, and builds sugar."),
    (106.2, 3.2, "And from sugar, almost everything else."),
    (109.8, 1.7, "Every forest."),
    (114.1, 1.7, "Every field."),
    (118.4, 3.5, "Every flower that turns its face to be seen."),
    (131.6, 4.3, "Almost everything that moves, moves on borrowed light."),
    (140.1, 2.5, "The fish that ate the weed."),
    (143.7, 2.4, "The otter that ate the fish."),
    (148.4, 2.4, "The bird that ate the fish."),
    (159.0, 4.1, "And the one that opens its wings, simply to be warm."),
    (172.0, 2.2, "We learned to build with it."),
    (177.4, 2.1, "We cut windows for it."),
    (185.4, 3.0, "We raised walls to hold its shadow."),
    (191.4, 5.6, "For thousands of years we have been drawing with light, and calling it architecture."),
    (204.6, 3.0, "Some places get more than they can keep."),
    (209.8, 2.4, "There, light is a weight."),
    (212.6, 3.9, "You carry it on your shoulders, up a hill that moves."),
    (220.4, 5.3, "And at the bottom, someone has turned it into colour, and is selling it by the gram."),
    (231.2, 3.4, "Then the planet turns, and the light is gone."),
    (243.0, 2.1, "So we made our own."),
    (260.0, 4.8, "From far away, it looks as if the ground is remembering the sun."),
    (269.6, 2.3, "Somewhere, it is morning."),
    (274.0, 4.4, "And eight minutes from here, more light is already on its way."),
];

/// The music: name, start and length in seconds.
const MUSIC: [(&str, f64, f64); 8] = [
    ("Surface of a star", 7.2, 11.),
    ("A planet in the way", 25.6, 64.),
    ("Leaf", 87., 42.),
    ("Wing", 126.4, 42.5),
    ("Stone", 165.6, 36.),
    ("Sand", 198.6, 31.4),
    ("Made light", 242.4, 24.),
    ("Morning", 262.6, 40.),
];

/// The looks of the chapters: start and length in seconds, warmth and saturation.
const LOOKS: [(f64, f64, f64, f64); 8] =
    [(0., 43.7, -10., -6.), (43.7, 45.3, -14., 4.), (89., 37.3, -2., 10.), (126.3, 40., 6., 4.), (166.3, 32.9, 8., -4.), (199.2, 30.6, 14., 8.), (229.8, 29., -8., 2.), (258.8, 26.2, -4., 0.)];

/// The cards that name a chapter, 3.7 seconds each: chapter and start.
const CARDS: [(&str, f64); 6] = [("Water", 44.8), ("Leaf", 89.8), ("Wing", 127.2), ("Stone", 167.2), ("Sand", 200.), ("Night", 237.9)];

/// Sounds of the built-in library: the air of each chapter, and what is heard when a card comes.
const AIR: [&str; 8] = ["sound/room-tone", "sound/sea", "sound/forest", "sound/forest", "sound/room-tone", "sound/wind", "sound/city", "sound/room-tone"];
const HITS: [&str; 2] = ["sound/boom-distant", "sound/impact-deep-soft"];

pub fn build(session: &Session, cameras: bool) -> Result<(), String> {
    let rate = Rate::new(24, 1);
    // A clip of several cameras is as long as its files, so with cameras the dune is a film and not a still.
    let shot = |s: &(&str, &str, f64, f64, Look)| match cameras && s.0 == "The dune" {
        true => (format!("{}.mov", s.1), Want::Film { look: s.4, seconds: 12., rate, size: (480, 270) }),
        false => (format!("{}.png", s.1), Want::Still { look: s.4, size: (960, 540) }),
    };
    let mut wants: Vec<(String, Want)> = SHOTS.iter().map(shot).collect();
    for (i, line) in LINES.iter().enumerate() {
        wants.push((format!("voice-{:04}.wav", 601 + i), Want::Sound { voice: Voice::Speech, seconds: line.1.max(said_in(line.2)) + 0.2, seed: 80 + i as u32 }));
    }
    for (i, cue) in MUSIC.iter().enumerate() {
        wants.push((format!("music-{:04}.wav", 701 + i), Want::Sound { voice: Voice::Music, seconds: cue.2 + 1., seed: 21 + i as u32 }));
    }
    if cameras {
        wants.extend(CAMERAS.iter().map(|c| (format!("{}.mov", c.1), Want::Film { look: c.2, seconds: 12., rate, size: (480, 270) })));
    }
    let mut library: Vec<&str> = AIR.into_iter().chain(HITS).collect();
    library.sort();
    library.dedup();
    wants.extend(library.iter().map(|id| (String::new(), Want::Library(id))));
    let files = media::make(&media::folder().join("eight-minutes"), &wants)?;
    let stems: Vec<String> = files[files.len() - library.len()..].iter().map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()).collect();
    let sound_file = |m: &Making, id: &str| m.file(&stems[library.iter().position(|l| *l == id).unwrap_or(0)]);

    let mut m = Making::new(session, "Eight minutes", (1920, 1080), Rate::new(24, 1), &files)?;
    let chapter = |start: f64| CHAPTERS.iter().rposition(|c| c.1 <= start).unwrap_or(0);
    m.run(Command::SetScenes {
        sequence: m.s.sequence,
        chapters: CHAPTERS.iter().enumerate().map(|(i, c)| Chapter { id: 1 + i as Id, name: c.0.into() }).collect(),
        scenes: SHOTS
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let end = SHOTS.get(i + 1).map_or(FRAMES, |next| frames(next.2));
                Scene { id: 100 + i as Id, name: s.0.into(), start: frames(s.2), duration: end - frames(s.2), chapter: Some(1 + chapter(s.2) as Id), note: String::new() }
            })
            .collect(),
    })?;

    // Pictures, from the lowest track up.
    for name in ["Pictures 8", "Pictures 7", "Pictures 6", "Pictures 5", "Archive", "Second camera"] {
        m.lane(TrackRole::Picture, name)?;
    }
    let shots = [m.lane(TrackRole::Picture, "Shots B")?, m.lane(TrackRole::Picture, "Shots A")?];
    let mut clips = std::collections::HashMap::new();
    for (i, (name, file, start, long, _)) in SHOTS.into_iter().enumerate() {
        // The lists show a still by the name of its file.
        let still = m.name(file, file)?;
        let id = m.place(shots[(i + 1) % 2], still, name, frames(start), frames(long), 0.)?;
        // A still moves a little towards the viewer.
        for (frame, scale) in [(0, 100.), (frames(long) - 1, if name == "Courtyard" { 108. } else { 105. })] {
            m.run(Command::SetKey { clip: id, path: "transform.scale".into(), frame, value: Value::Num(scale), ease: None })?;
        }
        clips.insert(name, id);
    }

    // The settings that pictures 23 to 25 look at.
    // The masks say where an effect works. They do not cut the picture.
    let bird = MaskPatch { name: Some("Bird".into()), cuts_layer: Some(false), ..Default::default() };
    let bird = m.run(Command::AddMask { clip: clips["Osprey"], shape: MaskShape::Ellipse, params: crate::script::params(json!({"center": [0.52, 0.46], "size": [0.3, 0.62], "feather": 24})), patch: bird })?;
    // Bird is tracked for 89 frames, and the rest is still to do.
    for (frame, x, y) in [(0, 0.505, 0.468), (40, 0.52, 0.46), (88, 0.533, 0.452)] {
        m.run(Command::SetKey { clip: clips["Osprey"], path: format!("mask.{}.center", bird[0]), frame, value: Value::from([x, y]), ease: None })?;
    }
    let branch = MaskPatch { name: Some("Branch".into()), cuts_layer: Some(false), ..Default::default() };
    m.run(Command::AddMask { clip: clips["Osprey"], shape: MaskShape::Rectangle, params: crate::script::params(json!({"center": [0.5, 0.8], "size": [0.9, 0.08], "feather": 12})), patch: branch })?;
    let yard = clips["Courtyard"];
    m.run(Command::AddEffect { target: Target::Clip { id: yard }, kind: "color".into(), params: crate::script::params(json!({"exposure": 0.3, "contrast": 12, "temperature": 8})), index: None })?;
    m.run(Command::AddEffect { target: Target::Clip { id: yard }, kind: "glow".into(), params: crate::script::params(json!({"radius": 30, "intensity": 0.6})), index: None })?;
    m.run(Command::AddEffect { target: Target::Clip { id: yard }, kind: "vignette".into(), params: crate::script::params(json!({"amount": 30})), index: None })?;
    m.run(Command::AddEffect { target: Target::Clip { id: clips["Colosseum"] }, kind: "color".into(), params: crate::script::params(json!({"exposure": 0.2, "temperature": 12, "saturation": 8})), index: None })?;

    if cameras {
        let mut angles = vec![Angle { name: "Wide".into(), media: m.file("dune-0461")?, offset: 0., sure: None }];
        for ((name, file, _), later) in CAMERAS.into_iter().zip([3., -1., 0.]) {
            angles.push(Angle { name: name.into(), media: m.name(file, file)?, offset: -later / FPS, sure: None });
        }
        let made = m.run(Command::AddMulticam { name: "The dune".into(), angles, audio_angle: Some(0) })?;
        let multicam = *made.first().ok_or("The cameras made nothing.")?;
        let patch = ClipPatch { content: Some(Content::Multicam { multicam, angle: 0 }), ..Default::default() };
        m.run(Command::UpdateClips { ids: vec![clips["The dune"]], patch: Box::new(patch) })?;
    }

    let looks = [m.lane(TrackRole::Look, "Out of focus")?, m.lane(TrackRole::Look, "Chapter looks")?, m.lane(TrackRole::Look, "Film look")?];
    // The shot under a card goes out of focus while the card is there.
    for (name, start) in CARDS {
        let long = frames(3.7);
        let soft = m.grade(looks[0], frames(start), long, &format!("{name}, out of focus"), 0., 0.)?;
        let radius = json!({"radius": {"keys": [{"t": 0, "v": 0}, {"t": 14, "v": 26}, {"t": long - 14, "v": 26}, {"t": long - 1, "v": 0}]}});
        m.run(Command::AddEffect { target: Target::Clip { id: soft }, kind: "gaussian_blur".into(), params: crate::script::params(radius), index: None })?;
    }
    for (i, (start, long, warmth, saturation)) in LOOKS.into_iter().enumerate() {
        m.grade(looks[1], frames(start), frames(long).min(FRAMES - frames(start)), &format!("{} look", CHAPTERS[i].0), warmth, saturation)?;
    }
    let film = m.grade(looks[2], 0, FRAMES, "Film look", 3., -5.)?;
    m.run(Command::AddEffect { target: Target::Clip { id: film }, kind: "film_grain".into(), params: crate::script::params(json!({"amount": 12})), index: None })?;
    for (name, y) in [("Bar above", -474), ("Bar below", 474)] {
        let track = m.lane(TrackRole::Look, name)?;
        m.draw(track, 0, FRAMES, "rectangle", name, json!({"size": [1920, 132], "color": "#000000"}), json!({"position": [0, y]}))?;
    }

    let titles: Vec<Id> = ["Chapter cards", "Title", "Second line", "Distance", "Last card", "Credits"].into_iter().map(|n| m.lane(TrackRole::Title, n)).collect::<Result<_, _>>()?;
    for (name, start) in CARDS {
        let long = frames(3.7);
        let word = json!({"text": name, "font": "Geist", "weight": 600, "size": 190, "tracking": 120});
        let light = json!({"size": {"keys": [{"t": 4, "v": [0, 2]}, {"t": 30, "v": [620, 2]}]}, "color": "#ffffffd0"});
        let made = m.title(titles[0], frames(start), long, name, vec![("rectangle", &format!("{name}, line of light"), light, json!({"position": [0, 130]})), ("title", name, word, json!({}))])?;
        // The card comes up, grows a little and goes.
        let card = made[0];
        for (path, keys) in [
            ("transform.position", vec![(0, Value::Vec(vec![0., 28.])), (34, Value::Vec(vec![0., 0.]))]),
            ("transform.scale", vec![(0, Value::Num(100.)), (long - 1, Value::Num(104.))]),
            ("transform.opacity", vec![(0, Value::Num(0.)), (16, Value::Num(100.)), (long - 12, Value::Num(100.)), (long - 1, Value::Num(0.))]),
        ] {
            for (frame, value) in keys {
                m.run(Command::SetKey { clip: card, path: path.into(), frame, value, ease: None })?;
            }
        }
    }
    let large = |text: &str, size: u32, weight: u32| json!({"text": text, "font": "Geist", "weight": weight, "size": size, "tracking": 160});
    m.title(titles[1], frames(34.9), frames(6.9), "Eight minutes", vec![("title", "Eight minutes", large("EIGHT MINUTES", 150, 700), json!({}))])?;
    m.title(titles[2], frames(36.6), frames(5.2), "A film about light", vec![("title", "A film about light", large("A film about light", 44, 400), json!({"position": [0, 130]}))])?;
    let fact = "Light from the Sun takes 8 minutes and 19 seconds to reach the Earth.";
    m.title(titles[3], frames(10.4), frames(7.8), "Distance", vec![("title", "Distance", json!({"text": fact, "font": "Geist", "weight": 400, "size": 38}), json!({"position": [0, 330]}))])?;
    m.title(titles[4], frames(285.6), frames(4.4), "Last card", vec![("title", "Last card", large("EIGHT MINUTES", 110, 700), json!({}))])?;
    let credits = "Pictures, voice and music\nDrawn and made by the program for this film\n\nTypeface\nGeist, SIL Open Font License\n\nMade with\nV-O-U-Y VIDEO";
    m.title(titles[5], frames(290.4), frames(11.2), "Credits", vec![("title", "Credits", json!({"text": credits, "font": "Geist", "weight": 400, "size": 40}), json!({}))])?;

    let said: Vec<(i64, i64, &str)> = LINES.iter().map(|(start, long, text)| (frames(*start), frames(*long), *text)).collect();
    m.captions("English", &said, json!({}))?;

    let voice = m.lane(TrackRole::Voice, "Narration")?;
    for (i, (start, long, text)) in said.iter().enumerate() {
        let file = m.name(&format!("voice-{:04}", 601 + i), text)?;
        m.place(voice, file, text, *start, *long, 0.)?;
    }
    let music = [m.lane(TrackRole::Music, "Music")?, m.lane(TrackRole::Music, "Music 2")?];
    for (i, (name, start, long)) in MUSIC.into_iter().enumerate() {
        let file = m.name(&format!("music-{:04}", 701 + i), name)?;
        m.place(music[i % 2], file, name, frames(start), frames(long).min(FRAMES - frames(start)), 0.)?;
    }
    let sound = [m.lane(TrackRole::Sound, "Ambience")?, m.lane(TrackRole::Sound, "Ambience 2")?, m.lane(TrackRole::Sound, "Hits")?];
    for (i, (name, start)) in CHAPTERS.into_iter().enumerate() {
        let file = sound_file(&m, AIR[i])?;
        let long = m.s.project.media(file).map_or(4., |f| f.info.duration);
        let end = CHAPTERS.get(i + 1).map_or(FRAMES, |c| frames(c.1));
        let (mut at, step) = (frames(start), frames(long).max(24));
        while at < end {
            m.place(sound[i % 2], file, &format!("{name}, air"), at, step.min(end - at), 0.)?;
            at += step;
        }
    }
    for (i, (name, start)) in CARDS.into_iter().enumerate() {
        let file = sound_file(&m, HITS[i % 2])?;
        let long = m.s.project.media(file).map_or(2., |f| f.info.duration);
        m.place(sound[2], file, &format!("{name}, hit"), frames(start), frames(long).clamp(12, 96), 0.)?;
    }
    m.tidy()?;
    m.finish(session, "Build Eight minutes")
}
