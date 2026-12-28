//! Titles in another shape: drawn again by their design, laid out anew as a block, or at least kept inside the frame.

use super::fit::ink;
use super::{Draft, Words, number};
use crate::{AiError, Result};
use std::sync::Arc;
use vv_core::*;

/// Fits one title, text or insert of a copy into its new frame, with other words where there are some. `was` is the clip in
/// the film that is copied and `id` the same clip in the copy.
pub(super) fn title(d: &mut Draft, was: &Clip, id: Id, name: &str, words: &[Words], [old, new]: [[f64; 2]; 2]) -> Result<()> {
    // A title of several clips goes as a whole with its first one.
    let Some(clip) = d.project.find_clip(id).map(|(_, _, c)| c.clone()) else { return Ok(()) };
    let rate = d.project.find_clip(id).map(|(s, _, _)| s.settings.rate).unwrap_or_default();
    let grow = [new[0] / old[0], new[1] / old[1]];
    let same = |other: Id| other == was.id || was.group.is_some() && was.made.is_some() && d.project.find_clip(other).is_some_and(|(_, _, c)| c.group == was.group);
    let mine: Vec<(String, String)> = words.iter().filter(|w| same(w.clip)).map(|w| (w.field.clone(), w.text.clone())).collect();
    let at = Some([clip.start, clip.end()]);
    if clip.made.is_some() && (old != new || !mine.is_empty()) {
        match vv_library::redraw(&d.project, id, &mine, Some([new[0] as u32, new[1] as u32])) {
            Ok(r) => {
                d.step(format!("Draw \"{name}\" again"), "Its design is laid out for the new frame, so nothing of it is cut off.".into(), 0.9, at);
                for c in r.commands {
                    d.run(c)?;
                }
                // A clip that was put elsewhere keeps its place in the frame. A title of several clips was drawn in place.
                if d.project.find_clip(id).is_some() {
                    overlay(d, &clip, id, name, grow, new, rate)?;
                }
                return Ok(());
            }
            Err(why) if !mine.is_empty() => return Err(AiError::Invalid(format!("The words of \"{name}\" cannot be changed: {why}"))),
            Err(why) => {
                if !d.plan.warnings.contains(&why) {
                    d.plan.warnings.push(why);
                }
            }
        }
    }
    if let Some((_, text)) = mine.first() {
        d.step(format!("Change the words of \"{name}\""), String::new(), 0.9, at);
        d.run(Command::SetTitleText { clip: id, text: text.clone(), layer: None })?;
    }
    let Some(clip) = d.project.find_clip(id).map(|(_, _, c)| c.clone()) else { return Ok(()) };
    overlay(d, &clip, id, name, grow, new, rate)?;
    let layers: Vec<Arc<Clip>> = d.project.title_of(&clip).map(|t| t.clips().map(|(_, c)| c.clone()).collect()).unwrap_or_default();
    if layers.len() > 1 && block(d, &layers, name, old, new, rate, at)? {
        return Ok(());
    }
    // A single layer moves as it would on a track of its own.
    for layer in layers {
        overlay(d, &layer, layer.id, &layer.name, grow, new, rate)?;
    }
    Ok(())
}

/// Moves the layers of a title without a design as one block, so that words stay on their plates. What filled the frame
/// fills the new one. False when a layer is no text or shape.
fn block(d: &mut Draft, layers: &[Arc<Clip>], name: &str, old: [f64; 2], new: [f64; 2], rate: Rate, at: Option<[i64; 2]>) -> Result<bool> {
    if old == new {
        return Ok(true);
    }
    let fps = rate.fps();
    let mut part: Vec<(&Clip, bool)> = vec![];
    let mut all = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for c in layers.iter().filter(|c| c.parent.is_none()) {
        let Content::Generator { kind } = &c.content else { return Ok(false) };
        // Nothing to measure: it fills whatever frame there is.
        let Some(b) = ink(kind, &c.params) else { continue };
        let half = (c.duration / 2) as f64;
        let point = |k: &str| registry::TRANSFORM.value(&c.transform, k, half, fps).point();
        let (pos, scale) = (point("position"), point("scale").map(|v| v / 100.0));
        let edge = [pos[0] + b[0] * scale[0], pos[1] + b[1] * scale[1], pos[0] + (b[0] + b[2]) * scale[0], pos[1] + (b[1] + b[3]) * scale[1]];
        let full = (0..2).all(|i| edge[i] <= -old[i] * 0.49 && edge[i + 2] >= old[i] * 0.49);
        if full && !c.params.contains_key("size") {
            return Ok(false);
        }
        if !full {
            all = [all[0].min(edge[0]), all[1].min(edge[1]), all[2].max(edge[2]), all[3].max(edge[3])];
        }
        part.push((&**c, full));
    }
    let wide = [all[2] - all[0], all[3] - all[1]];
    let unit = new[0].min(new[1]) / old[0].min(old[1]);
    let k = if part.iter().any(|p| !p.1) { unit.min(new[0] * 0.9 / wide[0].max(1.0)).min(new[1] * 0.84 / wide[1].max(1.0)) } else { unit };
    let from: [f64; 2] = std::array::from_fn(|i| (all[i] + all[i + 2]) / 2.0);
    let to: [f64; 2] = std::array::from_fn(|i| {
        let room = (new[i] * 0.47 - wide[i] * k / 2.0).max(0.0);
        (from[i] * new[i] / old[i]).clamp(-room, room)
    });
    d.step(format!("Lay \"{name}\" out again"), "Its words and shapes stay together and fit into the new frame.".into(), 0.7, at);
    for (c, full) in part {
        if full {
            // The part of the old frame that it covered, on the new one.
            let size = registry::generator(match &c.content { Content::Generator { kind } => kind, _ => "" }).map(|g| g.value(&c.params, "size", 0.0, fps).point()).unwrap_or(old);
            d.set(c.id, "content.size", [size[0] * new[0] / old[0], size[1] * new[1] / old[1]])?;
            continue;
        }
        let round = |v: f64| (v * 100.0).round() / 100.0;
        let place = |v: &Value| {
            let v = v.point();
            Value::from([round((v[0] - from[0]) * k + to[0]), round((v[1] - from[1]) * k + to[1])])
        };
        let size = |v: &Value| {
            let v = v.point();
            Value::from([round(v[0] * k), round(v[1] * k)])
        };
        let plain = [("position", Value::from([0.0, 0.0])), ("scale", Value::from([100.0, 100.0]))];
        for (key, default) in plain {
            let to = |v: &Value| if key == "scale" { size(v) } else { place(v) };
            let path = format!("transform.{key}");
            match c.transform.get(key) {
                Some(p) if !p.keys.is_empty() => {
                    for q in &p.keys {
                        d.run(Command::SetKey { clip: c.id, path: path.clone(), frame: q.t, value: to(&q.v), ease: Some(q.ease) })?;
                    }
                }
                p => d.set(c.id, &path, to(p.map_or(&default, |p| &p.value)))?,
            }
        }
    }
    Ok(true)
}

/// The least part of its size a title may keep to stand above the picture.
const SMALLEST: f64 = 0.6;

/// Puts a title from the middle of the frame above a picture with borders, so that it does not cover the people in it.
/// `half` is half the height of the picture. A title may shrink to fit there, and one that would get too small stays.
pub(super) fn above(d: &mut Draft, id: Id, half: f64, new: [f64; 2]) -> Result<()> {
    let Some((s, _, clip)) = d.project.find_clip(id).map(|(s, t, c)| (s, t, c.clone())) else { return Ok(()) };
    let fps = s.settings.rate.fps();
    let Some(title) = d.project.title_of(&clip) else { return Ok(()) };
    let still = |k: &str| clip.transform.get(k).is_none_or(|p| p.keys.is_empty() && p.expr.is_none());
    if clip.parent.is_some() || !still("position") || !still("scale") {
        return Ok(());
    }
    let (mut top, mut bottom) = (f64::MAX, f64::MIN);
    for (_, c) in title.clips() {
        let Content::Generator { kind } = &c.content else { return Ok(()) };
        // It fills the frame.
        let Some(b) = ink(kind, &c.params) else { return Ok(()) };
        let at = |k: &str| registry::TRANSFORM.value(&c.transform, k, (c.duration / 2) as f64, fps).point()[1];
        let (y, k) = (at("position"), at("scale") / 100.0);
        (top, bottom) = (top.min(y + b[1] * k), bottom.max(y + (b[1] + b[3]) * k));
    }
    let at = |k: &str| registry::TRANSFORM.value(&clip.transform, k, 0.0, fps).point();
    let (pos, k) = (at("position"), at("scale")[1] / 100.0);
    let (top, bottom) = (pos[1] + top * k, pos[1] + bottom * k);
    let room = [-new[1] * 0.43, -half - new[1] * 0.012];
    let small = ((room[1] - room[0]) / (bottom - top)).min(1.0);
    if ((top + bottom) / 2.0).abs() > new[1] * 0.15 || small < SMALLEST {
        return Ok(());
    }
    let y = room[1] - (bottom - pos[1]) * small;
    if y < pos[1] {
        d.step(format!("Put \"{}\" above the picture", clip.name), "The borders leave room there, and it no longer covers the people.".into(), 0.75, Some([clip.start, clip.end()]));
        d.set(id, "transform.position", [pos[0], y.round()])?;
        if small < 1.0 {
            let scale = at("scale");
            d.set(id, "transform.scale", [scale[0] * small, scale[1] * small])?;
        }
    }
    Ok(())
}

/// Moves titles and inserts to the same place in the new frame, and keeps text inside.
fn overlay(d: &mut Draft, clip: &Clip, id: Id, name: &str, grow: [f64; 2], new: [f64; 2], rate: Rate) -> Result<()> {
    let mut work: Vec<Command> = vec![];
    if clip.parent.is_none()
        && let Some(p) = clip.transform.get("position")
        && !matches!(clip.content, Content::Camera | Content::Adjustment)
    {
        let to = |v: &Value| {
            let v = v.point();
            Value::from([(v[0] * grow[0]).round(), (v[1] * grow[1]).round()])
        };
        let path = "transform.position".to_owned();
        if p.keys.is_empty() {
            if p.value.point().iter().any(|v| v.abs() >= 1.0) {
                work.push(Command::SetParam { clip: id, path, value: to(&p.value) });
            }
        } else {
            work.extend(p.keys.iter().map(|k| Command::SetKey { clip: id, path: path.clone(), frame: k.t, value: to(&k.v), ease: Some(k.ease) }));
        }
    }
    if let Content::Generator { kind } = &clip.content
        && kind == "title"
        && let Some(def) = registry::generator(kind)
    {
        let fps = rate.fps();
        let get = |k: &str| def.value(&clip.params, k, 0.0, fps);
        let scale = number(&clip.transform, "scale", 0.0, fps).max(1.0) / 100.0;
        let (size, wrap, text) = (get("size").num(), get("wrap").num(), get("text").text());
        // Letters are a little more than half as wide as the text is high.
        let letter = 0.56 + get("tracking").num() / 1000.0;
        let safe = new[0] * 0.88 / scale;
        let longest = |parts: &mut dyn Iterator<Item = &str>| parts.map(|p| p.chars().count()).max().unwrap_or(0) as f64 * size * letter;
        let line = longest(&mut text.lines());
        let word = longest(&mut text.split_whitespace());
        let fixed = |k: &str| clip.params.get(k).is_none_or(|p| p.keys.is_empty() && p.expr.is_none());
        if word > safe && fixed("size") {
            work.push(Command::SetParam { clip: id, path: "content.size".into(), value: (size * safe / word).floor().max(1.0).into() });
        }
        if (line > safe && wrap <= 0.0 || wrap > safe) && fixed("wrap") {
            work.push(Command::SetParam { clip: id, path: "content.wrap".into(), value: safe.floor().into() });
        }
    }
    if work.is_empty() {
        return Ok(());
    }
    d.step(
        format!("Fit \"{name}\" into the new shape"),
        "It keeps its place in the frame, and long lines break sooner.".into(),
        0.75,
        Some([clip.start, clip.end()]),
    );
    for c in work {
        d.run(c)?;
    }
    Ok(())
}
