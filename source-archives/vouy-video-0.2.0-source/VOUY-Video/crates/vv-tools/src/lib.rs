//! Everything an agent can do in the editor. The MCP server, the assistant in the app and the command line share these tools.

mod alone;
pub mod args;
pub mod assistant;
mod changes;
mod describe;
pub mod director;
mod files;
mod fit;
pub mod follow;
mod host;
mod long;
mod pictures;
mod serve;
mod start;
mod tools;

pub use alone::{FilmOffer, Keeper, only_reads};
pub use fit::{MOST_ROOM, ROOM};
pub use host::{AgentHost, Entry};
pub use serve::{Door, Reception, door_keys};
pub use start::{FolderAsk, Grant, Sheet, Terms};
pub use tools::{Listed, fill};

use args::{Args, Clock, Spec};
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use vv_ai::Plan;
use vv_connect::activity::Log;
use vv_connect::client::Manager;
use vv_connect::credentials::Store;
use vv_connect::identity::Identities;
use vv_connect::permissions::{Approvals, Origin, Question, Rule, Scope, real_path, visible};
use vv_connect::providers::Provider;
use vv_core::editor::EditError;
use vv_core::{Command, Editor, Id, Outcome, Project, Sequence};
use vv_engine::{Folders, JobInfo, Seen, Session};
use vv_mcp::{Annotations, Answer, CallContext, Content, InputRequest, Pause, Tool, ToolResult};

/// The open session with its connections, permissions and activity record.
pub struct App {
    pub session: Arc<Session>,
    pub credentials: Arc<Store>,
    pub approvals: Arc<Approvals>,
    pub activity: Arc<Log>,
    pub servers: Arc<Manager>,
    pub providers: Vec<Arc<dyn Provider>>,
    /// True when a window can show questions to the user.
    interactive: bool,
    /// Without a window, what an agent makes is kept and offered to the person later.
    pub(crate) alone: std::sync::atomic::AtomicBool,
    /// Plans with the project they were made for.
    plans: Mutex<VecDeque<(String, Plan, Arc<Project>)>>,
    counter: Mutex<u64>,
    /// What an agent wanted to show while the person was busy.
    hint: Mutex<Option<Hint>>,
    /// The agent that started the playback that runs now.
    played_by: Arc<Mutex<Option<String>>>,
    /// The agents that the person made, with their keys.
    pub identities: Arc<Identities>,
    /// The questions that new agents raised, and what the person gave each for its job.
    pub(crate) starts: Arc<start::Starts>,
    /// What the person has selected, as the window last told it.
    focus: Mutex<Option<vv_ai::Focus>>,
    /// Which tools a caller gets listed: the small first set, or all.
    listed: Mutex<Listed>,
    /// The groups of tools that each caller opened.
    opened: Mutex<BTreeMap<String, BTreeSet<&'static str>>>,
    /// How long a call waits for the person before it says that it still waits.
    patience: Mutex<Duration>,
    /// Which order of words a caller read at which revision: who, project, sequence, revision and what names the order.
    words_read: Mutex<VecDeque<(String, u64, Id, u64, u64)>>,
    /// What each caller knows of the open film.
    pub(crate) films: Arc<changes::Films>,
    pub(crate) tools_changed: Mutex<Vec<Arc<dyn Fn() + Send + Sync>>>,
    _follow: vv_engine::Subscription,
}

/// Something an agent wanted to show while the person played or dragged. Nothing was moved; the window can offer it.
#[derive(Clone, Debug, PartialEq)]
pub struct Hint {
    pub who: String,
    /// One sentence for the person.
    pub text: String,
    pub focus: vv_ai::Focus,
}

impl App {
    /// `interactive` is true when a window shows permission questions.
    pub fn start(folders: Folders, interactive: bool) -> Result<Arc<App>, String> {
        let _ = std::fs::create_dir_all(&folders.config);
        let session = Session::new(folders.clone());
        if interactive {
            session.set_window();
        }
        let credentials = Arc::new(Store::open(folders.config.clone()));
        let approvals = Arc::new(Approvals::default());
        approvals.set_interactive(interactive);
        let activity = Arc::new(Log::default());
        activity.set_file(Some(folders.data.join("activity.jsonl")));
        let servers = Arc::new(Manager::open(folders.config.join("mcp.json"), credentials.clone()).map_err(|e| e.to_string())?);
        let providers = vv_connect::providers::all(credentials.clone());
        approvals.set_open_project(session.project_id());
        let played_by: Arc<Mutex<Option<String>>> = Arc::default();
        let identities = Arc::new(Identities::open(&credentials));
        // A name that the person gave to a key is taken before anyone connects, so nobody gets it by claiming it.
        for card in identities.list() {
            let known = session.expect_agent(&card.name, Some(&format!("agent:{}", card.id)));
            session.paint_agent(&known.name, card.colour);
        }
        let starts: Arc<start::Starts> = Arc::default();
        let films: Arc<changes::Films> = Arc::default();
        let (a, s, played, st, told) = (approvals.clone(), Arc::downgrade(&session), played_by.clone(), starts.clone(), films.clone());
        let follow = session.subscribe(move |e| {
            if matches!(e, vv_engine::Event::Opened) {
                st.forget();
                told.forget();
            }
            if matches!(e, vv_engine::Event::Opened | vv_engine::Event::Saved { .. })
                && let Some(s) = s.upgrade()
            {
                a.set_project_folder(s.path().and_then(|p| p.parent().map(Path::to_path_buf)));
                // Questions about the project that was open before must not be answered for this one.
                a.set_open_project(s.project_id());
            }
            if matches!(e, vv_engine::Event::Opened | vv_engine::Event::Playing { playing: false }) {
                *played.lock() = None;
            }
        });
        Ok(Arc::new(App {
            session,
            credentials,
            approvals,
            activity,
            servers,
            providers,
            interactive,
            alone: Default::default(),
            plans: Mutex::default(),
            counter: Mutex::new(0),
            hint: Mutex::default(),
            played_by,
            identities,
            starts,
            focus: Mutex::default(),
            listed: Mutex::new(if std::env::var("VOUY_VIDEO_TOOLS").is_ok_and(|v| v == "all") { Listed::All } else { Listed::First }),
            opened: Mutex::default(),
            patience: Mutex::new(Duration::from_secs(25)),
            words_read: Mutex::default(),
            films,
            tools_changed: Mutex::default(),
            _follow: follow,
        }))
    }

    /// What an agent last wanted to show while the person was busy, if they have not looked at it yet.
    pub fn hint(&self) -> Option<Hint> {
        self.hint.lock().clone()
    }

    /// Takes the hint, for a window that shows it or goes there.
    pub fn take_hint(&self) -> Option<Hint> {
        self.hint.lock().take()
    }

    /// Definitions of the tools for agents and the assistant, without the ones that only the person may use.
    pub fn tools(&self) -> Vec<Tool> {
        tools::all().iter().filter(|t| !PERSON_ONLY.contains(&t.name)).map(ToolDef::listed).collect()
    }

    /// Definitions of all tools, with the person's own.
    pub fn all_tools(&self) -> Vec<Tool> {
        tools::all().iter().map(ToolDef::listed).collect()
    }

    /// Sets which tools agents get listed. Every tool can be found with tool_find and run by name either way.
    pub fn set_listed(&self, listed: Listed) {
        *self.listed.lock() = listed;
    }

    /// The tools that `who` gets listed: all of them, or the small first set with the groups that it opened.
    pub fn tools_for(&self, who: &str) -> Vec<Tool> {
        if who == PERSON {
            return self.all_tools();
        }
        if *self.listed.lock() == Listed::All {
            return self.tools();
        }
        let opened = self.opened.lock().get(who).cloned().unwrap_or_default();
        tools::all().iter().filter(|t| !PERSON_ONLY.contains(&t.name) && (tools::FIRST.contains(&t.name) || opened.contains(tools::group_of(t.name)))).map(ToolDef::listed).collect()
    }

    /// Adds a group of tools to the list of one caller. True when the list changed.
    pub(crate) fn open_group(&self, who: &str, group: &'static str) -> bool {
        let new = self.opened.lock().entry(who.to_owned()).or_default().insert(group);
        if new {
            let told = self.tools_changed.lock().clone();
            told.iter().for_each(|f| f());
        }
        new
    }

    /// Tells what the person has selected. A window calls this when the selection changes; agents read it with work_status.
    pub fn set_person_focus(&self, focus: Option<vv_ai::Focus>) {
        *self.focus.lock() = focus;
    }

    pub fn person_focus(&self) -> Option<vv_ai::Focus> {
        self.focus.lock().clone()
    }

    /// How long a call waits for the person before it answers that it still waits. 25 seconds unless changed.
    pub fn set_patience(&self, patience: Duration) {
        *self.patience.lock() = patience;
    }

    pub(crate) fn patience(&self) -> Duration {
        *self.patience.lock()
    }

    /// An agent's job is over: what the person gave it for the job ends with it.
    pub(crate) fn job_ended(&self, who: &str) {
        self.starts.end(who);
    }

    pub(crate) fn all_jobs_ended(&self) {
        self.starts.forget();
    }

    /// Gives an agent the folders, the budget and the services of these terms, for a hand-over that the person began.
    pub(crate) fn give(&self, who: &str, terms: &Terms) {
        self.starts.give(who, terms);
    }

    /// Runs one tool for the user, the assistant or an agent. `who` is shown in the activity list and next to edits.
    pub fn call(&self, who: &str, name: &str, arguments: &Value, call: &CallContext) -> ToolResult {
        let mut result = self.run(who, name, arguments, call, None);
        // What the person did meanwhile comes with whatever the agent asked for, once.
        let news = if who == PERSON || call.client_gone() { vec![] } else { self.news(who, &result) };
        let foreign = foreign(name, arguments);
        // Material from files and other people is marked for everyone but the person, and no answer is longer than its room.
        let room = arguments.get("max_chars").and_then(Value::as_u64).map_or(ROOM, |n| (n as usize).clamp(2_000, MOST_ROOM));
        let skip = arguments.get("skip").and_then(Value::as_u64).unwrap_or(0) as usize;
        let words = news.iter().map(|m| m.len() + 4).sum::<usize>();
        fit::fit(&mut result, room.saturating_sub(words).max(1_000), skip, tools::all().iter().any(|t| t.name == name && t.kind == Kind::Read));
        if !news.is_empty() {
            match result.structured.as_mut().filter(|v| v.is_object() && !foreign) {
                Some(v) => v["messages"] = json!(news),
                None => result.news.push(format!("Messages from V-O-U-Y VIDEO: {}", news.join(" "))),
            }
        }
        // What the tools say about themselves is no material.
        if who != PERSON && name != "tool_find" {
            fit::mark(&mut result, !foreign);
        }
        result
    }

    /// What the person did since the last answer to `who`, each sentence once. A refusal that says the same is not repeated.
    fn news(&self, who: &str, result: &ToolResult) -> Vec<String> {
        let mut news = self.session.messages(who);
        if let (true, Some(Content::Text(refusal))) = (result.is_error, result.content.first()) {
            news.retain(|m| !refusal.contains(m.split('.').next().unwrap_or(m)));
        }
        news
    }

    /// One tool, alone or as a part of a batch.
    pub(crate) fn run(&self, who: &str, name: &str, arguments: &Value, call: &CallContext, batch: Option<&tools::Batch>) -> ToolResult {
        let Some(def) = tools::all().iter().find(|t| t.name == name) else {
            let near = tools::all().iter().max_by_key(|t| common(t.name, name)).map_or("", |t| t.name);
            return ToolResult::error(format!("There is no tool '{name}'. Did you mean '{near}'?"));
        };
        if PERSON_ONLY.contains(&name) && who != PERSON {
            return ToolResult::error(format!("Only the person can use {name}. Ask them with work_ask or work_tell."));
        }
        // Agents are checked by the server already. Scripts and the assistant come this way too, and make the same slips.
        if let Err(e) = vv_mcp::validate(&def.describe().input_schema, arguments) {
            return ToolResult::error(format!("{name} was not run: {e}"));
        }
        let quiet = def.kind == Kind::Read || batch.is_some() || name == "tool_run";
        let entry = (!quiet).then(|| self.activity.start(who, &title_of(def, arguments)));
        let before = self.session.revision();
        let granted = Mutex::default();
        let seen = self.session.seen();
        let began = Instant::now();
        let cx = || Cx { app: self, who, args: Args(arguments), call, start: self.session.project(), seen, granted: &granted, batch, began };
        let scope = def.scope(Args(arguments).is("dry_run"));
        let mut out = cx().allow(scope, &title_of(def, arguments), "", None).and(Err(Stop::Moved));
        let (mut start, mut made) = (self.session.project(), self.last_step());
        // Someone else may edit between reading and writing. The tool then runs again on the new state.
        for _ in 0..4 {
            if !matches!(out, Err(Stop::Moved)) {
                break;
            }
            let cx = cx();
            (start, made) = (cx.start.clone(), self.last_step());
            // The numbers of words are good as long as the words are the same. These tools compare that themselves.
            let known = if ["words_cut", "words_move"].contains(&name) { Ok(()) } else { cx.known(self.session.revision()) };
            out = known.and_then(|()| (def.run)(&cx));
            if batch.is_some() {
                break;
            }
        }
        let result = match out {
            Ok(mut r) => {
                // A batch tells of all its calls together, tool_run passes on what its tool told, and what another server
                // answers stays as it is.
                if batch.is_none() && !r.is_error && name != "tool_run" && !foreign(name, arguments) {
                    self.tell_changes(who, def, arguments, (&start, made, seen.project), &mut r);
                }
                r
            }
            Err(Stop::Said(e)) => ToolResult::error(if who == PERSON { e } else { for_others(&e) }),
            Err(Stop::Moved) => ToolResult::error("The project keeps changing. Try again in a moment."),
            Err(Stop::Ask(p)) => p.into(),
            Err(Stop::Later(v)) => ToolResult::structured(v),
        };
        if let Some(id) = entry {
            let changed = self.session.revision() != before;
            let undo = changed.then(|| self.session.history().0.last().cloned()).flatten();
            let note = result.content.iter().find_map(|c| if let Content::Text(t) = c { Some(describe::clip_text(t, 200)) } else { None }).unwrap_or_default();
            self.activity.finish(id, if result.is_error { "failed" } else { "done" }, if result.is_error { &note } else { "" }, undo);
        }
        result
    }

    /// Notes that `who` read the words of a sequence, so that numbers from an older reading can be refused.
    pub(crate) fn remember_words(&self, who: &str, sequence: Id, revision: u64, order: u64) {
        let entry = (who.to_owned(), self.session.project_id(), sequence, revision, order);
        let mut read = self.words_read.lock();
        read.retain(|r| *r != entry);
        read.push_back(entry);
        while read.len() > 256 {
            read.pop_front();
        }
    }

    /// The order of the words as `who` read them last, at `revision` or before.
    pub(crate) fn words_as_read(&self, who: &str, sequence: Id, revision: u64) -> Option<u64> {
        let project = self.session.project_id();
        self.words_read.lock().iter().filter(|r| r.0 == who && r.1 == project && r.2 == sequence && r.3 <= revision).max_by_key(|r| r.3).map(|r| r.4)
    }

    fn keep_plan(&self, plan: Plan, made_for: Arc<Project>) -> String {
        let id = {
            let mut c = self.counter.lock();
            *c += 1;
            format!("plan-{c}")
        };
        let mut plans = self.plans.lock();
        plans.push_back((id.clone(), plan, made_for));
        while plans.len() > 20 {
            plans.pop_front();
        }
        id
    }

    fn plan(&self, id: &str) -> Option<(Plan, Arc<Project>)> {
        self.plans.lock().iter().find(|p| p.0 == id).map(|p| (p.1.clone(), p.2.clone()))
    }
}

/// The groups of tools, each with a line about it.
pub fn groups() -> &'static [(&'static str, &'static str)] {
    tools::GROUPS
}

/// The group that a tool is in.
pub fn group_of(tool: &str) -> &'static str {
    tools::group_of(tool)
}

/// True for the tools that only the person may run.
pub fn for_the_person(tool: &str) -> bool {
    PERSON_ONLY.contains(&tool)
}

/// The name under which the person at the window works.
pub(crate) const PERSON: &str = vv_core::editor::PERSON;

/// Tools that act for the person. Nobody else can run them, and agents do not get them listed.
pub(crate) const PERSON_ONLY: &[&str] = &["person_hand", "person_review", "version_edit"];

/// Advice that is right for the person and wrong for everyone else: a lock is not theirs to remove.
fn for_others(text: &str) -> String {
    text.replace("is locked. Unlock it first.", "is locked, so nothing on it was changed. Work on another track. You can remove only locks that you set yourself.")
}

fn common(a: &str, b: &str) -> usize {
    a.split('_').filter(|w| b.contains(w)).map(str::len).sum::<usize>() * 4 + a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count()
}

/// Whether the answer comes from another server. It may use the same words for its own things, and none of it is the app's.
fn foreign(name: &str, arguments: &Value) -> bool {
    name == "server_call" || name == "tool_run" && arguments["name"] == "server_call"
}

fn title_of(def: &ToolDef, a: &Value) -> String {
    let hint = ["name", "path", "request", "text", "query", "kind", "id"].iter().find_map(|k| a.get(k).and_then(Value::as_str)).unwrap_or("");
    if hint.is_empty() { def.title.into() } else { format!("{}: {}", def.title, describe::clip_text(hint, 60)) }
}

/// What a tool does to the world.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Read,
    /// Changes the project. Always undoable.
    Edit,
    /// Starts work or writes files.
    Work,
    /// Talks to another service.
    Remote,
}

pub(crate) struct ToolDef {
    pub name: &'static str,
    pub title: &'static str,
    pub about: &'static str,
    pub kind: Kind,
    pub args: &'static [Spec],
    pub run: fn(&Cx) -> Out,
}

/// Explained once, in the instructions of the server.
const EDIT_EXTRA: &[Spec] = &[("dry_run?", "flag", ""), ("revision?", "integer", "")];
const READ_EXTRA: &[Spec] = &[("skip?", "integer", ""), ("max_chars?", "integer", "")];

/// Tools that can remove something or replace a file. Edits among them can be undone, but clients should know.
const TAKES_AWAY: &[&str] = &[
    "project_create", "project_open", "project_save", "project_collect", "sequence_remove", "media_remove", "media_relink", "clip_remove", "track_edit", "timeline_range", "apply_commands", "words_cut", "speech_clean",
    "export", "export_batch", "export_still", "export_timeline", "captions_file", "server_call", "effect_update",
    "transition_update", "recipe_save", "tool_run", "batch", "note_edit", "person_hand", "person_review", "version_edit",
];

/// Tools that start work but leave the project as it is.
const KEEPS_PROJECT: &[&str] = &[
    "project_save", "project_collect", "export", "export_batch", "export_status", "export_still", "export_timeline", "job_status", "media_proxy", "server_call", "model_install",
    "work_ask", "work_tell", "person_hand", "person_review", "version_edit", "tool_run", "batch",
];

impl ToolDef {
    /// What the rules call this. Files, services and costs are asked about where they come up.
    fn scope(&self, dry_run: bool) -> Scope {
        if dry_run || self.kind == Kind::Read || KEEPS_PROJECT.contains(&self.name) { Scope::Read } else { Scope::Edit }
    }

    /// As it stands in a list, which every client pays for: that other arguments are refused is said when one comes.
    fn listed(&self) -> Tool {
        let mut t = self.describe();
        t.input_schema.as_object_mut().map(|o| o.remove("additionalProperties"));
        t
    }

    fn describe(&self) -> Tool {
        let extra = match self.kind {
            Kind::Edit => EDIT_EXTRA,
            Kind::Read => READ_EXTRA,
            _ if self.name == "batch" => EDIT_EXTRA,
            _ => &[],
        };
        Tool {
            name: self.name.into(),
            title: self.title.into(),
            description: self.about.into(),
            input_schema: args::schema(self.args, extra),
            output_schema: None,
            annotations: Annotations {
                read_only_hint: self.kind == Kind::Read,
                destructive_hint: TAKES_AWAY.contains(&self.name),
                idempotent_hint: self.kind == Kind::Read,
                open_world_hint: self.kind == Kind::Remote,
            },
        }
    }
}

pub(crate) enum Stop {
    Said(String),
    /// Another edit came in between.
    Moved,
    Ask(Pause),
    /// The work goes on, and this tells how far it is. See [`Cx::collect`].
    Later(Value),
}

impl From<String> for Stop {
    fn from(s: String) -> Self {
        Stop::Said(s.replace("List the available kinds first.", "Use catalog to see the kinds."))
    }
}
impl From<&str> for Stop {
    fn from(s: &str) -> Self {
        Stop::Said(s.into())
    }
}
impl From<EditError> for Stop {
    fn from(e: EditError) -> Self {
        let next = match &e {
            EditError::NotFound { what: "media item", .. } => " Use media_list to see them.",
            EditError::NotFound { what: "sequence", .. } => " Use project_state to see them.",
            EditError::NotFound { what, .. } if what.starts_with("clip") => " Use timeline_get to see the clips and their ids.",
            EditError::NotFound { what: "track" | "transition" | "marker", .. } => " Use timeline_get to see them.",
            _ => "",
        };
        Stop::Said(e.to_string().replace("List the available kinds first.", "Use catalog to see the kinds.") + next)
    }
}
impl From<vv_ai::AiError> for Stop {
    fn from(e: vv_ai::AiError) -> Self {
        Stop::Said(match &e {
            vv_ai::AiError::ModelMissing { id, .. } => format!("{e} Use model_install with id \"{id}\"."),
            _ => e.to_string(),
        })
    }
}
impl From<vv_connect::ConnectError> for Stop {
    fn from(e: vv_connect::ConnectError) -> Self {
        Stop::Said(e.to_string())
    }
}
impl From<Pause> for Stop {
    fn from(p: Pause) -> Self {
        Stop::Ask(p)
    }
}

pub(crate) type Out = Result<ToolResult, Stop>;

pub(crate) fn said(v: Value) -> Out {
    Ok(ToolResult::structured(v))
}

/// One running call.
pub(crate) struct Cx<'a> {
    pub app: &'a App,
    pub who: &'a str,
    pub args: Args<'a>,
    pub call: &'a CallContext,
    /// The project as this run found it.
    pub start: Arc<Project>,
    /// Which project was open when the call came in, and how far it was.
    pub seen: Seen,
    /// Places outside the open folders that this call may read.
    pub granted: &'a Mutex<Vec<PathBuf>>,
    /// Set while the call is one of several that become one step.
    pub batch: Option<&'a tools::Batch>,
    /// When the call came in.
    pub began: Instant,
}

/// Commands tried on a copy, so later ones can use ids that earlier ones made.
pub(crate) struct Draft {
    editor: Editor,
    commands: Vec<Command>,
    revision: u64,
    pub notes: Vec<String>,
    /// What was in the way of commands that move the rest of the film.
    blocked: Vec<vv_core::Blocked>,
    /// The caller wants them to go on all the same.
    go_on: bool,
}

impl Draft {
    pub fn project(&self) -> &Project {
        self.editor.project()
    }

    /// The film as the draft left it, and the commands that led there.
    pub(crate) fn into_parts(self) -> (Arc<Project>, Vec<Command>) {
        (self.editor.project().clone(), self.commands)
    }

    pub fn run(&mut self, c: Command) -> Result<Outcome, Stop> {
        let c = if self.go_on { Command::GoOn { command: Box::new(c) } } else { c };
        let out = self.editor.apply(c.clone())?;
        self.commands.push(c);
        self.notes.extend(out.notes.iter().cloned());
        self.blocked.extend(out.blocked.iter().cloned());
        Ok(out)
    }

    /// Adds what the draft has to say about itself to an answer.
    fn tell(&self, v: &mut Value) {
        if !self.notes.is_empty() {
            v["notes"] = json!(self.notes);
        }
        if self.blocked.is_empty() {
            return;
        }
        let p = self.editor.project();
        let line = |b: &vv_core::Blocked| {
            let rate = p.sequence(b.sequence).map(|s| s.settings.rate).unwrap_or_default();
            let at = |f: i64| args::round(rate.seconds(f));
            let clips: Vec<Value> = b.clips.iter().map(|c| json!({ "id": c.clip, "track": c.track, "time": at(c.frame), "holds_back": c.stuck, "why": c.why })).collect();
            json!({ "from": at(b.at), "wanted": at(b.wanted), "moved": at(b.moved), "went_on": b.went_on, "in_the_way": clips })
        };
        v["blocked"] = self.blocked.iter().take(20).map(line).collect();
        if v.get("next").is_some() {
            return;
        }
        v["next"] = if self.go_on { "What was in the way stayed, so linked clips may be out of step. clip_group with in_step brings them together again." } else { "Take what is in the way away first, or undo this and call again with go_on: true." }.into();
    }
}

impl<'a> Cx<'a> {
    pub fn session(&self) -> &'a Session {
        &self.app.session
    }

    /// The project as this call sees it: the open one, or inside a batch the one that the calls before it left.
    pub fn project(&self) -> Arc<Project> {
        match self.batch {
            Some(b) => b.project(),
            None => self.app.session.project(),
        }
    }

    /// The project of [`Cx::project`] and the revision it has. The two belong together also while someone else edits.
    pub fn now(&self) -> (Arc<Project>, u64) {
        if let Some(b) = self.batch {
            return (b.project(), b.revision);
        }
        self.app.film()
    }

    pub fn cancelled(&self) -> bool {
        self.call.is_cancelled()
    }

    /// A call that was stopped changes nothing any more, however far it got. Agents that are switched off stop this way.
    pub fn still_wanted(&self) -> Result<(), Stop> {
        if self.cancelled() { Err("This call was stopped, so it changed nothing.".into()) } else { Ok(()) }
    }

    /// Reports progress. Returns false when the call should stop.
    pub fn progress(&self, part: f64, note: &str) -> bool {
        (self.call.progress)(part, Some(1.0), note);
        !self.cancelled()
    }

    /// The sequence named in the arguments, or the active one.
    pub fn sequence<'p>(&self, p: &'p Project) -> Result<&'p Arc<Sequence>, Stop> {
        match self.args.maybe_id("sequence") {
            Some(id) => p.sequence(id).ok_or_else(|| format!("There is no sequence {id}. The project has: {}.", p.sequences.iter().map(|s| format!("{} '{}'", s.id, s.name)).collect::<Vec<_>>().join(", ")).into()),
            None => Ok(p.active()),
        }
    }

    pub fn clock(&self, s: &Sequence) -> Clock {
        Clock { rate: s.settings.rate, end: s.duration(), playhead: self.session().player().state().frame }
    }

    /// Settings from an argument. Keys of animated ones count in the frame rate of the sequence that is meant.
    pub fn params(&self, key: &str) -> Result<vv_core::ParamMap, Stop> {
        let p = self.project();
        let rate = self.args.maybe_id("sequence").and_then(|id| p.sequence(id)).unwrap_or_else(|| p.active()).settings.rate;
        Ok(self.args.params(key, rate)?)
    }

    /// A time argument as a sequence frame.
    pub fn time(&self, s: &Sequence, key: &str) -> Result<Option<i64>, Stop> {
        Ok(self.args.get(key).map(|v| self.clock(s).frames(v)).transpose()?)
    }

    pub fn need_time(&self, s: &Sequence, key: &str) -> Result<i64, Stop> {
        self.time(s, key)?.ok_or_else(|| format!("'{key}' is missing.").into())
    }

    /// The clip named by an argument, with its sequence.
    pub fn clip<'p>(&self, p: &'p Project, key: &str) -> Result<(&'p Arc<Sequence>, &'p Arc<vv_core::Track>, &'p Arc<vv_core::Clip>), Stop> {
        let id = self.args.id(key)?;
        find_clip(p, id)
    }

    pub fn draft(&self) -> Result<Draft, Stop> {
        if let Some(b) = self.batch {
            let mut editor = Editor::new((*b.project()).clone());
            editor.set_author(self.who);
            return Ok(Draft { editor, commands: vec![], revision: b.revision, notes: vec![], blocked: vec![], go_on: self.args.is("go_on") });
        }
        let (project, revision) = self.now();
        self.known(revision)?;
        let mut editor = Editor::new((*project).clone());
        // The copy follows the same rules as the real project, such as whose locks may be removed.
        editor.set_author(self.who);
        Ok(Draft { editor, commands: vec![], revision, notes: vec![], blocked: vec![], go_on: self.args.is("go_on") })
    }

    /// Analyses what is not analysed yet, for tools that plan with it. The findings are kept in the project, so a dry run does not start this.
    pub fn study(&self, media: &[Id], share: f64) -> Result<(), Stop> {
        if self.args.is("dry_run") {
            let p = self.project();
            let open = media.iter().filter_map(|id| p.media(*id)).filter(|m| m.analysis.is_none() && Path::new(&m.path).is_file()).count();
            return if open == 0 { Ok(()) } else { Err(format!("{open} of the media items are not analysed yet, and a dry run changes nothing. Use media_analyse first.").into()) };
        }
        self.session().study(media, self.until(), &|a, n| self.progress(a * share, n)).map_err(|j| j.map_or_else(|| "Cancelled.".into(), |j| self.later(&j, j.progress * share)))
    }

    /// Commands and settings can name files as well. Each new one counts as a file that the agent reads.
    fn check_files(&self, after: &Project) -> Result<(), Stop> {
        if self.who == PERSON {
            return Ok(());
        }
        let known = files::named(&self.project());
        for f in files::named(after).difference(&known).filter(|f| !files::is_built_in(f)) {
            self.read_path(&std::path::absolute(f).unwrap_or_default().to_string_lossy())?;
        }
        Ok(())
    }

    /// Applies a draft as one undo step and reports what changed.
    pub fn finish(&self, label: &str, d: Draft, mut result: Value) -> Out {
        let dry = self.args.is("dry_run");
        if let Some(b) = self.batch {
            self.check_files(d.project())?;
            if !result.is_object() {
                result = json!({});
            }
            d.tell(&mut result);
            b.take(label, d);
            return said(result);
        }
        let would = dry.then(|| d.project().clone());
        if !result.is_object() {
            result = json!({});
        }
        d.tell(&mut result);
        if dry {
            self.trial(&d.commands)?;
        } else if !d.commands.is_empty() {
            self.still_wanted()?;
            self.check_files(d.project())?;
            self.apply(label, d.commands, d.revision)?;
        }
        result["revision"] = self.app.session.revision().into();
        if let Some(after) = would {
            result["dry_run"] = true.into();
            changes::would_change(&mut result, &self.project(), &after);
        }
        said(result)
    }

    /// A trial run is held to the same part of the film as the real change. It asks the person nothing and waits for nothing.
    pub fn trial(&self, commands: &[Command]) -> Result<(), Stop> {
        if self.who == PERSON || commands.is_empty() {
            return Ok(());
        }
        self.app.session.judge(self.who, commands).map(|_| ()).map_err(|e| Stop::Said(e.to_string()))
    }

    /// Applies commands as one undo step. A change that waits for the person's yes waits here for a while, with progress
    /// for clients that asked for it, and then says that it still waits. It never waits without end.
    pub fn apply(&self, label: &str, commands: Vec<Command>, revision: u64) -> Result<Outcome, Stop> {
        for round in 0..3 {
            match self.app.session.apply_at(self.who, label, commands.clone(), revision) {
                Ok(out) => return Ok(out),
                Err(EditError::Invalid(t)) if t.starts_with("The project changed") => return Err(Stop::Moved),
                Err(EditError::Waits(text)) if self.who != PERSON => {
                    if round == 2 || !self.wait_person(self.app.patience()) {
                        return Err(Stop::Said(format!("{text} Call wait to wait for the person, then run this again.")));
                    }
                }
                Err(e) => return Err(Stop::Said(e.to_string())),
            }
        }
        Err(Stop::Moved)
    }

    /// Starts work that ends in an edit, such as following something in a clip, and follows it. It waits for the person's yes
    /// as [`Cx::apply`] does.
    pub fn work(&self, start: impl Fn(&Session) -> Result<u64, EditError>) -> Out {
        for round in 0..3 {
            match start(&self.app.session) {
                Ok(job) => return self.follow(job),
                Err(EditError::Waits(text)) if self.who != PERSON => {
                    if round == 2 || !self.wait_person(self.app.patience()) {
                        return Err(Stop::Said(format!("{text} Call wait to wait for the person, then run this again.")));
                    }
                }
                Err(e) => return Err(e.into()),
            }
        }
        Err(Stop::Moved)
    }

    /// Waits until nothing of the caller waits for the person any more, or until `limit` is over or the client is gone.
    /// True when the person answered.
    pub fn wait_person(&self, limit: Duration) -> bool {
        let began = Instant::now();
        let told = std::cell::Cell::new(None::<Instant>);
        let tick = |what: &str| {
            if told.get().is_none_or(|t| t.elapsed() >= Duration::from_secs(2)) {
                (self.call.progress)(began.elapsed().as_secs_f64(), Some(limit.as_secs_f64()), &format!("Waiting for {what}"));
                told.set(Some(Instant::now()));
            }
        };
        loop {
            let Some(what) = self.app.waits(self.who) else { return true };
            let over = || began.elapsed() >= limit || self.call.client_gone();
            if over() {
                return false;
            }
            // What the agent asked for beside a part is also a question of the usual kind while the agent waits, for a
            // window that draws no sheet. A yes there gives what the question names. The part is answered where it is shown.
            let sheet = self.app.sheets().into_iter().find(|s| s.who == self.who && s.has_extras() && s.questions.is_empty());
            if let Some(sheet) = sheet.filter(|_| self.app.interactive) {
                let scope = match &sheet {
                    s if s.budget > 0 => Scope::Spend,
                    s if !s.send.is_empty() => Scope::Network,
                    s if s.folders.iter().any(|f| f.write) => Scope::Files,
                    _ => Scope::Outside,
                };
                let origin = Origin { project: self.seen.project, name: self.start.name.clone(), revision: self.seen.revision };
                let (asks, detail) = (format!("{} asks for its job: {}", self.who, sheet.extras_words()), "A yes covers the job of this agent and ends with it. Nothing else may be spent or sent without another question.");
                let question = Question { who: self.who, scope, what: &asks, detail, cost: sheet.cost.as_deref(), origin: Some(&origin), every_time: true };
                let gone = || {
                    tick(&what);
                    over() || self.app.starts.met(self.who)
                };
                match self.app.approvals.ask(question, &gone) {
                    _ if self.app.starts.met(self.who) => {}
                    Ok(()) => self.app.give_extras(self.who),
                    Err(vv_connect::ConnectError::Cancelled) => {}
                    Err(_) => self.app.starts.close(self.who),
                }
                continue;
            }
            tick(&what);
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Asks for permission where the policy says so.
    pub fn allow(&self, scope: Scope, what: &str, detail: &str, cost: Option<&str>) -> Result<(), Stop> {
        self.permit(scope, what, detail, cost, false, None)
    }

    /// Like `allow`, for a need that the person can cover for a whole job: a folder, a paid request, a service.
    pub fn allow_for(&self, need: start::Need, scope: Scope, what: &str, detail: &str, cost: Option<&str>) -> Result<(), Stop> {
        self.permit(scope, what, detail, cost, false, Some(need))
    }

    /// Asks even where the rule allows it, as long as someone is there to answer. For steps that take the open project away
    /// from the person.
    pub fn confirm(&self, scope: Scope, what: &str, detail: &str) -> Result<(), Stop> {
        self.permit(scope, what, detail, None, true, None)
    }

    fn permit(&self, scope: Scope, what: &str, detail: &str, cost: Option<&str>, every_time: bool, need: Option<start::Need>) -> Result<(), Stop> {
        let a = &self.app.approvals;
        let asks = every_time && self.app.interactive && a.rule(self.who, scope) != Rule::Deny;
        if self.who == PERSON || (a.rule(self.who, scope) == Rule::Allow && !asks) {
            return Ok(());
        }
        // What the person gave an agent for its job needs no further question. The first need of a new agent goes on its
        // one question at the start, which a window can answer for the whole job.
        let need = need.filter(|_| !every_time && a.rule(self.who, scope) == Rule::Ask && self.app.interactive && self.who != vv_core::control::ASSISTANT);
        if need.as_ref().is_some_and(|n| self.app.starts.take(self.who, n)) {
            return Ok(());
        }
        let first = need.as_ref().is_some_and(|n| self.app.open_start(self.who, n, cost));
        let moved = || Stop::Said("Another project was opened while this waited for an answer, so nothing was done. Look at the project again.".into());
        if a.rule(self.who, scope) == Rule::Ask && !self.app.interactive && self.call.client_supports(&json!({ "elicitation": { "form": {} } })) {
            let mut text = format!("{}\n{}", visible(what), visible(detail));
            if let Some(c) = cost {
                text.push_str(&format!("\nCost: {}", visible(c)));
            }
            // A key of its own for each question. Under a shared one, the first yes would count for all questions of the call.
            // The project is part of it, so a yes for one project is no answer for the next.
            let key = format!("allow-{}-{:016x}", scope_flag(scope), digest(&format!("{text}\n{}", self.seen.project)));
            return match self.call.ask(&InputRequest::confirm(&key, text.trim()))? {
                x if x.is_yes() && self.app.session.project_id() != self.seen.project => Err(moved()),
                x if x.is_yes() => Ok(()),
                Answer::Unavailable => Err(format!("This needs approval and nobody can be asked here: {what}. Start the server with --allow {}.", scope_flag(scope)).into()),
                _ => Err(format!("The user did not allow this: {what}.").into()),
            };
        }
        // The question belongs to this project and this client. It leaves the list when either is gone.
        let origin = Origin { project: self.seen.project, name: self.start.name.clone(), revision: self.seen.revision };
        let question = Question { who: self.who, scope, what, detail, cost, origin: Some(&origin), every_time };
        let (began, told) = (Instant::now(), std::cell::Cell::new(0));
        let gone = || {
            let waited = began.elapsed().as_secs();
            if waited >= told.get() + 2 {
                told.set(waited);
                (self.call.progress)(waited as f64, None, &format!("Waiting for the person's answer: {}", visible(what)));
            }
            self.call.client_gone() || (first && self.app.starts.met(self.who))
        };
        let mut asked = a.ask(question, &gone);
        if first && let Some(need) = &need {
            let starts = &self.app.starts;
            asked = match asked {
                // The sheet was answered while the question waited: the terms decide.
                Err(_) if starts.met(self.who) && starts.refused(self.who) => return Err("The person said not now. Nothing was done. Wait until they hand you something.".into()),
                Err(_) if starts.met(self.who) && starts.take(self.who, need) => Ok(()),
                Err(_) if starts.met(self.who) => return Err(format!("The person answered, and what they gave does not cover this: {what}. Nothing was done.").into()),
                // Answered as a question of its own. What comes later is asked about when it comes up.
                Ok(()) | Err(vv_connect::ConnectError::Refused(_)) => {
                    starts.close(self.who);
                    asked
                }
                Err(e) => {
                    starts.drop_open(self.who);
                    Err(e)
                }
            };
        }
        asked.map_err(|e| {
            let hint = if self.app.interactive || matches!(e, vv_connect::ConnectError::Cancelled) { String::new() } else { format!(" The flag is --allow {}.", scope_flag(scope)) };
            Stop::Said(format!("{e}{hint}"))
        })?;
        if self.app.session.project_id() != self.seen.project {
            return Err(moved());
        }
        Ok(())
    }

    /// The real path, when the agent may read it without a question.
    pub fn may_read(&self, p: &Path) -> Result<PathBuf, vv_connect::ConnectError> {
        let own = [self.app.session.folders().data.join("generated"), self.app.session.folders().library()];
        let given: Vec<PathBuf> = self.app.grant_of(self.who).folders.into_iter().map(|f| f.path).collect();
        if let Ok(real) = std::fs::canonicalize(p)
            && real_path(&real).is_ok()
            && own.iter().chain(&given).filter_map(|d| std::fs::canonicalize(d).ok()).chain(self.granted.lock().iter().cloned()).any(|d| real.starts_with(d))
        {
            return Ok(real);
        }
        self.app.approvals.check_path(p)
    }

    /// A path the agent may read.
    pub fn read_path(&self, path: &str) -> Result<PathBuf, Stop> {
        let p = expand(path);
        if self.who == "user" {
            return Ok(p);
        }
        match self.may_read(&p) {
            Ok(p) => Ok(p),
            Err(e) => {
                let full = real_path(&p)?;
                self.allow_for(start::Need::Read(full.clone()), Scope::Outside, &format!("Read {}", full.display()), "It is outside the folders that are open to agents.", None).map_err(|x| match x {
                    Stop::Said(s) => Stop::Said(format!("{e} {s}")),
                    x => x,
                })?;
                self.granted.lock().push(full.clone());
                Ok(full)
            }
        }
    }

    /// A path the agent may write. A folder that the user opened to agents needs no question. Asks before replacing a file.
    pub fn write_path(&self, path: &str, what: &str, overwrite: bool) -> Result<PathBuf, Stop> {
        let p = expand(path);
        if self.who == "user" {
            return Ok(p);
        }
        let a = &self.app.approvals;
        let inside = a.check_path(&p);
        let opened = inside.is_ok() && !a.policy().folders.is_empty();
        let full = inside.or_else(|_| real_path(&p))?;
        if !opened || a.rule(self.who, Scope::Files) != Rule::Ask {
            self.allow_for(start::Need::Write(full.clone()), Scope::Files, &format!("{what} to {}", full.display()), "", None)?;
        }
        if overwrite && full.exists() {
            self.replace(&full)?;
        }
        Ok(full)
    }

    /// Asks before a file or the content of a folder is replaced.
    pub fn replace(&self, path: &Path) -> Result<(), Stop> {
        self.allow(Scope::Destroy, &format!("Replace {}", path.display()), "What is there now cannot be brought back.", None)
    }

    /// The folder of the open project can be read by agents. One that holds other files needs the user's word before it becomes that.
    pub fn open_folder(&self, project: &Path) -> Result<(), Stop> {
        let a = &self.app.approvals;
        if self.who == "user" || !a.policy().folders.is_empty() || a.check_path(project).is_ok() {
            return Ok(());
        }
        let Some(folder) = real_path(project)?.parent().map(Path::to_path_buf) else { return Ok(()) };
        if let Some(folder) = self.folder_to_open(project)? {
            self.allow_for(start::Need::Read(folder.clone()), Scope::Outside, &format!("Open the folder {} to agents", folder.display()), "Agents can read every file in the folder of the open project.", None)?;
        }
        self.granted.lock().push(folder);
        Ok(())
    }

    /// The folder of a project file, when opening the project would make it readable for agents and the person has not
    /// said so yet. An empty folder shows nothing, so it needs no word from the person.
    pub fn folder_to_open(&self, project: &Path) -> Result<Option<PathBuf>, Stop> {
        let a = &self.app.approvals;
        if self.who == "user" || !a.policy().folders.is_empty() || a.check_path(project).is_ok() {
            return Ok(None);
        }
        let Some(folder) = real_path(project)?.parent().map(Path::to_path_buf) else { return Ok(None) };
        let known = self.granted.lock().contains(&folder);
        Ok((!known && std::fs::read_dir(&folder).is_ok_and(|mut files| files.next().is_some())).then_some(folder))
    }

    /// Follows a job until it ends, or returns at once when `wait` is false.
    pub fn follow(&self, id: u64) -> Out {
        if self.args.flag("wait") == Some(false) {
            return said(json!({ "job": id, "state": "waiting", "next": "Use job_status to follow it." }));
        }
        let j = self.wait_for(id)?;
        said(json!({ "job": id, "state": j.state, "result": j.result }))
    }

    pub fn wait_for(&self, id: u64) -> Result<JobInfo, Stop> {
        let j = self.app.session.wait_job(id, &|j| self.progress(j.progress, if j.note.is_empty() { &j.title } else { &j.note })).ok_or("That job does not exist.")?;
        match j.state {
            vv_engine::JobState::Done => Ok(j),
            vv_engine::JobState::Cancelled => Err("Cancelled.".into()),
            _ => Err(j.error.unwrap_or_else(|| "It did not work.".into()).into()),
        }
    }

    /// Reports a plan, and applies it unless the caller only wants to see it.
    pub fn offer(&self, plan: Plan) -> Out {
        if plan.steps.is_empty() {
            let why = if plan.warnings.is_empty() { plan.summary.clone() } else { plan.warnings.join(" ") };
            return said(json!({ "applied": false, "summary": if why.is_empty() { "There is nothing to change.".into() } else { why } }));
        }
        let rate = self.project().active().settings.rate;
        let steps: Vec<Value> = plan
            .steps
            .iter()
            .enumerate()
            .map(|(i, s)| json!({ "index": i, "title": s.title, "reason": s.reason, "confidence": args::round(s.confidence as f64), "at": s.at.map(|a| a.map(|f| args::round(rate.seconds(f)))), "required": s.required, "edits": s.commands.len() }))
            .collect();
        let apply = self.args.flag("apply").unwrap_or(true) && !self.args.is("dry_run");
        let mut v = json!({ "title": plan.title, "summary": plan.summary, "warnings": plan.warnings, "steps": steps });
        if v["steps"].as_array().is_some_and(|s| s.len() > 60) {
            let n = v["steps"].as_array().unwrap().len();
            v["steps"].as_array_mut().unwrap().truncate(60);
            v["more_steps"] = (n - 60).into();
        }
        if apply {
            self.still_wanted()?;
            if !same_cut(&self.project(), &self.start) {
                return Err(Stop::Moved);
            }
            let out = self.app.session.apply_plan(self.who, &plan, None).map_err(|e| if e.to_string().starts_with("The project changed") { Stop::Moved } else { e.into() })?;
            v["applied"] = true.into();
            v["created"] = json!(out.created.len());
            v["active_sequence"] = self.project().active_sequence.into();
            v["undo"] = "Use undo to take all of it back.".into();
        } else {
            v["applied"] = false.into();
            v["plan"] = self.app.keep_plan(plan, self.start.clone()).into();
            v["next"] = "Use plan_apply with this plan id. Pass keep to apply only some steps.".into();
        }
        v["revision"] = self.app.session.revision().into();
        said(v)
    }
}

pub(crate) fn scope_flag(s: Scope) -> &'static str {
    match s {
        Scope::Read => "read",
        Scope::Edit => "edit",
        Scope::Outside => "outside",
        Scope::Files => "files",
        Scope::Destroy => "overwrite",
        Scope::Network => "network",
        Scope::Spend => "spend",
        Scope::Run => "run",
    }
}

/// Reads a scope from a command line flag.
pub fn parse_scope(word: &str) -> Option<Scope> {
    Scope::ALL.into_iter().find(|s| scope_flag(*s) == word)
}

pub(crate) fn find_clip(p: &Project, id: Id) -> Result<(&Arc<Sequence>, &Arc<vv_core::Track>, &Arc<vv_core::Clip>), Stop> {
    p.find_clip(id).ok_or_else(|| format!("There is no clip {id}. Use timeline_get to see the clips and their ids.").into())
}

/// Whether nothing was edited in between. What was learned about media does not count.
pub(crate) fn same_cut(a: &Project, b: &Project) -> bool {
    a.sequences.len() == b.sequences.len() && a.sequences.iter().zip(&b.sequences).all(|(a, b)| Arc::ptr_eq(a, b) || a == b)
}

fn digest(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

/// `~` means the home folder.
fn expand(path: &str) -> PathBuf {
    let home = || std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from);
    match path.strip_prefix("~/").and_then(|rest| Some(home()?.join(rest))) {
        Some(p) => p,
        None => PathBuf::from(path),
    }
}
