//! Chats with agents, kept as one file each.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use vouy_design_core::doc::Document;
use vouy_design_core::file::{self, FileError};

use crate::{End, NAMES, Progress, ReasoningLevel, RunId, Said};

const MAX_TITLE: usize = 48;
const MAX_BYTES: u64 = 16 * 1024 * 1024;
/// What an agent is told of a chat that another one had.
const MAX_RECAP: usize = 6000;
/// Requests of a chat that can be undone.
const KEPT_UNDOS: usize = 8;
pub const NEW: &str = "New chat";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Working,
    Done,
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Undo {
    /// The request changed nothing.
    None,
    Can,
    Taken,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Item {
    User {
        text: String,
        /// Where the files are. Older chats hold only their names.
        #[serde(default)]
        files: Vec<String>,
    },
    Text {
        text: String,
    },
    Thought {
        text: String,
        secs: u64,
        #[serde(default)]
        state: Option<State>,
    },
    /// `ours` is a design tool.
    Tool {
        id: String,
        tool: String,
        subject: String,
        ours: bool,
        state: State,
    },
    Plan {
        steps: Vec<(String, Progress)>,
    },
    Helper {
        member: usize,
        task: String,
        now: String,
        state: State,
    },
    Problem {
        text: String,
    },
    End {
        run: RunId,
        secs: u64,
        stopped: bool,
        undo: Undo,
        /// The top layers it drew or changed, with their names.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        made: Vec<(u64, String)>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Chat {
    pub id: String,
    pub title: String,
    /// The agent or the person gave the title.
    #[serde(default)]
    pub named: bool,
    /// The file of the design, or the key of one that was never saved.
    pub design: String,
    #[serde(default)]
    pub agent: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub level: Option<ReasoningLevel>,
    #[serde(default)]
    pub options: Map<String, Value>,
    /// The session, and the agent that has it.
    #[serde(default)]
    pub session: Option<(String, String)>,
    pub updated: u64,
    #[serde(default)]
    pub items: Vec<Item>,
    /// When the thought that is open now began.
    #[serde(skip)]
    thinking: Option<SystemTime>,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A number for a request that no earlier one has, also not one before a restart.
pub fn new_run() -> RunId {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST: AtomicU64 = AtomicU64::new(0);
    let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_millis() as u64);
    LAST.fetch_max(time - 1, Ordering::Relaxed);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

fn name_of(file: &str) -> String {
    Path::new(file).file_name().map_or_else(|| file.into(), |n| n.to_string_lossy().into_owned())
}

fn shorten(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or(NEW).trim_end_matches(['.', '!', '?']);
    if line.chars().count() <= MAX_TITLE {
        return line.into();
    }
    let cut: String = line.chars().take(MAX_TITLE).collect();
    format!("{}…", cut.rsplit_once(' ').map_or(&*cut, |c| c.0))
}

impl Chat {
    pub fn new(design: String) -> Self {
        Self {
            id: format!("{:x}-{}", new_run(), vouy_design_core::recovery::new_key().chars().filter(char::is_ascii_alphanumeric).take(8).collect::<String>()),
            title: NEW.into(),
            named: false,
            design,
            agent: String::new(),
            model: None,
            level: None,
            options: Map::new(),
            session: None,
            updated: now(),
            items: Vec::new(),
            thinking: None,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn name(&mut self, title: &str) {
        self.title = shorten(title);
        self.named = true;
    }

    pub fn ask(&mut self, text: &str, files: Vec<String>) {
        if self.items.is_empty() && !self.named {
            let name = files.first().filter(|_| text.is_empty()).map(|f| name_of(f));
            self.title = shorten(name.as_deref().unwrap_or(text));
        }
        self.settle();
        self.items.push(Item::User { text: text.into(), files });
        self.updated = now();
    }

    /// The session to go on with, when the same agent has it.
    pub fn resume(&self, agent: &str) -> Option<String> {
        self.session.as_ref().filter(|s| s.0 == agent).map(|s| s.1.clone())
    }

    /// What was said so far, for an agent that was not there. The last request is left out.
    pub fn recap(&self) -> Option<String> {
        let last = self.items.iter().rposition(|i| matches!(i, Item::User { .. }))?;
        let mut parts: Vec<String> = Vec::new();
        let mut left = MAX_RECAP;
        for item in self.items[..last].iter().rev() {
            let line = match item {
                Item::User { text, files } if files.is_empty() => format!("Person: {text}"),
                Item::User { text, files } => {
                    format!("Person: {text} (with {})", files.iter().map(|f| name_of(f)).collect::<Vec<_>>().join(", "))
                }
                Item::Text { text } => format!("Designer: {text}"),
                _ => continue,
            };
            let Some(rest) = left.checked_sub(line.len()) else { break };
            left = rest;
            parts.push(line);
        }
        parts.reverse();
        (!parts.is_empty()).then(|| format!("Earlier in this chat:\n{}\n\nNow:\n", parts.join("\n")))
    }

    /// Ends the thought that is open.
    fn settle(&mut self) {
        let began = self.thinking.take();
        if let Some(Item::Thought { secs, state, .. }) = self.items.iter_mut().rev().find(|i| matches!(i, Item::Thought { state: Some(_), .. })) {
            *secs = began.and_then(|t| t.elapsed().ok()).map_or(0, |d| d.as_secs());
            *state = None;
        }
    }

    pub fn hear(&mut self, agent: &str, member: usize, what: Said) {
        if member > 0 {
            if let Said::Tool { subject, .. } = what
                && let Some(Item::Helper { now, .. }) = self.helper(member)
            {
                *now = subject;
            }
            return;
        }
        if !matches!(what, Said::Thought(_) | Said::Session(_)) {
            self.settle();
        }
        match what {
            Said::Session(id) => self.session = Some((agent.into(), id)),
            Said::Text(more) => match self.items.last_mut() {
                Some(Item::Text { text }) => text.push_str(&more),
                _ if more.trim().is_empty() => {}
                _ => self.items.push(Item::Text { text: more }),
            },
            Said::Thought(more) => match self.items.last_mut() {
                Some(Item::Thought { text, state: Some(_), .. }) => text.push_str(&more),
                _ => {
                    self.settle();
                    self.thinking = Some(SystemTime::now());
                    self.items.push(Item::Thought { text: more, secs: 0, state: Some(State::Working) });
                }
            },
            Said::Tool { id, tool, subject } => self.items.push(Item::Tool { id: id.to_string(), tool, subject, ours: true, state: State::Working }),
            Said::Other { id, tool, subject } => {
                // Some agents tell of a call twice, the second time with its details.
                match self.items.iter_mut().rev().find(|i| matches!(i, Item::Tool { id: old, ours: false, state: State::Working, .. } if *old == id)) {
                    Some(Item::Tool { tool: t, subject: s, .. }) => (*t, *s) = (tool, subject),
                    _ => self.items.push(Item::Tool { id, tool, subject, ours: false, state: State::Working }),
                }
            }
            Said::ToolDone { id, failed } => self.done(&id.to_string(), true, failed.map_or(State::Done, State::Failed)),
            Said::OtherDone { id, failed } => self.done(&id, false, if failed { State::Failed(String::new()) } else { State::Done }),
            Said::Plan(new) => {
                let start = self.items.iter().rposition(|i| matches!(i, Item::User { .. })).unwrap_or(0);
                match self.items[start..].iter_mut().find(|i| matches!(i, Item::Plan { .. })) {
                    Some(Item::Plan { steps }) => *steps = new,
                    _ => self.items.push(Item::Plan { steps: new }),
                }
            }
        }
    }

    fn done(&mut self, call: &str, own: bool, how: State) {
        let last = self.items.iter_mut().rev().find(|i| matches!(i, Item::Tool { id, ours, state: State::Working, .. } if id == call && *ours == own));
        if let Some(Item::Tool { state, .. }) = last {
            *state = how;
        }
    }

    fn helper(&mut self, number: usize) -> Option<&mut Item> {
        self.items.iter_mut().rev().find(|i| matches!(i, Item::Helper { member, .. } if *member == number))
    }

    pub fn joined(&mut self, member: usize, task: String) {
        self.settle();
        self.items.push(Item::Helper { member, task, now: String::new(), state: State::Working });
    }

    pub fn left(&mut self, number: usize, failed: Option<String>) {
        if let Some(Item::Helper { state, .. }) = self.helper(number) {
            *state = failed.map_or(State::Done, State::Failed);
        }
    }

    pub fn end(&mut self, run: RunId, end: &End, secs: u64, changed: bool, made: Vec<(u64, String)>) {
        self.settle();
        for item in &mut self.items {
            if let Item::Tool { state, .. } | Item::Helper { state, .. } = item
                && *state == State::Working
            {
                *state = if *end == End::Done { State::Done } else { State::Failed("It was stopped.".into()) };
            }
        }
        if let End::Failed(why) = end {
            self.items.push(Item::Problem { text: why.clone() });
        }
        let undo = if changed { Undo::Can } else { Undo::None };
        self.items.push(Item::End { run, secs, stopped: *end == End::Stopped, undo, made });
        self.updated = now();
    }

    pub fn undone(&mut self, number: RunId) {
        for item in &mut self.items {
            if let Item::End { run, undo, .. } = item
                && *run == number
            {
                *undo = Undo::Taken;
            }
        }
    }

    /// The runs whose states are still of use.
    fn runs(&self) -> Vec<RunId> {
        self.items.iter().filter_map(|i| if let Item::End { run, undo: Undo::Can, .. } = i { Some(*run) } else { None }).collect()
    }
}

/// The name of a member with what it does, for a row of the chat.
pub fn member_name(member: usize) -> &'static str {
    NAMES[member.min(NAMES.len() - 1)]
}

/// A chat in a list.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub design: String,
    pub updated: u64,
}

/// The folder with all chats.
#[derive(Clone)]
pub struct Store(PathBuf);

impl Store {
    pub fn new(home: &Path) -> Self {
        Self(home.join("chats"))
    }

    fn place(&self, id: &str) -> Option<PathBuf> {
        let fine = !id.is_empty() && id.len() <= 80 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        fine.then(|| self.0.join(format!("{id}.json")))
    }

    fn states(&self, id: &str, run: RunId) -> Option<[PathBuf; 2]> {
        let dir = self.place(id)?.with_extension("undo");
        Some(["before", "after"].map(|n| dir.join(format!("{run}-{n}.{}", file::EXTENSION))))
    }

    /// The chats about a design, newest first.
    pub fn list(&self, design: &str) -> Vec<Entry> {
        let files = fs::read_dir(&self.0).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "json"));
        let mut out: Vec<Entry> = files.filter_map(|p| serde_json::from_slice(&read(&p)?).ok()).filter(|e: &Entry| e.design == design).collect();
        // The id starts with the time the chat began.
        out.sort_by(|a, b| (b.updated, &b.id).cmp(&(a.updated, &a.id)));
        out
    }

    pub fn load(&self, id: &str) -> Option<Chat> {
        let mut chat: Chat = serde_json::from_slice(&read(&self.place(id)?)?).ok()?;
        // The program ended while the agent worked.
        for item in &mut chat.items {
            match item {
                Item::Tool { state, .. } | Item::Helper { state, .. } if *state == State::Working => *state = State::Failed("It was stopped.".into()),
                Item::Thought { state, .. } => *state = None,
                _ => {}
            }
        }
        Some(chat)
    }

    pub fn save(&self, chat: &Chat) -> Result<(), FileError> {
        let Some(path) = self.place(&chat.id) else { return Ok(()) };
        private(&self.0)?;
        file::write_atomic(&path, &serde_json::to_vec(chat).unwrap_or_default(), true)
    }

    pub fn remove(&self, id: &str) {
        if let Some(path) = self.place(id) {
            let _ = fs::remove_dir_all(path.with_extension("undo"));
            let _ = fs::remove_file(path);
        }
    }

    /// The design of some chats was saved for the first time, or under another name.
    pub fn moved(&self, from: &str, to: &str) {
        for entry in self.list(from) {
            if let Some(mut chat) = self.load(&entry.id) {
                chat.design = to.into();
                let _ = self.save(&chat);
            }
        }
    }

    /// Keeps the design from before a request and from its end, so that it can be undone.
    pub fn keep(&self, chat: &Chat, run: RunId, before: &Document, after: &Document) -> Result<(), FileError> {
        let Some(places) = self.states(&chat.id, run) else { return Ok(()) };
        private(places[0].parent().unwrap_or(&self.0))?;
        for (path, doc) in places.iter().zip([before, after]) {
            file::write_atomic(path, &file::encode(doc)?, true)?;
        }
        let runs = chat.runs();
        for old in runs.iter().rev().filter(|r| **r != run).skip(KEPT_UNDOS - 1) {
            self.forget(&chat.id, *old);
        }
        Ok(())
    }

    /// The design before and after a request, if both are still there.
    pub fn kept(&self, id: &str, run: RunId) -> Option<[Document; 2]> {
        let [before, after] = self.states(id, run)?.map(|p| file::load(&p).ok().map(|l| l.doc));
        Some([before?, after?])
    }

    pub fn can_undo(&self, id: &str, run: RunId) -> bool {
        self.states(id, run).is_some_and(|p| p.iter().all(|p| p.is_file()))
    }

    pub fn forget(&self, id: &str, run: RunId) {
        for path in self.states(id, run).into_iter().flatten() {
            let _ = fs::remove_file(path);
        }
    }
}

fn read(path: &Path) -> Option<Vec<u8>> {
    let info = fs::metadata(path).ok()?;
    (info.is_file() && info.len() <= MAX_BYTES).then(|| fs::read(path).ok()).flatten()
}

/// Only the person can look into the folder.
fn private(dir: &Path) -> Result<(), FileError> {
    fs::create_dir_all(dir).map_err(FileError::write)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(FileError::write)?;
    }
    Ok(())
}

/// "3 min ago", for lists.
pub fn ago(then: u64) -> String {
    match Duration::from_secs(now().saturating_sub(then)).as_secs() {
        0..60 => "now".into(),
        s @ 60..3600 => format!("{} min", s / 60),
        s @ 3600..86400 => format!("{} h", s / 3600),
        s => format!("{} d", s / 86400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (PathBuf, Store) {
        let dir = std::env::temp_dir().join(format!("vouy-chats-{}-{}", std::process::id(), new_run()));
        (dir.clone(), Store::new(&dir))
    }

    #[test]
    fn a_chat_comes_back_with_what_was_open_ended() {
        let (dir, store) = store();
        let mut chat = Chat::new("/a.vouydesign".into());
        chat.ask("Make a screen for trips, with a map and cards and a lot of other things.", vec![]);
        assert_eq!(chat.title, "Make a screen for trips, with a map and cards…");
        chat.hear("codex", 0, Said::Session("s1".into()));
        chat.hear("codex", 0, Said::Thought("Hm".into()));
        chat.hear("codex", 0, Said::Tool { id: 1, tool: "design_write".into(), subject: "Adding cards".into() });
        chat.joined(1, "Map".into());
        chat.hear("codex", 1, Said::Tool { id: 2, tool: "design_write".into(), subject: "Drawing roads".into() });
        store.save(&chat).unwrap();
        let back = store.load(&chat.id).unwrap();
        assert!(matches!(&back.items[1], Item::Thought { state: None, .. }));
        assert!(matches!(&back.items[2], Item::Tool { state: State::Failed(_), .. }));
        assert!(matches!(&back.items[3], Item::Helper { now, state: State::Failed(_), .. } if now == "Drawing roads"));
        assert_eq!((back.resume("codex"), back.resume("grok")), (Some("s1".into()), None));
        assert_eq!(store.list("/a.vouydesign").len(), 1);
        store.moved("/a.vouydesign", "/b.vouydesign");
        assert_eq!((store.list("/a.vouydesign").len(), store.list("/b.vouydesign").len()), (0, 1));
        store.remove(&chat.id);
        assert!(store.load(&chat.id).is_none() && store.load("../x").is_none());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn states_for_undo_are_kept_for_the_last_requests() {
        let (dir, store) = store();
        let mut chat = Chat::new("k".into());
        let mut doc = Document::new("A");
        doc.add_page("Page 1");
        for run in 1..=KEPT_UNDOS as u64 + 3 {
            chat.end(run, &End::Done, 1, true, Vec::new());
            store.keep(&chat, run, &doc, &doc).unwrap();
        }
        assert!(!store.can_undo(&chat.id, 3) && store.can_undo(&chat.id, 4));
        assert_eq!(store.kept(&chat.id, 5).unwrap()[0].name, "A");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn another_agent_is_told_what_was_said() {
        let mut chat = Chat::new("k".into());
        chat.ask("Make a card", vec![]);
        assert_eq!(chat.recap(), None);
        chat.hear("codex", 0, Said::Text("Done.".into()));
        chat.ask("Now blue", vec![]);
        assert_eq!(chat.recap().unwrap(), "Earlier in this chat:\nPerson: Make a card\nDesigner: Done.\n\nNow:\n");
    }
}
