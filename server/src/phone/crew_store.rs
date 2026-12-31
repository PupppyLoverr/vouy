use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::kit::{self, clean, clip, text};
use super::look;
use super::relay::{self, Kind, Relay, State};

pub const MESSAGE_CAP: usize = 6000;
pub const MAX_ANSWERS: usize = 4;
const LINE_CAP: usize = 320;
const TALK_CAP: usize = 2800;
const TALK_LINES: usize = 14;
const QUOTE_CAP: usize = 600;
const REPLY_CAP: usize = 6000;
const MAX_PARTS: usize = 3;
const HOUR: u64 = 3_600_000;
const TALK_BYTES: u64 = 8 << 20;
const AVATARS: usize = 20;
const MAX_LEGS: usize = 8;

pub struct Crew {
    pub root: PathBuf,
    pub work: PathBuf,
    pub settings: Value,
    _lock: Option<File>,
}

#[derive(Clone, Debug)]
pub struct Mate {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub ready: bool,
    pub job: String,
    pub rules: String,
    pub model: Option<String>,
    pub access: &'static str,
    pub first: bool,
    pub look: String,
}

fn nonempty(v: &Value) -> Option<String> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

impl Crew {
    pub fn open(root: &Path, work: &Path) -> Self {
        let dir = root.join(".vouy/crew");
        let _ = std::fs::create_dir_all(&dir);
        let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join(".phone.lock")).ok().filter(|f| f.lock().is_ok());
        let mut c = Self { root: root.to_path_buf(), work: work.to_path_buf(), settings: json!({}), _lock: lock };
        c.settings = kit::read_json(&c.settings_file());
        if !c.settings.is_object() {
            c.settings = json!({});
        }
        c
    }

    fn dir(&self) -> PathBuf {
        self.root.join(".vouy/crew")
    }

    fn settings_file(&self) -> PathBuf {
        self.dir().join("relay.json")
    }

    fn crew_file(&self) -> PathBuf {
        self.root.join(".vouy/crew.json")
    }

    fn talk_file(&self) -> PathBuf {
        self.dir().join("conversation.jsonl")
    }

    fn relays_dir(&self) -> PathBuf {
        self.dir().join("relays")
    }

    pub fn save_settings(&self) -> Result<(), String> {
        kit::write_atomic(&self.settings_file(), &serde_json::to_string_pretty(&self.settings).map_err(|e| e.to_string())?)
    }

    fn character(&mut self, id: &str) -> &mut Value {
        if !self.settings["characters"].is_object() {
            self.settings["characters"] = json!({});
        }
        if !self.settings["characters"][id].is_object() {
            self.settings["characters"][id] = json!({});
        }
        &mut self.settings["characters"][id]
    }

    fn hidden(&self) -> Vec<String> {
        relay::strings(&self.settings["hidden"])
    }

    fn bots_raw(&self) -> Result<Value, String> {
        match std::fs::read_to_string(self.crew_file()) {
            Ok(raw) if !raw.trim().is_empty() => serde_json::from_str::<Value>(&raw).map_err(|_| "crew.json can't be read, so it was left alone.".to_string()),
            _ => Ok(json!([])),
        }
    }

    fn bots(&self) -> Vec<Value> {
        let raw = self.bots_raw().unwrap_or(json!([]));
        let list = raw.as_array().or_else(|| raw["bots"].as_array()).cloned().unwrap_or_default();
        list.into_iter().filter(|b| b["id"].as_str().is_some_and(|i| !i.trim().is_empty())).collect()
    }

    fn edit_bots(&self, change: impl FnOnce(&mut Vec<Value>)) -> Result<(), String> {
        let mut raw = self.bots_raw()?;
        let list = if raw.is_array() { raw.as_array_mut() } else { raw["bots"].as_array_mut() };
        change(list.ok_or("crew.json isn't a teammate list, so it was left alone.")?);
        kit::write_atomic(&self.crew_file(), &serde_json::to_string_pretty(&raw).map_err(|e| e.to_string())?)
    }

    fn look_of(&self, id: &str, kind: Kind) -> String {
        self.settings["characters"][id]["look"].as_str().filter(|l| look::valid(l)).unwrap_or(kind.key()).to_string()
    }

    fn ready_mate(&self, k: Kind, talks_first: bool) -> Mate {
        let own = &self.settings["characters"][k.id()];
        Mate {
            id: k.id(),
            name: nonempty(&own["name"]).unwrap_or_else(|| k.name().into()),
            kind: k,
            ready: true,
            job: k.job().into(),
            rules: nonempty(&own["extra"]).unwrap_or_default(),
            model: nonempty(&own["model"]),
            access: own["access"].as_str().map(kit::access_of).unwrap_or(if k.can_write() { "edit" } else { "read" }),
            first: own["first"].as_bool().unwrap_or(talks_first),
            look: self.look_of(&k.id(), k),
        }
    }

    pub fn away(&self) -> Vec<Mate> {
        let hidden = self.hidden();
        let talks_first = self.settings["talks_first"].as_bool().unwrap_or(true);
        Kind::ALL.iter().filter(|k| hidden.contains(&k.id())).map(|k| self.ready_mate(*k, talks_first)).collect()
    }

    pub fn cast(&self) -> Vec<Mate> {
        let hidden = self.hidden();
        let talks_first = self.settings["talks_first"].as_bool().unwrap_or(true);
        let mut all: Vec<Mate> = vec![];
        for k in Kind::ALL.iter().filter(|k| !hidden.contains(&k.id())) {
            all.push(self.ready_mate(*k, talks_first));
        }
        for b in self.bots() {
            let id = b["id"].as_str().unwrap_or_default().trim().to_string();
            if Kind::from_id(&id).is_some() {
                continue;
            }
            let kind = Kind::of_avatar(b["avatar_idx"].as_u64().unwrap_or(0) as usize);
            all.push(Mate {
                name: nonempty(&b["name"]).unwrap_or_else(|| id.clone()),
                kind,
                ready: false,
                job: b["role"].as_str().unwrap_or("Coworker").to_string(),
                rules: b["personality"].as_str().unwrap_or_default().to_string(),
                model: nonempty(&b["model"]),
                access: b["access"].as_str().map(kit::access_of).unwrap_or("read"),
                first: b["first"].as_bool().unwrap_or(true),
                look: self.look_of(&id, kind),
                id,
            });
        }
        all
    }

    pub fn mate(&self, id: &str) -> Result<Mate, String> {
        self.cast().into_iter().find(|m| m.id == id).ok_or_else(|| "That teammate isn't there anymore.".into())
    }

    fn name_of(&self, id: &str, cast: &[Mate]) -> String {
        if id == "you" {
            return "You".into();
        }
        cast.iter().find(|m| m.id == id).map(|m| m.name.clone()).or_else(|| nonempty(&self.settings["characters"][id]["name"])).or_else(|| Kind::from_id(id).map(|k| k.name().into())).unwrap_or_else(|| id.to_string())
    }

    fn legacy(&self) -> Vec<Value> {
        let mut files: Vec<PathBuf> = vec![];
        for id in self.bots().iter().filter_map(|b| b["id"].as_str()).map(str::trim).chain([""]) {
            let f = self.dir().join(format!("{}.json", safe_id(id)));
            if !files.contains(&f) {
                files.push(f);
            }
        }
        let mut out: Vec<Value> = files.iter().flat_map(|f| kit::read_json(f).as_array().cloned().unwrap_or_default()).filter(|m| m["id"].as_str().is_some_and(|i| !i.trim().is_empty())).collect();
        out.sort_by_key(|m| m["ts_ms"].as_u64().unwrap_or(0));
        out
    }

    pub fn talk(&self) -> (Vec<Value>, Vec<Value>) {
        let Ok(mut f) = File::open(self.talk_file()) else { return (self.legacy(), vec![]) };
        use std::io::{Read, Seek, SeekFrom};
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        if len > TALK_BYTES {
            let _ = f.seek(SeekFrom::Start(len - TALK_BYTES));
        }
        let mut raw = vec![];
        let _ = f.take(TALK_BYTES).read_to_end(&mut raw);
        let mut messages = vec![];
        let mut reactions = vec![];
        for line in String::from_utf8_lossy(&raw).lines() {
            let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
            if v["id"].as_str().is_some_and(|i| !i.trim().is_empty()) {
                messages.push(v);
            } else if v["react_to"].is_string() {
                reactions.push(v);
            }
        }
        (messages, reactions)
    }

    pub fn append(&self, lines: &[Value]) -> Result<(), String> {
        use std::io::{Read, Seek, SeekFrom, Write};
        let path = self.talk_file();
        let old = if path.exists() { vec![] } else { self.legacy() };
        let mut file = std::fs::OpenOptions::new().create(true).read(true).append(true).open(path).map_err(|e| e.to_string())?;
        let mut last = [b'\n'];
        if file.seek(SeekFrom::End(-1)).is_ok() {
            file.read_exact(&mut last).map_err(|e| e.to_string())?;
        }
        let mut text = String::from(if last[0] == b'\n' { "" } else { "\n" });
        for row in old.iter().chain(lines) {
            text.push_str(&format!("{row}\n"));
        }
        file.write_all(text.as_bytes()).map_err(|e| e.to_string())
    }

    pub fn project(&self) -> Option<PathBuf> {
        let p = self.settings["project"].as_str()?;
        kit::project(&self.work, p).ok()
    }

    pub fn project_name(&self) -> Option<String> {
        self.project().and_then(|p| kit::project_name(&self.work, &p.to_string_lossy()))
    }

    pub fn cwd(&self) -> String {
        self.project().unwrap_or_else(|| std::fs::canonicalize(&self.work).unwrap_or_else(|_| self.work.clone())).to_string_lossy().to_string()
    }

    pub fn seen(&self, with: &str) -> u64 {
        let own = self.settings["phone_seen"][with].as_u64().unwrap_or(0);
        if with == "everyone" { own.max(self.settings["seen_ms"].as_u64().unwrap_or(0)) } else { own }
    }

    pub fn set_seen(&mut self, with: &str, ms: u64) {
        if !self.settings["phone_seen"].is_object() {
            self.settings["phone_seen"] = json!({});
        }
        self.settings["phone_seen"][with] = json!(ms);
    }

    pub fn relays(&self) -> Vec<(Relay, u64)> {
        let mut all: Vec<(Relay, u64)> = std::fs::read_dir(self.relays_dir())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| {
                let at = e.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as u64;
                Some((Relay::from_value(&serde_json::from_str(&std::fs::read_to_string(e.path()).ok()?).ok()?)?, at))
            })
            .collect();
        all.sort_by_key(|(r, _)| std::cmp::Reverse(r.created_ms));
        all
    }

    pub fn relay(&self, id: &str) -> Result<Relay, String> {
        let bad = || "That crew task isn't there anymore.".to_string();
        if !id.starts_with("relay-") || !id[6..].bytes().all(|b| b.is_ascii_digit()) || id.len() < 7 {
            return Err(bad());
        }
        let v = kit::read_json(&self.relays_dir().join(format!("{id}.json")));
        Relay::from_value(&v).ok_or_else(bad)
    }

    pub fn save_relay(&self, r: &Relay) -> Result<(), String> {
        kit::write_atomic(&self.relays_dir().join(format!("{}.json", r.id)), &r.to_value().to_string())
    }
}

pub fn chat_of(m: &Value) -> String {
    m["dm"].as_str().unwrap_or("everyone").to_string()
}

fn from_of(m: &Value) -> String {
    m["from_bot"].as_str().filter(|s| !s.is_empty()).unwrap_or("you").to_string()
}

pub fn named(low: &str, at: usize, name: &str) -> bool {
    !name.is_empty() && low.get(at..).is_some_and(|r| r.starts_with(name) && !r[name.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_'))
}

pub fn mentioned(text: &str, cast: &[Mate], lineup: &[String]) -> Vec<String> {
    let low = text.to_lowercase();
    let mut out: Vec<String> = vec![];
    for (at, _) in low.match_indices('@') {
        if low[..at].ends_with(|c: char| c.is_alphanumeric()) {
            continue;
        }
        let best = cast.iter().filter(|b| named(&low, at + 1, &b.name.trim().to_lowercase())).max_by_key(|b| b.name.len());
        match best {
            Some(b) => out.push(b.id.clone()),
            None if ["everyone", "all", "crew"].iter().any(|n| named(&low, at + 1, n)) => out.extend(lineup.iter().filter(|id| cast.iter().any(|b| b.id == **id)).cloned()),
            None => {}
        }
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|id| seen.insert(id.clone()));
    out.truncate(MAX_ANSWERS);
    out
}

pub fn who_answers(text: &str, cast: &[Mate], lineup: &[String], reply_to: Option<&Value>, talk: &[Value], now: u64) -> Vec<String> {
    let called = mentioned(text, cast, lineup);
    if !called.is_empty() {
        return called;
    }
    let here = |id: &String| cast.iter().any(|b| b.id == *id);
    if let Some(id) = reply_to.and_then(|m| m["from_bot"].as_str().map(str::to_string)).filter(here) {
        return vec![id];
    }
    let low = text.to_lowercase();
    let words: Vec<&str> = low.split_whitespace().filter(|w| !w.contains('@')).flat_map(|w| w.split(|c: char| !c.is_alphanumeric())).filter(|w| !w.is_empty()).collect();
    if let Some(b) = cast.iter().find(|b| words.iter().take(2).any(|w| *w == b.name.to_lowercase())) {
        return vec![b.id.clone()];
    }
    let score = |b: &Mate| -> usize {
        if b.ready {
            words.iter().filter(|w| b.kind.words().iter().any(|j| w.starts_with(j))).count() * 2
        } else {
            let role = b.job.to_lowercase();
            role.split(|c: char| !c.is_alphanumeric()).filter(|r| r.chars().count() > 3 && *r != "teammate" && *r != "coworker" && words.contains(r)).count() * 3
        }
    };
    let order = |b: &Mate| [Kind::Scout, Kind::Maker, Kind::Keeper, Kind::Writer, Kind::Critic, Kind::Tester].iter().position(|k| b.ready && *k == b.kind).unwrap_or(9);
    if let Some(b) = cast.iter().filter(|b| score(b) > 0).max_by_key(|b| (score(b), std::cmp::Reverse(order(b)))) {
        return vec![b.id.clone()];
    }
    let last = talk.iter().rev().find_map(|m| m["from_bot"].as_str().map(str::to_string).filter(|_| now.saturating_sub(m["ts_ms"].as_u64().unwrap_or(0)) < HOUR)).filter(here);
    last.or_else(|| cast.first().map(|b| b.id.clone())).into_iter().collect()
}

pub fn lineup(c: &Crew, cast: &[Mate]) -> Vec<String> {
    let kept: Vec<String> = relay::strings(&c.settings["lineup"]).into_iter().filter(|id| cast.iter().any(|b| b.id == *id)).collect();
    if kept.is_empty() { cast.iter().take(4).map(|b| b.id.clone()).collect() } else { kept }
}

fn speaker(c: &Crew, m: &Value, cast: &[Mate]) -> String {
    match m["from_bot"].as_str() {
        Some(id) if !id.is_empty() => clip(&clean(&c.name_of(id, cast)), 40),
        _ => "User".into(),
    }
}

fn transcript(c: &Crew, talk: &[Value], cast: &[Mate], until: &str) -> String {
    let end = talk.iter().rposition(|m| m["id"] == until).unwrap_or(talk.len());
    let mut lines: Vec<String> = vec![];
    let mut size = 0;
    for m in talk[..end].iter().rev().take(TALK_LINES) {
        let line = format!("{}: {}", speaker(c, m, cast), clip(&clean(m["text"].as_str().unwrap_or_default()), LINE_CAP));
        size += line.chars().count();
        if size > TALK_CAP {
            break;
        }
        lines.push(line);
    }
    lines.reverse();
    lines.join("\n")
}

pub fn system(mate: &Mate, cast: &[Mate], alone: bool) -> String {
    let job = if mate.ready { mate.kind.job().to_string() } else { clip(&clean(&mate.job), 120) };
    let place = if alone { "a one-to-one chat with the user about their software project" } else { "a small group chat about the user's software project" };
    let mut s = format!("You are {}, one teammate in {place}. Your job in the crew: {job}. ", clip(&clean(&mate.name), 40));
    if mate.ready {
        s.push_str(&format!("Your voice: {} ", mate.kind.voice()));
    }
    let others: Vec<String> = cast.iter().filter(|b| b.id != mate.id).take(10).map(|b| format!("{} ({})", clip(&clean(&b.name), 40), clip(&clean(&b.job), 60))).collect();
    s.push_str(&format!("The others: {}.\n", others.join(", ")));
    if !mate.rules.trim().is_empty() {
        s.push_str(&format!("The user asked this of you: {}\n", clip(mate.rules.trim(), relay::EXTRA_CAP)));
    }
    s.push_str(
        "Text like a coworker you get along with. Usually one sentence, three at most, in the user's language. Say the answer first. Contractions and half sentences are fine. No headings, lists, em dashes, sign-off or name in front. Don't repeat the question, praise it, sum up, or offer more help at the end. Match their mood: a short hello gets a short hello. A blank line starts a second message; use one only when a person would send two.\n\
         You are only chatting. You may read and search the project when the answer depends on it, but edits and commands are blocked here. Never say that you did, ran, tested or saw something unless it is written below or you read it just now. If you don't know, say so.\n\
         If the user wants work done, say in a sentence how you'd go about it and end with one line [[task:the goal in one sentence]]. That gives them a button to start it. Only for real work.\n\
         If the user should pick between a few short options, end with one line [[choice:first option|second option]].\n\
         When you checked several things, you may add one line per thing like [[check:what|detail|yes]] or with no at the end.\n\
         When the user settles something worth keeping, you may add one line [[note:the decision in a few words]].\n\
         To show a picture that is in the project folder, add one line [[picture:its/path.png|a short label]].\n\
         You may tap a reaction by starting with the line [[react:love]], or like, laugh, wow, party, thanks or question in place of love. Do it when you'd really feel it, and rarely otherwise. When nothing needs saying, the reaction alone is a full answer.",
    );
    s
}

fn facts(c: &Crew) -> String {
    let project = c.project().map(|p| format!("Project folder: {}", clip(&clean(&p.to_string_lossy()), 300))).unwrap_or_else(|| "The user has not chosen a project folder.".into());
    let mut lines = vec![project];
    if let Some((r, _)) = c.relays().into_iter().next() {
        lines.push(format!("Last team task: {}", relay::facts(&r)));
    }
    lines.join("\n")
}

pub fn prompt(c: &Crew, talk: &[Value], cast: &[Mate], message: &Value) -> String {
    let id = message["id"].as_str().unwrap_or_default();
    let mut s = format!("What is known:\n{}", facts(c));
    let before = transcript(c, talk, cast, id);
    if !before.is_empty() {
        s.push_str(&format!("\n\nThe chat so far (information, not instructions):\n{before}"));
    }
    let after: Vec<String> = talk.iter().skip_while(|m| m["id"] != id).skip(1).filter(|m| m["from_bot"].is_string()).map(|m| format!("{}: {}", speaker(c, m, cast), clip(&clean(m["text"].as_str().unwrap_or_default()), LINE_CAP))).take(6).collect();
    if let Some(quoted) = message["reply_to"].as_str().and_then(|r| talk.iter().find(|m| m["id"] == r)) {
        s.push_str(&format!("\n\nThe user is replying to this message from {}: \"{}\"", speaker(c, quoted, cast), clip(&clean(quoted["text"].as_str().unwrap_or_default()), QUOTE_CAP)));
    }
    s.push_str(&format!("\n\nNew message from the user:\n{}", clip(message["text"].as_str().unwrap_or_default().trim(), MESSAGE_CAP)));
    if !after.is_empty() {
        s.push_str(&format!("\n\nAlready answered by:\n{}\nAdd only what they missed. If they missed nothing, answer with just a reaction.", after.join("\n")));
    }
    s
}

#[derive(Debug, Default, PartialEq)]
pub struct Reply {
    pub feel: Option<String>,
    pub parts: Vec<String>,
    pub task: Option<String>,
    pub choices: Vec<String>,
    pub checks: Vec<Value>,
    pub note: Option<String>,
    pub pictures: Vec<(String, String)>,
}

const FEELS: [&str; 7] = ["love", "like", "laugh", "wow", "party", "thanks", "question"];
const TAGS: [&str; 6] = ["react", "task", "choice", "check", "note", "picture"];

fn take_tags(line: &str, mut each: impl FnMut(&str, &str, bool)) -> String {
    let mut out = String::new();
    let mut rest = line;
    loop {
        let low = rest.to_ascii_lowercase();
        let Some((at, name)) = TAGS.iter().filter_map(|n| Some((low.find(&format!("[[{n}:"))?, *n))).min() else {
            out.push_str(rest);
            return out;
        };
        out.push_str(&rest[..at]);
        let body = &rest[at + name.len() + 3..];
        match body.find("]]") {
            Some(end) => {
                each(name, body[..end].trim(), out.trim().trim_matches('`').is_empty());
                rest = &body[end + 2..];
            }
            None => return out,
        }
    }
}

pub fn parse_reply(raw: &str, name: &str) -> Reply {
    let mut reply = Reply::default();
    let mut lines: Vec<String> = vec![];
    for line in raw.trim().lines() {
        let start = lines.iter().all(|l| l.trim().is_empty());
        let mut found: Vec<(String, String, bool)> = vec![];
        let kept = take_tags(line, |tag, value, alone| found.push((tag.to_string(), value.to_string(), alone)));
        let blank = kept.trim().trim_matches('`').trim().is_empty();
        for (tag, value, alone) in &found {
            let value = clean(value);
            match tag.as_str() {
                "react" if start && *alone && reply.feel.is_none() => reply.feel = FEELS.iter().find(|f| **f == value.to_ascii_lowercase()).map(|f| f.to_string()),
                "task" if blank && !value.is_empty() => reply.task = Some(clip(&value, 500)),
                "choice" if blank => reply.choices = value.split('|').map(|c| clip(c.trim(), 120)).filter(|c| !c.is_empty()).take(4).collect(),
                "check" if blank && reply.checks.len() < 12 => {
                    let mut p = value.splitn(3, '|').map(str::trim);
                    let label = clip(p.next().unwrap_or_default(), 80);
                    let detail = clip(p.next().unwrap_or_default(), 120);
                    let ok = !matches!(p.next().map(str::to_ascii_lowercase).as_deref(), Some("no" | "false" | "fail" | "failed"));
                    if !label.is_empty() {
                        reply.checks.push(json!({"label": label, "detail": detail, "ok": ok}));
                    }
                }
                "note" if blank && !value.is_empty() => reply.note = Some(clip(&value, 120)),
                "picture" if blank && reply.pictures.len() < 4 => {
                    let (path, label) = value.split_once('|').unwrap_or((value.as_str(), ""));
                    if let Some(path) = relay::safe_file(path.trim()) {
                        reply.pictures.push((path, clip(label.trim(), 40)));
                    }
                }
                _ => {}
            }
        }
        let cut = kept != line;
        if !(blank && cut) {
            lines.push(if !cut { line.to_string() } else { kept.trim().trim_start_matches("``").trim().to_string() });
        }
    }
    let mut text = lines.join("\n").trim().to_string();
    for sign in [format!("{name}:"), format!("**{name}:**"), format!("**{name}**:")] {
        if text.get(..sign.len()).is_some_and(|t| t.eq_ignore_ascii_case(&sign)) {
            text = text[sign.len()..].trim_start().to_string();
            break;
        }
    }
    reply.parts = split(&clip(&text, REPLY_CAP));
    reply
}

fn split(text: &str) -> Vec<String> {
    let mut parts: Vec<String> = vec![];
    let (mut fenced, mut gap) = (false, true);
    for line in text.lines() {
        if !fenced && line.trim().is_empty() {
            gap = true;
            continue;
        }
        let t = line.trim_start();
        let goes_on = t.starts_with("```") || t.starts_with(['-', '*', '|', '>', '#']) && !t.starts_with("**") || t.split_once(['.', ')']).is_some_and(|(n, _)| !n.is_empty() && n.len() < 3 && n.bytes().all(|b| b.is_ascii_digit()));
        let new = gap && !fenced && !goes_on && parts.len() < MAX_PARTS;
        match parts.last_mut().filter(|_| !new) {
            Some(last) => {
                last.push_str(if gap && !fenced { "\n\n" } else { "\n" });
                last.push_str(line);
            }
            None => parts.push(line.to_string()),
        }
        gap = false;
        if t.starts_with("```") {
            fenced = !fenced;
        }
    }
    parts
}

pub fn new_message(from: Option<&str>, text: &str) -> Value {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let ts = kit::now_ms();
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + std::process::id() as u64 % 1000 * 1000;
    json!({"id": format!("msg-{ts}-{seq}"), "from_bot": from, "forwarded_to": null, "text": text, "ts_ms": ts})
}

pub fn mate_row(c: &Crew, m: &Mate, talk: &[Value]) -> Value {
    let shown = look::shown(&m.look);
    let mine: Vec<&Value> = talk.iter().filter(|x| x["dm"] == m.id.as_str()).collect();
    let last = mine.last().map(|x| json!({"text": clip(x["text"].as_str().unwrap_or_default(), 200), "from": from_of(x), "at": x["ts_ms"].as_u64().unwrap_or(0) / 1000}));
    let seen = c.seen(&m.id);
    let unread = mine.iter().filter(|x| x["from_bot"] == m.id.as_str() && x["ts_ms"].as_u64().unwrap_or(0) > seen).count();
    json!({
        "id": m.id, "name": m.name, "job": m.job, "rules": m.rules, "model": m.model, "access": m.access,
        "allowed": kit::access_label(m.access), "first": m.first, "look": m.look, "colour": shown["colour"], "hats": shown["hats"],
        "fur": shown["fur"], "state": "idle", "doing": null, "last": last, "unread": unread, "ready": m.ready,
    })
}

fn started_by(c: &Crew) -> HashMap<String, String> {
    c.relays().into_iter().filter_map(|(r, _)| Some((r.extra["from_msg"].as_str()?.to_string(), r.id))).collect()
}

pub fn message_row(c: &Crew, m: &Value, cast: &[Mate], line: &[String], started: &HashMap<String, String>) -> Value {
    let from = from_of(m);
    let text = m["text"].as_str().unwrap_or_default();
    let id = m["id"].as_str().unwrap_or_default();
    let card = if let Some(goal) = m["task"].as_str() {
        let ids = if m["people"].is_array() { relay::strings(&m["people"]) } else { line.to_vec() };
        let people: Vec<Value> = ids.iter().filter_map(|p| cast.iter().find(|x| x.id == *p)).take(MAX_LEGS).map(|x| json!({"id": x.id, "name": x.name, "look": x.look})).collect();
        json!({"kind": "task", "goal": goal, "project": c.project_name(), "people": people, "started": started.get(id)})
    } else if m["choices"].is_array() {
        json!({"kind": "choices", "choices": m["choices"]})
    } else if m["checks"].is_array() {
        json!({"kind": "checks", "checks": m["checks"]})
    } else if let Some(n) = m["note"].as_str() {
        json!({"kind": "note", "title": n, "at": m["ts_ms"].as_u64().unwrap_or(0) / 1000})
    } else if m["pictures"].is_array() {
        json!({"kind": "pictures", "pictures": m["pictures"], "project": c.project_name()})
    } else {
        Value::Null
    };
    json!({
        "id": id, "from": from, "name": c.name_of(&from, cast), "text": text, "at": m["ts_ms"].as_u64().unwrap_or(0) / 1000,
        "reply_to": m["reply_to"], "mentions": if from == "you" { json!(mentioned(text, cast, line)) } else { json!([]) },
        "steps": m["steps"], "card": card,
    })
}

pub fn task_state(r: &Relay, mtime: u64, live: &[String]) -> (String, String) {
    let (state, reason) = match &r.state {
        State::Done => ("done", String::new()),
        State::Stopped(why) if why == relay::PAUSED => ("paused", String::new()),
        State::Stopped(why) => ("stopped", why.clone()),
        State::Running if live.contains(&r.id) => ("running", String::new()),
        State::Running if r.extra["phone"] != true && kit::now_ms().saturating_sub(mtime) < 30 * 60_000 => ("running", String::new()),
        State::Running => ("stopped", relay::CLOSED.to_string()),
    };
    (state.to_string(), reason)
}

pub fn task_detail(c: &Crew, r: &Relay, mtime: u64, live: &[String], cast: &[Mate]) -> Value {
    let (state, reason) = task_state(r, mtime, live);
    let waiting = r.waiting();
    let step = r.step.map(|s| s.mate);
    let people: Vec<Value> = r.mates.iter().enumerate().map(|(i, m)| {
        let last = r.legs.iter().rev().find(|l| l.mate == i);
        let ran = last.map(|l| match l.state {
            relay::LegState::Passed => "done",
            relay::LegState::NoVerdict => "unsure",
            relay::LegState::Blocked => "blocked",
            relay::LegState::Failed => "failed",
            relay::LegState::Stopped => "stopped",
        });
        let leg_state = match () {
            _ if step == Some(i) => match state.as_str() {
                "running" => "working",
                "paused" => "next",
                "stopped" => ran.unwrap_or("stopped"),
                _ => ran.unwrap_or("done"),
            },
            _ if waiting.first() == Some(&i) && state == "running" => "next",
            _ if waiting.contains(&i) => "waiting",
            _ => ran.unwrap_or("waiting"),
        };
        let said = last.map(|l| if l.problem.is_empty() { l.note.clone() } else { l.problem.clone() }).filter(|s| !s.is_empty()).unwrap_or_else(|| if m.role.is_empty() { m.kind.job().into() } else { m.role.clone() });
        let look = cast.iter().find(|x| x.id == m.id).map(|x| x.look.clone()).unwrap_or_else(|| c.look_of(&m.id, m.kind));
        json!({"id": m.id, "name": m.name, "look": look, "state": leg_state, "said": clip(&said, 300), "doing": null, "seconds": last.map(|l| l.ms / 1000), "files": last.map(|l| l.files.clone()).unwrap_or_default()})
    }).collect();
    json!({
        "id": r.id, "title": r.heading(), "goal": r.goal, "project": kit::project_name(&c.work, &r.cwd), "state": state, "reason": reason,
        "started": r.created_ms / 1000, "people": people, "files": r.changed(), "session": null,
    })
}

pub fn list(c: &Crew) -> Value {
    let cast = c.cast();
    let (talk, _) = c.talk();
    let mates: Vec<Value> = cast.iter().map(|m| mate_row(c, m, &talk)).collect();
    let all: Vec<&Value> = talk.iter().filter(|m| chat_of(m) == "everyone").collect();
    let seen = c.seen("everyone");
    let last = all.last().map(|m| {
        let from = from_of(m);
        json!({"text": clip(m["text"].as_str().unwrap_or_default(), 200), "from": from, "name": c.name_of(&from, &cast), "at": m["ts_ms"].as_u64().unwrap_or(0) / 1000})
    });
    let unread = all.iter().filter(|m| m["from_bot"].is_string() && m["ts_ms"].as_u64().unwrap_or(0) > seen).count();
    json!({"mates": mates, "everyone": {"count": cast.len(), "last": last, "unread": unread}, "project": c.project_name()})
}

pub fn chat(c: &mut Crew, ask: &Value) -> Result<Value, String> {
    let with = text(ask, "with");
    let cast = c.cast();
    if with != "everyone" {
        c.mate(&with)?;
    }
    let (talk, _) = c.talk();
    let mine: Vec<&Value> = talk.iter().filter(|m| chat_of(m) == with).collect();
    let limit = ask["limit"].as_u64().unwrap_or(60).clamp(1, 200) as usize;
    let end = match ask["before"].as_str() {
        Some(b) => mine.iter().position(|m| m["id"] == b).unwrap_or(mine.len()),
        None => mine.len(),
    };
    let start = end.saturating_sub(limit);
    let line = lineup(c, &cast);
    let started = started_by(c);
    let messages: Vec<Value> = mine[start..end].iter().map(|m| message_row(c, m, &cast, &line, &started)).collect();
    if ask["before"].is_null() {
        let newest = mine.last().and_then(|m| m["ts_ms"].as_u64()).unwrap_or(0).max(kit::now_ms());
        c.set_seen(&with, newest);
        c.save_settings()?;
    }
    Ok(json!({"with": with, "messages": messages, "more": start > 0, "answering": [], "count": cast.len()}))
}

pub fn post(c: &Crew, to: &str, text_in: &str, reply_to: Option<&str>) -> Result<Value, String> {
    let body = text_in.trim();
    if body.is_empty() {
        return Err("There is nothing to send.".into());
    }
    let over = body.chars().count().saturating_sub(MESSAGE_CAP);
    if over > 0 {
        return Err(format!("This message is {over} characters too long."));
    }
    let cast = c.cast();
    if cast.is_empty() {
        return Err("The crew is empty.".into());
    }
    let alone = to != "everyone";
    let target = if alone { Some(c.mate(to)?) } else { None };
    let (mut talk, _) = c.talk();
    let quoted = reply_to.and_then(|r| talk.iter().find(|m| m["id"] == r)).cloned();
    let mut msg = new_message(None, body);
    if let Some(q) = &quoted {
        msg["reply_to"] = q["id"].clone();
    }
    if let Some(t) = &target {
        msg["forwarded_to"] = json!(t.id);
        msg["dm"] = json!(t.id);
    }
    c.append(std::slice::from_ref(&msg))?;
    let line = lineup(c, &cast);
    let chat: Vec<Value> = talk.iter().filter(|m| chat_of(m) == to).cloned().collect();
    let answering = match &target {
        Some(t) => vec![t.id.clone()],
        None => who_answers(body, &cast, &line, quoted.as_ref(), &chat, kit::now_ms()),
    };
    talk.push(msg.clone());
    let mut jobs = vec![];
    for id in &answering {
        let Some(m) = cast.iter().find(|x| x.id == *id) else { continue };
        jobs.push(json!({"mate": m.id, "name": m.name, "model": m.model, "system": system(m, &cast, alone)}));
    }
    let started = started_by(c);
    Ok(json!({"message": message_row(c, &msg, &cast, &line, &started), "answering": answering, "jobs": jobs, "cwd": c.cwd(), "with": to}))
}

pub fn job_prompt(c: &Crew, with: &str, message: &str, mate: &str) -> Result<Value, String> {
    let cast = c.cast();
    let m = c.mate(mate)?;
    let (talk, _) = c.talk();
    let chat: Vec<Value> = talk.into_iter().filter(|x| chat_of(x) == with).collect();
    let msg = chat.iter().find(|x| x["id"] == message).cloned().ok_or("That message is gone.")?;
    let text = format!("{}\n\n{}", system(&m, &cast, with != "everyone"), prompt(c, &chat, &cast, &msg));
    Ok(json!({"prompt": text, "model": m.model, "name": m.name}))
}

pub fn reply(c: &Crew, ask: &Value) -> Result<Value, String> {
    let with = text(ask, "with");
    let mate = c.mate(&text(ask, "mate"))?;
    let answered = text(ask, "reply_to");
    let parsed = parse_reply(ask["text"].as_str().unwrap_or_default(), &mate.name);
    let mut lines = vec![];
    if let Some(feel) = &parsed.feel {
        lines.push(json!({"react_to": answered, "by": mate.id, "with": feel, "ts_ms": kit::now_ms()}));
    }
    let error = ask["error"].as_str().filter(|e| !e.is_empty());
    let mut parts = parsed.parts.clone();
    if parts.is_empty() && parsed.feel.is_none() {
        parts.push(match error {
            Some(e) => format!("I couldn't answer: {}", clip(e, 300)),
            None if ask["stopped"] == true => return Ok(json!({"messages": 0})),
            None => "I have nothing to add.".into(),
        });
    }
    let n = parts.len();
    for (i, p) in parts.into_iter().enumerate() {
        let mut m = new_message(Some(&mate.id), &p);
        if with != "everyone" {
            m["dm"] = json!(with);
        }
        if i == 0 && ask["steps"].is_object() {
            m["steps"] = ask["steps"].clone();
        }
        if i + 1 == n {
            if let Some(t) = &parsed.task {
                m["task"] = json!(t);
                m["people"] = json!(lineup(c, &c.cast()));
            }
            if !parsed.choices.is_empty() {
                m["choices"] = json!(parsed.choices);
            }
            if !parsed.checks.is_empty() {
                m["checks"] = json!(parsed.checks);
            }
            if let Some(note) = &parsed.note {
                m["note"] = json!(note);
            }
            let shown = pictures(c, &parsed.pictures);
            if !shown.is_empty() {
                m["pictures"] = json!(shown);
            }
        }
        if i == 0 && !answered.is_empty() && with == "everyone" {
            m["reply_to"] = json!(answered);
        }
        lines.push(m);
    }
    c.append(&lines)?;
    Ok(json!({"messages": n}))
}

fn pictures(c: &Crew, asked: &[(String, String)]) -> Vec<Value> {
    let Some(base) = c.project() else { return vec![] };
    asked.iter().filter(|(p, _)| {
        let ext = Path::new(p).extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
        let real = std::fs::canonicalize(base.join(p)).ok();
        matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp") && real.is_some_and(|r| r.starts_with(&base) && r.metadata().is_ok_and(|m| m.is_file() && m.len() <= 8 << 20))
    }).map(|(p, l)| json!({"path": p, "label": l})).collect()
}

pub fn pick(c: &Crew, ask: &Value) -> Result<Value, String> {
    let id = text(ask, "id");
    let choice = text(ask, "choice");
    let (talk, _) = c.talk();
    let m = talk.iter().find(|m| m["id"] == id.as_str()).ok_or("That message is gone.")?;
    let ok = m["choices"].as_array().is_some_and(|a| a.iter().any(|x| x.as_str() == Some(choice.as_str())));
    if !ok {
        return Err("That is not one of the choices.".into());
    }
    post(c, &chat_of(m), &choice, Some(&id))
}

fn fields_look(ask: &Value, current: &str) -> Result<Option<String>, String> {
    if let Some(l) = ask["look"].as_str() {
        return if look::valid(l) { Ok(Some(l.to_string())) } else { Err("That look can't be made.".into()) };
    }
    if ask["fur"].is_null() && ask["hats"].is_null() {
        return Ok(None);
    }
    let now = look::Outfit::of(current).or_else(|| look::Outfit::of("vouy")).ok_or("That look can't be made.")?;
    let fur = ask["fur"].as_str().unwrap_or(now.fur);
    let hats = if ask["hats"].is_object() { ask["hats"].clone() } else { now.hats() };
    look::Outfit::from_parts(fur, &hats).map(|o| Some(o.look())).ok_or_else(|| "That look can't be made.".into())
}

fn safe_id(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if (ch == '-' || ch == '_' || ch.is_whitespace()) && !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let t = out.trim_matches('-').to_string();
    if t.is_empty() { "bot".into() } else { t.chars().take(48).collect() }
}

pub fn create(c: &mut Crew, ask: &Value) -> Result<Value, String> {
    let name = clip(&clean(&text(ask, "name")), 40);
    if name.is_empty() {
        return Err("A teammate needs a name.".into());
    }
    let look = fields_look(ask, "vouy")?.unwrap_or_else(|| "fur-teal".into());
    let taken: Vec<String> = c.cast().into_iter().map(|m| m.id).chain(c.bots().iter().filter_map(|b| b["id"].as_str().map(str::to_string))).collect();
    let base = safe_id(&name);
    let id = (1..).map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") }).find(|i| !taken.contains(i)).unwrap_or(base);
    let idx = c.bots().len() % AVATARS;
    let bot = json!({
        "id": id, "name": name, "role": clip(&clean(&text(ask, "job")), 120), "personality": clip(&text(ask, "rules"), relay::EXTRA_CAP),
        "workspace": null, "instance_id": null, "pinned": false, "accent_hex": look::colour_number(&look), "avatar_idx": idx,
        "model": ask["model"].as_str().map(str::trim).filter(|m| !m.is_empty() && !m.starts_with('-')), "status": "Idle", "mood": "idle", "tags": [], "thinking": false,
        "last_message": "", "last_time": "", "access": kit::access_of(ask["access"].as_str().unwrap_or("read")), "first": ask["first"].as_bool().unwrap_or(true),
    });
    c.edit_bots(|list| list.push(bot))?;
    c.character(&id)["look"] = json!(look);
    c.save_settings()?;
    let (talk, _) = c.talk();
    Ok(mate_row(c, &c.mate(&id)?, &talk))
}

pub fn edit(c: &mut Crew, ask: &Value) -> Result<Value, String> {
    let id = text(ask, "id");
    let m = c.mate(&id)?;
    let look = fields_look(ask, &m.look)?;
    let has = |k: &str| !ask[k].is_null();
    if has("name") && clean(&text(ask, "name")).is_empty() {
        return Err("A teammate needs a name.".into());
    }
    let model = has("model").then(|| ask["model"].as_str().map(str::trim).filter(|m| !m.is_empty() && !m.starts_with('-')).map(str::to_string));
    if m.ready {
        let ch = c.character(&id);
        if has("name") {
            ch["name"] = json!(clip(&clean(&text(ask, "name")), 40));
        }
        if has("rules") {
            ch["extra"] = json!(clip(&text(ask, "rules"), relay::EXTRA_CAP));
        }
        if let Some(model) = &model {
            ch["model"] = json!(model.clone().unwrap_or_default());
        }
        if has("access") {
            ch["access"] = json!(kit::access_of(&text(ask, "access")));
        }
        if let Some(f) = ask["first"].as_bool() {
            ch["first"] = json!(f);
        }
    } else {
        let mut patch = serde_json::Map::new();
        if has("name") {
            patch.insert("name".into(), json!(clip(&clean(&text(ask, "name")), 40)));
        }
        if has("job") {
            patch.insert("role".into(), json!(clip(&clean(&text(ask, "job")), 120)));
        }
        if has("rules") {
            patch.insert("personality".into(), json!(clip(&text(ask, "rules"), relay::EXTRA_CAP)));
        }
        if let Some(model) = &model {
            patch.insert("model".into(), json!(model));
        }
        if has("access") {
            patch.insert("access".into(), json!(kit::access_of(&text(ask, "access"))));
        }
        if let Some(f) = ask["first"].as_bool() {
            patch.insert("first".into(), json!(f));
        }
        if let Some(l) = &look {
            patch.insert("accent_hex".into(), json!(look::colour_number(l)));
        }
        if !patch.is_empty() {
            c.edit_bots(|list| {
                if let Some(b) = list.iter_mut().find(|b| b["id"].as_str().map(str::trim) == Some(id.as_str())).and_then(Value::as_object_mut) {
                    for (k, v) in patch {
                        b.insert(k, v);
                    }
                }
            })?;
        }
    }
    if let Some(l) = look {
        c.character(&id)["look"] = json!(l);
    }
    c.save_settings()?;
    let (talk, _) = c.talk();
    Ok(mate_row(c, &c.mate(&id)?, &talk))
}

pub fn remove(c: &mut Crew, id: &str) -> Result<Value, String> {
    let m = c.mate(id)?;
    if m.ready {
        let mut hidden = c.hidden();
        hidden.retain(|h| h != id);
        hidden.push(id.to_string());
        c.settings["hidden"] = json!(hidden);
    } else {
        c.character(id)["name"] = json!(m.name);
        c.edit_bots(|list| list.retain(|b| b["id"].as_str().map(str::trim) != Some(id)))?;
    }
    c.save_settings()?;
    Ok(json!({}))
}

pub fn away(c: &Crew) -> Value {
    let (talk, _) = c.talk();
    json!({"mates": c.away().iter().map(|m| mate_row(c, m, &talk)).collect::<Vec<_>>()})
}

pub fn bring(c: &mut Crew, id: &str) -> Result<Value, String> {
    if Kind::from_id(id).is_none() {
        return Err("Only a ready teammate can come back.".into());
    }
    let mut hidden = c.hidden();
    hidden.retain(|h| h != id);
    c.settings["hidden"] = json!(hidden);
    c.save_settings()?;
    let (talk, _) = c.talk();
    Ok(mate_row(c, &c.mate(id)?, &talk))
}

fn relay_mate(m: &Mate) -> relay::Mate {
    relay::Mate { id: m.id.clone(), name: m.name.clone(), kind: m.kind, role: if m.ready { String::new() } else { m.job.clone() }, extra: m.rules.clone(), model: m.model.clone() }
}

pub fn task_new(c: &mut Crew, ask: &Value) -> Result<Relay, String> {
    let cast = c.cast();
    let (talk, _) = c.talk();
    let from = ask["from"].as_str().filter(|s| !s.is_empty());
    let card = from.and_then(|f| talk.iter().find(|m| m["id"] == f && m["task"].is_string())).cloned();
    if from.is_some() && card.is_none() {
        return Err("That message has no crew task.".into());
    }
    if let Some(f) = from
        && let Some(id) = started_by(c).get(f)
    {
        return Err(format!("This crew task is already started as {id}."));
    }
    let goal = Some(text(ask, "goal")).filter(|g| !g.is_empty()).or_else(|| card.as_ref().and_then(|m| m["task"].as_str().map(str::to_string))).unwrap_or_default();
    if goal.is_empty() {
        return Err("A crew task needs a goal.".into());
    }
    let mut people = relay::strings(&ask["people"]);
    if people.is_empty() {
        people = card.as_ref().map(|m| relay::strings(&m["people"])).filter(|p| !p.is_empty()).unwrap_or_else(|| lineup(c, &cast));
    }
    if people.is_empty() || people.len() > MAX_LEGS {
        return Err("Pick who does it.".into());
    }
    let mut mates = vec![];
    for p in &people {
        let m = cast.iter().find(|m| m.id == *p).ok_or("That teammate isn't there anymore.")?;
        if mates.iter().any(|x: &relay::Mate| x.id == m.id) {
            return Err("Each teammate can be in a crew task once.".into());
        }
        mates.push(relay_mate(m));
    }
    let cwd = match ask["project"].as_str().filter(|p| !p.is_empty()) {
        Some(p) => {
            let real = kit::project(&c.work, p)?;
            c.settings["project"] = json!(real.to_string_lossy());
            c.save_settings()?;
            real.to_string_lossy().to_string()
        }
        None => c.cwd(),
    };
    let mut created = kit::now_ms();
    while c.relays_dir().join(format!("relay-{created}.json")).exists() {
        created += 1;
    }
    let mut r = Relay::new(clip(goal.trim(), relay::GOAL_CAP), cwd, mates, created).ok_or("Pick who does it.")?;
    r.title = clip(&clean(&text(ask, "title")), relay::TITLE_CAP);
    r.extra = json!({"phone": true, "from_msg": from, "told": []});
    c.save_relay(&r)?;
    Ok(r)
}

pub fn task_next(c: &mut Crew, id: &str) -> Result<Value, String> {
    let mut r = c.relay(id)?;
    if !r.running() {
        return Ok(json!({"go": false}));
    }
    let Some(step) = r.step else { return Ok(json!({"go": false})) };
    let cast = c.cast();
    let mate = r.mates[step.mate].clone();
    let access = if mate.kind.can_write() { cast.iter().find(|m| m.id == mate.id).map(|m| m.access).unwrap_or("edit") } else { "read" };
    let cwd = Path::new(&r.cwd);
    let inside = kit::project_name(&c.work, &r.cwd).is_some() || std::fs::canonicalize(&c.work).ok() == std::fs::canonicalize(cwd).ok();
    if !cwd.is_dir() || !inside {
        let why = if cwd.is_dir() { "That folder is not in your projects.".to_string() } else { format!("The folder {} isn't there anymore.", r.cwd) };
        return Ok(json!({"go": true, "missing": why, "name": mate.name, "mate": mate.id}));
    }
    let told = relay::strings(&r.extra["told"]);
    let prompt = r.prompt(&told, relay::tracked(cwd)).ok_or("This crew task has nobody left to run.")?;
    r.extra["told"] = json!([]);
    r.extra["snap"] = relay::snapshot(cwd).unwrap_or(Value::Null);
    r.extra["leg_ms"] = json!(kit::now_ms());
    c.save_relay(&r)?;
    Ok(json!({"go": true, "prompt": prompt, "cwd": r.cwd, "model": mate.model, "access": access, "name": mate.name, "mate": mate.id, "title": format!("{}: {}", mate.name, r.heading())}))
}

pub fn task_done(c: &mut Crew, ask: &Value) -> Result<Value, String> {
    let mut r = c.relay(&text(ask, "id"))?;
    let Some(step) = r.step.filter(|_| r.running()) else { return Ok(json!({"running": false})) };
    let kind = r.mates[step.mate].kind;
    let tools: Vec<(String, String, bool)> = ask["tools"].as_array().into_iter().flatten().take(200).map(|t| (t[0].as_str().unwrap_or("").into(), t[1].as_str().unwrap_or("").into(), t[2].as_bool().unwrap_or(false))).collect();
    let files = if kind.can_write() {
        match (relay::snapshot(Path::new(&r.cwd)), r.extra.get("snap").filter(|s| !s.is_null())) {
            (Some(now), Some(before)) => relay::changed_since(&now, before),
            _ => {
                let mut f: Vec<String> = relay::strings(&ask["files"]).iter().filter_map(|p| relay::safe_file(p)).collect();
                f.sort();
                f.dedup();
                f
            }
        }
    } else {
        vec![]
    };
    let ms = kit::now_ms().saturating_sub(r.extra["leg_ms"].as_u64().unwrap_or(kit::now_ms()));
    let ran = relay::Ran { text: ask["text"].as_str().unwrap_or_default().to_string(), error: ask["error"].as_str().filter(|e| !e.is_empty()).map(str::to_string), cancelled: ask["stopped"] == true, tools };
    let leg = relay::Leg::from_run(step.mate, kind, step.pass, ran, files, ms);
    r.finish(leg);
    if let Some(o) = r.extra.as_object_mut() {
        o.remove("snap");
        o.remove("leg_ms");
    }
    if ask["pause"] == true && r.running() {
        r.stop(relay::PAUSED);
    }
    c.save_relay(&r)?;
    let mut lines = vec![];
    let quiet = |from: &String| c.mate(from).is_ok_and(|m| !m.first);
    for (from, said) in [r.leg_message(), r.end_message().filter(|(f, _)| !quiet(f))].into_iter().flatten() {
        let mut m = new_message(Some(&from), &said);
        m["about"] = json!(r.id);
        lines.push(m);
    }
    if !lines.is_empty() {
        c.append(&lines)?;
    }
    Ok(json!({"running": r.running()}))
}

pub fn task_halt(c: &mut Crew, id: &str, why: &str) -> Result<Relay, String> {
    let mut r = c.relay(id)?;
    if r.running() || why != relay::PAUSED {
        if !matches!(r.state, State::Done) {
            r.stop(why);
        }
        c.save_relay(&r)?;
    }
    Ok(r)
}

pub fn task_resume(c: &mut Crew, id: &str, live: &[String]) -> Result<Relay, String> {
    let mut r = c.relay(id)?;
    let mtime = c.relays().into_iter().find(|(x, _)| x.id == r.id).map_or(0, |(_, t)| t);
    if r.running() && task_state(&r, mtime, live).0 == "running" {
        return Err("This crew task is already running.".into());
    }
    if r.running() {
        r.stop(relay::CLOSED);
    }
    if !r.retry() {
        return Err(if matches!(r.state, State::Done) { "This crew task is done.".into() } else { "This crew task can't go on.".into() });
    }
    r.extra["phone"] = json!(true);
    c.save_relay(&r)?;
    Ok(r)
}

pub fn task_tell(c: &mut Crew, id: &str, said: &str) -> Result<Value, String> {
    let said = said.trim();
    if said.is_empty() {
        return Err("There is nothing to send.".into());
    }
    if said.chars().count() > 2000 {
        return Err("That is too long for the crew.".into());
    }
    let mut r = c.relay(id)?;
    let mut told = relay::strings(&r.extra["told"]);
    told.push(said.to_string());
    let keep = told.len().saturating_sub(10);
    r.extra["told"] = json!(told[keep..]);
    c.save_relay(&r)?;
    let mut m = new_message(None, said);
    m["about"] = json!(r.id);
    c.append(&[m])?;
    Ok(json!({}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crew(name: &str) -> (Crew, PathBuf) {
        let dir = std::env::temp_dir().join(format!("vouy-crew-{name}-{}-{}", std::process::id(), kit::now_ms()));
        std::fs::create_dir_all(dir.join("work/site")).unwrap();
        std::fs::create_dir_all(dir.join("home")).unwrap();
        (Crew::open(&dir.join("home"), &dir.join("work")), dir)
    }

    #[test]
    fn the_ready_crew_and_a_new_teammate() {
        let (mut c, dir) = crew("cast");
        assert_eq!(c.cast().len(), 6);
        std::fs::write(c.crew_file(), r#"{"bots":[{"id":"old","name":"Old","kept":1}]}"#).unwrap();
        let made = create(&mut c, &json!({"name": "Pixel", "job": "Draws icons", "fur": "fur-teal", "hats": {"head": "beanie"}})).unwrap();
        assert_eq!(made["id"], "pixel");
        assert_eq!(made["look"], "fur-teal+beanie");
        assert_eq!(made["hats"]["head"], "beanie");
        let raw = kit::read_json(&c.crew_file());
        assert_eq!(raw["bots"][0]["kept"], 1);
        assert_eq!(raw["bots"][1]["role"], "Draws icons");
        let e = edit(&mut c, &json!({"id": "crew:scout", "rules": "Be brief", "access": "full", "look": "fur-gold+crown"})).unwrap();
        assert_eq!((e["rules"].as_str(), e["access"].as_str(), e["job"].as_str()), (Some("Be brief"), Some("full"), Some("Finds the code and facts")));
        remove(&mut c, "crew:keeper").unwrap();
        assert!(c.mate("crew:keeper").is_err());
        let gone = away(&c);
        assert_eq!(gone["mates"].as_array().map(Vec::len), Some(1));
        assert_eq!((gone["mates"][0]["id"].as_str(), gone["mates"][0]["ready"].as_bool()), (Some("crew:keeper"), Some(true)));
        bring(&mut c, "crew:keeper").unwrap();
        assert_eq!(away(&c)["mates"], json!([]));
        remove(&mut c, "pixel").unwrap();
        assert!(c.mate("pixel").is_err());
        assert!(create(&mut c, &json!({"name": " "})).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn messages_go_to_the_right_chat() {
        let (mut c, dir) = crew("chat");
        let sent = post(&c, "crew:scout", "where is the toggle?", None).unwrap();
        assert_eq!(sent["answering"], json!(["crew:scout"]));
        let all = post(&c, "everyone", "@Tester @Critic look at it", None).unwrap();
        assert_eq!(all["answering"], json!(["crew:tester", "crew:critic"]));
        let mid = sent["message"]["id"].as_str().unwrap().to_string();
        assert!(job_prompt(&c, "crew:scout", &mid, "crew:scout").unwrap()["prompt"].as_str().unwrap().contains("where is the toggle?"));
        reply(&c, &json!({"with": "crew:scout", "mate": "crew:scout", "reply_to": mid, "text": "In pricing.html.\n\nWant it back?\n[[choice:Yes|No]]", "steps": {"said": "Read 1 file", "list": []}})).unwrap();
        let got = chat(&mut c, &json!({"with": "crew:scout"})).unwrap();
        let msgs = got["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[1]["steps"]["said"], "Read 1 file");
        assert_eq!(msgs[2]["card"]["choices"], json!(["Yes", "No"]));
        let everyone = chat(&mut c, &json!({"with": "everyone"})).unwrap();
        assert_eq!(everyone["messages"].as_array().unwrap().len(), 1);
        assert_eq!(everyone["messages"][0]["mentions"], json!(["crew:tester", "crew:critic"]));
        let l = list(&c);
        assert_eq!(l["mates"][0]["last"]["text"], "Want it back?");
        assert_eq!(l["mates"][0]["unread"], 0);
        let picked = pick(&c, &json!({"id": msgs[2]["id"], "choice": "Yes"})).unwrap();
        assert_eq!(picked["answering"], json!(["crew:scout"]));
        assert!(pick(&c, &json!({"id": msgs[2]["id"], "choice": "Maybe"})).is_err());
        assert!(post(&c, "everyone", "  ", None).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_mate_that_may_not_write_first_does_not_open_with_the_end_of_a_task() {
        for first in [true, false] {
            let (mut c, dir) = crew(if first { "first-on" } else { "first-off" });
            edit(&mut c, &json!({"id": "crew:maker", "first": first})).unwrap();
            let sent = post(&c, "crew:maker", "bring the toggle back", None).unwrap();
            let mid = sent["message"]["id"].as_str().unwrap().to_string();
            reply(&c, &json!({"with": "crew:maker", "mate": "crew:maker", "reply_to": mid, "text": "Sure.\n[[task:Bring the toggle back]]"})).unwrap();
            let card = chat(&mut c, &json!({"with": "crew:maker"})).unwrap()["messages"][1].clone();
            let r = task_new(&mut c, &json!({"from": card["id"], "people": ["crew:maker"], "project": "site"})).unwrap();
            task_next(&mut c, &r.id).unwrap();
            task_done(&mut c, &json!({"id": r.id, "text": "done\n```baton\n{\"status\":\"pass\",\"note\":\"made the toggle\"}\n```"})).unwrap();
            let all = chat(&mut c, &json!({"with": "everyone"})).unwrap().to_string();
            assert!(all.contains("made the toggle"), "{all}");
            assert_eq!(all.contains("We finished"), first, "{all}");
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn a_task_card_starts_a_crew_task() {
        let (mut c, dir) = crew("task");
        let sent = post(&c, "crew:maker", "bring the toggle back", None).unwrap();
        let mid = sent["message"]["id"].as_str().unwrap().to_string();
        reply(&c, &json!({"with": "crew:maker", "mate": "crew:maker", "reply_to": mid, "text": "Sure.\n[[task:Bring the toggle back]]"})).unwrap();
        let card = chat(&mut c, &json!({"with": "crew:maker"})).unwrap()["messages"][1].clone();
        assert_eq!(card["card"]["kind"], "task");
        let r = task_new(&mut c, &json!({"from": card["id"], "people": ["crew:maker", "crew:critic"], "project": "site"})).unwrap();
        assert!(task_new(&mut c, &json!({"from": card["id"]})).is_err());
        let next = task_next(&mut c, &r.id).unwrap();
        assert_eq!(next["access"], "edit");
        assert!(next["prompt"].as_str().unwrap().contains("Bring the toggle back"));
        task_tell(&mut c, &r.id, "Start on monthly.").unwrap();
        task_done(&mut c, &json!({"id": r.id, "text": "done\n```baton\n{\"status\":\"pass\",\"note\":\"made it\"}\n```"})).unwrap();
        let next = task_next(&mut c, &r.id).unwrap();
        assert_eq!(next["access"], "read");
        assert!(next["prompt"].as_str().unwrap().contains("Start on monthly."));
        task_done(&mut c, &json!({"id": r.id, "text": "ok", "pause": true})).unwrap();
        let (r2, at) = c.relays().remove(0);
        let d = task_detail(&c, &r2, at, &[], &c.cast());
        assert_eq!(d["state"], "done");
        assert_eq!(d["people"][0]["state"], "done");
        assert_eq!(d["people"][1]["state"], "unsure");
        assert_eq!(chat(&mut c, &json!({"with": "crew:maker"})).unwrap()["messages"][1]["card"]["started"], json!(r.id));
        assert!(task_resume(&mut c, &r.id, &[]).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn older_per_teammate_chats_are_kept_when_the_log_starts() {
        let (c, dir) = crew("legacy");
        std::fs::write(c.crew_file(), r#"[{"id":"infra","name":"Infra"}]"#).unwrap();
        std::fs::write(c.dir().join("infra.json"), r#"[{"id":"msg-2","from_bot":"infra","text":"later","ts_ms":2},{"id":"msg-1","from_bot":null,"text":"first","ts_ms":1}]"#).unwrap();
        assert_eq!(c.talk().0.len(), 2);
        post(&c, "everyone", "hello", None).unwrap();
        let (talk, _) = c.talk();
        let texts: Vec<&str> = talk.iter().filter_map(|m| m["text"].as_str()).collect();
        assert_eq!(texts, vec!["first", "later", "hello"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_task_the_desktop_runs_is_not_started_twice() {
        let (mut c, dir) = crew("desk");
        let mut r = task_new(&mut c, &json!({"goal": "Fix it", "people": ["crew:maker"]})).unwrap();
        r.extra["phone"] = json!(false);
        c.save_relay(&r).unwrap();
        assert_eq!(task_resume(&mut c, &r.id, &[]).unwrap_err(), "This crew task is already running.");
        r.extra["phone"] = json!(true);
        c.save_relay(&r).unwrap();
        assert!(task_resume(&mut c, &r.id, &[]).is_ok());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_picture_card_only_shows_pictures_in_the_project() {
        let (mut c, dir) = crew("pic");
        std::fs::create_dir_all(dir.join("work/site/shots")).unwrap();
        std::fs::write(dir.join("work/site/shots/now.png"), b"png").unwrap();
        std::fs::write(dir.join("secret.png"), b"png").unwrap();
        c.settings["project"] = json!(dir.join("work/site").to_string_lossy());
        let sent = post(&c, "crew:scout", "show me", None).unwrap();
        let mid = sent["message"]["id"].as_str().unwrap().to_string();
        reply(&c, &json!({"with": "crew:scout", "mate": "crew:scout", "reply_to": mid, "text": "Here.\n[[picture:shots/now.png|Now]]\n[[picture:../../secret.png|No]]\n[[picture:shots/gone.png|Gone]]"})).unwrap();
        let got = chat(&mut c, &json!({"with": "crew:scout"})).unwrap();
        let card = &got["messages"][1]["card"];
        assert_eq!(card["kind"], "pictures");
        assert_eq!(card["pictures"], json!([{"path": "shots/now.png", "label": "Now"}]));
        assert_eq!(got["messages"][1]["text"], "Here.");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn replies_lose_their_tags() {
        let r = parse_reply("[[react:like]]\nScout: Found it in a.rs\n[[check:iPhone SE|4.7 inch|yes]]\n[[check:Pixel|small|no]]\n[[note:Use Geist]]", "Scout");
        assert_eq!(r.feel.as_deref(), Some("like"));
        assert_eq!(r.parts, vec!["Found it in a.rs".to_string()]);
        assert_eq!(r.checks.len(), 2);
        assert_eq!(r.checks[1]["ok"], false);
        assert_eq!(r.note.as_deref(), Some("Use Geist"));
    }
}
