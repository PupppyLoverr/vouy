//! Values that several formats share: effective levels, sizes, text and colours.

use crate::curve::{self, Baked};
use vv_core::registry;
use vv_core::*;

/// Width and height a clip's own picture has, or the frame size when it is not known.
pub fn native_size(p: &Project, s: &Sequence, c: &Clip) -> (f64, f64) {
    let own = match &c.content {
        Content::Media { media } => p.media(*media).map(|m| (m.info.width, m.info.height)),
        Content::Multicam { multicam, angle } => {
            p.multicam(*multicam).and_then(|m| m.angles.get(*angle)).and_then(|a| p.media(a.media)).map(|m| (m.info.width, m.info.height))
        }
        Content::Sequence { sequence } => p.sequence(*sequence).map(|q| (q.settings.width, q.settings.height)),
        _ => None,
    };
    let (w, h) = own.filter(|(w, h)| *w > 0 && *h > 0).unwrap_or((s.settings.width, s.settings.height));
    (w as f64, h as f64)
}

/// How much `fit` scales a picture of size `own` to a frame of size `frame`. None for `stretch`, which is uneven.
pub fn fit_scale(fit: &str, own: (f64, f64), frame: (f64, f64)) -> Option<f64> {
    let (x, y) = (frame.0 / own.0, frame.1 / own.1);
    match fit {
        "none" => Some(1.0),
        "fill" => Some(x.max(y)),
        "stretch" if (x - y).abs() > 1e-9 => None,
        _ => Some(x.min(y)),
    }
}

pub fn fixed(m: &ParamMap, def: &registry::Def, key: &str) -> Value {
    m.get(key).map(|q| q.at(0.0, 30.0)).or_else(|| def.param(key).map(|d| d.default_value())).unwrap_or(Value::Num(0.0))
}

/// Level of a clip in dB with the level of its track added, and whether the track changed it.
pub struct Level {
    pub base: f64,
    pub keys: Option<Baked>,
    pub track: bool,
}

fn joined(c: &Clip, t: &Track, key: &str, fps: f64, tol: f64, lo: f64, hi: f64) -> Level {
    let zero = Param::from(0.0);
    let (a, b) = (c.audio.params.get(key).unwrap_or(&zero), t.channel.params.get(key).unwrap_or(&zero));
    let track = b.animated() || b.value.num() != 0.0;
    let base = (a.at(0.0, fps).num() + b.at(c.start as f64, fps).num()).clamp(lo, hi);
    let keys = if b.animated() {
        let f = |x: f64| vec![(a.at(x, fps).num() + b.at(x + c.start as f64, fps).num()).clamp(lo, hi)];
        Some(Baked { keys: curve::sample(c.duration, tol, f), flattened: true })
    } else {
        curve::bake(a, c.duration, fps, tol).map(|mut k| {
            k.keys.iter_mut().for_each(|(_, v)| v[0] = (v[0] + b.value.num()).clamp(lo, hi));
            k
        })
    };
    Level { base, keys: keys.filter(|k| k.keys.len() > 1), track }
}

pub fn volume(c: &Clip, t: &Track, fps: f64) -> Level {
    joined(c, t, "volume", fps, 0.1, -96.0, 24.0)
}

pub fn pan(c: &Clip, t: &Track, fps: f64) -> Level {
    joined(c, t, "pan", fps, 0.01, -1.0, 1.0)
}

pub fn fade(c: &Clip, key: &str) -> i64 {
    c.audio.params.get(key).map_or(0, |q| q.value.num().round().clamp(0.0, c.duration as f64) as i64)
}

pub fn gain(db: f64) -> f64 {
    if db <= -96.0 { 0.0 } else { 10f64.powf(db / 20.0) }
}

pub fn decibels(gain: f64) -> f64 {
    if gain <= 1.6e-5 { -96.0 } else { (20.0 * gain.log10()).clamp(-96.0, 24.0) }
}

/// Up to six decimals without trailing zeros.
pub fn short(v: f64) -> String {
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() { "0".into() } else { s.into() }
}

/// Drops what rounding in a file added to a place in pixels.
pub fn tidy(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0 + 0.0
}

pub fn hex(c: [f32; 4]) -> String {
    let b = c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    if b[3] == 255 { format!("#{:02x}{:02x}{:02x}", b[0], b[1], b[2]) } else { format!("#{:02x}{:02x}{:02x}{:02x}", b[0], b[1], b[2], b[3]) }
}

/// The words a title or counter shows, with its letter case applied.
pub fn title_text(c: &Clip) -> String {
    let Content::Generator { kind } = &c.content else { return String::new() };
    let Some(def) = registry::generator(kind) else { return String::new() };
    let get = |k: &str| fixed(&c.params, def, k);
    let text = if kind == "counter" {
        let fps = 30.0;
        let at = |k: &str| c.params.get(k).map(|q| q.at(c.duration as f64, fps)).unwrap_or_else(|| get(k)).num();
        let v = at("from") + (at("to") - at("from")) * at("progress");
        let mut n = format!("{:.*}", at("decimals").clamp(0.0, 6.0) as usize, v);
        if get("grouping").bool() {
            let (sign, rest) = n.strip_prefix('-').map_or(("", n.as_str()), |r| ("-", r));
            let (whole, frac) = rest.split_once('.').map_or((rest, String::new()), |(a, b)| (a, format!(".{b}")));
            let mut g = String::new();
            for (i, ch) in whole.chars().enumerate() {
                if i > 0 && (whole.len() - i) % 3 == 0 {
                    g.push(',');
                }
                g.push(ch);
            }
            n = format!("{sign}{g}{frac}");
        }
        format!("{}{n}{}", get("prefix").text(), get("suffix").text())
    } else {
        get("text").text()
    };
    apply_case(&text, &get("case").text())
}

pub fn apply_case(text: &str, case: &str) -> String {
    match case {
        "upper" => text.to_uppercase(),
        "lower" => text.to_lowercase(),
        "title" => {
            let mut start = true;
            text.chars()
                .flat_map(|c| {
                    let out: Vec<char> = if start { c.to_uppercase().collect() } else { vec![c] };
                    start = c.is_whitespace();
                    out
                })
                .collect()
        }
        _ => text.into(),
    }
}

/// Text of a caption clip.
pub fn caption_text(c: &Clip) -> String {
    if let Some(t) = c.params.get("text").map(|q| q.value.text()).filter(|t| !t.trim().is_empty()) {
        return t;
    }
    match &c.content {
        Content::Caption { words } => words.iter().map(|w| w.text.trim()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "),
        _ => String::new(),
    }
}

const FACES: [&str; 9] = ["Thin", "ExtraLight", "Light", "Regular", "Medium", "SemiBold", "Bold", "ExtraBold", "Black"];

pub fn face(weight: f64) -> &'static str {
    FACES[((weight / 100.0).round() as usize).clamp(1, 9) - 1]
}

/// Weight and slant from a style name such as `Semi Bold Italic`.
pub fn weight(face: &str) -> (f64, bool) {
    let f = face.to_lowercase().replace([' ', '-', '_'], "");
    let italic = f.contains("italic") || f.contains("oblique");
    let f = f.replace("italic", "").replace("oblique", "");
    let w = match f.as_str() {
        "thin" | "hairline" => 100.0,
        "extralight" | "ultralight" => 200.0,
        "light" => 300.0,
        "medium" => 500.0,
        "semibold" | "demibold" | "demi" => 600.0,
        "bold" => 700.0,
        "extrabold" | "ultrabold" | "heavy" => 800.0,
        "black" => 900.0,
        _ => 400.0,
    };
    (w, italic)
}

/// Settings of a title that no other editor reads: names of what is used beyond plain styled text.
pub fn title_losses(c: &Clip) -> Vec<String> {
    let Content::Generator { kind } = &c.content else { return vec![] };
    let Some(def) = registry::generator(kind) else { return vec![] };
    let mut v = vec![];
    let get = |k: &str| fixed(&c.params, def, k);
    for (k, what) in [("anim_in", "Title animation in"), ("anim_out", "Title animation out")] {
        let a = get(k).text();
        if a != "none" {
            v.push(format!("{what} '{}'", a.replace('_', " ")));
        }
    }
    if get("fill").text() == "gradient" {
        v.push("Gradient fill of titles".into());
    }
    if get("box_color").color()[3] > 0.0 {
        v.push("Box behind titles".into());
    }
    if get("stroke_only").bool() {
        v.push("Outline only titles".into());
    }
    if get("wrap").num() > 0.0 {
        v.push("Wrap width of titles".into());
    }
    if c.params.iter().any(|(k, q)| q.animated() && !(kind == "counter" && k == "progress")) {
        v.push("Keyframes on title settings".into());
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counters_and_case() {
        let mut c = Clip::new(1, "n", Content::Generator { kind: "counter".into() }, 0, 30);
        c.params.insert("to".into(), Param::from(1234567.5));
        c.params.insert("decimals".into(), Param::from(1.0));
        c.params.insert("prefix".into(), Param::from("$"));
        assert_eq!(title_text(&c), "$1,234,567.5");
        assert_eq!(apply_case("hello big world", "title"), "Hello Big World");
        assert_eq!((short(1.5), short(-0.0000001), short(20.0)), ("1.5".into(), "0".into(), "20".into()));
        assert_eq!(weight("Semi Bold Italic"), (600.0, true));
        for w in 1..=9 {
            assert_eq!(weight(face(w as f64 * 100.0)).0, w as f64 * 100.0);
        }
        for db in [-60.0, -6.0, 0.0, 6.0] {
            assert!((decibels(gain(db)) - db).abs() < 1e-9);
        }
    }
}
