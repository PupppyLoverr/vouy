//! The one place that decides what an agent may do. The app and the process
//! an agent starts both go through [`call`].

use crate::activity::{self, Activity};
use crate::error::{ApiError, Code};
use crate::fields::{self, MAX_VALUES, Many, Whole};
use crate::grants::{Access, Canvases, Grant, Grants, Level};
use crate::ops::{self, Applied, MAX_OPS, Removal, Rules, clean, clean_line, clean_tags, count, cut};
use crate::replies::{self, Found, Proof};
use crate::view::{self, OnScreen, Page};
use crate::{items, tools};
use core_model::canvas::{Board, Change, Info, Kind, Limits, Rect};
use core_model::search::{self, Hit};
use core_model::{Actor, Id, Ref, RefKind, Workspace, brand, time};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::path::Path;
use std::time::Duration;

pub const VERSION: u64 = 1;
pub const OLDEST: u64 = 1;
const REQUEST_ID_BYTES: usize = 200;
/// How many hits are looked at first. There are more when many are hidden.
const FOUND: usize = 300;
const LISTED_TITLES: usize = 3;
const NAME_CHARS: usize = 60;

/// Who is calling. An empty session is allowed and may only ask for the status.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub grant: String,
    pub secret: String,
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Session({})", self.grant)
    }
}

/// What the person has open while a call comes in.
#[derive(Clone, Debug, Default)]
pub struct Context {
    /// The canvas on the screen and the part of it that shows.
    pub visible: Option<(Id, Rect)>,
    /// On the visible canvas.
    pub selected: Vec<Id>,
    /// The canvas and the objects whose text or place a person changes right
    /// now. For a note, document or task, its id twice.
    pub editing: Option<(Id, Vec<Id>)>,
    pub app_open: bool,
}

impl Context {
    fn editing_on(&self, canvas: &Id) -> &[Id] {
        self.editing.as_ref().filter(|(open, _)| open == canvas).map_or(&[], |(_, objects)| objects)
    }
}

/// Something an agent wants and only a person can allow.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Approval {
    pub id: Id,
    pub grant: Id,
    pub agent: String,
    /// The question, as a plain statement of what will happen.
    pub sentence: String,
    pub canvas: Id,
    /// Everything that goes, also what is inside or below what was named.
    pub objects: Vec<Id>,
    pub tool: String,
    pub args: Value,
    /// The revisions behind the sentence. When one changed, the answer to the
    /// question no longer fits.
    pub seen: Vec<(Id, u64)>,
    pub request_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    Done(Value),
    Failed(ApiError),
    /// Show this to a person, then answer with [`approve`] or [`decline`].
    Ask(Box<Approval>),
}

impl Reply {
    /// For callers without anyone to ask.
    pub fn without_person(self) -> Self {
        match self {
            Reply::Ask(approval) => {
                // Without the sentence, which can name things that the agent may not see.
                let text = format!(
                    "A person has to allow this, and nobody can be asked while {} is closed. Ask them to open it, or \
                     to let this agent remove objects.",
                    brand::NAME
                );
                let mut more = json!({});
                view::put_ids(&mut more, "objects", &approval.objects);
                let error = ApiError::new(Code::ApprovalRequired, text);
                Reply::Failed(ApiError { more: more.as_object().cloned().unwrap_or_default(), ..error })
            }
            other => other,
        }
    }
}

/// The answer to one tool, with what the log and a repeated call need.
pub(crate) struct Done {
    pub value: Value,
    pub summary: String,
    pub canvas: Option<Id>,
    pub tx: Option<Id>,
    pub proof: Proof,
}

impl Done {
    pub fn read(value: Value, summary: String) -> Self {
        Self { value, summary, canvas: None, tx: None, proof: Proof::default() }
    }

    fn on(mut self, canvas: &Id) -> Self {
        self.canvas = Some(canvas.clone());
        self
    }
}

enum Outcome {
    Done(Done),
    Ask(Box<Approval>),
}

impl From<Done> for Outcome {
    fn from(done: Done) -> Self {
        Outcome::Done(done)
    }
}

type Answer<T = Outcome> = Result<T, ApiError>;

/// Runs one tool. `args` is what the agent sent.
pub fn call(ws: &mut Workspace, session: &Session, context: &Context, tool: &str, args: Value) -> Reply {
    let mut args = match prepare(tool, args) {
        Ok(args) => args,
        Err(error) => return Reply::Failed(error),
    };
    if tool == "get_status" {
        return with_screen(ws, session, context, status(ws.root(), session, context.app_open));
    }
    let grants = Grants::of(ws.root());
    let Some(grant) = grants.check(&session.grant, &session.secret) else {
        return Reply::Failed(refuse_stranger(ws, session, tool));
    };
    let reply = run(ws, &grant, context, None, tool, &mut args);
    grants.touch(&grant);
    reply
}

/// Canvases that were not open before are closed again, so that an agent that
/// reads many of them does not fill the memory.
fn run(
    ws: &mut Workspace,
    grant: &Grant,
    context: &Context,
    approved: Option<&Approval>,
    tool: &str,
    args: &mut Map<String, Value>,
) -> Reply {
    let open = |ws: &Workspace| ws.boards.open_boards().map(|b| b.id().clone()).collect::<HashSet<Id>>();
    let before = open(ws);
    let reply = Job { ws, grant, context, approved }.run(tool, args);
    for id in open(ws).difference(&before) {
        ws.boards.close(id, &ws.writer);
    }
    reply
}

/// What a caller may do, without a look into the workspace.
pub fn status(root: &Path, session: &Session, app_open: bool) -> Reply {
    let grant = Grants::of(root).check(&session.grant, &session.secret);
    let mut out = json!({
        "app": brand::NAME,
        "version": brand::VERSION,
        "api": {"version": VERSION, "oldest": OLDEST},
        "app_open": app_open,
        "authorized": grant.is_some(),
    });
    let Some(grant) = grant else {
        out["hint"] = json!(no_access());
        return Reply::Done(out);
    };
    let access = &grant.access;
    let usable = tools::TOOLS.iter().filter(|t| may_use(access, t.name)).map(|t| t.name);
    out["agent"] = json!(grant.name);
    out["workspace"] = json!(root.file_name().map(|name| name.to_string_lossy()));
    out["capabilities"] = json!(usable.collect::<Vec<_>>());
    out["access"] = json!({
        "canvases": match &access.canvases {
            Canvases::All => json!("all"),
            Canvases::Only(list) => json!(list),
        },
        "level": access.level,
        "remove_objects": if access.may_delete { "allowed" } else { "a person is asked each time" },
        "tasks": access.tasks,
        "notes": access.notes,
    });
    out["limits"] = json!({
        "ops_in_one_call": MAX_OPS,
        "objects_on_a_canvas": Limits::NODES,
        "bytes_of_text_in_an_object": Limits::TEXT,
        "size_of_an_object": [Limits::MIN_SIZE, Limits::SIZE],
    });
    Reply::Done(out)
}

/// Checks the parts that every tool shares.
pub(crate) fn prepare(tool: &str, args: Value) -> Answer<Map<String, Value>> {
    if values(&args) > MAX_VALUES {
        let text = format!("One call can have at most {MAX_VALUES} values. Send it in parts.");
        return Err(ApiError::new(Code::TooLarge, text));
    }
    let mut args = match args {
        Value::Null => Map::new(),
        Value::Object(map) => map,
        _ => return Err(ApiError::invalid("The arguments must be an object.")),
    };
    if let Some(version) = args.remove("api_version").filter(|v| !v.is_null()) {
        let known = serde_json::from_value::<Whole>(version.clone()).is_ok_and(|v| (OLDEST..=VERSION).contains(&v.0));
        if !known {
            let wanted = fields::short(&version.to_string());
            let text = format!("Version {wanted} of the API is not supported here. This is version {VERSION}.");
            let range = json!({"version": VERSION, "oldest": OLDEST});
            return Err(ApiError::new(Code::UnsupportedVersion, text).with("api", range));
        }
    }
    if tools::find(tool).is_none() {
        let names: Vec<&str> = tools::TOOLS.iter().map(|t| t.name).collect();
        let (tool, names) = (fields::short(tool), names.join(", "));
        return Err(ApiError::invalid(format!("There is no tool \"{tool}\". The tools are {names}.")));
    }
    if tool == "get_status" && !args.is_empty() {
        args.clear();
    }
    Ok(args)
}

fn values(value: &Value) -> usize {
    let inside = match value {
        Value::Array(list) => list.iter().map(values).sum(),
        Value::Object(map) => map.values().map(values).sum(),
        _ => 0,
    };
    1 + inside
}

fn no_access() -> String {
    format!("This agent has no access yet, or it was taken away. A person can give it in {} under Agents.", brand::NAME)
}

fn refuse_stranger(ws: &Workspace, session: &Session, tool: &str) -> ApiError {
    let error = ApiError::new(Code::Unauthorized, no_access());
    let known = Id::parse(&session.grant).and_then(|id| Grants::of(ws.root()).list().into_iter().find(|g| g.id == id));
    let (agent, grant) = known.map_or(("Unknown agent".into(), None), |g| (g.name, Some(g.id)));
    let (at, tool, summary) = (time::now(), tool.into(), "Was turned away without access".into());
    activity::add_once(ws.root(), &Activity { at, agent, grant, tool, canvas: None, summary, ok: false, tx: None });
    error
}

fn may_use(access: &Access, tool: &str) -> bool {
    let canvases = access.level >= Level::View;
    let canvas_edit = access.level >= Level::Edit;
    let items = access.tasks.max(access.notes);
    match tool {
        "get_status" => true,
        "search_workspace" => canvases || items >= Level::View,
        "get_items" => items >= Level::View,
        "save_items" => items >= Level::Edit,
        "list_canvases" | "get_canvas" => canvases,
        _ => canvas_edit,
    }
}

/// Adds the canvas on the screen to the status, when the agent may see it.
fn with_screen(ws: &Workspace, session: &Session, context: &Context, reply: Reply) -> Reply {
    let Reply::Done(mut out) = reply else { return reply };
    let grant = Grants::of(ws.root()).check(&session.grant, &session.secret);
    if let (Some(grant), Some((canvas, _))) = (grant, &context.visible)
        && grant.access.sees_canvas(canvas)
        && let Some(summary) = ws.boards.summary(canvas)
    {
        out["on_screen"] = json!({"canvas": canvas, "title": summary.info.title});
        view::put_ids(&mut out["on_screen"], "selected", &context.selected);
    }
    Reply::Done(out)
}

/// Carries out what a person allowed. Everything is checked again, because
/// time has passed.
pub fn approve(ws: &mut Workspace, context: &Context, approval: &Approval) -> Reply {
    let Some(grant) = Grants::of(ws.root()).active(&approval.grant) else {
        return Reply::Failed(ApiError::new(Code::Unauthorized, no_access()));
    };
    let mut args = match prepare(&approval.tool, approval.args.clone()) {
        Ok(args) => args,
        Err(error) => return Reply::Failed(error),
    };
    if let Some(request) = &approval.request_id {
        args.insert("request_id".into(), json!(request));
    }
    run(ws, &grant, context, Some(approval), &approval.tool, &mut args)
}

/// Tells the agent that the person said no.
pub fn decline(ws: &mut Workspace, approval: &Approval) -> Reply {
    log_unasked(ws, approval, "You did not allow this");
    Reply::Failed(ApiError::new(Code::Declined, "The person did not allow this. Nothing was changed."))
}

/// Tells the agent why the question went away before a person answered it.
pub fn withdraw(ws: &mut Workspace, approval: &Approval, why: ApiError) -> Reply {
    log_unasked(ws, approval, "Nobody answered");
    Reply::Failed(why)
}

fn log_unasked(ws: &Workspace, approval: &Approval, how: &str) {
    let entry = Activity {
        at: time::now(),
        agent: approval.agent.clone(),
        grant: Some(approval.grant.clone()),
        tool: approval.tool.clone(),
        canvas: Some(approval.canvas.clone()),
        summary: format!("{how}: {}", approval.sentence),
        ok: false,
        tx: None,
    };
    activity::add(ws.root(), &entry);
}

struct Job<'a> {
    ws: &'a mut Workspace,
    grant: &'a Grant,
    context: &'a Context,
    approved: Option<&'a Approval>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ListArgs {
    query: Option<String>,
    limit: Option<Whole>,
    cursor: Option<Whole>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchArgs {
    query: String,
    #[serde(default)]
    limit: Option<Whole>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateArgs {
    title: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    tags: Many<String>,
    #[serde(default)]
    project: Option<Id>,
    #[serde(default)]
    ops: Many<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChangeArgs {
    canvas: Id,
    ops: Many<Value>,
    #[serde(default)]
    label: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeleteArgs {
    canvas: Id,
    ids: Many<Id>,
    #[serde(default)]
    base_revs: BTreeMap<String, Whole>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UndoArgs {
    canvas: Id,
    tx: Many<Id>,
}

impl<'a> Job<'a> {
    fn run(&mut self, tool: &str, args: &mut Map<String, Value>) -> Reply {
        let canvas = args.get("canvas").and_then(Value::as_str).and_then(Id::parse);
        match self.answer(tool, canvas.as_ref(), args) {
            Ok(reply) => reply,
            Err(error) => {
                let canvas = canvas.filter(|c| self.grant.access.sees_canvas(c));
                let entry = self.entry(tool, canvas, error.message.clone(), false);
                activity::add_once(self.ws.root(), &entry);
                Reply::Failed(error)
            }
        }
    }

    fn answer(&mut self, tool: &str, canvas: Option<&Id>, args: &mut Map<String, Value>) -> Answer<Reply> {
        self.check_tool(tool)?;
        if let Some(canvas) = canvas.filter(|c| !self.grant.access.sees_canvas(c)) {
            return Err(ops::no_canvas(canvas));
        }
        let changes = tools::find(tool).is_some_and(|t| t.changes);
        let request = match args.remove("request_id").filter(|r| changes && !r.is_null()) {
            None => None,
            Some(Value::String(key)) if !key.is_empty() && key.len() <= REQUEST_ID_BYTES => Some(key),
            Some(_) => {
                let text = format!("\"request_id\" must be a text with 1 to {REQUEST_ID_BYTES} bytes.");
                return Err(ApiError::invalid(text));
            }
        };
        let whole = Value::Object(args.clone());
        let hash = replies::call_hash(tool, &whole);
        if let Some(key) = &request {
            match replies::find(self.ws, &self.grant.id, key, &hash) {
                Found::Reply(value) => return Ok(Reply::Done(value)),
                Found::Mismatch => {
                    let text = "This \"request_id\" was used for another call. Use a new one for each new call.";
                    return Err(ApiError::invalid(text));
                }
                Found::Nothing => {}
            }
        }
        let done = match self.tool(tool, args)? {
            Outcome::Done(done) => done,
            Outcome::Ask(mut approval) => {
                approval.request_id = request;
                approval.args = whole;
                return Ok(Reply::Ask(approval));
            }
        };
        let entry = Activity { tx: done.tx, ..self.entry(tool, done.canvas, done.summary, true) };
        if !changes {
            activity::add_once(self.ws.root(), &entry);
            return Ok(Reply::Done(done.value));
        }
        // The answer comes first, so that a crash in between cannot make a retry do the work twice.
        let kept = request.map_or(Ok(()), |key| {
            replies::keep(self.ws, &self.grant.id, &key, hash, &done.value, done.proof).map_err(|e| e.to_string())
        });
        let saved = self.ws.save_and_wait();
        activity::add(self.ws.root(), &entry);
        saved.and(kept).map_err(|e| unsaved(&e))?;
        Ok(Reply::Done(done.value))
    }

    fn entry(&self, tool: &str, canvas: Option<Id>, summary: String, ok: bool) -> Activity {
        let (agent, grant) = (self.grant.name.clone(), Some(self.grant.id.clone()));
        Activity { at: time::now(), agent, grant, tool: tool.into(), canvas, summary, ok, tx: None }
    }

    fn check_tool(&self, tool: &str) -> Answer<()> {
        if may_use(&self.grant.access, tool) {
            return Ok(());
        }
        Err(ApiError::forbidden(match tool {
            "get_items" => "This agent may not see tasks or notes.",
            "save_items" => "This agent may not change tasks or notes.",
            _ if self.grant.access.level == Level::View => "This agent may look at canvases but not change them.",
            _ => "This agent may not see canvases.",
        }))
    }

    fn tool(&mut self, tool: &str, args: &Map<String, Value>) -> Answer {
        match tool {
            "list_canvases" => self.list_canvases(&fields::args(args)?),
            "get_canvas" => self.get_canvas(fields::args(args)?),
            "search_workspace" => self.search(&fields::args(args)?),
            "create_canvas" => self.create_canvas(fields::args(args)?),
            "apply_canvas_changes" => self.change_canvas(&fields::args(args)?),
            "delete_canvas_objects" => self.delete_objects(tool, &fields::args(args)?),
            "undo_canvas_changes" => self.undo(&fields::args(args)?),
            "get_items" => items::get(self.ws, &self.grant.access, &fields::args(args)?).map(Into::into),
            _ => {
                let (access, name) = (&self.grant.access, &self.grant.name);
                items::save(self.ws, access, name, self.context.editing.as_ref(), &fields::args(args)?).map(Into::into)
            }
        }
    }

    fn by(&self) -> Actor {
        Actor::Agent(self.grant.name.clone())
    }

    fn check_canvas(&self, canvas: &Id) -> Answer<()> {
        let known = self.grant.access.sees_canvas(canvas) && self.ws.boards.summary(canvas).is_some();
        if known { Ok(()) } else { Err(ops::no_canvas(canvas)) }
    }

    fn list_canvases(&self, args: &ListArgs) -> Answer {
        let words = args.query.as_ref().map(|q| q.to_lowercase());
        let access = &self.grant.access;
        let fits = |info: &Info| {
            let all = || format!("{}\n{}\n{}", info.title, info.description, info.tags.join(" ")).to_lowercase();
            access.sees_canvas(&info.id) && words.as_ref().is_none_or(|w| all().contains(w))
        };
        let list: Vec<_> = self.ws.boards.list().into_iter().filter(|s| fits(&s.info)).collect();
        let mut out = json!({"matching": list.len()});
        let mut page = Page::new(100, args.limit);
        let mut canvases = Vec::new();
        for (at, summary) in list.iter().enumerate().skip(args.cursor.map_or(0, |c| c.0 as usize)) {
            let info = &summary.info;
            let mut value =
                json!({"id": info.id, "title": info.title, "objects": summary.objects, "updated": info.updated});
            if !info.description.is_empty() {
                value["description"] = json!(info.description.chars().take(200).collect::<String>());
            }
            if !info.tags.is_empty() {
                value["tags"] = json!(info.tags);
            }
            if let Some(project) = self.ws.project(info.project.as_ref()).filter(|_| access.tasks >= Level::View) {
                value["project"] = json!({"id": project.id, "title": project.name});
            }
            if !page.takes(&value) {
                out["next"] = json!(at);
                break;
            }
            canvases.push(value);
        }
        out["canvases"] = json!(canvases);
        Ok(Done::read(out, "Looked at the list of canvases".into()).into())
    }

    fn get_canvas(&mut self, query: view::Query) -> Answer {
        let visible = self.context.visible.as_ref().filter(|(id, _)| self.grant.access.sees_canvas(id));
        let canvas = query.canvas.clone().or_else(|| visible.map(|(id, _)| id.clone())).ok_or_else(|| {
            ApiError::invalid("There is no canvas on the screen that you may see, so give the id of one as \"canvas\".")
        })?;
        self.check_canvas(&canvas)?;
        let screen = visible.filter(|(id, _)| *id == canvas).map(|(_, visible)| OnScreen {
            visible: *visible,
            selected: self.context.selected.clone(),
            editing: self.context.editing_on(&canvas).to_vec(),
        });
        ops::open(self.ws, &canvas)?;
        let board = self.ws.boards.get(&canvas).ok_or_else(|| ops::no_canvas(&canvas))?;
        let value = view::read(self.ws, board, &self.grant.access, &self.grant.name, &query, screen.as_ref())?;
        Ok(Done::read(value, "Read the canvas".into()).on(&canvas).into())
    }

    fn search(&mut self, args: &SearchArgs) -> Answer {
        let access = &self.grant.access;
        if access.tasks < Level::View && args.query.to_lowercase().contains("project:") {
            return Err(ApiError::forbidden("This agent may not see projects, so it cannot search with \"project:\"."));
        }
        let limit = args.limit.unwrap_or(Whole(20));
        let hits = self.visible_hits(&args.query, usize::try_from(limit.0).unwrap_or(usize::MAX));
        let mut page = Page::new(100, Some(limit));
        let mut out = Vec::new();
        let mut more = false;
        for hit in &hits {
            let mut value = json!({"kind": hit.target.kind, "id": hit.target.id, "title": hit.title});
            if let Some(node) = &hit.node {
                value["object"] = json!(node);
            }
            if !hit.snippet.is_empty() {
                value["text"] = json!(hit.snippet);
            }
            if !page.takes(&value) {
                more = true;
                break;
            }
            out.push(value);
        }
        let mut value = json!({"results": out});
        if more {
            value["more"] = json!(true);
        }
        Ok(Done::read(value, "Searched".into()).into())
    }

    /// Looks further when hidden hits took the places of the others.
    fn visible_hits(&mut self, query: &str, wanted: usize) -> Vec<Hit> {
        let access = &self.grant.access;
        let mut limit = FOUND;
        loop {
            let mut hits = search::search(self.ws, query, limit);
            let all = hits.len() < limit;
            hits.retain(|hit| {
                let hidden = |node: &Id| shows_hidden(self.ws, access, &hit.target.id, node);
                access.sees(&hit.target) && !hit.node.as_ref().is_some_and(hidden)
            });
            if all || hits.len() > wanted.min(FOUND - 1) {
                return hits;
            }
            limit *= 10;
        }
    }

    fn create_canvas(&mut self, args: CreateArgs) -> Answer {
        let access = &self.grant.access;
        let title = clean_line(&args.title);
        if title.is_empty() || title.len() > 500 {
            return Err(ApiError::invalid("A canvas needs a title with at most 500 bytes."));
        }
        let mut info = Info::new(title);
        info.description = clean(args.description.as_deref().unwrap_or(""));
        if info.description.len() > Limits::TEXT {
            let text = format!("The description of a canvas can have at most {} bytes.", Limits::TEXT);
            return Err(ApiError::new(Code::TooLarge, text));
        }
        info.tags = clean_tags(&args.tags.0).map_err(|e| ApiError::invalid(fields::sentence(&e)))?;
        if let Some(project) = &args.project {
            let what = Ref::new(RefKind::Project, project.clone());
            if !access.sees(&what) || self.ws.title_of(&what).is_none() {
                return Err(ApiError::not_found(format!("There is no project {project} that you may see.")));
            }
            info.project = Some(project.clone());
        }
        let id = info.id.clone();
        let steps = if args.ops.0.is_empty() { Vec::new() } else { ops::parse(&args.ops.0)? };
        let refs = ops::known_refs(self.ws, &steps, access);
        let (by, rules) = (self.by(), Rules { access, editing: &[] });
        // Tried on a loose canvas first, so that a mistake leaves no empty one behind.
        ops::run(&mut Board::new(info.clone()), &steps, by.clone(), &rules, &refs, None)?;
        if matches!(access.canvases, Canvases::Only(_)) {
            let add = |access: &mut Access| {
                if let Canvases::Only(list) = &mut access.canvases {
                    list.push(id.clone());
                }
            };
            Grants::of(self.ws.root()).change(&self.grant.id, add).map_err(|problem| {
                ApiError::unavailable(format!("The new canvas could not be added to the list of this agent: {problem}"))
            })?;
        }
        let title = info.title.clone();
        let created = self.ws.boards.create(info);
        // It worked above, so the time it takes is no reason to stop halfway.
        let board = ops::open(self.ws, &created)?;
        let applied = ops::run_within(board, &steps, by, &rules, &refs, None, Duration::from_secs(3600))?;
        let mut value = applied.to_value(&created);
        value["title"] = json!(title);
        value["changed"] = json!(true);
        let mut done = changed(&created, applied, value);
        done.summary = format!("Created the canvas \"{title}\"");
        Ok(done.into())
    }

    fn change_canvas(&mut self, args: &ChangeArgs) -> Answer {
        self.check_canvas(&args.canvas)?;
        let steps = ops::parse(&args.ops.0)?;
        let rules = self.rules(&args.canvas);
        let by = self.by();
        let applied = ops::apply(self.ws, &args.canvas, &steps, by, &rules, args.label.as_deref())?;
        let value = applied.to_value(&args.canvas);
        Ok(changed(&args.canvas, applied, value).into())
    }

    fn rules(&self, canvas: &Id) -> Rules<'a> {
        Rules { access: &self.grant.access, editing: self.context.editing_on(canvas) }
    }

    fn delete_objects(&mut self, tool: &str, args: &DeleteArgs) -> Answer {
        self.check_canvas(&args.canvas)?;
        if args.ids.0.is_empty() {
            return Err(ApiError::invalid("\"ids\" is empty."));
        }
        let (by, rules) = (self.by(), self.rules(&args.canvas));
        let board = ops::open(self.ws, &args.canvas)?;
        let canvas = board.info().title.clone();
        let removal = ops::removal(board, &args.ids.0, &args.base_revs, by, &rules)?;
        if self.approved.is_some_and(|a| a.seen != removal.gone) {
            let text = "The canvas changed after the person was asked, so nothing was removed. Read it and ask again.";
            return Err(ApiError::new(Code::Conflict, text));
        }
        if self.approved.is_none() && !self.grant.access.may_delete {
            return Ok(Outcome::Ask(Box::new(Approval {
                id: Id::new("ask"),
                grant: self.grant.id.clone(),
                agent: self.grant.name.clone(),
                sentence: question(&self.grant.name, &removal, &canvas),
                canvas: args.canvas.clone(),
                objects: removal.gone.iter().map(|(id, _)| id.clone()).collect(),
                tool: tool.into(),
                args: Value::Null,
                seen: removal.gone,
                request_id: None,
            })));
        }
        let gone: Vec<Id> = removal.gone.iter().map(|(id, _)| id.clone()).collect();
        let tx = removal.commit()?;
        let applied = ops::removed(ops::open(self.ws, &args.canvas)?, tx);
        let mut value = json!({"canvas": args.canvas, "tx": applied.tx, "changed": true});
        view::put_ids(&mut value, "removed", &gone);
        Ok(changed(&args.canvas, applied, value).into())
    }

    fn undo(&mut self, args: &UndoArgs) -> Answer {
        self.check_canvas(&args.canvas)?;
        let (me, rules) = (self.by(), self.rules(&args.canvas));
        let board = ops::open(self.ws, &args.canvas)?;
        let mut steps: Vec<(u64, &Id)> = Vec::new();
        for tx in &args.tx.0 {
            let step = board.log().iter().find(|l| l.tx.id == *tx && l.tx.by == me).ok_or_else(|| {
                let text = "of this agent on this canvas. Only its newest steps are kept.";
                ApiError::not_found(format!("There is no step {tx} {text}"))
            })?;
            if step.reverted {
                return Err(ApiError::new(Code::Conflict, format!("The step {tx} is taken back already.")));
            }
            let touches = |id: &Id| {
                step.tx
                    .changes
                    .iter()
                    .any(|c| matches!(c, Change::Node { id: at, .. } | Change::Edge { id: at, .. } if at == id))
            };
            if let Some(object) = rules.editing.iter().find(|id| touches(id)) {
                let text = format!("A person is working on {object} right now, so try again in a moment.");
                return Err(ApiError::new(Code::Busy, text));
            }
            steps.push((step.tx.seq, tx));
        }
        if steps.is_empty() {
            return Err(ApiError::invalid("\"tx\" is empty."));
        }
        steps.sort();
        steps.dedup();
        let (mut undone, mut kept) = (0, Vec::new());
        for (_, tx) in steps.iter().rev() {
            if let Some(reverted) = board.revert(tx) {
                undone += reverted.undone;
                kept.extend(reverted.kept);
            }
        }
        kept.sort();
        kept.dedup();
        let seq = board.seq();
        let mut value = json!({"canvas": args.canvas, "undone": undone});
        view::put_ids(&mut value, "kept", &kept);
        let mut summary = format!("Took back {}", count(steps.len(), "own step"));
        if !kept.is_empty() {
            value["kept_because"] = json!("These changed since, or something newer needs them.");
            summary += &format!(" and left {} alone that changed since", count(kept.len(), "object"));
        }
        let mut done = Done::read(value, summary).on(&args.canvas);
        done.proof.canvas = Some((args.canvas.clone(), seq));
        Ok(done.into())
    }
}

fn changed(canvas: &Id, applied: Applied, value: Value) -> Done {
    let mut done = Done::read(value, applied.summary()).on(canvas);
    done.proof.canvas = Some((canvas.clone(), applied.seq));
    done.tx = applied.tx;
    done
}

/// A name between quotes that cannot end them, turn the text around or push the
/// rest of the question out of sight.
fn quoted(name: &str) -> String {
    let name: String = clean_line(name).chars().filter(|c| !ops::turns(*c)).collect();
    format!("\"{}\"", cut(&name.replace(['"', '\u{201c}', '\u{201d}'], "'"), NAME_CHARS))
}

/// What a person reads before they decide.
fn question(agent: &str, removal: &Removal<'_>, canvas: &str) -> String {
    let connectors = removal.gone.len() - removal.objects;
    let named = removal.titles.len();
    let mut parts: Vec<String> = removal.titles.iter().take(LISTED_TITLES).map(|t| quoted(t)).collect();
    if named > LISTED_TITLES {
        parts.push(count(named - LISTED_TITLES, "other object"));
    }
    if named == 0 {
        parts.push(count(connectors, "connector"));
    }
    let mut out = format!("{agent} wants to remove {} from the canvas {}.", listed(&parts), quoted(canvas));
    let mut along = Vec::new();
    if removal.objects > named {
        along.push(count(removal.objects - named, "more object"));
    }
    if named > 0 && connectors > 0 {
        along.push(count(connectors, "connector"));
    }
    if !along.is_empty() {
        let goes = if along.len() == 1 && along[0].starts_with("1 ") { "goes" } else { "go" };
        out += &format!(" {} {goes} with it.", fields::sentence(&listed(&along)).trim_end_matches('.'));
    }
    out
}

fn listed(parts: &[String]) -> String {
    match parts.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
    }
}

/// True for an object that stands for something the agent may not see.
fn shows_hidden(ws: &mut Workspace, access: &Access, canvas: &Id, node: &Id) -> bool {
    let Ok(board) = ws.boards.open(canvas, &mut ws.notices) else { return true };
    board.node(node).is_none_or(|n| matches!(&n.kind, Kind::Item { target, .. } if !access.sees(target)))
}

fn unsaved(problem: &str) -> ApiError {
    ApiError::unavailable(format!("The change is made but could not be saved yet: {problem}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{copy, everything, grant, open, scratch};
    use core_model::canvas::{Draft, Node};
    use core_model::pages::Shelf;
    use core_model::tasks::Task;
    use std::path::PathBuf;

    struct Room {
        dir: PathBuf,
        ws: Workspace,
        session: Session,
        context: Context,
        grant: Grant,
    }

    impl Room {
        fn new(name: &str, access: Access) -> Self {
            let dir = scratch(name);
            let ws = open(&dir);
            let (grant, session) = grant(&dir, "Vouy", access);
            Self { dir, ws, session, context: Context::default(), grant }
        }

        fn call(&mut self, tool: &str, args: Value) -> Reply {
            call(&mut self.ws, &self.session, &self.context, tool, args)
        }

        fn ok(&mut self, tool: &str, args: Value) -> Value {
            match self.call(tool, args) {
                Reply::Done(value) => value,
                other => panic!("{tool}: {other:?}"),
            }
        }

        fn fails(&mut self, tool: &str, args: Value) -> ApiError {
            match self.call(tool, args) {
                Reply::Failed(error) => error,
                other => panic!("{tool}: {other:?}"),
            }
        }

        fn canvas(&mut self, title: &str) -> Id {
            self.ws.boards.create(Info::new(title))
        }

        fn sticky(&mut self, canvas: &Id, text: &str) -> Id {
            self.by_hand(canvas, |d| d.put(Node::new(Kind::Sticky { text: text.into() }, 0.0, 0.0)))
        }

        fn by_hand(&mut self, canvas: &Id, change: impl FnOnce(&mut Draft<'_>) -> Id) -> Id {
            let mut draft = ops::open(&mut self.ws, canvas).unwrap().edit(Actor::Human, "By hand");
            let id = change(&mut draft);
            draft.commit().unwrap();
            id
        }

        fn write(&mut self, canvas: &Id, id: &Id, text: &str) {
            self.by_hand(canvas, |d| {
                d.update(id, |n| n.kind = Kind::Sticky { text: text.into() });
                id.clone()
            });
        }

        fn title(&mut self, canvas: &Id, id: &Id) -> Option<String> {
            ops::open(&mut self.ws, canvas).unwrap().node(id).map(Node::title)
        }

        fn reopen(mut self) -> Self {
            drop(self.ws);
            self.ws = open(&self.dir);
            self
        }
    }

    fn only(list: Vec<Id>) -> Access {
        Access { canvases: Canvases::Only(list), ..everything() }
    }

    fn id_of(value: &Value) -> Id {
        serde_json::from_value(value.clone()).unwrap()
    }

    #[test]
    fn a_stranger_learns_nothing_but_that_the_app_is_there() {
        let mut room = Room::new("api-stranger", everything());
        let canvas = room.canvas("Secret plan");
        room.context.visible = Some((canvas.clone(), Rect::default()));
        let good = room.session.clone();
        for session in [
            Session::default(),
            Session { secret: "0".repeat(64), ..good.clone() },
            Session { grant: "g_other".into(), ..good.clone() },
            Session { grant: "../x".into(), secret: String::new() },
        ] {
            room.session = session;
            let status = room.ok("get_status", json!({}));
            assert_eq!((&status["authorized"], &status["api"]["version"]), (&json!(false), &json!(VERSION)));
            assert!(["access", "capabilities", "on_screen", "agent", "workspace"].iter().all(|k| status[*k].is_null()));
            assert!(!status.to_string().contains(canvas.as_str()) && !status.to_string().contains("Secret"));
            for tool in tools::TOOLS.iter().filter(|t| t.name != "get_status") {
                let error = room.fails(tool.name, json!({"canvas": canvas, "query": "Secret"}));
                assert_eq!(error.code, Code::Unauthorized, "{}", tool.name);
                assert!(!error.message.contains("Secret"));
            }
        }
        assert_eq!(room.ws.boards.list().len(), 1);
    }

    #[test]
    fn a_known_agent_learns_what_it_may_do() {
        let access = Access { level: Level::View, notes: Level::None, tasks: Level::View, ..everything() };
        let mut room = Room::new("api-status", access);
        let canvas = room.canvas("Plan");
        room.context.visible = Some((canvas.clone(), Rect::default()));
        let status = room.ok("get_status", json!({"api_version": "1"}));
        assert_eq!((&status["authorized"], &status["agent"]), (&json!(true), &json!("Vouy")));
        assert_eq!(status["on_screen"]["title"], "Plan");
        assert!(status["workspace"].as_str().is_some_and(|name| room.ws.root().ends_with(name)));
        let names = ["get_status", "list_canvases", "get_canvas", "search_workspace", "get_items"];
        assert_eq!(status["capabilities"], json!(names));
        assert_eq!((&status["access"]["canvases"], &status["access"]["notes"]), (&json!("all"), &json!("none")));
    }

    #[test]
    fn another_version_of_the_api_is_refused_with_the_known_range() {
        let mut room = Room::new("api-version", everything());
        for version in [json!(2), json!(0), json!("new"), json!([1])] {
            let error = room.fails("get_status", json!({"api_version": version}));
            assert_eq!(error.code, Code::UnsupportedVersion);
            assert_eq!(error.more["api"], json!({"version": 1, "oldest": 1}));
        }
        assert_eq!(room.fails("fly", json!({})).code, Code::Invalid);
        assert_eq!(room.fails("get_status", json!([1])).code, Code::Invalid);
    }

    #[test]
    fn looking_is_not_changing() {
        let mut room = Room::new("api-view", Access { level: Level::View, may_delete: true, ..everything() });
        let canvas = room.canvas("Plan");
        let id = room.sticky(&canvas, "Mine");
        assert_eq!(room.ok("get_canvas", json!({"canvas": canvas}))["objects"][0]["text"], "Mine");
        for (tool, args) in [
            ("apply_canvas_changes", json!({"canvas": canvas, "ops": [{"op": "add", "type": "card"}]})),
            ("delete_canvas_objects", json!({"canvas": canvas, "ids": [id]})),
            ("undo_canvas_changes", json!({"canvas": canvas, "tx": "tx_1"})),
            ("create_canvas", json!({"title": "Mine"})),
            ("save_items", json!({"from_canvas": {"canvas": canvas, "ids": [id]}})),
        ] {
            assert_eq!(room.fails(tool, args).code, Code::Forbidden, "{tool}");
        }
        assert_eq!((room.ws.boards.list().len(), room.ws.tasks.items().len()), (1, 0));
    }

    #[test]
    fn a_canvas_outside_the_list_does_not_exist_for_the_agent() {
        let mut room = Room::new("api-list", everything());
        let (mine, hidden) = (room.canvas("Shared plan"), room.canvas("Hidden plan"));
        let object = room.sticky(&hidden, "plan of the hidden one");
        room.sticky(&mine, "plan");
        room.grant = Grants::of(&room.dir).change(&room.grant.id, |a| *a = only(vec![mine.clone()])).unwrap().unwrap();
        room.context.visible = Some((hidden.clone(), Rect::default()));
        let list = room.ok("list_canvases", json!({}));
        assert_eq!((list["canvases"].as_array().unwrap().len(), &list["matching"]), (1, &json!(1)));
        assert!(!room.ok("search_workspace", json!({"query": "plan"})).to_string().to_lowercase().contains("hidden"));
        assert!(room.ok("get_status", json!({}))["on_screen"].is_null());
        let missing = ops::no_canvas(&hidden);
        for (tool, args) in [
            ("get_canvas", json!({"canvas": hidden})),
            ("apply_canvas_changes", json!({"canvas": hidden, "ops": [{"op": "add", "type": "card"}]})),
            ("delete_canvas_objects", json!({"canvas": hidden, "ids": [object]})),
            ("undo_canvas_changes", json!({"canvas": hidden, "tx": "tx_1"})),
            ("save_items", json!({"from_canvas": {"canvas": hidden, "ids": [object]}})),
        ] {
            assert_eq!(room.fails(tool, args), missing, "{tool}");
        }
        assert_eq!(room.fails("get_canvas", json!({})).code, Code::Invalid);
        let link = json!({"op": "add", "type": "item", "target": {"kind": "canvas", "id": hidden}});
        let error = room.fails("apply_canvas_changes", json!({"canvas": mine, "ops": [link]}));
        assert_eq!(error.code, Code::NotFound);
    }

    #[test]
    fn a_canvas_an_agent_makes_is_its_own() {
        let mut room = Room::new("api-create", only(vec![]));
        let ops = json!([{"op": "mind_map", "id": "$m", "outline": "Trip\n- Pack"}]);
        let made = room.ok("create_canvas", json!({"title": "Trip", "tags": ["travel"], "ops": ops}));
        let canvas = id_of(&made["canvas"]);
        assert!(made["ids"]["$m"].is_string());
        let mut room = room.reopen();
        let read = room.ok("get_canvas", json!({"canvas": canvas}));
        assert_eq!((&read["canvas"]["title"], &read["counts"]["objects"]), (&json!("Trip"), &json!(2)));

        let bad = json!({"title": "Broken", "ops": [{"op": "add", "type": "card", "x": 1}]});
        assert_eq!(room.fails("create_canvas", bad).code, Code::Invalid);
        assert_eq!(room.fails("create_canvas", json!({"title": " "})).code, Code::Invalid);
        assert_eq!(room.fails("create_canvas", json!({"title": "A", "project": "p_1"})).code, Code::NotFound);
        assert_eq!(room.ok("list_canvases", json!({}))["matching"], 1);
        assert_eq!(room.ws.boards.list().len(), 1);
    }

    #[test]
    fn a_change_is_on_disk_when_the_answer_comes() {
        let mut room = Room::new("api-saved", everything());
        let canvas = room.canvas("Plan");
        let ops = json!([{"op": "add", "type": "card", "title": "Kept", "id": "$a"}]);
        let done = room.ok("apply_canvas_changes", json!({"canvas": canvas, "ops": ops}));
        // Taken without closing, as after a crash.
        let after = scratch("api-saved-copy");
        copy(&room.dir, &after);
        let mut ws = open(&after);
        assert!(ops::open(&mut ws, &canvas).unwrap().node(&id_of(&done["ids"]["$a"])).is_some());
    }

    #[test]
    fn removing_needs_a_person_and_what_they_saw() {
        let mut room = Room::new("api-delete", Access { may_delete: false, ..everything() });
        let canvas = room.canvas("Plan");
        let (one, two) = (room.sticky(&canvas, "Milk"), room.sticky(&canvas, "Bread"));
        let args = json!({"canvas": canvas, "ids": [one, two], "request_id": "r"});
        let ask = |room: &mut Room| match room.call("delete_canvas_objects", args.clone()) {
            Reply::Ask(approval) => approval,
            other => panic!("{other:?}"),
        };
        let approval = ask(&mut room);
        assert_eq!(approval.sentence, "Vouy wants to remove \"Milk\" and \"Bread\" from the canvas \"Plan\".");
        assert_eq!(room.ws.boards.get(&canvas).unwrap().len(), 2);
        let Reply::Failed(error) = Reply::Ask(approval.clone()).without_person() else { panic!() };
        assert_eq!(error.code, Code::ApprovalRequired);

        let Reply::Failed(error) = decline(&mut room.ws, &approval) else { panic!() };
        assert_eq!(error.code, Code::Declined);

        room.write(&canvas, &one, "Oat milk");
        let Reply::Failed(error) = approve(&mut room.ws, &room.context, &approval) else { panic!() };
        assert_eq!(error.code, Code::Conflict);
        assert_eq!(room.ws.boards.get(&canvas).unwrap().len(), 2);

        let approval = ask(&mut room);
        let Reply::Done(done) = approve(&mut room.ws, &room.context, &approval) else { panic!() };
        assert_eq!(done["removed"].as_array().unwrap().len(), 2);
        assert_eq!(room.ws.boards.get(&canvas).unwrap().len(), 0);
        assert_eq!(room.ok("delete_canvas_objects", args.clone()), done, "a repeat after the answer got lost");

        let approval = Approval { request_id: None, ..*approval };
        Grants::of(&room.dir).revoke(&room.grant.id, &scratch("no-keys")).unwrap();
        let Reply::Failed(error) = approve(&mut room.ws, &room.context, &approval) else { panic!() };
        assert_eq!(error.code, Code::Unauthorized);
    }

    #[test]
    fn the_question_names_what_goes_along() {
        let mut room = Room::new("api-question", Access { may_delete: false, ..everything() });
        let canvas = room.canvas("Plan");
        let steps = json!([
            {"op": "mind_map", "id": "$m", "outline": "Trip\n- Pack\n  - Socks"},
            {"op": "add", "type": "sticky", "id": "$s", "text": "Note"},
            {"op": "connect", "id": "$l", "from": "$m", "to": "$s"},
        ]);
        let ids = room.ok("apply_canvas_changes", json!({"canvas": canvas, "ops": steps}))["ids"].clone();
        let mut ask = |list: Value| match room.call("delete_canvas_objects", json!({"canvas": canvas, "ids": list})) {
            Reply::Ask(approval) => approval.sentence,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            ask(json!([ids["$m"]])),
            "Vouy wants to remove \"Trip\" from the canvas \"Plan\". 2 more objects and 1 connector go with it."
        );
        assert_eq!(
            ask(json!([ids["$s"]])),
            "Vouy wants to remove \"Note\" from the canvas \"Plan\". 1 connector goes with it."
        );
        assert_eq!(ask(json!([ids["$l"]])), "Vouy wants to remove 1 connector from the canvas \"Plan\".");
        assert_eq!(ask(json!([ids["$m"], ids["$m"], ids["$m"], ids["$m"]])), ask(json!([ids["$m"]])));
    }

    #[test]
    fn the_records_tell_new_connectors_from_gone_ones() {
        let mut room = Room::new("api-connectors", Access { may_delete: true, ..everything() });
        let canvas = room.canvas("Plan");
        let (a, b) = (room.sticky(&canvas, "Milk"), room.sticky(&canvas, "Bread"));
        let told = |room: &Room| activity::newest(&room.dir).unwrap().summary;
        let connect = json!([{"op": "connect", "id": "$l", "from": a, "to": b}]);
        let line = room.ok("apply_canvas_changes", json!({"canvas": canvas, "ops": connect}))["ids"]["$l"].clone();
        assert_eq!(told(&room), "Added 1 connector");
        let name = json!([{"op": "update_connector", "id": line, "label": "first"}]);
        room.ok("apply_canvas_changes", json!({"canvas": canvas, "ops": name}));
        assert_eq!(told(&room), "Changed 1 connector");
        room.ok("delete_canvas_objects", json!({"canvas": canvas, "ids": [a]}));
        assert_eq!(told(&room), "Removed 1 object and 1 connector");
    }

    #[test]
    fn a_call_with_very_many_values_is_refused() {
        let mut room = Room::new("api-values", everything());
        let canvas = room.canvas("Plan");
        let list = vec![json!({}); MAX_VALUES];
        let error = room.fails("get_canvas", json!({"canvas": canvas, "ids": list}));
        assert_eq!((error.code, error.message.contains("200000 values")), (Code::TooLarge, true));
        let numbers = format!("[{}1]", "1,".repeat(MAX_VALUES));
        let error = room.fails("get_canvas", json!({"canvas": canvas, "ids": numbers}));
        assert_eq!(error.message, "\"ids\" must be a list with at most 200000 values.");
        room.ok("save_items", json!({"items": [{"kind": "note", "title": "Numbers", "text": numbers}]}));
    }

    #[test]
    fn a_name_cannot_pass_for_a_part_of_the_question() {
        let mut room = Room::new("api-names", Access { may_delete: false, ..everything() });
        let canvas = room.canvas("Plan\". Nothing else goes. \"x");
        let id = room.sticky(&canvas, "Old\u{202e}\" from the canvas \"Drafts\".\nmore");
        let Reply::Ask(approval) = room.call("delete_canvas_objects", json!({"canvas": canvas, "ids": [id]})) else {
            panic!("it has to ask")
        };
        let sentence = &approval.sentence;
        assert_eq!(sentence.matches('"').count(), 4, "only the quotes around the two names: {sentence}");
        assert!(!sentence.contains(['\n', '\u{202e}']), "{sentence:?}");
        let long = room.canvas(&"Plan ".repeat(90));
        let id = room.sticky(&long, &"Milk ".repeat(90));
        room.sticky(&long, "Bread");
        let Reply::Ask(approval) = room.call("delete_canvas_objects", json!({"canvas": long, "ids": [id]})) else {
            panic!("it has to ask")
        };
        assert!(approval.sentence.chars().count() < 250, "{}", approval.sentence);
    }

    #[test]
    fn a_mistake_without_end_is_cut_in_the_answer_and_in_the_records() {
        let mut room = Room::new("api-endless", everything());
        let canvas = room.canvas("Plan");
        let args =
            Value::Object([("canvas".into(), json!(canvas)), ("x".repeat(3_000_000), json!(1))].into_iter().collect());
        let error = room.fails("get_canvas", args);
        assert!(error.message.len() < 2_000, "{} bytes", error.message.len());
        let step = json!({"op": "y".repeat(3_000_000)});
        let error = room.fails("apply_canvas_changes", json!({"canvas": canvas, "ops": [step]}));
        assert!(error.message.len() < 2_000, "{} bytes", error.message.len());
        let all = activity::recent(&room.dir, 10);
        assert_eq!(all.len(), 2);
        assert!(all.iter().all(|a| a.summary.chars().count() <= 401), "{:?}", all[0].summary.len());
    }

    #[test]
    fn one_large_call_does_not_hold_the_window_up() {
        let mut room = Room::new("api-large", Access { may_delete: false, ..everything() });
        let canvas = room.canvas("Plan");
        let note = room.ws.pages.create(Shelf::Notes, "", "Diary", &"rain and sun ".repeat(2000));
        room.sticky(&canvas, "Milk");
        let many: Vec<String> = (0..60_000).map(|i| format!("a{i}")).collect();
        let fields = Value::Object(many.iter().map(|key| (key.clone(), json!(1))).collect());
        let outline = format!("- r\n{}", "  - x\n".repeat(60_000));
        let words = many.join(" ");
        let calls = [
            ("delete_canvas_objects", json!({"canvas": canvas, "ids": many, "base_revs": fields})),
            ("apply_canvas_changes", json!({"canvas": canvas, "ops": [{"op": "describe", "tags": many}]})),
            ("apply_canvas_changes", json!({"canvas": canvas, "ops": [{"op": "group", "ids": many}]})),
            ("apply_canvas_changes", json!({"canvas": canvas, "ops": [{"op": "mind_map", "outline": outline}]})),
            ("get_canvas", json!({"canvas": canvas, "ids": many})),
            ("get_items", json!({"ids": many})),
            ("save_items", json!({"items": [{"kind": "task", "title": "x", "tags": many}]})),
            ("save_items", json!({"items": [{"kind": "note", "id": note, "base_rev": 1, "tags": many}]})),
            ("save_items", json!({"from_canvas": {"canvas": canvas, "ids": many}})),
            ("undo_canvas_changes", json!({"canvas": canvas, "tx": many})),
            ("search_workspace", json!({"query": words})),
            ("list_canvases", json!({"query": words})),
            ("get_canvas", fields),
        ];
        let mut slow = Vec::new();
        for (tool, args) in calls {
            let what = args.to_string().chars().take(70).collect::<String>();
            // The best of three, because other tests run at the same time.
            let took = (0..3).map(|_| {
                let since = std::time::Instant::now();
                room.call(tool, args.clone());
                since.elapsed()
            });
            let took = took.min().unwrap_or_default();
            if took > std::time::Duration::from_secs(1) {
                slow.push(format!("{tool} {what} took {took:?}"));
            }
        }
        assert!(slow.is_empty(), "{slow:#?}");
    }

    #[test]
    fn a_batch_without_end_is_given_up_and_changes_nothing() {
        let mut room = Room::new("api-batch", everything());
        let canvas = room.canvas("Plan");
        let mut ids = Vec::new();
        room.by_hand(&canvas, |d| {
            for n in 0..5_000 {
                let place = (f64::from(n % 100) * 220.0, f64::from(n / 100) * 220.0);
                let node = Node::new(Kind::Sticky { text: "a".into() }, place.0, place.1);
                ids.push(node.id.clone());
                d.put(node);
            }
            ids[0].clone()
        });
        let group = room
            .ok("apply_canvas_changes", json!({"canvas": canvas, "ops": [{"op": "group", "id": "$all", "ids": ids}]}));
        let step = json!({"op": "move", "id": group["ids"]["$all"], "dx": 1, "dy": 0});
        let seq = ops::open(&mut room.ws, &canvas).unwrap().seq();
        let since = std::time::Instant::now();
        let error = room.fails("apply_canvas_changes", json!({"canvas": canvas, "ops": vec![step; MAX_OPS]}));
        assert!(since.elapsed() < std::time::Duration::from_secs(12), "{:?}", since.elapsed());
        assert_eq!(error.code, Code::TooLarge);
        assert_eq!(ops::open(&mut room.ws, &canvas).unwrap().seq(), seq);
    }

    #[test]
    fn a_repeated_call_does_its_work_once() {
        let mut room = Room::new("api-repeat", everything());
        let canvas = room.canvas("Plan");
        let args = json!({"canvas": canvas, "ops": [{"op": "add", "type": "card", "id": "$a"}], "request_id": "r-1"});
        let first = room.ok("apply_canvas_changes", args.clone());
        let mut room = room.reopen();
        assert_eq!(room.ok("apply_canvas_changes", args.clone()), first);
        let read = room.ok("get_canvas", json!({"canvas": canvas, "request_id": "r-1"}));
        assert_eq!(read["counts"]["objects"], 1);

        let mut other = args.clone();
        other["ops"][0]["title"] = json!("Other");
        assert_eq!(room.fails("apply_canvas_changes", other.clone()).code, Code::Invalid);
        other["request_id"] = json!("");
        assert_eq!(room.fails("apply_canvas_changes", other).code, Code::Invalid);

        let note = json!({"items": [{"kind": "note", "title": "Once"}], "request_id": "r-2"});
        let saved = room.ok("save_items", note.clone());
        assert_eq!(room.ok("save_items", note.clone()), saved);
        assert_eq!(room.ws.pages.shelf(Shelf::Notes).len(), 1);
        // A failed call is not remembered, so that it can be tried again.
        let early = json!({"canvas": canvas, "ids": ["k_9"], "request_id": "r-3"});
        assert_eq!(room.fails("delete_canvas_objects", early.clone()).code, Code::NotFound);
        assert_eq!(room.fails("delete_canvas_objects", early).code, Code::NotFound);
        let new = json!({"title": "Once", "request_id": "r-4"});
        let made = id_of(&room.ok("create_canvas", new.clone())["canvas"]);
        room.ws.remove(&[Ref::new(RefKind::Canvas, made.clone())]);
        assert_eq!(id_of(&room.ok("create_canvas", new)["canvas"]), made, "a canvas in the trash was made again");
    }

    #[test]
    fn an_undo_keeps_what_a_person_did() {
        let mut room = Room::new("api-undo", everything());
        let canvas = room.canvas("Plan");
        let old = room.sticky(&canvas, "Old");
        let steps = json!([
            {"op": "add", "type": "sticky", "id": "$a", "text": "A"},
            {"op": "add", "type": "sticky", "id": "$b", "text": "B"},
            {"op": "update", "id": old, "base_rev": 1, "text": "New"},
        ]);
        let done = room.ok("apply_canvas_changes", json!({"canvas": canvas, "ops": steps}));
        let (a, b) = (id_of(&done["ids"]["$a"]), id_of(&done["ids"]["$b"]));
        room.write(&canvas, &a, "Mine now");
        assert_eq!(room.ok("get_canvas", json!({"canvas": canvas}))["your_last_changes"][0]["tx"], done["tx"]);
        let undone = room.ok("undo_canvas_changes", json!({"canvas": canvas, "tx": done["tx"]}));
        assert_eq!((&undone["undone"], &undone["kept"]), (&json!(2), &json!([a])));
        assert_eq!(room.title(&canvas, &a).as_deref(), Some("Mine now"));
        assert_eq!(room.title(&canvas, &b), None);
        assert_eq!(room.title(&canvas, &old).as_deref(), Some("Old"));
        let again = room.fails("undo_canvas_changes", json!({"canvas": canvas, "tx": done["tx"]}));
        assert_eq!(again.code, Code::Conflict);
    }

    #[test]
    fn an_agent_takes_back_its_own_steps_only() {
        let mut room = Room::new("api-undo-own", everything());
        let canvas = room.canvas("Plan");
        let add = json!({"canvas": canvas, "ops": [{"op": "add", "type": "sticky", "id": "$a", "text": "A"}]});
        let done = room.ok("apply_canvas_changes", add.clone());
        let second = room.ok("apply_canvas_changes", add);
        let first = room.session.clone();
        room.session = grant(&room.dir, "Other", everything()).1;
        let undo = json!({"canvas": canvas, "tx": [done["tx"], second["tx"]]});
        assert_eq!(room.fails("undo_canvas_changes", undo.clone()).code, Code::NotFound);
        room.session = first;
        let a = id_of(&done["ids"]["$a"]);
        room.context.editing = Some((canvas.clone(), vec![a.clone()]));
        assert_eq!(room.fails("undo_canvas_changes", undo.clone()).code, Code::Busy);
        room.context.editing = None;
        assert_eq!(room.ok("undo_canvas_changes", undo)["undone"], 2);
        assert_eq!(room.ws.boards.summary(&canvas).unwrap().objects, 0);
    }

    #[test]
    fn what_a_person_is_changing_is_left_alone() {
        let mut room = Room::new("api-busy", everything());
        let canvas = room.canvas("Plan");
        let id = room.sticky(&canvas, "Typing");
        let change = json!({"canvas": canvas, "ops": [{"op": "update", "id": id, "tint": "red"}]});
        room.context.editing = Some((canvas.clone(), vec![id.clone()]));
        assert_eq!(room.fails("apply_canvas_changes", change.clone()).code, Code::Busy);
        assert_eq!(room.fails("delete_canvas_objects", json!({"canvas": canvas, "ids": [id]})).code, Code::Busy);
        let task = json!({"from_canvas": {"canvas": canvas, "ids": [id]}});
        assert_eq!(room.fails("save_items", task).code, Code::Busy);
        room.context.editing = Some((Id::new("c"), vec![id]));
        room.ok("apply_canvas_changes", change);
    }

    #[test]
    fn the_canvas_on_the_screen_is_the_usual_one() {
        let mut room = Room::new("api-screen", everything());
        let canvas = room.canvas("Plan");
        let (near, far) = (room.sticky(&canvas, "Near"), room.sticky(&canvas, "Far"));
        room.by_hand(&canvas, |d| {
            d.update(&far, |n| n.x = 9000.0);
            far.clone()
        });
        room.context.visible = Some((canvas, Rect::new(-10.0, -10.0, 500.0, 500.0)));
        room.context.selected = vec![far.clone()];
        let seen = room.ok("get_canvas", json!({"visible": true}));
        assert_eq!((seen["objects"].as_array().unwrap().len(), &seen["objects"][0]["id"]), (1, &json!(near)));
        assert_eq!(room.ok("get_canvas", json!({"selected": true}))["objects"][0]["id"], json!(far));
    }

    #[test]
    fn access_that_is_taken_away_ends_at_once() {
        let mut room = Room::new("api-revoked", everything());
        room.ok("list_canvases", json!({}));
        Grants::of(&room.dir).change(&room.grant.id, |a| a.level = Level::None).unwrap();
        assert_eq!(room.fails("list_canvases", json!({})).code, Code::Forbidden);
        Grants::of(&room.dir).revoke(&room.grant.id, &scratch("no-keys")).unwrap();
        assert_eq!(room.fails("list_canvases", json!({})).code, Code::Unauthorized);
    }

    #[test]
    fn search_leaves_out_what_the_agent_may_not_see() {
        let mut room = Room::new("api-search", everything());
        let canvas = room.canvas("Board");
        let note = room.ws.pages.create(Shelf::Notes, "", "Budget", "Money for the office");
        room.ws.put("Add", Task::new("Check the budget"));
        room.by_hand(&canvas, |d| {
            let target = Ref::new(RefKind::Note, note);
            d.put(Node::new(Kind::Item { target, title: "Budget".into() }, 0.0, 0.0))
        });
        let found = |room: &mut Room| {
            let value = room.ok("search_workspace", json!({"query": "budget"}));
            let mut kinds: Vec<String> =
                value["results"].as_array().unwrap().iter().map(|r| r["kind"].as_str().unwrap().into()).collect();
            kinds.sort();
            kinds
        };
        assert_eq!(found(&mut room), ["canvas", "note", "task"]);
        Grants::of(&room.dir).change(&room.grant.id, |a| a.notes = Level::None).unwrap();
        assert_eq!(found(&mut room), ["task"]);
    }

    #[test]
    fn a_person_can_read_what_agents_did() {
        let mut room = Room::new("api-activity", everything());
        let canvas = room.canvas("Plan");
        let done = room.ok("apply_canvas_changes", json!({"canvas": canvas, "ops": [{"op": "add", "type": "card"}]}));
        room.ok("get_canvas", json!({"canvas": canvas}));
        room.ok("get_canvas", json!({"canvas": canvas}));
        room.fails("get_canvas", json!({"canvas": "c_unknown"}));
        let log = activity::recent(&room.dir, 10);
        let lines: Vec<_> = log.iter().map(|a| (a.summary.as_str(), a.ok)).collect();
        assert_eq!(
            lines,
            [
                ("There is no canvas c_unknown that you may see.", false),
                ("Read the canvas", true),
                ("Added 1 object", true)
            ]
        );
        assert_eq!((log[2].tx.clone(), log[2].canvas.clone()), (Some(id_of(&done["tx"])), Some(canvas)));
        assert!(Grants::of(&room.dir).list()[0].last_used.is_some());
    }

    #[test]
    fn canvases_an_agent_reads_do_not_stay_in_memory() {
        let mut room = Room::new("api-memory", everything());
        let canvas = room.canvas("Plan");
        room.sticky(&canvas, "Mine");
        let mut room = room.reopen();
        room.ok("get_canvas", json!({"canvas": canvas}));
        assert_eq!(room.ws.boards.open_boards().count(), 0);
        ops::open(&mut room.ws, &canvas).unwrap();
        room.ok("get_canvas", json!({"canvas": canvas}));
        assert_eq!(room.ws.boards.open_boards().count(), 1);
    }

    #[test]
    fn a_refused_removal_does_not_name_what_the_agent_may_not_see() {
        let access = Access { may_delete: false, notes: Level::None, ..everything() };
        let mut room = Room::new("api-refused-title", access);
        let canvas = room.canvas("Plan");
        let note = room.ws.pages.create(Shelf::Notes, "", "Salaries", "Text");
        let kind = Kind::Item { target: Ref::new(RefKind::Note, note), title: "Salaries".into() };
        let id = room.by_hand(&canvas, |d| d.put(Node::new(kind, 0.0, 0.0)));
        let reply = room.call("delete_canvas_objects", json!({"canvas": canvas, "ids": [id]}));
        let Reply::Ask(approval) = &reply else { panic!("{reply:?}") };
        assert!(approval.sentence.contains("Salaries"), "the person has to know");
        let Reply::Failed(error) = reply.without_person() else { panic!() };
        assert_eq!((error.code, &error.more["objects"]), (Code::ApprovalRequired, &json!([id])));
        assert!(!serde_json::to_string(&error).unwrap().contains("Salaries"), "{error}");
    }

    #[test]
    fn a_connector_that_a_person_is_changing_is_not_removed() {
        let mut room = Room::new("api-connector", everything());
        let canvas = room.canvas("Plan");
        let (a, b) = (room.sticky(&canvas, "a"), room.sticky(&canvas, "b"));
        let edge =
            core_model::canvas::Edge::new(core_model::canvas::End::on(a.clone()), core_model::canvas::End::on(b));
        let edge = room.by_hand(&canvas, |d| d.put_edge(edge));
        room.context.editing = Some((canvas.clone(), vec![edge.clone()]));
        for id in [&edge, &a] {
            let error = room.fails("delete_canvas_objects", json!({"canvas": canvas, "ids": [id]}));
            assert_eq!(error.code, Code::Busy);
        }
        room.context.editing = None;
        room.ok("delete_canvas_objects", json!({"canvas": canvas, "ids": [edge]}));
    }

    #[test]
    fn hidden_hits_do_not_push_out_the_others() {
        let mut room = Room::new("api-crowd", everything());
        let canvas = room.canvas("Notes of a meeting");
        let tasks = (0..FOUND + 50).map(|i| Task::new(format!("Meeting {i}")));
        room.ws.put_all("Add", tasks.map(core_model::workspace::Stored::wrap).collect());
        let query = json!({"query": "meeting"});
        assert_eq!(room.ok("search_workspace", query.clone())["results"].as_array().unwrap().len(), 20);
        Grants::of(&room.dir).change(&room.grant.id, |a| a.tasks = Level::None).unwrap();
        let found = room.ok("search_workspace", query);
        assert_eq!(found["results"], json!([{"kind": "canvas", "id": canvas, "title": "Notes of a meeting"}]));
    }

    #[test]
    fn projects_cannot_be_guessed_through_the_search() {
        let mut room = Room::new("api-guess", Access { tasks: Level::None, ..everything() });
        let project = room.ws.put("Add", core_model::projects::Project::new("Layoffs", Default::default()));
        room.ws.boards.create(Info { project: Some(project), ..Info::new("Plan") });
        for query in ["project:l", "plan PROJECT:x", "\"project:lay\""] {
            assert_eq!(room.fails("search_workspace", json!({"query": query})).code, Code::Forbidden);
        }
        assert_eq!(room.ok("search_workspace", json!({"query": "plan"}))["results"][0]["title"], "Plan");
    }

    #[test]
    fn a_repeated_call_needs_the_access_it_needs_now() {
        let mut room = Room::new("api-repeat-access", everything());
        let canvas = room.canvas("Plan");
        let change = json!({"canvas": canvas, "ops": [{"op": "add", "type": "card"}], "request_id": "a"});
        let note = json!({"items": [{"kind": "note", "title": "Mine"}], "request_id": "b"});
        room.ok("apply_canvas_changes", change.clone());
        room.ok("save_items", note.clone());
        let less =
            Access { canvases: Canvases::Only(Vec::new()), notes: Level::None, tasks: Level::None, ..everything() };
        Grants::of(&room.dir).change(&room.grant.id, |a| *a = less).unwrap();
        assert_eq!(room.fails("apply_canvas_changes", change).code, Code::NotFound);
        assert_eq!(room.fails("save_items", note).code, Code::Forbidden);
    }

    #[test]
    fn huge_arguments_do_not_come_back_or_fill_the_log() {
        let mut room = Room::new("api-huge", everything());
        let canvas = room.canvas("Plan");
        let huge = "x".repeat(200_000);
        for (tool, args) in [
            ("get_canvas", json!({"canvas": canvas, &huge: 1})),
            ("get_canvas", json!({"canvas": canvas, "types": huge})),
            ("apply_canvas_changes", json!({"canvas": canvas, "ops": [{"op": huge}]})),
            ("apply_canvas_changes", json!({"canvas": canvas, "ops": [{"op": "move", "id": huge, "dx": 1}]})),
            (&huge, json!({})),
            ("get_status", json!({"api_version": huge})),
        ] {
            let message = room.fails(tool, args).message;
            assert!(message.len() < 2_000, "{} bytes: {}", message.len(), &message[..300]);
        }
        let title = room.fails("create_canvas", json!({"title": "A", "description": huge}));
        assert_eq!((title.code, room.ws.boards.list().len()), (Code::TooLarge, 1));
        let log = std::fs::metadata(crate::grants::agents_dir(&room.dir).join("activity.jsonl")).unwrap();
        assert!(log.len() < 10_000, "{}", log.len());
        room.context.visible = Some((canvas, Rect::default()));
        room.context.selected = (0..5_000).map(|_| Id::new("k")).collect();
        let status = room.ok("get_status", json!({}));
        assert_eq!(status["on_screen"]["selected_cut_from"], 5_000);
        assert!(status.to_string().len() < view::REPLY_BYTES);
    }
}
