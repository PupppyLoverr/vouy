use serde_json::{Value, json};
use serde::Deserialize;

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Memo {
    pub id: i64,
    pub text: String,
    pub on: bool,
    pub from: String,
    pub at: i64,
    pub project: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Memos {
    #[serde(default = "yes")]
    pub on: bool,
    pub cut: bool,
    pub items: Vec<Memo>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Skill {
    pub id: String,
    pub name: String,
    pub title: String,
    pub about: String,
    pub on: bool,
    #[serde(rename = "where")]
    pub place: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Skills {
    pub count: u32,
    pub total: u32,
    pub cut: bool,
    pub items: Vec<Skill>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct SkillFull {
    pub id: String,
    pub title: String,
    pub about: String,
    pub on: bool,
    pub text: String,
    pub cut: bool,
    pub files: u32,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Helper {
    pub name: String,
    pub title: String,
    pub about: String,
    pub model: Option<String>,
    pub model_title: Option<String>,
    pub effort: Option<String>,
    #[serde(rename = "where")]
    pub place: String,
    pub project: Option<String>,
    pub working: Option<String>,
    pub tools: Option<Vec<String>>,
    pub prompt: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Helpers {
    pub cut: bool,
    pub items: Vec<Helper>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Rule {
    pub id: String,
    pub place: String,
    pub file: String,
    pub lines: u32,
    pub used: bool,
    pub exists: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Rules {
    pub items: Vec<Rule>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct RuleText {
    pub id: String,
    pub text: String,
    pub lines: u32,
    pub cut: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct HookAsk {
    pub project: String,
    pub id: String,
    pub when: String,
    pub event: String,
    pub command: String,
    pub script: Option<String>,
    pub lines: u32,
    pub servers: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Hook {
    pub id: String,
    pub when: String,
    pub event: String,
    pub command: String,
    pub project: Option<String>,
    pub on: bool,
    pub state: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Hooks {
    #[serde(default = "yes")]
    pub on: bool,
    pub asks: Vec<HookAsk>,
    pub items: Vec<Hook>,
    pub problems: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Script {
    pub path: String,
    pub text: String,
    pub lines: u32,
    pub cut: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Connector {
    pub name: String,
    pub title: String,
    pub about: String,
    pub icon: String,
    pub state: String,
    pub tools: u32,
    #[serde(rename = "where")]
    pub place: String,
    pub project: Option<String>,
    pub kind: String,
    pub address: Option<String>,
    #[serde(default = "yes")]
    pub on: bool,
    pub ask: bool,
    pub error: Option<String>,
}

impl Connector {
    pub fn which(&self) -> Value {
        json!({"name": self.name, "project": self.project})
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Popular {
    pub id: String,
    pub title: String,
    pub about: String,
    pub icon: String,
    pub group: String,
    pub can: bool,
    pub added: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Catalogue {
    pub count: u32,
    pub items: Vec<Popular>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Connectors {
    pub count: u32,
    pub items: Vec<Connector>,
    pub popular: Vec<Popular>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Login {
    pub name: String,
    pub url: Option<String>,
    pub state: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Day {
    pub day: i64,
    pub tokens: u64,
    pub cost: f64,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct ModelUse {
    pub model: String,
    pub title: String,
    pub provider: String,
    pub tokens: u64,
    pub cost: f64,
    pub free: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct ProjectUse {
    pub project: String,
    pub tokens: u64,
    pub cost: f64,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Spent {
    pub range: String,
    pub tokens: u64,
    pub input: u64,
    pub output: u64,
    pub cost: f64,
    pub calls: u64,
    pub tasks: u64,
    pub days: Vec<Day>,
    pub top: usize,
    pub models: Vec<ModelUse>,
    pub projects: Vec<ProjectUse>,
    pub cut: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Limit {
    pub title: String,
    pub icon: String,
    pub used: f64,
    pub window: String,
    pub resets: Option<i64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Limits {
    pub items: Vec<Limit>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Old {
    pub session: String,
    pub title: String,
    pub project: String,
    pub updated: i64,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Month {
    pub label: String,
    pub month: String,
    pub tasks: Vec<Old>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Archived {
    pub months: Vec<Month>,
    pub cut: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub id: String,
    pub title: String,
    pub about: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Prefs {
    #[serde(default = "yes")]
    pub can_set: bool,
    pub ask_before: String,
    pub ask_before_title: String,
    pub ask_before_choices: Vec<Choice>,
    pub effort: String,
    pub effort_title: String,
    pub effort_choices: Vec<Choice>,
    pub helpers: u32,
    pub helpers_choices: Vec<u32>,
    pub keep_going: bool,
    pub shorten: bool,
    pub shorten_at: u32,
    pub shorten_choices: Vec<u32>,
    pub several: bool,
    pub computer: bool,
    pub picture: String,
    pub picture_title: String,
    pub picture_choices: Vec<Choice>,
    pub speech: String,
    pub speech_title: String,
    pub speech_choices: Vec<Choice>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Info {
    pub name: String,
    pub version: String,
    pub latest: Option<String>,
    pub update_ready: bool,
    pub can_update: bool,
    pub how: Option<String>,
    pub admin: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Program {
    pub pid: i64,
    pub command: String,
    pub since: i64,
    pub ports: Vec<u32>,
    pub url: Option<String>,
    pub project: Option<String>,
    pub title: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Programs {
    pub items: Vec<Program>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Logs {
    pub text: String,
    pub cut: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Tool {
    pub id: String,
    pub name: String,
    pub chats: u32,
    pub projects: u32,
    pub new: u32,
    pub on: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Scan {
    pub machine: String,
    pub tools: Vec<Tool>,
    pub none: Vec<String>,
    pub running: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Progress {
    pub running: bool,
    pub tool: Option<String>,
    pub done: u32,
    pub total: u32,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Brought {
    pub brought: u32,
    pub skipped: u32,
    pub projects: u32,
}

#[derive(Clone, Debug, Default, Deserialize, serde::Serialize)]
#[serde(default)]
pub struct PetOne {
    pub id: String,
    pub name: String,
    pub look: String,
    pub colour: String,
    pub talk: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct PetComputer {
    pub computer: bool,
    pub computers: u32,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Place {
    pub name: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Places {
    pub projects: Vec<Place>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn strict<T: serde::de::DeserializeOwned>(v: Value) -> T {
        serde_json::from_value(v).expect("the server's answer fits the app")
    }

    #[test]
    fn the_server_answers_fit_the_app() {
        let p: Programs = strict(json!({"items": [{"pid": 28449, "command": "python3 -u stub.py", "since": 1798720183u64, "ports": [8955], "url": "localhost:8955", "project": "stub", "title": "done: hello"}]}));
        let one = &p.items[0];
        assert_eq!((one.pid, one.since, one.ports.clone(), one.url.as_deref(), one.project.as_deref(), one.title.as_deref()), (28449, 1798720183, vec![8955], Some("localhost:8955"), Some("stub"), Some("done: hello")));
        let l: Logs = strict(json!({"text": "12:27:28 Vouy server 0.1.0 on 127.0.0.1:7591\n12:27:40 Connected: probe", "cut": false}));
        assert!(l.text.contains("Connected: probe") && !l.cut);
        let i: Info = strict(json!({"name": "Office Mac mini", "address": "127.0.0.1:7591", "version": "0.0.20", "server": "0.1.0", "engine": "0.0.20", "latest": null, "update_ready": false, "can_update": true, "how": null, "devices": 7, "online": 1, "admin": true, "now": 1798720388u64}));
        assert!(i.admin && i.can_update && i.latest.is_none());
        let u: Spent = strict(json!({"range": "7d", "tokens": 1520000, "input": 1500000, "output": 20000, "cost": 22.5, "calls": 4, "tasks": 2, "days": [{"day": 1798156800u64, "tokens": 0, "cost": 0}], "top": 6, "models": [{"model": "fake-1", "title": "Fake 1", "provider": "custom", "tokens": 0, "cost": 0, "free": false}], "projects": [{"project": "aurora", "tokens": 1520000, "cost": 22.5}], "cut": false}));
        assert_eq!((u.projects[0].project.as_str(), u.projects[0].tokens, u.projects[0].cost, u.models[0].title.as_str()), ("aurora", 1520000, 22.5, "Fake 1"));
        let lim: Limits = strict(json!({"items": [{"title": "ChatGPT", "icon": "openai", "used": 0.62, "window": "5-hour window", "resets": 1767250000}, {"title": "ChatGPT", "icon": "openai", "used": 1, "window": "7-day window", "resets": null}]}));
        assert_eq!((lim.items[0].resets, lim.items[1].resets, lim.items[1].used), (Some(1767250000), None, 1.));
        let c: Catalogue = strict(json!({"count": 42, "q": "git", "items": [{"id": "github", "title": "GitHub", "about": "Issues and pull requests", "icon": "github", "group": "Developer", "can": true, "added": false}]}));
        assert_eq!((c.count, c.items[0].id.as_str(), c.items[0].can, c.items[0].added), (42, "github", true, false));
        let h: Helpers = strict(json!({"cut": false, "items": [{"name": "reviewer", "title": "Reviewer", "about": "Reads diffs", "model": null, "effort": null, "where": "profile", "project": null, "working": "aurora", "tools": null, "prompt": "Review."}]}));
        assert_eq!((h.items[0].working.as_deref(), h.items[0].place.as_str()), (Some("aurora"), "profile"));
        let hook: Hook = strict(json!({"id": "726868146e3a", "when": "When a task is done", "event": "Stop", "command": "say done", "project": "aurora", "on": true, "state": "trusted"}));
        assert_eq!((hook.project.as_deref(), hook.state.as_str()), (Some("aurora"), "trusted"));
        let s: Scan = strict(json!({"machine": "Office Mac mini", "tools": [{"id": "codex", "name": "Codex", "chats": 3, "projects": 1, "new": 3, "on": false, "picked": true}], "none": ["Aider"], "running": false}));
        assert_eq!((s.tools[0].id.as_str(), s.tools[0].on), ("codex", false));
        let pet: PetComputer = strict(json!({"computer": true, "computers": 0}));
        assert!(pet.computer && pet.computers == 0);
    }
}
