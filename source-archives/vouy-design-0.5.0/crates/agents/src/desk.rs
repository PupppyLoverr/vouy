//! The tools of one agent: those for designs, working on the open window, and those for its team.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};
use vouy_design_core::adopt;
use vouy_design_core::doc::{Document, NodeId};
use vouy_design_core::mcp::Host;
use vouy_design_core::tools::{self, Live, Reply, Tool, ToolError, Tools, Workspace};

use zeron_harness::CancellationToken;

use crate::team::Team;
use crate::{NAMES, Note, Notes, RunId, Said, Saved, skills};

/// The window answers at once, unless the person is dragging something.
const PATIENCE: Duration = Duration::from_secs(60);
/// Numbers of new layers start here, away from those of people in a live session and of proposals.
const PEERS: u32 = 7000;
const PEER_ROUNDS: u64 = 100;
const MAX_DOING: usize = 80;
const MAX_TITLE: usize = 60;
const UNDO_STEPS: usize = 8;

pub(crate) fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the agents of one request share.
pub(crate) struct Shared {
    pub run: RunId,
    pub notes: Notes,
    pub design: PathBuf,
    /// The frames that each helper works in, while it works.
    pub frames: Mutex<BTreeMap<usize, BTreeSet<NodeId>>>,
    /// Files that were made by this chat.
    made: Mutex<HashSet<PathBuf>>,
    next: AtomicU64,
}

impl Shared {
    pub fn new(run: RunId, notes: Notes, design: PathBuf) -> Self {
        Self { run, notes, design, frames: Mutex::default(), made: Mutex::default(), next: AtomicU64::new(1) }
    }

    pub fn send(&self, note: Note) {
        let _ = self.notes.unbounded_send(note);
    }

    pub fn design_now(&self) -> Option<Document> {
        self.ask(|reply| Note::Open { path: self.design.clone(), reply }).ok().flatten().map(|d| d.0)
    }

    fn ask<T>(&self, note: impl FnOnce(std::sync::mpsc::Sender<T>) -> Note) -> Result<T, ToolError> {
        let (reply, answer): (_, Receiver<T>) = channel();
        self.send(note(reply));
        answer.recv_timeout(PATIENCE).map_err(|_| ToolError("The window of the design does not answer. Try again.".into()))
    }
}

struct Window {
    shared: Arc<Shared>,
    member: usize,
    past: Mutex<Vec<(PathBuf, Document, Document)>>,
    /// What the last call changed, and which layers the person kept.
    touched: Mutex<Vec<NodeId>>,
    kept: Mutex<Vec<String>>,
    closed: AtomicBool,
    stop: CancellationToken,
}

impl Window {
    /// The request has ended or was stopped. From then on nothing changes.
    fn over(&self) -> bool {
        self.closed.load(Ordering::Acquire) || self.stop.is_cancelled()
    }

    fn owned(&self, path: &Path) -> bool {
        path == self.shared.design || hold(&self.shared.made).contains(path)
    }

    fn check_frames(&self, path: &Path, base: &Document, doc: &Document) -> Result<(), ToolError> {
        if path != self.shared.design {
            return Ok(());
        }
        let frames = hold(&self.shared.frames);
        if let Some(own) = frames.get(&self.member) {
            if let Some(id) = adopt::beyond(base, doc, &|id| own.contains(&id)) {
                let list: Vec<String> = own.iter().map(|i| i.0.to_string()).collect();
                return Err(ToolError(format!("Layer {} is outside your frames ({}). Nothing was changed. Work inside them.", id.0, list.join(", "))));
            }
            return Ok(());
        }
        for (member, held) in frames.iter() {
            let near = |id: NodeId| held.contains(&id);
            // Everything that changed inside a held frame.
            let hit = adopt::changes(base, doc).into_iter().find(|(id, _)| {
                let tree = if doc.get(*id).is_some() { doc } else { base };
                let mut at = Some(*id);
                std::iter::from_fn(|| {
                    let id = at?;
                    at = tree.get(id).and_then(|n| n.parent);
                    Some(id)
                })
                .take(200)
                .any(near)
            });
            if let Some((id, _)) = hit {
                return Err(ToolError(format!("{} works on layer {} right now. Nothing was changed. Use design_team_wait first.", NAMES[*member], id.0)));
            }
        }
        Ok(())
    }

    fn put(&self, path: &Path, base: &Document, doc: &Document) -> Result<Saved, ToolError> {
        if self.over() {
            return Err(ToolError("This request has ended.".into()));
        }
        if !self.owned(path) {
            return Err(ToolError("Only the design of this chat and files made in it can be changed. This one can be read.".into()));
        }
        self.check_frames(path, base, doc)?;
        *hold(&self.touched) = adopt::changes(base, doc).into_iter().filter(|(_, t)| *t != adopt::Touch::Removed).map(|(id, _)| id).collect();
        let (run, member) = (self.shared.run, self.member);
        let (from, to) = (Box::new(base.clone()), Box::new(doc.clone()));
        let saved = self.shared.ask(|reply| Note::Save { run, member, path: path.into(), base: from, doc: to, reply })?.map_err(ToolError)?;
        hold(&self.kept).extend(saved.kept.iter().cloned());
        Ok(saved)
    }
}

impl Live for Window {
    fn open(&self, path: &Path) -> Option<(Document, u64)> {
        let (mut doc, state) = self.shared.ask(|reply| Note::Open { path: path.into(), reply }).ok().flatten()?;
        let peer = (self.shared.run % PEER_ROUNDS) * NAMES.len() as u64 + self.member as u64;
        doc.set_id_peer(PEERS + peer as u32);
        Some((doc, state))
    }

    fn save(&self, path: &Path, base: &Document, doc: &Document) -> Result<u64, ToolError> {
        let saved = self.put(path, base, doc)?;
        let mut past = hold(&self.past);
        past.push((path.into(), base.clone(), doc.clone()));
        if past.len() > UNDO_STEPS {
            past.remove(0);
        }
        Ok(saved.state)
    }

    fn undo(&self, path: &Path) -> Result<u64, ToolError> {
        let last = hold(&self.past).iter().rposition(|p| p.0 == path).ok_or_else(|| ToolError("There is no change of yours to take back.".into()))?;
        let (_, before, after) = hold(&self.past).remove(last);
        self.put(path, &after, &before).map(|s| s.state)
    }

    fn may_change(&self, path: &Path) -> bool {
        self.owned(path)
    }
}

pub(crate) struct Desk {
    window: Arc<Window>,
    tools: Tools,
    space: Workspace,
    /// Only the first agent has one.
    team: Option<Arc<Team>>,
}

impl Desk {
    pub fn new(
        shared: Arc<Shared>,
        member: usize,
        roots: Vec<PathBuf>,
        undo: PathBuf,
        team: Option<Arc<Team>>,
        stop: CancellationToken,
    ) -> Result<Self, ToolError> {
        let space = Workspace::new(roots)?;
        let window = Arc::new(Window {
            shared,
            member,
            past: Mutex::default(),
            touched: Mutex::default(),
            kept: Mutex::default(),
            closed: AtomicBool::new(false),
            stop,
        });
        let tools = Tools::with_journal(space.clone(), undo).with_live(window.clone());
        Ok(Self { window, tools, space, team })
    }

    pub fn close(&self) {
        self.window.closed.store(true, Ordering::Release);
    }

    fn point(&self, args: &Value, ids: Vec<NodeId>, text: &str) {
        let path = args["file"]
            .as_str()
            .and_then(|f| self.space.place(f, &[vouy_design_core::file::EXTENSION]).ok())
            .unwrap_or_else(|| self.window.shared.design.clone());
        self.window.shared.send(Note::Point { run: self.window.shared.run, member: self.window.member, path, ids, text: text.into() });
    }

    fn design(&self, name: &str, args: &Value) -> Option<Result<Reply, ToolError>> {
        let creates = matches!(name, "design_create" | "design_import");
        // What was there before is not made by this chat.
        let made =
            args["file"].as_str().filter(|_| creates).and_then(|f| self.space.place(f, &[vouy_design_core::file::EXTENSION]).ok()).filter(|p| !p.exists());
        if creates && made.as_deref() == Some(&*self.window.shared.design) {
            return Some(Err(ToolError("That is the open design. It exists already.".into())));
        }
        let mut result = self.tools.call(name, args)?;
        if let (Some(path), Ok(_)) = (made, &result) {
            hold(&self.window.shared.made).insert(path);
        }
        if let (Ok(reply), "design_guide") = (&mut result, name) {
            // Proposals are for programs that work from outside.
            let text = reply.data["guide"].as_str().unwrap_or_default();
            let kept: Vec<&str> =
                text.lines().filter(|l| !l.starts_with("If design_read has a window") && !l.starts_with("number, pass it as proposal")).collect();
            reply.data["guide"] = json!(kept.join("\n"));
        }
        let kept = std::mem::take(&mut *hold(&self.window.kept));
        if let (Ok(reply), false) = (&mut result, kept.is_empty()) {
            reply.data["kept_by_person"] = json!(kept);
            reply.data["kept_note"] = json!("The person changed these layers at the same time. Their version stays.");
        }
        Some(result)
    }

    fn call_own(&self, name: &str, args: &Value) -> Option<Result<Reply, ToolError>> {
        let shared = &self.window.shared;
        Some(match name {
            "design_skill" => skills::text(args["name"].as_str().unwrap_or_default())
                .map(|t| json!({"skill": t}).into())
                .ok_or_else(|| ToolError(format!("The skills are {}.", skills::names().join(", ")))),
            "design_title" if self.window.member == 0 => {
                let title: String =
                    args["title"].as_str().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_TITLE).collect();
                if title.is_empty() {
                    return Some(Err(ToolError("\"title\" is missing.".into())));
                }
                shared.send(Note::Title { run: shared.run, title });
                Ok(json!({"done": true}).into())
            }
            _ => return self.team.as_ref()?.call(name, args),
        })
    }
}

impl Host for Desk {
    fn instructions(&self) -> String {
        "Tools for the design that is open in vo.uy Design. The person sees every change at once.".into()
    }

    fn list(&self) -> Vec<Tool> {
        let doing = json!({"type": "string", "maxLength": MAX_DOING, "description": "What you do with this call, in two to six words for the person, such as \"Adding the price cards\""});
        let mut all = tools::list();
        all.retain(|t| t.name != "design_propose");
        for tool in &mut all {
            if let Some(fields) = tool.schema["properties"].as_object_mut() {
                fields.remove("proposal");
                fields.remove("overwrite");
                fields.insert("doing".into(), doing.clone());
            }
        }
        all.push(Tool {
            name: "design_skill",
            description: "Returns one of the design skills in full. Read the ones that fit before you design.",
            schema: json!({"type": "object", "properties": {"name": {"type": "string", "enum": skills::names()}}, "required": ["name"]}),
            read_only: true,
        });
        if self.window.member == 0 {
            all.push(Tool {
                name: "design_title",
                description: "Gives the chat a title of two to five words that says what it is about. Call it once, at the start of the first request.",
                schema: json!({"type": "object", "properties": {"title": {"type": "string", "minLength": 1, "maxLength": MAX_TITLE}}, "required": ["title"]}),
                read_only: false,
            });
        }
        if self.team.is_some() {
            all.extend(Team::tools());
        }
        all
    }

    fn call(&self, name: &str, args: &Value) -> Option<Result<Reply, ToolError>> {
        if self.window.over() {
            return Some(Err(ToolError("This request has ended.".into())));
        }
        let mut args = args.clone();
        let doing = args.as_object_mut().and_then(|a| a.remove("doing")).and_then(|d| d.as_str().map(clean)).filter(|d| !d.is_empty());
        if let Some(done) = self.call_own(name, &args) {
            return Some(done);
        }
        if !tools::list().iter().any(|t| t.name == name) {
            return None;
        }
        let shared = &self.window.shared;
        let (run, member, id) = (shared.run, self.window.member, shared.next.fetch_add(1, Ordering::Relaxed));
        let text = doing.unwrap_or_else(|| verb(name, &args).into());
        shared.send(Note::Said { run, member, what: Said::Tool { id, tool: name.into(), subject: text.clone() } });
        self.point(&args, mentioned(&args), &text);
        hold(&self.window.touched).clear();
        let done = self.design(name, &args)?;
        let touched = std::mem::take(&mut *hold(&self.window.touched));
        if !touched.is_empty() {
            self.point(&args, touched, &text);
        }
        let failed = done.as_ref().err().map(ToString::to_string);
        shared.send(Note::Said { run, member, what: Said::ToolDone { id, failed } });
        Some(done)
    }
}

/// One line without control characters.
fn clean(text: &str) -> String {
    let line = text.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    line.chars().take(MAX_DOING).collect::<String>().trim_end_matches('.').to_string()
}

/// The layers that a call names.
fn mentioned(args: &Value) -> Vec<NodeId> {
    fn walk(v: &Value, out: &mut Vec<NodeId>, left: usize) {
        match v {
            Value::Object(fields) if left > 0 => {
                for (key, v) in fields {
                    if matches!(key.as_str(), "id" | "ids" | "parent" | "replace" | "root" | "layer" | "layers" | "frame" | "frames" | "target") {
                        out.extend(v.as_u64().map(NodeId));
                        out.extend(v.as_array().into_iter().flatten().filter_map(Value::as_u64).map(NodeId));
                    } else if v.is_array() || v.is_object() {
                        walk(v, out, left - 1);
                    }
                }
            }
            Value::Array(all) if left > 0 => all.iter().take(200).for_each(|v| walk(v, out, left - 1)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(args, &mut out, 4);
    out.truncate(200);
    out
}

fn verb(name: &str, args: &Value) -> &'static str {
    match name.trim_start_matches("design_") {
        "create" => "Making a new design",
        "import" => "Importing a design",
        "read" | "inspect" | "diff" | "find" => "Reading the layers",
        "guide" => "Reading the guide",
        "export" if args.get("to").is_none() => "Looking at the result",
        "export" | "export_all" => "Exporting files",
        "write" | "blocks" | "add" => "Adding layers",
        "markup" => "Reading the markup",
        "review" => "Checking the design",
        "arrange" => "Arranging layers",
        "style" | "colors" | "variables" | "system" | "tokens" => "Setting up styles",
        "component" => "Working on components",
        "prototype" | "arrows" => "Linking screens",
        "motion" => "Adding motion",
        "site" => "Setting up the website",
        "replicate" | "compare" => "Comparing with the picture",
        "undo" => "Taking back the last change",
        _ => "Changing layers",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_call_does_is_one_short_line() {
        assert_eq!(clean("  Adding\nthe \u{7} cards. "), "Adding the cards");
        assert_eq!(clean(&"a".repeat(300)).chars().count(), MAX_DOING);
    }

    #[test]
    fn layers_are_found_in_steps_too() {
        let args = json!({"steps": [{"op": "update", "id": 4, "width": 9}, {"op": "add", "parent": 7}], "ids": [1, 2]});
        let mut ids: Vec<u64> = mentioned(&args).iter().map(|i| i.0).collect();
        ids.sort_unstable();
        assert_eq!(ids, [1, 2, 4, 7]);
    }
}
