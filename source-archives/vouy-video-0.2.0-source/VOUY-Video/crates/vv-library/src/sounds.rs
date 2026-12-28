//! The sound pack, the sounds made in code, and the pieces of music.

use crate::{Asset, Kind};
use serde::Deserialize;
use std::io;
use std::path::Path;
use std::sync::OnceLock;
use vv_audio::synth::{self, Mood, MusicSpec};
use vv_core::Credit;

static PACK: &[u8] = include_bytes!("../data/sfx.pack");
/// The full licence text of the packed sounds.
pub static PACK_LICENSE: &str = include_str!("../data/SFX-LICENSE.txt");
const RATE: u32 = 48_000;

#[derive(Deserialize)]
struct Entry {
    id: String,
    name: String,
    category: String,
    tags: Vec<String>,
    about: String,
    #[serde(default, rename = "use")]
    good_for: Vec<String>,
    seconds: f64,
    hit: f64,
    at: usize,
    size: usize,
}

#[derive(Deserialize)]
struct Pack {
    sounds: Vec<Entry>,
    #[serde(skip)]
    start: usize,
}

fn pack() -> &'static Pack {
    static P: OnceLock<Pack> = OnceLock::new();
    P.get_or_init(|| {
        let size = u32::from_le_bytes(PACK[7..11].try_into().unwrap_or_default()) as usize;
        let mut p: Pack = serde_json::from_slice(&PACK[11..11 + size]).expect("the packed list of sounds is written by scripts/pack_sfx.py");
        p.start = 11 + size;
        p
    })
}

/// A description and typical uses of a packed sound.
pub(crate) fn about(id: &str) -> Option<String> {
    let id = id.strip_prefix("sound/")?;
    let e = pack().sounds.iter().find(|e| e.id == id)?;
    Some(if e.good_for.is_empty() { e.about.clone() } else { format!("{} Good for: {}.", e.about, e.good_for.join(", ").to_lowercase()) })
}

fn title_case(slug: &str) -> String {
    let s = slug.replace('-', " ");
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

pub(crate) struct Piece {
    pub id: &'static str,
    pub name: &'static str,
    pub mood: Mood,
    pub seconds: f64,
    pub bpm: Option<f64>,
    pub key: u8,
    pub seed: u64,
    pub energy: &'static [f32],
    pub tags: &'static str,
}

const fn piece(id: &'static str, name: &'static str, mood: Mood, seconds: f64, key: u8, seed: u64, tags: &'static str) -> Piece {
    Piece { id, name, mood, seconds, bpm: None, key, seed, energy: &[], tags }
}

pub(crate) static PIECES: &[Piece] = &[
    piece("first-light", "First light", Mood::Cinematic, 90.0, 2, 11, "film score strings piano dawn hope"),
    piece("long-road-north", "Long road north", Mood::Cinematic, 120.0, 9, 12, "film score journey landscape strings"),
    piece("the-crossing", "The crossing", Mood::Cinematic, 75.0, 4, 13, "film score sea epic drums"),
    piece("stone-and-sky", "Stone and sky", Mood::Cinematic, 150.0, 0, 14, "film score nature documentary mountains"),
    piece("letters-home", "Letters home", Mood::Emotional, 90.0, 5, 21, "piano sad tender family memory"),
    piece("small-hours", "Small hours", Mood::Emotional, 75.0, 10, 22, "piano night intimate quiet"),
    piece("what-we-keep", "What we keep", Mood::Emotional, 120.0, 3, 23, "piano strings memory wedding"),
    piece("last-summer", "Last summer", Mood::Emotional, 60.0, 7, 24, "piano nostalgic warm"),
    piece("open-windows", "Open windows", Mood::Uplifting, 75.0, 0, 31, "happy bright pop morning"),
    piece("run-the-hill", "Run the hill", Mood::Uplifting, 60.0, 2, 32, "sport energy bright travel"),
    piece("brand-new-day", "Brand new day", Mood::Uplifting, 90.0, 7, 33, "happy summer montage"),
    piece("golden-mile", "Golden mile", Mood::Uplifting, 120.0, 4, 34, "travel road summer anthem"),
    piece("closing-in", "Closing in", Mood::Tense, 60.0, 4, 41, "suspense chase dark"),
    piece("wire-room", "Wire room", Mood::Tense, 90.0, 2, 42, "suspense spy pulse thriller"),
    piece("cold-case", "Cold case", Mood::Tense, 120.0, 9, 43, "suspense crime documentary dark"),
    piece("still-water", "Still water", Mood::Calm, 120.0, 5, 51, "ambient peaceful nature meditation"),
    piece("soft-focus", "Soft focus", Mood::Calm, 90.0, 0, 52, "ambient gentle background"),
    piece("tea-garden", "Tea garden", Mood::Calm, 75.0, 7, 53, "gentle acoustic food morning"),
    piece("snow-day", "Snow day", Mood::Calm, 60.0, 2, 54, "gentle winter quiet"),
    piece("night-drive", "Night drive", Mood::Electronic, 90.0, 9, 61, "synth city neon car dance"),
    piece("signal-path", "Signal path", Mood::Electronic, 120.0, 5, 62, "synth technology dance"),
    piece("glass-tower", "Glass tower", Mood::Electronic, 60.0, 0, 63, "synth technology launch dance"),
    piece("afterglow", "Afterglow", Mood::Electronic, 150.0, 7, 64, "synth club dance festival"),
    piece("corner-desk", "Corner desk", Mood::LoFi, 90.0, 3, 71, "study chill beats hip hop"),
    piece("rainy-tram", "Rainy tram", Mood::LoFi, 120.0, 5, 72, "chill beats rain city hip hop"),
    piece("sunday-toast", "Sunday toast", Mood::LoFi, 75.0, 10, 73, "chill beats warm cooking hip hop"),
    piece("the-reckoning", "The reckoning", Mood::Trailer, 75.0, 2, 81, "epic drums brass battle"),
    piece("zero-hour", "Zero hour", Mood::Trailer, 60.0, 4, 82, "epic action teaser drums"),
    piece("rise-again", "Rise again", Mood::Trailer, 120.0, 0, 83, "epic heroic brass choir"),
    piece("clear-plan", "Clear plan", Mood::Corporate, 90.0, 0, 91, "business technology background presentation"),
    piece("good-company", "Good company", Mood::Corporate, 60.0, 7, 92, "business team friendly"),
    piece("steady-growth", "Steady growth", Mood::Corporate, 120.0, 2, 93, "business explainer background"),
    piece("paper-boats", "Paper boats", Mood::Playful, 60.0, 5, 101, "children funny light"),
    piece("cat-on-the-shelf", "Cat on the shelf", Mood::Playful, 75.0, 0, 102, "funny pets comedy light"),
    piece("bicycle-bell", "Bicycle bell", Mood::Playful, 90.0, 7, 103, "happy light walking cooking"),
];

fn mood_name(m: Mood) -> &'static str {
    match m {
        Mood::Cinematic => "Cinematic",
        Mood::Emotional => "Emotional",
        Mood::Uplifting => "Uplifting",
        Mood::Tense => "Tense",
        Mood::Calm => "Calm",
        Mood::Electronic => "Electronic",
        Mood::LoFi => "Lo-fi",
        Mood::Trailer => "Trailer",
        Mood::Corporate => "Corporate",
        Mood::Playful => "Playful",
    }
}

fn spec(p: &Piece) -> MusicSpec {
    MusicSpec { mood: p.mood, seconds: p.seconds, bpm: p.bpm, key: Some(p.key), seed: p.seed, energy: p.energy.to_vec() }
}

/// The settings a named piece is made from, for example to make it at another length.
pub fn music_spec(id: &str) -> Option<MusicSpec> {
    let id = id.strip_prefix("music/")?;
    PIECES.iter().find(|p| p.id == id).map(spec)
}

fn synth_tags(category: &str, name: &str) -> Vec<String> {
    let more = match category {
        "Whoosh" => "swish transition movement air pass",
        "Impact" => "hit boom slam trailer cinematic",
        "Riser" => "build tension sweep transition",
        "Ambience" => "background atmosphere nature loop",
        "Interface" => "ui button app click",
        "Foley" => "real object movement",
        "Drone" => "background tone dark atmosphere",
        _ => "effect noise glitch digital retro",
    };
    let mut v: Vec<String> = name.to_lowercase().split(' ').filter(|w| w.len() > 2).map(String::from).collect();
    v.extend(more.split(' ').map(String::from));
    v
}

pub(crate) fn assets(out: &mut Vec<Asset>) {
    let kit = Credit { author: "Wyzowl".into(), license: "CC0-1.0".into(), source: "https://github.com/wyzowl/sfx-kit".into() };
    for e in &pack().sounds {
        out.push(Asset {
            id: format!("sound/{}", e.id),
            kind: Kind::Sound,
            name: e.name.clone(),
            category: title_case(&e.category),
            tags: e.tags.clone(),
            seconds: Some(e.seconds),
            hit: e.hit,
            credit: kit.clone(),
        });
    }
    for r in synth::sounds() {
        let taken = pack().sounds.iter().any(|e| e.id == r.id);
        out.push(Asset {
            id: if taken { format!("sound/{}-made", r.id) } else { format!("sound/{}", r.id) },
            kind: Kind::Sound,
            name: r.name.into(),
            category: r.category.into(),
            tags: synth_tags(r.category, r.name),
            seconds: Some(r.seconds),
            hit: r.hit,
            credit: crate::ours(),
        });
    }
    for p in PIECES {
        out.push(Asset {
            id: format!("music/{}", p.id),
            kind: Kind::Music,
            name: p.name.into(),
            category: mood_name(p.mood).into(),
            tags: p.tags.split(' ').map(String::from).collect(),
            seconds: Some(p.seconds),
            hit: 0.0,
            credit: crate::ours(),
        });
    }
}

/// File name and bytes of a sound or piece of music.
pub(crate) fn file_name(id: &str) -> Option<String> {
    if let Some(s) = id.strip_prefix("sound/") {
        let packed = pack().sounds.iter().any(|e| e.id == s);
        return Some(format!("{s}.{}", if packed { "opus" } else { "wav" }));
    }
    id.strip_prefix("music/").map(|s| format!("music-{s}.wav"))
}

pub(crate) fn bytes(id: &str) -> io::Result<Vec<u8>> {
    let gone = || io::Error::new(io::ErrorKind::NotFound, format!("There is no built-in asset called '{id}'. Search the library to see what is there."));
    if let Some(s) = id.strip_prefix("sound/") {
        let p = pack();
        if let Some(e) = p.sounds.iter().find(|e| e.id == s) {
            return PACK.get(p.start + e.at..p.start + e.at + e.size).map(<[u8]>::to_vec).ok_or_else(gone);
        }
        let s = s.strip_suffix("-made").unwrap_or(s);
        return synth::make_sound(s, None, RATE, 1).map(|b| wav(&b, RATE)).ok_or_else(gone);
    }
    let spec = music_spec(id).ok_or_else(gone)?;
    Ok(wav(&synth::make_music(&spec, RATE).samples, RATE))
}

/// Stereo 16 bit with triangular dither.
pub fn wav(samples: &[f32], rate: u32) -> Vec<u8> {
    let size = samples.len() as u32 * 2;
    let mut b = Vec::with_capacity(44 + size as usize);
    b.extend(b"RIFF");
    b.extend((36 + size).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(2u16.to_le_bytes());
    b.extend(rate.to_le_bytes());
    b.extend((rate * 4).to_le_bytes());
    b.extend(4u16.to_le_bytes());
    b.extend(16u16.to_le_bytes());
    b.extend(b"data");
    b.extend(size.to_le_bytes());
    let mut r = 0x2545_F491u32;
    let mut noise = || {
        r ^= r << 13;
        r ^= r >> 17;
        r ^= r << 5;
        r as f32 / u32::MAX as f32
    };
    for s in samples {
        let v = if *s == 0.0 { 0.0 } else { s * 32767.0 + noise() - noise() };
        b.extend((v.round().clamp(-32768.0, 32767.0) as i16).to_le_bytes());
    }
    b
}

/// Writes through a temporary file so that a half-written one is never picked up.
pub(crate) fn save(dir: &Path, name: &str, make: impl FnOnce() -> io::Result<Vec<u8>>) -> io::Result<std::path::PathBuf> {
    let path = dir.join(name);
    if path.metadata().is_ok_and(|m| m.len() > 0) {
        return Ok(path);
    }
    std::fs::create_dir_all(dir)?;
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let part = dir.join(format!(".{name}.{}-{n}.part", std::process::id()));
    std::fs::write(&part, make()?)?;
    std::fs::rename(&part, &path).inspect_err(|_| {
        let _ = std::fs::remove_file(&part);
    })?;
    Ok(path)
}
