//! What a film needs when it goes online: chapters, transcript, covers and credits.

use crate::{Cx, Kind, Out, ToolDef, said};
use serde_json::{Value, json};
use vv_ai::planners::{self, publish};

pub fn list() -> Vec<ToolDef> {
    vec![ToolDef {
        name: "publish_text",
        title: "For the upload",
        about: "For an upload. parts: chapters as '0:00 Name' lines, transcript, credits, covers (only if named). set_markers makes them markers.",
        kind: Kind::Edit,
        args: &[("parts?", "texts", ""), ("set_markers?", "flag", "")],
        run,
    }]
}

const PARTS: &[&str] = &["chapters", "transcript", "credits", "covers"];

fn run(cx: &Cx) -> Out {
    let p = cx.project();
    let s = cx.sequence(&p)?;
    let rate = s.settings.rate;
    let parts = cx.args.texts("parts");
    if let Some(x) = parts.iter().find(|x| !PARTS.contains(&x.as_str())) {
        return Err(format!("There is no part '{x}'. Use chapters, transcript, credits or covers.").into());
    }
    let set = cx.args.is("set_markers");
    let wants = |x: &str| if parts.is_empty() { x != "covers" } else { parts.iter().any(|y| y == x) };
    let time = |f: i64| crate::args::round(rate.seconds(f));
    let mut v = json!({ "sequence": s.id, "seconds": time(s.duration()) });
    let chapters = publish::chapters(&p, s.id)?;
    if wants("chapters") || set {
        v["chapters"] = json!({
            "from": chapters.from.word(),
            "text": publish::chapter_lines(rate, &chapters.list),
            "list": chapters.list.iter().map(|m| json!({ "time": time(m.frame), "name": m.name })).collect::<Vec<_>>(),
            "remarks": chapters.remarks,
        });
        if chapters.from == publish::Source::Talk {
            v["next"] = "These chapters are proposed, and each name is the first words said there. Better names can be set with marker_edit.".into();
        }
    }
    if wants("transcript") {
        let list = publish::transcript(&p, s.id)?;
        v["transcript"] = list
            .iter()
            .map(|x| {
                let mut v = json!({ "time": time(x.frame), "text": x.text });
                if !x.speaker.is_empty() {
                    v["speaker"] = x.speaker.clone().into();
                }
                v
            })
            .collect::<Vec<Value>>()
            .into();
        if list.is_empty() {
            v["no_transcript"] = "No words of this film are written down. Use media_transcribe on the media with speech.".into();
        }
    }
    if wants("credits") {
        let c = publish::credits(&p, s.id);
        v["credits"] = json!({ "text": c.lines.join("\n"), "no_maker_noted": c.open.iter().map(|n| json!({ "name": n })).collect::<Vec<_>>() });
    }
    if wants("covers") {
        cx.call.long_running("Looking for covers");
        cx.progress(0.05, "Looking for covers");
        let session = cx.session();
        let (film, beside, scale) = (publish::without_captions(&p, s.id), session.beside(), publish::cover_scale(&s.settings));
        let draw = |f: i64| (!cx.cancelled()).then(|| beside.render(&film, s.id, f, vv_render::Options { scale, sdr_preview: true, ..Default::default() }));
        let list = planners::publish::covers(&p, s.id, publish::COVERS, &draw, &|n, work| session.spread(n, work))?;
        cx.still_wanted()?;
        v["covers"] = list.iter().map(|c| json!({ "time": time(c.frame), "faces": c.faces, "why": c.why })).collect::<Vec<_>>().into();
        v["covers_note"] = if list.is_empty() { "No frame is sharp and light enough for a cover." } else { "The best one is first. export_still saves one, with the captions if they are shown." }.into();
    }
    if !set {
        return said(v);
    }
    if chapters.list.is_empty() {
        return Err(format!("No markers were set. {}", chapters.remarks.join(" ")).into());
    }
    let mut d = cx.draft()?;
    for c in publish::chapter_markers(s, &chapters.list) {
        d.run(c)?;
    }
    cx.finish("Use as chapters", d, v)
}
