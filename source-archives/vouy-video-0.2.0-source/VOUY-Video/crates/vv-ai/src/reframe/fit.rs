//! Whether the words of a film fit into its frame, and which line does not.

use crate::planners::cards::measure::box_as_drawn;
use vv_core::*;

/// Words may shrink to this part of the size that the design has for short ones.
const LEAST: f64 = 0.6;

/// A line that does not fit.
#[derive(Clone, Debug, PartialEq)]
pub struct Misfit {
    pub clip: Id,
    pub title: String,
    /// The field of the design, or "text".
    pub field: String,
    pub line: String,
    pub why: String,
}

/// The lines of a film that run out of the frame or that a design had to make too small.
pub fn misfits(project: &Project, sequence: Id) -> Vec<Misfit> {
    let Some(s) = project.sequence(sequence) else { return vec![] };
    let (fps, frame) = (s.settings.rate.fps(), [s.settings.width as f64, s.settings.height as f64]);
    let mut out: Vec<Misfit> = vec![];
    let mut groups: Vec<Id> = vec![];
    for (_, clip) in s.clips().filter(|(t, c)| t.kind == TrackKind::Video && c.enabled) {
        // A title of several clips is judged once.
        if clip.made.is_some() && clip.group.is_some_and(|g| groups.contains(&g)) {
            continue;
        }
        let inner = project.title_of(clip);
        let layers: Vec<&Clip> = match inner {
            Some(t) => in_order(t),
            None if clip.made.is_some() && clip.group.is_some() => {
                groups.extend(clip.group);
                let mut all: Vec<&Clip> = s.clips().map(|(_, c)| &**c).filter(|c| c.group == clip.group && c.made.is_some()).collect();
                all.sort_by_key(|c| c.made.as_ref().and_then(|m| m.layer));
                all
            }
            None => vec![clip],
        };
        let texts: Vec<(usize, &Clip, String)> = layers.iter().enumerate().filter_map(|(i, c)| c.text().filter(|t| !t.trim().is_empty()).map(|t| (i, *c, t))).collect();
        let mut say = |field: &str, text: &str, why: String| {
            let line = text.lines().max_by_key(|l| l.chars().count()).unwrap_or_default().trim().to_string();
            if !out.iter().any(|m| m.clip == clip.id && m.line == line) {
                out.push(Misfit { clip: clip.id, title: clip.name.clone(), field: field.into(), line, why });
            }
        };
        // The field that a text layer shows.
        let field = |text: &str| -> Option<(&String, &String)> {
            let low = text.to_lowercase();
            clip.made.as_ref()?.fields.iter().filter(|(k, v)| !k.starts_with("color") && !v.trim().is_empty() && low.contains(&v.trim().to_lowercase())).max_by_key(|(_, v)| v.len())
        };
        for (_, c, text) in &texts {
            let Content::Generator { kind } = &c.content else { continue };
            let Some(b) = ink(kind, &c.params) else { continue };
            let mut edge = [b[0], b[1], b[0] + b[2], b[1] + b[3]];
            // The box has air above and below the letters.
            let air = registry::generator(kind).map_or(0.0, |g| g.value(&c.params, "size", 0.0, fps).num()) * 0.25;
            (edge[1], edge[3]) = (edge[1] + air, edge[3] - air);
            for t in std::iter::once(*c).chain(inner.is_some().then_some(&**clip)) {
                let at = |k: &str| registry::TRANSFORM.value(&t.transform, k, (t.duration / 2) as f64, fps).point();
                let (pos, scale) = (at("position"), at("scale"));
                edge = std::array::from_fn(|i| pos[i % 2] + edge[i] * scale[i % 2] / 100.0);
            }
            if (0..2).any(|i| edge[i] < -frame[i] / 2.0 - 2.0 || edge[i + 2] > frame[i] / 2.0 + 2.0) {
                let name = field(text).map_or("text", |f| f.0);
                say(name, field(text).map_or(text, |f| f.1), "It runs out of the frame.".into());
            }
        }
        let Some(made) = &clip.made else { continue };
        let values: Vec<(String, String)> = made.fields.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        for (i, c, text) in &texts {
            let Some((key, value)) = field(text) else { continue };
            let short: Vec<(String, String)> = values.iter().map(|(k, v)| (k.clone(), if k == key { "Ag".into() } else { v.clone() })).collect();
            let Some(plain) = vv_library::title(&made.asset, project, s.id, made.frames, &short).filter(|l| l.len() == layers.len()) else { continue };
            let size = |m: &ParamMap| registry::generator("title").map_or(0.0, |g| g.value(m, "size", 0.0, fps).num());
            let part = size(&c.params) / size(&plain[*i].clip.params).max(1.0);
            if part < LEAST {
                say(key, value, format!("It would shrink to {:.0}% of the size of this design.", part * 100.0));
            }
        }
    }
    out
}

/// The part of its box that a text or shape covers. A text that may break lines has a box as wide as it may get.
pub(super) fn ink(kind: &str, params: &ParamMap) -> Option<[f64; 4]> {
    let mut b = box_as_drawn(kind, params)?;
    if kind == "title" && params.get("wrap").is_some_and(|w| w.value.num() > 0.0) {
        let mut free = params.clone();
        free.insert("wrap".into(), 0.0.into());
        let wide = box_as_drawn(kind, &free).map_or(b[2], |f| f[2].min(b[2]));
        let align = registry::generator(kind).map_or(String::new(), |g| g.value(params, "align", 0.0, 25.0).text());
        b[0] += (b[2] - wide) * match align.as_str() { "left" => 0.0, "right" => 1.0, _ => 0.5 };
        b[2] = wide;
    }
    Some(b)
}

/// The layers of a title in the order in which they were drawn.
fn in_order(t: &Sequence) -> Vec<&Clip> {
    let mut list: Vec<&Clip> = t.clips().map(|(_, c)| &**c).collect();
    list.sort_by_key(|c| c.id);
    list
}
