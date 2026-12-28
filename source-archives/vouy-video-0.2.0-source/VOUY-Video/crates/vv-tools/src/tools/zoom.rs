//! zoom_to: enlarges marked places of a recording.

use super::smart::APPLY;
use crate::{Cx, Kind, Out, Stop, ToolDef};
use serde_json::Value;
use vv_ai::planners::zoom::{self, Mark};
use vv_core::{Content, Project, Sequence};

/// Most places in one call.
const MOST: usize = 500;

pub fn list() -> Vec<ToolDef> {
    vec![ToolDef {
        name: "zoom_to",
        title: "Zoom to a place",
        about: "Enlarges places of a screen recording at their moments and goes back after two seconds, as keyframes. Find places with view_frame.",
        kind: Kind::Edit,
        args: &[
            ("places?", r#"[{"type":"object","properties":{"time":{"type":["number","string"]},"place":{"type":"array","items":{"type":"number"},"description":"[x, y] from 0 to 1."},"seconds":{"type":"number"}},"required":["time","place"]}]"#, ""),
            ("clicks?", "text", "Or a JSON file, a list of time in the recording and place. Needs clip."),
            ("clip?", "id", "Default: the picture on top."),
            ("zoom?", "number", "Default 1.6."),
            ("sequence?", "id", ""),
            APPLY,
        ],
        run,
    }]
}

fn pair(v: &Value) -> Option<[f64; 2]> {
    match v.as_array()?.as_slice() {
        [x, y] => Some([x.as_f64()?, y.as_f64()?]),
        _ => None,
    }
}

fn run(cx: &Cx) -> Out {
    let p = cx.project();
    let s = cx.sequence(&p)?;
    let mut marks = vec![];
    for (i, v) in cx.args.list("places").iter().enumerate() {
        let place = pair(&v["place"]).ok_or_else(|| format!("Place {} needs two numbers from 0 to 1, such as [0.8, 0.25].", i + 1))?;
        let frame = cx.clock(s).frames(v.get("time").ok_or_else(|| format!("Place {} has no time.", i + 1))?)?;
        marks.push(Mark { frame, place, seconds: seconds(v) });
    }
    if let Some(path) = cx.args.text("clicks") {
        marks.extend(clicks(cx, &p, s, path)?);
    }
    if marks.is_empty() {
        return Err("Say what to enlarge: places with time and place, or a file of clicks.".into());
    }
    if marks.len() > MOST {
        return Err(format!("These are {} places. Up to {MOST} are taken at once.", marks.len()).into());
    }
    cx.offer(zoom::zoom_to(&p, s.id, &marks, cx.args.maybe_id("clip"), cx.args.num("zoom").unwrap_or(zoom::USUAL))?)
}

fn seconds(v: &Value) -> Option<f64> {
    v["seconds"].as_f64().map(|n| n.clamp(0.2, 600.0))
}

/// Clicks of a recording, by its own time and picture, as they lie in the film.
fn clicks(cx: &Cx, p: &Project, s: &Sequence, path: &str) -> Result<Vec<Mark>, Stop> {
    let id = cx.args.maybe_id("clip").ok_or("Say with clip which recording the clicks belong to.")?;
    let (_, clip) = s.find_clip(id).ok_or_else(|| format!("There is no clip {id} in this sequence."))?;
    let Content::Media { media } = clip.content else { return Err("Clicks belong to a recording, and this clip is none.".into()) };
    let size = p.media(media).map(|m| [m.info.width as f64, m.info.height as f64]).filter(|v| v[0] > 0.0 && v[1] > 0.0).ok_or("The recording has no picture.")?;
    let file = cx.read_path(path)?;
    let there = std::fs::metadata(&file).map_err(|_| format!("There is no file {}.", file.display()))?;
    if !there.is_file() || there.len() > 8 << 20 {
        return Err(format!("{} is no list of clicks.", file.display()).into());
    }
    let text = std::fs::read_to_string(&file).map_err(|e| format!("{} cannot be read: {e}.", file.display()))?;
    let bad = || format!("{} is no list of clicks. It should look like [{{\"time\": 1.5, \"place\": [0.4, 0.2]}}].", file.display());
    let list: Vec<Value> = serde_json::from_str(&text).map_err(|_| bad())?;
    let (rate, map) = (s.settings.rate, clip.time_map(s.settings.rate));
    let frame = [s.settings.width as f64, s.settings.height as f64];
    let mut out = vec![];
    for v in &list {
        let (Some(time), Some(at)) = (v["time"].as_f64(), pair(&v["place"])) else { return Err(bad().into()) };
        // The first frame that shows this moment. Clicks in parts that were cut away are not in the film.
        let off = |f: i64| (map.at(f as f64) - time).abs();
        let Some(f) = (0..clip.duration).min_by(|a, b| off(*a).total_cmp(&off(*b))).filter(|f| off(*f) <= (map.at((f + 1) as f64) - map.at(*f as f64)).abs().max(0.5 / rate.fps())) else { continue };
        // Above 1 the place is in pixels of the recording.
        let at = if at.iter().any(|v| *v > 1.0) { [at[0] / size[0], at[1] / size[1]] } else { at };
        let place = in_frame(clip, at, size, frame, f, rate.fps());
        out.push(Mark { frame: clip.start + f, place, seconds: seconds(v) });
    }
    if out.is_empty() {
        return Err("None of these clicks lies in the part of the recording that the clip shows.".into());
    }
    Ok(out)
}

/// Where a point of the file is seen in the frame.
fn in_frame(clip: &vv_core::Clip, at: [f64; 2], size: [f64; 2], frame: [f64; 2], f: i64, fps: f64) -> [f64; 2] {
    let get = |k: &str| vv_core::registry::TRANSFORM.value(&clip.transform, k, f as f64, fps);
    let ratio = [frame[0] / size[0], frame[1] / size[1]];
    let base = match get("fit").text().as_str() {
        "fill" => [ratio[0].max(ratio[1]); 2],
        "none" => [1.0; 2],
        "stretch" => ratio,
        _ => [ratio[0].min(ratio[1]); 2],
    };
    let (pos, scale, anchor) = (get("position").point(), get("scale").point(), get("anchor").point());
    std::array::from_fn(|i| 0.5 + (pos[i] + ((at[i] - 0.5) * size[i] * base[i] - anchor[i]) * scale[i] / 100.0) / frame[i])
}
