//! Named settings of the core transitions with a sound that suits each.

use crate::kit::{map, words};
use crate::{Asset, Kind};
use vv_core::ParamMap;

struct Preset {
    id: &'static str,
    name: &'static str,
    category: &'static str,
    tags: &'static str,
    kind: &'static str,
    /// Frames at 30 frames per second.
    length: i64,
    /// Without "sound/". Empty for quiet ones.
    sound: &'static str,
    make: fn() -> ParamMap,
}

#[allow(clippy::too_many_arguments)]
const fn t(
    id: &'static str,
    name: &'static str,
    category: &'static str,
    tags: &'static str,
    kind: &'static str,
    length: i64,
    sound: &'static str,
    make: fn() -> ParamMap,
) -> Preset {
    Preset { id, name, category, tags, kind, length, sound, make }
}

static PRESETS: &[Preset] = &[
    t("soft-dissolve", "Soft dissolve", "Basic", "fade gentle calm", "cross_dissolve", 24, "", || map! {}),
    t("long-dissolve", "Long dissolve", "Basic", "fade slow time passing", "cross_dissolve", 60, "", || map! {}),
    t("dip-to-black", "Dip to black", "Basic", "fade chapter end", "dip_to_color", 30, "", || map! { color: "#000000" }),
    t("dip-to-white", "Dip to white", "Basic", "fade memory bright", "dip_to_color", 24, "whoosh-soft", || map! { color: "#ffffff" }),
    t("film-dissolve", "Film dissolve", "Basic", "bright additive glow", "additive_dissolve", 28, "", || map! {}),
    t("blur-through", "Blur through", "Basic", "soft focus dream", "blur_dissolve", 22, "whoosh-soft", || map! { radius: 70.0 }),
    t("light-first", "Bright parts first", "Basic", "luma fade", "luma_fade", 28, "", || map! { softness: 0.25 }),
    t("dark-first", "Dark parts first", "Basic", "luma fade shadow", "luma_fade", 28, "", || map! { softness: 0.25, invert: true }),
    t("push-left", "Push left", "Movement", "move slide next", "push", 16, "whoosh-fast", || map! { direction: "left", blur: 0.7 }),
    t("push-right", "Push right", "Movement", "move slide back", "push", 16, "whoosh-fast", || map! { direction: "right", blur: 0.7 }),
    t("push-up", "Push up", "Movement", "move vertical feed scroll", "push", 14, "whoosh-fast", || map! { direction: "up", blur: 0.7 }),
    t("push-down", "Push down", "Movement", "move vertical", "push", 14, "whoosh-fast", || map! { direction: "down", blur: 0.7 }),
    t("card-over", "Slide over", "Movement", "card stack shadow", "slide", 18, "whoosh-soft", || map! { direction: "left", shadow: 0.7 }),
    t("card-up", "Slide up over", "Movement", "card sheet stack", "slide", 18, "whoosh-soft", || map! { direction: "up", shadow: 0.7 }),
    t("whip-left", "Whip pan left", "Movement", "fast travel energy blur", "whip", 10, "whoosh-whip", || map! { direction: "left", blur: 1.4 }),
    t("whip-right", "Whip pan right", "Movement", "fast travel energy blur", "whip", 10, "whoosh-whip", || map! { direction: "right", blur: 1.4 }),
    t("whip-up", "Whip tilt up", "Movement", "fast travel energy blur", "whip", 10, "whoosh-whip", || map! { direction: "up", blur: 1.4 }),
    t("punch-in", "Punch in", "Movement", "zoom fast hit", "zoom_in", 10, "whoosh-fast", || map! { amount: 3.0, blur: 1.0 }),
    t("soft-zoom", "Soft zoom in", "Movement", "zoom travel through", "zoom_in", 20, "whoosh-deep", || map! { amount: 2.2, blur: 0.7 }),
    t("pull-back", "Pull back", "Movement", "zoom out reveal", "zoom_out", 18, "whoosh-reverse", || map! { amount: 2.6, blur: 0.8 }),
    t("quarter-spin", "Quarter spin", "Movement", "rotate turn", "spin", 14, "whoosh-fast", || map! { angle: 90.0, blur: 0.8 }),
    t("full-spin", "Full spin", "Movement", "rotate turn fast", "spin", 18, "whoosh-deep", || map! { angle: 360.0, blur: 1.2 }),
    t("camera-roll", "Camera roll", "Movement", "tumble turn", "roll", 16, "whoosh-deep", || map! { direction: "left", blur: 0.8 }),
    t("cube-turn", "Cube turn", "Movement", "3d box", "cube", 24, "whoosh-deep", || map! { direction: "left" }),
    t("card-flip", "Card flip", "Movement", "3d turn over", "flip", 20, "whoosh-soft", || map! { direction: "left" }),
    t("paper-fold", "Paper fold", "Movement", "3d strips", "fold", 26, "whoosh-soft", || map! { direction: "left", count: 6.0 }),
    t("page-turn", "Page turn", "Movement", "book paper peel", "page_curl", 28, "whoosh-soft", || map! { direction: "left" }),
    t("spring-push", "Spring push", "Movement", "bounce elastic playful", "elastic", 24, "whoosh-soft", || map! { direction: "left" }),
    t("impact-cut", "Impact cut", "Movement", "shake hit trailer hard", "shake_cut", 12, "impact-deep", || map! { amount: 1.4 }),
    t("clean-wipe", "Clean wipe", "Shapes", "straight edge", "wipe", 18, "whoosh-soft", || map! { angle: 0.0, softness: 0.0 }),
    t("soft-wipe", "Soft wipe", "Shapes", "feather edge classic", "wipe", 30, "", || map! { angle: 20.0, softness: 0.35 }),
    t(
        "line-wipe",
        "Line wipe",
        "Shapes",
        "edge stroke graphic",
        "wipe",
        20,
        "whoosh-fast",
        || map! { angle: -20.0, softness: 0.0, edge: 10.0, edge_color: "#ffffff" },
    ),
    t("iris-open", "Iris open", "Shapes", "circle old film", "circle", 24, "whoosh-soft", || map! { softness: 0.02 }),
    t("iris-close", "Iris close", "Shapes", "circle old film end", "circle", 24, "whoosh-reverse", || map! { softness: 0.02, close: true }),
    t("diamond-open", "Diamond open", "Shapes", "rhombus graphic", "diamond", 22, "whoosh-soft", || map! { softness: 0.02 }),
    t("clock-sweep", "Clock sweep", "Shapes", "radial time passing", "clock", 28, "whoosh-soft", || map! { softness: 0.03 }),
    t("blinds", "Blinds", "Shapes", "strips graphic", "blinds", 22, "whoosh-soft", || map! { count: 12.0, angle: 0.0 }),
    t("slanted-blinds", "Slanted blinds", "Shapes", "strips graphic sport", "blinds", 18, "whoosh-fast", || map! { count: 9.0, angle: 30.0, softness: 0.02 }),
    t("checkerboard", "Checkerboard", "Shapes", "squares retro", "checker", 24, "", || map! { count: 10.0 }),
    t("barn-doors", "Barn doors", "Shapes", "split open middle", "split", 22, "whoosh-deep", || map! { direction: "horizontal" }),
    t("letterbox-split", "Split up and down", "Shapes", "split open middle", "split", 22, "whoosh-deep", || map! { direction: "vertical" }),
    t("colour-blocks", "Colour blocks", "Shapes", "bars brand graphic kinetic", "shape_blocks", 24, "whoosh-fast", || map! { direction: "left", count: 5.0 }),
    t(
        "colour-blocks-up",
        "Colour blocks up",
        "Shapes",
        "bars brand graphic vertical",
        "shape_blocks",
        24,
        "whoosh-fast",
        || map! { direction: "up", count: 4.0, color: "#ffd23f", color2: "#17130f" },
    ),
    t("ink-spread", "Ink spread", "Cinematic", "water paint organic", "ink", 40, "whoosh-deep", || map! { scale: 3.0, softness: 0.12 }),
    t("film-burn", "Film burn", "Cinematic", "fire orange edge", "burn", 32, "", || map! {}),
    t("rack-focus", "Rack focus", "Cinematic", "defocus lens soft", "defocus", 24, "", || map! { radius: 50.0 }),
    t("water-ring", "Water ring", "Cinematic", "ripple drop", "ripple", 32, "", || map! { height: 0.035 }),
    t("hidden-jump", "Hidden jump cut", "Cinematic", "morph interview invisible talk", "morph", 8, "", || map! {}),
    t("warm-leak", "Warm light leak", "Light", "film summer orange", "light_leak", 28, "whoosh-soft", || map! { intensity: 1.3 }),
    t("pink-leak", "Pink light leak", "Light", "film neon magenta", "light_leak", 28, "whoosh-soft", || map! { color: "#ff4f9a", intensity: 1.3 }),
    t("camera-flash", "Camera flash", "Light", "photo white bright", "flash", 10, "camera-shutter", || map! { intensity: 1.2 }),
    t("flare-sweep", "Flare sweep", "Light", "lens blue sci fi", "lens_flare", 26, "whoosh-deep", || map! { intensity: 1.2 }),
    t("glitch-cut", "Glitch cut", "Digital", "broken error technology", "glitch", 12, "glitch-burst", || map! { amount: 1.2 }),
    t("heavy-glitch", "Heavy glitch", "Digital", "broken error horror", "glitch", 20, "glitch-burst", || map! { amount: 2.4, seed: 7.0 }),
    t("big-pixels", "Big pixels", "Digital", "mosaic game retro", "pixelate", 18, "", || map! { size: 80.0 }),
    t("colour-split", "Colour split", "Digital", "rgb channels", "rgb_split", 12, "glitch-burst", || map! { amount: 1.4 }),
    t("tv-static", "Television static", "Digital", "noise channel retro", "static", 12, "static-tv", || map! { amount: 1.0 }),
    t("smear", "Smear", "Digital", "data mosh drag", "data_mosh", 24, "", || map! { amount: 1.3 }),
    t("sound-crossfade", "Sound crossfade", "Audio", "audio fade blend", "crossfade", 15, "", || map! { curve: "equal_power" }),
    t("sound-crossfade-long", "Long sound crossfade", "Audio", "audio fade music blend", "crossfade", 60, "", || map! { curve: "s_curve" }),
];

fn find(id: &str) -> Option<&'static Preset> {
    let id = id.strip_prefix("transition/")?;
    PRESETS.iter().find(|p| p.id == id)
}

pub(crate) fn assets(out: &mut Vec<Asset>) {
    out.extend(PRESETS.iter().map(|p| Asset {
        id: format!("transition/{}", p.id),
        kind: Kind::Transition,
        name: p.name.into(),
        category: p.category.into(),
        tags: words(p.tags),
        seconds: Some(p.length as f64 / 30.0),
        hit: 0.0,
        credit: crate::ours(),
    }));
}

pub(crate) fn transition(id: &str) -> Option<(String, ParamMap, i64)> {
    find(id).map(|p| (p.kind.to_string(), (p.make)(), p.length))
}

/// The id of a sound that goes with a transition preset.
pub(crate) fn sound(id: &str) -> Option<String> {
    find(id).filter(|p| !p.sound.is_empty()).map(|p| format!("sound/{}", p.sound))
}
