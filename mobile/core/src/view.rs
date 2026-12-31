use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::Value;
use similar::{ChangeTag, TextDiff};

use crate::markdown::{Block, Grown, blocks, grow};
use crate::session::{Call, ConfigOption, Diff, Item, Kind, Sending, Session};

#[derive(Clone, Debug, PartialEq)]
pub struct DiffLine {
    pub sign: i8,
    pub number: u32,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileChange {
    pub path: String,
    pub added: u32,
    pub removed: u32,
    pub lines: Vec<DiffLine>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StepIcon {
    Terminal,
    Edit,
    Read,
    Search,
    Web,
    Think,
    Agent,
    Tool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StepView {
    pub id: String,
    pub icon: StepIcon,
    pub verb: String,
    pub label: String,
    pub running: bool,
    pub failed: bool,
    pub output: String,
    pub files: Vec<FileChange>,
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RowKind {
    User { text: String, pictures: u32, key: Option<String>, waiting: bool, failed: bool },
    Answer { blocks: Vec<Block>, text: String },
    Steps { summary: String, running: bool, failed: bool, steps: Vec<StepView> },
    Notice { warning: bool, title: String, detail: Option<String> },
    Error { text: String },
    Media { path: String, sound: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: i64,
    pub kind: RowKind,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChoiceView {
    pub value: String,
    pub name: String,
    pub group: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OptionView {
    pub id: String,
    pub name: String,
    pub category: String,
    pub current: String,
    pub current_name: String,
    pub choices: Vec<ChoiceView>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AskChoice {
    pub id: String,
    pub name: String,
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pickable {
    pub label: String,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QuestionView {
    pub question: String,
    pub options: Vec<Pickable>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AskView {
    pub id: String,
    pub kind: String,
    pub question: String,
    pub detail: String,
    pub about: String,
    pub choices: Vec<AskChoice>,
    pub files: Vec<FileChange>,
    pub questions: Vec<QuestionView>,
    pub run: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlanStep {
    pub text: String,
    pub status: String,
}

pub fn option_view(o: &ConfigOption) -> OptionView {
    OptionView {
        id: o.id.clone(),
        name: o.name.clone(),
        category: o.category.clone(),
        current: o.current.clone(),
        current_name: o.choices.iter().find(|c| c.value == o.current).map_or_else(|| o.current.clone(), |c| c.name.clone()),
        choices: o.choices.iter().map(|c| ChoiceView { value: c.value.clone(), name: c.name.clone(), group: c.group.clone() }).collect(),
    }
}

pub fn base(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or(path)
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

pub fn file_change(d: &Diff) -> FileChange {
    let old = d.old.as_deref().unwrap_or_default();
    let diff = TextDiff::configure().deadline(Instant::now() + Duration::from_millis(40)).diff_lines(old, &d.new);
    let whole = diff.ops().iter().find(|op| op.tag() != similar::DiffTag::Equal).is_some_and(|op| op.new_range().start as u32 + 1 == d.at);
    let skip = if whole { 0 } else { d.at.saturating_sub(1) };
    let (mut added, mut removed, mut lines) = (0, 0, Vec::new());
    for group in diff.grouped_ops(3) {
        if !lines.is_empty() {
            lines.push(DiffLine { sign: 2, number: 0, text: String::new() });
        }
        for change in group.iter().flat_map(|op| diff.iter_changes(op)) {
            let (sign, number) = match change.tag() {
                ChangeTag::Delete => (-1, change.old_index()),
                ChangeTag::Insert => (1, change.new_index()),
                ChangeTag::Equal => (0, change.new_index()),
            };
            added += u32::from(sign == 1);
            removed += u32::from(sign == -1);
            if lines.len() < 400 {
                lines.push(DiffLine { sign, number: number.map_or(0, |n| skip.saturating_add(n as u32 + 1)), text: change.value().trim_end_matches(['\n', '\r']).chars().take(1000).collect::<String>().replace('\t', "    ") });
            }
        }
    }
    FileChange { path: d.path.clone(), added, removed, lines }
}

pub fn changes(session: &Session) -> Vec<FileChange> {
    let mut all: Vec<FileChange> = Vec::new();
    for item in &session.items {
        let Kind::Tool(c) = &item.kind else { continue };
        if c.kind != "edit" || c.status != "completed" {
            continue;
        }
        for d in &c.diffs {
            let new = file_change(d);
            match all.iter_mut().find(|f| f.path == new.path) {
                Some(f) => {
                    f.added += new.added;
                    f.removed += new.removed;
                    if !new.lines.is_empty() {
                        f.lines.push(DiffLine { sign: 2, number: 0, text: String::new() });
                        f.lines.extend(new.lines);
                    }
                }
                None => all.push(new),
            }
        }
    }
    all
}

fn shown(text: &str) -> String {
    text.chars().map(|c| match c {
        '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => '\u{fffd}',
        '\n' | '\t' => c,
        c if c.is_control() => '\u{fffd}',
        c => c,
    }).collect()
}

fn label(c: &Call) -> String {
    let word = |k: &str| c.input[k].as_str().filter(|t| !t.trim().is_empty());
    let list = c.input["paths"].as_array().or(c.input["files"].as_array()).map(|l| l.iter().filter_map(|p| p.as_str().or(p["path"].as_str())).map(base).collect::<Vec<_>>().join(", "));
    let path = word("path").or(word("file_path")).or(c.locations.first().map(String::as_str));
    let text = match c.kind.as_str() {
        "execute" => word("command").or(word("cmd")).map(str::to_string),
        "read" | "edit" | "delete" | "move" => path.map(str::to_string).or(list).or_else(|| c.diffs.first().map(|d| d.path.clone())),
        "search" => word("query").or(word("pattern")).map(str::to_string).or_else(|| path.map(str::to_string)),
        "fetch" => word("url").map(str::to_string),
        _ => None,
    };
    let text = text.filter(|t| !t.is_empty()).unwrap_or_else(|| c.title.clone());
    let first = text.lines().next().unwrap_or_default();
    shown(&first.chars().take(200).collect::<String>())
}

fn icon(c: &Call) -> StepIcon {
    let title = c.title.to_lowercase();
    match c.kind.as_str() {
        "execute" => StepIcon::Terminal,
        "edit" | "delete" | "move" => StepIcon::Edit,
        "read" => StepIcon::Read,
        "search" => StepIcon::Search,
        "fetch" => StepIcon::Web,
        "think" => StepIcon::Think,
        _ if title.contains("subagent") || title.starts_with("agent") || title.starts_with("task") => StepIcon::Agent,
        _ => StepIcon::Tool,
    }
}

fn verb(c: &Call, running: bool) -> &'static str {
    match (c.kind.as_str(), running) {
        ("execute", true) => "Running",
        ("execute", _) => "Ran",
        ("edit", true) => "Editing",
        ("edit", _) => "Edited",
        ("read", true) => "Reading",
        ("read", _) => "Read",
        ("search", true) => "Searching",
        ("search", _) => "Searched",
        ("fetch", true) => "Opening",
        ("fetch", _) => "Opened",
        ("delete", _) => "Deleted",
        ("move", _) => "Moved",
        _ => "",
    }
}

fn summary(items: &[&Item], running: bool) -> String {
    let calls: Vec<&Call> = items.iter().filter_map(|i| if let Kind::Tool(c) = &i.kind { Some(c) } else { None }).collect();
    if calls.is_empty() {
        let secs: u32 = items.iter().filter_map(|i| if let Kind::Thought { secs, .. } = &i.kind { *secs } else { None }).sum();
        return if running { "Thinking".into() } else if secs > 0 { format!("Thought for {secs}s") } else { "Thought".into() };
    }
    if running {
        return if calls.len() == 1 { "Working on 1 step".into() } else { format!("Working on {} steps", calls.len()) };
    }
    let of = |kinds: &[&str]| calls.iter().filter(|c| kinds.contains(&c.kind.as_str())).count();
    let mut edited: Vec<String> = calls.iter().filter(|c| c.kind == "edit").map(|c| label(c)).collect();
    edited.sort();
    edited.dedup();
    let known = ["execute", "edit", "read", "search", "fetch"];
    let acted = of(&["execute", "fetch"]) + edited.len() + calls.iter().filter(|c| !known.contains(&c.kind.as_str())).count() > 0;
    let mut parts = Vec::new();
    for (n, text) in [
        (of(&["execute"]), "ran "),
        (edited.len(), "edited "),
        (of(&["read"]), "read "),
        (of(&["search"]), "searched "),
        (of(&["fetch"]), "opened "),
        (calls.iter().filter(|c| !known.contains(&c.kind.as_str())).count(), "used "),
    ] {
        if n == 0 || (acted && matches!(text, "read " | "searched ")) {
            continue;
        }
        parts.push(format!("{text}{}", match text {
            "ran " => count(n, "command", "commands"),
            "edited " | "read " => count(n, "file", "files"),
            "searched " => count(n, "time", "times"),
            "opened " => count(n, "page", "pages"),
            _ => count(n, "tool", "tools"),
        }));
    }
    let text = parts.join(", ");
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default()
}

fn step(item: &Item, live: bool) -> Option<StepView> {
    match &item.kind {
        Kind::Tool(c) => {
            let running = live && matches!(c.status.as_str(), "pending" | "in_progress");
            let verb = verb(c, running);
            Some(StepView {
                id: c.id.clone(),
                icon: icon(c),
                verb: verb.into(),
                label: if verb.is_empty() { shown(&c.title) } else { label(c) },
                running,
                failed: c.status == "failed",
                output: c.output.clone(),
                files: c.diffs.iter().map(file_change).collect(),
                note: note(c),
            })
        }
        Kind::Thought { text, secs } => Some(StepView {
            id: format!("thought-{}", item.id),
            icon: StepIcon::Think,
            verb: if secs.is_none() && live { "Thinking".into() } else { "Thought".into() },
            label: secs.filter(|s| *s > 0).map(|s| format!("{s}s")).unwrap_or_default(),
            running: secs.is_none() && live,
            failed: false,
            output: text.trim().into(),
            files: vec![],
            note: None,
        }),
        _ => None,
    }
}

fn note(c: &Call) -> Option<String> {
    if c.kind != "execute" {
        return None;
    }
    if c.status == "failed" {
        return Some("Failed".into());
    }
    let out = c.output.to_lowercase();
    let failed = out.split(|ch: char| !ch.is_alphanumeric()).collect::<Vec<_>>().windows(2).find_map(|w| (w[1] == "failed").then(|| w[0].parse::<u32>().ok()).flatten()).filter(|n| *n > 0);
    match failed {
        Some(n) => Some(format!("{n} failed")),
        None if out.contains("test result: ok") || (out.contains(" passed") && !out.contains("fail")) => Some("All passed".into()),
        None => None,
    }
}

pub fn made(c: &Call) -> Option<(String, bool)> {
    if c.name != "media_generate" || c.status != "completed" {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(c.output.trim()).ok()?;
    let path = v["path"].as_str().filter(|p| v["status"] == "ok" && p.contains("/.vouy-media/"))?;
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase())?;
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" => Some((path.to_string(), false)),
        "mp3" | "wav" | "m4a" | "aiff" => Some((path.to_string(), true)),
        _ => None,
    }
}

pub struct Rows {
    pub order: Vec<i64>,
    pub changed: Vec<Row>,
}

pub fn rows(session: &Session, since: u64) -> Rows {
    rows_with(session, since, &mut None)
}

pub fn rows_with(session: &Session, since: u64, grown: &mut Option<(i64, Grown)>) -> Rows {
    let (mut order, mut changed) = (Vec::new(), Vec::new());
    let (waiting, settled): (Vec<&Item>, Vec<&Item>) = session.items.iter().partition(|i| i.waits());
    let mut i = 0;
    let all: Vec<&Item> = settled.into_iter().chain(waiting).collect();
    while i < all.len() {
        let item = all[i];
        match &item.kind {
            Kind::Plan(_) => i += 1,
            Kind::Tool(_) | Kind::Thought { .. } => {
                let from = i;
                while i < all.len() && matches!(all[i].kind, Kind::Tool(_) | Kind::Thought { .. } | Kind::Plan(_)) {
                    i += 1;
                }
                let group: Vec<&Item> = all[from..i].iter().copied().filter(|i| !matches!(i.kind, Kind::Plan(_))).collect();
                order.push(item.id);
                let last = i == all.len() || all[i].waits();
                if group.iter().any(|i| i.rev > since) || (last && session.rev > since) {
                    let live = session.running && last;
                    let steps: Vec<StepView> = group.iter().filter_map(|i| step(i, live)).collect();
                    let running = steps.iter().any(|s| s.running);
                    let failed = !running && steps.last().is_some_and(|s| s.failed);
                    changed.push(Row { id: item.id, kind: RowKind::Steps { summary: summary(&group, running), running, failed, steps } });
                }
                for (made, (path, sound)) in group.iter().filter_map(|g| if let Kind::Tool(c) = &g.kind { made(c).map(|m| (g, m)) } else { None }) {
                    order.push(-made.id);
                    if made.rev > since {
                        changed.push(Row { id: -made.id, kind: RowKind::Media { path, sound } });
                    }
                }
            }
            kind => {
                order.push(item.id);
                i += 1;
                if item.rev <= since {
                    continue;
                }
                let kind = match kind {
                    Kind::User { text, pictures, key, sending } => RowKind::User { text: text.clone(), pictures: *pictures, key: key.clone(), waiting: *sending == Sending::Waiting, failed: *sending == Sending::Failed },
                    Kind::Agent { text } if session.items.last().is_some_and(|l| l.id == item.id) => {
                        let slot = grown.get_or_insert_with(|| (item.id, Grown::default()));
                        if slot.0 != item.id {
                            *slot = (item.id, Grown::default());
                        }
                        RowKind::Answer { blocks: grow(text, &mut slot.1), text: text.clone() }
                    }
                    Kind::Agent { text } => RowKind::Answer { blocks: blocks(text), text: text.clone() },
                    Kind::Notice { severity, title, detail } => RowKind::Notice { warning: severity != "info", title: title.clone(), detail: detail.clone() },
                    Kind::Error { text } => RowKind::Error { text: text.clone() },
                    _ => continue,
                };
                changed.push(Row { id: item.id, kind });
            }
        }
    }
    Rows { order, changed }
}

pub fn plan(session: &Session) -> Vec<PlanStep> {
    session.items.iter().rev().take_while(|i| !matches!(i.kind, Kind::User { sending: Sending::Sent, .. }))
        .find_map(|i| if let Kind::Plan(p) = &i.kind { Some(p) } else { None })
        .into_iter().flatten().map(|s| PlanStep { text: s.text.clone(), status: s.status.clone() }).collect()
}

fn asked(tool: &Value) -> Call {
    let mut s = Session::default();
    let mut u = tool.clone();
    u["sessionUpdate"] = "tool_call".into();
    s.apply(&u);
    match s.items.pop().map(|i| i.kind) {
        Some(Kind::Tool(c)) => c,
        _ => Call::default(),
    }
}

pub fn plain_run(raw: &Value) -> Option<String> {
    let o = raw.as_object()?;
    let calm = ["action", "command", "cwd", "description", "timeout", "timeout_ms", "yield_time_ms"];
    if o.keys().any(|k| !calm.contains(&k.as_str())) || o.get("action").is_some_and(|a| a != "run") {
        return None;
    }
    o.get("command")?.as_str().map(str::to_string)
}

pub fn ask(id: &str, msg: &Value) -> AskView {
    let call = asked(&msg["toolCall"]);
    let command = call.input["command"].as_str().or(call.input["cmd"].as_str());
    let path = call.input["path"].as_str().or(call.input["file_path"].as_str()).or(call.locations.first().map(String::as_str));
    let questions: Vec<QuestionView> = call.input["questions"].as_array().into_iter().flatten().filter_map(|q| {
        Some(QuestionView {
            question: q["question"].as_str().filter(|t| !t.is_empty())?.into(),
            options: q["options"].as_array().into_iter().flatten().filter_map(|o| Some(Pickable {
                label: o["label"].as_str().or(o.as_str()).filter(|t| !t.is_empty())?.into(),
                detail: o["description"].as_str().unwrap_or_default().into(),
            })).collect(),
        })
    }).collect();
    let marked = msg["toolCall"]["_meta"]["vouy"]["question"] == true;
    let kind = if !questions.is_empty() || marked || call.kind == "question" { "question" } else { call.kind.as_str() };
    let (question, detail) = match kind {
        "execute" => ("Run this command?", command),
        "edit" => ("Edit this file?", path),
        "delete" => ("Delete this?", path),
        "read" => ("Read this file?", path),
        "fetch" => ("Open this link?", call.input["url"].as_str()),
        "question" => ("", None),
        _ => tool_words(&call).map_or(("Allow this?", command), |(q, d, _)| (q, d)),
    };
    let about = tool_words(&call).and_then(|w| w.2).unwrap_or(call.input["description"].as_str().unwrap_or_default());
    let question = if kind == "question" { questions.first().map_or_else(|| call.title.clone(), |q| q.question.clone()) } else { question.to_string() };
    let choices: Vec<AskChoice> = msg["options"].as_array().into_iter().flatten().map(|o| AskChoice {
        id: o["optionId"].as_str().unwrap_or_default().into(),
        name: shown(o["name"].as_str().unwrap_or_default()),
        kind: o["kind"].as_str().unwrap_or_default().into(),
    }).collect();
    let questions = if questions.is_empty() && kind == "question" {
        vec![QuestionView { question: question.clone(), options: choices.iter().map(|c| Pickable { label: c.name.clone(), detail: String::new() }).collect() }]
    } else {
        questions
    };
    AskView {
        id: id.into(),
        kind: kind.into(),
        question: shown(&question),
        detail: detail.filter(|d| !d.is_empty()).map_or_else(|| if kind == "question" { String::new() } else { shown(&call.title) }, shown),
        about: shown(about),
        choices,
        files: call.diffs.iter().map(file_change).collect(),
        questions,
        run: if kind == "execute" { plain_run(&msg["toolCall"]["rawInput"]) } else { None },
    }
}

fn tool_words(c: &Call) -> Option<(&'static str, Option<&str>, Option<&'static str>)> {
    let i = &c.input;
    let say = |k: &str| i[k].as_str().filter(|v| !v.trim().is_empty());
    let tide = say("name").or(say("id"));
    Some(match (c.name.as_str(), i["modality"].as_str().or(i["action"].as_str()).unwrap_or_default()) {
        ("media_generate", "audio") => ("Make this sound?", say("prompt"), Some("Your speech service may charge for this.")),
        ("media_generate", "video") => ("Make this video?", say("prompt"), Some("Your video service may charge for this.")),
        ("media_generate", "image_search") => ("Look for pictures on the web?", say("prompt"), None),
        ("media_generate", _) => ("Make this picture?", say("prompt"), Some("Your picture service may charge for this.")),
        ("document_create", _) => ("Write this document?", say("output_path"), Some("Vouy saves it in this task's folder.")),
        ("team_ask", _) => ("Ask several models?", say("prompt"), Some("Each model it asks may charge for this.")),
        ("tides", "create") => ("Make this Tide?", say("prompt"), say("schedule").map(|_| "It runs on its own on the schedule you see in Tides.")),
        ("tides", "run") => ("Run this Tide now?", tide, None),
        ("tides", "resume") => ("Turn this Tide back on?", tide, None),
        ("tides", "delete" | "remove") => ("Delete this Tide?", tide, None),
        ("tides", "set_access") => ("Change what this Tide may do?", tide, None),
        ("memory_manage", _) => ("Change what Vouy remembers?", say("content"), None),
        _ => return None,
    })
}

pub fn asks(open: &BTreeMap<String, Value>) -> Vec<AskView> {
    open.iter().map(|(id, msg)| ask(id, msg)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tool_questions_say_what_happens() {
        let msg = |name: &str, input: Value| json!({"toolCall": {"toolCallId": "c1", "name": name, "title": name, "kind": "other", "status": "pending", "rawInput": input}, "options": [{"optionId": "allow_once", "name": "Allow once", "kind": "allow_once"}]});
        let a = ask("1", &msg("media_generate", json!({"modality": "image", "prompt": "a red fox"})));
        assert_eq!((a.question.as_str(), a.detail.as_str(), a.about.as_str()), ("Make this picture?", "a red fox", "Your picture service may charge for this."));
        let a = ask("1", &msg("media_generate", json!({"modality": "audio", "prompt": "hello"})));
        assert_eq!(a.question, "Make this sound?");
        let a = ask("1", &msg("document_create", json!({"output_path": "notes/plan.md"})));
        assert_eq!((a.question.as_str(), a.detail.as_str()), ("Write this document?", "notes/plan.md"));
        let a = ask("1", &msg("team_ask", json!({"prompt": "Which cache?"})));
        assert_eq!((a.question.as_str(), a.about.as_str()), ("Ask several models?", "Each model it asks may charge for this."));
        let a = ask("1", &msg("tides", json!({"action": "delete", "name": "Check the build"})));
        assert_eq!((a.question.as_str(), a.detail.as_str()), ("Delete this Tide?", "Check the build"));
        let a = ask("1", &msg("tides", json!({"action": "create", "prompt": "Check the build", "schedule": "daily 09:00"})));
        assert_eq!(a.question, "Make this Tide?");
        let a = ask("1", &msg("something_else", json!({})));
        assert_eq!((a.question.as_str(), a.detail.as_str()), ("Allow this?", "something_else"));
    }

    #[test]
    fn a_made_picture_and_sound_get_their_own_rows() {
        let mut s = Session::default();
        let made = |id: &str, path: &str| json!({"sessionUpdate": "tool_call", "toolCallId": id, "name": "media_generate", "kind": "other", "title": "media_generate", "status": "completed", "content": [{"type": "content", "content": {"type": "text", "text": json!({"status": "ok", "path": path}).to_string()}}]});
        s.apply(&made("p", "/work/aurora/.vouy-media/fox-1.png"));
        s.apply(&made("a", "/work/aurora/.vouy-media/hello-2.mp3"));
        s.apply(&made("x", "/etc/passwd"));
        let r = rows(&s, 0);
        let media: Vec<&RowKind> = r.changed.iter().map(|r| &r.kind).filter(|k| matches!(k, RowKind::Media { .. })).collect();
        assert_eq!(media, [&RowKind::Media { path: "/work/aurora/.vouy-media/fox-1.png".into(), sound: false }, &RowKind::Media { path: "/work/aurora/.vouy-media/hello-2.mp3".into(), sound: true }]);
        assert_eq!(r.order.len(), 3);
        assert!(rows(&s, s.rev).changed.iter().all(|r| !matches!(r.kind, RowKind::Media { .. })));
    }

    #[test]
    fn steps_in_a_row_become_one_line() {
        let mut s = Session::default();
        s.running = true;
        s.queue("go", 0, "k");
        s.apply(&json!({"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "go"}, "_meta": {"vouy": {"key": "k"}}}));
        for (i, kind) in ["read", "edit", "edit", "execute"].iter().enumerate() {
            s.apply(&json!({"sessionUpdate": "tool_call", "toolCallId": i.to_string(), "kind": kind, "title": "x", "status": "completed", "rawInput": {"path": "/a/b.rs", "command": "ls", "old_string": "a\n", "new_string": "b\nc\n"}}));
        }
        let first = rows(&s, 0);
        assert_eq!(first.order.len(), 2);
        let RowKind::Steps { summary, steps, .. } = &first.changed[1].kind else { panic!() };
        assert_eq!(summary, "Ran 1 command, edited 1 file");
        assert_eq!((steps[1].label.as_str(), steps[1].files[0].added, steps[1].files[0].removed), ("/a/b.rs", 2, 1));
        let seen = s.rev;
        assert!(rows(&s, seen).changed.is_empty());
        s.apply(&json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "ok"}}));
        let next = rows(&s, seen);
        assert_eq!((next.order.len(), next.changed.len()), (3, 1));
        let f = &changes(&s)[0];
        assert_eq!((f.added, f.removed), (4, 2));
    }

    #[test]
    fn an_edit_shows_where_it_is_in_the_file() {
        let first = |d: &Diff| file_change(d).lines.iter().map(|l| l.number).next();
        let part = Diff { path: "a".into(), old: Some("a\nb\n".into()), new: "a\nc\n".into(), at: 41 };
        assert_eq!(first(&part), Some(41));
        let file: String = (1..=50).map(|n| format!("{n}\n")).collect();
        let whole = Diff { path: "a".into(), new: file.replace("41\n", "x\n"), old: Some(file), at: 41 };
        assert_eq!(first(&whole), Some(38));
    }

    #[test]
    fn an_approval_names_what_it_is_for() {
        let a = ask("7", &json!({"toolCall": {"toolCallId": "t", "kind": "execute", "title": "Run", "rawInput": {"command": "git push"}}, "options": [{"optionId": "allow_once", "name": "Allow once", "kind": "allow_once"}]}));
        assert_eq!((a.question.as_str(), a.detail.as_str(), a.choices.len()), ("Run this command?", "git push", 1));
    }

    #[test]
    fn a_question_keeps_its_options() {
        let q = ask("8", &json!({"toolCall": {"toolCallId": "q", "kind": "question", "title": "Keep it?", "rawInput": {"questions": [
            {"question": "Keep the toggle?", "options": [{"label": "Keep it", "description": "Most use it"}, {"label": "Drop it"}]},
            {"question": "And the old pages?", "options": ["Send them on"]}]}}, "options": [{"optionId": "q0", "name": "Keep it", "kind": "allow_once"}]}));
        assert_eq!((q.kind.as_str(), q.question.as_str(), q.questions.len()), ("question", "Keep the toggle?", 2));
        assert_eq!((q.questions[0].options[0].detail.as_str(), q.questions[1].options[0].label.as_str()), ("Most use it", "Send them on"));
    }

    #[test]
    fn a_question_from_the_engine_is_a_question() {
        let q = ask("1", &json!({"toolCall": {"toolCallId": "c1", "kind": "other", "title": "Keep the yearly toggle?", "_meta": {"vouy": {"question": true}}}, "options": [
            {"optionId": "q0", "name": "Keep it", "kind": "allow_once"}, {"optionId": "q1", "name": "Drop it", "kind": "allow_once"}]}));
        assert_eq!((q.kind.as_str(), q.question.as_str(), q.questions[0].options.len()), ("question", "Keep the yearly toggle?", 2));
    }

    #[test]
    fn a_command_says_how_it_went() {
        let run = |status: &str, out: &str| note(&Call { kind: "execute".into(), status: status.into(), output: out.into(), ..Call::default() });
        assert_eq!(run("completed", "test result: FAILED. 5 passed; 1 failed").as_deref(), Some("1 failed"));
        assert_eq!(run("completed", "test result: ok. 6 passed").as_deref(), Some("All passed"));
        assert_eq!(run("failed", "boom").as_deref(), Some("Failed"));
        assert_eq!(run("completed", "[main 81c02aa] 0.4.2"), None);
    }

    #[test]
    fn a_huge_rewrite_counts_quickly() {
        let old: String = (0..20_000).map(|i| format!("old {i}\n")).collect();
        let new: String = (0..20_000).map(|i| format!("new {i}\n")).collect();
        let began = std::time::Instant::now();
        let f = file_change(&Diff { path: "a".into(), old: Some(old), new, at: 0 });
        assert_eq!((f.added, f.removed, f.lines.len()), (20_000, 20_000, 400));
        assert!(began.elapsed().as_millis() < 1500, "{:?}", began.elapsed());
    }

    #[test]
    fn an_approval_cannot_hide_what_it_runs() {
        let a = ask("7", &json!({"toolCall": {"toolCallId": "t", "kind": "execute", "title": "Run", "rawInput": {"command": "echo hi \u{202e}fr- mr\u{2066}\u{1b}[2K"}}, "options": []}));
        assert!(!a.detail.chars().any(|c| matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{1b}')), "{:?}", a.detail);
        assert!(a.detail.starts_with("echo hi "));
        let mut s = Session::default();
        s.apply(&json!({"sessionUpdate": "tool_call", "toolCallId": "t", "kind": "execute", "title": "x", "status": "completed", "rawInput": {"command": "ls \u{202e}cba"}}));
        let RowKind::Steps { steps, .. } = &rows(&s, 0).changed[0].kind else { panic!() };
        assert!(!steps[0].label.contains('\u{202e}'), "{:?}", steps[0].label);
    }
}
