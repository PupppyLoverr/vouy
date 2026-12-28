//! What a picture can be searched by: light, colour, movement, faces and the way the camera moves.

use vv_core::{MediaItem, MediaKind, Shot};

/// What a word of the query says about a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Look {
    Dark,
    Bright,
    Night,
    Day,
    Warm,
    Cool,
    /// Index into the colour names.
    Colour(usize),
    Colourful,
    Grey,
    Fast,
    Calm,
    Face,
    Faces,
    Crowd,
    CloseUp,
    Wide,
    Busy,
    Sharp,
    Blurry,
    /// Index into [`CAMERA`].
    Camera(usize),
    Sky,
    Water,
    Plants,
    Sunset,
    Best,
    /// Nobody in the picture.
    Empty,
    /// A face while someone speaks.
    Talk,
    Photo,
    Sound,
    Music,
    Video,
    /// Higher than wide.
    Upright,
    SlowMotion,
}

const COLOURS: [(&str, f32); 8] =
    [("red", 0.0), ("orange", 28.0), ("yellow", 54.0), ("green", 115.0), ("teal", 178.0), ("blue", 220.0), ("purple", 275.0), ("pink", 322.0)];
/// Camera moves with the words that must all be in the shot's camera text.
const CAMERA: [(&str, &[&str]); 11] = [
    ("the camera pans", &["pan"]),
    ("the camera pans left", &["pan", "left"]),
    ("the camera pans right", &["pan", "right"]),
    ("the camera tilts", &["tilt"]),
    ("the camera tilts up", &["tilt", "up"]),
    ("the camera tilts down", &["tilt", "down"]),
    ("the camera moves in", &["push"]),
    ("the camera moves back", &["pull"]),
    ("hand-held camera", &["handheld"]),
    ("the camera stands still", &["static"]),
    ("the camera moves", &[]),
];

/// Words and phrases for looks. Longer phrases come first.
pub(super) const NAMES: &[(&str, Look)] = &[
    ("pan left", Look::Camera(1)),
    ("pans left", Look::Camera(1)),
    ("panning left", Look::Camera(1)),
    ("pan right", Look::Camera(2)),
    ("pans right", Look::Camera(2)),
    ("panning right", Look::Camera(2)),
    ("tilt up", Look::Camera(4)),
    ("tilts up", Look::Camera(4)),
    ("tilt down", Look::Camera(5)),
    ("tilts down", Look::Camera(5)),
    ("push in", Look::Camera(6)),
    ("zoom in", Look::Camera(6)),
    ("dolly in", Look::Camera(6)),
    ("pull out", Look::Camera(7)),
    ("pull back", Look::Camera(7)),
    ("zoom out", Look::Camera(7)),
    ("hand held", Look::Camera(8)),
    ("still camera", Look::Camera(9)),
    ("locked off", Look::Camera(9)),
    ("camera move", Look::Camera(10)),
    ("moving camera", Look::Camera(10)),
    ("close up", Look::CloseUp),
    ("close face", Look::CloseUp),
    ("two people", Look::Faces),
    ("blue sky", Look::Sky),
    ("black and white", Look::Grey),
    ("slow motion", Look::SlowMotion),
    ("slow mo", Look::SlowMotion),
    ("no people", Look::Empty),
    ("no faces", Look::Empty),
    ("without people", Look::Empty),
    ("talking head", Look::Talk),
    ("in focus", Look::Sharp),
    ("out of focus", Look::Blurry),
    ("dark", Look::Dark),
    ("dim", Look::Dark),
    ("gloomy", Look::Dark),
    ("bright", Look::Bright),
    ("light", Look::Bright),
    ("night", Look::Night),
    ("day", Look::Day),
    ("daytime", Look::Day),
    ("daylight", Look::Day),
    ("sunny", Look::Day),
    ("warm", Look::Warm),
    ("golden", Look::Warm),
    ("cool", Look::Cool),
    ("cold", Look::Cool),
    ("red", Look::Colour(0)),
    ("orange", Look::Colour(1)),
    ("yellow", Look::Colour(2)),
    ("green", Look::Colour(3)),
    ("teal", Look::Colour(4)),
    ("cyan", Look::Colour(4)),
    ("turquoise", Look::Colour(4)),
    ("blue", Look::Colour(5)),
    ("purple", Look::Colour(6)),
    ("violet", Look::Colour(6)),
    ("pink", Look::Colour(7)),
    ("colourful", Look::Colourful),
    ("colorful", Look::Colourful),
    ("vivid", Look::Colourful),
    ("grey", Look::Grey),
    ("gray", Look::Grey),
    ("fast", Look::Fast),
    ("quick", Look::Fast),
    ("action", Look::Fast),
    ("moving", Look::Fast),
    ("motion", Look::Fast),
    ("calm", Look::Calm),
    ("slow", Look::Calm),
    ("still", Look::Calm),
    ("quiet", Look::Calm),
    ("face", Look::Face),
    ("faces", Look::Face),
    ("person", Look::Face),
    ("somebody", Look::Face),
    ("people", Look::Face),
    ("man", Look::Face),
    ("woman", Look::Face),
    ("someone", Look::Face),
    ("portrait", Look::CloseUp),
    ("closeup", Look::CloseUp),
    ("group", Look::Faces),
    ("crowd", Look::Crowd),
    ("close", Look::CloseUp),
    ("wide", Look::Wide),
    ("landscape", Look::Wide),
    ("busy", Look::Busy),
    ("sharp", Look::Sharp),
    ("blurry", Look::Blurry),
    ("blurred", Look::Blurry),
    ("soft", Look::Blurry),
    ("pan", Look::Camera(0)),
    ("panning", Look::Camera(0)),
    ("tilt", Look::Camera(3)),
    ("tilting", Look::Camera(3)),
    ("handheld", Look::Camera(8)),
    ("shaky", Look::Camera(8)),
    ("static", Look::Camera(9)),
    ("tripod", Look::Camera(9)),
    ("sky", Look::Sky),
    ("water", Look::Water),
    ("sea", Look::Water),
    ("ocean", Look::Water),
    ("lake", Look::Water),
    ("river", Look::Water),
    ("waves", Look::Water),
    ("beach", Look::Water),
    ("grass", Look::Plants),
    ("forest", Look::Plants),
    ("trees", Look::Plants),
    ("plants", Look::Plants),
    ("nature", Look::Plants),
    ("garden", Look::Plants),
    ("sunset", Look::Sunset),
    ("sunrise", Look::Sunset),
    ("best", Look::Best),
    ("good", Look::Best),
    ("photo", Look::Photo),
    ("photos", Look::Photo),
    ("picture", Look::Photo),
    ("nobody", Look::Empty),
    ("interview", Look::Talk),
    ("interviews", Look::Talk),
    ("speaking", Look::Talk),
    ("vertical", Look::Upright),
    ("upright", Look::Upright),
    ("music", Look::Music),
    ("song", Look::Music),
    ("sound", Look::Sound),
    ("audio", Look::Sound),
    ("video", Look::Video),
    ("clip", Look::Video),
];

/// Words that say nothing on their own.
pub(super) const EMPTY: &[&str] = &[
    "a", "an", "the", "of", "in", "on", "at", "to", "for", "and", "or", "with", "is", "are", "was", "were", "be", "it", "its", "this", "that", "there",
    "where", "when", "which", "who", "i", "me", "my", "we", "he", "she", "they", "you", "find", "show", "get", "all", "any", "some", "shot", "shots", "scene",
    "scenes", "clips", "moment", "moments", "part", "parts", "bit", "says", "say", "said", "saying", "talk", "talks", "talking", "about", "mentions",
    "mention", "from", "by", "has", "have", "very", "more", "looks", "look", "looking", "like",
];

fn has(shot: &Shot, tag: &str) -> bool {
    shot.tags.iter().any(|t| t.eq_ignore_ascii_case(tag))
}

/// Slides from 0 at `from` to 1 at `to`.
fn ramp(v: f32, from: f32, to: f32) -> f32 {
    ((v - from) / (to - from)).clamp(0.0, 1.0)
}

/// How well a shot fits a look, and the words for it.
pub(super) fn fits(shot: &Shot, look: Look) -> (f32, String) {
    let tag = |t: &str, other: f32| if has(shot, t) { 1.0 } else { other };
    let word = |v: f32, w: &str| (v, w.to_owned());
    let camera = shot.camera.to_lowercase();
    match look {
        Look::Dark => word(tag("dark", ramp(shot.brightness, 0.36, 0.16)), "dark"),
        Look::Bright => word(tag("bright", ramp(shot.brightness, 0.45, 0.68)), "bright"),
        Look::Night => word(tag("night", 0.6 * ramp(shot.brightness, 0.25, 0.1)), "looks like night"),
        Look::Day => word(tag("day", 0.6 * ramp(shot.brightness, 0.4, 0.6)), "looks like day"),
        Look::Warm => word(tag("warm", 0.0), "warm colours"),
        Look::Cool => word(tag("cool", 0.0), "cool colours"),
        Look::Colour(i) => {
            let (name, hue) = COLOURS[i];
            let [h, s, v] = crate::shots::hsv(shot.color);
            let near = 1.0 - ((h - hue + 540.0).rem_euclid(360.0) - 180.0).abs() / 35.0;
            word(tag(name, if v > 0.1 { near.max(0.0) * ramp(s, 0.2, 0.5) * 0.8 } else { 0.0 }), &format!("much {name}"))
        }
        Look::Colourful => word(tag("colourful", ramp(shot.colorfulness, 0.35, 0.6)), "colourful"),
        Look::Grey => word(tag("grey", ramp(shot.colorfulness, 0.12, 0.04)), "hardly any colour"),
        Look::Fast => word(tag("fast", ramp(shot.motion, 0.3, 0.6)), "a lot of movement"),
        Look::Calm => word(tag("calm", ramp(shot.motion, 0.25, 0.08)), "little movement"),
        Look::Face => match shot.faces.len() {
            0 => (0.0, String::new()),
            1 => word(1.0, "a face"),
            n => word(1.0, &format!("{n} faces")),
        },
        Look::Faces => word(if shot.faces.len() > 1 { 1.0 } else { 0.0 }, &format!("{} faces", shot.faces.len())),
        Look::Crowd => word(ramp(shot.faces.len() as f32, 3.0, 6.0), &format!("{} faces", shot.faces.len())),
        Look::CloseUp => word(
            if has(shot, "close face") || has(shot, "close up") { 1.0 } else { ramp(shot.faces.iter().map(|f| f[3]).fold(0.0, f32::max), 0.15, 0.3) },
            "a close view",
        ),
        Look::Wide => word(tag("wide", 0.0), "a wide view"),
        Look::Busy => word(tag("busy", 0.0), "a lot of detail"),
        Look::Sharp => word(ramp(shot.sharpness, 0.4, 0.8), "sharp"),
        Look::Blurry => word(ramp(shot.sharpness, 0.4, 0.15), "blurred"),
        Look::Camera(i) => {
            let (name, parts) = CAMERA[i];
            let ok = if parts.is_empty() { !camera.is_empty() && camera != "static" } else { parts.iter().all(|p| camera.contains(p)) };
            word(if ok { 1.0 } else { 0.0 }, name)
        }
        Look::Sky => word(tag("blue sky", 0.0), "blue sky"),
        Look::Water => word(tag("water", 0.0), "looks like water"),
        Look::Plants => word(if has(shot, "green") { 0.8 } else { 0.0 }, "much green"),
        Look::Sunset => word(if has(shot, "warm") && (has(shot, "orange") || has(shot, "red")) { 0.6 } else { 0.0 }, "warm orange light"),
        Look::Best => word(ramp(shot.score, 0.55, 0.85), "a good shot"),
        Look::Empty => word(if shot.faces.is_empty() { 0.8 } else { 0.0 }, "nobody to be seen"),
        // Whether someone speaks is known from the words, which the caller looks at.
        Look::Talk => word(if shot.faces.is_empty() { 0.0 } else { 1.0 }, "a face while someone speaks"),
        Look::Photo | Look::Sound | Look::Music | Look::Video | Look::Upright | Look::SlowMotion => (0.0, String::new()),
    }
}

/// What a look says about a whole file.
pub(super) fn fits_file(item: &MediaItem, look: Look) -> (f32, String) {
    let info = &item.info;
    match (look, item.kind) {
        (Look::Photo, MediaKind::Image) => (0.7, "a photo".into()),
        (Look::Video, MediaKind::Video) => (0.7, "video".into()),
        (Look::Sound, MediaKind::Audio) => (0.7, "sound".into()),
        (Look::Music, MediaKind::Audio) => match item.analysis.as_ref().filter(|a| a.beat_confidence.unwrap_or(0.0) > 0.35).and_then(|a| a.bpm) {
            Some(bpm) => (0.9, format!("{bpm:.0} beats a minute")),
            // Whether it is music is not known, only that someone could have meant it.
            None if item.transcript.is_none() => (0.5, "sound".into()),
            None => (0.0, String::new()),
        },
        (Look::Upright, MediaKind::Video | MediaKind::Image) if info.height > info.width => (0.9, "higher than wide".into()),
        (Look::SlowMotion, MediaKind::Video) if info.rate.fps() > 80.0 => (0.8, format!("{:.0} pictures a second", info.rate.fps())),
        _ => (0.0, String::new()),
    }
}

/// Every look a shot can have, in the order of [`slot`].
pub(super) const SLOTS: usize = 48;

/// Place of a look in the table of a shot.
pub(super) fn slot(look: Look) -> usize {
    match look {
        Look::Colour(i) => 28 + i,
        Look::Camera(i) => 36 + i,
        Look::Dark => 0,
        Look::Bright => 1,
        Look::Night => 2,
        Look::Day => 3,
        Look::Warm => 4,
        Look::Cool => 5,
        Look::Colourful => 6,
        Look::Grey => 7,
        Look::Fast => 8,
        Look::Calm => 9,
        Look::Face => 10,
        Look::Faces => 11,
        Look::Crowd => 12,
        Look::CloseUp => 13,
        Look::Wide => 14,
        Look::Busy => 15,
        Look::Sharp => 16,
        Look::Blurry => 17,
        Look::Sky => 18,
        Look::Water => 19,
        Look::Plants => 20,
        Look::Sunset => 21,
        Look::Best => 22,
        Look::Empty => 23,
        Look::Talk => 24,
        // Known for whole files only.
        Look::Photo | Look::Sound | Look::Music | Look::Video | Look::Upright | Look::SlowMotion => 25,
    }
}

/// How well a shot fits every look, 0 to 255, so that a search reads one number for each shot.
pub(super) fn table(shot: &Shot) -> [u8; SLOTS] {
    let mut t = [0u8; SLOTS];
    let mut set = |l: Look| t[slot(l)] = (fits(shot, l).0.clamp(0.0, 1.0) * 255.0).round() as u8;
    use Look::*;
    [
        Dark, Bright, Night, Day, Warm, Cool, Colourful, Grey, Fast, Calm, Face, Faces, Crowd, CloseUp, Wide, Busy, Sharp, Blurry, Sky, Water, Plants, Sunset, Best, Empty,
        Talk,
    ]
    .into_iter()
    .chain((0..COLOURS.len()).map(Colour))
    .chain((0..CAMERA.len()).map(Camera))
    .for_each(&mut set);
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_look_has_its_own_place() {
        let mut all: Vec<Look> = NAMES.iter().map(|n| n.1).filter(|l| slot(*l) != 25).collect();
        all.dedup();
        for a in &all {
            assert!(slot(*a) < SLOTS);
            assert!(all.iter().all(|b| a == b || slot(*a) != slot(*b)), "{a:?}");
        }
    }
}
