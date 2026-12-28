//! "Borrowed light", the film of the design pictures 01 to 16: 24 minutes and 6 seconds at 24 frames a second,
//! 7 chapters, 40 scenes, 30 tracks in the seven groups and 64 files of footage. The cut is fine where the pictures
//! look at it, around scene 21 and scene 33, and coarse elsewhere.

use serde_json::json;
use vv_core::edit::{ClipPatch, TrackPatch};
use vv_core::model::{Chapter, Scene, TrackKind, TrackRole};
use vv_core::{Command, Id, Rate};
use vv_engine::Session;

use super::media::{self, Kind, Look, Voice, Want, look};
use super::{Making, first_words, said_in};

pub const FPS: i64 = 24;
/// 24:06.
pub const FRAMES: i64 = 1446 * FPS;

/// A frame from minutes, seconds and frames.
pub const fn at(m: i64, s: i64, f: i64) -> i64 {
    (m * 60 + s) * FPS + f
}

pub const CHAPTERS: [&str; 7] = ["Light", "Water", "Leaf", "Wing", "Stone", "Sand", "Night"];

/// The scenes in their order: chapter, name, seconds, the air of the place, and the footage a coarse cut is made
/// from. A scene with no footage here has its cut written out below.
pub const SCENES: [(usize, &str, i64, &str, &[&str]); 40] = [
    (0, "The sun", 34, "Low hum", &["The sun"]),
    (0, "Distance", 42, "Low hum", &["Sun, far", "The sun"]),
    (0, "Arrival", 38, "Low hum", &["Earth, arriving"]),
    (0, "First ring", 30, "Low hum", &["First ring", "Earth, arriving"]),
    (0, "Blue planet", 36, "Low hum", &["Blue planet"]),
    (1, "Lake at dawn", 44, "Lake", &["Lake at dawn"]),
    (1, "Snow line", 36, "Lake", &["Snow line"]),
    (1, "Waves", 46, "Sea", &["Waves", "Waves, close"]),
    (1, "Fish", 40, "Sea", &["Fish", "Fish, below"]),
    (1, "Clouds", 38, "Sea", &["Clouds"]),
    (1, "River mouths", 34, "Lake", &["River mouths"]),
    (2, "Mist", 30, "Rain forest", &["Mist"]),
    (2, "Tea hills", 52, "Rain forest", &["Tea hills"]),
    (2, "Terraces", 36, "Rain forest", &["Terraces"]),
    (2, "Forest from above", 40, "Rain forest", &["Forest from above"]),
    (2, "Bud", 34, "Rain forest", &["Bud"]),
    (2, "Periwinkle", 38, "Rain forest", &["Periwinkle"]),
    (3, "Wren", 32, "River", &["Wren"]),
    (3, "Shrike", 28, "River", &["Shrike"]),
    (3, "Otters", 40, "River", &[]),
    (3, "Osprey", 36, "Pine wood", &[]),
    (3, "Heron", 34, "Reeds and water", &["Heron, still", "Heron, eye"]),
    (3, "Anhinga", 38, "Reeds and water", &["Anhinga"]),
    (3, "Open wings", 24, "Reeds and water", &["Anhinga, wings"]),
    (4, "Colosseum", 48, "Stone hall", &["Colosseum"]),
    (4, "Courtyard", 36, "Stone hall", &["Courtyard"]),
    (4, "Facade", 30, "Stone hall", &["Facade"]),
    (4, "Tower", 34, "Stone hall", &["Tower"]),
    (4, "Shadow lines", 32, "Stone hall", &["Shadow lines"]),
    (5, "Old river", 36, "Desert wind", &["Old river", "Dry river"]),
    (5, "Dry land", 34, "Desert wind", &["Dry land", "Ridge, wind"]),
    (5, "The dune", 52, "Desert wind", &["The dune", "Dune, wide"]),
    (5, "Walkers", 41, "Wind and steps", &[]),
    (5, "Spices", 38, "Market", &[]),
    (5, "Market", 30, "Market", &["Market, red", "Spices, row"]),
    (6, "Dusk", 26, "City at night", &["Dusk"]),
    (6, "City", 44, "City at night", &["City"]),
    (6, "Lights from above", 36, "City at night", &["Lights from above", "Earth at night"]),
    (6, "Morning again", 40, "Low hum", &["Morning again"]),
    (6, "More light", 9, "Low hum", &["The sun"]),
];

/// The cuts that are written out, by the number of the scene: name, frames, and where in its file it starts.
const CUTS: [(usize, &[(&str, i64, f64)]); 4] = [
    (20, &[("Otter, river", 216, 0.), ("Fish", 168, 2.), ("Otter, river", 192, 9.), ("Fish", 216, 10.), ("Otter, river", 168, 18.)]),
    (21, &[("Osprey, wide", 180, 4.), ("Osprey, turn", 166, 6.), ("Fish, below", 138, 2.), ("Osprey, eye", 132, 1.), ("Dead branch", 122, 3.), ("Shrike", 126, 8.)]),
    (33, &WALKERS),
    (34, &[("Spices, bowl", 192, 3.), ("Seeds", 144, 1.), ("Spices, row", 192, 2.), ("Market, red", 168, 4.), ("Spices, bowl", 216, 14.)]),
];

/// Scene 33 as the AI means to cut it. While it is at work the first five are in.
pub const WALKERS: [(&str, i64, f64); 9] = [
    ("Dune, wide", 144, 5.),
    ("Walkers, close", 120, 2.),
    ("Dry river", 132, 12.),
    ("Slope, shadow", 96, 1.),
    ("Walkers, far", 108, 3.),
    ("Sand, close", 96, 0.5),
    ("Footprints", 96, 1.),
    ("Last walker", 96, 2.),
    ("Into colour", 96, 1.),
];

const SKY: u32 = 0x9fc4e6;

/// The footage: name, the number in the name of its file, seconds, and how it is drawn. The file of "Osprey, turn"
/// is osprey-0412.mov. Three of them are still pictures.
pub const FOOTAGE: [(&str, u32, u32, Look); 64] = [
    ("Osprey, turn", 412, 22, look(Kind::Bird, SKY, 0xc3dbef, 0x4a3b2c, 2)),
    ("Osprey, wide", 411, 31, look(Kind::Bird, 0x8db6dc, 0xb8d3ea, 0x4a3b2c, 5)),
    ("Fish, below", 413, 18, look(Kind::Water, 0x2f7f8f, 0x0c2a3a, 0xc8d8d0, 3)),
    ("Otter, river", 409, 27, look(Kind::Water, 0x5f8f6a, 0x1f3a2c, 0x5a4030, 6)),
    ("Osprey, eye", 414, 12, look(Kind::Bird, 0xa9c9e6, 0xd2e3f2, 0x3a2e24, 8)),
    ("Dead branch", 415, 15, look(Kind::Bird, 0x9dbfe0, 0xc9dcee, 0x6a6058, 3)),
    ("Shrike", 407, 20, look(Kind::Bird, 0x93b98a, 0xc4dbb0, 0x8a8f96, 4)),
    ("Heron, still", 416, 34, look(Kind::Bird, 0x7fa39a, 0xb4cbc2, 0x7d8a96, 6)),
    ("Heron, eye", 417, 11, look(Kind::Bird, 0x86a8a0, 0xbdd2ca, 0x6d7a88, 9)),
    ("Anhinga", 419, 38, look(Kind::Bird, 0x6f9a7a, 0xa8c8a4, 0x1f2326, 10)),
    ("Wren", 405, 29, look(Kind::Bird, 0x8fb37a, 0xc6dca6, 0x7a5a3a, 12)),
    ("Fish", 410, 24, look(Kind::Water, 0x3f8fa0, 0x103040, 0xe0a040, 9)),
    ("Spices, bowl", 461, 26, look(Kind::Heaps, 0xd9a11e, 0xb8321e, 0xe07a1a, 2)),
    ("Seeds", 462, 14, look(Kind::Heaps, 0x8a5a2a, 0xc9a45a, 0x3a2a1a, 5)),
    ("Dune, wide", 451, 41, look(Kind::Dune, 0x7fb0e0, 0xf0d8b0, 0xd9a05a, 2)),
    ("Walkers, close", 453, 17, look(Kind::Dune, 0x8ab8e4, 0xf4dcb8, 0xc98a48, 7)),
    ("Dry river", 446, 33, look(Kind::Land, 0xcfe0ee, 0xf0dcb8, 0xb08a58, 4)),
    ("Slope, shadow", 454, 12, look(Kind::Dune, 0x6fa4dc, 0xe8cfa4, 0xb87a3a, 11)),
    ("Ridge, wind", 448, 21, look(Kind::Dune, 0x9cc2e8, 0xf6e2c0, 0xe0b070, 5)),
    ("The dune", 450, 36, look(Kind::Dune, 0x76aade, 0xf2d6a8, 0xd8983a, 3)),
    ("Spices, row", 463, 19, look(Kind::Heaps, 0xc8501e, 0xe0b020, 0x7a3a1a, 8)),
    ("Market, red", 464, 23, look(Kind::Heaps, 0xb0201a, 0xd8601e, 0x5a1a14, 3)),
    ("Dusk", 471, 28, look(Kind::Land, 0x2a3060, 0xf08a4a, 0x1a1a2a, 7)),
    ("Walkers, far", 455, 15, look(Kind::Dune, 0x84b4e2, 0xf0d4ac, 0xd09048, 9)),
    ("Otter, close", 408, 9, look(Kind::Water, 0x6a9a70, 0x243e30, 0x4a3426, 2)),
    ("Osprey, feet", 418, 8, look(Kind::Bird, 0xa4c6e4, 0xcfe0f0, 0x3e3026, 7)),
    ("Branch, wide", 420, 10, look(Kind::Land, 0xa8cbe8, 0xdcebf4, 0x3f5a36, 8)),
    ("Heron, feet", 421, 9, look(Kind::Water, 0x7a9a8a, 0x2a4038, 0x8a96a0, 4)),
    ("Map, the river", 431, 0, look(Kind::Paper, 0xe8dfc8, 0x2a5a8a, 0, 3)),
    ("Drawing, who eats whom", 432, 0, look(Kind::Paper, 0xf0ead8, 0x3a3a3a, 0, 6)),
    ("Photo, 1962", 433, 0, look(Kind::Land, 0xd8d8d8, 0xf0f0f0, 0x4a4a4a, 2)),
    ("Sand, close", 456, 10, look(Kind::Dune, 0xe8c890, 0xf0d8a8, 0xd8a860, 13)),
    ("Footprints", 457, 12, look(Kind::Dune, 0x90bce6, 0xf4e0bc, 0xc88a40, 15)),
    ("Last walker", 458, 14, look(Kind::Dune, 0x7aaee0, 0xf0d0a0, 0xcc8c3c, 17)),
    ("Into colour", 459, 11, look(Kind::Heaps, 0xd8981e, 0xc0401e, 0xe8b830, 11)),
    ("The sun", 301, 40, look(Kind::Space, 0x050506, 0xf0a030, 0, 4)),
    ("Sun, far", 302, 30, look(Kind::Space, 0x030304, 0xe8c070, 0, 1)),
    ("Earth, arriving", 303, 38, look(Kind::Space, 0x040408, 0, 0x2a5aa8, 5)),
    ("First ring", 304, 24, look(Kind::Space, 0x05050a, 0, 0x3a6ab8, 7)),
    ("Blue planet", 305, 36, look(Kind::Space, 0x04060c, 0, 0x2f66c0, 9)),
    ("Lake at dawn", 311, 44, look(Kind::Land, 0x7f9fd0, 0xf2c8b0, 0x3a5a7a, 2)),
    ("Snow line", 312, 36, look(Kind::Land, 0x9fc0e8, 0xe8f0f8, 0xf4f6fa, 5)),
    ("Waves", 313, 32, look(Kind::Water, 0x4a90b8, 0x103858, 0xe8f0f4, 14)),
    ("Waves, close", 314, 20, look(Kind::Water, 0x5aa0c8, 0x1a4868, 0xf0f6fa, 16)),
    ("Clouds", 315, 38, look(Kind::Land, 0x6fa0e0, 0xf4f8fc, 0xe8eef6, 10)),
    ("River mouths", 316, 34, look(Kind::Rows, 0x2a6a8a, 0x8ac0b0, 0xd8e8e0, 4)),
    ("Mist", 321, 30, look(Kind::Land, 0xc8d8d8, 0xe8f0ec, 0x4a6a4a, 6)),
    ("Tea hills", 322, 40, look(Kind::Rows, 0x2f6f2a, 0x8fc05a, 0xd8ecc8, 2)),
    ("Terraces", 323, 36, look(Kind::Rows, 0x3f7f3a, 0xa8cc6a, 0xe0f0d0, 6)),
    ("Forest from above", 324, 40, look(Kind::Rows, 0x1f4f24, 0x4f8f3a, 0xa8c8a0, 9)),
    ("Bud", 325, 34, look(Kind::Bird, 0x5f9f4a, 0xa8d08a, 0x3a7a2a, 14)),
    ("Periwinkle", 326, 38, look(Kind::Bird, 0x4f8f4a, 0x9fc88a, 0x7a6ad8, 16)),
    ("Colosseum", 341, 35, look(Kind::Wall, 0xc8a878, 0x2a1e16, 0x8fb8e0, 2)),
    ("Courtyard", 342, 36, look(Kind::Wall, 0xd8c8a8, 0x3a2e22, 0xa8c8e8, 5)),
    ("Facade", 343, 30, look(Kind::Wall, 0xb89878, 0x1e1812, 0x9fc0e4, 8)),
    ("Tower", 344, 34, look(Kind::Wall, 0xa89888, 0x2a2622, 0x7fa8d8, 11)),
    ("Shadow lines", 345, 32, look(Kind::Wall, 0xe0d0b0, 0x18140f, 0xc8d8e8, 14)),
    ("City", 472, 44, look(Kind::City, 0x101830, 0x3a2a4a, 0xf0c060, 3)),
    ("Lights from above", 473, 30, look(Kind::City, 0x04060c, 0x0a1020, 0xf0b040, 8)),
    ("Morning again", 475, 40, look(Kind::Land, 0x5f8fd0, 0xf8d0a0, 0x2a3a4a, 12)),
    ("Earth at night", 474, 25, look(Kind::Space, 0x020204, 0, 0x1a2a4a, 11)),
    ("Anhinga, wings", 422, 24, look(Kind::Bird, 0x78a080, 0xb0cca8, 0x16191c, 18)),
    ("Old river", 445, 28, look(Kind::Land, 0xb8d0e8, 0xf0e0c0, 0xc09860, 9)),
    ("Dry land", 447, 26, look(Kind::Land, 0xc0d4ea, 0xf4e4c4, 0xb88850, 13)),
];

/// The name of a file of footage without its ending: the first word of the name and its number.
pub fn stem(name: &str, number: u32) -> String {
    let word: String = name.chars().take_while(|c| c.is_alphanumeric()).collect();
    format!("{}-{number:04}", word.to_lowercase())
}

/// What is said: minutes, seconds, tenths, the line, and the name of its clip where the pictures show one.
pub const LINES: [(i64, i64, i64, &str, &str); 38] = [
    (0, 6, 0, "Eight minutes ago, this light was somewhere else.", ""),
    (0, 40, 0, "It left the surface of a star, and crossed a hundred and fifty million kilometres of almost nothing.", ""),
    (1, 20, 0, "Nothing to touch.", ""),
    (1, 26, 0, "Nothing to warm.", ""),
    (2, 0, 0, "And then, by chance, there was a planet in the way.", ""),
    (3, 10, 0, "The first thing it finds is water.", ""),
    (3, 50, 0, "Most of this world is covered in it, and water is dark.", ""),
    (4, 25, 0, "It keeps nearly all the light it is given.", ""),
    (4, 40, 0, "That light becomes heat.", ""),
    (5, 5, 0, "The heat becomes wind.", ""),
    (5, 12, 0, "The wind becomes waves.", ""),
    (6, 30, 0, "And rivers carry the mountains, one grain at a time, down to the sea.", ""),
    (7, 5, 0, "Then it finds something green.", ""),
    (7, 40, 0, "A leaf is a small machine that eats light.", ""),
    (8, 0, 0, "It takes air and water, and builds sugar.", ""),
    (8, 30, 0, "And from sugar, almost everything else.", ""),
    (9, 5, 0, "Every forest.", ""),
    (9, 40, 0, "Every field.", ""),
    (10, 15, 0, "Every flower that turns its face to be seen.", ""),
    (12, 21, 4, "The fish that ate the weed.", "The fish that"),
    (12, 25, 2, "The otter that ate the fish.", "The otter that"),
    (12, 33, 0, "The bird that ate the fish.", "The bird that"),
    (12, 47, 5, "Almost everything that moves, moves on borrowed light.", "Almost everything"),
    (13, 7, 5, "And the one that opens its wings, simply to be warm.", "And the one"),
    (14, 50, 0, "We learned to build with it.", ""),
    (15, 35, 0, "We cut windows for it.", ""),
    (16, 10, 0, "We raised walls to hold its shadow.", ""),
    (16, 50, 0, "For thousands of years we have been drawing with light, and calling it architecture.", ""),
    (18, 54, 0, "Some places get more than they can keep.", "Some places"),
    (19, 30, 0, "There, light is a weight.", "There, light"),
    (19, 44, 0, "You carry it on your shoulders, up a hill that moves.", "You carry it"),
    (20, 12, 0, "And at the bottom, someone has turned it into colour, and is selling it by the gram.", "And at the bottom"),
    (20, 25, 0, "Saffron, paprika, turmeric.", "Saffron, paprika"),
    (20, 33, 0, "Colour, sold by weight.", "Colour, sold"),
    (21, 36, 0, "Then the planet turns, and the light is gone.", ""),
    (22, 5, 0, "So we made our own.", ""),
    (22, 50, 0, "From far away, it looks as if the ground is remembering the sun.", ""),
    (23, 55, 0, "And eight minutes from here, more light is already on its way.", ""),
];

/// The same lines in Spanish, for the chapters that have them so far: the place in `LINES` and the line.
const SPANISH: [(usize, &str); 11] = [
    (19, "El pez que comió el alga."),
    (20, "La nutria que comió el pez."),
    (21, "El ave que comió el pez."),
    (22, "Casi todo lo que se mueve, se mueve con luz prestada."),
    (23, "Y la que abre las alas, solo para calentarse."),
    (28, "Algunos lugares reciben más de lo que pueden guardar."),
    (29, "Allí, la luz es un peso."),
    (30, "La llevas sobre los hombros, cuesta arriba por una colina que se mueve."),
    (31, "Y al pie, alguien la ha convertido en color, y la vende por gramos."),
    (32, "Azafrán, pimentón, cúrcuma."),
    (33, "Color, vendido al peso."),
];

/// The music of each chapter.
const MUSIC: [&str; 7] =
    ["First light, piano", "Still water, strings", "Green, harp and strings", "Borrowed light, strings", "Stone, low brass", "Dry season, low strings", "Made light, piano"];

/// The looks of single scenes: first scene, last scene, name, warmth and saturation.
const SCENE_LOOKS: [(usize, usize, &str, f64, f64); 7] = [
    (18, 20, "Cool river", -12., 4.),
    (21, 21, "Warm film", 14., 6.),
    (22, 22, "Warm film", 14., 6.),
    (23, 24, "Reed green", -4., 10.),
    (30, 32, "Dust", 10., -8.),
    (33, 33, "Dry gold", 18., 4.),
    (34, 35, "Spice", 8., 22.),
];

/// Clips over the main picture near scene 21: track, name, start and frames.
const OVER: [(&str, &str, i64, i64); 7] = [
    ("Second camera", "Otter, close", at(12, 23, 14), 100),
    ("Second camera", "Osprey, feet", at(12, 42, 10), 100),
    ("Second camera", "Branch, wide", at(12, 52, 10), 132),
    ("Second camera", "Heron, feet", at(13, 8, 0), 110),
    ("Maps, drawings", "Map, the river", at(12, 30, 0), 84),
    ("Maps, drawings", "Drawing, who eats whom", at(12, 47, 12), 104),
    ("Archive", "Photo, 1962", at(13, 0, 14), 90),
];

/// Marks with their notes: frame, name, note and colour.
const MARKS: [(i64, &str, &str, u8); 6] = [
    (at(3, 22, 0), "Too bright", "The lake burns out at the top. Bring the sky down.", 3),
    (at(10, 48, 0), "Music in", "Strings start with the chapter, not before it.", 5),
    (at(12, 36, 0), "Hold for the turn", "Let the bird finish the turn before the cut.", 2),
    (at(12, 47, 0), "Voice early", "Half a second later reads better.", 4),
    (at(17, 44, 0), "Name the valley", "Ask where this was filmed.", 6),
    (at(18, 52, 0), "Check the horizon", "It leans to the right.", 3),
];

/// The first frame of each scene, and the frame after the last.
pub fn starts() -> Vec<i64> {
    let mut out = vec![0];
    for s in SCENES {
        out.push(out[out.len() - 1] + s.2 * FPS);
    }
    out
}

/// The cut of a scene by its number from 1: name of the clip, frames, and the second in its file where it starts.
/// With `work` scene 33 holds only what the AI has put in so far.
pub fn cut(scene: usize, work: bool) -> Vec<(&'static str, i64, f64)> {
    if let Some((_, cuts)) = CUTS.iter().find(|c| c.0 == scene) {
        return cuts[..if work && scene == 33 { 5 } else { cuts.len() }].to_vec();
    }
    let (_, _, seconds, _, from) = SCENES[scene - 1];
    let frames = seconds * FPS;
    let count = (seconds + 7) / 8;
    (0..count)
        .map(|i| {
            let name = from[i as usize % from.len()];
            let long = if i == count - 1 { frames - frames / count * (count - 1) } else { frames / count };
            let room = FOOTAGE.iter().find(|f| f.0 == name).map_or(0., |f| f.2 as f64) - long as f64 / FPS as f64 - 0.5;
            (name, long, if room > 0. { (i * 5) as f64 % room } else { 0. })
        })
        .collect()
}

fn wants() -> Vec<(String, Want)> {
    let rate = Rate::new(24, 1);
    let mut out: Vec<(String, Want)> = FOOTAGE
        .iter()
        .map(|(name, number, seconds, look)| match seconds {
            0 => (format!("{}.png", stem(name, *number)), Want::Still { look: *look, size: (960, 540) }),
            _ => (format!("{}.mov", stem(name, *number)), Want::Film { look: *look, seconds: *seconds as f64, rate, size: (480, 270) }),
        })
        .collect();
    for (i, line) in LINES.iter().enumerate() {
        out.push((format!("voice-{:04}.wav", 501 + i), Want::Sound { voice: Voice::Speech, seconds: said_in(line.3), seed: 40 + i as u32 }));
    }
    let scenes = starts();
    for (i, _) in MUSIC.iter().enumerate() {
        let (first, last) = chapter(i);
        out.push((format!("music-{:04}.wav", 601 + i), Want::Sound { voice: Voice::Music, seconds: (scenes[last] - scenes[first - 1]) as f64 / FPS as f64 + 1., seed: 3 + i as u32 }));
    }
    for (i, _) in places().iter().enumerate() {
        out.push((format!("air-{:04}.wav", 701 + i), Want::Sound { voice: Voice::Place, seconds: 54., seed: 11 + i as u32 * 7 }));
    }
    out.extend(LIBRARY.iter().map(|(id, _)| (String::new(), Want::Library(id))));
    out
}

/// Sounds of the built-in library, with the names their clips get.
const LIBRARY: [(&str, &str); 6] = [
    ("sound/sea", "Sea, far"),
    ("sound/forest", "Birds, morning"),
    ("sound/wind", "Gust"),
    ("sound/underwater", "Under water"),
    ("sound/boom-distant", "Boom, far"),
    ("sound/impact-deep-soft", "Soft hit"),
];

/// The airs of places, each once.
fn places() -> Vec<&'static str> {
    let mut out: Vec<&str> = vec![];
    for s in SCENES {
        if !out.contains(&s.3) {
            out.push(s.3);
        }
    }
    out
}

/// The first and the last scene of a chapter, counted from 1.
fn chapter(i: usize) -> (usize, usize) {
    let first = SCENES.iter().position(|s| s.0 == i).unwrap_or(0);
    (first + 1, first + SCENES.iter().filter(|s| s.0 == i).count())
}

/// The footage, the voices, the music and the sounds of the film, made if they are not there yet.
pub fn files() -> Result<Vec<std::path::PathBuf>, String> {
    media::make(&media::folder().join("borrowed-light"), &wants())
}

pub fn build(session: &Session, work: bool) -> Result<(), String> {
    let files = files()?;
    let library: Vec<String> = files[files.len() - LIBRARY.len()..].iter().map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()).collect();
    let mut m = Making::new(session, "Borrowed light", (1920, 1080), Rate::new(24, 1), &files)?;
    let scenes = starts();

    let mut footage = std::collections::HashMap::new();
    for (name, number, ..) in FOOTAGE {
        footage.insert(name, m.name(&stem(name, number), name)?);
    }

    m.run(Command::SetScenes {
        sequence: m.s.sequence,
        chapters: CHAPTERS.iter().enumerate().map(|(i, name)| Chapter { id: 1 + i as Id, name: name.to_string() }).collect(),
        scenes: SCENES
            .iter()
            .enumerate()
            .map(|(i, s)| Scene { id: 100 + i as Id, name: s.1.into(), start: scenes[i], duration: s.2 * FPS, chapter: Some(1 + s.0 as Id), note: note(i + 1).into() })
            .collect(),
    })?;

    // Pictures, from the lowest track up. The main picture is the top row of its group, as in the timeline.
    for name in ["Pictures 6", "Pictures 5"] {
        m.lane(TrackRole::Picture, name)?;
    }
    let mut over = std::collections::HashMap::new();
    for name in ["Archive", "Maps, drawings", "Second camera"] {
        over.insert(name, m.lane(TrackRole::Picture, name)?);
    }
    let main = m.lane(TrackRole::Picture, "Main")?;
    for scene in 1..=SCENES.len() {
        let mut at = scenes[scene - 1];
        for (name, frames, from) in cut(scene, work) {
            let id = m.place(main, footage[name], name, at, frames, from)?;
            if name == "Osprey, turn" {
                m.run(Command::UpdateClips { ids: vec![id], patch: Box::new(ClipPatch { note: Some("The best turn of the day.".into()), ..Default::default() }) })?;
            }
            at += frames;
        }
    }
    for (track, name, start, frames) in OVER {
        m.place(over[track], footage[name], name, start, frames, 0.)?;
    }

    let looks = [m.lane(TrackRole::Look, "Scene looks")?, m.lane(TrackRole::Look, "Chapter looks")?, m.lane(TrackRole::Look, "Film look")?];
    for (first, last, name, warmth, saturation) in SCENE_LOOKS {
        if !(work && first == 33) {
            m.grade(looks[0], scenes[first - 1], scenes[last] - scenes[first - 1], name, warmth, saturation)?;
        }
    }
    for (i, (name, warmth)) in [("Cold black", -10.), ("Blue hour", -16.), ("Green", -2.), ("Feather", 4.), ("Stone", 6.), ("Heat", 12.), ("Night", -8.)].into_iter().enumerate() {
        let (first, last) = chapter(i);
        m.grade(looks[1], scenes[first - 1], scenes[last] - scenes[first - 1], name, warmth, 0.)?;
    }
    m.grade(looks[2], 0, FRAMES, "Film look", 2., -4.)?;

    let titles: Vec<Id> = ["Names", "Numbers", "Chapters", "Name of the film", "Credits"].into_iter().map(|n| m.lane(TrackRole::Title, n)).collect::<Result<_, _>>()?;
    let small = |text: &str| json!({"text": text, "font": "Geist", "weight": 600, "size": 54});
    let line = || ("rectangle", "Line", json!({"size": [120, 3], "color": "#ffffff"}), json!({"position": [-700, 372]}));
    for (text, start, frames) in [("Wren", at(10, 50, 0), 130), ("Shrike", at(11, 22, 0), 130), ("Otter", at(11, 50, 0), 130), ("Osprey", at(12, 31, 0), 130), ("Heron", at(13, 6, 0), 130), ("Anhinga", at(13, 40, 0), 130)] {
        m.title(titles[0], start, frames, text, vec![line(), ("title", text, small(text), json!({"position": [-560, 420]}))])?;
    }
    m.title(titles[1], at(20, 24, 0), 132, "By the gram", vec![line(), ("title", "By the gram", small("By the gram"), json!({"position": [-500, 420]}))])?;
    for (i, name) in CHAPTERS.into_iter().enumerate() {
        let large = json!({"text": name, "font": "Geist", "weight": 700, "size": 150, "tracking": 120});
        let glow = json!({"size": [520, 2], "color": "#ffffffc0"});
        m.title(titles[2], scenes[chapter(i).0 - 1] + FPS, 4 * FPS, name, vec![("rectangle", &format!("{name}, line of light"), glow, json!({"position": [0, 110]})), ("title", name, large, json!({}))])?;
    }
    let head = json!({"text": "Borrowed light", "font": "Geist", "weight": 700, "size": 130});
    m.title(titles[3], at(2, 30, 0), 6 * FPS, "Borrowed light", vec![("title", "Borrowed light", head, json!({}))])?;
    let end = json!({"text": "Borrowed light\nA film about where light goes", "font": "Geist", "weight": 500, "size": 60});
    m.title(titles[4], FRAMES - 8 * FPS, 8 * FPS, "Credits", vec![("title", "Credits", end, json!({}))])?;

    // What is said, as captions and as the voice.
    let said: Vec<(i64, i64, &str)> = LINES.iter().map(|(min, s, tenth, text, _)| (at(*min, *s, 0) + tenth * FPS / 10, (said_in(text) * FPS as f64) as i64, *text)).collect();
    m.captions("English", &said, json!({}))?;
    let spanish: Vec<(i64, i64, &str)> = SPANISH.iter().map(|(i, text)| (said[*i].0, said[*i].1, *text)).collect();
    m.captions("Spanish", &spanish, json!({}))?;
    if let Some(id) = m.s.project.active().tracks_of(TrackKind::Caption).last().map(|t| t.id) {
        m.run(Command::UpdateTrack { id, patch: TrackPatch { hidden: Some(true), ..Default::default() } })?;
    }
    let voice = m.lane(TrackRole::Voice, "Narration")?;
    m.lane(TrackRole::Voice, "Narration, second take")?;
    for (i, (start, frames, text)) in said.iter().enumerate() {
        let name = if LINES[i].4.is_empty() { first_words(text, 3) } else { LINES[i].4.to_string() };
        let file = m.name(&format!("voice-{:04}", 501 + i), &name)?;
        m.place(voice, file, &name, *start, *frames, 0.)?;
    }

    let music = [m.lane(TrackRole::Music, "Music")?, m.lane(TrackRole::Music, "Music 2")?, m.lane(TrackRole::Music, "Stings")?];
    for (i, name) in MUSIC.into_iter().enumerate() {
        let (first, last) = chapter(i);
        let file = m.name(&format!("music-{:04}", 601 + i), name)?;
        m.place(music[i % 2], file, name, scenes[first - 1], scenes[last] - scenes[first - 1], 0.)?;
    }

    let sound: Vec<Id> = ["Air", "Air 2", "Water", "Birds", "Wind", "Hits", "Hits 2", "Room", "Low"].into_iter().map(|n| m.lane(TrackRole::Sound, n)).collect::<Result<_, _>>()?;
    let airs: Vec<Id> = places().into_iter().enumerate().map(|(i, name)| m.name(&format!("air-{:04}", 701 + i), name)).collect::<Result<_, _>>()?;
    for (i, s) in SCENES.iter().enumerate() {
        // The AI has not reached the sound of its scene yet.
        if !(work && i + 1 == 33) {
            let air = places().iter().position(|p| *p == s.3).unwrap_or(0);
            m.place(sound[i % 2], airs[air], s.3, scenes[i], s.2 * FPS, 0.)?;
        }
    }
    // Short sounds of the library where their chapters are: sea, birds, wind and water, and a hit under each name.
    for (which, track, first, last, every) in [(0, 2, 6, 11, 31), (1, 3, 12, 24, 23), (2, 4, 30, 33, 19), (3, 2, 9, 9, 17)] {
        let Ok(file) = m.file(&library[which]) else { continue };
        let long = m.s.project.media(file).map_or(4., |f| f.info.duration);
        let frames = ((long * FPS as f64) as i64).clamp(FPS, 12 * FPS);
        let mut start = scenes[first - 1] + 3 * FPS;
        while start + frames < scenes[last] {
            m.place(sound[track], file, LIBRARY[which].1, start, frames, 0.)?;
            start += every * FPS;
        }
    }
    for i in 0..CHAPTERS.len() {
        for (which, track) in [(4, 5), (5, 6)] {
            let Ok(file) = m.file(&library[which]) else { continue };
            let long = m.s.project.media(file).map_or(2., |f| f.info.duration);
            m.place(sound[track], file, LIBRARY[which].1, scenes[chapter(i).0 - 1] + FPS + which as i64 * 6, ((long * FPS as f64) as i64).clamp(12, 6 * FPS), 0.)?;
        }
    }

    for (frame, name, note, color) in MARKS {
        m.run(Command::AddMarker { sequence: m.s.sequence, frame, name: name.into(), note: note.into(), color, duration: 0 })?;
    }
    m.tidy()?;
    m.finish(session, "Build Borrowed light")
}

/// What the scene is for, where someone has written it down.
fn note(scene: usize) -> &'static str {
    match scene {
        20 => "Otter and fish take turns. End on the otter.",
        21 => "Bird, fish, bird. End on the eye.",
        32 => "One long look at the dune before anyone walks on it.",
        33 => "Walkers on the dune. Nine shots, cut to the voice.",
        34 => "Colour after all that sand.",
        _ => "",
    }
}
