//! "One day", the sample made from photographs: ten pictures with moves, a title, a voice with captions, music, sounds
//! of places, scenes. Its files are in the program and are written beside the library when it is opened.

use std::path::{Path, PathBuf};

use serde_json::{Value as Json, json};
use vv_core::edit::{CaptionLine, MediaPatch, NewClip, Placement};
use vv_core::model::{Chapter, Content, Credit, Scene, TrackKind, TrackRole};
use vv_core::{Command, Id, ParamMap, Rate};
use vv_engine::Session;

use crate::script::{Script, begin, params};

macro_rules! file {
    ($name:literal) => {
        ($name, include_bytes!(concat!("../assets/one-day/", $name)))
    };
}

const FILES: [(&str, &[u8]); 17] = [
    file!("lake-sherburne.jpg"),
    file!("tea-gardens.jpg"),
    file!("blue-periwinkle.jpg"),
    file!("oakland-zoo-otters.jpg"),
    file!("pondering-heron.jpg"),
    file!("extreme-desert-hike.jpg"),
    file!("roman-colosseum.jpg"),
    file!("singaporean-cityscape.jpg"),
    file!("high-trestle-trail.jpg"),
    file!("beacon-street-sunset.jpg"),
    file!("voice-1.mp3"),
    file!("voice-2.mp3"),
    file!("voice-3.mp3"),
    file!("voice-4.mp3"),
    file!("voice-5.mp3"),
    file!("music.mp3"),
    file!("credits.md"),
];

/// Name, start and end in frames, and the move: scale and place at the start and at the end.
type Shot = (&'static str, i64, i64, [f64; 6]);

const SHOTS: [Shot; 10] = [
    ("Lake", 0, 126, [102., 0., 0., 109., 0., -14.]),
    ("Tea hills", 126, 240, [108., 30., 0., 108., -30., 0.]),
    ("Forget-me-nots", 240, 324, [103., 0., 0., 112., -20., 10.]),
    ("Otters", 324, 420, [108., -24., 8., 103., 0., 0.]),
    ("Heron", 420, 516, [102., 0., 0., 110., 0., 26.]),
    ("Dune", 516, 624, [112., 0., -20., 103., 0., 0.]),
    ("Colosseum", 624, 720, [107., 0., 26., 107., 0., -26.]),
    ("City at dusk", 720, 840, [103., 0., 0., 109., 0., 0.]),
    ("Bridge at night", 840, 936, [102., 0., 0., 114., 0., -20.]),
    ("Last sun", 936, 1104, [110., 26., 0., 103., 0., 0.]),
];

/// What is said, with the frame it starts at and its length.
const SAID: [(&str, i64, i64); 5] = [
    ("The day starts without a sound.", 60, 57),
    ("Then the light reaches the hills.", 158, 55),
    ("By noon, everything is moving.", 534, 65),
    ("The city keeps the light a little longer.", 744, 71),
    ("And then it lets it go.", 972, 54),
];

/// Writes the files once. A file that is there with the right length stays.
fn write(dir: &Path) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("The sample could not be written. {e}"))?;
    FILES
        .iter()
        .map(|(name, bytes)| {
            let path = dir.join(name);
            if std::fs::metadata(&path).map(|m| m.len()).ok() != Some(bytes.len() as u64) {
                std::fs::write(&path, bytes).map_err(|e| format!("The sample could not be written. {e}"))?;
            }
            Ok(path)
        })
        .collect()
}

fn credit(name: &str) -> Credit {
    let (author, license, source) = match name {
        n if n.ends_with(".jpg") => ("Budgie Backgrounds", "CC0 1.0", "github.com/BuddiesOfBudgie/budgie-backgrounds"),
        n if n.starts_with("voice") => ("Synthetic voice, Kokoro 82M", "Apache 2.0", "github.com/hexgrad/kokoro"),
        _ => ("V-O-U-Y VIDEO", "Free to use", "Made by the music maker of the program"),
    };
    Credit { author: author.into(), license: license.into(), source: source.into() }
}

fn num(v: f64) -> vv_core::Value {
    v.into()
}

fn moved(m: &[f64; 6], long: i64) -> Json {
    let keys = |a: Json, b: Json| json!({"value": a.clone(), "keys": [{"t": 0, "v": a, "ease": "linear"}, {"t": long, "v": b, "ease": "linear"}]});
    json!({"fit": "fill", "scale": keys(json!([m[0], m[0]]), json!([m[3], m[3]])), "position": keys(json!([m[1], m[2]]), json!([m[4], m[5]]))})
}

fn place(s: &mut Script, track: Id, media: Id, name: &str, start: i64, long: i64, transform: Json) -> Result<Id, String> {
    let mut c = NewClip::new(Content::Media { media }, start);
    (c.name, c.duration) = (name.into(), Some(long));
    c.transform = params(transform);
    Ok(s.run(Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite })?[0])
}

/// A track for sound, by name.
fn sound(s: &mut Script, name: &str, role: TrackRole) -> Result<Id, String> {
    let free = s.project.active().tracks_of(TrackKind::Audio).find(|t| t.clips.is_empty() && t.group() == role).map(|t| t.id);
    match free {
        Some(id) => Ok(id),
        None => Ok(s.run(Command::AddTrack { sequence: s.sequence, kind: TrackKind::Audio, name: Some(name.into()), index: None, role: Some(role) })?[0]),
    }
}

pub fn build(session: &Session) -> Result<(), String> {
    let paths = write(&session.folders().data.join("samples").join("one-day"))?;
    begin(session, "One day", 1920, 1080, Rate::new(24, 1));
    let media: Vec<PathBuf> = paths[..FILES.len() - 1].to_vec();
    let got = session.import("user", &media, None);
    if let Some((p, why)) = got.failed.first() {
        return Err(format!("{} could not be read. {why}", crate::state::file_name(p)));
    }
    let mut s = Script::new(&session.project());
    let id = |s: &Script, name: &str| {
        s.project.media.iter().find(|m| m.path.ends_with(name)).map(|m| m.id).ok_or_else(|| format!("{name} is missing."))
    };
    for (name, _) in &FILES[..FILES.len() - 1] {
        let item = id(&s, name)?;
        s.run(Command::UpdateMedia { id: item, patch: Box::new(MediaPatch { credit: Some(credit(name)), ..Default::default() }) })?;
    }
    let picture = s.track(TrackKind::Video, 0)?;
    let mut before: Option<Id> = None;
    for (i, (name, from, to, path)) in SHOTS.iter().enumerate() {
        let item = id(&s, FILES[i].0)?;
        let clip = place(&mut s, picture, item, name, *from, to - from, moved(path, to - from))?;
        if let Some(b) = before.replace(clip).filter(|_| matches!(i, 1 | 7 | 9)) {
            s.blend(0, b, clip, "cross_dissolve", 24)?;
        }
    }
    let title = json!({"text": "One day", "font": "Instrument Serif", "weight": 400, "size": 170, "color": "#ffffff", "anim_in": "fade", "anim_out": "fade", "anim_by": "word", "anim_in_time": 20});
    s.draw(1, 14, 92, "title", title, json!({"position": [0, -390]}))?;
    let end = json!({"text": "Photographs: Budgie Backgrounds, CC0", "font": "Geist", "weight": 500, "size": 30, "color": "#ffffffc0", "anim_in": "fade", "anim_out": "fade"});
    s.draw(1, 1040, 60, "title", end, json!({"position": [0, 440]}))?;
    let voice = sound(&mut s, "Voice", TrackRole::Voice)?;
    for (i, (words, at, long)) in SAID.iter().enumerate() {
        let item = id(&s, FILES[10 + i].0)?;
        let clip = place(&mut s, voice, item, words, *at, *long, json!({}))?;
        s.run(Command::SetParam { clip, path: "audio.volume".into(), value: num(4.5) })?;
    }
    let music = sound(&mut s, "Music", TrackRole::Music)?;
    let item = id(&s, "music.mp3")?;
    // The music steps back under every sentence.
    let (loud, low) = (-5.0, -14.0);
    let clip = place(&mut s, music, item, "Music", 0, 1104, json!({}))?;
    let path = || "audio.volume".to_string();
    s.run(Command::SetKey { clip, path: path(), frame: 0, value: num(loud), ease: None })?;
    for (_, at, long) in SAID {
        for (t, v) in [(at - 14, loud), (at - 2, low), (at + long + 2, low), (at + long + 20, loud)] {
            s.run(Command::SetKey { clip, path: path(), frame: t, value: num(v), ease: None })?;
        }
    }
    s.run(Command::SetParam { clip, path: "audio.fade_out".into(), value: num(60.) })?;
    let sequence = s.sequence;
    let lines = SAID.iter().map(|(text, start, duration)| CaptionLine { start: *start, duration: duration + 8, text: text.to_string(), words: vec![] }).collect();
    s.run(Command::SetCaptions { sequence, track: None, name: None, lines, style: ParamMap::new() })?;
    let parts = [("Morning", 0, 324), ("Noon", 324, 720), ("Evening", 720, 1104)];
    let chapters = parts.iter().enumerate().map(|(i, (name, ..))| Chapter { id: 1 + i as Id, name: name.to_string() }).collect();
    let scenes = SHOTS.chunks(2).enumerate().map(|(i, c)| {
        let (start, end) = (c[0].1, c[c.len() - 1].2);
        let chapter = parts.iter().position(|p| start >= p.1 && start < p.2).map(|p| 1 + p as Id);
        Scene { id: 10 + i as Id, name: c[0].0.into(), start, duration: end - start, chapter, note: String::new() }
    });
    let scenes = scenes.collect();
    s.run(Command::SetScenes { sequence, chapters, scenes })?;
    s.finish(session, "Build the sample")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shots_follow_each_other_and_the_words_fit() {
        for w in SHOTS.windows(2) {
            assert_eq!(w[0].2, w[1].1, "{} and {}", w[0].0, w[1].0);
        }
        assert_eq!(SHOTS[9].2, 1104);
        for w in SAID.windows(2) {
            assert!(w[0].1 + w[0].2 + 20 < w[1].1 - 14, "the music has time to come back after: {}", w[0].0);
        }
    }

    #[test]
    fn the_files_are_small_and_named_in_the_credits() {
        let all: usize = FILES.iter().map(|f| f.1.len()).sum();
        assert!(all < 6 << 20, "{all} bytes");
        let credits = String::from_utf8_lossy(FILES[16].1);
        for (name, _) in &FILES[..10] {
            let spoken = name.trim_end_matches(".jpg").replace('-', " ");
            assert!(credits.contains(&spoken), "{spoken}");
        }
        for word in ["CC0 1.0", "Apache 2.0", "Budgie Backgrounds", "Kokoro"] {
            assert!(credits.contains(word), "{word}");
        }
    }
}
