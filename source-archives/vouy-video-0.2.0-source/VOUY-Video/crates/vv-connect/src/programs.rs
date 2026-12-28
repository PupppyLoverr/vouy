//! AI programs on this computer that can use the editor: whether they are here, what would change in their settings, the change
//! itself, and the way back. Everything takes the home folder it works in, and nothing is written before `apply`.
//!
//! A settings file is only changed in the one entry of this app. Its comments, its order and fields this app does not know stay as
//! they are, the old file is kept beside it, and a file with a mistake is left alone.

mod jsonc;
#[cfg(test)]
mod tests;
mod toml;

use crate::identity::{AgentCard, Identities, KEY_PREFIX, KEY_VARIABLE};
use crate::{ConnectError, Result};
use jsonc::Trouble;
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The name of this app in the lists of other programs.
pub const SERVER: &str = "vouy-video";
/// Stands for the key until there is one.
const KEY_TO_COME: &str = "(a new key)";
/// Where this app remembers what it wrote, beside the list of agents.
const RECORDS: &str = "programs.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    Linux,
    Mac,
    Windows,
}

/// The home folder whose programs are meant, and what the system says about the places of settings.
#[derive(Clone, Debug)]
pub struct Home {
    pub dir: PathBuf,
    pub system: System,
    /// `XDG_CONFIG_HOME`, `APPDATA`, `CODEX_HOME` and `COPILOT_HOME`, as far as they are set.
    pub places: BTreeMap<String, PathBuf>,
    /// Folders to look for programs in.
    pub path: Vec<PathBuf>,
}

impl Home {
    /// This one folder and nothing of the real computer.
    pub fn at(dir: impl Into<PathBuf>) -> Home {
        let system = if cfg!(target_os = "macos") {
            System::Mac
        } else if cfg!(windows) {
            System::Windows
        } else {
            System::Linux
        };
        Home { dir: dir.into(), system, places: BTreeMap::new(), path: vec![] }
    }

    /// The home folder of the person who runs this program.
    pub fn of_this_computer() -> Result<Home> {
        let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
        let dir = var("HOME").or_else(|| var("USERPROFILE")).ok_or_else(|| ConnectError::Invalid("The home folder was not found.".into()))?;
        let places = ["XDG_CONFIG_HOME", "APPDATA", "CODEX_HOME", "COPILOT_HOME"].into_iter().filter_map(|n| Some((n.to_owned(), var(n)?))).collect();
        let path = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
        Ok(Home { places, path, ..Home::at(dir) })
    }

    fn place(&self, name: &str) -> Option<PathBuf> {
        self.places.get(name).cloned()
    }

    /// The folder for settings of programs that follow the system.
    fn settings(&self) -> PathBuf {
        match self.system {
            System::Mac => self.dir.join("Library/Application Support"),
            System::Windows => self.place("APPDATA").unwrap_or_else(|| self.dir.join("AppData").join("Roaming")),
            System::Linux => self.place("XDG_CONFIG_HOME").unwrap_or_else(|| self.dir.join(".config")),
        }
    }

    fn has_program(&self, name: &str) -> bool {
        self.path.iter().any(|dir| dir.join(name).is_file() || (self.system == System::Windows && ["exe", "cmd"].iter().any(|e| dir.join(format!("{name}.{e}")).is_file())))
    }
}

/// How another program starts this one.
#[derive(Clone, Debug, PartialEq)]
pub struct Start {
    pub command: PathBuf,
    pub args: Vec<String>,
    /// More variables for it, such as another folder for its settings.
    pub env: BTreeMap<String, String>,
}

impl Start {
    pub fn of(command: impl Into<PathBuf>) -> Start {
        Start { command: command.into(), args: vec!["mcp".into()], env: BTreeMap::new() }
    }
}

/// How a program writes its list of servers.
#[derive(Clone, Copy, PartialEq)]
enum Form {
    /// A JSON file with the list under this name. True when an entry says `"type": "stdio"`.
    Json(&'static str, bool),
    /// `[mcp_servers.<name>]` in TOML.
    Codex,
}

struct Kind {
    id: &'static str,
    name: &'static str,
    form: Form,
    /// The settings file, or None where it could not be proven which file the program reads.
    file: fn(&Home) -> Option<PathBuf>,
    /// The program has been here when one of these is there.
    traces: fn(&Home) -> Vec<PathBuf>,
    program: &'static str,
    /// What to do after a change.
    after: &'static str,
    /// Where the text goes when a person puts it in.
    by_hand: &'static str,
}

const KINDS: &[Kind] = &[
    Kind {
        id: "claude-code",
        name: "Claude Code",
        form: Form::Json("mcpServers", true),
        file: |h| Some(h.dir.join(".claude.json")),
        traces: |h| vec![h.dir.join(".claude.json"), h.dir.join(".claude")],
        program: "claude",
        after: "Start Claude Code again, or type /mcp in it.",
        by_hand: "Save this as .mcp.json in the folder you start Claude Code in, or add it to ~/.claude.json for all folders.",
    },
    Kind {
        id: "claude-desktop",
        name: "Claude Desktop",
        form: Form::Json("mcpServers", false),
        file: |h| Some(h.settings().join("Claude").join("claude_desktop_config.json")),
        traces: |h| vec![h.settings().join("Claude")],
        program: "claude-desktop",
        after: "Close Claude Desktop completely and start it again.",
        by_hand: "In Claude Desktop, open Settings, Developer, Edit config. Add this to claude_desktop_config.json, then start Claude Desktop again.",
    },
    Kind {
        id: "codex",
        name: "Codex",
        form: Form::Codex,
        file: |h| Some(h.place("CODEX_HOME").unwrap_or_else(|| h.dir.join(".codex")).join("config.toml")),
        traces: |h| vec![h.place("CODEX_HOME").unwrap_or_else(|| h.dir.join(".codex"))],
        program: "codex",
        after: "Start Codex again.",
        by_hand: "Add this to ~/.codex/config.toml.",
    },
    Kind {
        id: "cursor",
        name: "Cursor",
        form: Form::Json("mcpServers", true),
        file: |h| Some(h.dir.join(".cursor").join("mcp.json")),
        traces: |h| vec![h.dir.join(".cursor")],
        program: "cursor",
        after: "Start Cursor again, or turn the server on in its settings under MCP.",
        by_hand: "Add this to ~/.cursor/mcp.json, or to .cursor/mcp.json in one folder.",
    },
    Kind {
        id: "vscode",
        name: "VS Code",
        form: Form::Json("mcpServers", true),
        file: |h| Some(h.place("COPILOT_HOME").unwrap_or_else(|| h.dir.join(".copilot")).join("mcp-config.json")),
        traces: |h| vec![h.dir.join(".vscode"), h.settings().join("Code")],
        program: "code",
        after: "Start VS Code again. Copilot in it then has the server, and so does the Copilot command line.",
        by_hand: "Add this to ~/.copilot/mcp-config.json, or save it as .mcp.json in your folder.",
    },
    Kind {
        id: "gemini-cli",
        name: "Gemini CLI",
        form: Form::Json("mcpServers", false),
        file: |h| Some(h.dir.join(".gemini").join("settings.json")),
        traces: |h| vec![h.dir.join(".gemini")],
        program: "gemini",
        after: "Start Gemini CLI again.",
        by_hand: "Add this to ~/.gemini/settings.json.",
    },
    Kind {
        id: "zed",
        name: "Zed",
        form: Form::Json("context_servers", false),
        file: |h| {
            Some(match h.system {
                System::Windows => h.settings().join("Zed").join("settings.json"),
                // Zed keeps its settings here on a Mac too.
                System::Mac => h.dir.join(".config").join("zed").join("settings.json"),
                System::Linux => h.settings().join("zed").join("settings.json"),
            })
        },
        traces: |h| vec![h.dir.join(".config").join("zed"), h.settings().join("zed"), h.settings().join("Zed")],
        program: "zed",
        after: "Zed takes it over at once. Look under Settings, AI, MCP Servers.",
        by_hand: "Add this to the settings file of Zed, ~/.config/zed/settings.json.",
    },
    Kind {
        id: "windsurf",
        name: "Windsurf",
        form: Form::Json("mcpServers", false),
        // Its own documentation and that of others name different files, so this app does not write one.
        file: |_| None,
        traces: |h| vec![h.dir.join(".codeium").join("windsurf"), h.settings().join("devin")],
        program: "windsurf",
        after: "",
        by_hand: "In Windsurf, open the MCP settings of Cascade and choose to open the config file. Add this to it, then refresh the list there.",
    },
];

/// Whether a program has this app in its settings.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Link {
    No,
    /// It starts this app, as this agent.
    Yes { agent: AgentCard },
    /// There is an entry, but it starts another program or has no key that works. Connecting it again repairs that.
    Stale { why: String },
    /// The settings cannot be read or changed. This says why.
    Blocked { why: String },
}

/// One AI program as the person sees it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AiProgram {
    pub id: String,
    pub name: String,
    /// There are signs of it in the home folder or among the programs.
    pub found: bool,
    /// None when only the text to copy is offered.
    pub file: Option<PathBuf>,
    pub link: Link,
    /// The entry to put in by hand, without a key of its own, and where it goes.
    pub text: String,
    pub by_hand: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    Added,
    Removed,
}

/// One line that a change adds or takes out, with its number in the new or the old file. Keys in it are covered.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Line {
    pub mark: Mark,
    pub number: usize,
    pub text: String,
}

/// A change that was worked out and not made.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Change {
    pub id: String,
    pub name: String,
    pub file: PathBuf,
    /// True to connect, false to disconnect.
    pub connects: bool,
    /// The file is not there yet, or is taken away again.
    pub whole_file: bool,
    /// Empty when nothing has to change.
    pub lines: Vec<Line>,
    /// What the person should know before saying yes.
    pub notes: Vec<String>,
    #[serde(skip)]
    before: Before,
    #[serde(skip)]
    start: Option<Start>,
}

/// The file as it was looked at. It holds keys of other servers, so it is never printed.
#[derive(Clone, PartialEq)]
struct Before(Option<String>);

impl std::fmt::Debug for Before {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() { "a file" } else { "no file" })
    }
}

/// A change that was made.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Done {
    pub name: String,
    pub file: PathBuf,
    /// The file as it was before.
    pub kept: Option<PathBuf>,
    /// The agent that was made, or whose key ended.
    pub agent: Option<AgentCard>,
    /// What to do next, for the person.
    pub after: String,
}

/// What this app wrote, so that it can be taken back to the letter.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Record {
    kept: Option<PathBuf>,
    digest: String,
}

fn invalid<T>(text: impl Into<String>) -> Result<T> {
    Err(ConnectError::Invalid(text.into()))
}

fn kind(id: &str) -> Result<&'static Kind> {
    let plain = |s: &str| s.to_lowercase().replace([' ', '_', '-'], "");
    KINDS.iter().find(|k| plain(k.id) == plain(id) || plain(k.name) == plain(id)).ok_or_else(|| {
        let all: Vec<&str> = KINDS.iter().map(|k| k.id).collect();
        ConnectError::Invalid(format!("There is no program '{id}' here. These are known: {}.", all.join(", ")))
    })
}

fn read(file: &Path) -> Result<Option<String>> {
    match std::fs::read(file) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(text) => Ok(Some(text)),
            Err(_) => invalid(format!("{} is not a text file. Nothing was changed.", file.display())),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => invalid(format!("Could not read {}: {e}.", file.display())),
    }
}

impl Kind {
    fn trouble(&self, file: &Path, trouble: Trouble) -> ConnectError {
        ConnectError::Invalid(match trouble {
            Trouble::Broken(line) => format!("{} has a mistake in line {line}. Correct it first. Nothing was changed.", file.display()),
            Trouble::Shape(why) => format!("{} cannot be changed without a risk: {why}. Nothing was changed. Put the entry in by hand: vouy-video connect {} --text", file.display(), self.id),
        })
    }

    fn list(&self) -> &'static str {
        match self.form {
            Form::Json(list, _) => list,
            Form::Codex => "mcp_servers",
        }
    }

    /// The entry of this app: its fields, and the variables apart from them.
    fn fields(&self, start: &Start) -> Vec<(&'static str, Value)> {
        let mut fields = vec![];
        if let Form::Json(_, true) = self.form {
            fields.push(("type", json!("stdio")));
        }
        fields.push(("command", json!(start.command.display().to_string())));
        fields.push(("args", json!(start.args)));
        match self.id {
            // Copilot offers only the tools that are named, or all.
            "vscode" => fields.push(("tools", json!(["*"]))),
            // A question to the person and a long job take more than the minute that Codex waits otherwise.
            "codex" => fields.push(("tool_timeout_sec", json!(600))),
            _ => {}
        }
        fields
    }

    /// The settings with the entry in them.
    fn with(&self, text: &str, start: &Start, key: Option<&str>) -> std::result::Result<String, Trouble> {
        let env: Vec<(&str, &str)> = start.env.iter().map(|(k, v)| (k.as_str(), v.as_str())).chain(key.map(|k| (KEY_VARIABLE, k))).collect();
        let fields = self.fields(start);
        let Form::Json(list, _) = self.form else { return toml::set(text, &[self.list(), SERVER], &fields, &env) };
        let mut text = match jsonc::get(text, &[list, SERVER])? {
            Some(Value::Object(_)) => text.to_owned(),
            _ => jsonc::set(text, &[list, SERVER], &json!({}))?,
        };
        // One by one, so that what else stands in the entry stays. A new field comes first, so the first one is put in last.
        let env = env.iter().rev().map(|(name, value)| (vec![list, SERVER, "env", *name], json!(value)));
        for (path, value) in env.chain(fields.into_iter().rev().map(|(name, value)| (vec![list, SERVER, name], value))) {
            if jsonc::get(&text, &path)?.as_ref() != Some(&value) {
                text = jsonc::set(&text, &path, &value)?;
            }
        }
        Ok(text)
    }

    fn without(&self, text: &str) -> std::result::Result<String, Trouble> {
        match self.form {
            Form::Json(list, _) => jsonc::remove(text, &[list, SERVER]),
            Form::Codex => toml::remove(text, &[self.list(), SERVER]),
        }
    }

    /// The command and the key in the entry, when there is one.
    fn entry(&self, text: &str) -> std::result::Result<Option<(String, String)>, Trouble> {
        let Form::Json(list, _) = self.form else {
            let fields = toml::get(text, &[self.list(), SERVER])?;
            let find = |fields: &[(String, String)], name: &str| fields.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone()).unwrap_or_default();
            return Ok(fields.map(|f| (find(&f, "command"), find(&f, &format!("env.{KEY_VARIABLE}")))));
        };
        let entry = jsonc::get(text, &[list, SERVER])?;
        let text = |v: &Value| v.as_str().unwrap_or("").to_owned();
        Ok(entry.map(|e| (text(&e["command"]), text(&e["env"][KEY_VARIABLE]))))
    }

    fn link(&self, file: &Path, start: &Start, who: &Identities) -> Link {
        let text = match read(file) {
            Ok(text) => text.unwrap_or_default(),
            Err(e) => return Link::Blocked { why: e.to_string() },
        };
        match self.entry(&text) {
            Err(trouble) => Link::Blocked { why: self.trouble(file, trouble).to_string() },
            Ok(None) => match self.with(&text, start, None) {
                Ok(_) => Link::No,
                Err(trouble) => Link::Blocked { why: self.trouble(file, trouble).to_string() },
            },
            Ok(Some((command, key))) => match who.check(&key) {
                _ if command != start.command.display().to_string() => Link::Stale { why: format!("It starts another copy of this app: {command}") },
                Some(agent) => Link::Yes { agent },
                None if key.is_empty() => Link::Stale { why: "It has no key of its own, so its edits have no name.".into() },
                None => Link::Stale { why: "Its key does not work any more.".into() },
            },
        }
    }
}

/// Every program this app knows, with whether it is here and connected.
pub fn list(home: &Home, start: &Start, who: &Identities) -> Vec<AiProgram> {
    KINDS
        .iter()
        .map(|k| {
            let file = (k.file)(home);
            AiProgram {
                id: k.id.into(),
                name: k.name.into(),
                found: (k.traces)(home).iter().any(|p| p.exists()) || home.has_program(k.program),
                link: file.as_deref().map_or(Link::No, |f| k.link(f, start, who)),
                file,
                text: k.with("", start, None).unwrap_or_default().trim_end().to_owned(),
                by_hand: k.by_hand.into(),
            }
        })
        .collect()
}

/// The entry for a program as text to copy, and where it goes. With a key, the edits get the name of that agent.
pub fn text(id: &str, start: &Start, key: Option<&str>) -> Result<(String, String)> {
    let k = kind(id)?;
    let text = k.with("", start, key).map_err(|t| k.trouble(Path::new(""), t))?;
    Ok((text.trim_end().to_owned(), k.by_hand.to_owned()))
}

/// Works out what connecting a program would change. Writes nothing and makes no key.
pub fn plan(home: &Home, id: &str, start: &Start, who: &Identities) -> Result<Change> {
    let k = kind(id)?;
    let Some(file) = (k.file)(home) else {
        return invalid(format!("This app does not write the settings of {} itself, since it is not certain which file it reads. Use the text to copy: vouy-video connect {} --text", k.name, k.id));
    };
    let before = read(&file)?;
    let old = before.clone().unwrap_or_default();
    let entry = k.entry(&old).map_err(|t| k.trouble(&file, t))?;
    let holder = entry.as_ref().and_then(|(_, key)| who.check(key));
    let key = if holder.is_some() { entry.as_ref().map_or(KEY_TO_COME, |(_, key)| key) } else { KEY_TO_COME };
    let new = k.with(&old, start, Some(key)).map_err(|t| k.trouble(&file, t))?;
    let mut notes = vec![];
    if !(k.traces)(home).iter().any(|p| p.exists()) && !home.has_program(k.program) {
        notes.push(format!("{} was not found on this computer.", k.name));
    }
    match (&holder, who.list().iter().any(|a| a.name.eq_ignore_ascii_case(k.name))) {
        (Some(agent), _) => notes.push(format!("It keeps its key and works as {}.", agent.name)),
        (None, true) => notes.push(format!("The agent {} is known already. It gets a new key, and its old key stops working.", k.name)),
        (None, false) => notes.push(format!("It gets a key of its own and works as the agent {}.", k.name)),
    }
    if before.is_some() && old != new {
        notes.push("The old file is kept beside it.".into());
    }
    Ok(Change { id: k.id.into(), name: k.name.into(), connects: true, whole_file: before.is_none(), lines: compare(&old, &new), notes, file, before: Before(before), start: Some(start.clone()) })
}

/// Works out what disconnecting a program would change. Writes nothing.
pub fn plan_undo(home: &Home, id: &str, who: &Identities) -> Result<Change> {
    let k = kind(id)?;
    let Some(file) = (k.file)(home) else {
        return invalid(format!("This app does not write the settings of {}. Take the entry {SERVER} out there by hand.", k.name));
    };
    let before = read(&file)?;
    let old = before.clone().unwrap_or_default();
    let Some((_, key)) = k.entry(&old).map_err(|t| k.trouble(&file, t))? else {
        return invalid(format!("{} is not connected. {} has no entry {SERVER}.", k.name, file.display()));
    };
    let new = undone(k, who, &file, &old)?;
    let mut notes = vec![];
    if let Some(agent) = who.check(&key) {
        notes.push(format!("The key of the agent {} stops working.", agent.name));
    }
    if new.is_none() {
        notes.push("The file goes away, since it was made for this app only.".into());
    }
    Ok(Change { id: k.id.into(), name: k.name.into(), connects: false, whole_file: new.is_none(), lines: compare(&old, new.as_deref().unwrap_or("")), notes, file, before: Before(before), start: None })
}

/// The file without this app. None when it was not there before.
fn undone(k: &Kind, who: &Identities, file: &Path, now: &str) -> Result<Option<String>> {
    if let Some(record) = records(who).get(&*file.to_string_lossy()).filter(|r| r.digest == mark_of(now)) {
        match &record.kept {
            None => return Ok(None),
            Some(kept) => {
                if let Ok(Some(old)) = read(kept) {
                    return Ok(Some(old));
                }
            }
        }
    }
    k.without(now).map(Some).map_err(|t| k.trouble(file, t))
}

/// Makes a change that was worked out before. When the file has changed since then, nothing is done.
pub fn apply(change: &Change, who: &Identities) -> Result<Done> {
    let k = kind(&change.id)?;
    let file = real(&change.file);
    let now = read(&file)?;
    if now != change.before.0 {
        return invalid(format!("{} has changed in the meantime. Look at the change again. Nothing was written.", change.file.display()));
    }
    let old = now.clone().unwrap_or_default();
    let (_, key) = k.entry(&old).map_err(|t| k.trouble(&file, t))?.unwrap_or_default();
    let holder = who.check(&key);
    let Some(start) = &change.start else { return undo(k, change, who, &file, &old, holder) };
    if holder.is_some() && change.lines.is_empty() {
        return Ok(Done { name: change.name.clone(), file: change.file.clone(), kept: None, agent: holder, after: format!("{} was connected already.", k.name) });
    }
    let mut all = records(who);
    let place = change.file.to_string_lossy().into_owned();
    // Connected a second time, the way back still leads to the file before the first time.
    let first = all.get(&place).filter(|r| r.digest == mark_of(&old)).map(|r| r.kept.clone());
    let kept = match (&now, first) {
        (_, Some(first)) => first,
        (Some(_), None) => Some(keep(&file, &old)?),
        (None, None) => None,
    };
    can_write(&file)?;
    // The key is made last and taken back when the file cannot be written.
    let (agent, key, fresh) = match holder {
        Some(agent) => (agent, key, false),
        None => {
            let known = who.list().iter().any(|a| a.name.eq_ignore_ascii_case(k.name));
            let (agent, key) = if known { who.renew(k.name)? } else { who.add(k.name)? };
            (agent, key, !known)
        }
    };
    let written = k.with(&old, start, Some(&key)).map_err(|t| k.trouble(&file, t)).and_then(|new| write(&file, &new).map(|()| new));
    let new = match written {
        Ok(new) => new,
        Err(e) => {
            if fresh {
                let _ = who.remove(&agent.id.to_string());
            }
            return Err(e);
        }
    };
    all.insert(place, Record { kept: kept.clone(), digest: mark_of(&new) });
    remember(who, &all)?;
    Ok(Done { name: change.name.clone(), file: change.file.clone(), kept, agent: Some(agent), after: k.after.into() })
}

fn undo(k: &Kind, change: &Change, who: &Identities, file: &Path, old: &str, holder: Option<AgentCard>) -> Result<Done> {
    let name = change.file.to_string_lossy().into_owned();
    let mut all = records(who);
    let new = undone(k, who, &change.file, old)?;
    let exact = all.get(&name).filter(|r| r.digest == mark_of(old)).cloned();
    let mut kept = None;
    match &new {
        None => std::fs::remove_file(file).map_err(|e| ConnectError::Invalid(format!("Could not remove {}: {e}.", file.display())))?,
        Some(new) => {
            // An exact way back needs no copy, since the file that was kept is the file again.
            if exact.is_none() {
                kept = Some(keep(file, old)?);
            }
            write(file, new)?;
        }
    }
    if let Some(copy) = exact.and_then(|r| r.kept) {
        let _ = std::fs::remove_file(copy);
    }
    all.remove(&name);
    remember(who, &all)?;
    if let Some(agent) = &holder {
        who.remove(&agent.id.to_string())?;
    }
    Ok(Done { name: change.name.clone(), file: change.file.clone(), kept, agent: holder, after: k.after.into() })
}

fn mark_of(text: &str) -> String {
    digest(&SHA256, text.as_bytes()).as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn records(who: &Identities) -> BTreeMap<String, Record> {
    std::fs::read(who.dir().join(RECORDS)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn remember(who: &Identities, all: &BTreeMap<String, Record>) -> Result<()> {
    let file = who.dir().join(RECORDS);
    let done = if all.is_empty() && !file.exists() { Ok(()) } else { crate::credentials::write_private(&file, serde_json::to_string_pretty(all).unwrap_or_default().as_bytes()) };
    done.map_err(|e| ConnectError::Invalid(format!("Could not write {}: {e}.", file.display())))
}

/// The file itself, when the settings are a link to it. The file a link leads to may not be there yet.
fn real(file: &Path) -> PathBuf {
    let led = || Some(file.parent()?.join(std::fs::read_link(file).ok()?));
    std::fs::canonicalize(file).ok().or_else(led).unwrap_or_else(|| file.to_path_buf())
}

/// Tries the folder first: a new key ends the old one, so it is made only when the file can take it.
fn can_write(file: &Path) -> Result<()> {
    let part = file.with_file_name(format!("{}.{}.part", file.file_name().unwrap_or_default().to_string_lossy(), crate::net::random_hex(4)));
    let done = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| crate::credentials::write_private(&part, b"")).and_then(|()| std::fs::remove_file(&part));
    done.map_err(|e| ConnectError::Invalid(format!("Could not write {}: {e}. Nothing was changed.", file.display())))
}

/// Copies the file beside itself under a name that is free, with the same rights.
fn keep(file: &Path, text: &str) -> Result<PathBuf> {
    let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    for n in 1..1000 {
        let copy = file.with_file_name(if n == 1 { format!("{name}.before-{SERVER}") } else { format!("{name}.before-{SERVER}-{n}") });
        if copy.exists() {
            if read(&copy)?.as_deref() == Some(text) {
                return Ok(copy);
            }
            continue;
        }
        return match std::fs::copy(file, &copy) {
            Ok(_) => Ok(copy),
            Err(e) => invalid(format!("Could not keep the old file as {}: {e}. Nothing was changed.", copy.display())),
        };
    }
    invalid(format!("There are too many old copies beside {}.", file.display()))
}

/// Replaces the file in one step and keeps its rights. A new one holds a key, so only the person can read it.
fn write(file: &Path, text: &str) -> Result<()> {
    let done = || -> std::io::Result<()> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let rights = std::fs::metadata(file).ok().map(|m| m.permissions());
        let part = file.with_file_name(format!("{}.{}.part", file.file_name().unwrap_or_default().to_string_lossy(), crate::net::random_hex(4)));
        let result = crate::credentials::write_private(&part, text.as_bytes()).and_then(|()| match rights {
            Some(rights) => std::fs::set_permissions(&part, rights),
            None => Ok(()),
        });
        let result = result.and_then(|()| std::fs::rename(&part, file));
        if result.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        result
    };
    done().map_err(|e| ConnectError::Invalid(format!("Could not write {}: {e}. Nothing was changed.", file.display())))
}

/// Covers keys: ours, and whatever looks like one in the settings of the person.
fn covered(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(at) = rest.find(KEY_PREFIX) {
        out += &rest[..at + KEY_PREFIX.len()];
        out += "…";
        rest = rest[at + KEY_PREFIX.len()..].trim_start_matches(|c: char| c.is_ascii_alphanumeric());
    }
    crate::redact(&(out + rest))
}

/// The lines that differ.
fn compare(old: &str, new: &str) -> Vec<Line> {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let end = a[start..].iter().rev().zip(b[start..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (x, y) = (&a[start..a.len() - end], &b[start..b.len() - end]);
    let line = |mark, number: usize, text: &str| Line { mark, number: start + number + 1, text: covered(text) };
    if x.len() * y.len() > 4_000_000 {
        return x.iter().enumerate().map(|(i, t)| line(Mark::Removed, i, t)).chain(y.iter().enumerate().map(|(i, t)| line(Mark::Added, i, t))).collect();
    }
    // The longest run of lines that both have, counted from the end.
    let wide = y.len() + 1;
    let mut same = vec![0u32; (x.len() + 1) * wide];
    for i in (0..x.len()).rev() {
        for j in (0..y.len()).rev() {
            same[i * wide + j] = if x[i] == y[j] { same[(i + 1) * wide + j + 1] + 1 } else { same[(i + 1) * wide + j].max(same[i * wide + j + 1]) };
        }
    }
    let (mut i, mut j, mut found) = (0, 0, vec![]);
    while i < x.len() || j < y.len() {
        if i < x.len() && j < y.len() && x[i] == y[j] {
            (i, j) = (i + 1, j + 1);
        } else if j == y.len() || (i < x.len() && same[(i + 1) * wide + j] >= same[i * wide + j + 1]) {
            found.push(line(Mark::Removed, i, x[i]));
            i += 1;
        } else {
            found.push(line(Mark::Added, j, y[j]));
            j += 1;
        }
    }
    found
}
