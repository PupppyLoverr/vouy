//! Sample films. Each is built when it is opened, so it can be changed freely. One is made from photographs, the others
//! are drawn.

use std::sync::{Arc, OnceLock};

use gpui::{App, Image, ImageFormat};
use serde_json::json;
use vv_core::edit::CaptionLine;
use vv_core::{Command, ParamMap, Rate};
use vv_engine::Session;

use crate::commands::complain;
pub use crate::script::{Script, begin, params};
use crate::state::{Page, app};

pub struct Sample {
    pub name: &'static str,
    pub note: &'static str,
    poster: &'static [u8],
    build: fn(&Session) -> Result<(), String>,
}

macro_rules! poster {
    ($name:literal) => {
        include_bytes!(concat!("../assets/posters/", $name, ".jpg"))
    };
}

pub const ALL: [Sample; 4] = [
    Sample { name: "One day", note: "0:46", poster: poster!("one-day"), build: crate::one_day::build },
    Sample { name: "Opening titles", note: "0:12", poster: poster!("opening-titles"), build: titles },
    Sample { name: "Vertical story", note: "0:06", poster: poster!("vertical-story"), build: story },
    Sample { name: "Numbers and shapes", note: "0:10", poster: poster!("numbers"), build: numbers },
];

impl Sample {
    /// A frame of the film. The window keeps it by its number, so it is read once.
    pub fn poster(&self) -> Arc<Image> {
        static POSTERS: OnceLock<Vec<Arc<Image>>> = OnceLock::new();
        let all = POSTERS.get_or_init(|| ALL.iter().map(|s| Arc::new(Image::from_bytes(ImageFormat::Jpeg, s.poster.to_vec()))).collect());
        all[ALL.iter().position(|s| s.name == self.name).unwrap_or(0)].clone()
    }
}

/// Makes a sample as a new film and shows it.
pub fn open(i: usize, cx: &mut App) {
    app(cx).update(cx, |s, cx| {
        s.run(
            move |s| (ALL[i].build)(s),
            |s, r, cx| match r {
                Ok(()) => s.set_page(Page::Editor, cx),
                Err(e) => complain(e, cx),
            },
            cx,
        )
    });
}

fn titles(session: &Session) -> Result<(), String> {
    let mut s = begin(session, "Opening titles", 1920, 1080, Rate::new(24, 1));
    let cards = [
        (
            "A film by",
            "Somebody you know",
            json!({"color": "#1a2a6c", "color2": "#b21f1f", "color3": "#fdbb2d", "color4": "#0b0b12", "seed": 3, "speed": 0.35}),
        ),
        (
            "Shot on",
            "Four quiet mornings",
            json!({"color": "#0f3443", "color2": "#34e89e", "color3": "#0b486b", "color4": "#05070a", "seed": 8, "speed": 0.35}),
        ),
        (
            "With music from",
            "The room next door",
            json!({"color": "#41295a", "color2": "#2f0743", "color3": "#e94057", "color4": "#08060d", "seed": 12, "speed": 0.35}),
        ),
    ];
    let mut before = None;
    for (i, (small, large, ground)) in cards.into_iter().enumerate() {
        let at = i as i64 * 96;
        let g = s.draw(0, at, 96, "mesh", ground, json!({}))?;
        if let Some(b) = before.replace(g) {
            s.blend(0, b, g, "cross_dissolve", 16)?;
        }
        let quiet = json!({"text": small, "font": "Geist", "weight": 500, "size": 40, "tracking": 40, "color": "#ffffffb0", "anim_in": "fade", "anim_out": "fade", "anim_by": "word"});
        s.draw(1, at + 10, 74, "title", quiet, json!({"position": [0, -86]}))?;
        let loud = json!({"text": large, "font": "Instrument Serif", "weight": 400, "size": 150, "anim_in": "rise", "anim_out": "fade", "anim_by": "word", "anim_in_time": 26});
        s.draw(2, at + 18, 68, "title", loud, json!({"position": [0, 20]}))?;
        s.marker(at, small, 1 + i as u8)?;
    }
    s.finish(session, "Build the sample")
}

fn story(session: &Session) -> Result<(), String> {
    let mut s = begin(session, "Vertical story", 1080, 1920, Rate::new(30, 1));
    let lines = [("Three things", "#ff5f6d", "#ffc371"), ("nobody tells you", "#2193b0", "#6dd5ed"), ("about editing", "#8e2de2", "#4a00e0")];
    let mut before = None;
    for (i, (text, a, b)) in lines.into_iter().enumerate() {
        let at = i as i64 * 60;
        let g = s.draw(0, at, 60, "gradient", json!({"color": a, "color2": b, "angle": 60}), json!({}))?;
        if let Some(l) = before.replace(g) {
            s.blend(0, l, g, "push", 12)?;
        }
        let big = json!({"text": text, "font": "Geist", "weight": 800, "size": 150, "wrap": 900, "line_height": 1.0, "anim_in": "pop", "anim_out": "scale", "anim_by": "word"});
        s.draw(1, at + 4, 52, "title", big, json!({"rotation": if i % 2 == 0 { -3 } else { 3 }}))?;
    }
    let bar = json!({"progress": {"value": 0, "keys": [{"t": 0, "v": 0.0}, {"t": 179, "v": 1.0}]}, "size": [900, 14]});
    s.draw(2, 0, 180, "progress", bar, json!({"position": [0, -820]}))?;
    let say = ["Start with the sound.", "Cut on the movement, not after it.", "Leave the first idea on the timeline."];
    let lines = say.iter().enumerate().map(|(i, t)| CaptionLine { start: 6 + i as i64 * 60, duration: 50, text: t.to_string(), words: vec![] }).collect();
    s.run(Command::SetCaptions { sequence: s.sequence, track: None, name: None, lines, style: ParamMap::new() })?;
    s.finish(session, "Build the sample")
}

fn numbers(session: &Session) -> Result<(), String> {
    let mut s = begin(session, "Numbers and shapes", 1920, 1080, Rate::new(25, 1));
    s.draw(0, 0, 250, "solid", json!({"color": "#101214"}), json!({}))?;
    s.draw(1, 0, 250, "grid", json!({"style": "dots", "size": 60, "color": "#ffffff24", "width": 3}), json!({}))?;
    let count = json!({"from": 0, "to": 12480, "size": 220, "progress": {"value": 0, "keys": [{"t": 0, "v": 0.0, "ease": "expo_out"}, {"t": 60, "v": 1.0}]}});
    s.draw(2, 10, 110, "counter", count, json!({"position": [0, -60]}))?;
    s.draw(
        3,
        16,
        104,
        "title",
        json!({"text": "frames cut this week", "size": 44, "weight": 500, "color": "#ffffffa0", "anim_in": "fade"}),
        json!({"position": [0, 90]}),
    )?;
    let chart = json!({"style": "bars", "values": "12, 30, 45, 28, 64, 80", "labels": "Mon, Tue, Wed, Thu, Fri, Sat", "progress": {"value": 0, "keys": [{"t": 0, "v": 0.0, "ease": "expo_out"}, {"t": 45, "v": 1.0}]}});
    s.draw(2, 130, 120, "chart", chart, json!({}))?;
    let ring = json!({"size": [120, 120], "color": "#00000000", "stroke_color": "#6ea8ff", "stroke": 10, "trim": {"value": 0, "keys": [{"t": 0, "v": 0.0, "ease": "ease_in_out"}, {"t": 50, "v": 1.0}]}});
    s.draw(4, 130, 120, "ellipse", ring, json!({"position": [700, -360]}))?;
    s.marker(0, "Counter", 5)?;
    s.marker(130, "Chart", 6)?;
    s.finish(session, "Build the sample")
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_engine::Folders;

    #[test]
    fn every_sample_can_be_built() {
        let dir = std::env::temp_dir().join(format!("vv-samples-{}", std::process::id()));
        let session = Session::new(Folders::inside(&dir));
        for s in &ALL {
            (s.build)(&session).unwrap_or_else(|e| panic!("{}: {e}", s.name));
            let p = session.project();
            let f = p.active();
            assert!(f.duration() > 100, "{}", s.name);
            assert_eq!(crate::names::length_name(f.settings.rate.seconds(f.duration())), s.note, "{}: the length on its card", s.name);
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}
