//! Title, chapter and end cards made from the text generator, or from the library when its presets are set.

use super::kit::{keyed, map};
use super::presets::{Layers, presets};
use crate::Toolbox;
use vv_core::edit::NewClip;
use vv_core::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Card {
    Title,
    Chapter,
    End,
    LowerThird,
    /// A sentence on a plain ground, where no picture fits it.
    Say,
    /// The headline of a report, on a band along the lower edge.
    Band,
}

struct Type {
    font: &'static str,
    weight: f64,
    size: f64,
    tracking: f64,
    upper: bool,
    enter: &'static str,
    by: &'static str,
}

fn type_for(style: &str) -> Type {
    let t = |font, weight, size, tracking, upper, enter, by| Type { font, weight, size, tracking, upper, enter, by };
    match style {
        "documentary" => t("Instrument Serif", 400.0, 176.0, 0.0, false, "blur", "char"),
        "trailer" => t("Bebas Neue", 700.0, 230.0, 90.0, true, "stomp", "word"),
        "vlog" => t("Syne", 700.0, 140.0, -10.0, false, "pop", "word"),
        "music_video" => t("Syne", 800.0, 170.0, 0.0, true, "glitch", "char"),
        "social" => t("Anton", 700.0, 150.0, 0.0, true, "pop", "word"),
        "interview" => t("Playfair Display", 600.0, 132.0, 0.0, false, "fade", "line"),
        "product" => t("Geist", 600.0, 138.0, -20.0, false, "rise", "word"),
        _ => t("Space Grotesk", 600.0, 144.0, -10.0, false, "mask_up", "word"),
    }
}

/// How large type should be for this frame, 1 at 1920 by 1080.
pub(crate) fn unit(s: &SequenceSettings) -> f64 {
    let (w, h) = (s.width as f64, s.height as f64);
    if h > w { w / 1080.0 * 0.78 } else { (w / 1920.0).min(h / 1080.0) }
}

/// The largest size up to `size` at which the text fits `width` in at most `lines` lines.
fn fit(text: &str, size: f64, width: f64, lines: f64) -> f64 {
    let n = text.chars().count().max(1) as f64;
    let longest = text.split_whitespace().map(|w| w.chars().count()).max().unwrap_or(1) as f64;
    let need = (n / lines).max(longest).max(1.0);
    size.min(width / (need * 0.54)).round().max(8.0)
}

/// Layers of a card, lowest first, starting at frame 0.
pub(crate) fn card(kind: Card, style: &str, text: &str, sub: &str, s: &SequenceSettings, frames: i64) -> Layers {
    let (w, h, u, fps) = (s.width as f64, s.height as f64, unit(s), s.rate.fps());
    let ty = type_for(style);
    let frames = frames.max(1);
    let secs = |v: f64| Value::Num((v * fps).round().clamp(1.0, (frames as f64 / 2.0).max(1.0)));
    let clip = |name: &str, kind: &str, params: ParamMap, transform: ParamMap| NewClip {
        name: name.into(),
        duration: Some(frames),
        params,
        transform,
        ..NewClip::new(Content::Generator { kind: kind.into() }, 0)
    };
    let shade = |from: f64| {
        let f = ((0.5 * fps) as i64).min(frames / 3).max(1);
        let keys = [(0, 0.0.into(), Ease::EaseInOut), (f, from.into(), Ease::Linear), (frames - 1 - f, from.into(), Ease::EaseInOut), (frames - 1, 0.0.into(), Ease::Linear)];
        let mut t = ParamMap::new();
        t.insert("opacity".into(), if frames > 4 { keyed(keys) } else { from.into() });
        clip("Shade", "solid", map([("color", "#000000".into())]), t)
    };
    let writing = |text: &str, size: f64, wrap: f64, extra: Vec<(&str, Value)>| {
        let mut p = map([
            ("text", text.into()),
            ("font", ty.font.into()),
            ("weight", ty.weight.into()),
            ("size", size.into()),
            ("tracking", ty.tracking.into()),
            ("line_height", 1.05.into()),
            ("wrap", wrap.round().into()),
            ("case", if ty.upper { "upper" } else { "none" }.into()),
            ("shadow_blur", (26.0 * u).round().into()),
            ("shadow_color", "#00000090".into()),
            ("anim_in", ty.enter.into()),
            ("anim_by", ty.by.into()),
            ("anim_out", "fade".into()),
            ("anim_in_time", secs(if ty.enter == "stomp" { 0.35 } else { 0.9 })),
            ("anim_out_time", secs(0.5)),
        ]);
        p.extend(extra.into_iter().map(|(k, v)| (k.to_string(), Param::from(v))));
        p
    };
    let small = |text: &str, size: f64, wrap: f64, align: &str| {
        writing(
            text,
            size,
            wrap,
            vec![("font", "Geist".into()), ("weight", 500.0.into()), ("tracking", 180.0.into()), ("case", "upper".into()), ("align", align.into()), ("anim_in", "fade".into()), ("anim_by", "all".into()), ("anim_in_time", secs(1.2))],
        )
    };
    let at = |x: f64, y: f64| map([("position", Value::from([x.round(), y.round()]))]);
    let wide = w * 0.84;
    match kind {
        Card::Title => {
            let size = fit(text, ty.size * u, wide, 2.0);
            let mut v = vec![(0, shade(38.0)), (1, clip("Title", "title", writing(text, size, wide, vec![]), at(0.0, if sub.is_empty() { 0.0 } else { -size * 0.2 })))];
            if !sub.is_empty() {
                let lines = (text.chars().count() as f64 * size * 0.5 / wide).ceil().max(1.0);
                v.push((2, clip("Subtitle", "title", small(sub, fit(sub, 34.0 * u, wide * 0.8, 2.0), wide, "center"), at(0.0, size * (0.45 + 0.5 * lines)))));
            }
            v
        }
        Card::Chapter => {
            let size = fit(text, ty.size * 0.62 * u, wide * 0.8, 2.0);
            let mut v = vec![(0, shade(26.0)), (1, clip("Chapter", "title", writing(text, size, wide, vec![]), at(0.0, 0.0)))];
            if !sub.is_empty() {
                v.push((2, clip("Chapter number", "title", small(sub, 28.0 * u, wide, "center"), at(0.0, -size * 0.95))));
            }
            v
        }
        Card::End => {
            let size = fit(text, ty.size * 0.66 * u, wide, 2.0);
            let calm = vec![("anim_in", Value::from("fade")), ("anim_by", "all".into()), ("anim_in_time", secs(1.0))];
            let mut v = vec![(0, clip("End title", "title", writing(text, size, wide, calm), at(0.0, 0.0)))];
            if !sub.is_empty() {
                // A list of credits stands under its heading, and both together in the middle.
                let line = 32.0 * u * 1.3;
                let tall = line * sub.lines().count().max(1) as f64;
                let all = size * 1.4 + tall;
                let list = tall > line;
                if list && let Some((_, head)) = v.first_mut() {
                    head.transform = at(0.0, (size - all) / 2.0);
                }
                v.push((1, clip("End line", "title", small(sub, 32.0 * u, wide, "center"), at(0.0, if list { (all - tall) / 2.0 } else { size * 0.9 }))));
            }
            v
        }
        Card::Say => {
            let wrap = w * if h > w { 0.8 } else { 0.72 };
            // Long sentences get more lines before they get smaller.
            let lines = if h > w { 6.0 } else { 3.0 };
            let size = fit(text, ty.size * if h > w { 0.95 } else { 0.62 } * u, wrap, lines).max(40.0 * u);
            let calm = vec![("shadow_blur", 0.0.into()), ("case", "none".into()), ("tracking", 0.0.into()), ("line_height", 1.15.into()), ("anim_in", "fade".into()), ("anim_by", "word".into())];
            vec![(0, clip("Sentence", "title", writing(text, size, wrap, calm), at(0.0, 0.0)))]
        }
        Card::LowerThird | Card::Band => {
            let wrap = wide * 0.62;
            let x = -w / 2.0 + w * 0.07 + wrap / 2.0;
            let size = fit(text, 62.0 * u, wrap, 1.0);
            let y = h * if h > w { 0.24 } else { 0.31 };
            let name = vec![("align", Value::from("left")), ("anim_in", "slide_right".into()), ("anim_by", "all".into()), ("anim_in_time", secs(0.5)), ("case", "none".into()), ("font", "Geist".into()), ("weight", 700.0.into()), ("tracking", 0.0.into())];
            let mut v = vec![(0, clip("Name", "title", writing(text, size, wrap, name), at(x, y)))];
            if !sub.is_empty() {
                let mut p = small(sub, 30.0 * u, wrap, "left");
                p.insert("tracking".into(), 40.0.into());
                p.insert("case".into(), "none".into());
                v.push((1, clip("Role", "title", p, at(x, y + size * 0.95))));
            }
            v
        }
    }
}

/// The same words with a dark veil under them, for a picture that may be bright or busy.
pub(crate) fn on_shade(layers: Layers, s: &SequenceSettings, frames: i64) -> Layers {
    let veil = card(Card::Title, "", " ", "", s, frames).into_iter().next();
    veil.into_iter().chain(layers.into_iter().map(|(t, c)| (t + 1, c))).collect()
}

/// A card from the library that fits the words, or the built-in one. Returns its name and layers.
pub(crate) fn make(kind: Card, style: &str, text: &str, sub: &str, project: &Project, sequence: Id, s: &SequenceSettings, frames: i64, tools: &dyn Toolbox) -> (String, Layers) {
    if let Some(p) = presets().filter(|_| kind != Card::Say) {
        if kind == Card::Band {
            // "Breaking" is a claim, so the band says "News".
            let values = [("tag", "News"), ("headline", text), ("detail", sub)].map(|(k, v)| (k.to_string(), v.to_string()));
            if let Some(l) = (p.title)("news-headline", project, sequence, frames, &values).filter(|l| !l.is_empty()) {
                return ("news-headline".into(), l);
            }
        }
        let what = match kind {
            Card::Title => "title",
            Card::Chapter => "chapter",
            Card::End => "end card",
            Card::LowerThird => "lower third",
            Card::Say | Card::Band => "",
        };
        for (id, name) in tools.find("title", &format!("{} {what}", style.replace('_', " "))).into_iter().take(3) {
            let values: Vec<(String, String)> = (p.fields)(&id).into_iter().enumerate().map(|(i, (k, _, _))| (k, [text, sub].get(i).copied().unwrap_or("").to_string())).collect();
            if let Some(l) = (p.title)(&id, project, sequence, frames, &values).filter(|l| !l.is_empty() && l.iter().all(|(t, _)| *t < 6)) {
                return (name, l);
            }
        }
    }
    (String::new(), card(kind, style, text, sub, s, frames))
}
