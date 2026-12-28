//! Tools about tools: finding the ones that are not listed, running one by name, and several edits as one step.

use crate::{Cx, Draft, Kind, Out, PERSON_ONLY, ToolDef, said};
use parking_lot::Mutex;
use serde_json::{Map, Value, json};
use std::sync::Arc;
use vv_core::{Command, Project};

/// Edits that only change the timeline through a draft, so that several of them can become one step.
const BATCH_OK: &[&str] = &[
    "clip_add", "clip_remove", "clip_move", "clip_split", "clip_trim", "clip_slip", "clip_update", "clip_speed", "clip_group", "clip_copy_look", "timeline_range", "marker_edit", "track_edit", "apply_commands", "scene_edit", "paper_edit", "scene_lay",
    "chapter_edit", "effect_add", "effect_update", "param_set", "animate", "mask_edit", "transition_add", "transition_update", "title_add", "title_text", "title_redraw", "chart_make", "look_apply", "motion_apply", "graph_set", "sound_level",
    "sound_effect_add", "music_make", "captions_edit", "note_edit", "media_update", "bin_edit", "sequence_update", "project_update",
];

/// The film as the calls of a batch left it so far, with the commands that led there.
pub(crate) struct Batch {
    pub revision: u64,
    state: Mutex<(Arc<Project>, Vec<Command>, Vec<String>)>,
}

impl Batch {
    fn new(project: Arc<Project>, revision: u64) -> Batch {
        Batch { revision, state: Mutex::new((project, vec![], vec![])) }
    }

    pub fn project(&self) -> Arc<Project> {
        self.state.lock().0.clone()
    }

    /// Takes the work of one call.
    pub fn take(&self, label: &str, d: Draft) {
        let (project, commands) = d.into_parts();
        let mut state = self.state.lock();
        if !commands.is_empty() {
            state.0 = project;
            state.1.extend(commands);
            state.2.push(label.to_string());
        }
    }
}

pub fn list() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "tool_find",
            title: "Find tools",
            about: "This server has more tools than it lists at first. Without arguments: the groups and their tools. With group, query or names: those tools with their arguments, ready for tool_run. open: true adds a group to your own list, for clients that follow list changes.",
            kind: Kind::Read,
            args: &[("group?", "text", ""), ("query?", "text", "Part of a name or of what a tool does."), ("names?", "texts", ""), ("open?", "flag", "")],
            run: tool_find,
        },
        ToolDef {
            name: "tool_run",
            title: "Run a tool by name",
            about: "Runs any tool of this server by name, listed or not, with the rules and the answer of a direct call. tool_find shows the tools and their arguments.",
            kind: Kind::Work,
            args: &[("name", "text", ""), ("arguments?", "map", "")],
            run: |cx| {
                let name = cx.args.need_text("name")?;
                if ["tool_run", "batch"].contains(&name) && cx.batch.is_some() {
                    return Err("Run this on its own.".into());
                }
                if name == "tool_run" {
                    return Err("Give the name of the tool to run.".into());
                }
                Ok(cx.app.run(cx.who, name, cx.args.get("arguments").unwrap_or(&json!({})), cx.call, None))
            },
        },
        ToolDef {
            name: "batch",
            title: "Several edits as one step",
            about: "Runs a list of edits of the timeline: all happen or none, and one undo takes all back. as names the result of a call for later ones: \"${cut.clips.0.id}\" is the id of the first clip made by the call named cut. Not for files, exports or paid work.",
            kind: Kind::Work,
            args: &[
                ("calls", r#"[{"type":"object","properties":{"tool":{"type":"string"},"args":{"type":"object"},"as":{"type":"string"}},"required":["tool"]}]"#, "In order."),
                ("label?", "text", "The name of the undo step."),
            ],
            run: batch,
        },
    ]
}

fn tool_find(cx: &Cx) -> Out {
    let all = super::all();
    let mine = |t: &&ToolDef| !PERSON_ONLY.contains(&t.name) || cx.who == crate::PERSON;
    let listed: Vec<String> = cx.app.tools_for(cx.who).into_iter().map(|t| t.name).collect();
    let group = cx.args.text("group").map(str::to_lowercase);
    let (query, names) = (cx.args.text("query").map(str::to_lowercase), cx.args.texts("names"));
    if let Some(g) = &group
        && !super::GROUPS.iter().any(|(name, _)| name == g)
    {
        return Err(format!("There is no group '{g}'. The groups are: {}.", super::GROUPS.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ")).into());
    }
    if group.is_none() && query.is_none() && names.is_empty() {
        let groups: Vec<Value> = super::GROUPS
            .iter()
            .map(|(g, about)| {
                let tools: Vec<&str> = all.iter().filter(mine).filter(|t| super::group_of(t.name) == *g).map(|t| t.name).collect();
                json!({ "group": g, "about": about, "tools": tools })
            })
            .collect();
        return said(json!({ "groups": groups, "listed": listed.len(), "of": all.iter().filter(mine).count(), "next": "Call tool_find with a group, a query or names to see what the tools do and their arguments. Run any of them with tool_run." }));
    }
    let found: Vec<&ToolDef> = all
        .iter()
        .filter(mine)
        .filter(|t| group.as_deref().is_none_or(|g| super::group_of(t.name) == g))
        .filter(|t| query.as_deref().is_none_or(|q| t.name.contains(q) || t.title.to_lowercase().contains(q) || t.about.to_lowercase().contains(q)))
        .filter(|t| names.is_empty() || names.iter().any(|n| n == t.name))
        .collect();
    let mut v = json!({
        "tools": found.iter().map(|t| { let d = t.describe(); json!({ "name": d.name, "group": super::group_of(t.name), "about": d.description, "arguments": d.input_schema, "listed": listed.contains(&d.name) }) }).collect::<Vec<_>>(),
    });
    if found.is_empty() {
        v["next"] = "Nothing matched. Call tool_find without arguments to see the groups.".into();
    }
    if cx.args.is("open") {
        let Some(g) = group.as_deref().and_then(|g| super::GROUPS.iter().find(|(name, _)| *name == g)) else { return Err("Name a group to open.".into()) };
        v["opened"] = g.0.into();
        v["list_changed"] = cx.app.open_group(cx.who, g.0).into();
        v["next"] = "A client that follows list changes now lists these tools. In every client they run with tool_run.".into();
    }
    said(v)
}

fn batch(cx: &Cx) -> Out {
    let calls = cx.args.list("calls");
    if calls.is_empty() {
        return Err("Give at least one call.".into());
    }
    if cx.batch.is_some() {
        return Err("A batch cannot hold a batch.".into());
    }
    let s = cx.session();
    let (project, revision) = cx.now();
    cx.known(revision)?;
    let b = Batch::new(project.clone(), revision);
    let mut known = Map::new();
    let mut results = vec![];
    for (i, c) in calls.iter().enumerate() {
        let tool = c["tool"].as_str().unwrap_or("");
        if !BATCH_OK.contains(&tool) {
            return Err(format!("Call {} ({tool}) cannot be part of a batch, so nothing was changed. A batch takes edits of the timeline: {}. Run other tools on their own.", i + 1, BATCH_OK.join(", ")).into());
        }
        let mut args = fill(c.get("args").unwrap_or(&json!({})), &known).map_err(|e| format!("Call {} ({tool}): {e}. Nothing was changed.", i + 1))?;
        if let Some(o) = args.as_object_mut() {
            o.remove("dry_run");
            o.remove("revision");
        }
        let r = cx.app.run(cx.who, tool, &args, cx.call, Some(&b));
        if r.is_error {
            let why = r.content.iter().find_map(|c| if let vv_mcp::Content::Text(t) = c { Some(t.as_str()) } else { None }).unwrap_or("");
            return Err(format!("Call {} ({tool}) failed, so nothing was changed: {why}", i + 1).into());
        }
        let v = r.structured.unwrap_or(Value::Null);
        if let Some(name) = c["as"].as_str() {
            known.insert(name.into(), v.clone());
        }
        results.push(json!({ "tool": tool, "result": v }));
    }
    let (after, commands, labels) = b.state.into_inner();
    let label = match (cx.args.text("label"), labels.as_slice()) {
        (Some(l), _) => l.chars().take(80).collect(),
        (None, [one]) => one.clone(),
        (None, [first, rest @ ..]) => format!("{first} and {} more", rest.len()),
        (None, []) => "Batch".into(),
    };
    let dry = cx.args.is("dry_run");
    if dry {
        cx.trial(&commands)?;
    } else if !commands.is_empty() {
        cx.still_wanted()?;
        cx.apply(&label, commands, revision)?;
    }
    let shorter = once(&mut results);
    let mut v = json!({ "results": results, "label": label, "revision": s.revision() });
    if shorter {
        v["next"] = "A clip that several calls changed stands in full at the last of them, and by its id before.".into();
    }
    if dry {
        v["dry_run"] = true.into();
        crate::changes::would_change(&mut v, &project, &after);
    } else {
        v["undo"] = "One undo takes all of it back.".into();
    }
    said(v)
}

/// Leaves each clip in full only at the last call that lists it. Says whether anything was left out.
fn once(results: &mut [Value]) -> bool {
    let mut seen = std::collections::HashSet::new();
    let mut shorter = false;
    for r in results.iter_mut().rev() {
        let Some(clips) = r["result"].get_mut("clips").and_then(Value::as_array_mut) else { continue };
        let mut here = vec![];
        for c in clips.iter_mut() {
            let Some(id) = c["id"].as_u64() else { continue };
            here.push(id);
            if seen.contains(&id) && c.as_object().is_some_and(|c| c.len() > 1) {
                *c = json!({ "id": id });
                shorter = true;
            }
        }
        seen.extend(here);
    }
    shorter
}

/// Puts known values in place of `${name.path.0}`. A text that is only a reference takes the type of its value.
pub fn fill(v: &Value, known: &Map<String, Value>) -> Result<Value, String> {
    Ok(match v {
        Value::String(s) => {
            if let Some(key) = s.strip_prefix("${").and_then(|r| r.strip_suffix('}')).filter(|k| !k.contains('}')) {
                return look(key, known).cloned();
            }
            let mut out = String::new();
            let mut rest = s.as_str();
            while let Some(i) = rest.find("${") {
                let j = rest[i..].find('}').ok_or("a reference is not closed")?;
                out.push_str(&rest[..i]);
                match look(&rest[i + 2..i + j], known)? {
                    Value::String(t) => out.push_str(t),
                    other => out.push_str(&other.to_string()),
                }
                rest = &rest[i + j + 1..];
            }
            out.push_str(rest);
            out.into()
        }
        Value::Array(a) => a.iter().map(|x| fill(x, known)).collect::<Result<Vec<_>, _>>()?.into(),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| Ok((k.clone(), fill(x, known)?))).collect::<Result<_, String>>()?),
        v => v.clone(),
    })
}

fn look<'a>(key: &str, known: &'a Map<String, Value>) -> Result<&'a Value, String> {
    let mut parts = key.split('.');
    let first = parts.next().unwrap_or("");
    let mut v = known.get(first).ok_or_else(|| format!("nothing is called '{first}'"))?;
    for p in parts {
        v = p.parse::<usize>().ok().and_then(|i| v.get(i)).or_else(|| v.get(p)).ok_or_else(|| format!("'{key}' has no value"))?;
    }
    Ok(v)
}
