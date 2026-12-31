//! Motion files: which part of a page moves, how, and when. The agent and the
//! motion page edit the same `.motion.json`, and it exports to CSS, plain
//! JavaScript and SwiftUI.

use std::path::{Component, Path, PathBuf};

use serde_json::{Value, json};

pub const EXT: &str = ".motion.json";
/// Fast start, long soft landing.
pub const SOFT: Ease = [0.22, 1., 0.36, 1.];
pub const EVEN: Ease = [0., 0., 1., 1.];
pub const BOTH: Ease = [0.65, 0., 0.35, 1.];
pub const SLOW: Ease = [0.5, 0., 0.75, 0.];
const SINE: Ease = [0.37, 0., 0.63, 1.];
const MADE: &str = "Made by Vouy from ";

/// The two handles of a CSS cubic-bezier: x1, y1, x2, y2.
pub type Ease = [f32; 4];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Trigger { Load, View, Scroll, Hover, Click }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Prop { X, Y, Scale, Rotate, Opacity, Blur, Clip, Count }

pub const PROPS: [(Prop, &str); 8] = [(Prop::X, "x"), (Prop::Y, "y"), (Prop::Scale, "scale"), (Prop::Rotate, "rotate"), (Prop::Opacity, "opacity"), (Prop::Blur, "blur"), (Prop::Clip, "clip"), (Prop::Count, "count")];
pub const TRIGGERS: [(Trigger, &str); 5] = [(Trigger::Load, "load"), (Trigger::View, "view"), (Trigger::Scroll, "scroll"), (Trigger::Hover, "hover"), (Trigger::Click, "click")];

impl Prop {
    pub fn name(self) -> &'static str { PROPS.iter().find(|p| p.0 == self).map_or("", |p| p.1) }
    /// The value of something that is not being moved.
    pub fn rest(self) -> f32 {
        match self { Prop::Scale | Prop::Opacity => 1., Prop::Clip | Prop::Count => 100., _ => 0. }
    }
    fn range(self) -> (f32, f32) {
        match self {
            Prop::X | Prop::Y => (-10_000., 10_000.),
            Prop::Scale => (0., 20.),
            Prop::Rotate => (-3_600., 3_600.),
            Prop::Opacity => (0., 1.),
            Prop::Blur => (0., 200.),
            Prop::Clip | Prop::Count => (0., 100.),
        }
    }
    pub fn fit(self, v: f32) -> f32 { let (a, b) = self.range(); v.clamp(a, b) }
}

impl Trigger {
    pub fn name(self) -> &'static str { TRIGGERS.iter().find(|t| t.0 == self).map_or("", |t| t.1) }
}

/// `ease` is how the value travels from this key to the next.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Key { pub t: f32, pub v: f32, pub ease: Ease }

#[derive(Clone, PartialEq, Debug)]
pub struct Track {
    pub target: String,
    pub prop: Prop,
    /// `x` and `y` in percent of the element's own size instead of px.
    pub percent: bool,
    /// How much later each next match of `target` starts, in ms.
    pub stagger: f32,
    pub keys: Vec<Key>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Motion { pub name: String, pub duration: f32, pub repeat: bool, pub trigger: Trigger, pub tracks: Vec<Track> }

pub fn is_motion(path: &Path) -> bool {
    path.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().ends_with(EXT))
}

fn num(v: &Value) -> Option<f32> { v.as_f64().map(|n| n as f32).filter(|n| n.is_finite()) }

fn ease_of(v: &Value) -> Result<Ease, String> {
    if v.is_null() { return Ok(SOFT) }
    if let Some(name) = v.as_str() {
        return match name { "soft" => Ok(SOFT), "even" | "linear" => Ok(EVEN), "both" => Ok(BOTH), "slow" => Ok(SLOW), _ => Err(format!("No speed curve '{name}'. Use soft, even, both, slow or [x1,y1,x2,y2].")) };
    }
    let e: Vec<f32> = v.as_array().into_iter().flatten().filter_map(num).collect();
    let e: Ease = e.try_into().map_err(|_| "ease needs four numbers: x1, y1, x2, y2.".to_string())?;
    if !(0. ..=1.).contains(&e[0]) || !(0. ..=1.).contains(&e[2]) { return Err("x1 and x2 of an ease go from 0 to 1.".into()) }
    if !(-2. ..=3.).contains(&e[1]) || !(-2. ..=3.).contains(&e[3]) { return Err("y1 and y2 of an ease go from -2 to 3.".into()) }
    Ok(e)
}

fn track_of(v: &Value, duration: f32) -> Result<Track, String> {
    let target = v["target"].as_str().unwrap_or_default().trim().to_string();
    // The selector lands inside a stylesheet, so it must not be able to end one.
    if target.is_empty() || target.chars().count() > 200 || target.contains(['{', '}', '<', ';', '\\', '@', '\n']) || target.contains("/*") {
        return Err(format!("'{target}' is not a usable target. Give a CSS selector such as .card."));
    }
    let name = v["prop"].as_str().unwrap_or_default();
    let prop = PROPS.iter().find(|p| p.1 == name).map(|p| p.0).ok_or_else(|| format!("No prop '{name}'. Use {}.", PROPS.map(|p| p.1).join(", ")))?;
    let percent = match v["unit"].as_str() {
        None | Some("px") => false,
        Some("%") if matches!(prop, Prop::X | Prop::Y) => true,
        _ => return Err("unit is px or %, and % is only for x and y.".into()),
    };
    let stagger = if v["stagger"].is_null() { 0. } else { num(&v["stagger"]).filter(|s| (0. ..=5_000.).contains(s)).ok_or("stagger goes from 0 to 5000 ms.")? };
    let list = v["keys"].as_array().filter(|k| !k.is_empty() && k.len() <= 200).ok_or_else(|| format!("{target} {name} needs 1 to 200 keys."))?;
    let mut keys = vec![];
    for k in list {
        let (t, v) = (num(&k["t"]), num(&k["v"]));
        let (Some(t), Some(v)) = (t, v) else { return Err(format!("Every key of {target} {name} needs t and v.")) };
        if t < 0. || t > duration { return Err(format!("A key of {target} {name} is at {t} ms, outside 0 to {duration}.")) }
        let (a, b) = prop.range();
        if v < a || v > b { return Err(format!("{name} goes from {a} to {b}, not {v}.")) }
        keys.push(Key { t, v, ease: ease_of(&k["ease"])? });
    }
    keys.sort_by(|a, b| a.t.total_cmp(&b.t));
    if keys.windows(2).any(|w| w[1].t - w[0].t < 0.5) { return Err(format!("Two keys of {target} {name} are at the same time.")) }
    Ok(Track { target, prop, percent, stagger, keys })
}

impl Motion {
    pub fn read(text: &str) -> Result<Self, String> {
        Self::from_value(&serde_json::from_str(text).map_err(|e| format!("This motion file is not valid JSON: {e}"))?)
    }

    pub fn from_value(v: &Value) -> Result<Self, String> {
        let name: String = v["name"].as_str().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect();
        let duration = num(&v["duration"]).filter(|d| (1. ..=60_000.).contains(d)).ok_or("duration goes from 1 to 60000 ms.")?;
        let trigger = match v["trigger"].as_str() {
            None => Trigger::Load,
            Some(n) => TRIGGERS.iter().find(|t| t.1 == n).map(|t| t.0).ok_or_else(|| format!("No trigger '{n}'. Use {}.", TRIGGERS.map(|t| t.1).join(", ")))?,
        };
        let list = v["tracks"].as_array().ok_or("A motion needs tracks.")?;
        if list.len() > 64 { return Err("A motion holds up to 64 tracks.".into()) }
        let mut tracks: Vec<Track> = vec![];
        for v in list {
            let t = track_of(v, duration)?;
            if tracks.iter().any(|o| o.target == t.target && o.prop == t.prop) { return Err(format!("{} {} is there twice.", t.target, t.prop.name())) }
            tracks.push(t);
        }
        Ok(Self { name: if name.is_empty() { "Motion".into() } else { name }, duration, repeat: v["loop"] == true, trigger, tracks })
    }

    pub fn to_value(&self) -> Value {
        let tracks: Vec<Value> = self.tracks.iter().map(|t| {
            let keys: Vec<Value> = t.keys.iter().map(|k| json!({"t": tidy(k.t), "v": tidy(k.v), "ease": k.ease.map(tidy)})).collect();
            let mut o = json!({"target": t.target, "prop": t.prop.name(), "keys": keys});
            if t.percent { o["unit"] = "%".into() }
            if t.stagger > 0. { o["stagger"] = tidy(t.stagger) }
            o
        }).collect();
        json!({"name": self.name, "duration": tidy(self.duration), "loop": self.repeat, "trigger": self.trigger.name(), "tracks": tracks})
    }

    pub fn text(&self) -> String { serde_json::to_string_pretty(&self.to_value()).unwrap_or_default() + "\n" }

    /// The things that move, in order.
    pub fn targets(&self) -> Vec<&str> {
        let mut out: Vec<&str> = vec![];
        for t in &self.tracks { if !out.contains(&t.target.as_str()) { out.push(&t.target) } }
        out
    }

    /// Changes the length and moves every key with it.
    pub fn stretch(&mut self, to: f32) {
        let k = to / self.duration;
        self.tracks.iter_mut().flat_map(|t| &mut t.keys).for_each(|key| key.t = (key.t * k).min(to));
        self.duration = to;
    }
}

/// Whole numbers without a tail, others with up to four places.
fn tidy(n: f32) -> Value {
    let n = (n as f64 * 10_000.).round() / 10_000.;
    if n.fract() == 0. { json!(n as i64) } else { json!(n) }
}

fn show(n: f32) -> String { tidy(n).to_string() }

/// How far along a CSS cubic-bezier is at `x`, both 0 to 1.
pub fn curve(e: Ease, x: f32) -> f32 {
    if x <= 0. { return 0. }
    if x >= 1. { return 1. }
    let at = |a: f32, b: f32, s: f32| { let r = 1. - s; 3. * r * r * s * a + 3. * r * s * s * b + s * s * s };
    // x only grows along the curve, so halving always finds the place.
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.;
        if at(e[0], e[2], mid) < x { lo = mid } else { hi = mid }
    }
    at(e[1], e[3], (lo + hi) / 2.)
}

/// The value of a track at `t` ms. It holds before the first key and after the last.
pub fn value(track: &Track, t: f32) -> f32 {
    let k = &track.keys;
    let (Some(first), Some(last)) = (k.first(), k.last()) else { return track.prop.rest() };
    if t <= first.t { return first.v }
    if t >= last.t { return last.v }
    let i = k.iter().rposition(|k| k.t <= t).unwrap_or(0);
    let (a, b) = (k[i], k[i + 1]);
    a.v + (b.v - a.v) * curve(a.ease, (t - a.t) / (b.t - a.t))
}

// Presets.

struct Preset { id: &'static str, about: &'static str, duration: f32, repeat: bool, trigger: Trigger, stagger: f32, tracks: &'static [(Prop, bool, &'static [(f32, f32, Ease)])] }

const fn preset(id: &'static str, about: &'static str, duration: f32, trigger: Trigger, tracks: &'static [(Prop, bool, &'static [(f32, f32, Ease)])]) -> Preset {
    Preset { id, about, duration, repeat: false, trigger, stagger: 0., tracks }
}

/// Key times are parts of the whole, 0 to 1.
const PRESETS: [Preset; 14] = [
    preset("rise", "comes up into place", 700., Trigger::View, &[(Prop::Y, false, &[(0., 28., SOFT), (1., 0., SOFT)]), (Prop::Opacity, false, &[(0., 0., SOFT), (0.7, 1., SOFT)])]),
    preset("slide", "comes in from the side", 800., Trigger::View, &[(Prop::X, false, &[(0., -56., SOFT), (1., 0., SOFT)]), (Prop::Opacity, false, &[(0., 0., SOFT), (0.6, 1., SOFT)])]),
    preset("settle", "a picture eases down to size", 1_200., Trigger::View, &[(Prop::Scale, false, &[(0., 1.08, SOFT), (1., 1., SOFT)]), (Prop::Opacity, false, &[(0., 0., SOFT), (0.4, 1., SOFT)])]),
    preset("wipe", "uncovers from left to right", 900., Trigger::View, &[(Prop::Clip, false, &[(0., 0., BOTH), (1., 100., SOFT)])]),
    preset("count", "a number runs up to its value, js only", 1_600., Trigger::View, &[(Prop::Count, false, &[(0., 0., SOFT), (1., 100., SOFT)])]),
    Preset { stagger: 70., ..preset("stagger-rise", "a list comes up one after another", 700., Trigger::View, &[(Prop::Y, false, &[(0., 32., SOFT), (1., 0., SOFT)]), (Prop::Opacity, false, &[(0., 0., SOFT), (0.6, 1., SOFT)])]) },
    Preset { repeat: true, ..preset("drift", "floats slowly, forever", 9_000., Trigger::Load, &[(Prop::Y, false, &[(0., 0., SINE), (0.5, -14., SINE), (1., 0., SINE)]), (Prop::Rotate, false, &[(0., 0., SINE), (0.5, 1.5, SINE), (1., 0., SINE)])]) },
    Preset { repeat: true, ..preset("orbit", "goes round in a circle, forever", 12_000., Trigger::Load, &[(Prop::X, false, &[(0., 40., SINE), (0.5, -40., SINE), (1., 40., SINE)]), (Prop::Y, false, &[(0., 0., [0.39, 0.575, 0.565, 1.]), (0.25, 40., SINE), (0.75, -40., [0.47, 0., 0.745, 0.715]), (1., 0., SINE)])]) },
    preset("tilt-in", "turns upright as it lands", 1_000., Trigger::View, &[(Prop::Rotate, false, &[(0., -5., SOFT), (1., 0., SOFT)]), (Prop::Y, false, &[(0., 48., SOFT), (1., 0., SOFT)]), (Prop::Opacity, false, &[(0., 0., SOFT), (0.5, 1., SOFT)])]),
    Preset { stagger: 60., ..preset("word-by-word", "a headline arrives in words, one span each", 800., Trigger::View, &[(Prop::Y, true, &[(0., 60., SOFT), (1., 0., SOFT)]), (Prop::Opacity, false, &[(0., 0., SOFT), (0.6, 1., SOFT)]), (Prop::Blur, false, &[(0., 6., SOFT), (0.7, 0., SOFT)])]) },
    Preset { repeat: true, ..preset("marquee", "a row glides past, its content there twice", 24_000., Trigger::Load, &[(Prop::X, true, &[(0., 0., EVEN), (1., -50., EVEN)])]) },
    preset("press", "a button gives way under a click", 240., Trigger::Click, &[(Prop::Scale, false, &[(0., 1., SOFT), (0.4, 0.97, SOFT), (1., 1., SOFT)])]),
    preset("page-turn", "a whole screen slides over the last one", 900., Trigger::Load, &[(Prop::X, true, &[(0., 100., [0.76, 0., 0.24, 1.]), (1., 0., SOFT)])]),
    preset("parallax", "a layer moves slower than the page", 1_000., Trigger::Scroll, &[(Prop::Y, true, &[(0., -12., EVEN), (1., 12., EVEN)])]),
];

pub fn from_preset(id: &str, target: &str) -> Result<Motion, String> {
    let p = PRESETS.iter().find(|p| p.id == id).ok_or_else(|| format!("No preset '{id}'. There are {}.", PRESETS.iter().map(|p| p.id).collect::<Vec<_>>().join(", ")))?;
    let tracks = p.tracks.iter().map(|(prop, percent, keys)| Track {
        target: target.into(), prop: *prop, percent: *percent, stagger: p.stagger,
        keys: keys.iter().map(|&(t, v, ease)| Key { t: t * p.duration, v, ease }).collect(),
    }).collect();
    let mut name = p.id.replace('-', " ");
    name[..1].make_ascii_uppercase();
    // Reads its own output, so a bad target is caught in one place.
    Motion::from_value(&Motion { name, duration: p.duration, repeat: p.repeat, trigger: p.trigger, tracks }.to_value())
}

// Exports.

struct Frame { at: f32, value: String, ease: Ease }

/// One CSS property of one target. x and y share `translate`.
struct Channel { target: String, css: &'static str, stagger: f32, frames: Vec<Frame>, rests: bool }

fn channels(m: &Motion) -> Vec<Channel> {
    let mut out = vec![];
    for t in &m.tracks {
        let frames = |f: &dyn Fn(f32) -> String| t.keys.iter().map(|k| Frame { at: k.t / m.duration, value: f(k.v), ease: k.ease }).collect::<Vec<_>>();
        let rests = t.keys.last().is_some_and(|k| k.v == t.prop.rest());
        let (css, frames, rests) = match t.prop {
            Prop::Count => continue,
            Prop::X | Prop::Y => {
                let other = m.tracks.iter().find(|o| o.target == t.target && o.prop != t.prop && matches!(o.prop, Prop::X | Prop::Y));
                let len = |t: &Track, v: f32| format!("{}{}", show(v), if t.percent { "%" } else { "px" });
                match other {
                    None if t.prop == Prop::X => ("translate", frames(&|v| len(t, v)), rests),
                    None => ("translate", frames(&|v| format!("0 {}", len(t, v))), rests),
                    // Both are written once, with the x track.
                    Some(_) if t.prop == Prop::Y => continue,
                    Some(y) => {
                        let pair = |x: f32, v: f32| format!("{} {}", len(t, x), len(y, v));
                        let same = t.keys.len() == y.keys.len() && t.keys.iter().zip(&y.keys).all(|(a, b)| a.t == b.t && a.ease == b.ease);
                        let list = if same {
                            t.keys.iter().zip(&y.keys).map(|(a, b)| Frame { at: a.t / m.duration, value: pair(a.v, b.v), ease: a.ease }).collect()
                        } else {
                            // Two speeds on one property: follow both closely.
                            let mut times: Vec<f32> = t.keys.iter().chain(&y.keys).map(|k| k.t).collect();
                            times.sort_by(f32::total_cmp);
                            times.dedup();
                            let fine: Vec<f32> = times.windows(2).flat_map(|w| (0..12).map(|i| w[0] + (w[1] - w[0]) * i as f32 / 12.)).chain(times.last().copied()).collect();
                            fine.into_iter().map(|at| Frame { at: at / m.duration, value: pair(value(t, at), value(y, at)), ease: EVEN }).collect()
                        };
                        ("translate", list, rests && y.keys.last().is_some_and(|k| k.v == 0.))
                    }
                }
            }
            Prop::Scale => ("scale", frames(&show), rests),
            Prop::Rotate => ("rotate", frames(&|v| format!("{}deg", show(v))), rests),
            Prop::Opacity => ("opacity", frames(&show), rests),
            Prop::Blur => ("filter", frames(&|v| format!("blur({}px)", show(v))), rests),
            Prop::Clip => ("clip-path", frames(&|v| format!("inset(0 {}% 0 0)", show(100. - v))), rests),
        };
        let mut frames = frames;
        // Browsers fill a missing start or end with the resting look, so say
        // that the value holds.
        if frames[0].at > 0. { let value = frames[0].value.clone(); frames.insert(0, Frame { at: 0., value, ease: EVEN }) }
        if frames[frames.len() - 1].at < 1. { let value = frames[frames.len() - 1].value.clone(); frames.push(Frame { at: 1., value, ease: EVEN }) }
        out.push(Channel { target: t.target.clone(), css, stagger: t.stagger, frames, rests });
    }
    out
}

fn bezier(e: Ease) -> String {
    if e == EVEN { "linear".into() } else { format!("cubic-bezier({})", e.map(show).join(", ")) }
}

fn slug(s: &str) -> String {
    let s: String = s.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let s = s.split('-').filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-").chars().take(40).collect::<String>();
    if s.is_empty() { "motion".into() } else { s }
}

pub fn css(m: &Motion) -> Result<String, String> {
    if m.tracks.iter().any(|t| t.prop == Prop::Count) { return Err("CSS cannot count a number up. Export js instead.".into()) }
    let (name, all) = (slug(&m.name), channels(m));
    let mut out = String::new();
    for (i, c) in all.iter().enumerate() {
        out.push_str(&format!("@keyframes {name}-{} {{\n", i + 1));
        for f in &c.frames {
            out.push_str(&format!("  {}% {{ {}: {}; animation-timing-function: {}; }}\n", show(f.at * 100.), c.css, f.value, bezier(f.ease)));
        }
        out.push_str("}\n");
    }
    out.push_str("\n@media (prefers-reduced-motion: no-preference) {\n");
    let state = match m.trigger { Trigger::Load | Trigger::Scroll => "", Trigger::Hover => ":hover", Trigger::View => ".is-in", Trigger::Click => ".is-on" };
    for target in m.targets() {
        let mine: Vec<(usize, &Channel)> = all.iter().enumerate().filter(|(_, c)| c.target == target).collect();
        let list = |f: &dyn Fn(usize, &Channel) -> String| mine.iter().map(|(i, c)| f(*i, c)).collect::<Vec<_>>().join(", ");
        // A selector can be a list, and each part of it needs the state.
        let on: Vec<String> = target.split(',').map(|s| format!("{}{state}", s.trim())).collect();
        let times = if m.repeat { "infinite" } else { "1" };
        let shorthand = list(&|i, c| format!("{name}-{} {}ms linear {times} {}", i + 1, show(m.duration), if c.rests && !m.repeat { "backwards" } else { "both" }));
        if m.trigger == Trigger::Scroll {
            let shorthand = list(&|i, _| format!("{name}-{} 1ms linear both", i + 1));
            out.push_str(&format!("  @supports (animation-timeline: view()) {{\n    {} {{ animation: {shorthand}; animation-timeline: view(); }}\n  }}\n", on.join(", ")));
            continue;
        }
        if m.trigger == Trigger::View {
            // Waits in its first look until it is seen.
            let first = mine.iter().map(|(_, c)| format!("{}: {};", c.css, c.frames[0].value)).collect::<Vec<_>>().join(" ");
            let wait: Vec<String> = target.split(',').map(|s| format!("{}:not(.is-in)", s.trim())).collect();
            out.push_str(&format!("  {} {{ {first} }}\n", wait.join(", ")));
        }
        out.push_str(&format!("  {} {{\n    animation: {shorthand};\n", on.join(", ")));
        if mine.iter().any(|(_, c)| c.stagger > 0.) {
            out.push_str(&format!("    animation-delay: {};\n", list(&|_, c| if c.stagger > 0. { format!("calc(var(--i, 0) * {}ms)", show(c.stagger)) } else { "0ms".into() })));
        }
        out.push_str("  }\n");
        if mine.iter().any(|(_, c)| c.stagger > 0.) {
            for n in 2..=24 {
                let each: Vec<String> = target.split(',').map(|s| format!("{}:nth-child({n})", s.trim())).collect();
                out.push_str(&format!("  {} {{ --i: {}; }}\n", each.join(", "), n - 1));
            }
        }
    }
    out.push_str("}\n");
    Ok(out)
}

/// What the script below needs, as data.
fn plan(m: &Motion) -> String {
    let mut parts: Vec<Value> = channels(m).iter().map(|c| {
        let key = if c.css == "clip-path" { "clipPath" } else { c.css };
        let frames: Vec<Value> = c.frames.iter().map(|f| json!({"offset": tidy(f.at), key: f.value, "easing": bezier(f.ease)})).collect();
        json!({"target": c.target, "stagger": tidy(c.stagger), "fill": if c.rests && !m.repeat { "backwards" } else { "both" }, "frames": frames})
    }).collect();
    for t in m.tracks.iter().filter(|t| t.prop == Prop::Count) {
        let steps: Vec<Value> = (0..=60).map(|i| tidy(value(t, m.duration * i as f32 / 60.) / 100.)).collect();
        parts.push(json!({"target": t.target, "stagger": tidy(t.stagger), "fill": "both", "count": steps}));
    }
    // Safe inside a <script> too.
    json!({"duration": tidy(m.duration), "loop": m.repeat, "trigger": m.trigger.name(), "parts": parts}).to_string().replace("</", "<\\/")
}

/// Starts every part on every match and hands back the running animations.
const RUN: &str = r#"function run(M, root, paused) {
  const all = [];
  for (const p of M.parts) {
    root.querySelectorAll(p.target).forEach((el, i) => {
      const a = el.animate(p.frames || [], { duration: M.duration, delay: i * p.stagger, fill: p.fill, iterations: M.loop ? Infinity : 1 });
      if (paused) a.pause();
      a.host = el;
      if (p.count) count(a, el, p.count);
      all.push(a);
    });
  }
  return all;
}
function count(a, el, steps) {
  const text = el.dataset.count || (el.dataset.count = el.textContent);
  const found = text.match(/\d[\d.,]*/);
  if (!found) return;
  const raw = found[0].replace(/[.,]$/, ''), end = parseFloat(raw.replace(/,/g, ''));
  const places = (raw.replace(/,/g, '').split('.')[1] || '').length;
  const say = (n) => text.replace(raw, () => n.toLocaleString('en-US', { minimumFractionDigits: places, maximumFractionDigits: places, useGrouping: raw.includes(',') }));
  let last = -1;
  a.draw = () => {
    const at = (a.effect.getComputedTiming().progress ?? 0) * (steps.length - 1), i = Math.min(Math.floor(at), steps.length - 2);
    const part = steps[i] + (steps[i + 1] - steps[i]) * (at - i);
    if (part !== last) el.textContent = part >= 1 ? text : say(end * part);
    last = part;
  };
  const tick = () => { if (a.playState === 'idle') { el.textContent = text; return; } a.draw(); if (a.playState !== 'finished') requestAnimationFrame(tick); };
  tick();
}"#;

const START: &str = r#"/** Starts the motion inside `root` and returns a function that stops it. */
export default function start(root = document) {
  if (matchMedia('(prefers-reduced-motion: reduce)').matches) return () => {};
  const off = new AbortController(), on = { signal: off.signal };
  const all = run(M, root, M.trigger !== 'load');
  let seen;
  const play = (el, way) => all.filter((a) => a.host === el).forEach((a) => { a.updatePlaybackRate(way); a.play(); });
  const hosts = new Set(all.map((a) => a.host));
  if (M.trigger === 'view') {
    // Something fully covered never counts as visible, so its parent is watched.
    const covered = M.parts.some((p) => p.frames?.some((f) => f.clipPath));
    const watch = (el) => (covered && el.parentElement) || el;
    seen = new IntersectionObserver((list) => list.forEach((e) => {
      if (!e.isIntersecting) return;
      hosts.forEach((el) => { if (watch(el) === e.target) play(el, 1); });
      seen.unobserve(e.target);
    }), { rootMargin: '0px 0px -8% 0px' });
    hosts.forEach((el) => seen.observe(watch(el)));
  } else if (M.trigger === 'hover') {
    hosts.forEach((el) => { el.addEventListener('pointerenter', () => play(el, 1), on); el.addEventListener('pointerleave', () => play(el, -1), on); });
  } else if (M.trigger === 'click') {
    hosts.forEach((el) => el.addEventListener('click', () => { all.filter((a) => a.host === el).forEach((a) => { a.currentTime = 0; a.play(); }); }, on));
  } else if (M.trigger === 'scroll') {
    let due = false;
    const move = () => {
      due = false;
      for (const a of all) {
        // The parent stays put while the element itself moves.
        const r = (a.host.parentElement || a.host).getBoundingClientRect();
        const at = (innerHeight - r.top) / (innerHeight + r.height);
        a.currentTime = Math.min(0.9999, Math.max(0, at)) * M.duration;
      }
    };
    const ask = () => { if (!due) { due = true; requestAnimationFrame(move); } };
    addEventListener('scroll', ask, { passive: true, capture: true, signal: off.signal });
    addEventListener('resize', ask, on);
    move();
  }
  return () => { off.abort(); seen?.disconnect(); all.forEach((a) => a.cancel()); };
}"#;

/// A module with no library behind it.
pub fn js(m: &Motion) -> String { format!("const M = {};\n\n{RUN}\n\n{START}\n", plan(m)) }

/// Plays the motion once on the page that is open in the browser, whatever
/// starts it on the real site. Playing again replaces the last run.
pub fn page_script(m: &Motion) -> String {
    format!("(() => {{\n(window.__vouyMotion || []).forEach((a) => a.cancel());\nconst M = {};\n{RUN}\nwindow.__vouyMotion = run(M, document, false);\n}})()", plan(m))
}

pub fn swiftui(m: &Motion) -> Result<String, String> {
    if m.tracks.iter().any(|t| t.prop == Prop::Count) { return Err("SwiftUI counts numbers with .contentTransition(.numericText()). Take the count track out before you export.".into()) }
    let base: String = slug(&m.name).split('-').map(|w| w[..1].to_uppercase() + &w[1..]).collect();
    let base = if base.starts_with(|c: char| c.is_ascii_digit()) { format!("Motion{base}") } else { base };
    let targets = m.targets();
    let secs = |ms: f32| { let s = show(ms / 1000.); if s.contains('.') { s } else { s + ".0" } };
    let mut out = String::from("import SwiftUI\n");
    for (n, target) in targets.iter().enumerate() {
        let name = if targets.len() == 1 { format!("{base}Motion") } else { format!("{base}Motion{}", n + 1) };
        let tracks: Vec<&Track> = m.tracks.iter().filter(|t| t.target == *target).collect();
        let start = |p: Prop| tracks.iter().find(|t| t.prop == p).map_or(p.rest(), |t| t.keys[0].v);
        let has = |p: Prop| tracks.iter().any(|t| t.prop == p);
        let stagger = tracks.iter().map(|t| t.stagger).fold(0., f32::max);
        out.push_str(&format!("\n/// {}\nstruct {name}: ViewModifier {{\n", target.replace('\n', " ")));
        if stagger > 0. { out.push_str("    /// Place in the list. Each one starts a little later.\n    var index = 0\n") }
        out.push_str("    @Environment(\\.accessibilityReduceMotion) private var calm\n    @State private var go = false\n\n    struct Values: Sendable {\n");
        for t in &tracks { out.push_str(&format!("        var {}: Double = {}\n", t.prop.name(), show(start(t.prop)))) }
        out.push_str("    }\n\n    @ViewBuilder func body(content: Content) -> some View {\n        if calm {\n            content\n        } else {\n");
        out.push_str(&if m.repeat { "            content.keyframeAnimator(initialValue: Values(), repeating: true) { view, v in\n".to_string() } else { "            content.keyframeAnimator(initialValue: Values(), trigger: go) { view, v in\n".to_string() });
        out.push_str("                view\n");
        if has(Prop::Clip) { out.push_str("                    .mask(alignment: .leading) { GeometryReader { g in Rectangle().frame(width: g.size.width * v.clip / 100) } }\n") }
        if has(Prop::Scale) { out.push_str("                    .scaleEffect(v.scale)\n") }
        if has(Prop::Rotate) { out.push_str("                    .rotationEffect(.degrees(v.rotate))\n") }
        if has(Prop::X) || has(Prop::Y) {
            let part = |p: Prop, side: &str| match tracks.iter().find(|t| t.prop == p) { None => "0".into(), Some(t) if t.percent => format!("p.size.{side} * v.{} / 100", p.name()), Some(_) => format!("v.{}", p.name()) };
            out.push_str(&format!("                    .visualEffect {{ c, p in c.offset(x: {}, y: {}) }}\n", part(Prop::X, "width"), part(Prop::Y, "height")));
        }
        if has(Prop::Opacity) { out.push_str("                    .opacity(v.opacity)\n") }
        if has(Prop::Blur) { out.push_str("                    .blur(radius: v.blur)\n") }
        out.push_str("            } keyframes: { _ in\n");
        for t in &tracks {
            out.push_str(&format!("                KeyframeTrack(\\.{}) {{\n", t.prop.name()));
            let mut line = |v: f32, time: String, e: Ease| {
                let curve = if e == EVEN { String::new() } else { format!(", timingCurve: .bezier(startControlPoint: UnitPoint(x: {}, y: {}), endControlPoint: UnitPoint(x: {}, y: {}))", show(e[0]), show(e[1]), show(e[2]), show(e[3])) };
                out.push_str(&format!("                    LinearKeyframe({}, duration: {time}{curve})\n", show(v)));
            };
            let (first, last) = (t.keys[0], t.keys[t.keys.len() - 1]);
            if t.stagger > 0. { line(first.v, format!("max(0.001, Double(index) * {})", secs(t.stagger)), EVEN) }
            if first.t > 0. { line(first.v, secs(first.t), EVEN) }
            for w in t.keys.windows(2) { line(w[1].v, secs(w[1].t - w[0].t), w[0].ease) }
            if last.t < m.duration { line(last.v, secs(m.duration - last.t), EVEN) }
            out.push_str("                }\n");
        }
        out.push_str("            }\n");
        if !m.repeat {
            out.push_str(match m.trigger {
                Trigger::Hover => "            .onHover { if $0 { go.toggle() } }\n",
                Trigger::Click => "            .simultaneousGesture(TapGesture().onEnded { go.toggle() })\n",
                _ => "            .onAppear { go.toggle() }\n",
            });
        }
        out.push_str("        }\n    }\n}\n");
    }
    Ok(out)
}

// The agent's tool.

/// A path inside the project, also for a file that is not there yet.
fn inside(cwd: &str, path: &str) -> Result<PathBuf, String> {
    if cwd.is_empty() { return Err("Open a project first.".into()) }
    let outside = || format!("{path} is outside this project.");
    let root = std::fs::canonicalize(cwd).map_err(|e| e.to_string())?;
    let given = Path::new(path);
    if given.components().any(|c| c == Component::ParentDir) { return Err(outside()) }
    let full = if given.is_absolute() { given.to_path_buf() } else { root.join(given) };
    // The nearest folder that exists decides, so a link cannot lead away.
    let real = full.ancestors().find_map(|p| std::fs::canonicalize(p).ok()).ok_or_else(outside)?;
    if real.starts_with(&root) { Ok(full) } else { Err(outside()) }
}

fn load(path: &Path) -> Result<Motion, String> {
    if !is_motion(path) { return Err("That is not a motion file. Their names end in .motion.json.".into()) }
    if std::fs::metadata(path).map_err(|_| "There is no motion file at that path.".to_string())?.len() > 2 << 20 { return Err("That motion file is too large.".into()) }
    Motion::read(&std::fs::read_to_string(path).map_err(|e| e.to_string())?)
}

fn save(path: &Path, text: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() { std::fs::create_dir_all(dir).map_err(|e| e.to_string())? }
    std::fs::write(path, text).map_err(|e| e.to_string())
}

fn rel(cwd: &str, path: &Path) -> String {
    let root = std::fs::canonicalize(cwd).unwrap_or_default();
    path.strip_prefix(&root).or_else(|_| path.strip_prefix(cwd)).unwrap_or(path).display().to_string()
}

/// Writes the export next to the motion file, or to `out`. It only replaces
/// a file that came from here.
pub fn export_to(m: &Motion, from: &Path, format: &str, out: Option<PathBuf>) -> Result<PathBuf, String> {
    let (body, ext) = match format {
        "css" => (css(m)?, "css"),
        "js" => (js(m), "js"),
        "swiftui" | "swift" => (swiftui(m)?, "swift"),
        _ => return Err("format is css, js or swiftui.".into()),
    };
    let name = from.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let stem = name.get(..name.len().saturating_sub(EXT.len())).filter(|s| !s.is_empty()).unwrap_or("motion");
    let out = out.unwrap_or_else(|| from.with_file_name(format!("{stem}.{ext}")));
    if out.exists() && !std::fs::read_to_string(&out).is_ok_and(|t| t.lines().next().is_some_and(|l| l.contains(MADE))) {
        return Err(format!("{} is already there and was not made by this tool. Give another output.", out.display()));
    }
    let note = format!("{MADE}{}. Change that file and export again.", name.replace("*/", ""));
    save(&out, &(if ext == "css" { format!("/* {note} */\n") } else { format!("// {note}\n") } + &body))?;
    Ok(out)
}

fn how(m: &Motion, format: &str, file: &str) -> String {
    let use_it = match (format, m.trigger) {
        ("css", Trigger::View) => "Link it, and add the class is-in when its parent comes into view.",
        ("css", Trigger::Click) => "Link it, and add the class is-on to play.",
        ("css", _) => "Link it, nothing else to do.",
        ("js", _) => "Import its default function and call it once the page is there. It returns a stop function.",
        (_, Trigger::Scroll) => "Use it with .modifier(). SwiftUI plays it when the view appears, not with scrolling.",
        _ => "Use it with .modifier(). Needs iOS 17 or macOS 14.",
    };
    format!("Wrote {file}. {use_it}")
}

fn tell(m: &Motion) -> String {
    let mut out = format!("{}: {} ms, {}{}", m.name, show(m.duration), m.trigger.name(), if m.repeat { ", loops" } else { "" });
    for t in &m.tracks {
        let unit = if t.percent { "%" } else { "" };
        let keys = t.keys.iter().map(|k| format!("{}@{}{}", show(k.v), show(k.t), if k.ease == SOFT { String::new() } else { format!("[{}]", k.ease.map(show).join(",")) })).collect::<Vec<_>>().join(" ");
        out.push_str(&format!("\n{} {}{unit}{}: {keys}", t.target, t.prop.name(), if t.stagger > 0. { format!(" stagger {}", show(t.stagger)) } else { String::new() }));
    }
    out
}

pub fn run(a: &Value, cwd: &str) -> Result<String, String> {
    let at = |k: &str| a[k].as_str().map(str::trim).filter(|s| !s.is_empty());
    let need = |k: &str| at(k).ok_or_else(|| format!("motion needs `{k}`."));
    let export = |m: &Motion, path: &Path, format: &str| {
        let out = at("output").map(|o| inside(cwd, o)).transpose()?;
        export_to(m, path, format, out).map(|p| how(m, format, &rel(cwd, &p)))
    };
    // Name, length, start and loop, the same for a new file and an old one.
    let set = |v: &mut Value| {
        for k in ["name", "trigger", "loop"] { if !a[k].is_null() { v[k] = a[k].clone() } }
    };
    match at("action").unwrap_or("presets") {
        "presets" => Ok(PRESETS.iter().map(|p| format!("{}: {}", p.id, p.about)).collect::<Vec<_>>().join("\n")),
        "create" => {
            let mut m = match at("preset") {
                Some(id) => from_preset(id, need("target")?)?,
                None => Motion::from_value(&json!({"name": a["name"], "duration": a["duration"], "tracks": a["tracks"]}))?,
            };
            if let Some(d) = num(&a["duration"]).filter(|_| at("preset").is_some()) {
                if !(1. ..=60_000.).contains(&d) { return Err("duration goes from 1 to 60000 ms.".into()) }
                m.stretch(d);
            }
            let mut v = m.to_value();
            set(&mut v);
            let m = Motion::from_value(&v)?;
            let path = match at("path") {
                Some(p) => {
                    let normalized = if p.ends_with(EXT) {
                        p.to_string()
                    } else if let Some(stem) = p.strip_suffix(".json") {
                        format!("{stem}{EXT}")
                    } else {
                        format!("{p}{EXT}")
                    };
                    let p = inside(cwd, &normalized)?;
                    if p.exists() { return Err(format!("{} is already there. Use edit.", rel(cwd, &p))) }
                    p
                }
                None => {
                    let (dir, stem) = (inside(cwd, "motion")?, slug(&m.name));
                    (1..1000).map(|n| dir.join(if n == 1 { format!("{stem}{EXT}") } else { format!("{stem}-{n}{EXT}") })).find(|p| !p.exists()).ok_or("Could not find a free name.")?
                }
            };
            save(&path, &m.text())?;
            let mut said = format!("Created {}.", rel(cwd, &path));
            if let Some(f) = at("format") { said = format!("{said} {}", export(&m, &path, f)?) }
            Ok(said)
        }
        "edit" => {
            let path = inside(cwd, need("path")?)?;
            let mut m = load(&path)?;
            if let Some(d) = num(&a["duration"]) {
                if !(1. ..=60_000.).contains(&d) { return Err("duration goes from 1 to 60000 ms.".into()) }
                m.stretch(d);
            }
            let mut v = m.to_value();
            set(&mut v);
            let same = |x: &Value, y: &Value| x["target"] == y["target"] && x["prop"] == y["prop"];
            let list = v["tracks"].as_array_mut().ok_or("This motion has no tracks.")?;
            for gone in a["remove"].as_array().into_iter().flatten() {
                let before = list.len();
                list.retain(|t| !(t["target"] == gone["target"] && (gone["prop"].is_null() || t["prop"] == gone["prop"])));
                if list.len() == before { return Err(format!("Nothing to remove for {gone}.")) }
            }
            for new in a["tracks"].as_array().into_iter().flatten() {
                match list.iter_mut().find(|t| same(t, new)) {
                    Some(old) => if let (Some(o), Some(n)) = (old.as_object_mut(), new.as_object()) { o.extend(n.clone()) },
                    None => list.push(new.clone()),
                }
            }
            let m = Motion::from_value(&v)?;
            save(&path, &m.text())?;
            let mut said = format!("Saved {}, {} tracks, {} ms.", rel(cwd, &path), m.tracks.len(), show(m.duration));
            if let Some(f) = at("format") { said = format!("{said} {}", export(&m, &path, f)?) }
            Ok(said)
        }
        "read" => Ok(tell(&load(&inside(cwd, need("path")?)?)?)),
        "export" => {
            let path = inside(cwd, need("path")?)?;
            export(&load(&path)?, &path, need("format")?)
        }
        _ => Err("motion has the actions presets, create, edit, read and export.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<Motion> { PRESETS.iter().map(|p| from_preset(p.id, ".a > b").unwrap()).collect() }

    #[test]
    fn curve_matches_css() {
        // What browsers give for `ease`, `ease-in-out` and `linear`.
        for (e, x, y) in [([0.25, 0.1, 0.25, 1.], 0.5, 0.8024), ([0.25, 0.1, 0.25, 1.], 0.25, 0.4085), ([0.42, 0., 0.58, 1.], 0.25, 0.1291), ([0.42, 0., 0.58, 1.], 0.5, 0.5), (EVEN, 0.3, 0.3)] {
            assert!((curve(e, x) - y).abs() < 0.001, "{e:?} at {x}: {}", curve(e, x));
        }
        assert_eq!((curve(SOFT, 0.), curve(SOFT, 1.)), (0., 1.));
    }

    #[test]
    fn values_hold_at_both_ends() {
        let t = Track { target: ".a".into(), prop: Prop::Y, percent: false, stagger: 0., keys: vec![Key { t: 100., v: 40., ease: EVEN }, Key { t: 300., v: 0., ease: EVEN }] };
        assert_eq!([0., 100., 200., 300., 900.].map(|at| value(&t, at).round()), [40., 40., 20., 0., 0.]);
        assert_eq!(value(&Track { keys: vec![], ..t }, 50.), 0.);
    }

    #[test]
    fn export_css_holds_every_key() {
        let m = Motion::read(r#"{"name":"Test","duration":1000,"tracks":[
            {"target":".a","prop":"x","keys":[{"t":0,"v":-13},{"t":400,"v":21},{"t":1000,"v":0}]},
            {"target":".a","prop":"y","unit":"%","keys":[{"t":0,"v":7},{"t":650,"v":33},{"t":1000,"v":0}]},
            {"target":".a","prop":"opacity","keys":[{"t":200,"v":0.25},{"t":800,"v":1}]}]}"#).unwrap();
        let out = css(&m).unwrap();
        for want in ["0% { translate: -13px 7%", "40% { translate: 21px ", "65% { translate: ", " 33%;", "100% { translate: 0px 0%", "0% { opacity: 0.25", "20% { opacity: 0.25", "80% { opacity: 1"] {
            assert!(out.contains(want), "{want} is missing in\n{out}");
        }
        assert!(out.contains("prefers-reduced-motion"));
        for m in all() {
            assert_eq!(css(&m).is_err(), m.name == "Count");
            assert_eq!(Motion::read(&m.text()).unwrap(), m, "a file reads back the same");
        }
    }

    #[test]
    fn bad_file_is_refused() {
        let with = |track: &str| Motion::read(&format!(r#"{{"duration":500,"tracks":[{track}]}}"#));
        assert!(with(r#"{"target":".a","prop":"x","keys":[{"t":0,"v":1}]}"#).is_ok());
        for bad in [
            r#"{"target":".a{}body","prop":"x","keys":[{"t":0,"v":1}]}"#,
            r#"{"target":"","prop":"x","keys":[{"t":0,"v":1}]}"#,
            r#"{"target":".a","prop":"left","keys":[{"t":0,"v":1}]}"#,
            r#"{"target":".a","prop":"x","keys":[]}"#,
            r#"{"target":".a","prop":"x","keys":[{"t":900,"v":1}]}"#,
            r#"{"target":".a","prop":"x","keys":[{"t":5,"v":1},{"t":5,"v":2}]}"#,
            r#"{"target":".a","prop":"opacity","keys":[{"t":0,"v":4}]}"#,
            r#"{"target":".a","prop":"x","keys":[{"t":0,"v":1,"ease":[2,0,0,1]}]}"#,
        ] {
            assert!(with(bad).is_err(), "{bad}");
        }
        assert!(Motion::read("{\"duration\": 5").is_err());
        assert!(Motion::read(r#"{"duration":0,"tracks":[]}"#).is_err());
    }

    #[test]
    fn the_tool_stays_in_the_project_and_keeps_files() {
        let dir = std::env::temp_dir().join(format!("vouy-motion-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cwd = dir.to_str().unwrap();
        let go = |v: Value| run(&v, cwd);
        let said = go(json!({"action": "create", "preset": "rise", "target": ".card", "format": "css"})).unwrap();
        assert!(said.len() < 200 && dir.join("motion/rise.motion.json").is_file() && dir.join("motion/rise.css").is_file(), "{said}");
        assert!(go(json!({"action": "create", "preset": "rise", "target": ".card", "path": "motion/rise.motion.json"})).unwrap_err().contains("already"));
        assert!(go(json!({"action": "create", "preset": "rise", "target": ".card", "path": "../x.motion.json"})).unwrap_err().contains("outside"));
        let norm_said = go(json!({"action": "create", "preset": "rise", "target": ".card", "path": "intro.json"})).unwrap();
        assert!(norm_said.contains("intro.motion.json") && dir.join("intro.motion.json").is_file(), "{norm_said}");
        let file = "motion/rise.motion.json";
        go(json!({"action": "edit", "path": file, "duration": 1400, "remove": [{"target": ".card", "prop": "opacity"}], "tracks": [{"target": ".card", "prop": "y", "stagger": 40}]})).unwrap();
        let m = load(&dir.join(file)).unwrap();
        assert_eq!((m.tracks.len(), m.duration, m.tracks[0].stagger, m.tracks[0].keys[1].t), (1, 1400., 40., 1400.));
        std::fs::write(dir.join("mine.css"), "body{}").unwrap();
        assert!(go(json!({"action": "export", "path": file, "format": "css", "output": "mine.css"})).is_err());
        assert_eq!(std::fs::read_to_string(dir.join("mine.css")).unwrap(), "body{}");
        go(json!({"action": "export", "path": file, "format": "css"})).unwrap();
        // For looking at with other tools: VOUY_MOTION_OUT=folder.
        if let Ok(out) = std::env::var("VOUY_MOTION_OUT") {
            for m in all() {
                let to = Path::new(&out).join(slug(&m.name));
                std::fs::write(to.with_extension("js"), js(&m)).unwrap();
                std::fs::write(to.with_extension("page.js"), page_script(&m)).unwrap();
                if let (Ok(c), Ok(s)) = (css(&m), swiftui(&m)) {
                    std::fs::write(to.with_extension("css"), c).unwrap();
                    std::fs::write(to.with_extension("swift"), s).unwrap();
                }
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
