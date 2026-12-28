//! What an agent did just now, told in one line while its canvas is not open.

use super::runs::{Did, covers, join};
use super::{OldPage, Step};
use crate::route::Route;
use crate::shell::{Cmd, Shell};
use bridge::activity::Activity;
use core_model::{Id, Ref, RefKind};
use serde_json::Value;
use std::collections::BTreeSet;

const NAME_CHARS: usize = 40;

/// Several calls of one agent in one place, told as one.
#[derive(Default)]
pub struct News {
    topic: String,
    made: bool,
    pages: bool,
    things: BTreeSet<Id>,
    uncounted: usize,
    /// Nothing when a part of it cannot be taken back.
    steps: Option<Vec<Step>>,
}

impl News {
    fn count(&self) -> usize {
        self.things.len() + self.uncounted
    }
}

/// `step` is the step in the history of the workspace, when the call made one,
/// and `pages` are those it was about.
pub fn tell(shell: &mut Shell, entry: &Activity, value: &Value, step: Option<u64>, pages: Vec<OldPage>) {
    let saved = refs(value);
    let steps = if entry.canvas.is_none() { every_step(shell, &saved, step, &pages) } else { Vec::new() };
    let (at, agent) = (entry.at, entry.agent.clone());
    shell.agents.records.keep(Did { at, agent, things: saved.clone(), steps, undone: false });
    match &entry.canvas {
        Some(canvas) if saved.is_empty() => on_canvas(shell, entry, canvas, value),
        _ => in_lists(shell, entry, &saved, step, pages),
    }
}

fn on_canvas(shell: &mut Shell, entry: &Activity, canvas: &Id, value: &Value) {
    if shell.route == Route::Canvas(canvas.clone()) {
        return;
    }
    let topic = format!("{} {canvas}", entry.agent);
    let mut news = recall(shell, &topic);
    let target = Ref::new(RefKind::Canvas, canvas.clone());
    let place = name(shell.ws.title_of(&target).unwrap_or_default(), "an untitled canvas");
    let text = if entry.tool == "undo_canvas_changes" {
        news = News { topic, ..News::default() };
        format!("{} took back its own changes in {place}", entry.agent)
    } else {
        news.made |= entry.tool == "create_canvas";
        news.things.extend(ids(value));
        news.uncounted += value["revs_left_out"].as_u64().unwrap_or(0) as usize;
        if let (Some(steps), Some(tx)) = (&mut news.steps, &entry.tx) {
            steps.push(Step::OnCanvas { canvas: canvas.clone(), tx: tx.clone() });
        }
        match (news.made, news.count()) {
            (true, _) => format!("{} made the canvas {place}", entry.agent),
            (false, 0) if entry.tx.is_none() => return,
            (false, 0) => format!("{} changed the details of {place}", entry.agent),
            (false, 1) => format!("{} changed 1 thing in {place}", entry.agent),
            (false, n) => format!("{} changed {n} things in {place}", entry.agent),
        }
    };
    let there = |id: &&Id| shell.ws.boards.get(canvas).is_none_or(|b| b.node(id).is_some());
    let show = match news.things.iter().find(there) {
        Some(node) => Cmd::OpenNode(canvas.clone(), node.clone()),
        None => Cmd::Open(target.clone()),
    };
    let undo = if news.made { Some(Cmd::Delete(vec![target])) } else { take_back(&news) };
    publish(shell, news, text, show, undo);
}

fn in_lists(shell: &mut Shell, entry: &Activity, saved: &[Ref], step: Option<u64>, pages: Vec<OldPage>) {
    let is_open =
        |r: &Ref| shell.route_to(r).is_some_and(|route| route == shell.route) || shell.peek.as_ref() == Some(r);
    let Some(first) = saved.first() else { return };
    // The history of a page has only what the person did in it.
    if pages.is_empty() && saved.iter().all(is_open) {
        return;
    }
    let mut news = recall(shell, &format!("{} lists", entry.agent));
    let is_new = |r: &&Ref| !news.things.contains(&r.id);
    let fresh: Vec<Id> = saved.iter().filter(is_new).map(|r| r.id.clone()).collect();
    news.things.extend(fresh);
    news.pages |= saved.iter().any(|r| r.kind != RefKind::Task);
    let steps = if entry.canvas.is_none() { steps_of(shell, saved, step, pages) } else { None };
    news.steps = news.steps.take().zip(steps).map(|(old, new)| new.into_iter().fold(old, joined));
    let text = match news.count() {
        1 => {
            let title = name(shell.name_of(first).unwrap_or_default(), "an untitled page");
            format!("{} saved {title}", entry.agent)
        }
        n if news.pages => format!("{} saved {n} tasks and pages", entry.agent),
        n => format!("{} saved {n} tasks", entry.agent),
    };
    let undo = take_back(&news);
    publish(shell, news, text, Cmd::Open(first.clone()), undo);
}

/// What takes back all that was saved. Nothing when a page is new.
fn steps_of(shell: &Shell, saved: &[Ref], step: Option<u64>, pages: Vec<OldPage>) -> Option<Vec<Step>> {
    let tasks = saved.iter().filter(|r| r.kind == RefKind::Task).count();
    if tasks + pages.len() != saved.len() {
        return None;
    }
    let mut steps = if tasks > 0 { vec![Step::InWorkspace(step?)] } else { Vec::new() };
    for mut page in pages {
        page.revs.1 = shell.ws.pages.get(&page.id)?.rev;
        steps.push(Step::OnPage(Box::new(page)));
    }
    Some(steps)
}

/// The same with new pages, which go to the trash.
fn every_step(shell: &Shell, saved: &[Ref], step: Option<u64>, pages: &[OldPage]) -> Vec<Step> {
    let tasks = step.filter(|_| saved.iter().any(|r| r.kind == RefKind::Task)).map(Step::InWorkspace);
    let page = |r: &Ref| {
        let rev = shell.ws.pages.get(&r.id)?.rev;
        Some(match pages.iter().find(|p| p.id == r.id) {
            Some(old) => Step::OnPage(Box::new(OldPage { revs: (old.revs.0, rev), ..old.clone() })),
            None => Step::NewPage { id: r.id.clone(), rev },
        })
    };
    tasks.into_iter().chain(saved.iter().filter_map(page)).collect()
}

/// Two changes of a page with nothing between them are one step.
fn joined(mut steps: Vec<Step>, next: Step) -> Vec<Step> {
    if !steps.iter_mut().any(|step| join(step, &next)) {
        steps.push(next);
    }
    steps
}

/// What was told about `topic` and can still be read.
fn recall(shell: &mut Shell, topic: &str) -> News {
    let toasts = &shell.toasts;
    let news = &mut shell.agents.news;
    news.retain(|n| toasts.has(&n.topic));
    match news.iter().position(|n| n.topic == topic) {
        Some(at) => news.remove(at),
        None => News { topic: topic.into(), steps: Some(Vec::new()), ..News::default() },
    }
}

/// Nothing is offered any more for steps that were taken back.
pub fn forget(shell: &mut Shell, steps: &[Step]) {
    let toasts = &mut shell.toasts;
    shell.agents.news.retain(|news| {
        let gone = news.steps.iter().flatten().any(|step| steps.iter().any(|s| covers(s, step) || covers(step, s)));
        if gone {
            toasts.drop_topic(&news.topic);
        }
        !gone
    });
}

fn publish(shell: &mut Shell, news: News, text: String, show: Cmd, undo: Option<Cmd>) {
    let mut actions = vec![("Show".to_string(), show)];
    actions.extend(undo.map(|cmd| ("Undo".to_string(), cmd)));
    shell.toasts.agent(&news.topic, text, actions);
    shell.agents.news.push(news);
}

fn take_back(news: &News) -> Option<Cmd> {
    news.steps.clone().filter(|s| !s.is_empty()).map(Cmd::TakeBackAgent)
}

fn name(title: String, untitled: &str) -> String {
    match title.trim() {
        "" => untitled.into(),
        title if title.chars().count() > NAME_CHARS => {
            format!("{}…", title.chars().take(NAME_CHARS).collect::<String>().trim_end())
        }
        title => title.into(),
    }
}

/// The objects and connectors that an answer names.
fn ids(value: &Value) -> Vec<Id> {
    let revs = value["revs"].as_object().into_iter().flat_map(|m| m.keys().map(String::as_str));
    let removed = value["removed"].as_array().into_iter().flatten().filter_map(Value::as_str);
    revs.chain(removed).filter_map(Id::parse).collect()
}

/// The tasks and pages that an answer names.
fn refs(value: &Value) -> Vec<Ref> {
    let saved = value["saved"].as_array().into_iter().flatten();
    let saved = saved.filter_map(|v| {
        let kind = serde_json::from_value(v["kind"].clone()).ok()?;
        Some(Ref::new(kind, v["id"].as_str().and_then(Id::parse)?))
    });
    let made = value["made"].as_array().into_iter().flatten();
    let made = made.filter_map(|v| v["task"].as_str().and_then(Id::parse)).map(|id| Ref::new(RefKind::Task, id));
    saved.chain(made).collect()
}
