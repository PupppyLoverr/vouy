//! Lets agents work in the workspace that is open, tells the person what they
//! did, and asks where an agent may not decide alone.

mod card;
pub mod guide;
mod news;
mod records;
pub mod runs;
pub mod vouy;

pub use card::ask;

use crate::app::in_front;
use crate::remind::notify;
use crate::route::Route;
use crate::shell::Shell;
use crate::views::agents::Page;
use bridge::activity::{self, Activity};
use bridge::endpoint::{Endpoint, Request};
use bridge::grants::{Grants, keys_dir};
use bridge::{ApiError, Approval, Code, Context, Reply, api, fields, tools};
use core_model::canvas::{Board, Kind};
use core_model::history::Author;
use core_model::tasks::Task;
use core_model::{Id, Ref, RefKind, Workspace, brand};
use eframe::egui;
use egui::{Event, UserAttentionType, ViewportCommand};
use news::News;
use records::Records;
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use vouy::Vouy;

/// What calls may take of one frame. A call that has begun is finished.
const SLICE: Duration = Duration::from_millis(16);
/// No answer after this time is a refusal. The agent itself gives up a minute
/// later, so it still hears the reason.
const PATIENCE: Duration = Duration::from_secs(8 * 60);
/// An agent that was refused this often in a row, and asks again this soon, does
/// not get the middle of the window any more.
const REFUSALS: usize = 3;
const REFUSED: Duration = Duration::from_secs(60);
/// At most one notification of the system in this time.
const QUIET: Duration = Duration::from_secs(30);

/// After so many seconds without a key nobody writes in a page or task any more.
const WRITING: f64 = 5.0;
/// The most of a pause that passes from one frame to the next, in seconds.
const FRAME: f64 = 0.25;

/// How long a canvas stays in memory after an agent used it. Reading and writing
/// a large one for every call would take longer than a frame.
const WARM: Duration = Duration::from_secs(20);
const WARM_CANVASES: usize = 3;

/// Something an agent did that can be taken back by itself.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    OnCanvas {
        canvas: Id,
        tx: Id,
    },
    InWorkspace(u64),
    OnPage(Box<OldPage>),
    /// A page that was made. It goes to the trash as long as it is at `rev`.
    NewPage {
        id: Id,
        rev: u64,
    },
}

/// A page as it was before an agent changed it.
#[derive(Clone, Debug, PartialEq)]
pub struct OldPage {
    id: Id,
    /// The revision it had, and the one that the change led to.
    revs: (u64, u64),
    title: String,
    tags: Vec<String>,
    project: Option<Id>,
    body: Arc<str>,
}

impl OldPage {
    fn read(ws: &mut Workspace, id: Id) -> Option<Self> {
        let body = ws.pages.body(&id)?;
        let page = ws.pages.get(&id)?;
        let (title, tags, project) = (page.title.clone(), page.tags.clone(), page.project.clone());
        Some(Self { revs: (page.rev, page.rev), title, tags, project, body, id })
    }

    /// Returns false when the page changed since.
    fn put_back(&self, ws: &mut Workspace) -> bool {
        if ws.pages.get(&self.id).is_none_or(|page| page.rev != self.revs.1) {
            return false;
        }
        ws.pages.rename(&self.id, &self.title, &ws.writer);
        ws.pages.set_body(&self.id, &self.body, Author::You);
        ws.pages.edit(&self.id, |page| (page.tags, page.project) = (self.tags.clone(), self.project.clone()))
    }
}

/// What waits for the person.
struct Question {
    request: Request,
    approval: Approval,
    /// An icon and a name for each object that goes, when the sentence does not
    /// name them all.
    things: Vec<(&'static str, String)>,
    /// The object to look at.
    first: Option<Id>,
    until: Instant,
    /// Since when the person can read the card in peace, in the time of the window.
    since: Option<f64>,
    /// It waits at the edge of the window, and the person goes on.
    aside: bool,
    /// The agent asks again and again.
    again: bool,
}

pub struct Agents {
    endpoint: Option<Endpoint>,
    problem: Option<String>,
    /// Calls that no frame had time for yet.
    waiting: VecDeque<Request>,
    /// Until then the window is only for the person, after calls that took long.
    rest: Option<Instant>,
    questions: VecDeque<Question>,
    /// Canvases that are open only for agents, and until when.
    warm: Vec<(Id, Instant)>,
    news: Vec<News>,
    /// How often a person refused each grant in a row, and when they did last.
    refused: HashMap<Id, (usize, Instant)>,
    notified: Option<Instant>,
    /// When a key was pressed last, in the time of the window.
    typed: f64,
    /// How long no key was pressed. A frame counts for no more than `FRAME`,
    /// because a slow computer hears of a key only after it.
    quiet: f64,
    seen: f64,
    in_front: bool,
    /// A question is over everything else.
    asking: bool,
    /// What had the keyboard before that.
    held: Option<egui::Id>,
    patience: Duration,
    pub records: Records,
    pub vouy: Vouy,
    pub page: Page,
}

impl Default for Agents {
    fn default() -> Self {
        Self {
            endpoint: None,
            problem: None,
            waiting: VecDeque::new(),
            rest: None,
            questions: VecDeque::new(),
            warm: Vec::new(),
            news: Vec::new(),
            refused: HashMap::new(),
            notified: None,
            typed: f64::MIN,
            quiet: f64::MAX,
            seen: 0.0,
            in_front: false,
            asking: false,
            held: None,
            patience: PATIENCE,
            records: Records::default(),
            vouy: Vouy::default(),
            page: Page::default(),
        }
    }
}

impl Agents {
    /// Why agents cannot reach this window although they are let in.
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// How far a question that waits at the upper edge of the window reaches down.
    pub fn reach(&self) -> f32 {
        if self.questions.front().is_some_and(|q| q.aside) { card::PILL_TOP + 40.0 } else { 0.0 }
    }

    /// Whether the window belongs to a question right now.
    pub fn asking(&self) -> bool {
        self.asking
    }
}

/// The switch as the settings file has it. Nothing when there is no such file.
pub fn switch_on_disk(config: &Path) -> Option<bool> {
    let bytes = std::fs::read(config).ok()?;
    serde_json::from_slice::<serde_json::Value>(&bytes).ok()?.get("agents_enabled")?.as_bool()
}

/// Lets agents in, or stops them at once.
pub fn turn(shell: &mut Shell, on: bool) {
    shell.config.agents_enabled = on;
    shell.save_config();
    follow_switch(shell);
}

/// The person came back to the window. Another program may have changed who
/// has access.
pub fn look_again(shell: &mut Shell) {
    shell.read_agents_switch();
    shell.agents.problem = None;
    shell.agents.records.forget();
    drop_revoked(shell);
}

/// Everything between two frames. It also runs while the window is hidden.
/// Returns true when an agent changed and saved something.
pub fn tick(shell: &mut Shell) -> bool {
    listen(shell);
    follow_switch(shell);
    let changed = serve(shell);
    settle(shell);
    cool_down(shell);
    vouy::hear(shell);
    changed
}

pub fn close(shell: &mut Shell) {
    shell.agents.waiting.clear();
    shell.agents.questions.clear();
    shell.agents.endpoint = None;
    calm_down(shell);
}

/// Notes when a key was pressed, before a page takes its keys out of the events.
fn listen(shell: &mut Shell) {
    let is_key = |e: &Event| matches!(e, Event::Text(_) | Event::Ime(_) | Event::Key { pressed: true, .. });
    let (now, key) = shell.ctx.input(|i| (i.time, i.events.iter().any(is_key)));
    let agents = &mut shell.agents;
    agents.quiet += (now - std::mem::replace(&mut agents.seen, now)).clamp(0.0, FRAME);
    if key {
        (agents.typed, agents.quiet) = (now, 0.0);
    }
}

fn follow_switch(shell: &mut Shell) {
    let agents = &mut shell.agents;
    match (shell.config.agents_enabled, agents.endpoint.is_some()) {
        (false, true) => stop(agents),
        (false, false) => agents.problem = None,
        (true, false) if agents.problem.is_none() => {
            let ctx = shell.ctx.clone();
            match Endpoint::start(shell.ws.root(), move || ctx.request_repaint()) {
                Ok(endpoint) => agents.endpoint = Some(endpoint),
                Err(error) => agents.problem = Some(format!("Agents cannot reach this window: {error}.")),
            }
        }
        _ => {}
    }
}

fn stop(agents: &mut Agents) {
    if let Some(endpoint) = agents.endpoint.take() {
        agents.waiting.extend(endpoint.requests());
    }
    let asked = agents.questions.drain(..).map(|q| q.request);
    let text = format!("Agents were turned off in the settings of {}. A person can turn them on.", brand::NAME);
    for request in agents.waiting.drain(..).chain(asked) {
        request.reply(Reply::Failed(ApiError::unavailable(text.clone())));
    }
}

fn serve(shell: &mut Shell) -> bool {
    let agents = &mut shell.agents;
    if let Some(endpoint) = &agents.endpoint {
        agents.waiting.extend(endpoint.requests());
    }
    let (began, mut changed) = (Instant::now(), false);
    if let Some(until) = agents.rest.filter(|until| *until > began) {
        if !agents.waiting.is_empty() {
            shell.ctx.request_repaint_after(until - began);
        }
        return false;
    }
    while let Some(request) = shell.agents.waiting.pop_front() {
        if !request.is_cancelled() {
            changed |= answer(shell, request);
        }
        if began.elapsed() >= SLICE {
            break;
        }
    }
    let took = began.elapsed();
    shell.agents.rest = (took > SLICE && in_front(&shell.ctx)).then(|| Instant::now() + took);
    if !shell.agents.waiting.is_empty() {
        shell.ctx.request_repaint();
    }
    changed
}

fn answer(shell: &mut Shell, mut request: Request) -> bool {
    let args = std::mem::take(&mut request.args);
    let (context, before) = (context(shell), before(shell, &request.tool, &args));
    let canvas = args.get("canvas").and_then(|v| v.as_str()).and_then(Id::parse);
    let canvas = canvas.filter(|id| shell.ws.boards.get(id).is_none() || shell.agents.warm.iter().any(|w| w.0 == *id));
    match api::call(&mut shell.ws, &request.session, &context, &request.tool, args) {
        Reply::Ask(approval) => {
            wait_for_person(shell, request, *approval);
            false
        }
        reply => {
            let changed = note(shell, &reply, before);
            if let (Some(canvas), Reply::Done(_)) = (canvas, &reply) {
                keep_warm(shell, canvas);
            }
            request.reply(reply);
            changed
        }
    }
}

fn keep_warm(shell: &mut Shell, canvas: Id) {
    let warm = &mut shell.agents.warm;
    warm.retain(|w| w.0 != canvas);
    if shell.ws.boards.open(&canvas, &mut shell.ws.notices).is_ok() {
        warm.push((canvas, Instant::now() + WARM));
    }
    if let Some(oldest) = warm.len().checked_sub(WARM_CANVASES + 1).and_then(|_| warm.first_mut()) {
        oldest.1 = Instant::now();
    }
}

/// Closes canvases that agents no longer use.
fn cool_down(shell: &mut Shell) {
    let now = Instant::now();
    for (canvas, until) in std::mem::take(&mut shell.agents.warm) {
        if until > now {
            shell.ctx.request_repaint_after(until - now);
            shell.agents.warm.push((canvas, until));
        } else if shell.route != Route::Canvas(canvas.clone()) {
            shell.ws.boards.close(&canvas, &shell.ws.writer);
        }
    }
}

/// What the person sees and works on at this moment.
fn context(shell: &Shell) -> Context {
    let focus = &shell.focus;
    Context {
        visible: focus.canvas.clone().zip(focus.visible),
        selected: focus.selected.clone(),
        editing: editing(shell),
        app_open: true,
    }
}

fn editing(shell: &Shell) -> Option<(Id, Vec<Id>)> {
    if !shell.focus.editing.is_empty() {
        return shell.focus.canvas.clone().map(|canvas| (canvas, shell.focus.editing.clone()));
    }
    // A page or task that someone writes in. Someone who went to another
    // window, such as the one of the agent, or who stopped to speak with it,
    // is not writing.
    let still = shell.ctx.input(|i| i.time) - shell.agents.typed;
    if !in_front(&shell.ctx) || shell.ctx.memory(|m| m.focused().is_none()) || still > WRITING {
        return None;
    }
    let page = match &shell.route {
        Route::Page(id) => Some(id.clone()),
        _ => None,
    };
    let details = shell.peek.as_ref().map(|p| p.id.clone());
    let first = page.clone().or_else(|| details.clone())?;
    Some((first, vec![details.or(page)?]))
}

/// How things were before a call that may change something.
struct Before {
    step: u64,
    entry: Option<Activity>,
    pages: Vec<OldPage>,
}

fn before(shell: &mut Shell, tool: &str, args: &Value) -> Option<Before> {
    let ws = &mut shell.ws;
    let named = fields::items(&args["items"]).unwrap_or_default();
    let ids = named.iter().filter_map(|item| item["id"].as_str().and_then(Id::parse));
    tools::find(tool).filter(|t| t.changes).map(|_| Before {
        step: ws.last_step(),
        entry: activity::newest(ws.root()),
        pages: ids.filter_map(|id| OldPage::read(ws, id)).collect(),
    })
}

/// Tells what a call did. Returns true when it changed something.
fn note(shell: &mut Shell, reply: &Reply, before: Option<Before>) -> bool {
    shell.agents.records.forget();
    if let Some(before) = &before {
        shell.ws.made_by_agent(before.step);
    }
    let (Reply::Done(value), Some(before)) = (reply, before) else { return false };
    // A call that was sent again is answered from memory and leaves no new entry.
    let entry = activity::newest(shell.ws.root()).filter(|e| before.entry.as_ref() != Some(e));
    let Some(entry) = entry else { return false };
    let step = Some(shell.ws.last_step()).filter(|s| *s != before.step);
    news::tell(shell, &entry, value, step, before.pages);
    true
}

// Questions

fn wait_for_person(shell: &mut Shell, request: Request, approval: Approval) {
    let named = approval.args["ids"].as_array().into_iter().flatten().filter_map(|v| v.as_str());
    let named: HashMap<&str, usize> = named.enumerate().map(|(at, id)| (id, at)).collect();
    let mut objects: Vec<&Id> = approval.objects.iter().collect();
    objects.sort_by_key(|id| named.get(id.as_str()).copied().unwrap_or(usize::MAX));
    let look = |board: &Board| -> Vec<(Id, &'static str, String)> {
        let nodes = objects.iter().filter_map(|id| board.node(id));
        nodes.map(|n| (n.id.clone(), icon_of(&n.kind), n.title())).collect()
    };
    let found = shell.ws.boards.peek(&approval.canvas, look).unwrap_or_default();
    let first = found.first().map(|(id, ..)| id.clone());
    let said = found.len() <= card::NAMED && found.iter().all(|(id, ..)| named.contains_key(id.as_str()));
    let things = if said { Vec::new() } else { found.into_iter().map(|(_, icon, title)| (icon, title)).collect() };
    let refused = shell.agents.refused.get(&approval.grant);
    let again = refused.is_some_and(|(times, at)| *times >= REFUSALS && at.elapsed() < REFUSED);
    if !again && !in_front(&shell.ctx) {
        call_person(shell, &approval);
    }
    let until = Instant::now() + shell.agents.patience;
    let question = Question { request, approval, things, first, until, since: None, aside: again, again };
    let questions = &mut shell.agents.questions;
    let at = questions.iter().position(|q| q.again && q.aside).filter(|_| !again);
    questions.insert(at.unwrap_or(questions.len()), question);
}

/// Asks someone who is not at the window to come to it.
fn call_person(shell: &mut Shell, approval: &Approval) {
    shell.ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(UserAttentionType::Critical));
    // On X11 the request would wait for the next thing the window says, and a
    // minimized window says nothing.
    shell.ctx.send_viewport_cmd(ViewportCommand::Title(brand::NAME.into()));
    let quiet = shell.agents.notified.is_some_and(|at| at.elapsed() < QUIET);
    if shell.config.system_notifications && !quiet {
        shell.agents.notified = Some(Instant::now());
        notify(format!("{} asks for permission", approval.agent), approval.sentence.clone());
    }
}

pub fn icon_of(kind: &Kind) -> &'static str {
    match kind {
        Kind::Card { .. } => "card",
        Kind::Sticky { .. } => "sticky",
        Kind::Text { .. } => "text",
        Kind::Shape { .. } => "shape",
        Kind::Image { .. } => "image",
        Kind::Link { .. } => "link",
        Kind::Item { .. } => "documents",
        Kind::Group { .. } => "group",
        Kind::Topic { .. } => "mindmap",
        Kind::Ink { .. } => "pen",
    }
}

/// Takes away questions that nobody waits for or that have no sense any more,
/// and refuses what nobody answered.
fn settle(shell: &mut Shell) {
    if shell.agents.questions.is_empty() {
        return;
    }
    let now = Instant::now();
    for question in std::mem::take(&mut shell.agents.questions) {
        if question.request.is_cancelled() {
            continue;
        }
        if shell.ws.boards.summary(&question.approval.canvas).is_none() {
            let text = "The canvas does not exist any more, so nothing was removed.";
            withdraw(shell, question, ApiError::not_found(text));
        } else if question.until > now {
            shell.agents.questions.push_back(question);
        } else {
            let agent = question.approval.agent.clone();
            let text = "Nobody answered in time, so this was not allowed. Nothing was changed.";
            withdraw(shell, question, ApiError::new(Code::Declined, text));
            shell.toasts.info(format!("{agent} asked for permission and nobody answered, so it was refused."));
        }
    }
    match shell.agents.questions.iter().map(|q| q.until).min() {
        Some(next) => shell.ctx.request_repaint_after(next.saturating_duration_since(now)),
        None => calm_down(shell),
    }
}

/// The window no longer asks for attention.
fn calm_down(shell: &Shell) {
    if shell.agents.questions.is_empty() {
        shell.ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(UserAttentionType::Reset));
    }
}

/// The person said no.
fn refuse(shell: &mut Shell, question: Question) {
    let reply = api::decline(&mut shell.ws, &question.approval);
    question.request.reply(reply);
    let refused = shell.agents.refused.entry(question.approval.grant).or_insert((0, Instant::now()));
    let times = if refused.1.elapsed() < REFUSED { refused.0 + 1 } else { 1 };
    *refused = (times, Instant::now());
    shell.agents.records.forget();
    calm_down(shell);
}

/// The question went away before anyone answered it.
fn withdraw(shell: &mut Shell, question: Question, why: ApiError) {
    let reply = api::withdraw(&mut shell.ws, &question.approval, why);
    question.request.reply(reply);
    shell.agents.records.forget();
    calm_down(shell);
}

fn allow(shell: &mut Shell, question: Question) {
    let approval = &question.approval;
    let (context, before) = (context(shell), before(shell, &approval.tool, &approval.args));
    let reply = api::approve(&mut shell.ws, &context, approval);
    if let Reply::Failed(error) = &reply {
        shell.toasts.error(match error.code {
            Code::Conflict => "The canvas changed in the meantime, so nothing was removed.".into(),
            Code::Busy => "One of these things is being edited, so nothing was removed.".into(),
            Code::NotFound => "Some of these things are gone already, so nothing was removed.".into(),
            Code::Forbidden => "One of these things is locked, or the agent may not change them any more, so nothing \
                                was removed."
                .into(),
            // It is removed and could not be saved yet.
            Code::Unavailable => error.message.clone(),
            _ => format!("Nothing was removed. {}", error.message),
        });
    }
    shell.agents.refused.remove(&question.approval.grant);
    note(shell, &reply, before);
    question.request.reply(reply);
    calm_down(shell);
}

/// Takes access away and answers what the agent still waits for.
pub fn revoke(shell: &mut Shell, grant: &Id) {
    let keys = keys_of(shell);
    if let Err(problem) = Grants::of(shell.ws.root()).revoke(grant, &keys) {
        return shell.toasts.error(problem);
    }
    shell.agents.records.forget();
    drop_revoked(shell);
}

fn drop_revoked(shell: &mut Shell) {
    let grants = Grants::of(shell.ws.root());
    for question in std::mem::take(&mut shell.agents.questions) {
        if grants.active(&question.approval.grant).is_some() {
            shell.agents.questions.push_back(question);
        } else {
            let text = "The access of this agent was taken away. Nothing was changed.";
            withdraw(shell, question, ApiError::new(Code::Declined, text));
        }
    }
}

/// The folder with the secrets of the agents, next to the settings.
pub fn keys_of(shell: &Shell) -> std::path::PathBuf {
    keys_dir(shell.config_path().parent().unwrap_or(Path::new("")))
}

// Taking back

/// How taking back went.
#[derive(Default)]
struct Tally {
    /// Steps that are gone as a whole, that went in part, and that stay.
    whole: usize,
    partly: usize,
    kept: usize,
    /// Steps that were taken back before.
    again: usize,
    /// How many things of the steps in part changed since.
    things: usize,
    names: Vec<String>,
    failed: Option<String>,
}

/// Takes back what agents did, the newest first. What changed since stays.
pub fn take_back(shell: &mut Shell, steps: &[Step]) {
    let mut tally = Tally::default();
    for (step, count) in runs::folded(steps).iter().rev() {
        take_back_one(shell, step, *count, &mut tally);
    }
    shell.agents.records.forget();
    news::forget(shell, steps);
    let text = tally.text();
    match tally.failed {
        Some(problem) => shell.toasts.error(problem),
        None => shell.toasts.info(text),
    }
}

fn take_back_one(shell: &mut Shell, step: &Step, count: usize, tally: &mut Tally) {
    let ws = &mut shell.ws;
    let page = |ws: &Workspace, id: &Id| ws.pages.get(id).map(|p| Ref::new(p.shelf.kind(), id.clone()));
    let mut now = None;
    let kept: Vec<Ref> = match step {
        Step::InWorkspace(number) => {
            let made = shell.agents.records.did_step(step).map(|d| d.things.clone()).unwrap_or_default();
            let tasks: Vec<Ref> = made.into_iter().filter(|r| r.kind == RefKind::Task).collect();
            let look = |ws: &Workspace| tasks.iter().map(|r| ws.get::<Task>(&r.id).cloned()).collect::<Vec<_>>();
            let before = look(ws);
            if ws.take_back(*number).is_none() {
                return tally.again += count;
            }
            let stayed = |((old, new), _): &((Option<Task>, Option<Task>), &Ref)| old.is_some() && old == new;
            let kept: Vec<Ref> =
                before.into_iter().zip(look(ws)).zip(&tasks).filter(stayed).map(|(_, r)| r.clone()).collect();
            if !kept.is_empty() && kept.len() == tasks.len() {
                tally.names.extend(kept.iter().map(|r| ws.title_of(r).unwrap_or_default()));
                return tally.kept += count;
            }
            kept
        }
        Step::OnPage(old) => {
            if !old.put_back(ws) {
                tally.names.extend(ws.pages.get(&old.id).map(|p| p.title.clone()));
                return tally.kept += count;
            }
            now = ws.pages.get(&old.id).map(|p| p.rev);
            Vec::new()
        }
        Step::NewPage { id, rev } => {
            let Some(target) = page(ws, id) else { return tally.again += count };
            if ws.pages.get(id).is_none_or(|p| p.rev != *rev) || ws.remove(&[target]) == 0 {
                tally.names.extend(ws.pages.get(id).map(|p| p.title.clone()));
                return tally.kept += count;
            }
            Vec::new()
        }
        Step::OnCanvas { canvas, tx } => {
            let was_open = ws.boards.get(canvas).is_some();
            let board = match ws.boards.open(canvas, &mut ws.notices) {
                Ok(board) => board,
                Err(problem) => return tally.failed = Some(problem),
            };
            let done = board.revert(tx);
            if !was_open {
                ws.boards.close(canvas, &ws.writer);
            }
            let Some(done) = done else { return tally.again += count };
            let target = Ref::new(RefKind::Canvas, canvas.clone());
            if done.undone == 0 && !done.kept.is_empty() {
                tally.names.extend(ws.title_of(&target));
                return tally.kept += count;
            }
            vec![target; done.kept.len()]
        }
    };
    if kept.is_empty() {
        tally.whole += count;
    } else {
        tally.partly += count;
        tally.things += kept.len();
        tally.names.extend(kept.iter().filter_map(|r| shell.ws.title_of(r)));
    }
    shell.agents.records.undone(step, now);
}

impl Tally {
    fn text(&self) -> String {
        let all = self.whole + self.partly + self.kept;
        if all == 0 && self.again > 0 {
            return "That was already taken back.".into();
        }
        if self.whole + self.partly == 0 {
            return "Nothing was taken back, because it all changed since.".into();
        }
        if self.partly + self.kept == 0 {
            return "Taken back.".into();
        }
        if self.kept == 0 && (all == 1 || self.whole == 0) {
            return match self.things {
                1 => "Taken back, except for one thing that changed since.".into(),
                n => format!("Taken back, except for {n} things that changed since."),
            };
        }
        let mut names: Vec<&str> = Vec::new();
        for name in &self.names {
            let name = crate::parts::named(name);
            if !names.contains(&name) {
                names.push(name);
            }
        }
        let who = match names.as_slice() {
            [] => "The rest".into(),
            [one] => (*one).to_string(),
            [one, two] => format!("{one} and {two}"),
            [one, two, rest @ ..] => format!("{one}, {two} and {} more", rest.len()),
        };
        let were = if self.whole == 1 { "was" } else { "were" };
        format!("{} of {all} steps {were} undone. {who} changed since.", self.whole)
    }
}

#[cfg(test)]
mod tests;
