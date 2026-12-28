//! The small films of the demo: the one of version 0.1.0, and a film that is taller than wide.

use std::f32::consts::TAU;
use std::path::{Path, PathBuf};

use serde_json::json;
use vv_core::edit::{CaptionLine, ClipPatch, Edge, MediaPatch, Placement};
use vv_core::model::{MediaKind, TrackKind, TrackRole};
use vv_core::{Command, Id, ParamMap, Rate, Value};
use vv_engine::Session;

use super::media::{self, Kind, Voice, Want, look};
use super::{Making, said_in};
use crate::script::{Script, begin};

/// The film of version 0.1.0, from drawn pictures or from the media of a folder.
pub fn harbour(session: &Session, footage: Option<&Path>, scratch: &Path) -> Result<(), String> {
    begin(session, "Harbour film", 1920, 1080, Rate::new(24, 1));
    let files = match footage {
        Some(f) => files_in(f),
        None => make_files(&scratch.join("demo-media")).map_err(|e| format!("The demo files could not be written: {e}"))?,
    };
    let out = session.import("user", &files, None);
    if out.added.is_empty() {
        return Err(out.failed.first().map_or("The folder has no media in it.".into(), |f| f.1.clone()));
    }
    edit(session)
}

fn files_in(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    let mut open = vec![dir.to_path_buf()];
    while let Some(d) = open.pop() {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            let known = p.extension().and_then(|e| e.to_str()).is_some_and(|e| ["mp4", "mov", "jpg", "png", "wav", "mp3"].contains(&e.to_lowercase().as_str()));
            if p.is_dir() {
                open.push(p);
            } else if known {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

fn edit(session: &Session) -> Result<(), String> {
    let project = session.project();
    let of = |kind: MediaKind| project.media.iter().filter(move |m| m.kind == kind);
    let mut pictures: Vec<_> = of(MediaKind::Video).chain(of(MediaKind::Image)).map(|m| (m.id, m.info.duration, m.kind)).collect();
    let sounds: Vec<Id> = of(MediaKind::Audio).map(|m| m.id).collect();
    pictures.truncate(24);
    if pictures.is_empty() {
        return Err("The demo needs a folder with at least one film or photo.".into());
    }
    let mut s = Script::new(&project);

    let bin = |s: &mut Script, name: &str, ids: Vec<Id>| -> Result<(), String> {
        if ids.is_empty() {
            return Ok(());
        }
        let b = s.run(Command::AddBin { name: name.into(), parent: None })?[0];
        for id in ids {
            s.run(Command::UpdateMedia { id, patch: Box::new(MediaPatch { bin: Some(b), ..Default::default() }) })?;
        }
        Ok(())
    };
    bin(&mut s, "Stills", of(MediaKind::Image).map(|m| m.id).collect())?;
    bin(&mut s, "Sound", sounds.clone())?;

    let (v1, a1) = (s.track(TrackKind::Video, 0)?, s.track(TrackKind::Audio, 0)?);
    let lengths = [96, 61, 120, 48, 83, 140, 72, 55, 110, 67];
    let mut at = 0;
    let mut cuts: Vec<Id> = vec![];
    for (i, (id, seconds, kind)) in pictures.iter().cycle().take(10).enumerate() {
        let want = lengths[i];
        let room = if *kind == MediaKind::Image { 20. } else { *seconds };
        let from = if room > 8. && *kind != MediaKind::Image { 1.5 + i as f64 * 0.4 } else { 0. };
        let long = want.min(((room - from) * 24.) as i64 - 2).max(12);
        let made = s.run(Command::AddMediaClip {
            media: *id,
            video_track: Some(v1),
            audio_track: Some(a1),
            start: at,
            src_in: from,
            src_out: Some(from + long as f64 / 24.),
            placement: Placement::Overwrite,
        })?;
        cuts.push(made[0]);
        at += long;
    }
    for (i, kind) in [(1, "cross_dissolve"), (5, "push")] {
        if let (Some(l), Some(r)) = (cuts.get(i), cuts.get(i + 1)) {
            // A clip without spare frames cannot take a transition. The demo goes on without it.
            s.blend(0, *l, *r, kind, 14).ok();
        }
    }
    s.run(Command::UpdateClips { ids: vec![cuts[3]], patch: Box::new(ClipPatch { label: Some(3), ..Default::default() }) })?;
    s.run(Command::UpdateClips { ids: vec![cuts[6]], patch: Box::new(ClipPatch { enabled: Some(false), ..Default::default() }) })?;
    s.run(Command::AddEffect { target: vv_core::edit::Target::Clip { id: cuts[2] }, kind: "gaussian_blur".into(), params: ParamMap::new(), index: None })?;
    for (f, v) in [(0, 100.), (30, 106.), (70, 112.)] {
        s.run(Command::SetKey { clip: cuts[0], path: "transform.scale".into(), frame: f, value: Value::Vec(vec![v, v]), ease: None })?;
    }

    let serif = json!({"text": "Harbour", "font": "Instrument Serif", "weight": 400, "size": 220, "anim_in": "rise", "anim_out": "fade", "anim_by": "char"});
    s.draw(1, 20, 90, "title", serif, json!({}))?;
    s.draw(1, 300, 72, "title", json!({"text": "Four in the morning", "size": 54, "weight": 500, "anim_in": "fade"}), json!({"position": [-560, -400]}))?;
    if let Some((id, ..)) = pictures.get(3) {
        let v2 = s.track(TrackKind::Video, 1)?;
        s.run(Command::AddMediaClip {
            media: *id,
            video_track: Some(v2),
            audio_track: None,
            start: 180,
            src_in: 0.,
            src_out: Some(2.5),
            placement: Placement::Overwrite,
        })?;
    }
    s.draw(2, 0, 110, "particles", json!({"preset": "dust"}), json!({}))?;

    for (i, id) in sounds.iter().take(2).enumerate() {
        let t = s.track(TrackKind::Audio, 1 + i)?;
        let made = s.run(Command::AddMediaClip {
            media: *id,
            video_track: None,
            audio_track: Some(t),
            start: i as i64 * 130,
            src_in: 0.,
            src_out: None,
            placement: Placement::Overwrite,
        })?;
        for (k, v) in [("fade_in", 24.), ("fade_out", 60.), ("volume", -8.)] {
            s.run(Command::SetParam { clip: made[0], path: format!("audio.{k}"), value: Value::Num(v) })?;
        }
        if s.project.active().find_clip(made[0]).is_some_and(|(_, c)| c.end() > at) {
            s.run(Command::Trim { id: made[0], edge: Edge::End, to: at, ripple: false, linked: true })?;
        }
    }
    let words = [
        "The boats leave before the light does.",
        "Nobody talks much.",
        "You learn to read the water",
        "and the people who read it for you.",
        "By six the whole harbour is awake.",
    ];
    let lines = words.iter().enumerate().map(|(i, t)| CaptionLine { start: 24 + i as i64 * 88, duration: 76, text: t.to_string(), words: vec![] }).collect();
    s.run(Command::SetCaptions { sequence: s.sequence, track: None, name: Some("English".into()), lines, style: ParamMap::new() })?;
    s.marker(96, "Start of the interview", 5)?;
    s.marker(420, "Music drops", 2)?;
    s.finish(session, "Build the demo")
}

/// Pictures and sounds that look and sound like something.
fn make_files(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dir)?;
    let scenes: [(&str, [u8; 3], [u8; 3], [u8; 3], f32); 8] = [
        ("Harbour dawn", [38, 44, 78], [246, 164, 110], [22, 26, 40], 0.62),
        ("Open sea", [120, 170, 200], [222, 232, 232], [18, 60, 86], 0.45),
        ("Hill road", [96, 150, 196], [240, 224, 190], [58, 84, 52], 0.5),
        ("Night pier", [6, 10, 26], [40, 52, 96], [8, 10, 18], 0.66),
        ("Salt flats", [180, 196, 214], [250, 240, 226], [206, 196, 184], 0.4),
        ("Red canyon", [90, 130, 180], [250, 200, 150], [150, 62, 38], 0.48),
        ("Forest edge", [150, 176, 176], [226, 232, 214], [28, 52, 40], 0.44),
        ("City lights", [22, 18, 44], [214, 96, 92], [16, 14, 26], 0.58),
    ];
    let mut out = vec![];
    for (i, (name, top, low, land, horizon)) in scenes.into_iter().enumerate() {
        let p = dir.join(format!("{name}.png"));
        if !p.exists() {
            let (w, h) = (960_u32, 540_u32);
            let mix = |a: [u8; 3], b: [u8; 3], t: f32| std::array::from_fn::<u8, 3, _>(|k| (a[k] as f32 + (b[k] as f32 - a[k] as f32) * t.clamp(0., 1.)) as u8);
            let mut px = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h {
                for x in 0..w {
                    let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
                    let mut c = mix(top, low, v / horizon);
                    let sun = ((u - 0.3 - i as f32 * 0.06) * 1.78).hypot(v - horizon * 0.72);
                    c = mix(c, [255, 240, 214], (1. - sun / 0.07).clamp(0., 1.).powf(0.35) * 0.9 + (1. - sun / 0.5).clamp(0., 1.) * 0.2);
                    for (k, depth) in [(1., 0.55), (2., 0.25), (3., 0.)] {
                        let f = i as f32 + k * 2.3;
                        let ridge = horizon + (k - 1.) * 0.13 - 0.05 * ((u * 5. + f).sin() + 0.5 * (u * 13. + f * 1.7).sin() + 0.2 * (u * 37. + f).sin());
                        if v > ridge {
                            c = mix(land, low, depth);
                        }
                    }
                    px.extend([c[0], c[1], c[2], 255]);
                }
            }
            let img = image::RgbaImage::from_raw(w, h, px).expect("the buffer has the right size");
            img.save_with_format(&p, image::ImageFormat::Png).map_err(std::io::Error::other)?;
        }
        out.push(p);
    }
    for (name, seconds, kind) in [("Tide theme", 22., 0), ("Room tone", 14., 1)] {
        let p = dir.join(format!("{name}.wav"));
        if !p.exists() {
            let rate = 48_000;
            let mut noise = 1_u32;
            let samples: Vec<f32> = (0..(seconds * rate as f32) as usize)
                .flat_map(|i| {
                    let t = i as f32 / rate as f32;
                    noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let n = (noise >> 16) as f32 / 32768. - 1.;
                    let v = if kind == 0 {
                        let beat = (-(t * 2.).fract() * 6.).exp();
                        let note = [110., 138.6, 164.8, 220.][(t as usize) % 4];
                        ((t * 55. * TAU).sin() * beat * 0.5 + (t * note * TAU).sin() * (-(t.fract()) * 2.).exp() * 0.3) * (0.6 + 0.4 * (t * 0.3).sin())
                    } else {
                        let word = ((t * 3.1).sin() * (t * 0.8).sin()).max(0.);
                        (t * 180. * TAU).sin() * word * 0.4 + n * (0.02 + word * 0.12)
                    };
                    [v, v]
                })
                .collect();
            vv_engine::write_wav(&p, &samples, 2, rate)?;
        }
        out.push(p);
    }
    Ok(out)
}


/// What the tall film is cut from: name, file, seconds and frames, and how it is drawn. The footage is wide.
const TALL: [(&str, &str, (u32, u32), media::Look); 8] = [
    ("Bird", "bird-0101", (4, 20), look(Kind::Bird, 0x8fb7d9, 0xb9d4ea, 0x5a4a78, 2)),
    ("Morning hills", "hills-0102", (5, 0), look(Kind::Land, 0xf3c6d8, 0xfbe9c7, 0x4f8f4a, 3)),
    ("Roots", "roots-0103", (8, 0), look(Kind::Rows, 0x4d7a2a, 0xa8c64a, 0xd8e8b0, 5)),
    ("Grass by the brook", "grass-0104", (6, 2), look(Kind::Rows, 0x5f9a35, 0xc9de6a, 0xb9a0d8, 8)),
    ("Branch", "branch-0105", (3, 4), look(Kind::Bird, 0x9fc2e2, 0xc4dcf0, 0x6a5a88, 4)),
    ("Meadow", "meadow-0106", (3, 18), look(Kind::Land, 0xf0c2d6, 0xf7e3c9, 0x6aa84f, 6)),
    ("Clouds", "clouds-0107", (2, 22), look(Kind::Land, 0xf6d3e2, 0xfdf0dc, 0xf1b9cf, 9)),
    ("Name of the film", "name-0108", (4, 12), look(Kind::Rows, 0x3f6f25, 0x9cc044, 0xe6f0c0, 1)),
];

/// The cuts of the tall film: name, the file it is cut from, and frames. They add up to 28 seconds.
const TALL_CUTS: [(&str, &str, i64); 7] = [
    ("Bird", "bird-0101", 165),
    ("Sun to Earth", "hills-0102", 279),
    ("Bird", "bird-0101", 180),
    ("Roots", "roots-0103", 198),
    ("Rainbow", "grass-0104", 264),
    ("Why the sky", "name-0108", 252),
    ("Laps", "roots-0103", 342),
];

const TALL_LINES: [(i64, i64, &str); 7] = [
    (12, 162, "You have never seen the sun as it is."),
    (180, 252, "Its light takes more than eight minutes to arrive."),
    (456, 156, "You only ever see where it was."),
    (642, 150, "If it went out now, you would not know."),
    (834, 192, "Sunlight is every colour at once."),
    (1104, 210, "Air scatters blue light far more than red."),
    (1356, 312, "Light is fast. Seven and a half laps of the Earth in one second."),
];

/// "Three facts about light": 28 seconds, 1080 by 1920, 60 frames a second.
pub fn tall(session: &Session) -> Result<(), String> {
    let rate = Rate::new(60, 1);
    let seconds = |(s, f): (u32, u32)| s as f64 + f as f64 / 60.;
    let mut wants: Vec<(String, Want)> =
        TALL.iter().map(|(_, file, long, look)| (format!("{file}.mov"), Want::Film { look: *look, seconds: seconds(*long), rate, size: (480, 270) })).collect();
    wants.push(("mix-0201.wav".into(), Want::Sound { voice: Voice::Music, seconds: 28., seed: 3 }));
    wants.push(("music-0202.wav".into(), Want::Sound { voice: Voice::Music, seconds: 28., seed: 5 }));
    wants.push(("room-0203.wav".into(), Want::Sound { voice: Voice::Place, seconds: 28., seed: 7 }));
    for (i, (_, long, text)) in TALL_LINES.iter().enumerate() {
        wants.push((format!("voice-03{i:02}.wav"), Want::Sound { voice: Voice::Speech, seconds: (*long as f64 / 60.).min(said_in(text)) + 0.2, seed: 20 + i as u32 }));
    }
    wants.push((String::new(), Want::Library("sound/whoosh-cinematic")));
    let files = media::make(&media::folder().join("tall"), &wants)?;
    let hit = files.last().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut m = Making::new(session, "Three facts about light", (1080, 1920), rate, &files)?;
    for (shown, file, ..) in TALL {
        m.name(file, shown)?;
    }

    let (main, over) = (m.lane(TrackRole::Picture, "Main")?, m.lane(TrackRole::Picture, "Over it")?);
    let mut at = 0;
    for (i, (shown, file, frames)) in TALL_CUTS.into_iter().enumerate() {
        let id = m.place(main, m.file(file)?, shown, at, frames, if i == 2 { 1.2 } else { 0. })?;
        m.run(Command::SetParam { clip: id, path: "transform.fit".into(), value: Value::Text("fill".into()) })?;
        at += frames;
    }
    for (shown, file, start, frames) in [("Branch", "branch-0105", 660, 150), ("Meadow", "meadow-0106", 1140, 180), ("Clouds", "clouds-0107", 1440, 132)] {
        let id = m.place(over, m.file(file)?, shown, start, frames, 0.)?;
        m.run(Command::SetParam { clip: id, path: "transform.fit".into(), value: Value::Text("fill".into()) })?;
        m.run(Command::SetParam { clip: id, path: "transform.opacity".into(), value: Value::Num(35.) })?;
    }

    // Twelve tracks of titles, as the film had them before a title became one clip: the name, the three bars, the
    // numbers, the facts, and the large words on six tracks.
    let head = m.lane(TrackRole::Title, "Name of the film")?;
    m.title(head, 0, 1680, "Three facts about light", vec![("title", "Three facts about light", json!({"text": "Three facts about light", "font": "Geist", "weight": 800, "size": 76}), json!({"position": [0, -640]}))])?;
    for (i, (start, frames)) in [(0, 834), (834, 270), (1104, 576)].into_iter().enumerate() {
        let bar = m.lane(TrackRole::Title, &format!("Bar {}", i + 1))?;
        let fill = json!({"progress": {"value": 0, "keys": [{"t": 0, "v": 0.0}, {"t": frames - 1, "v": 1.0}]}, "size": [300, 12], "color": "#ffd60a"});
        m.draw(bar, start, frames, "progress", &format!("Bar {}", i + 1), fill, json!({"position": [-330 + 330 * i as i64, -760]}))?;
    }
    let (numbers, facts) = (m.lane(TrackRole::Title, "Numbers")?, m.lane(TrackRole::Title, "Facts")?);
    for (start, frames, number, fact_start, fact_frames, fact) in
        [(168, 72, "1", 246, 198, "Sun to Earth, 8.3 minutes"), (822, 60, "2", 888, 198, "Rainbow"), (1098, 60, "3", 1164, 174, "Air"), (1386, 288, "", 1386, 288, "299,792 km")]
    {
        if !number.is_empty() {
            m.title(numbers, start, frames, number, vec![("title", number, json!({"text": number, "font": "Geist", "weight": 900, "size": 320, "color": "#ffd60a"}), json!({}))])?;
        }
        let words = json!({"text": fact, "font": "Geist", "weight": 700, "size": 64});
        m.title(facts, fact_start, fact_frames, fact, vec![("rectangle", "Band", json!({"size": [760, 110], "color": "#000000a0"}), json!({"position": [0, 520]})), ("title", fact, words, json!({"position": [0, 520]}))])?;
    }
    let large = (1..=6).map(|i| m.lane(TrackRole::Title, &format!("Large words {i}"))).collect::<Result<Vec<_>, _>>()?;
    let loud = ["YOU HAVE NEVER", "SEEN THE SUN", "MINUTES TO ARRIVE", "SEE WHERE IT WAS", "OUT NOW, YOU", "WOULD NOT KNOW", "EVERY COLOUR", "LIGHT FAR MORE", "WHY THE SKY", "LIGHT IS FAST.", "THAN SEVEN TIMES."];
    for (i, text) in loud.into_iter().enumerate() {
        let (start, frames) = (12 + i as i64 * 150, 132);
        let big = json!({"text": text, "font": "Geist", "weight": 900, "size": 110, "stroke_color": "#000000", "stroke": 14});
        m.title(large[i % 6], start, frames, text, vec![("title", text, big, json!({"position": [0, 330]}))])?;
    }

    m.captions("English", &TALL_LINES, json!({"highlight": "word"}))?;

    let mix = m.lane(TrackRole::Sound, "Mix")?;
    let whole = m.name("mix-0201", "Voice, music and effects, mixed")?;
    m.place(mix, whole, "Voice, music and effects, mixed", 0, 1680, 0.)?;
    let quiet = |m: &mut Making, name: &str| -> Result<Id, String> {
        let id = m.lane(TrackRole::Sound, name)?;
        m.run(Command::UpdateTrack { id, patch: vv_core::edit::TrackPatch { muted: Some(true), ..Default::default() } })?;
        Ok(id)
    };
    let voice = quiet(&mut m, "Voice, alone")?;
    for (i, (start, long, text)) in TALL_LINES.iter().enumerate() {
        let said = m.name(&format!("voice-03{i:02}"), &super::first_words(text, 3))?;
        let frames = (*long).min(rate.frames(said_in(text)));
        m.place(voice, said, &super::first_words(text, 3), *start, frames, 0.)?;
    }
    let music = quiet(&mut m, "Music, alone")?;
    let cue = m.name("music-0202", "Three facts, piano")?;
    m.place(music, cue, "Three facts, piano", 0, 1680, 0.)?;
    let effects = quiet(&mut m, "Effects")?;
    if let Ok(whoosh) = m.file(&hit) {
        let long = m.s.project.media(whoosh).map_or(1., |f| f.info.duration);
        for start in [150, 810, 1086] {
            m.place(effects, whoosh, "Whoosh", start, rate.frames(long).clamp(1, 90), 0.)?;
        }
    }
    let room = quiet(&mut m, "Room")?;
    let air = m.name("room-0203", "Room")?;
    m.place(room, air, "Room", 0, 1680, 0.)?;
    m.tidy()?;
    m.finish(session, "Build the tall film")
}
