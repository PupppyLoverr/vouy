use serde::Deserialize;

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
    pub on: bool,
    pub ask: bool,
    pub error: Option<String>,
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

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct PetOne {
    pub id: String,
    pub name: String,
    pub look: String,
    pub colour: String,
    pub talk: String,
    pub computer: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Pets {
    pub pets: Vec<PetOne>,
    pub most: u32,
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
