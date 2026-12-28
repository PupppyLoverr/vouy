//! Framing, colour and slow movement.

use super::kit::{Draft, keyed, map, plural};
use super::presets::presets;
use crate::{AiError, Plan, Result, Toolbox};
use vv_core::edit::Target;
use vv_core::*;

/// Width and height as seen. Nothing when one of them is not known.
pub(crate) fn upright(m: &MediaItem) -> [f64; 2] {
    if m.info.width == 0 || m.info.height == 0 { [0.0, 0.0] } else { [m.info.width as f64, m.info.height as f64] }
}

/// Size of the layer in sequence pixels at 100 percent.
pub(crate) fn layer(m: &MediaItem, s: &SequenceSettings, fill: bool) -> [f64; 2] {
    let (w, h) = (s.width as f64, s.height as f64);
    let [mw, mh] = upright(m);
    if mw == 0.0 {
        return [w, h];
    }
    let k = if fill { (w / mw).max(h / mh) } else { (w / mw).min(h / mh) };
    [mw * k, mh * k]
}

/// The most interesting point of a shot: a face when there is one.
pub(crate) fn focus(shot: Option<&Shot>) -> [f64; 2] {
    let Some(s) = shot else { return [0.5, 0.5] };
    if let Some(f) = s.faces.iter().max_by(|a, b| (a[2] * a[3]).total_cmp(&(b[2] * b[3]))) {
        return [(f[0] + f[2] / 2.0) as f64, (f[1] + f[3] * 0.55) as f64];
    }
    if s.focus == [0.0, 0.0] { [0.5, 0.5] } else { s.focus.map(|v| v.clamp(0.0, 1.0) as f64) }
}

pub(crate) fn shot_at(m: &MediaItem, seconds: f64) -> Option<&Shot> {
    let a = m.analysis.as_ref()?;
    a.shots.iter().find(|s| seconds >= s.start && seconds < s.end).or_else(|| a.shots.iter().min_by(|x, y| (x.start - seconds).abs().total_cmp(&(y.start - seconds).abs())))
}

/// Position that brings a point of the layer as near to the middle as it can go without showing an edge.
pub(crate) fn centre_on(layer: [f64; 2], scale: f64, s: &SequenceSettings, point: [f64; 2]) -> [f64; 2] {
    let frame = [s.width as f64, s.height as f64];
    [0, 1].map(|i| {
        let shown = layer[i] * scale;
        let room = ((shown - frame[i]) / 2.0).max(0.0);
        ((0.5 - point[i]) * shown).clamp(-room, room).round()
    })
}

/// Scale factor and position for showing a clip closer, held on its focus.
pub(crate) fn closer(p: &Project, s: &SequenceSettings, c: &Clip, by: f64) -> (f64, [f64; 2]) {
    let Content::Media { media } = &c.content else { return (by, c.transform.get("position").map_or([0.0; 2], |q| q.value.point())) };
    let Some(m) = p.media(*media) else { return (by, [0.0; 2]) };
    let fill = c.transform.get("fit").is_some_and(|f| f.value.text() == "fill");
    let now = c.transform.get("scale").map_or(100.0, |q| q.value.point()[0]) / 100.0;
    (by, centre_on(layer(m, s, fill), now * by, s, focus(shot_at(m, c.src_in + 0.1))))
}

/// Average light and colour of the part of the source a clip shows.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tone {
    pub color: [f64; 3],
    pub colorful: f64,
}

pub(crate) fn luma(c: [f64; 3]) -> f64 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

pub(crate) fn tone_of(shot: &Shot) -> Option<Tone> {
    let mut c = shot.color.map(|v| v.clamp(0.0, 1.0) as f64);
    if c.iter().all(|v| *v <= 0.004) {
        if shot.brightness <= 0.01 {
            return None;
        }
        c = [shot.brightness as f64; 3];
    }
    Some(Tone { color: c, colorful: shot.colorfulness.max(0.0) as f64 })
}

fn tone(p: &Project, rate: Rate, c: &Clip) -> Option<Tone> {
    let (m, offset) = super::listen::source(p, c, false)?;
    let a = m.analysis.as_ref()?;
    let (from, to) = (c.src_in + offset, c.src_in + offset + c.source_span(rate).max(0.04));
    let (mut sum, mut total) = (Tone { color: [0.0; 3], colorful: 0.0 }, 0.0);
    for s in a.shots.iter().filter(|s| s.end > from && s.start < to) {
        let Some(t) = tone_of(s) else { continue };
        let w = (s.end.min(to) - s.start.max(from)).max(1e-3);
        (0..3).for_each(|i| sum.color[i] += t.color[i] * w);
        sum.colorful += t.colorful * w;
        total += w;
    }
    (total > 0.0).then(|| Tone { color: sum.color.map(|v| v / total), colorful: sum.colorful / total })
}

/// Colour effects that move one tone toward another. `strength` from 0 to 1. Empty when the change would not be seen.
pub(crate) fn transfer(from: Tone, to: Tone, strength: f64) -> Vec<(&'static str, ParamMap)> {
    let (a, b) = (luma(from.color).max(0.02), luma(to.color).max(0.02));
    // Means are stored for a 2.4 display, exposure works on light.
    let ev = (2.4 * (b / a).log2() * strength).clamp(-2.0, 2.0);
    let gain: Vec<f64> = (0..3).map(|i| (((to.color[i] / b) / (from.color[i] / a).max(0.05) - 1.0) * strength).clamp(-0.35, 0.35)).collect();
    let sat = if from.colorful > 0.01 && to.colorful > 0.01 { ((to.colorful / from.colorful - 1.0) * 100.0 * strength).clamp(-50.0, 50.0) } else { 0.0 };
    let round = |v: f64, k: f64| (v * k).round() / k;
    let mut out = vec![];
    if gain.iter().any(|g| g.abs() >= 0.012) {
        out.push(("wheels", map([("gain", Value::from([round(gain[0], 1000.0), round(gain[1], 1000.0), round(gain[2], 1000.0), 0.0]))])));
    }
    let mut basic = ParamMap::new();
    if ev.abs() >= 0.05 {
        basic.insert("exposure".into(), round(ev, 100.0).into());
    }
    if sat.abs() >= 4.0 {
        basic.insert("saturation".into(), round(sat, 1.0).into());
    }
    if !basic.is_empty() {
        out.push(("color", basic));
    }
    out
}

pub fn match_color(project: &Project, reference: Id, clips: &[Id]) -> Result<Plan> {
    let (s, _, r) = project.find_clip(reference).ok_or_else(|| AiError::Invalid("The reference clip does not exist.".into()))?;
    let mut d = Draft::new(project, "Match colour");
    let Some(goal) = tone(project, s.settings.rate, r) else {
        d.warn(format!("'{}' has not been analysed, so its colour is not known. Analyse it first.", r.name));
        return Ok(d.finish("Nothing was changed."));
    };
    let (mut done, mut same) = (0, 0);
    for id in clips.iter().filter(|c| **c != reference) {
        let Some((sq, t, c)) = project.find_clip(*id) else {
            d.warn(format!("Clip {id} does not exist."));
            continue;
        };
        if t.kind != TrackKind::Video {
            continue;
        }
        if t.locked {
            d.warn(format!("Track '{}' is locked, so '{}' was left alone.", t.name, c.name));
            continue;
        }
        let Some(now) = tone(project, sq.settings.rate, c) else {
            d.warn(format!("'{}' has not been analysed, so it was left alone.", c.name));
            continue;
        };
        let fx = transfer(now, goal, 1.0);
        if fx.is_empty() {
            same += 1;
            continue;
        }
        if c.effects.iter().any(|e| e.enabled && registry::effect(&e.kind).is_some_and(|d| d.category == "Colour")) {
            d.warn(format!("'{}' already has colour effects. The match comes after them, so check it.", c.name));
        }
        let far = (luma(now.color) - luma(goal.color)).abs() + (0..3).map(|i| (now.color[i] - goal.color[i]).abs()).fold(0.0, f64::max);
        d.step(format!("Match '{}' to '{}'", c.name, r.name), describe(&fx), (0.95 - far * 0.6).clamp(0.4, 0.95) as f32).at = Some([c.start, c.end()]);
        for (kind, params) in fx {
            d.run(Command::AddEffect { target: Target::Clip { id: *id }, kind: kind.into(), params, index: None })?;
        }
        done += 1;
    }
    Ok(d.finish(match (done, same) {
        (0, 0) => "Nothing was changed.".to_string(),
        (0, n) => format!("{} already match.", plural(n, "clip", "clips")),
        (n, _) => format!("Matches {} to '{}'.", plural(n, "clip", "clips"), r.name),
    }))
}

fn describe(fx: &[(&'static str, ParamMap)]) -> String {
    let get = |k: &str| fx.iter().find_map(|(_, m)| m.get(k)).map(|p| p.value.clone());
    let mut v = vec![];
    if let Some(e) = get("exposure").map(|e| e.num()) {
        v.push(format!("{:.1} stops {}", e.abs(), if e > 0.0 { "brighter" } else { "darker" }));
    }
    if let Some(g) = get("gain").map(|g| g.list()) {
        let warm = g[0] - g[2];
        v.push(if warm > 0.03 { "warmer" } else if warm < -0.03 { "cooler" } else { "colour balance moved a little" }.to_string());
    }
    if let Some(s) = get("saturation").map(|s| s.num()) {
        v.push(if s > 0.0 { "more colour" } else { "less colour" }.into());
    }
    super::text::capital(&super::talk::list(&v)) + "."
}

/// A look that is built in: names people use for it and its effects.
pub(crate) struct Look {
    pub name: &'static str,
    pub words: &'static str,
    pub fx: fn() -> Vec<(&'static str, ParamMap)>,
}

fn rgb(r: f64, g: f64, b: f64, m: f64) -> Value {
    Value::from([r, g, b, m])
}

pub(crate) const LOOKS: &[Look] = &[
    Look { name: "Cinematic", words: "cinematic film movie filmic hollywood blockbuster teal orange teal_and_orange", fx: || {
        vec![
            ("color", map([("contrast", 14.0.into()), ("highlights", (-12.0).into()), ("saturation", (-6.0).into())])),
            ("wheels", map([("lift", rgb(-0.012, 0.0, 0.022, -0.008)), ("gain", rgb(0.045, 0.008, -0.05, 0.0))])),
            ("vignette", map([("amount", 22.0.into()), ("softness", 0.8.into())])),
            ("film_grain", map([("amount", 8.0.into())])),
        ]
    } },
    Look { name: "Documentary", words: "documentary natural neutral realistic honest", fx: || {
        vec![
            ("color", map([("contrast", 8.0.into()), ("shadows", 6.0.into()), ("vibrance", 8.0.into())])),
            ("wheels", map([("gain", rgb(0.018, 0.004, -0.02, 0.0))])),
            ("vignette", map([("amount", 14.0.into()), ("softness", 0.9.into())])),
        ]
    } },
    Look { name: "Warm film", words: "warm cosy cozy golden golden_hour sunset romantic emotional wedding nostalgic western desert", fx: || {
        vec![
            ("color", map([("contrast", 6.0.into()), ("temperature", 16.0.into()), ("highlights", (-10.0).into()), ("vibrance", 6.0.into())])),
            ("wheels", map([("lift", rgb(0.014, 0.004, -0.006, 0.004))])),
            ("glow", map([("intensity", 0.18.into()), ("threshold", 0.75.into()), ("tint", "#ffe2bd".into())])),
            ("film_grain", map([("amount", 9.0.into())])),
        ]
    } },
    Look { name: "Vintage", words: "vintage retro old faded analog analogue seventies 70s kodak polaroid super8 super_8 8mm 16mm home_movie home_movies", fx: || {
        vec![
            ("color", map([("contrast", (-8.0).into()), ("blacks", 18.0.into()), ("saturation", (-18.0).into()), ("temperature", 14.0.into())])),
            ("wheels", map([("lift", rgb(0.03, 0.018, 0.0, 0.0)), ("gain", rgb(0.03, 0.01, -0.06, 0.0))])),
            ("vignette", map([("amount", 30.0.into())])),
            ("film_grain", map([("amount", 22.0.into()), ("size", 2.0.into())])),
        ]
    } },
    Look { name: "Moody", words: "moody dark dramatic gritty thriller tense horror gloomy brooding", fx: || {
        vec![
            ("color", map([("exposure", (-0.25).into()), ("contrast", 20.0.into()), ("saturation", (-20.0).into()), ("shadows", (-10.0).into())])),
            ("wheels", map([("lift", rgb(-0.012, 0.002, 0.016, 0.0)), ("gain", rgb(-0.012, 0.0, 0.02, 0.0))])),
            ("vignette", map([("amount", 38.0.into())])),
        ]
    } },
    Look { name: "Clean", words: "clean crisp bright fresh airy corporate product commercial minimal modern", fx: || {
        vec![("color", map([("exposure", 0.12.into()), ("contrast", 7.0.into()), ("shadows", 10.0.into()), ("vibrance", 12.0.into())]))]
    } },
    Look { name: "Vibrant", words: "vibrant colourful colorful vivid punchy pop saturated summer tropical travel", fx: || {
        vec![("color", map([("contrast", 12.0.into()), ("vibrance", 30.0.into()), ("saturation", 8.0.into())]))]
    } },
    Look { name: "Black and white", words: "noir black_and_white monochrome greyscale grayscale bw", fx: || {
        vec![
            ("mono", ParamMap::new()),
            ("color", map([("contrast", 18.0.into())])),
            ("vignette", map([("amount", 26.0.into())])),
            ("film_grain", map([("amount", 16.0.into()), ("color", 0.0.into())])),
        ]
    } },
    Look { name: "Dreamy", words: "dreamy soft ethereal dream fairy magical haze hazy memory memories flashback", fx: || {
        vec![
            ("color", map([("contrast", (-10.0).into()), ("highlights", (-8.0).into()), ("vibrance", 8.0.into())])),
            ("glow", map([("intensity", 0.45.into()), ("threshold", 0.6.into()), ("radius", 70.0.into())])),
        ]
    } },
    Look { name: "Neon", words: "neon matrix cyberpunk cyber synthwave futuristic scifi sci_fi club", fx: || {
        vec![
            ("color", map([("contrast", 18.0.into()), ("vibrance", 24.0.into())])),
            ("wheels", map([("lift", rgb(-0.01, -0.012, 0.035, 0.0)), ("gain", rgb(0.05, -0.04, 0.06, 0.0))])),
            ("glow", map([("intensity", 0.4.into()), ("threshold", 0.6.into())])),
        ]
    } },
    Look { name: "Bleach bypass", words: "bleach bypass bleach_bypass war silver harsh", fx: || {
        vec![("color", map([("contrast", 28.0.into()), ("saturation", (-42.0).into()), ("highlights", 8.0.into())]))]
    } },
    Look { name: "Cold", words: "cold cool blue winter icy arctic steel night nighttime moonlight", fx: || {
        vec![
            ("color", map([("contrast", 8.0.into()), ("temperature", (-20.0).into()), ("saturation", (-8.0).into())])),
            ("wheels", map([("lift", rgb(-0.01, 0.0, 0.018, 0.0))])),
        ]
    } },
    Look { name: "Pastel", words: "pastel cute wes anderson candy", fx: || {
        vec![("color", map([("exposure", 0.15.into()), ("contrast", (-16.0).into()), ("blacks", 14.0.into()), ("saturation", (-12.0).into()), ("vibrance", 14.0.into())]))]
    } },
];

/// The best look for some words: name and effects. The library comes first when its presets are set.
pub(crate) fn find_look(words: &str, tools: &dyn Toolbox) -> Option<(String, Vec<(String, ParamMap)>)> {
    if let Some(p) = presets() {
        for (id, name) in tools.find("look", words).into_iter().take(3) {
            if let Some(fx) = (p.look)(&id).filter(|f| !f.is_empty()) {
                return Some((name, fx));
            }
        }
    }
    let text = format!(" {} ", words.to_lowercase().replace('_', " ").split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "));
    LOOKS
        .iter()
        .map(|l| (l.words.split(' ').filter(|k| text.contains(&format!(" {} ", k.replace('_', " ")))).count() + usize::from(text.contains(&format!(" {} ", l.name.to_lowercase()))), l))
        .rev()
        .max_by_key(|(n, _)| *n)
        .filter(|(n, _)| *n > 0)
        .map(|(_, l)| (l.name.to_string(), (l.fx)().into_iter().map(|(k, p)| (k.to_string(), p)).collect()))
}

/// Slow movements for stills and static shots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Drift {
    None,
    In,
    Out,
    /// Travels across a picture that is wider or taller than the frame.
    Across,
}

/// Transform settings that fill the frame, look at `point` and move slowly. `zoom` is the full change, such as 1.08.
pub(crate) fn drift(m: &MediaItem, s: &SequenceSettings, point: [f64; 2], drift: Drift, zoom: f64, frames: i64) -> ParamMap {
    let mut t = ParamMap::new();
    let whole = upright(m);
    let shape = (whole[0] / whole[1].max(1.0)) / (s.width as f64 / s.height as f64);
    let differs = whole[0] > 0.0 && (shape - 1.0).abs() > 0.01;
    if differs {
        t.insert("fit".into(), "fill".into());
    }
    let size = layer(m, s, true);
    let last = (frames - 1).max(1);
    let pct = |k: f64| Value::from([(k * 1e4).round() / 100.0; 2]);
    match drift {
        Drift::None => {
            let p = centre_on(size, 1.0, s, point);
            if p != [0.0, 0.0] {
                t.insert("position".into(), Value::from(p).into());
            }
        }
        Drift::In | Drift::Out => {
            let (a, b) = if drift == Drift::In { (1.0, zoom) } else { (zoom, 1.0) };
            // Half way to the point keeps the move calm.
            let near = |k: f64| {
                let full = centre_on(size, k, s, point);
                let base = centre_on(size, 1.0, s, point);
                if differs { [base[0] + (full[0] - base[0]) * 0.5, base[1] + (full[1] - base[1]) * 0.5].map(f64::round) } else { full.map(|v| (v * 0.6).round()) }
            };
            t.insert("scale".into(), keyed([(0, pct(a), Ease::EaseInOut), (last, pct(b), Ease::Linear)]));
            let (p, q) = (near(a), near(b));
            if p != q {
                t.insert("position".into(), keyed([(0, Value::from(p), Ease::EaseInOut), (last, Value::from(q), Ease::Linear)]));
            } else if p != [0.0, 0.0] {
                t.insert("position".into(), Value::from(p).into());
            }
        }
        Drift::Across => {
            let room = [(size[0] - s.width as f64) / 2.0, (size[1] - s.height as f64) / 2.0].map(|r| r.max(0.0));
            let end = centre_on(size, 1.0, s, point);
            let axis = usize::from(room[1] > room[0]);
            // Ends on the point and starts from the far side, over a third of the free space at most.
            let way = if end[axis] <= 0.0 { 1.0 } else { -1.0 };
            let mut start = end;
            start[axis] = (end[axis] + way * room[axis].min(size[axis] * 0.12)).clamp(-room[axis], room[axis]).round();
            t.insert("position".into(), keyed([(0, Value::from(start), Ease::EaseInOut), (last, Value::from(end), Ease::Linear)]));
        }
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transfer_moves_toward_the_goal() {
        let t = |r, g, b| Tone { color: [r, g, b], colorful: 0.3 };
        let fx = transfer(t(0.2, 0.2, 0.3), t(0.45, 0.4, 0.3), 1.0);
        let gain = fx.iter().find(|f| f.0 == "wheels").unwrap().1["gain"].value.list();
        assert!(gain[0] > 0.0 && gain[2] < 0.0);
        assert!(fx.iter().find(|f| f.0 == "color").unwrap().1["exposure"].value.num() > 1.0);
        assert!(transfer(t(0.4, 0.4, 0.4), t(0.4, 0.4, 0.4), 1.0).is_empty());
    }

    #[test]
    fn looks_are_found_by_word_and_are_valid() {
        struct None;
        impl Toolbox for None {
            fn asset(&self, _: &crate::AssetRequest) -> Result<MediaItem> {
                Err(AiError::Failed("none".into()))
            }
            fn find(&self, _: &str, _: &str) -> Vec<(String, String)> {
                vec![]
            }
            fn sound(&self, _: &MediaItem) -> Result<Vec<f32>> {
                Ok(vec![])
            }
            fn models(&self) -> std::path::PathBuf {
                Default::default()
            }
        }
        for (w, n) in [("make it teal and orange", "Cinematic"), ("noir", "Black and white"), ("old retro", "Vintage"), ("golden_hour", "Warm film")] {
            assert_eq!(find_look(w, &None).unwrap().0, n, "{w}");
        }
        for l in LOOKS {
            for (k, p) in (l.fx)() {
                let def = registry::effect(k).unwrap();
                for (key, v) in &p {
                    let q = def.param(key).unwrap_or_else(|| panic!("{} has no {key}", l.name));
                    assert_eq!(q.check(v.value.clone()).as_ref(), Ok(&v.value), "{} {key}", l.name);
                }
            }
        }
    }
}
