use crate::args::round;
use crate::{Cx, Kind, Out, Stop, ToolDef, said};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use vv_core::{Content, Id, Rate};
use vv_engine::{ExportJob, ExportRequest, ExportState, Held, More};
use vv_interchange::{Format, Target};

pub fn list() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "export",
            title: "Export the film",
            about: "Renders a sequence to a file. If it stands still for a minute the answer comes early and says why.",
            kind: Kind::Work,
            args: &[
                ("path", "text", "The ending is added if missing."),
                ("preset?", "text", "From catalog export_presets. Default: one for the web."),
                ("sequence?", "id", ""),
                ("from?", "time", "Default: the marked range or the whole film."),
                ("to?", "time", ""),
                ("width?", "integer", ""),
                ("height?", "integer", ""),
                ("fps?", "number", ""),
                ("quality?", "integer", "0 best to 51 worst."),
                ("video_bitrate?", "integer", "Per second, instead of quality."),
                ("speed?", "ultrafast|superfast|veryfast|faster|fast|medium|slow|slower|veryslow", "Slower is smaller."),
                ("settings?", "map", "By name."),
                ("loudness?", "number", "LUFS of the film, such as -14."),
                ("burn_captions?", "flag", "Default true."),
                ("caption_files?", "texts", "Also srt, vtt or ass files next to it."),
                ("chapters?", "flag", "From named markers."),
                ("overwrite?", "flag", ""),
                ("fresh?", "flag", "Make kept parts again too."),
                ("wait?", "flag", "Default true."),
            ],
            run: export,
        },
        ToolDef {
            name: "export_batch",
            title: "Export several versions",
            about: "Puts several exports into the queue at once, such as a web version, a master and a vertical cut.",
            kind: Kind::Work,
            args: &[("items", r#"[{"type":"object","properties":{"path":{"type":"string"},"preset":{"type":"string"},"sequence":{"type":"integer"},"loudness":{"type":"number"},"overwrite":{"type":"boolean"}},"required":["path"]}]"#, ""), ("wait?", "flag", "Default false.")],
            run: |cx| {
                let mut ids = vec![];
                for v in cx.args.list("items") {
                    let mut v = v.clone();
                    v["wait"] = false.into();
                    let one = Cx { app: cx.app, who: cx.who, args: crate::args::Args(&v), call: cx.call, start: cx.start.clone(), seen: cx.seen, granted: cx.granted, batch: None, began: cx.began };
                    ids.push(queue(&one)?);
                }
                if cx.args.is("wait") {
                    cx.call.long_running("Exporting");
                    let mut done = vec![];
                    for id in ids {
                        done.push(finish(cx, id)?);
                    }
                    return said(json!({ "files": done }));
                }
                said(json!({ "jobs": ids, "next": "Use export_status." }))
            },
        },
        ToolDef {
            name: "export_status",
            title: "Export queue",
            about: "Shows the export queue with progress, speed and time left, or cancels, pauses or resumes an export. parts counts what was kept from an earlier one. After a restart unfinished exports are paused; resume lets them and failed ones go on. An export that stands still says why, and what you can do.",
            kind: Kind::Work,
            args: &[("job?", "integer", "One export."), ("action?", "show|cancel|pause|resume|wait", "Default show.")],
            run: |cx| {
                let s = cx.session();
                let action = cx.args.text("action").unwrap_or("show");
                let mut id = cx.args.maybe_id("job");
                if id.is_none() && action != "show" {
                    // With one export there is no question which one is meant.
                    let open: Vec<u64> = s.exports().iter().filter(|j| !j.state.is_over() || action == "resume" && matches!(j.state, ExportState::Failed)).map(|j| j.id).collect();
                    id = match open.as_slice() {
                        [one] => Some(*one),
                        [] => return Err(format!("There is no export to {action}.").into()),
                        many => return Err(format!("Say which export with job: {}.", many.iter().map(u64::to_string).collect::<Vec<_>>().join(", ")).into()),
                    };
                }
                if cx.who != "user" && matches!(action, "cancel" | "pause" | "resume") && s.exports().iter().any(|j| Some(j.id) == id && j.held == Some(Held::New)) {
                    return Err("The person put this export on their list and starts it themselves. Queue your own with export.".into());
                }
                match (action, id) {
                    ("cancel", Some(id)) => {
                        s.cancel_export(id);
                        // One that stands still takes a few seconds to be left behind.
                        let began = Instant::now();
                        while began.elapsed() < Duration::from_secs(5) && s.exports().iter().any(|j| j.id == id && !j.state.is_over()) {
                            std::thread::sleep(Duration::from_millis(20));
                        }
                    }
                    ("pause", Some(id)) => s.pause_export(id, true),
                    ("resume", Some(id)) => s.resume_export(id)?,
                    ("wait", Some(id)) => return said(finish(cx, id)?),
                    ("show", _) => {}
                    _ => return Err("'job' is missing.".into()),
                }
                let all = s.exports();
                let mut v = json!({ "exports": all.iter().filter(|j| id.is_none_or(|id| id == j.id)).map(|j| parted(cx, told(j, &all))).collect::<Vec<_>>() });
                if let Some(left_out) = s.exports_left_out() {
                    v["left_out"] = left_out.into();
                }
                said(v)
            },
        },
        ToolDef {
            name: "export_still",
            title: "Save a picture",
            about: "Saves one frame in full size as PNG or JPEG.",
            kind: Kind::Work,
            args: &[("path", "text", "Ends in .png or .jpg."), ("time?", "time", "Default is the playhead."), ("sequence?", "id", "")],
            run: |cx| {
                let p = cx.project();
                let s = cx.sequence(&p)?;
                let f = cx.time(s, "time")?.unwrap_or_else(|| cx.session().player().state().frame);
                let path = cx.write_path(cx.args.need_text("path")?, "Save a picture", true)?;
                cx.session().save_still(s.id, f, &path)?;
                said(json!({ "path": path }))
            },
        },
        ToolDef {
            name: "export_timeline",
            title: "Hand over to another editor",
            about: "Writes the cut as FCPXML (Final Cut Pro, DaVinci Resolve), FCP7 XML (Premiere Pro), OpenTimelineIO or EDL, and reports what the format cannot carry. for names the program that will open it.",
            kind: Kind::Work,
            args: &[("path", "text", ""), ("format", "fcpxml|fcp7_xml|otio|edl", ""), ("for?", "any|resolve|final_cut|premiere", "Default any."), ("sequence?", "id", "")],
            run: |cx| {
                let p = cx.project();
                let s = cx.sequence(&p)?;
                let format = match cx.args.text("format") {
                    Some("fcp7_xml") => Format::Fcp7Xml,
                    Some("otio") => Format::Otio,
                    Some("edl") => Format::Edl,
                    _ => Format::Fcpxml,
                };
                let path = cx.write_path(cx.args.need_text("path")?, "Write the timeline", true)?;
                let target = cx.args.read::<Target>("for")?.unwrap_or_default();
                let r = cx.session().export_timeline_for(format, target, s.id, &path)?;
                said(json!({ "path": path, "report": r }))
            },
        },
        ToolDef {
            name: "job_status",
            title: "Follow background work",
            about: "Shows analysis, transcription, proxies, tracking and downloads, or waits for or cancels one.",
            kind: Kind::Work,
            args: &[("job?", "integer", ""), ("action?", "show|wait|cancel", "")],
            run: |cx| {
                let s = cx.session();
                let id = cx.args.maybe_id("job");
                match (cx.args.text("action"), id) {
                    (Some("cancel"), Some(id)) => s.cancel_job(id),
                    (Some("wait"), Some(id)) => {
                        cx.wait_for(id)?;
                    }
                    (Some("cancel" | "wait"), None) => return Err("'job' is missing.".into()),
                    _ => {}
                }
                said(json!({ "jobs": s.jobs().iter().filter(|j| id.is_none_or(|id| id == j.id)).collect::<Vec<_>>() }))
            },
        },
    ]
}

/// Adds how many parts the film has, and how many of them were kept from before.
fn parted(cx: &Cx, mut v: Value) -> Value {
    let Some(p) = v["job"].as_u64().and_then(|id| cx.session().export_parts(id)) else { return v };
    if p.kept > 0
        && v["state"] == "done"
        && let Some(o) = v.as_object_mut()
    {
        // The time it took is that of the parts that were made, so no speed fits the whole film.
        o.remove("frames_per_second");
    }
    if p.all > 0 {
        v["parts"] = json!({ "all": p.all, "kept": p.kept, "made": p.made });
        if v["state"] == "done" {
            v["parts"]["means"] = format!("{} of {} parts were new.", p.made, p.all).into();
        }
    }
    if let Some(why) = p.whole {
        v["one_piece"] = why.into();
    }
    if let Some(why) = p.because {
        v["parts"]["because"] = why.into();
    }
    v
}

fn describe(j: &ExportJob) -> Value {
    let mut v = json!({ "job": j.id, "name": j.name, "path": j.request.path, "state": j.state, "progress": if j.frames > 0 { round(j.frame as f64 / j.frames as f64) } else { 0.0 } });
    // An export that stands still has no speed, and nobody knows how long it takes.
    if j.stuck().is_none() {
        if let Some(s) = j.seconds_left {
            v["seconds_left"] = round(s).into();
        }
        // Putting finished parts together is much faster than making them.
        let speed = match j.state {
            ExportState::Done => j.frames as f64 / j.took.max(1e-3),
            _ if j.note.starts_with("Putting the parts together") => 0.0,
            _ => j.speed,
        };
        if speed > 0.0 {
            v["frames_per_second"] = round(speed).into();
        }
    }
    if let Some(e) = &j.error {
        v["error"] = e.clone().into();
    }
    if j.state == ExportState::Paused && !j.note.is_empty() {
        v["note"] = j.note.clone().into();
    }
    if j.state == ExportState::Done {
        v["size_bytes"] = j.size_bytes.into();
        v["took_seconds"] = round(j.took).into();
        if !j.note.is_empty() {
            v["note"] = j.note.clone().into();
        }
    }
    v
}

/// An export with what holds it up, when something does, and what an agent can do about it.
fn told(j: &ExportJob, all: &[ExportJob]) -> Value {
    let mut v = describe(j);
    let Some(held) = held_up(j, all) else { return v };
    let why = held.stuck().unwrap_or_default();
    v["stuck"] = why.into();
    if held.id != j.id {
        v["waits_for_job"] = held.id.into();
    }
    v["you_can"] = json!([
        { "do": "Wait. It goes on by itself when the file or the drive answers again, and gives up after ten minutes.", "tool": "export_status", "arguments": { "job": j.id, "action": "wait" } },
        { "do": "Stop it. The queue goes on with the next one.", "tool": "export_status", "arguments": { "job": held.id, "action": "cancel" } },
        { "do": "If the file has moved, stop the export, find the file again with media_relink and export once more. If its drive or network is gone, tell the person with work_tell." },
    ]);
    v
}

/// The export that stands still: this one, or the one that it waits behind.
fn held_up<'a>(j: &'a ExportJob, all: &'a [ExportJob]) -> Option<&'a ExportJob> {
    match j.state {
        ExportState::Running => j.stuck().map(|_| j),
        ExportState::Waiting => all.iter().find(|o| o.stuck().is_some()),
        _ => None,
    }
}

fn queue(cx: &Cx) -> Result<u64, Stop> {
    let p = cx.project();
    let s = cx.sequence(&p)?;
    let presets = vv_media::export_presets();
    let list = || presets.iter().map(|p| p.id).collect::<Vec<_>>().join(", ");
    let preset = match cx.args.text("preset") {
        Some(id) => presets.iter().find(|p| p.id == id).ok_or_else(|| format!("There is no preset '{id}'. There are: {}.", list()))?,
        None => presets.first().ok_or("There are no export presets.")?,
    };
    let mut v = serde_json::to_value(&preset.settings).map_err(|e| e.to_string())?;
    if cx.args.text("preset").is_none() {
        v["width"] = Value::Null;
        v["height"] = Value::Null;
        v["rate"] = Value::Null;
    }
    for k in ["width", "height", "quality", "video_bitrate", "speed"] {
        if let Some(x) = cx.args.get(k) {
            v[k] = x.clone();
        }
    }
    if let Some(f) = cx.args.num("fps") {
        v["rate"] = json!(Rate::from_fps(f.clamp(1.0, 240.0)));
    }
    if let Some(o) = cx.args.get("settings").and_then(Value::as_object) {
        for (k, x) in o {
            if v.get(k).is_none() {
                return Err(format!("There is no export setting '{k}'. There are: {}.", v.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>().join(", ")).unwrap_or_default()).into());
            }
            v[k] = x.clone();
        }
    }
    let mut settings: vv_media::ExportSettings = serde_json::from_value(v).map_err(|e| format!("These export settings are not right: {e}"))?;
    let mut path = cx.args.need_text("path")?.to_string();
    if std::path::Path::new(&path).extension().is_none() {
        path = format!("{path}.{}", preset.extension);
    }
    let overwrite = cx.args.is("overwrite");
    let path = cx.write_path(&path, "Export the film", overwrite)?;
    let range = match (cx.time(s, "from")?, cx.time(s, "to")?) {
        (None, None) => None,
        (a, b) => Some([a.unwrap_or(0), b.unwrap_or(s.duration())]),
    };
    if cx.args.is("chapters") {
        settings.chapters = vv_engine::chapters(s, range.unwrap_or([s.mark_in.unwrap_or(0), s.mark_out.unwrap_or(s.duration())]));
        if settings.chapters.is_empty() {
            return Err("There are no named markers in this range to make chapters from. Add some with marker_edit, or leave out chapters.".into());
        }
    }
    let request = ExportRequest {
        sequence: s.id,
        path,
        settings,
        range,
        burn_captions: cx.args.flag("burn_captions").unwrap_or(true),
        caption_files: cx.args.texts("caption_files"),
        loudness: cx.args.num("loudness"),
        overwrite,
    };
    if overwrite {
        for f in request.replaces(&p).iter().filter(|f| **f != request.path) {
            cx.replace(f)?;
        }
    }
    let more = More { fresh: cx.args.is("fresh"), asked_by: if cx.who == "user" { String::new() } else { cx.who.to_string() }, held: false };
    Ok(cx.session().export_with(p.clone(), request, more)?)
}

/// Follows an export to its end, or until it has stood still for so long that whoever waits should know.
fn finish(cx: &Cx, id: u64) -> Result<Value, Stop> {
    let mut since: Option<Instant> = None;
    // Who comes back to wait for one that stands still gets half a minute more each time.
    let first = cx.session().exports().iter().find(|j| j.id == id).cloned();
    let known = first.is_some_and(|j| held_up(&j, &cx.session().exports()).is_some());
    let patience = Duration::from_secs(if known { 30 } else { 0 });
    let j = loop {
        let all = cx.session().exports();
        let j = all.iter().find(|j| j.id == id).ok_or("That export does not exist.")?;
        if j.state.is_over() {
            break j.clone();
        }
        // It goes on only when somebody says so, so waiting would never end.
        if j.held.is_some() {
            return Ok(parted(cx, told(j, &all)));
        }
        let part = if j.frames > 0 { j.frame as f64 / j.frames as f64 } else { 0.0 };
        let held = held_up(j, &all);
        let note = match held {
            Some(h) => h.stuck().unwrap_or_default().to_string(),
            None if j.note.is_empty() => format!("{} of {} frames", j.frame, j.frames),
            None => j.note.clone(),
        };
        if !cx.progress(part, &note) {
            cx.session().cancel_export(id);
        } else if held.is_none() {
            since = None;
        } else if since.get_or_insert_with(Instant::now).elapsed() >= patience {
            return Ok(parted(cx, told(j, &all)));
        }
        std::thread::sleep(Duration::from_millis(60));
    };
    match j.state {
        ExportState::Done => Ok(parted(cx, describe(&j))),
        ExportState::Cancelled => Err("The export was cancelled.".into()),
        _ => Err(j.error.unwrap_or_else(|| "The export did not work.".into()).into()),
    }
}

/// Files of a film that are not there now. An export goes on without them, so this is told with it.
fn absent(cx: &Cx, sequence: Id) -> Vec<Value> {
    let p = cx.project();
    let (mut open, mut seen, mut out) = (vec![sequence], std::collections::HashSet::new(), std::collections::BTreeMap::new());
    while let Some(id) = open.pop() {
        for (_, c) in p.sequence(id).filter(|_| seen.insert(id)).into_iter().flat_map(|s| s.clips()).filter(|(_, c)| c.enabled) {
            match c.content {
                Content::Sequence { sequence } => open.push(sequence),
                Content::Media { media } if cx.session().is_offline(media) => {
                    out.entry(media).or_insert_with(|| json!({ "media": media, "name": p.media(media).map(|m| m.name.clone()) }));
                }
                _ => {}
            }
        }
    }
    out.into_values().collect()
}

fn export(cx: &Cx) -> Out {
    let before: Vec<u64> = cx.session().exports().iter().map(|j| j.id).collect();
    let id = queue(cx)?;
    let missing = cx.session().exports().iter().find(|j| j.id == id).map_or(vec![], |j| absent(cx, j.request.sequence));
    let mut v = if cx.args.flag("wait") == Some(false) {
        json!({ "job": id, "next": "Use export_status to follow it." })
    } else {
        cx.call.long_running("Exporting");
        finish(cx, id)?
    };
    if before.contains(&id) {
        v["went_on"] = "This film was half made when the program was closed. The export went on from there.".into();
    }
    if !missing.is_empty() {
        v["missing_files"] = missing.into();
        v["means"] = "These files were not there when the export began, so their clips are not in the film. Find them with media_relink and export again.".into();
    }
    said(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(id: u64, state: ExportState, note: &str) -> ExportJob {
        let request = serde_json::from_value(json!({ "sequence": 1, "path": format!("/film-{id}.mp4"), "settings": vv_media::ExportSettings::default() })).unwrap();
        ExportJob { id, name: format!("Film {id}"), request, state, frame: 40, frames: 100, speed: 25.0, seconds_left: Some(2.4), error: None, size_bytes: 0, note: note.into(), took: 9.0, held: None }
    }

    #[test]
    fn an_export_that_stands_still_says_so_and_what_helps() {
        let why = "No progress for 60 s. It waits for '/net/a.mov'.";
        let all = [job(1, ExportState::Running, why), job(2, ExportState::Waiting, "")];
        assert!(all[0].stuck().is_some(), "the engine words it as this test does");
        let v = told(&all[0], &all);
        assert_eq!((v["stuck"].as_str(), v.get("seconds_left"), v.get("speed")), (Some(why), None, None), "a guess from before is not told: {v}");
        let ways = v["you_can"].as_array().unwrap();
        assert!(ways.len() == 3 && ways[1]["arguments"] == json!({ "job": 1, "action": "cancel" }), "{v}");
        // The one behind it says for whom it waits, and that stopping the first one helps.
        let v = told(&all[1], &all);
        assert_eq!((&v["waits_for_job"], &v["you_can"][1]["arguments"]["job"]), (&json!(1), &json!(1)), "{v}");
        let well = [job(1, ExportState::Running, "Rendering")];
        let v = told(&well[0], &well);
        assert!(v.get("stuck").is_none() && v.get("you_can").is_none(), "{v}");
    }

    #[test]
    fn the_speed_is_that_of_making_the_film() {
        let v = describe(&ExportJob { speed: 4_000.0, ..job(1, ExportState::Running, "Putting the parts together, 40 %.") });
        assert!(v.get("frames_per_second").is_none(), "{v}");
        let v = describe(&ExportJob { speed: 4_000.0, frame: 100, took: 8.0, ..job(1, ExportState::Done, "") });
        assert_eq!(v["frames_per_second"], 12.5, "100 frames in 8 s: {v}");
        assert_eq!(describe(&job(1, ExportState::Running, "Making part 2"))["frames_per_second"], 25.0);
    }
}
