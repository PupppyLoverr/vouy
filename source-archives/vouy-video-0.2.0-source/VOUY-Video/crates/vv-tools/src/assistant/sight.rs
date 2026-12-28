//! What the model gets to look at: pictures for a model that can see, and for one that cannot, words about what the
//! app can measure in the same frames.

use crate::{App, pictures};
use serde_json::{Value, json};
use vv_connect::ai::Part;
use vv_core::Project;
use vv_frame::Frame;
use vv_mcp::{Content, ToolResult};

/// Pictures of one result that go to the model. More would cost much and add little.
const MOST: usize = 4;
const BLIND: &str = "This model cannot see pictures, so it gets what the app can measure instead.";

fn options(longest: usize, sequence: &vv_core::Sequence) -> vv_render::Options {
    let scale = (longest as f32 / sequence.settings.width.max(sequence.settings.height) as f32).min(1.0);
    vv_render::Options { scale, sdr_preview: true, ..Default::default() }
}

/// The name of a colour as a person would say it.
fn colour(c: [f32; 3]) -> &'static str {
    let (hi, lo) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    if hi < 0.12 {
        return "black";
    }
    if hi - lo < 0.12 * hi.max(0.3) {
        return if hi > 0.85 { "white" } else { "grey" };
    }
    let d = hi - lo;
    let hue = 60.0
        * if hi == c[0] {
            ((c[1] - c[2]) / d).rem_euclid(6.0)
        } else if hi == c[1] {
            (c[2] - c[0]) / d + 2.0
        } else {
            (c[0] - c[1]) / d + 4.0
        };
    match hue {
        h if !(20.0..335.0).contains(&h) => "red",
        h if h < 45.0 => {
            if hi < 0.55 {
                "brown"
            } else {
                "orange"
            }
        }
        h if h < 70.0 => "yellow",
        h if h < 165.0 => "green",
        h if h < 200.0 => "cyan",
        h if h < 260.0 => "blue",
        h if h < 300.0 => "purple",
        _ => "pink",
    }
}

/// What can be measured in a frame, in one or two sentences.
pub(super) fn measured(frame: &Frame) -> String {
    let light = vv_render::scopes::read(frame);
    let small = frame.resized(48, 27);
    let mut shares: Vec<(&str, usize)> = vec![];
    let mut counted = 0;
    for p in small.pixels().iter().filter(|p| p[3] > 0.004) {
        let name = colour([p[0] / p[3], p[1] / p[3], p[2] / p[3]]);
        counted += 1;
        match shares.iter_mut().find(|(n, _)| *n == name) {
            Some((_, n)) => *n += 1,
            None => shares.push((name, 1)),
        }
    }
    shares.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    let colours: Vec<String> = shares.iter().take(3).filter(|(_, n)| *n * 20 >= counted).map(|(name, n)| format!("{name} {} %", n * 100 / counted.max(1))).collect();
    let faces = vv_ai::faces::find(frame);
    let faces_text = match faces.iter().map(|(b, _)| b[3]).fold(None, |best: Option<f32>, h| Some(best.map_or(h, |b| b.max(h)))) {
        None => "No face was found, so the size of the shot is not known.".to_owned(),
        Some(height) => {
            let shot = match height {
                h if h >= 0.45 => "a close-up",
                h if h >= 0.2 => "a medium close shot",
                h if h >= 0.08 => "a medium shot",
                _ => "a wide shot",
            };
            let many = if faces.len() == 1 { "1 face".to_owned() } else { format!("{} faces", faces.len()) };
            format!("{many} found, the largest {} % of the height of the picture, which makes it {shot}.", (height * 100.0).round())
        }
    };
    let clipped = |share: f32| if share >= 0.005 { format!("{} %", (share * 100.0).round()) } else { "none".to_owned() };
    format!(
        "Brightness {:.2} of 1 on average, from {:.2} to {:.2}. Crushed to black: {}. Blown out: {}. Saturation {:.2}. Main colours: {}. {faces_text} Text in the picture cannot be detected; titles made in the editor are listed as clips.",
        light.mean,
        light.min.max(0.0),
        light.max,
        clipped(light.clipped_low),
        clipped(light.clipped_high),
        light.saturation,
        if colours.is_empty() { "none stands out".to_owned() } else { colours.join(", ") },
    )
}

/// The frame number and the sequence that a seeing tool was asked about, from what the tool itself answered.
fn asked_frames(app: &App, tool: &str, arguments: &Value, result: &ToolResult) -> Option<(vv_core::Id, Vec<i64>)> {
    let project = app.session.project();
    let sequence = arguments["sequence"].as_u64().and_then(|id| project.sequence(id)).unwrap_or_else(|| project.active()).clone();
    let rate = sequence.settings.rate;
    let frames = match tool {
        "view_frame" => vec![result.structured.as_ref()?["frame"].as_i64()?],
        // The times of a strip are in its words: "Times in seconds: 0.5, 1.5, ...".
        "view_strip" => {
            let text = result.content.iter().find_map(|c| if let Content::Text(t) = c { Some(t.as_str()) } else { None })?;
            let numbers = text.split(|c: char| !(c.is_ascii_digit() || c == '.')).filter_map(|w| w.trim_matches('.').parse::<f64>().ok());
            numbers.map(|seconds| rate.frames(seconds)).take(8).collect()
        }
        _ => return None,
    };
    (!frames.is_empty()).then_some((sequence.id, frames))
}

/// Moments of a contact sheet that are measured for a model that cannot see. More words would add little.
const MOMENTS: usize = 6;

/// What can be measured in the moments of a media file that the tool was asked for.
fn media(app: &App, arguments: &Value) -> Option<Vec<String>> {
    use vv_core::ColorMode;
    use vv_media::{VideoReader, read_image};
    let project = app.session.project();
    let id = arguments["media"].as_u64().or_else(|| arguments["media"].as_str()?.trim().parse().ok())?;
    let item = project.media(id)?;
    let path = std::path::Path::new(&item.path);
    let size = Some((320, 320));
    if item.kind == vv_core::MediaKind::Image {
        return Some(vec![format!("The picture: {}", measured(&read_image(path, size, ColorMode::Rec709).ok()?))]);
    }
    let number = |key: &str| arguments[key].as_f64().or_else(|| arguments[key].as_str()?.trim().parse().ok());
    let times: Vec<f64> = match number("seconds") {
        Some(at) => vec![at],
        None => {
            let count = (number("count").unwrap_or(12.0) as usize).clamp(1, MOMENTS);
            let (from, to) = (number("from").unwrap_or(0.0).max(0.0), number("to").unwrap_or(item.info.duration).min(item.info.duration));
            (0..count).map(|i| from + (to - from).max(0.0) * (i as f64 + 0.5) / count as f64).collect()
        }
    };
    let mut reader = VideoReader::open(path, Default::default()).ok()?;
    let told = times.into_iter().filter_map(|at| Some(format!("At {at:.2} s of the file: {}", measured(reader.frame(at, size, ColorMode::Rec709).ok()?.as_ref()))));
    Some(told.collect::<Vec<_>>()).filter(|t| !t.is_empty())
}

/// A tool result as parts for the model, and how many pictures go with it. A model that cannot see gets words about
/// the same frames and the plain fact that it cannot see.
pub(super) fn parts(app: &App, tool: &str, arguments: &Value, result: &ToolResult, text: String, sees: bool) -> (Vec<Part>, usize) {
    let images: Vec<(&Vec<u8>, &String)> = result.content.iter().filter_map(|c| if let Content::Image(bytes, mime) = c { Some((bytes, mime)) } else { None }).collect();
    if images.is_empty() {
        return (vec![Part::text(text)], 0);
    }
    if sees {
        let mut out: Vec<Part> = images.iter().take(MOST).map(|(bytes, mime)| Part::picture(bytes, mime)).collect();
        let shown = out.len();
        let mut words = text;
        if images.len() > shown {
            words.push_str(&format!("\n[{} more pictures were left out to save room. Ask for fewer at a time.]", images.len() - shown));
        }
        out.push(Part::text(words));
        return (out, shown);
    }
    let mut words = format!("[{BLIND}]");
    match asked_frames(app, tool, arguments, result) {
        Some((sequence, frames)) => {
            let project = app.session.project();
            if let Some(s) = project.sequence(sequence) {
                for frame in frames {
                    let small = app.session.render_frame(sequence, frame, options(320, s));
                    words.push_str(&format!("\nAt {:.2} s: {}", s.settings.rate.seconds(frame), measured(&small)));
                }
            }
        }
        None => match Some(tool).filter(|t| *t == "media_view").and_then(|_| media(app, arguments)) {
            Some(told) => words.extend(told.iter().map(|line| format!("\n{line}"))),
            None => words.push_str("\nNothing could be measured in this picture."),
        },
    }
    if !text.trim().is_empty() {
        words.push('\n');
        words.push_str(&text);
    }
    (vec![Part::text(words)], 0)
}

/// How much of the picture differs between two frames, 0 to 1.
fn changed(a: &Frame, b: &Frame) -> f32 {
    let (a, b) = (a.resized(96, 54), b.resized(96, 54));
    let differs = |(p, q): (&vv_frame::Px, &vv_frame::Px)| (0..3).any(|i| (p[i] - q[i]).abs() > 0.03);
    let n = a.pixels().iter().zip(b.pixels()).filter(|pair| differs(*pair)).count();
    n as f32 / a.pixels().len().max(1) as f32
}

/// One frame as it was before the last change of this talk and as it is now. The frame is found by the usual tool, so
/// the time is read the same way and the same permissions hold.
pub(super) fn change(app: &App, who: &str, before: Option<&Project>, arguments: &Value, cx: &vv_mcp::CallContext) -> ToolResult {
    let Some(before) = before else {
        return ToolResult::error("Nothing was changed in this talk yet, so there is no before. Use view_frame to see how it is now.");
    };
    let mut ask = json!({"size": 64});
    for key in ["time", "sequence"] {
        if !arguments[key].is_null() {
            ask[key] = arguments[key].clone();
        }
    }
    let found = app.call(who, "view_frame", &ask, cx);
    if found.is_error {
        return found;
    }
    let Some(frame) = found.structured.as_ref().and_then(|s| s["frame"].as_i64()) else {
        return ToolResult::error("The frame could not be found.");
    };
    let now = app.session.project();
    let sequence = arguments["sequence"].as_u64().and_then(|id| now.sequence(id)).unwrap_or_else(|| now.active()).clone();
    let Some(old) = before.sequence(sequence.id) else {
        return ToolResult::error("This sequence did not exist before the last change.");
    };
    let end = (old.duration() - 1).max(0);
    let mut was = app.session.render_project(before, sequence.id, frame.clamp(0, end), options(640, old));
    let mut is = app.session.render_frame(sequence.id, frame, options(640, &sequence));
    let share = changed(&was, &is);
    let (light_was, light_is) = (vv_render::scopes::read(&was), vv_render::scopes::read(&is));
    let (told_was, told_is) = (measured(&was), measured(&is));
    if was.size() != is.size() {
        let (w, h) = is.size();
        was = was.resized(w, h);
    }
    pictures::label(&mut was, "BEFORE", 2);
    pictures::label(&mut is, "NOW", 2);
    let sheet = pictures::sheet(&[was, is], 2);
    let info = json!({
        "time": sequence.settings.rate.seconds(frame),
        "frame": frame,
        "changed_share": (share * 1000.0).round() / 1000.0,
        // Said in words, so that it does not hang on letters drawn into the picture.
        "picture": "The left half shows the frame before the change, the right half shows it now.",
        "before": {"light": light_was, "measured": told_was},
        "now": {"light": light_is, "measured": told_is},
        "note": if frame > end { "The film was shorter before the change, so the last frame of then is shown." } else { "" },
    });
    match pictures::jpeg(&sheet) {
        Ok(picture) => ToolResult { content: vec![picture, Content::Text(info.to_string())], structured: Some(info), is_error: false, ..Default::default() },
        Err(e) => ToolResult::error(e),
    }
}

/// Words for a model that cannot see a before and after.
pub(super) fn change_words(result: &ToolResult) -> String {
    let Some(info) = &result.structured else { return String::new() };
    format!(
        "[{BLIND}]\nAt {:.2} s, {} % of the picture differs.\nBefore: {}\nNow: {}",
        info["time"].as_f64().unwrap_or(0.0),
        (info["changed_share"].as_f64().unwrap_or(0.0) * 100.0).round(),
        info["before"]["measured"].as_str().unwrap_or(""),
        info["now"]["measured"].as_str().unwrap_or("")
    )
}
