//! Every effect, transition and generator, described once. The inspector, the renderer, the
//! assistant and the MCP server all read these definitions.

use crate::value::{ParamMap, Value};
use serde::Serialize;
use std::sync::LazyLock;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ParamKind {
    Number { default: f64, min: f64, max: f64, unit: &'static str },
    Bool { default: bool },
    Point { default: [f64; 2], min: f64, max: f64 },
    Color { default: &'static str },
    Choice { default: &'static str, options: &'static [&'static str] },
    Text { default: &'static str },
    /// A tone curve as x, y pairs from 0 to 1.
    Curve,
    File { extensions: &'static [&'static str] },
    /// Another track of the same sequence, by id. 0 means none.
    Track,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ParamDef {
    pub key: &'static str,
    pub name: &'static str,
    #[serde(flatten)]
    pub kind: ParamKind,
}

impl ParamDef {
    pub fn default_value(&self) -> Value {
        match &self.kind {
            ParamKind::Number { default, .. } => Value::Num(*default),
            ParamKind::Bool { default } => Value::Bool(*default),
            ParamKind::Point { default, .. } => Value::from(*default),
            ParamKind::Color { default } | ParamKind::Choice { default, .. } | ParamKind::Text { default } => Value::from(*default),
            ParamKind::Curve => Value::Vec(vec![0.0, 0.0, 1.0, 1.0]),
            ParamKind::File { .. } => Value::from(""),
            ParamKind::Track => Value::Num(0.0),
        }
    }

    /// Fits a value to this parameter, or says why it cannot.
    pub fn check(&self, v: Value) -> Result<Value, String> {
        if !v.is_finite() {
            return Err(format!("{} needs a finite number", self.key));
        }
        let bad = |want: &str| Err(format!("{} needs {want}, got {}", self.key, serde_json::to_string(&v).unwrap_or_default()));
        match (&self.kind, &v) {
            (ParamKind::Number { min, max, .. }, Value::Num(n)) => Ok(Value::Num(n.clamp(*min, *max))),
            (ParamKind::Number { .. }, _) => bad("a number"),
            (ParamKind::Bool { .. }, Value::Bool(_)) => Ok(v),
            (ParamKind::Bool { .. }, Value::Num(n)) => Ok(Value::Bool(*n != 0.0)),
            (ParamKind::Bool { .. }, _) => bad("true or false"),
            (ParamKind::Point { min, max, .. }, Value::Vec(p)) if p.len() == 2 => Ok(Value::Vec(p.iter().map(|n| n.clamp(*min, *max)).collect())),
            (ParamKind::Point { min, max, .. }, Value::Num(n)) => Ok(Value::Vec(vec![n.clamp(*min, *max); 2])),
            (ParamKind::Point { .. }, _) => bad("a pair of numbers"),
            (ParamKind::Color { .. }, Value::Text(t)) if crate::value::parse_color(t).is_some() => Ok(v),
            (ParamKind::Color { .. }, Value::Vec(c)) if c.len() == 3 || c.len() == 4 => {
                let mut c = c.clone();
                c.resize(4, 1.0);
                Ok(Value::Vec(c))
            }
            (ParamKind::Color { .. }, _) => bad("a colour such as \"#ff8800\" or [r, g, b, a]"),
            (ParamKind::Choice { options, .. }, Value::Text(t)) if options.contains(&t.as_str()) => Ok(v),
            (ParamKind::Choice { options, .. }, _) => bad(&format!("one of {}", options.join(", "))),
            (ParamKind::Text { .. } | ParamKind::File { .. }, Value::Text(_)) => Ok(v),
            (ParamKind::Text { .. } | ParamKind::File { .. }, _) => Ok(Value::Text(v.text())),
            (ParamKind::Curve, Value::Vec(c)) if c.len() >= 4 && c.len() % 2 == 0 => Ok(v),
            (ParamKind::Curve, _) => bad("a list of x, y pairs"),
            (ParamKind::Track, Value::Num(_)) => Ok(v),
            (ParamKind::Track, _) => bad("a track id"),
        }
    }

    /// Values that can move between keyframes.
    pub fn can_animate(&self) -> bool {
        !matches!(self.kind, ParamKind::File { .. } | ParamKind::Track)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Def {
    pub kind: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub about: &'static str,
    pub params: Vec<ParamDef>,
}

impl Def {
    pub fn param(&self, key: &str) -> Option<&ParamDef> {
        self.params.iter().find(|p| p.key == key)
    }

    pub fn defaults(&self) -> ParamMap {
        self.params.iter().map(|p| (p.key.to_string(), p.default_value().into())).collect()
    }

    /// The value at a frame, falling back to the default.
    pub fn value(&self, map: &ParamMap, key: &str, frame: f64, fps: f64) -> Value {
        match map.get(key) {
            Some(p) => p.at(frame, fps),
            None => self.param(key).map(|p| p.default_value()).unwrap_or(Value::Num(0.0)),
        }
    }
}

const fn n(key: &'static str, name: &'static str, default: f64, min: f64, max: f64) -> ParamDef {
    ParamDef { key, name, kind: ParamKind::Number { default, min, max, unit: "" } }
}
const fn u(key: &'static str, name: &'static str, default: f64, min: f64, max: f64, unit: &'static str) -> ParamDef {
    ParamDef { key, name, kind: ParamKind::Number { default, min, max, unit } }
}
const fn b(key: &'static str, name: &'static str, default: bool) -> ParamDef {
    ParamDef { key, name, kind: ParamKind::Bool { default } }
}
const fn pt(key: &'static str, name: &'static str, x: f64, y: f64) -> ParamDef {
    ParamDef { key, name, kind: ParamKind::Point { default: [x, y], min: -1.0, max: 2.0 } }
}
const fn px(key: &'static str, name: &'static str, x: f64, y: f64) -> ParamDef {
    ParamDef { key, name, kind: ParamKind::Point { default: [x, y], min: -100000.0, max: 100000.0 } }
}
const fn c(key: &'static str, name: &'static str, default: &'static str) -> ParamDef {
    ParamDef { key, name, kind: ParamKind::Color { default } }
}
const fn ch(key: &'static str, name: &'static str, default: &'static str, options: &'static [&'static str]) -> ParamDef {
    ParamDef { key, name, kind: ParamKind::Choice { default, options } }
}
const fn t(key: &'static str, name: &'static str, default: &'static str) -> ParamDef {
    ParamDef { key, name, kind: ParamKind::Text { default } }
}
const fn cv(key: &'static str, name: &'static str) -> ParamDef {
    ParamDef { key, name, kind: ParamKind::Curve }
}
const fn d(kind: &'static str, name: &'static str, category: &'static str, about: &'static str, params: Vec<ParamDef>) -> Def {
    Def { kind, name, category, about, params }
}

const MIX: ParamDef = u("mix", "Mix", 100.0, 0.0, 100.0, "%");

/// `position` and `anchor` are sequence pixels from the centre. `scale` is percent.
pub static TRANSFORM: LazyLock<Def> = LazyLock::new(|| {
    d("transform", "Transform", "Clip", "Where the clip sits in the frame.", vec![
        px("position", "Position", 0.0, 0.0),
        px("scale", "Scale", 100.0, 100.0),
        u("rotation", "Rotation", 0.0, -36000.0, 36000.0, "°"),
        px("anchor", "Anchor", 0.0, 0.0),
        u("opacity", "Opacity", 100.0, 0.0, 100.0, "%"),
        n("z", "Depth", 0.0, -100000.0, 100000.0),
        u("rotation_x", "Tilt", 0.0, -36000.0, 36000.0, "°"),
        u("rotation_y", "Turn", 0.0, -36000.0, 36000.0, "°"),
        u("skew", "Skew", 0.0, -89.0, 89.0, "°"),
        u("crop_left", "Crop left", 0.0, 0.0, 100.0, "%"),
        u("crop_right", "Crop right", 0.0, 0.0, 100.0, "%"),
        u("crop_top", "Crop top", 0.0, 0.0, 100.0, "%"),
        u("crop_bottom", "Crop bottom", 0.0, 0.0, 100.0, "%"),
        u("corner_radius", "Corner radius", 0.0, 0.0, 4000.0, "px"),
        ch("fit", "Fit", "fit", &["fit", "fill", "stretch", "none"]),
        b("flip_x", "Flip horizontally", false),
        b("flip_y", "Flip vertically", false),
        b("auto_orient", "Turn along path", false),
        b("spatial_curve", "Curved motion path", true),
    ])
});

pub static CAMERA: LazyLock<Def> = LazyLock::new(|| {
    d("camera", "Camera", "Clip", "A camera for clips with depth.", vec![
        px("position", "Position", 0.0, 0.0),
        n("z", "Distance", -1000.0, -100000.0, 100000.0),
        px("target", "Look at", 0.0, 0.0),
        n("target_z", "Look at depth", 0.0, -100000.0, 100000.0),
        u("roll", "Roll", 0.0, -36000.0, 36000.0, "°"),
        u("fov", "Field of view", 50.0, 5.0, 150.0, "°"),
        n("aperture", "Aperture", 0.0, 0.0, 200.0),
        n("focus", "Focus distance", 1000.0, 1.0, 100000.0),
        n("shake", "Shake", 0.0, 0.0, 200.0),
    ])
});

pub static STRIP: LazyLock<Def> = LazyLock::new(|| {
    d("strip", "Sound", "Clip", "Level and position of the sound.", vec![
        u("volume", "Volume", 0.0, -96.0, 24.0, "dB"),
        n("pan", "Pan", 0.0, -1.0, 1.0),
        u("fade_in", "Fade in", 0.0, 0.0, 100000.0, "f"),
        u("fade_out", "Fade out", 0.0, 0.0, 100000.0, "f"),
    ])
});

pub static MASK: LazyLock<Def> = LazyLock::new(|| {
    d("mask", "Mask", "Clip", "The shape of a mask, measured across the layer.", vec![
        pt("center", "Centre", 0.5, 0.5),
        pt("size", "Size", 0.5, 0.5),
        u("rotation", "Rotation", 0.0, -36000.0, 36000.0, "°"),
        u("feather", "Feather", 0.0, 0.0, 2000.0, "px"),
        u("expand", "Expand", 0.0, -2000.0, 2000.0, "px"),
        u("opacity", "Opacity", 100.0, 0.0, 100.0, "%"),
        u("roundness", "Roundness", 0.0, 0.0, 100.0, "%"),
    ])
});

pub const FONTS: &[&str] = &["Geist", "Geist Mono", "Instrument Serif", "Anton", "Bebas Neue", "Playfair Display", "Space Grotesk", "Oswald", "Caveat", "Syne"];
pub const TEXT_ANIMATIONS: &[&str] = &[
    "none", "fade", "rise", "drop", "slide_left", "slide_right", "scale", "pop", "blur", "typewriter", "decode", "wave", "flip", "spin", "stretch", "glitch", "mask_up", "mask_down",
    "tracking", "bounce", "swing", "zoom_blur", "flicker", "stomp",
];

fn text_params(size: f64) -> Vec<ParamDef> {
    vec![
        t("text", "Text", "Title"),
        t("font", "Font", "Geist"),
        n("weight", "Weight", 600.0, 100.0, 900.0),
        b("italic", "Italic", false),
        u("size", "Size", size, 1.0, 4000.0, "px"),
        u("tracking", "Letter spacing", 0.0, -200.0, 1000.0, "‰"),
        n("line_height", "Line height", 1.15, 0.3, 5.0),
        ch("align", "Align", "center", &["left", "center", "right"]),
        ch("hold", "Stays in place", "middle", &["middle", "edge"]),
        ch("case", "Case", "none", &["none", "upper", "lower", "title"]),
        u("wrap", "Wrap width", 0.0, 0.0, 20000.0, "px"),
        c("color", "Colour", "#ffffff"),
        ch("fill", "Fill", "solid", &["solid", "gradient"]),
        c("color2", "Second colour", "#8ab4ff"),
        u("gradient_angle", "Gradient angle", 90.0, -360.0, 360.0, "°"),
        c("stroke_color", "Outline colour", "#000000"),
        u("stroke", "Outline", 0.0, 0.0, 400.0, "px"),
        b("stroke_only", "Outline only", false),
        c("shadow_color", "Shadow colour", "#000000b0"),
        u("shadow_blur", "Shadow blur", 0.0, 0.0, 400.0, "px"),
        px("shadow_offset", "Shadow offset", 0.0, 0.0),
        c("box_color", "Box colour", "#00000000"),
        u("box_padding", "Box padding", 24.0, 0.0, 1000.0, "px"),
        u("box_radius", "Box radius", 12.0, 0.0, 1000.0, "px"),
        ch("anim_in", "Animate in", "none", TEXT_ANIMATIONS),
        ch("anim_out", "Animate out", "none", TEXT_ANIMATIONS),
        ch("anim_by", "Animate by", "char", &["char", "word", "line", "all"]),
        ch("anim_order", "Order", "forward", &["forward", "backward", "center", "edges", "random"]),
        u("anim_in_time", "In time", 24.0, 1.0, 10000.0, "f"),
        u("anim_out_time", "Out time", 18.0, 1.0, 10000.0, "f"),
        u("anim_overlap", "Overlap", 70.0, 0.0, 100.0, "%"),
        n("anim_amount", "Amount", 1.0, 0.0, 10.0),
    ]
}

pub static GENERATORS: LazyLock<Vec<Def>> = LazyLock::new(|| {
    let (tt, sh, bg, fx, hud) = ("Text", "Shapes", "Backgrounds", "Particles", "Data and devices");
    let stroke = || [c("stroke_color", "Outline colour", "#ffffff"), u("stroke", "Outline", 0.0, 0.0, 1000.0, "px")];
    let mut counter = text_params(160.0);
    counter.retain(|p| p.key != "text");
    counter.extend([
        n("from", "From", 0.0, -1e12, 1e12),
        n("to", "To", 100.0, -1e12, 1e12),
        n("progress", "Progress", 1.0, 0.0, 1.0),
        n("decimals", "Decimals", 0.0, 0.0, 6.0),
        t("prefix", "Before", ""),
        t("suffix", "After", ""),
        b("grouping", "Group digits", true),
    ]);
    let mut caption = text_params(54.0);
    caption.retain(|p| p.key != "hold");
    caption.extend([
        ch("highlight", "Highlight", "none", &["none", "word", "karaoke", "box", "pop", "underline"]),
        c("highlight_color", "Highlight colour", "#ffd60a"),
        n("max_words", "Words at once", 0.0, 0.0, 40.0),
        pt("place", "Place", 0.5, 0.86),
    ]);
    vec![
        d("title", "Title", tt, "Styled text with animation by letter, word or line.", text_params(120.0)),
        d("counter", "Counter", tt, "A number that counts. Animate progress from 0 to 1.", counter),
        d("caption", "Caption", tt, "Subtitle text with optional word highlighting.", caption),
        d("solid", "Solid", bg, "One colour.", vec![c("color", "Colour", "#1c1c1e")]),
        d("gradient", "Gradient", bg, "A blend of up to three colours.", vec![
            ch("shape", "Shape", "linear", &["linear", "radial", "conic"]),
            c("color", "First", "#0f2027"), c("color2", "Second", "#2c5364"), c("color3", "Third", "#80808000"),
            u("angle", "Angle", 90.0, -36000.0, 36000.0, "°"), pt("center", "Centre", 0.5, 0.5), n("spread", "Spread", 1.0, 0.05, 10.0),
        ]),
        d("mesh", "Flowing gradient", bg, "Soft colours that drift.", vec![
            c("color", "First", "#5b2be0"), c("color2", "Second", "#e0457b"), c("color3", "Third", "#0fb5c9"), c("color4", "Fourth", "#0b0b12"),
            n("speed", "Speed", 0.3, 0.0, 10.0), n("scale", "Scale", 1.0, 0.1, 10.0), n("seed", "Seed", 1.0, 0.0, 10000.0), u("grain", "Grain", 4.0, 0.0, 100.0, "%"),
        ]),
        d("noise", "Fractal noise", bg, "Clouds, smoke and texture.", vec![
            c("color", "Dark", "#000000"), c("color2", "Light", "#ffffff"), n("scale", "Scale", 4.0, 0.1, 200.0), n("detail", "Detail", 5.0, 1.0, 9.0),
            n("speed", "Speed", 0.4, 0.0, 20.0), n("warp", "Warp", 0.6, 0.0, 5.0), n("contrast", "Contrast", 1.0, 0.0, 5.0), n("seed", "Seed", 1.0, 0.0, 10000.0),
        ]),
        d("grid", "Grid", bg, "Lines or dots, flat or in perspective.", vec![
            ch("style", "Style", "lines", &["lines", "dots", "perspective"]), c("color", "Colour", "#ffffff30"), c("background", "Background", "#00000000"),
            u("size", "Spacing", 80.0, 2.0, 2000.0, "px"), u("width", "Width", 2.0, 0.1, 200.0, "px"), px("offset", "Offset", 0.0, 0.0), n("speed", "Speed", 0.0, -100.0, 100.0),
        ]),
        d("starfield", "Starfield", bg, "Stars that rush past or hang still.", vec![
            c("color", "Colour", "#ffffff"), c("background", "Background", "#02030a"), n("count", "Count", 600.0, 1.0, 20000.0), n("speed", "Speed", 0.2, -10.0, 10.0),
            n("size", "Size", 1.6, 0.1, 50.0), n("streak", "Streak", 0.0, 0.0, 10.0), n("seed", "Seed", 1.0, 0.0, 10000.0),
        ]),
        d("rectangle", "Rectangle", sh, "A box with round corners.", {
            let mut p = vec![c("color", "Colour", "#ffffff"), px("size", "Size", 600.0, 340.0), u("radius", "Radius", 0.0, 0.0, 4000.0, "px")];
            p.extend(stroke());
            p.push(n("trim", "Draw on", 1.0, 0.0, 1.0));
            p
        }),
        d("ellipse", "Ellipse", sh, "A circle or oval.", {
            let mut p = vec![c("color", "Colour", "#ffffff"), px("size", "Size", 400.0, 400.0)];
            p.extend(stroke());
            p.push(n("trim", "Draw on", 1.0, 0.0, 1.0));
            p
        }),
        d("polygon", "Polygon", sh, "A polygon or star.", {
            let mut p = vec![c("color", "Colour", "#ffffff"), n("sides", "Sides", 6.0, 3.0, 64.0), u("radius", "Radius", 200.0, 1.0, 8000.0, "px"), u("inner", "Inner radius", 100.0, 1.0, 100.0, "%")];
            p.extend(stroke());
            p.push(n("trim", "Draw on", 1.0, 0.0, 1.0));
            p
        }),
        d("line", "Line", sh, "A line or arrow that can draw itself.", vec![
            c("color", "Colour", "#ffffff"), px("from", "From", -400.0, 0.0), px("to", "To", 400.0, 0.0), px("bend", "Bend", 0.0, 0.0), u("width", "Width", 6.0, 0.1, 1000.0, "px"),
            n("start", "Start", 0.0, 0.0, 1.0), n("end", "End", 1.0, 0.0, 1.0), b("arrow", "Arrow head", false), u("dash", "Dash", 0.0, 0.0, 1000.0, "px"),
        ]),
        d("path", "Path", sh, "A shape from an SVG path.", {
            let mut p = vec![c("color", "Colour", "#ffffff"), t("path", "SVG path", "M-100,0 C-100,-100 100,-100 100,0 S-100,100 -100,0 Z")];
            p.extend(stroke());
            p.extend([n("trim_start", "Trim start", 0.0, 0.0, 1.0), n("trim", "Trim end", 1.0, 0.0, 1.0)]);
            p
        }),
        d("rays", "Speed lines", sh, "Lines that burst from a point.", vec![
            c("color", "Colour", "#ffffff"), n("count", "Count", 60.0, 2.0, 1000.0), pt("center", "Centre", 0.5, 0.5), n("inner", "Inner radius", 0.35, 0.0, 2.0), n("spin", "Spin", 0.0, -20.0, 20.0),
            n("flicker", "Flicker", 12.0, 0.0, 60.0), n("seed", "Seed", 1.0, 0.0, 10000.0),
        ]),
        d("particles", "Particles", fx, "Thousands of sprites with forces.", vec![
            ch("preset", "Preset", "dust", &["dust", "snow", "rain", "embers", "sparks", "confetti", "bubbles", "magic", "smoke", "explosion"]),
            c("color", "Colour", "#ffffff"), c("color2", "End colour", "#ffffff00"), ch("release", "Release", "steady", &["steady", "once"]), n("rate", "Per second", 80.0, 0.0, 5000.0), u("life", "Life", 4.0, 0.05, 60.0, "s"),
            n("size", "Size", 6.0, 0.1, 2000.0), n("size_end", "End size", 6.0, 0.0, 2000.0), n("speed", "Speed", 60.0, 0.0, 10000.0), u("direction", "Direction", -90.0, -360.0, 360.0, "°"),
            u("spread", "Spread", 60.0, 0.0, 360.0, "°"), px("gravity", "Gravity", 0.0, 0.0), n("turbulence", "Turbulence", 20.0, 0.0, 2000.0), pt("emitter", "From", 0.5, 0.5),
            pt("emitter_size", "From area", 1.0, 1.0), n("softness", "Softness", 0.5, 0.0, 1.0), ch("blend", "Blend", "normal", &["normal", "add"]), n("seed", "Seed", 1.0, 0.0, 10000.0),
        ]),
        d("chart", "Chart", hud, "Bars, lines or a ring from a list of numbers.", vec![
            ch("style", "Style", "bars", &["bars", "line", "area", "ring"]), t("values", "Values", "12, 30, 45, 28, 64, 80"), t("labels", "Labels", ""), c("color", "Colour", "#6ea8ff"),
            c("color2", "Second colour", "#b08cff"), c("text_color", "Text colour", "#ffffff"), px("size", "Size", 900.0, 500.0), n("progress", "Progress", 1.0, 0.0, 1.0), n("gap", "Gap", 0.25, 0.0, 0.9),
        ]),
        d("progress", "Progress", hud, "A bar or ring that fills.", vec![
            ch("style", "Style", "bar", &["bar", "ring"]), c("color", "Colour", "#ffffff"), c("track", "Track", "#ffffff30"), px("size", "Size", 900.0, 18.0), n("progress", "Progress", 0.5, 0.0, 1.0),
        ]),
        d("waveform", "Audio visual", hud, "Moves with the sound under it.", vec![
            ch("style", "Style", "bars", &["bars", "line", "ring", "mirror"]), c("color", "Colour", "#ffffff"), c("color2", "Second colour", "#6ea8ff"), px("size", "Size", 1200.0, 260.0), n("bands", "Bands", 48.0, 4.0, 256.0), n("smoothing", "Smoothing", 0.6, 0.0, 0.98),
        ]),
        d("frame", "Device frame", hud, "A window, phone or browser around a clip below.", vec![
            ch("style", "Style", "browser", &["browser", "window", "phone", "tablet"]), px("size", "Size", 1300.0, 780.0), c("color", "Colour", "#1c1c1e"), t("label", "Address", "vo.uy"), u("radius", "Radius", 18.0, 0.0, 400.0, "px"),
        ]),
    ]
});

pub static EFFECTS: LazyLock<Vec<Def>> = LazyLock::new(|| {
    let (co, bl, st, di, li, ke, ti, ge) = ("Colour", "Blur and sharpen", "Stylise", "Distort", "Light", "Key and matte", "Time", "Repair");
    vec![
        d("color", "Basic colour", co, "Exposure, contrast, balance and saturation.", vec![
            u("exposure", "Exposure", 0.0, -8.0, 8.0, "EV"), n("contrast", "Contrast", 0.0, -100.0, 100.0), n("highlights", "Highlights", 0.0, -100.0, 100.0), n("shadows", "Shadows", 0.0, -100.0, 100.0),
            n("whites", "Whites", 0.0, -100.0, 100.0), n("blacks", "Blacks", 0.0, -100.0, 100.0), n("temperature", "Temperature", 0.0, -100.0, 100.0), n("tint", "Tint", 0.0, -100.0, 100.0),
            n("saturation", "Saturation", 0.0, -100.0, 100.0), n("vibrance", "Vibrance", 0.0, -100.0, 100.0), u("hue", "Hue", 0.0, -180.0, 180.0, "°"),
        ]),
        d("wheels", "Colour wheels", co, "Lift, gamma, gain and offset per channel. Each value is red, green, blue and master.", vec![
            ParamDef { key: "lift", name: "Lift", kind: ParamKind::Color { default: "#00000000" } },
            ParamDef { key: "gamma", name: "Gamma", kind: ParamKind::Color { default: "#00000000" } },
            ParamDef { key: "gain", name: "Gain", kind: ParamKind::Color { default: "#00000000" } },
            ParamDef { key: "offset", name: "Offset", kind: ParamKind::Color { default: "#00000000" } },
            MIX,
        ]),
        d("curves", "Curves", co, "Tone curves for all channels and for each.", vec![cv("master", "Master"), cv("red", "Red"), cv("green", "Green"), cv("blue", "Blue"), MIX]),
        d("hue_curves", "By hue", co, "Hue curves: shift hue, saturation or brightness by hue.", vec![cv("hue_hue", "Hue by hue"), cv("hue_sat", "Saturation by hue"), cv("hue_luma", "Brightness by hue"), cv("luma_sat", "Saturation by brightness"), MIX]),
        d("qualifier", "One colour", co, "Secondary correction: picks a colour range and changes only that.", vec![
            c("target", "Pick", "#c88a6a"), u("hue_range", "Hue range", 30.0, 1.0, 180.0, "°"), n("sat_range", "Saturation range", 0.5, 0.01, 1.0), n("luma_range", "Brightness range", 0.6, 0.01, 1.0),
            n("softness", "Softness", 0.3, 0.0, 1.0), b("show_mask", "Show selection", false), b("invert", "Invert", false), u("hue", "Hue", 0.0, -180.0, 180.0, "°"),
            n("saturation", "Saturation", 0.0, -100.0, 100.0), u("exposure", "Exposure", 0.0, -8.0, 8.0, "EV"), c("tint", "Tint", "#00000000"),
        ]),
        d("lut", "From a file (.cube)", co, "A look from a .cube file (LUT) or a built-in one.", vec![
            ParamDef { key: "file", name: "File", kind: ParamKind::File { extensions: &["cube"] } }, t("look", "Built-in look", ""), MIX,
        ]),
        d("tint", "Tint", co, "Maps dark and light to two colours.", vec![c("dark", "Dark", "#0b1d3a"), c("light", "Light", "#ffd9a0"), MIX]),
        d("mono", "Black and white", co, "Mixes the channels to grey.", vec![n("red", "Red", 30.0, -200.0, 200.0), n("green", "Green", 59.0, -200.0, 200.0), n("blue", "Blue", 11.0, -200.0, 200.0), MIX]),
        d("invert", "Invert", co, "Negative.", vec![MIX]),
        d("posterize", "Posterise", co, "Fewer tones.", vec![n("levels", "Levels", 6.0, 2.0, 64.0), MIX]),
        d("threshold", "Threshold", co, "Two tones.", vec![n("level", "Level", 0.5, 0.0, 1.0), n("softness", "Softness", 0.02, 0.0, 1.0), c("dark", "Dark", "#000000"), c("light", "Light", "#ffffff")]),
        d("match", "Colour match", co, "Set by the matcher. Moves the look toward a reference.", vec![t("data", "Transform", ""), MIX]),
        d("tonemap", "Tone map", co, "Fits HDR into SDR.", vec![ch("curve", "Curve", "filmic", &["filmic", "reinhard", "hable", "clip"]), u("peak", "Peak", 1000.0, 100.0, 10000.0, "nits"), n("exposure", "Exposure", 0.0, -8.0, 8.0)]),
        d("gaussian_blur", "Blur", bl, "Smooth blur.", vec![u("radius", "Radius", 20.0, 0.0, 1000.0, "px"), ch("direction", "Direction", "both", &["both", "horizontal", "vertical"]), b("repeat_edges", "Repeat edges", true)]),
        d("directional_blur", "Motion blur", bl, "Blur along an angle.", vec![u("length", "Length", 60.0, 0.0, 4000.0, "px"), u("angle", "Angle", 0.0, -36000.0, 36000.0, "°")]),
        d("radial_blur", "Radial blur", bl, "Zoom or spin blur around a point.", vec![ch("style", "Style", "zoom", &["zoom", "spin"]), n("amount", "Amount", 20.0, 0.0, 200.0), pt("center", "Centre", 0.5, 0.5)]),
        d("lens_blur", "Lens blur", bl, "Round highlights, like a wide aperture.", vec![u("radius", "Radius", 20.0, 0.0, 200.0, "px"), n("highlights", "Highlights", 1.0, 0.0, 10.0), n("blades", "Blades", 0.0, 0.0, 12.0)]),
        d("tilt_shift", "Tilt shift", bl, "Sharp band, soft above and below.", vec![u("radius", "Radius", 24.0, 0.0, 200.0, "px"), n("center", "Centre", 0.5, 0.0, 1.0), n("width", "Width", 0.25, 0.0, 1.0), n("softness", "Softness", 0.25, 0.0, 1.0), u("angle", "Angle", 0.0, -180.0, 180.0, "°")]),
        d("sharpen", "Sharpen", bl, "Unsharp mask.", vec![n("amount", "Amount", 60.0, 0.0, 500.0), u("radius", "Radius", 1.5, 0.1, 100.0, "px"), n("threshold", "Threshold", 0.0, 0.0, 1.0)]),
        d("denoise", "Denoise", ge, "Cleans noise and keeps edges.", vec![n("luma", "Brightness", 30.0, 0.0, 100.0), n("chroma", "Colour", 50.0, 0.0, 100.0), n("temporal", "Over time", 0.0, 0.0, 100.0)]),
        d("stabilize", "Stabilise", ge, "Steadies a shaky shot.", vec![n("smoothness", "Smoothness", 50.0, 0.0, 100.0), u("zoom", "Zoom", 5.0, 0.0, 50.0, "%"), b("rotation", "Fix rotation", true), t("data", "Track", "")]),
        d("deflicker", "Deflicker", ge, "Evens out brightness over time.", vec![n("amount", "Amount", 80.0, 0.0, 100.0)]),
        d("lens_correct", "Lens correction", ge, "Straightens a wide lens.", vec![n("k1", "Curve", 0.0, -1.0, 1.0), n("k2", "Fine curve", 0.0, -1.0, 1.0), u("zoom", "Zoom", 0.0, -50.0, 100.0, "%")]),
        d("glow", "Glow", li, "Light spreads from bright parts.", vec![n("threshold", "Threshold", 0.7, 0.0, 1.0), u("radius", "Radius", 40.0, 0.0, 500.0, "px"), n("intensity", "Intensity", 1.0, 0.0, 10.0), c("tint", "Tint", "#ffffff")]),
        d("light_rays", "Light rays", li, "Shafts of light from a point.", vec![pt("center", "From", 0.5, 0.2), n("length", "Length", 0.6, 0.0, 2.0), n("threshold", "Threshold", 0.6, 0.0, 1.0), n("intensity", "Intensity", 1.0, 0.0, 10.0), c("tint", "Tint", "#fff2d8")]),
        d("lens_flare", "Lens flare", li, "A flare with ghosts and a streak.", vec![pt("center", "From", 0.3, 0.3), n("intensity", "Intensity", 1.0, 0.0, 5.0), n("scale", "Scale", 1.0, 0.1, 10.0), n("streak", "Streak", 0.6, 0.0, 5.0), n("ghosts", "Ghosts", 1.0, 0.0, 5.0), c("color", "Colour", "#ffd9b0")]),
        d("light_leak", "Light leak", li, "Warm light drifts over the frame.", vec![c("color", "First", "#ff7a3c"), c("color2", "Second", "#ff3c8a"), n("intensity", "Intensity", 0.7, 0.0, 5.0), n("speed", "Speed", 0.5, 0.0, 10.0), n("seed", "Seed", 1.0, 0.0, 10000.0)]),
        d("vignette", "Vignette", li, "Darkens the edges.", vec![n("amount", "Amount", 50.0, -100.0, 100.0), n("size", "Size", 0.75, 0.0, 2.0), n("softness", "Softness", 0.6, 0.01, 2.0), n("roundness", "Roundness", 0.5, 0.0, 1.0), pt("center", "Centre", 0.5, 0.5), c("color", "Colour", "#000000")]),
        d("fog", "Fog", li, "Drifting mist.", vec![c("color", "Colour", "#cfd8e3"), n("density", "Density", 0.5, 0.0, 1.0), n("height", "Height", 0.6, 0.0, 1.0), n("speed", "Speed", 0.3, 0.0, 10.0), n("scale", "Scale", 3.0, 0.1, 50.0)]),
        d("spotlight", "Spotlight", li, "Lights one area and darkens the rest.", vec![pt("center", "Centre", 0.5, 0.5), n("size", "Size", 0.35, 0.0, 3.0), n("softness", "Softness", 0.4, 0.0, 2.0), n("dim", "Darken", 0.7, 0.0, 1.0), n("gain", "Brighten", 0.1, 0.0, 3.0)]),
        d("drop_shadow", "Drop shadow", st, "A shadow behind the layer.", vec![c("color", "Colour", "#000000a0"), u("distance", "Distance", 16.0, 0.0, 2000.0, "px"), u("angle", "Angle", 45.0, -360.0, 360.0, "°"), u("blur", "Blur", 24.0, 0.0, 500.0, "px")]),
        d("outline", "Outline", st, "A line around the layer.", vec![c("color", "Colour", "#ffffff"), u("width", "Width", 6.0, 0.0, 200.0, "px"), n("softness", "Softness", 0.0, 0.0, 1.0)]),
        d("film_grain", "Film grain", st, "Moving grain.", vec![n("amount", "Amount", 20.0, 0.0, 100.0), n("size", "Size", 1.5, 0.5, 20.0), n("color", "Colour", 20.0, 0.0, 100.0), n("shadows", "In shadows", 60.0, 0.0, 100.0)]),
        d("old_film", "Old film", st, "Dust, scratches, flicker and weave.", vec![n("dust", "Dust", 40.0, 0.0, 100.0), n("scratches", "Scratches", 30.0, 0.0, 100.0), n("flicker", "Flicker", 30.0, 0.0, 100.0), n("weave", "Weave", 30.0, 0.0, 100.0), n("fade", "Fade", 40.0, 0.0, 100.0)]),
        d("vhs", "VHS", st, "Tape noise, colour bleed and tracking errors.", vec![n("amount", "Amount", 60.0, 0.0, 100.0), n("tracking", "Tracking", 30.0, 0.0, 100.0), n("bleed", "Bleed", 50.0, 0.0, 100.0), n("scanlines", "Scan lines", 40.0, 0.0, 100.0)]),
        d("crt", "CRT screen", st, "Curved glass, scan lines and glow.", vec![n("curve", "Curve", 0.15, 0.0, 1.0), n("scanlines", "Scan lines", 50.0, 0.0, 100.0), n("mask", "Phosphor mask", 30.0, 0.0, 100.0), n("glow", "Glow", 30.0, 0.0, 100.0)]),
        d("halftone", "Halftone", st, "Printed dots.", vec![u("size", "Size", 10.0, 2.0, 200.0, "px"), u("angle", "Angle", 45.0, -180.0, 180.0, "°"), ch("mode", "Mode", "mono", &["mono", "cmyk"]), c("ink", "Ink", "#101010"), c("paper", "Paper", "#f7f2e8")]),
        d("pixelate", "Mosaic", st, "Large pixels.", vec![u("size", "Size", 24.0, 1.0, 1000.0, "px"), ch("shape", "Shape", "square", &["square", "hex", "round"])]),
        d("edges", "Edges", st, "Draws only the outlines.", vec![n("strength", "Strength", 2.0, 0.0, 20.0), c("color", "Line", "#ffffff"), c("background", "Background", "#000000"), MIX]),
        d("cartoon", "Cartoon", st, "Flat tones with ink lines.", vec![n("levels", "Tones", 6.0, 2.0, 32.0), n("lines", "Lines", 1.0, 0.0, 10.0), n("smooth", "Smooth", 4.0, 0.0, 20.0)]),
        d("emboss", "Emboss", st, "Raised relief.", vec![n("amount", "Amount", 2.0, 0.0, 20.0), u("angle", "Angle", 135.0, -360.0, 360.0, "°"), MIX]),
        d("ascii", "Text art", st, "Rebuilds the picture from characters.", vec![u("size", "Size", 14.0, 6.0, 100.0, "px"), c("color", "Colour", "#7dff9a"), c("background", "Background", "#050805"), b("keep_color", "Keep colours", false)]),
        d("repeat", "Repeat", st, "Tiles the layer.", vec![n("x", "Across", 2.0, 1.0, 50.0), n("y", "Down", 2.0, 1.0, 50.0), b("mirror", "Mirror", false)]),
        d("reflection", "Reflection", st, "A fading mirror image below.", vec![n("opacity", "Opacity", 40.0, 0.0, 100.0), n("length", "Length", 0.4, 0.0, 1.0), u("gap", "Gap", 4.0, 0.0, 1000.0, "px")]),
        d("glitch", "Glitch", di, "Broken blocks and split colours.", vec![n("amount", "Amount", 50.0, 0.0, 100.0), n("speed", "Speed", 12.0, 0.0, 60.0), u("block", "Block", 40.0, 2.0, 500.0, "px"), n("split", "Colour split", 40.0, 0.0, 100.0), n("seed", "Seed", 1.0, 0.0, 10000.0)]),
        d("chromatic", "Colour split", di, "Red and blue drift apart.", vec![u("amount", "Amount", 8.0, 0.0, 500.0, "px"), u("angle", "Angle", 0.0, -36000.0, 36000.0, "°"), b("radial", "From centre", true)]),
        d("wave", "Wave", di, "Ripples across the layer.", vec![u("height", "Height", 20.0, 0.0, 1000.0, "px"), u("length", "Length", 240.0, 2.0, 10000.0, "px"), n("speed", "Speed", 1.0, -50.0, 50.0), u("angle", "Angle", 0.0, -360.0, 360.0, "°")]),
        d("ripple", "Ripple", di, "Rings from a point.", vec![pt("center", "Centre", 0.5, 0.5), u("height", "Height", 16.0, 0.0, 500.0, "px"), u("length", "Length", 90.0, 2.0, 5000.0, "px"), n("speed", "Speed", 1.5, -50.0, 50.0), n("decay", "Decay", 2.0, 0.0, 20.0)]),
        d("turbulence", "Turbulence", di, "Organic warping.", vec![u("amount", "Amount", 30.0, 0.0, 1000.0, "px"), n("scale", "Scale", 3.0, 0.1, 100.0), n("speed", "Speed", 0.5, 0.0, 50.0), n("seed", "Seed", 1.0, 0.0, 10000.0)]),
        d("heat_haze", "Heat haze", di, "Rising hot air.", vec![u("amount", "Amount", 6.0, 0.0, 200.0, "px"), n("speed", "Speed", 1.0, 0.0, 20.0), n("height", "Height", 1.0, 0.0, 1.0)]),
        d("bulge", "Bulge", di, "Pushes out or pinches in.", vec![pt("center", "Centre", 0.5, 0.5), n("radius", "Radius", 0.4, 0.0, 3.0), n("amount", "Amount", 0.5, -2.0, 2.0)]),
        d("twirl", "Twirl", di, "Spins the middle.", vec![pt("center", "Centre", 0.5, 0.5), n("radius", "Radius", 0.5, 0.0, 3.0), u("angle", "Angle", 90.0, -3600.0, 3600.0, "°")]),
        d("fisheye", "Fisheye", di, "A wide lens.", vec![n("amount", "Amount", 0.5, -2.0, 2.0), u("zoom", "Zoom", 0.0, -50.0, 200.0, "%")]),
        d("globe", "Globe", di, "Wraps a flat world map, or any picture, around a lit ball.", vec![u("turn", "Turn", 0.0, -36000.0, 36000.0, "°"), u("spin", "Spin", 0.0, -3600.0, 3600.0, "°/s"), u("tilt", "Tilt", 0.0, -90.0, 90.0, "°"), u("roll", "Roll", 0.0, -36000.0, 36000.0, "°"), n("size", "Size", 0.8, 0.0, 20.0), pt("center", "Centre", 0.5, 0.5), u("light", "Light from", 40.0, -36000.0, 36000.0, "°"), u("light_height", "Light height", 15.0, -90.0, 90.0, "°"), n("ambient", "Dark side", 3.0, 0.0, 100.0), n("softness", "Edge of night", 18.0, 0.0, 100.0), ch("side", "Show", "lit", &["lit", "dark", "flat"]), c("air", "Air", "#7db4ff"), n("air_size", "Air height", 6.0, 0.0, 100.0)]),
        d("kaleidoscope", "Kaleidoscope", di, "Mirrored wedges.", vec![n("sides", "Sides", 6.0, 2.0, 48.0), u("angle", "Angle", 0.0, -36000.0, 36000.0, "°"), pt("center", "Centre", 0.5, 0.5)]),
        d("mirror", "Mirror", di, "Reflects one half.", vec![ch("side", "Keep", "left", &["left", "right", "top", "bottom"])]),
        d("corner_pin", "Corner pin", di, "Places the four corners. Used by the planar tracker.", vec![pt("top_left", "Top left", 0.0, 0.0), pt("top_right", "Top right", 1.0, 0.0), pt("bottom_right", "Bottom right", 1.0, 1.0), pt("bottom_left", "Bottom left", 0.0, 1.0)]),
        d("shake", "Camera shake", di, "Handheld movement.", vec![u("amount", "Amount", 12.0, 0.0, 500.0, "px"), n("speed", "Speed", 4.0, 0.0, 60.0), u("rotation", "Rotation", 0.6, 0.0, 45.0, "°"), n("blur", "Blur", 0.0, 0.0, 1.0), n("seed", "Seed", 1.0, 0.0, 10000.0)]),
        d("punch_zoom", "Beat zoom", di, "Zooms in on every beat.", vec![n("bpm", "Beats per minute", 120.0, 20.0, 300.0), u("amount", "Amount", 8.0, 0.0, 200.0, "%"), n("decay", "Decay", 5.0, 0.5, 40.0), u("offset", "Offset", 0.0, -10000.0, 10000.0, "f")]),
        d("chroma_key", "Green screen", ke, "Removes a colour and cleans the spill.", vec![c("color", "Screen", "#00b140"), n("tolerance", "Tolerance", 0.25, 0.0, 1.0), n("softness", "Softness", 0.15, 0.0, 1.0), n("spill", "Spill", 70.0, 0.0, 100.0), n("choke", "Choke", 0.0, -20.0, 20.0), u("feather", "Feather", 0.5, 0.0, 50.0, "px"), b("show_matte", "Show matte", false)]),
        d("luma_key", "Luma key", ke, "Removes dark or bright parts.", vec![n("low", "Low", 0.0, 0.0, 1.0), n("high", "High", 0.15, 0.0, 1.0), b("invert", "Invert", false)]),
        d("difference_key", "Difference key", ke, "Removes what matches a clean plate.", vec![ParamDef { key: "plate", name: "Clean plate", kind: ParamKind::File { extensions: &["png", "jpg", "jpeg"] } }, n("tolerance", "Tolerance", 0.1, 0.0, 1.0), n("softness", "Softness", 0.1, 0.0, 1.0)]),
        d("remove_background", "Remove background", ke, "Keeps the subject. Uses the local model when it is installed, and motion and colour when it is not.", vec![n("threshold", "Threshold", 0.5, 0.0, 1.0), u("feather", "Feather", 2.0, 0.0, 100.0, "px"), ch("output", "Show", "subject", &["subject", "background", "blur", "matte"]), u("blur", "Blur", 24.0, 0.0, 200.0, "px")]),
        d("matte_choke", "Matte choke", ke, "Shrinks, grows or softens the edge.", vec![u("amount", "Amount", 1.0, -100.0, 100.0, "px"), u("feather", "Feather", 0.0, 0.0, 100.0, "px")]),
        d("echo", "Echo", ti, "Trails of earlier frames.", vec![n("count", "Count", 5.0, 1.0, 30.0), n("gap", "Gap", 2.0, 1.0, 60.0), n("decay", "Decay", 0.65, 0.0, 1.0), ch("mode", "Mode", "blend", &["blend", "add", "lighten"])]),
        d("strobe", "Strobe", ti, "Flashes or skips frames.", vec![n("rate", "Rate", 8.0, 0.1, 60.0), ch("mode", "Mode", "black", &["black", "white", "clear", "invert"]), n("duty", "On time", 0.5, 0.0, 1.0)]),
        d("posterize_time", "Lower frame rate", ti, "Holds frames for a stepped look.", vec![n("fps", "Frame rate", 12.0, 1.0, 60.0)]),
    ]
});

pub static AUDIO_EFFECTS: LazyLock<Vec<Def>> = LazyLock::new(|| {
    let (eq, dy, sp, cl) = ("Tone", "Dynamics", "Space and movement", "Clean-up");
    let db = |key, name, v, min, max| u(key, name, v, min, max, "dB");
    let hz = |key, name, v| u(key, name, v, 20.0, 20000.0, "Hz");
    vec![
        d("eq", "Equaliser", eq, "Low cut, low shelf, two bells, high shelf and high cut.", vec![
            hz("low_cut", "Low cut", 20.0), hz("low_freq", "Low", 120.0), db("low_gain", "Low gain", 0.0, -24.0, 24.0), hz("mid1_freq", "Low mid", 500.0), db("mid1_gain", "Low mid gain", 0.0, -24.0, 24.0), n("mid1_q", "Low mid width", 1.0, 0.1, 18.0),
            hz("mid2_freq", "High mid", 3000.0), db("mid2_gain", "High mid gain", 0.0, -24.0, 24.0), n("mid2_q", "High mid width", 1.0, 0.1, 18.0), hz("high_freq", "High", 8000.0), db("high_gain", "High gain", 0.0, -24.0, 24.0), hz("high_cut", "High cut", 20000.0),
        ]),
        d("compressor", "Compressor", dy, "Evens out loud and quiet.", vec![db("threshold", "Threshold", -18.0, -60.0, 0.0), n("ratio", "Ratio", 3.0, 1.0, 20.0), u("attack", "Attack", 10.0, 0.1, 500.0, "ms"), u("release", "Release", 120.0, 5.0, 3000.0, "ms"), db("knee", "Knee", 6.0, 0.0, 24.0), db("makeup", "Make-up", 0.0, -12.0, 36.0), MIX]),
        d("multiband", "Multiband", dy, "Three bands of compression for mastering.", vec![hz("low_split", "Low split", 160.0), hz("high_split", "High split", 4000.0), db("low", "Low", -20.0, -60.0, 0.0), db("mid", "Mid", -18.0, -60.0, 0.0), db("high", "High", -18.0, -60.0, 0.0), n("ratio", "Ratio", 2.5, 1.0, 20.0), db("makeup", "Make-up", 2.0, -12.0, 24.0)]),
        d("limiter", "Limiter", dy, "Never louder than the ceiling. True peak.", vec![db("ceiling", "Ceiling", -1.0, -24.0, 0.0), db("gain", "Gain", 0.0, -24.0, 36.0), u("release", "Release", 80.0, 1.0, 1000.0, "ms")]),
        d("loudness", "Loudness", dy, "Set by the mastering tool to reach a target.", vec![u("target", "Target", -14.0, -40.0, -5.0, "LUFS"), db("gain", "Gain", 0.0, -40.0, 40.0)]),
        d("gate", "Gate", dy, "Silence below a level.", vec![db("threshold", "Threshold", -45.0, -90.0, 0.0), db("range", "Range", -40.0, -90.0, 0.0), u("attack", "Attack", 3.0, 0.1, 200.0, "ms"), u("hold", "Hold", 80.0, 0.0, 2000.0, "ms"), u("release", "Release", 150.0, 5.0, 3000.0, "ms")]),
        d("ducking", "Ducking", dy, "Lowers this sound while another track is talking.", vec![ParamDef { key: "sidechain", name: "Listen to", kind: ParamKind::Track }, db("amount", "Amount", -12.0, -48.0, 0.0), db("threshold", "Threshold", -38.0, -80.0, 0.0), u("attack", "Attack", 80.0, 1.0, 2000.0, "ms"), u("release", "Release", 400.0, 10.0, 5000.0, "ms")]),
        d("deesser", "De-esser", cl, "Softens sharp s sounds.", vec![hz("freq", "Frequency", 6500.0), db("threshold", "Threshold", -30.0, -60.0, 0.0), db("amount", "Amount", -8.0, -24.0, 0.0)]),
        d("noise_reduction", "Noise reduction", cl, "Learns steady noise and removes it.", vec![n("amount", "Amount", 60.0, 0.0, 100.0), n("smoothing", "Smoothing", 50.0, 0.0, 100.0)]),
        d("dehum", "De-hum", cl, "Removes mains hum and its harmonics.", vec![ch("mains", "Mains", "50", &["50", "60"]), n("harmonics", "Harmonics", 6.0, 1.0, 20.0), n("width", "Width", 2.0, 0.2, 20.0)]),
        d("dereverb", "Room echo", cl, "Lowers the tail a room leaves behind a voice.", vec![n("amount", "Amount", 60.0, 0.0, 100.0), u("room", "Room", 0.5, 0.2, 1.5, "s")]),
        d("voice", "Voice enhance", cl, "Clean, level and present speech in one step.", vec![n("clean", "Clean", 50.0, 0.0, 100.0), n("level", "Level", 50.0, 0.0, 100.0), n("presence", "Presence", 40.0, 0.0, 100.0), n("warmth", "Warmth", 20.0, 0.0, 100.0)]),
        d("reverb", "Reverb", sp, "A room, hall or plate.", vec![n("size", "Size", 0.5, 0.0, 1.0), u("decay", "Decay", 1.8, 0.1, 20.0, "s"), n("damping", "Damping", 0.4, 0.0, 1.0), u("predelay", "Pre-delay", 12.0, 0.0, 300.0, "ms"), u("mix", "Mix", 25.0, 0.0, 100.0, "%")]),
        d("delay", "Delay", sp, "Echoes.", vec![u("time", "Time", 320.0, 1.0, 4000.0, "ms"), n("feedback", "Feedback", 0.35, 0.0, 0.97), b("ping_pong", "Side to side", true), hz("tone", "Tone", 5000.0), u("mix", "Mix", 25.0, 0.0, 100.0, "%")]),
        d("chorus", "Chorus", sp, "Thickens with small delays.", vec![n("rate", "Rate", 0.8, 0.01, 10.0), u("depth", "Depth", 3.0, 0.0, 20.0, "ms"), u("mix", "Mix", 40.0, 0.0, 100.0, "%")]),
        d("stereo_width", "Stereo width", sp, "Narrower or wider.", vec![u("width", "Width", 100.0, 0.0, 300.0, "%")]),
        d("pitch", "Pitch", eq, "Higher or lower without changing the length.", vec![u("semitones", "Semitones", 0.0, -24.0, 24.0, "st"), u("cents", "Cents", 0.0, -100.0, 100.0, "ct")]),
        d("distortion", "Saturation", eq, "Warm drive to heavy distortion.", vec![db("drive", "Drive", 6.0, 0.0, 48.0), ch("style", "Style", "tape", &["tape", "tube", "hard", "bits"]), MIX]),
        d("telephone", "Telephone", eq, "A narrow phone or radio sound.", vec![hz("low", "Low", 400.0), hz("high", "High", 3200.0), db("drive", "Drive", 6.0, 0.0, 30.0)]),
    ]
});

pub static TRANSITIONS: LazyLock<Vec<Def>> = LazyLock::new(|| {
    let (ba, mo, ci, sh, li, di) = ("Basic", "Movement", "Cinematic", "Shapes", "Light", "Digital");
    let dir = || ch("direction", "Direction", "left", &["left", "right", "up", "down"]);
    let blur = || n("blur", "Blur", 0.6, 0.0, 2.0);
    let soft = || n("softness", "Softness", 0.05, 0.0, 1.0);
    vec![
        d("cross_dissolve", "Cross dissolve", ba, "One picture fades into the next.", vec![]),
        d("dip_to_color", "Dip to colour", ba, "Through a colour.", vec![c("color", "Colour", "#000000")]),
        d("additive_dissolve", "Additive dissolve", ba, "A bright, filmic dissolve.", vec![]),
        d("blur_dissolve", "Blur dissolve", ba, "Both sides blur as they cross.", vec![u("radius", "Radius", 60.0, 0.0, 500.0, "px")]),
        d("luma_fade", "Luma fade", ba, "Bright parts change first.", vec![soft(), b("invert", "Dark first", false)]),
        d("push", "Push", mo, "The new picture pushes the old one out.", vec![dir(), blur()]),
        d("slide", "Slide", mo, "The new picture slides over.", vec![dir(), n("shadow", "Shadow", 0.5, 0.0, 1.0)]),
        d("whip", "Whip pan", mo, "A fast pan with motion blur.", vec![dir(), n("blur", "Blur", 1.2, 0.0, 3.0)]),
        d("zoom_in", "Zoom in", mo, "Punches through into the next shot.", vec![n("amount", "Amount", 2.5, 1.0, 10.0), blur()]),
        d("zoom_out", "Zoom out", mo, "Pulls back into the next shot.", vec![n("amount", "Amount", 2.5, 1.0, 10.0), blur()]),
        d("spin", "Spin", mo, "Rotates through the cut.", vec![u("angle", "Angle", 180.0, -1080.0, 1080.0, "°"), blur()]),
        d("roll", "Roll", mo, "A tumbling camera roll.", vec![dir(), blur()]),
        d("cube", "Cube", mo, "Two faces of a turning cube.", vec![dir()]),
        d("flip", "Flip", mo, "Turns over like a card.", vec![dir()]),
        d("fold", "Fold", mo, "Folds away in strips.", vec![dir(), n("count", "Strips", 6.0, 1.0, 40.0)]),
        d("page_curl", "Page curl", mo, "Peels like paper.", vec![dir()]),
        d("elastic", "Elastic push", mo, "Pushes and settles with a bounce.", vec![dir()]),
        d("shake_cut", "Shake cut", mo, "A hard cut with an impact shake.", vec![n("amount", "Amount", 1.0, 0.0, 5.0)]),
        d("wipe", "Wipe", sh, "A straight edge crosses the frame.", vec![u("angle", "Angle", 0.0, -360.0, 360.0, "°"), soft(), c("edge_color", "Edge colour", "#ffffff"), u("edge", "Edge", 0.0, 0.0, 200.0, "px")]),
        d("circle", "Circle", sh, "Opens or closes as a circle.", vec![pt("center", "Centre", 0.5, 0.5), soft(), b("close", "Close", false)]),
        d("diamond", "Diamond", sh, "Opens as a diamond.", vec![pt("center", "Centre", 0.5, 0.5), soft()]),
        d("clock", "Clock", sh, "Sweeps around the centre.", vec![soft(), b("reverse", "Counter-clockwise", false)]),
        d("blinds", "Blinds", sh, "Strips open together.", vec![n("count", "Strips", 12.0, 1.0, 100.0), u("angle", "Angle", 0.0, -360.0, 360.0, "°"), soft()]),
        d("checker", "Checkerboard", sh, "Squares change in turn.", vec![n("count", "Squares", 10.0, 1.0, 100.0), soft()]),
        d("split", "Split", sh, "Doors open from the middle.", vec![ch("direction", "Direction", "horizontal", &["horizontal", "vertical"]), soft()]),
        d("shape_blocks", "Colour blocks", sh, "Bars of colour sweep across.", vec![dir(), c("color", "First", "#6ea8ff"), c("color2", "Second", "#101114"), n("count", "Bars", 5.0, 1.0, 30.0)]),
        d("ink", "Ink", ci, "Spreads like ink in water.", vec![n("scale", "Scale", 3.0, 0.5, 20.0), soft(), n("seed", "Seed", 1.0, 0.0, 10000.0)]),
        d("burn", "Film burn", ci, "Burns through with an orange edge.", vec![c("color", "Edge", "#ff8a2a"), n("scale", "Scale", 3.0, 0.5, 20.0), n("seed", "Seed", 1.0, 0.0, 10000.0)]),
        d("light_leak", "Light leak", li, "Warm light washes over the cut.", vec![c("color", "Colour", "#ff8a3c"), n("intensity", "Intensity", 1.2, 0.0, 5.0)]),
        d("flash", "Flash", li, "A camera flash.", vec![c("color", "Colour", "#ffffff"), n("intensity", "Intensity", 1.0, 0.0, 5.0)]),
        d("lens_flare", "Flare sweep", li, "A flare crosses as the picture changes.", vec![c("color", "Colour", "#bcd8ff"), n("intensity", "Intensity", 1.0, 0.0, 5.0)]),
        d("defocus", "Rack focus", ci, "Loses focus and finds the next shot.", vec![u("radius", "Radius", 40.0, 0.0, 300.0, "px")]),
        d("ripple", "Ripple", ci, "A water ring carries the change.", vec![pt("center", "Centre", 0.5, 0.5), n("height", "Height", 0.03, 0.0, 0.3)]),
        d("morph", "Flow morph", ci, "Bends one picture into the next. Good for jump cuts.", vec![]),
        d("glitch", "Glitch", di, "Breaks up and resolves.", vec![n("amount", "Amount", 1.0, 0.0, 3.0), n("seed", "Seed", 1.0, 0.0, 10000.0)]),
        d("pixelate", "Pixelate", di, "Dissolves into large pixels.", vec![n("size", "Size", 60.0, 2.0, 400.0)]),
        d("rgb_split", "Colour split", di, "Channels separate through the cut.", vec![n("amount", "Amount", 1.0, 0.0, 5.0)]),
        d("static", "Static", di, "Television noise.", vec![n("amount", "Amount", 1.0, 0.0, 1.0)]),
        d("data_mosh", "Smear", di, "Drags the old picture along its movement.", vec![n("amount", "Amount", 1.0, 0.0, 5.0)]),
        d("crossfade", "Audio crossfade", "Audio", "Equal power. For audio tracks.", vec![ch("curve", "Curve", "equal_power", &["equal_power", "linear", "s_curve"])]),
    ]
});

pub fn effect(kind: &str) -> Option<&'static Def> {
    EFFECTS.iter().find(|e| e.kind == kind)
}
pub fn audio_effect(kind: &str) -> Option<&'static Def> {
    AUDIO_EFFECTS.iter().find(|e| e.kind == kind)
}
pub fn transition(kind: &str) -> Option<&'static Def> {
    TRANSITIONS.iter().find(|e| e.kind == kind)
}
pub fn generator(kind: &str) -> Option<&'static Def> {
    GENERATORS.iter().find(|e| e.kind == kind)
}

/// The closest known name, for error messages.
pub fn suggest(kind: &str, list: &'static [Def]) -> String {
    let score = |a: &str| {
        let (a, b) = (a.replace('_', ""), kind.to_lowercase().replace(['_', ' ', '-'], ""));
        let common = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
        common + if a.contains(&b) || b.contains(&a) { 10 } else { 0 }
    };
    let best = list.iter().max_by_key(|d| score(d.kind)).filter(|d| score(d.kind) > 1);
    match best {
        Some(d) => format!("Did you mean '{}'?", d.kind),
        None => "List the available kinds first.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn names_are_unique_and_defaults_are_valid() {
        for (label, list) in [("effects", &*EFFECTS), ("audio", &*AUDIO_EFFECTS), ("transitions", &*TRANSITIONS), ("generators", &*GENERATORS)] {
            let kinds: HashSet<_> = list.iter().map(|d| d.kind).collect();
            assert_eq!(kinds.len(), list.len(), "{label} has a duplicate kind");
            for def in list {
                let keys: HashSet<_> = def.params.iter().map(|p| p.key).collect();
                assert_eq!(keys.len(), def.params.len(), "{} has a duplicate key", def.kind);
                for p in &def.params {
                    let v = p.default_value();
                    assert_eq!(p.check(v.clone()).as_ref(), Ok(&v), "{}.{}", def.kind, p.key);
                }
            }
        }
    }

    #[test]
    fn checks_explain_problems() {
        let p = effect("glitch").unwrap().param("amount").unwrap();
        assert_eq!(p.check(Value::Num(900.0)), Ok(Value::Num(100.0)));
        assert!(p.check(Value::from("lots")).unwrap_err().contains("needs a number"));
        assert!(suggest("gausian", &EFFECTS).contains("gaussian_blur"));
    }
}
