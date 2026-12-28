//! Scenes and chapters of a film.

use crate::{Cx, Kind, Out, Stop, ToolDef, describe, said};
use serde_json::{Value, json};
use vv_core::edit::ScenePatch;
use vv_core::{Chapter, Command, Id, Scene, Sequence};

pub fn list() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "scene_list",
            title: "Scenes and chapters",
            about: "The scenes in order, with times and chapters. A scene is a named stretch of the film. Scenes never overlap and need not cover all of it. A chapter is a run of neighbouring scenes.",
            kind: Kind::Read,
            args: &[("sequence?", "id", ""), ("from?", "time", "Only scenes that reach into this stretch."), ("to?", "time", "")],
            run: |cx| {
                let (p, revision) = cx.now();
                let s = cx.sequence(&p)?;
                let range = (cx.args.get("from").is_some() || cx.args.get("to").is_some()).then_some((cx.time(s, "from")?.unwrap_or(0), cx.time(s, "to")?.unwrap_or(i64::MAX)));
                let mut v = listing(s, range);
                v["revision"] = revision.into();
                said(v)
            },
        },
        ToolDef {
            name: "scene_edit",
            title: "Change scenes",
            about: "Adds, changes, removes, splits or joins scenes. Clips never move or go. join takes a scene and the next. set replaces all scenes and chapters with your lists. propose finds scenes in the cut of a film that has none: a new one where the main picture track goes to another source, and one for each marker with a length. move_papers ties treatment and cards to this sequence, such as a new cut.",
            kind: Kind::Edit,
            args: &[
                ("action", "add|update|remove|split|join|set|propose|move_papers", ""),
                ("sequence?", "id", ""),
                ("scene?", "id", "For all but add, set and propose."),
                ("start?", "time", "For add, with end, and for update."),
                ("end?", "time", ""),
                ("time?", "time", "Where split cuts."),
                ("name?", "text", ""),
                ("note?", "text", ""),
                ("chapter?", "integer", "A chapter next to the scene. 0 for none."),
                (
                    "scenes?",
                    r#"[{"type":"object","properties":{"name":{"type":"string"},"start":{"type":["number","string"]},"end":{"type":["number","string"]},"id":{"type":"integer"},"chapter":{"type":"integer"},"note":{"type":"string"}},"required":["start","end"]}]"#,
                    "For set. id keeps a scene that is there.",
                ),
                ("chapters?", r#"[{"type":"object","properties":{"id":{"type":"integer"},"name":{"type":"string"}},"required":["id","name"]}]"#, "For set. Scenes name their chapter by this id."),
            ],
            run: scene_edit,
        },
        ToolDef {
            name: "chapter_edit",
            title: "Change chapters",
            about: "Adds, renames or removes a chapter. add starts one at a scene and takes the scenes up to the next chapter, so it can cut a chapter in two. remove gives its scenes to the chapter before. scene_edit with chapter moves one scene to the next chapter.",
            kind: Kind::Edit,
            args: &[("action", "add|rename|remove", ""), ("sequence?", "id", ""), ("chapter?", "id", "For rename and remove."), ("name?", "text", ""), ("first_scene?", "id", "For add.")],
            run: |cx| {
                let p = cx.project();
                let s = cx.sequence(&p)?;
                let mut d = cx.draft()?;
                let name = cx.args.text("name").unwrap_or_default().to_string();
                let made = match cx.args.need_text("action")? {
                    "add" => d.run(Command::AddChapter { sequence: s.id, name, first_scene: cx.args.id("first_scene")? })?.created.first().copied(),
                    "rename" => d.run(Command::UpdateChapter { id: cx.args.id("chapter")?, name }).map(|_| None)?,
                    "remove" => d.run(Command::RemoveChapter { id: cx.args.id("chapter")? }).map(|_| None)?,
                    other => return Err(format!("'{other}' is not an action. Use add, rename or remove.").into()),
                };
                let mut v = after(&d, s.id, None);
                if let Some(id) = made {
                    v["chapter"] = id.into();
                }
                cx.finish("Change chapters", d, v)
            },
        },
    ]
}

/// Scenes and chapters as an answer that stays small.
fn listing(s: &Sequence, range: Option<(i64, i64)>) -> Value {
    let (mut scenes, chapters) = describe::scenes(s, range);
    let all = scenes.len();
    let mut used = 400 + chapters.iter().map(|c| c.to_string().len() + 1).sum::<usize>();
    let fits = scenes.iter().take_while(|x| {
        used += x.to_string().len() + 1;
        used <= describe::LONGEST - 2000
    });
    let keep = fits.count().max(1).min(all);
    let next = scenes.get(keep).map(|x| x["start"].clone());
    scenes.truncate(keep);
    let mut v = json!({ "count": s.scenes.len(), "scenes": scenes, "chapters": chapters });
    if let Some(from) = next {
        v["complete"] = false.into();
        v["next"] = json!({ "from": from });
        v["note"] = "There are more scenes than fit into one answer. Call scene_list with the from in next to read on.".into();
    }
    v
}

/// The scenes as they are after the edits of a draft: all of them, or the ones that were touched.
fn after(d: &crate::Draft, sequence: Id, only: Option<&[Id]>) -> Value {
    let Some(s) = d.project().sequence(sequence) else { return json!({}) };
    match only {
        None => listing(s, None),
        Some(ids) => {
            let (scenes, _) = describe::scenes(s, None);
            let own: Vec<Value> = scenes.into_iter().filter(|x| ids.iter().any(|id| x["id"] == *id)).collect();
            json!({ "count": s.scenes.len(), "scenes": own })
        }
    }
}

fn scene_edit(cx: &Cx) -> Out {
    let p = cx.project();
    let s = cx.sequence(&p)?;
    let clock = cx.clock(s);
    let mut d = cx.draft()?;
    let text = |k| cx.args.text(k).map(String::from);
    let chapter = cx.args.int("chapter").map(|c| (c > 0).then_some(c as Id));
    let span = |start: Option<i64>, end: Option<i64>, x: Option<&Scene>| -> Result<(Option<i64>, Option<i64>), Stop> {
        // An end is a time, a scene keeps a length. A new start with the old end makes the scene shorter, as people expect.
        let from = start.or(x.map(|x| x.start));
        match (end, from) {
            (Some(e), Some(f)) if e <= f => Err("The end of a scene comes after its start.".to_string().into()),
            (Some(e), Some(f)) => Ok((start, Some(e - f))),
            (None, Some(f)) if start.is_some() => Ok((start, x.map(|x| x.end() - f).filter(|n| *n > 0))),
            _ => Ok((start, None)),
        }
    };
    let (label, shown): (&str, Value) = match cx.args.need_text("action")? {
        "add" => {
            let (start, end) = (cx.need_time(s, "start")?, cx.need_time(s, "end")?);
            if end <= start {
                return Err("The end of a scene comes after its start.".into());
            }
            let id = d.run(Command::AddScene { sequence: s.id, start, duration: end - start, name: text("name").unwrap_or_default(), chapter: chapter.flatten() })?.first();
            if let Some(note) = text("note") {
                d.run(Command::UpdateScene { id, patch: ScenePatch { note: Some(note), ..Default::default() } })?;
            }
            ("Add scene", after(&d, s.id, Some(&[id])))
        }
        "update" => {
            let id = cx.args.id("scene")?;
            let (start, duration) = span(cx.time(s, "start")?, cx.time(s, "end")?, s.scene(id))?;
            d.run(Command::UpdateScene { id, patch: ScenePatch { name: text("name"), start, duration, chapter, note: text("note") } })?;
            ("Change scene", after(&d, s.id, Some(&[id])))
        }
        "move_papers" => {
            d.run(Command::MovePapers { sequence: s.id })?;
            ("Move the papers", after(&d, s.id, None))
        }
        "remove" => {
            d.run(Command::RemoveScene { id: cx.args.id("scene")? })?;
            ("Remove scene", after(&d, s.id, Some(&[])))
        }
        "split" => {
            let frame = cx.need_time(s, "time")?;
            let id = match cx.args.maybe_id("scene") {
                Some(id) => id,
                None => s.scene_at(frame).map(|x| x.id).ok_or_else(|| format!("No scene lies at {} s. Use scene_list to see the scenes.", clock.seconds(frame)))?,
            };
            let new = d.run(Command::SplitScene { id, frame })?.first();
            if let Some(name) = text("name") {
                d.run(Command::UpdateScene { id: new, patch: ScenePatch { name: Some(name), ..Default::default() } })?;
            }
            ("Cut scene", after(&d, s.id, Some(&[id, new])))
        }
        "join" => {
            let id = cx.args.id("scene")?;
            d.run(Command::JoinScenes { first: id })?;
            ("Join scenes", after(&d, s.id, Some(&[id])))
        }
        "set" => {
            let mut scenes = vec![];
            for x in cx.args.list("scenes") {
                let time = |k: &str| x.get(k).map(|v| clock.frames(v)).transpose()?.ok_or_else(|| format!("Every scene needs '{k}'."));
                let (start, end) = (time("start")?, time("end")?);
                let word = |k: &str| x.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
                let id = |k: &str| x.get(k).and_then(Value::as_u64).filter(|n| *n > 0);
                scenes.push(Scene { id: id("id").unwrap_or(0), name: word("name"), start, duration: end - start, chapter: id("chapter"), note: word("note") });
            }
            let chapters: Vec<Chapter> = cx.args.read("chapters")?.unwrap_or_default();
            d.run(Command::SetScenes { sequence: s.id, chapters, scenes })?;
            ("Set scenes", after(&d, s.id, None))
        }
        "propose" => {
            if !s.scenes.is_empty() {
                return Err(format!("This film has {} scenes already. Change them with the other actions, or remove them first with set and an empty list.", s.scenes.len()).into());
            }
            let plan = vv_core::ops::propose_scenes(&p, s.id);
            if plan.is_empty() {
                return Err("There is nothing to read scenes from: the film has no clips on a picture track and no marker with a length.".into());
            }
            for c in plan {
                d.run(c)?;
            }
            ("Propose scenes", after(&d, s.id, None))
        }
        other => return Err(format!("'{other}' is not an action. Use add, update, remove, split, join, set, propose or move_papers.").into()),
    };
    cx.finish(label, d, shown)
}
