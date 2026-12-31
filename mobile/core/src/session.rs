use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::Value;

const MARK: char = '\u{1e}';
const OUTPUT: usize = 20_000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Diff {
    pub path: String,
    pub old: Option<String>,
    pub new: String,
    #[serde(default)]
    pub at: u32,
}

fn place(diffs: &mut [Diff], locations: &Value) {
    let lines: Vec<u32> = locations.as_array().into_iter().flatten().map(|l| l["line"].as_u64().map_or(0, |n| n.min(u64::from(u32::MAX)) as u32)).collect();
    if lines.len() == diffs.len() || diffs.len() == 1 {
        diffs.iter_mut().zip(lines).for_each(|(d, at)| d.at = at);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Call {
    pub id: String,
    pub name: String,
    pub title: String,
    pub kind: String,
    pub status: String,
    pub input: Value,
    pub output: String,
    pub diffs: Vec<Diff>,
    pub locations: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub text: String,
    pub status: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Sending {
    Sent,
    Waiting,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    User { text: String, pictures: u32, key: Option<String>, sending: Sending },
    Agent { text: String },
    Thought { text: String, secs: Option<u32> },
    Tool(Call),
    Plan(Vec<Step>),
    Notice { severity: String, title: String, detail: Option<String> },
    Error { text: String },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Item {
    pub id: i64,
    pub rev: u64,
    pub mid: Option<String>,
    pub kind: Kind,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Choice {
    pub value: String,
    pub name: String,
    pub group: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ConfigOption {
    pub id: String,
    pub name: String,
    pub category: String,
    pub current: String,
    pub choices: Vec<Choice>,
}

#[derive(Serialize, Deserialize)]
pub struct Session {
    pub items: Vec<Item>,
    pub rev: u64,
    next: i64,
    first: i64,
    pub title: Option<String>,
    pub options: Vec<ConfigOption>,
    pub commands: Vec<(String, String)>,
    pub usage: Option<(u64, u64)>,
    pub recovery: Option<String>,
    pub running: bool,
    #[serde(skip)]
    thinking: Option<Instant>,
    #[serde(skip)]
    step: Option<String>,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            rev: 1,
            next: 1,
            first: 0,
            title: None,
            options: Vec::new(),
            commands: Vec::new(),
            usage: None,
            recovery: None,
            running: false,
            thinking: None,
            step: None,
        }
    }
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn text_of(content: &Value) -> String {
    match content {
        Value::Array(all) => all.iter().map(text_of).collect(),
        Value::Object(_) if content["type"] == "resource_link" => content["name"].as_str().or(content["uri"].as_str()).unwrap_or_default().into(),
        Value::Object(_) => s(&content["text"]),
        _ => String::new(),
    }
}

fn tool_text(content: &Value) -> String {
    content.as_array().into_iter().flatten().filter(|c| c["type"] == "content").map(|c| text_of(&c["content"])).collect()
}

fn tool_diffs(content: &Value) -> Vec<Diff> {
    content.as_array().into_iter().flatten().filter(|c| c["type"] == "diff")
        .map(|c| Diff { path: s(&c["path"]), old: c["oldText"].as_str().map(str::to_string), new: s(&c["newText"]), at: 0 })
        .collect()
}

fn input_diffs(kind: &str, input: &Value) -> Vec<Diff> {
    if kind != "edit" {
        return vec![];
    }
    let path = s(input.get("path").or_else(|| input.get("file_path")).unwrap_or(&Value::Null));
    let pair = |v: &Value| Some(Diff { path: path.clone(), old: Some(v["old_string"].as_str()?.into()), new: v["new_string"].as_str()?.into(), at: 0 });
    if let Some(list) = input["edits"].as_array() {
        return list.iter().filter_map(pair).collect();
    }
    if let Some(content) = input["content"].as_str() {
        return vec![Diff { path, old: None, new: content.into(), at: 0 }];
    }
    pair(input).into_iter().collect()
}

pub fn visible(raw: &str) -> &str {
    let mut text = raw.trim();
    loop {
        let tags = ["environment_context", "environmentcontext", "pasted_content", "pastedcontent", "ide_opened_file", "vouy-command", "vouy-checkpoint", "system-reminder", "user_instructions"];
        let Some(tag) = tags.into_iter().find(|tag| text.strip_prefix('<').and_then(|s| s.strip_prefix(tag)).is_some_and(|rest| rest.starts_with(['>', ' ', '\n']))) else { break };
        let Some((_, rest)) = text.split_once(&format!("</{tag}>")) else { return "" };
        text = rest.trim();
    }
    text.split_once("## My request:").map_or(text, |(_, rest)| rest.trim())
}

fn clip(text: &mut String) {
    if text.len() > OUTPUT {
        let mut at = text.len() - OUTPUT;
        while !text.is_char_boundary(at) {
            at += 1;
        }
        text.replace_range(..at, "");
    }
}

pub fn options_of(list: &Value) -> Vec<ConfigOption> {
    let choice = |v: &Value, group: Option<String>| {
        let value = s(&v["value"]);
        Choice { name: v["name"].as_str().map_or_else(|| value.clone(), str::to_string), value, group }
    };
    list.as_array().into_iter().flatten().map(|o| ConfigOption {
        id: s(&o["id"]),
        name: s(&o["name"]),
        category: s(&o["category"]),
        current: s(&o["currentValue"]),
        choices: o["options"].as_array().into_iter().flatten().flat_map(|c| match c["options"].as_array() {
            Some(group) => {
                let label = c["name"].as_str().or(c["group"].as_str()).map(str::to_string);
                group.iter().map(|g| choice(g, label.clone())).collect::<Vec<_>>()
            }
            None => vec![choice(c, c["group"].as_str().map(str::to_string))],
        }).collect(),
    }).collect()
}

impl Session {
    pub fn touch(&mut self) -> u64 {
        self.rev += 1;
        self.rev
    }

    fn push(&mut self, kind: Kind, mid: Option<String>) {
        let (id, rev) = (self.next, self.touch());
        self.next += 1;
        self.items.push(Item { id, rev, mid, kind });
    }

    pub fn error(&mut self, text: &str) {
        self.push(Kind::Error { text: text.into() }, None);
    }

    fn rest_thoughts(&mut self) {
        let secs = self.thinking.take().map(|t| t.elapsed().as_secs() as u32);
        let rev = self.rev + 1;
        for item in self.items.iter_mut().rev().take(4) {
            if let Kind::Thought { secs: slot @ None, .. } = &mut item.kind {
                *slot = Some(secs.unwrap_or(0));
                item.rev = rev;
                self.rev = rev;
            }
        }
    }

    pub fn start_turn(&mut self) {
        self.running = true;
        self.touch();
    }

    pub fn end_turn(&mut self) {
        self.rest_thoughts();
        self.running = false;
        self.recovery = None;
        let rev = self.touch();
        for item in &mut self.items {
            if let Kind::Tool(c) = &mut item.kind
                && matches!(c.status.as_str(), "pending" | "in_progress")
            {
                c.status = "completed".into();
                item.rev = rev;
            }
        }
    }

    pub fn queue(&mut self, text: &str, pictures: u32, key: &str) {
        self.push(Kind::User { text: text.into(), pictures, key: Some(key.into()), sending: Sending::Waiting }, None);
    }

    pub fn mark(&mut self, key: &str, to: Sending) {
        let rev = self.rev + 1;
        for item in &mut self.items {
            if let Kind::User { key: Some(k), sending, .. } = &mut item.kind
                && k == key && *sending != to
            {
                *sending = to;
                item.rev = rev;
                self.rev = rev;
            }
        }
    }

    pub fn forget(&mut self, key: &str) {
        self.items.retain(|i| !matches!(&i.kind, Kind::User { key: Some(k), .. } if k == key));
        self.touch();
    }

    fn append_agent(&mut self, text: String, mid: Option<String>) {
        self.rest_thoughts();
        let rev = self.touch();
        if let Some(last) = self.items.last_mut()
            && let Kind::Agent { text: t } = &mut last.kind
            && (mid.is_none() || last.mid.is_none() || last.mid == mid)
        {
            t.push_str(&text);
            last.mid = last.mid.take().or(mid);
            last.rev = rev;
        } else if !text.is_empty() {
            self.push(Kind::Agent { text }, mid);
        }
    }

    fn append_thought(&mut self, text: &str) {
        let rev = self.touch();
        if let Some(last) = self.items.last_mut()
            && let Kind::Thought { text: t, secs: None } = &mut last.kind
        {
            t.push_str(text);
            last.rev = rev;
        } else if !text.trim().is_empty() {
            self.thinking = Some(Instant::now());
            self.push(Kind::Thought { text: text.into(), secs: None }, None);
        }
    }

    fn thought(&mut self, text: &str) {
        let mut pieces = text.split(MARK);
        let first = pieces.next().unwrap_or_default();
        match &mut self.step {
            Some(step) => step.push_str(first),
            None => self.append_thought(first),
        }
        for piece in pieces {
            match self.step.take() {
                None => self.step = Some(piece.into()),
                Some(step) => {
                    if let Ok(u) = serde_json::from_str::<Value>(&step) {
                        self.apply(&u);
                    }
                    self.append_thought(piece);
                }
            }
        }
    }

    fn user(&mut self, u: &Value) {
        let extra = &u["_meta"]["vouy"];
        let text = visible(&text_of(&u["content"])).to_string();
        let mid = u["messageId"].as_str().map(str::to_string);
        if let Some(key) = extra["key"].as_str() {
            if let Some(at) = self.items.iter().position(|i| matches!(&i.kind, Kind::User { key: Some(k), .. } if k == key)) {
                let mut item = self.items.remove(at);
                item.rev = self.touch();
                if let Kind::User { sending, .. } = &mut item.kind {
                    *sending = Sending::Sent;
                }
                self.items.push(item);
            } else {
                let pictures = extra["pictures"].as_u64().unwrap_or(0) as u32;
                self.push(Kind::User { text, pictures, key: Some(key.into()), sending: Sending::Sent }, mid);
            }
            return;
        }
        if text.is_empty() && u["content"]["type"] != "image" {
            return;
        }
        let last = self.items.iter().rev().take(200).find_map(|i| if let Kind::User { text, .. } = &i.kind { Some(text) } else { None });
        if self.running && last == Some(&text) {
            return;
        }
        let rev = self.touch();
        if let Some(item) = self.items.last_mut()
            && let Kind::User { text: t, pictures, key: None, .. } = &mut item.kind
            && item.mid == mid && mid.is_some()
        {
            t.push_str(&text);
            *pictures += u32::from(u["content"]["type"] == "image");
            item.rev = rev;
            return;
        }
        let pictures = u32::from(u["content"]["type"] == "image");
        self.push(Kind::User { text, pictures, key: None, sending: Sending::Sent }, mid);
    }

    fn plan(&mut self, steps: Vec<Step>) {
        if steps.is_empty() {
            return;
        }
        let rev = self.touch();
        if let Some(item) = self.items.iter_mut().rev().take_while(|i| !matches!(i.kind, Kind::User { .. })).find(|i| matches!(i.kind, Kind::Plan(_))) {
            item.kind = Kind::Plan(steps);
            item.rev = rev;
        } else {
            self.push(Kind::Plan(steps), None);
        }
    }

    fn plan_of(input: &Value) -> Vec<Step> {
        input["plan"].as_array().into_iter().flatten().filter_map(|e| {
            Some(Step { text: e["step"].as_str().filter(|t| !t.is_empty())?.into(), status: e["status"].as_str().unwrap_or("pending").into() })
        }).collect()
    }

    pub fn apply(&mut self, u: &Value) {
        match u["sessionUpdate"].as_str().unwrap_or_default() {
            "agent_message_chunk" => {
                self.step = None;
                self.append_agent(text_of(&u["content"]), u["messageId"].as_str().map(str::to_string));
            }
            "agent_thought_chunk" => self.thought(&text_of(&u["content"])),
            "user_message_chunk" => self.user(u),
            "tool_call" => {
                self.rest_thoughts();
                if u["name"] == "update_plan" {
                    return self.plan(Self::plan_of(&u["rawInput"]));
                }
                let id = u["toolCallId"].as_str().map_or_else(|| format!("tool-{}", self.next), str::to_string);
                let kind = u["kind"].as_str().unwrap_or("other").to_string();
                let mut call = Call {
                    id: id.clone(),
                    name: s(&u["name"]),
                    title: u["title"].as_str().or(u["name"].as_str()).unwrap_or("Tool").into(),
                    status: u["status"].as_str().unwrap_or("pending").into(),
                    input: u["rawInput"].clone(),
                    output: tool_text(&u["content"]),
                    diffs: tool_diffs(&u["content"]),
                    locations: u["locations"].as_array().into_iter().flatten().filter_map(|l| l["path"].as_str().map(str::to_string)).collect(),
                    kind,
                };
                if call.diffs.is_empty() {
                    call.diffs = input_diffs(&call.kind, &call.input);
                }
                place(&mut call.diffs, &u["locations"]);
                clip(&mut call.output);
                let rev = self.touch();
                match self.items.iter_mut().rev().find(|i| matches!(&i.kind, Kind::Tool(c) if c.id == id)) {
                    Some(item) => {
                        item.kind = Kind::Tool(call);
                        item.rev = rev;
                    }
                    None => self.push(Kind::Tool(call), None),
                }
            }
            "tool_call_update" => {
                if u["name"] == "update_plan" {
                    return self.plan(Self::plan_of(&u["rawInput"]));
                }
                let rev = self.touch();
                let Some(id) = u["toolCallId"].as_str() else { return };
                let Some(item) = self.items.iter_mut().rev().find(|i| matches!(&i.kind, Kind::Tool(c) if c.id == id)) else { return };
                item.rev = rev;
                let Kind::Tool(c) = &mut item.kind else { return };
                if let Some(t) = u["title"].as_str() {
                    c.title = t.into();
                }
                if let Some(t) = u["status"].as_str() {
                    c.status = t.into();
                }
                if !u["rawInput"].is_null() {
                    c.input = u["rawInput"].clone();
                    if c.diffs.is_empty() {
                        c.diffs = input_diffs(&c.kind, &c.input);
                    }
                }
                if !u["content"].is_null() {
                    let text = tool_text(&u["content"]);
                    if matches!(c.status.as_str(), "completed" | "failed") && !text.is_empty() {
                        c.output = text;
                    } else {
                        c.output.push_str(&text);
                    }
                    clip(&mut c.output);
                    let diffs = tool_diffs(&u["content"]);
                    if !diffs.is_empty() {
                        c.diffs = diffs;
                    }
                }
                if c.status == "failed" {
                    c.diffs.clear();
                }
                place(&mut c.diffs, &u["locations"]);
                if let Some(l) = u["locations"].as_array() {
                    c.locations = l.iter().filter_map(|l| l["path"].as_str().map(str::to_string)).collect();
                }
            }
            "plan" => self.plan(u["entries"].as_array().into_iter().flatten().map(|e| Step { text: s(&e["content"]), status: e["status"].as_str().unwrap_or("pending").into() }).collect()),
            "available_commands_update" => self.commands(&u["availableCommands"]),
            "config_option_update" => self.set_options(&u["configOptions"]),
            "session_info_update" => {
                if let Some(t) = u["title"].as_str().map(visible).filter(|t| !t.is_empty()) {
                    self.title = Some(t.into());
                    self.touch();
                }
                let rec = &u["_meta"]["vouy"]["modelResponseRecovery"];
                if rec.is_object() {
                    self.recovery = matches!(rec["state"].as_str(), Some("waiting" | "retrying")).then(|| s(&rec["message"]));
                    self.touch();
                }
            }
            "usage_update" => if let (Some(used), Some(size)) = (u["used"].as_u64(), u["size"].as_u64()) {
                self.usage = Some((used, size));
                self.touch();
            },
            "notice" => self.push(Kind::Notice { severity: u["severity"].as_str().unwrap_or("info").into(), title: s(&u["title"]), detail: u["detail"].as_str().map(str::to_string) }, None),
            "current_mode_update" => if let Some(m) = u["currentModeId"].as_str() {
                if let Some(o) = self.options.iter_mut().find(|o| o.category == "mode") {
                    o.current = m.into();
                }
                self.touch();
            },
            _ => {}
        }
    }

    pub fn commands(&mut self, list: &Value) {
        self.commands = list.as_array().into_iter().flatten().map(|c| (s(&c["name"]), s(&c["description"]))).filter(|c| !c.0.is_empty()).collect();
        self.touch();
    }

    pub fn set_options(&mut self, list: &Value) {
        if list.as_array().is_some_and(|l| !l.is_empty()) {
            self.options = options_of(list);
            self.touch();
        }
    }

    pub fn older(&mut self, updates: &[Value]) {
        let mut page = Session::default();
        for u in updates {
            page.apply(u.get("update").unwrap_or(u));
        }
        page.rest_thoughts();
        let rev = self.touch();
        let mut items = page.items;
        for item in items.iter_mut().rev() {
            self.first -= 1;
            item.id = self.first;
            item.rev = rev;
        }
        items.append(&mut self.items);
        self.items = items;
    }

    pub fn fresh(&self) -> Self {
        let waiting = self.items.iter().filter(|i| i.waits()).cloned().collect();
        Self { items: waiting, rev: self.rev + 1, next: self.next, title: self.title.clone(), options: self.options.clone(), commands: self.commands.clone(), usage: self.usage, ..Self::default() }
    }
}

impl Item {
    pub fn waits(&self) -> bool {
        matches!(&self.kind, Kind::User { sending: Sending::Waiting | Sending::Failed, .. })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn play(list: &[Value]) -> Session {
        let mut s = Session { running: true, ..Default::default() };
        list.iter().for_each(|u| s.apply(u));
        s
    }

    #[test]
    fn updates_become_items() {
        let s = play(&[
            json!({"sessionUpdate": "user_message_chunk", "messageId": "hub-k", "content": {"type": "text", "text": "hi"}, "_meta": {"vouy": {"key": "k"}}}),
            json!({"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "hi"}}),
            json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": "hm"}}),
            json!({"sessionUpdate": "agent_message_chunk", "messageId": "m", "content": {"type": "text", "text": "a"}}),
            json!({"sessionUpdate": "agent_message_chunk", "messageId": "m", "content": {"type": "text", "text": "b"}}),
            json!({"sessionUpdate": "tool_call", "toolCallId": "t", "kind": "edit", "title": "Edit", "status": "in_progress", "rawInput": {"path": "a.rs", "old_string": "x", "new_string": "y"}}),
            json!({"sessionUpdate": "tool_call_update", "toolCallId": "t", "status": "completed", "content": [{"type": "content", "content": {"type": "text", "text": "ok"}}]}),
            json!({"sessionUpdate": "agent_message_chunk", "messageId": "n", "content": {"type": "text", "text": "c"}}),
            json!({"sessionUpdate": "plan", "entries": [{"content": "one", "status": "pending"}]}),
            json!({"sessionUpdate": "plan", "entries": [{"content": "one", "status": "completed"}]}),
        ]);
        assert_eq!(s.items.len(), 6);
        assert!(matches!(&s.items[1].kind, Kind::Thought { secs: Some(_), .. }));
        assert_eq!(s.items[2].kind, Kind::Agent { text: "ab".into() });
        assert!(matches!(&s.items[3].kind, Kind::Tool(c) if c.output == "ok" && c.diffs[0].new == "y"));
        assert!(matches!(&s.items[5].kind, Kind::Plan(p) if p[0].status == "completed"));
    }

    #[test]
    fn a_waiting_message_becomes_the_sent_one() {
        let mut s = Session::default();
        s.queue("hello", 0, "k");
        let mut s = s.fresh();
        s.apply(&json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "old"}}));
        assert!(matches!(&s.items[0].kind, Kind::User { sending: Sending::Waiting, .. }));
        s.apply(&json!({"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "hello"}, "_meta": {"vouy": {"key": "k"}}}));
        assert_eq!(s.items.len(), 2);
        assert!(matches!(&s.items[1].kind, Kind::User { sending: Sending::Sent, .. }));
    }

    #[test]
    fn older_pages_go_on_top() {
        let mut s = play(&[json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "new"}})]);
        s.older(&[
            json!({"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "<system-reminder>x</system-reminder>q"}}),
            json!({"update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "old"}}}),
        ]);
        let ids: Vec<i64> = s.items.iter().map(|i| i.id).collect();
        assert_eq!(ids, [-2, -1, 1]);
        assert!(matches!(&s.items[0].kind, Kind::User { text, .. } if text == "q"));
    }
}
