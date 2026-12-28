//! Tasks, notes, documents, events and projects.

use crate::api::Done;
use crate::error::{ApiError, Code};
use crate::fields::{self, Flag, Many, Maybe, Whole};
use crate::grants::{Access, Level, agents_dir};
use crate::ops::{self, clean, clean_line, clean_tags, count};
use crate::replies::Proof;
use crate::view::{self, Page};
use core_model::calendar::{self, Event};
use core_model::canvas::{Kind, Limits};
use core_model::clock::{hour_text, parse_hour};
use core_model::history::Author;
use core_model::pages::Shelf;
use core_model::projects::Project;
use core_model::tasks::{MAX_MINUTES, Priority, State, Subtask, Task, TaskView};
use core_model::workspace::Stored;
use core_model::{Actor, Id, Ref, RefKind, Workspace, time};
use jiff::civil::{Date, Time};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::Path;

const MAX_ITEMS: usize = 100;
const MAX_NOTE: usize = 1_000_000;
const MAX_TITLE: usize = 500;
const NOTE_CHARS: usize = 8_000;
const EXCERPT_CHARS: usize = 300;
const EARLIER_TEXTS: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Day(Date);

impl<'de> Deserialize<'de> for Day {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        let text = String::deserialize(input).unwrap_or_default();
        text.parse().map(Day).map_err(|_| serde::de::Error::custom("must be a date such as 2026-12-31"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Hour(Time);

impl<'de> Deserialize<'de> for Hour {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        let text = String::deserialize(input).unwrap_or_default();
        parse_hour(&text).map(Hour).ok_or_else(|| serde::de::Error::custom("must be an hour such as 14:30"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum View {
    Open,
    Inbox,
    Today,
    Upcoming,
    Someday,
    Completed,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Query {
    kind: Option<RefKind>,
    ids: Option<Many<String>>,
    view: Option<View>,
    project: Option<Id>,
    tag: Option<String>,
    from: Option<Day>,
    to: Option<Day>,
    limit: Option<Whole>,
    cursor: Option<Whole>,
    full_text: Flag,
}

pub fn get(ws: &mut Workspace, access: &Access, query: &Query) -> Result<Done, ApiError> {
    let kind = query.kind.ok_or_else(|| ApiError::invalid("The field \"kind\" is missing."))?;
    if kind == RefKind::Canvas {
        return Err(ApiError::invalid("Read a canvas with get_canvas, or list them with list_canvases."));
    }
    let name = format!("{}s", kind.label().to_lowercase());
    if access.level_for(kind) < Level::View {
        return Err(ApiError::forbidden(format!("This agent may not see {name}.")));
    }
    let wrong = [
        ("view", query.view.is_some() && kind != RefKind::Task),
        ("from", query.from.is_some() && kind != RefKind::Event),
        ("to", query.to.is_some() && kind != RefKind::Event),
        ("tag", query.tag.is_some() && matches!(kind, RefKind::Event | RefKind::Project)),
        ("project", query.project.is_some() && kind == RefKind::Project),
    ];
    if let Some((field, _)) = wrong.iter().find(|(_, wrong)| *wrong) {
        return Err(ApiError::invalid(format!("\"{field}\" does not work for {name}.")));
    }
    let mut missing = Vec::new();
    if query.from.is_some() || query.to.is_some() {
        return agenda(ws, access, query);
    }
    let ids: Vec<Id> = match &query.ids {
        Some(ids) => {
            let is_there = |id: &Id| ws.title_of(&Ref::new(kind, id.clone())).is_some() && shelf_fits(ws, kind, id);
            let found = |id: &String| Id::parse(id).filter(is_there);
            missing = view::missing(ids.0.iter().filter(|id| found(id).is_none()));
            ids.0.iter().filter_map(found).collect()
        }
        None => list(ws, kind, query),
    };
    let start = query.cursor.map_or(0, |c| c.0 as usize);
    let mut out = json!({"kind": kind, "matching": ids.len()});
    if !missing.is_empty() {
        out["missing"] = json!(missing);
    }
    let mut page = Page::new(200, query.limit);
    let mut items = Vec::new();
    for (at, id) in ids.iter().enumerate().skip(start) {
        let Some(value) = item(ws, access, kind, id, query) else { continue };
        if !page.takes(&value) {
            out["next"] = json!(at);
            break;
        }
        items.push(value);
    }
    out["items"] = json!(items);
    Ok(Done::read(out, format!("Read {name}")))
}

fn shelf_fits(ws: &Workspace, kind: RefKind, id: &Id) -> bool {
    Shelf::of(kind).is_none_or(|shelf| ws.pages.get(id).is_some_and(|p| p.shelf == shelf))
}

fn list(ws: &Workspace, kind: RefKind, query: &Query) -> Vec<Id> {
    let in_project = |p: &Option<Id>| query.project.is_none() || *p == query.project;
    let tagged = |tags: &[String]| query.tag.as_ref().is_none_or(|t| has_tag(tags, t));
    match kind {
        RefKind::Task => {
            let view = match query.view.unwrap_or(View::Open) {
                View::Open => TaskView::All,
                View::Inbox => TaskView::Inbox,
                View::Today => TaskView::Today,
                View::Upcoming => TaskView::Upcoming,
                View::Someday => TaskView::Someday,
                View::Completed => TaskView::Completed,
            };
            let tasks = view.select(ws.tasks.items(), time::today());
            tasks.into_iter().filter(|t| in_project(&t.project) && tagged(&t.tags)).map(|t| t.id.clone()).collect()
        }
        RefKind::Note | RefKind::Document => {
            let shelf = Shelf::of(kind).unwrap_or(Shelf::Notes);
            let pages = ws.pages.shelf(shelf).into_iter();
            pages.filter(|p| in_project(&p.project) && tagged(&p.all_tags)).map(|p| p.id.clone()).collect()
        }
        RefKind::Event => {
            let mut events: Vec<&Event> = ws.events.items().iter().filter(|e| in_project(&e.project)).collect();
            events.sort_by_key(|e| (e.when.first_date(), e.id.clone()));
            events.into_iter().map(|e| e.id.clone()).collect()
        }
        RefKind::Project => ws.projects.items().iter().map(|p| p.id.clone()).collect(),
        RefKind::Canvas => Vec::new(),
    }
}

fn has_tag(tags: &[String], wanted: &str) -> bool {
    tags.iter().any(|t| t.eq_ignore_ascii_case(wanted.trim_start_matches('#')))
}

fn agenda(ws: &Workspace, access: &Access, query: &Query) -> Result<Done, ApiError> {
    let (Some(Day(from)), Some(Day(to))) = (query.from, query.to) else {
        return Err(ApiError::invalid("\"from\" and \"to\" go together."));
    };
    let days = from.until(to).map_or(-1, |s| s.get_days());
    if query.ids.is_some() || !(0..=366).contains(&days) {
        return Err(ApiError::invalid("\"from\" and \"to\" must be at most a year apart, and go without \"ids\"."));
    }
    let zone = time::local_zone();
    let all = calendar::recur::agenda(ws.events.items(), from, time::add_days(to, 1), &zone);
    let mut out = json!({"kind": "event", "time_zone": time::zone_name(&zone)});
    let mut page = Page::new(200, query.limit);
    let mut items = Vec::new();
    for (at, one) in all.iter().enumerate().skip(query.cursor.map_or(0, |c| c.0 as usize)) {
        let event = ws.get::<Event>(&one.event);
        if query.project.is_some() && event.and_then(|e| e.project.as_ref()) != query.project.as_ref() {
            continue;
        }
        let mut value = json!({"id": one.event, "title": one.title});
        if one.all_day {
            value["first_day"] = json!(one.start.date());
            value["last_day"] = json!(time::add_days(one.end.date(), -1));
        } else {
            value["start"] = json!(one.start.datetime());
            value["end"] = json!(one.end.datetime());
        }
        if one.repeats {
            value["repeats"] = json!(true);
        }
        if !one.location.is_empty() {
            value["location"] = json!(one.location);
        }
        if let Some(project) = found_project(ws, access, event.and_then(|e| e.project.as_ref())) {
            value["project"] = project;
        }
        if !page.takes(&value) {
            out["next"] = json!(at);
            break;
        }
        items.push(value);
    }
    out["items"] = json!(items);
    Ok(Done::read(out, "Read the calendar".into()))
}

fn found_project(ws: &Workspace, access: &Access, id: Option<&Id>) -> Option<Value> {
    let found = ws.project(id).filter(|_| access.tasks >= Level::View)?;
    Some(json!({"id": found.id, "title": found.name}))
}

fn links(ws: &Workspace, access: &Access, links: &[Ref]) -> Vec<Value> {
    let seen = links.iter().filter(|l| access.sees(l));
    seen.map(|l| json!({"kind": l.kind, "id": l.id, "title": ws.title_of(l)})).collect()
}

fn cut(text: &str, most: usize, full: bool) -> (String, Option<usize>) {
    let length = text.chars().count();
    if full || length <= most { (text.into(), None) } else { (text.chars().take(most).collect(), Some(length)) }
}

/// Everything about one thing. Lists get shorter texts than reading by id.
fn item(ws: &mut Workspace, access: &Access, kind: RefKind, id: &Id, query: &Query) -> Option<Value> {
    let by_id = query.ids.is_some();
    let most = if by_id { NOTE_CHARS } else { EXCERPT_CHARS };
    let full = query.full_text.0;
    let mut out;
    let mut words = ("description", String::new());
    match kind {
        RefKind::Task => {
            let task = ws.get::<Task>(id)?;
            out = json!({
                "id": task.id, "title": task.title, "done": task.is_done(), "priority": task.priority,
                "due": task.due, "start": task.start, "tags": task.tags, "rev": task.rev, "updated": task.updated,
                "project": found_project(ws, access, task.project.as_ref()),
                "subtasks": task.subtasks, "links": links(ws, access, &task.links),
                "at": task.at().map(hour_text), "minutes": task.minutes(),
            });
            if task.spent() > 0 {
                out["spent"] = json!(task.spent());
            }
            if task.start.is_some_and(|day| task.is_evening(day)) {
                out["evening"] = json!(true);
            }
            if task.is_someday() {
                out["someday"] = json!(true);
            }
            if !task.is_done() {
                out["state"] = json!(task.state());
            }
            if let Some(origin) = task.origin.as_ref().filter(|o| access.sees_canvas(&o.canvas)) {
                out["made_from"] = json!({"canvas": origin.canvas, "object": origin.node});
            }
            words.1 = task.description.clone();
        }
        RefKind::Note | RefKind::Document => {
            let body = if by_id { ws.pages.body(id) } else { None };
            let page = ws.pages.get(id)?;
            out = json!({
                "id": page.id, "title": page.title, "folder": page.folder, "tags": page.all_tags,
                "words": page.words, "rev": page.rev, "updated": page.updated, "journal": page.journal,
                "icon": page.icon().map(|(name, _)| name),
                "project": found_project(ws, access, page.project.as_ref()),
            });
            words = match body {
                Some(body) => ("text", body.to_string()),
                None => ("excerpt", page.excerpt.clone()),
            };
        }
        RefKind::Event => {
            let event = ws.get::<Event>(id)?;
            out = json!({
                "id": event.id, "title": event.title, "when": event.when, "location": event.location,
                "repeats": event.repeats, "rev": event.rev, "links": links(ws, access, &event.links),
                "project": found_project(ws, access, event.project.as_ref()),
            });
            words.1 = event.description.clone();
        }
        RefKind::Project => {
            let project = ws.get::<Project>(id)?;
            let open = ws.tasks.items().iter().filter(|t| t.project.as_ref() == Some(id) && !t.is_done()).count();
            out = json!({"id": project.id, "title": project.name, "archived": project.archived, "open_tasks": open});
            out["target"] = json!(project.target());
            if project.is_later() {
                out["status"] = json!("later");
            }
            words.1 = project.description.clone();
        }
        RefKind::Canvas => return None,
    }
    let (text, length) = cut(&words.1, most, full);
    if !text.is_empty() || words.0 == "text" {
        out[words.0] = json!(text);
    }
    if let Some(length) = length {
        out[format!("{}_cut_from", words.0)] = json!(length);
    }
    if let Value::Object(map) = &mut out {
        map.retain(|_, v| !v.is_null() && v.as_array().is_none_or(|a| !a.is_empty()));
    }
    Some(out)
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Save {
    items: Many<Value>,
    from_canvas: Option<FromCanvas>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FromCanvas {
    canvas: Id,
    ids: Many<Id>,
}

struct Step {
    title: String,
    done: Option<bool>,
    id: Option<Id>,
}

impl<'de> Deserialize<'de> for Step {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Full {
            title: String,
            #[serde(default)]
            done: Option<Flag>,
            #[serde(default)]
            id: Option<Id>,
        }
        match Value::deserialize(input)? {
            Value::String(title) => Ok(Step { title, done: None, id: None }),
            Value::Object(map) => fields::read::<Full>(&map)
                .map(|f| Step { title: f.title, done: f.done.map(|d| d.0), id: f.id })
                .map_err(serde::de::Error::custom),
            _ => Err(serde::de::Error::custom("must be a list of texts or of {title, done}")),
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Wish {
    kind: Option<RefKind>,
    id: Option<Id>,
    base_rev: Option<Whole>,
    title: Option<String>,
    /// The Markdown of a note or document.
    text: Option<String>,
    description: Option<String>,
    done: Option<Flag>,
    priority: Option<Priority>,
    due: Maybe<Day>,
    start: Maybe<Day>,
    at: Maybe<Hour>,
    minutes: Maybe<Whole>,
    spent: Option<Whole>,
    evening: Option<Flag>,
    someday: Option<Flag>,
    state: Option<State>,
    subtasks: Option<Vec<Step>>,
    links: Option<Vec<Ref>>,
    tags: Option<Many<String>>,
    project: Maybe<Id>,
}

/// A checked wish, which can no longer fail.
enum Plan {
    Task(Box<Task>),
    NewPage { shelf: Shelf, title: String, wish: Box<Wish> },
    Page { id: Id, wish: Box<Wish> },
}

pub fn save(
    ws: &mut Workspace,
    access: &Access,
    agent: &str,
    editing: Option<&(Id, Vec<Id>)>,
    save: &Save,
) -> Result<Done, ApiError> {
    if save.items.0.is_empty() && save.from_canvas.is_none() {
        return Err(ApiError::invalid("Give \"items\", or \"from_canvas\", or both."));
    }
    if save.items.0.len() > MAX_ITEMS {
        return Err(ApiError::new(Code::TooLarge, format!("One call saves at most {MAX_ITEMS} items.")));
    }
    let mut plans = Vec::new();
    for (at, value) in save.items.0.iter().enumerate() {
        let located = |e: ApiError| ApiError { message: format!("items[{at}]: {}", fields::ended(&e.message)), ..e };
        let plan = match value {
            Value::Object(map) => fields::read::<Wish>(map).map_err(ApiError::invalid),
            _ => Err(ApiError::invalid("an item must be an object")),
        };
        let plan = plan.and_then(|wish| check(ws, access, editing, wish)).map_err(|e| located(e).at(at))?;
        let twice = |id: &Id| {
            plans.iter().any(|p| {
                matches!(p, Plan::Task(t) if t.id == *id) || matches!(p, Plan::Page { id: other, .. } if other == id)
            })
        };
        let again = match &plan {
            Plan::Task(task) => twice(&task.id),
            Plan::Page { id, .. } => twice(id),
            Plan::NewPage { .. } => false,
        };
        if again {
            return Err(located(ApiError::invalid("the same item is in this call twice")).at(at));
        }
        plans.push(plan);
    }
    let mut done = Done::read(json!({}), String::new());
    let mut words = Vec::new();
    if let Some(from) = &save.from_canvas {
        let made = tasks_from_canvas(ws, access, agent, editing, from, &mut done)?;
        words.push(format!("made {} from a canvas", count(made, "task")));
    }
    let mut saved = Vec::new();
    let mut tasks = Vec::new();
    let (mut new, mut changed) = (0, 0);
    for plan in plans {
        match plan {
            Plan::Task(task) => {
                *(if ws.get::<Task>(&task.id).is_some() { &mut changed } else { &mut new }) += 1;
                saved.push(Ref::new(RefKind::Task, task.id.clone()));
                tasks.push(task.wrap());
            }
            Plan::NewPage { shelf, title, wish } => {
                let id = ws.pages.create(shelf, "", &title, &clean(wish.text.as_deref().unwrap_or("")));
                ws.pages.made_by(&id, Author::Agent(agent.into()));
                set_page_details(ws, &id, &wish);
                saved.push(Ref::new(shelf.kind(), id));
                new += 1;
            }
            Plan::Page { id, wish } => {
                change_page(ws, agent, &id, &wish);
                let kind = ws.pages.get(&id).map_or(RefKind::Note, |p| p.shelf.kind());
                saved.push(Ref::new(kind, id));
                changed += 1;
            }
        }
    }
    if !tasks.is_empty() {
        ws.put_all(&format!("{agent}: save {}", count(tasks.len(), "task")), tasks);
    }
    for (n, verb) in [(new, "added"), (changed, "changed")] {
        if n > 0 {
            words.push(format!("{verb} {}", count(n, "item")));
        }
    }
    let list: Vec<Value> = saved
        .iter()
        .map(|r| json!({"kind": r.kind, "id": r.id, "title": ws.title_of(r), "rev": rev_of(ws, r)}))
        .collect();
    if !list.is_empty() {
        done.value["saved"] = json!(list);
    }
    done.summary = fields::sentence(&words.join(" and ")).trim_end_matches('.').into();
    done.proof.items.extend(saved);
    Ok(done)
}

fn rev_of(ws: &Workspace, what: &Ref) -> Option<u64> {
    match what.kind {
        RefKind::Task => ws.get::<Task>(&what.id).map(|t| t.rev),
        _ => ws.pages.get(&what.id).map(|p| p.rev),
    }
}

fn tasks_from_canvas(
    ws: &mut Workspace,
    access: &Access,
    agent: &str,
    editing: Option<&(Id, Vec<Id>)>,
    from: &FromCanvas,
    done: &mut Done,
) -> Result<usize, ApiError> {
    if access.tasks < Level::Edit {
        return Err(ApiError::forbidden("This agent may not make tasks."));
    }
    if !access.sees_canvas(&from.canvas) {
        return Err(ops::no_canvas(&from.canvas));
    }
    if access.level < Level::Edit {
        return Err(ApiError::forbidden("This agent may look at canvases but not change them."));
    }
    let mut seen = HashSet::new();
    let ids: Vec<Id> = from.ids.0.iter().filter(|id| seen.insert(*id)).cloned().collect();
    if ids.len() > MAX_ITEMS {
        return Err(ApiError::new(Code::TooLarge, format!("One call makes at most {MAX_ITEMS} tasks from a canvas.")));
    }
    let board = ops::open(ws, &from.canvas)?;
    for id in &ids {
        let node =
            board.node(id).ok_or_else(|| ApiError::not_found(format!("There is no object {id} on this canvas.")))?;
        if node.locked {
            return Err(ApiError::forbidden(format!("{id} is locked, and only a person can unlock it.")));
        }
        if matches!(&node.kind, Kind::Item { target, .. } if !access.sees(target)) {
            return Err(ApiError::forbidden(format!("This agent may not see what {id} stands for.")));
        }
        if editing.is_some_and(|(canvas, objects)| *canvas == from.canvas && objects.contains(id)) {
            return Err(ApiError::new(
                Code::Busy,
                format!("A person is working on {id} right now, so try again in a moment."),
            ));
        }
    }
    let made = ws.tasks_from_nodes(&from.canvas, &ids, Actor::Agent(agent.into())).map_err(ApiError::invalid)?;
    let pairs: Vec<Value> = made
        .iter()
        .filter_map(|id| ws.get::<Task>(id))
        .map(|t| json!({"object": t.origin.as_ref().map(|o| &o.node), "task": t.id, "title": t.title, "rev": t.rev}))
        .collect();
    done.value["made"] = json!(pairs);
    done.canvas = Some(from.canvas.clone());
    if let Some(board) = ws.boards.get(&from.canvas).filter(|_| !made.is_empty()) {
        done.tx = board.next_undo().map(|t| t.id.clone());
        done.value["tx"] = json!(done.tx);
        done.proof = Proof { canvas: Some((from.canvas.clone(), board.seq())), items: Vec::new() };
    }
    done.proof.items.extend(made.iter().map(|id| Ref::new(RefKind::Task, id.clone())));
    Ok(made.len())
}

fn check(ws: &Workspace, access: &Access, editing: Option<&(Id, Vec<Id>)>, wish: Wish) -> Result<Plan, ApiError> {
    let kind = wish.kind.ok_or_else(|| ApiError::invalid("the field \"kind\" is missing"))?;
    if !matches!(kind, RefKind::Task | RefKind::Note | RefKind::Document) {
        return Err(ApiError::invalid("only a task, note or document can be saved"));
    }
    let name = kind.label().to_lowercase();
    if access.level_for(kind) < Level::Edit {
        return Err(ApiError::forbidden(format!("this agent may not change {name}s")));
    }
    if !ws.is_writable(kind) {
        return Err(ApiError::new(Code::Unavailable, format!("the {name}s are open for reading only")));
    }
    let is_task = kind == RefKind::Task;
    let wrong = [
        ("text", !is_task, wish.text.is_some()),
        ("description", is_task, wish.description.is_some()),
        ("done", is_task, wish.done.is_some()),
        ("priority", is_task, wish.priority.is_some()),
        ("due", is_task, !wish.due.is_missing()),
        ("start", is_task, !wish.start.is_missing()),
        ("at", is_task, !wish.at.is_missing()),
        ("minutes", is_task, !wish.minutes.is_missing()),
        ("spent", is_task, wish.spent.is_some()),
        ("evening", is_task, wish.evening.is_some()),
        ("someday", is_task, wish.someday.is_some()),
        ("state", is_task, wish.state.is_some()),
        ("subtasks", is_task, wish.subtasks.is_some()),
        ("links", is_task, wish.links.is_some()),
    ];
    if let Some((field, ..)) = wrong.iter().find(|(_, fits, set)| *set && !fits) {
        return Err(ApiError::invalid(format!("a {name} has no \"{field}\"")));
    }
    let title = wish.title.as_deref().map(clean_line);
    if title.as_ref().is_some_and(|t| t.is_empty() || t.len() > MAX_TITLE) {
        return Err(ApiError::invalid(format!("a title must have between 1 and {MAX_TITLE} bytes")));
    }
    if wish.id.is_none() && title.is_none() {
        return Err(ApiError::invalid(format!("a new {name} needs a \"title\"")));
    }
    let most = if is_task { Limits::TEXT } else { MAX_NOTE };
    if wish.text.iter().chain(&wish.description).any(|t| t.len() > most) {
        return Err(ApiError::new(Code::TooLarge, format!("the text of a {name} can have at most {most} bytes")));
    }
    if !wish.project.is_missing() && access.tasks < Level::View {
        return Err(ApiError::forbidden(format!(
            "this agent may not see projects, so it cannot change that of a {name}"
        )));
    }
    if let Maybe::Set(id) = &wish.project
        && ws.project(Some(id)).is_none()
    {
        return Err(ApiError::not_found(format!("there is no project {id} that you may see")));
    }
    for link in wish.links.iter().flatten() {
        if !access.sees(link) || ws.title_of(link).is_none() {
            return Err(ApiError::not_found(format!(
                "there is no {} {} that you may see",
                link.kind.label().to_lowercase(),
                link.id
            )));
        }
    }
    if let Some(tags) = &wish.tags {
        clean_tags(&tags.0).map_err(ApiError::invalid)?;
    }
    if let Some(id) = &wish.id {
        let current = Ref::new(kind, id.clone());
        let rev = rev_of(ws, &current).filter(|_| shelf_fits(ws, kind, id));
        let rev = rev.ok_or_else(|| ApiError::not_found(format!("there is no {name} {id}")))?;
        if editing.is_some_and(|(page, details)| page == id || details.contains(id)) {
            return Err(ApiError::new(
                Code::Busy,
                format!("a person is working on {id} right now, so try again in a moment"),
            ));
        }
        match wish.base_rev {
            None => {
                return Err(ApiError::invalid(format!(
                    "\"base_rev\" is needed to change a {name}; {id} is at {rev} now"
                )));
            }
            Some(Whole(base)) if base != rev => {
                let text = format!("this {name} changed since you read it: base_rev is {base} and it is at {rev} now");
                return Err(ApiError::new(Code::Conflict, text).with("current_rev", json!(rev)));
            }
            _ => {}
        }
    }
    let shelf = Shelf::of(kind);
    Ok(match (shelf, wish.id.clone()) {
        (Some(_), Some(id)) => Plan::Page { id, wish: Box::new(wish) },
        (Some(shelf), None) => Plan::NewPage { shelf, title: title.unwrap_or_default(), wish: Box::new(wish) },
        (None, id) => {
            let old = id.and_then(|id| ws.get::<Task>(&id).cloned());
            Plan::Task(Box::new(new_task(access, old, title, &wish)?))
        }
    })
}

fn new_task(access: &Access, old: Option<Task>, title: Option<String>, wish: &Wish) -> Result<Task, ApiError> {
    let mut task = old.unwrap_or_else(|| Task::new(""));
    if let Some(title) = title {
        task.title = title;
    }
    if let Some(text) = &wish.description {
        task.description = clean(text);
    }
    if let Some(Flag(done)) = wish.done
        && done != task.is_done()
    {
        task.done = done.then(time::now);
    }
    task.priority = wish.priority.unwrap_or(task.priority);
    match wish.due {
        Maybe::Missing => {}
        Maybe::Null => task.due = None,
        Maybe::Set(Day(day)) => task.due = Some(day),
    }
    set_plan(&mut task, wish)?;
    if let Some(tags) = &wish.tags {
        task.tags = clean_tags(&tags.0).map_err(ApiError::invalid)?;
    }
    match &wish.project {
        Maybe::Missing => {}
        Maybe::Null => task.project = None,
        Maybe::Set(id) => task.project = Some(id.clone()),
    }
    if let Some(links) = &wish.links {
        task.links = access.with_hidden(&task.links, links.clone());
    }
    if let Some(steps) = &wish.subtasks {
        if steps.len() > 200 || steps.iter().any(|s| s.title.trim().is_empty() || s.title.len() > MAX_TITLE) {
            return Err(ApiError::invalid("subtasks need a title each, and there can be at most 200"));
        }
        let mut old = std::mem::take(&mut task.subtasks);
        task.subtasks = steps.iter().map(|step| subtask(&mut old, step)).collect();
    }
    Ok(task)
}

/// Keeps the id of a subtask that was there before, and whether it is done
/// unless the step says so. An old one is taken out of `old`, because no two
/// may have the same id.
fn subtask(old: &mut Vec<Subtask>, step: &Step) -> Subtask {
    let title = clean_line(&step.title);
    let same = old.iter().position(|s| step.id.as_ref().map_or(s.title == title, |id| s.id == *id));
    let (id, done) = same.map(|at| old.remove(at)).map_or_else(|| (Id::new("s"), false), |s| (s.id, s.done));
    Subtask { id, title, done: step.done.unwrap_or(done) }
}

/// The planned day, its hour and length, and how far the task is.
fn set_plan(task: &mut Task, wish: &Wish) -> Result<(), ApiError> {
    let someday = wish.someday.map(|s| s.0);
    if someday == Some(true) && [matches!(wish.start, Maybe::Set(_)), matches!(wish.at, Maybe::Set(_))].contains(&true)
    {
        return Err(ApiError::invalid("a task for \"someday\" has no \"start\" and no \"at\""));
    }
    let day = match wish.start {
        Maybe::Missing => task.start,
        Maybe::Null => None,
        Maybe::Set(Day(day)) => Some(day),
    };
    let at = match wish.at {
        Maybe::Missing => task.at(),
        Maybe::Null => None,
        Maybe::Set(Hour(at)) => Some(at),
    };
    let evening = wish.evening.map(|e| e.0);
    if day.is_none() && (matches!(wish.at, Maybe::Set(_)) || evening == Some(true)) {
        return Err(ApiError::invalid("\"at\" and \"evening\" need the day in \"start\""));
    }
    if (day, at) != (task.start, task.at()) {
        task.plan(day, at);
    }
    match (evening, day) {
        (Some(true), Some(day)) if !matches!(wish.at, Maybe::Set(_)) => task.plan_evening(day),
        (Some(false), _) => task.evening.set(None),
        _ => {}
    }
    match someday {
        Some(someday) if someday != task.is_someday() => task.set_someday(someday),
        _ => {}
    }
    match wish.minutes {
        Maybe::Missing => {}
        Maybe::Null => task.set_minutes(None),
        Maybe::Set(Whole(minutes)) if (1..=u64::from(MAX_MINUTES)).contains(&minutes) => {
            task.set_minutes(Some(minutes as u32));
        }
        Maybe::Set(_) => {
            return Err(ApiError::invalid(format!("\"minutes\" must be between 1 and {MAX_MINUTES}")));
        }
    }
    if let Some(Whole(spent)) = wish.spent {
        let spent = u32::try_from(spent).map_err(|_| ApiError::invalid("\"spent\" is too large"))?;
        task.spent.set((spent > 0).then_some(spent));
    }
    if let Some(state) = wish.state {
        task.set_state(state);
    }
    Ok(())
}

fn set_page_details(ws: &mut Workspace, id: &Id, wish: &Wish) {
    let tags = wish.tags.as_ref().and_then(|t| clean_tags(&t.0).ok());
    if tags.is_none() && wish.project.is_missing() {
        return;
    }
    ws.pages.edit(id, |page| {
        if let Some(tags) = tags {
            page.tags = tags;
        }
        match &wish.project {
            Maybe::Missing => {}
            Maybe::Null => page.project = None,
            Maybe::Set(project) => page.project = Some(project.clone()),
        }
    });
}

fn change_page(ws: &mut Workspace, agent: &str, id: &Id, wish: &Wish) {
    if let Some(text) = &wish.text {
        keep_earlier_text(ws, id);
        ws.pages.set_body(id, &clean(text), Author::Agent(agent.into()));
    }
    if let Some(title) = &wish.title {
        ws.pages.rename(id, &clean_line(title), &ws.writer);
    }
    set_page_details(ws, id, wish);
}

/// Texts that an agent replaced are kept here for a while, as files that are
/// easy to find. They are in the history of the page too.
pub fn earlier_texts(workspace: &Path) -> std::path::PathBuf {
    agents_dir(workspace).join("earlier")
}

fn keep_earlier_text(ws: &mut Workspace, id: &Id) {
    let Some(body) = ws.pages.body(id).filter(|b| !b.is_empty()) else { return };
    let Some(rev) = ws.pages.get(id).map(|p| p.rev) else { return };
    let dir = earlier_texts(ws.root());
    ws.writer.write(&dir.join(format!("{id}.{rev}.md")), body.as_bytes().to_vec());
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .map(|d| d.flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect())
        .unwrap_or_default();
    files.sort();
    for (_, path) in files.iter().rev().skip(EARLIER_TEXTS) {
        ws.writer.send(core_model::store::Job::Remove { path: path.clone() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{everything, open, scratch};
    use core_model::calendar::When;
    use core_model::canvas::{Info, Node};
    use core_model::projects::Tint;

    fn save_as(ws: &mut Workspace, access: &Access, args: Value) -> Result<Value, ApiError> {
        let args = fields::args(args.as_object().unwrap())?;
        save(ws, access, "Vouy", None, &args).map(|d| d.value)
    }

    fn store(ws: &mut Workspace, args: Value) -> Result<Value, ApiError> {
        save_as(ws, &everything(), args)
    }

    fn load(ws: &mut Workspace, args: Value) -> Result<Value, ApiError> {
        get(ws, &everything(), &fields::args(args.as_object().unwrap())?).map(|d| d.value)
    }

    fn id_of(value: &Value) -> Id {
        serde_json::from_value(value.clone()).unwrap()
    }

    fn titles(value: &Value) -> Vec<&str> {
        value["items"].as_array().unwrap().iter().map(|i| i["title"].as_str().unwrap()).collect()
    }

    #[test]
    fn a_task_is_made_and_changed_with_the_revision_that_was_read() {
        let mut ws = open(&scratch("items-task"));
        let project = ws.put("Add", Project::new("Launch", Tint::Blue));
        let task = json!({"kind": "task", "title": "Write\nplan", "description": "Short", "priority": "high",
            "due": "2026-12-31", "tags": ["#work"], "project": project,
            "subtasks": ["Outline", {"title": "Draft", "done": "true"}]});
        let saved = store(&mut ws, json!({"items": [task]})).unwrap()["saved"][0].clone();
        assert_eq!((&saved["title"], &saved["rev"]), (&json!("Write plan"), &json!(1)));
        let id = saved["id"].clone();
        let read = load(&mut ws, json!({"kind": "task", "ids": [id, "t_none"]})).unwrap();
        let item = &read["items"][0];
        assert_eq!((&item["due"], &item["project"]["title"]), (&json!("2026-12-31"), &json!("Launch")));
        assert_eq!(read["missing"], json!(["t_none"]));
        let kept = item["subtasks"][0]["id"].clone();

        let change = json!({"kind": "task", "id": id, "due": null, "done": true, "subtasks": [{"title": "Outline", "done": true}]});
        let error = store(&mut ws, json!({"items": change})).unwrap_err();
        assert!(error.message.starts_with("items[0]: \"base_rev\" is needed"), "{error}");
        let mut change = change.clone();
        change["base_rev"] = json!(1);
        assert_eq!(store(&mut ws, json!({"items": [change]})).unwrap()["saved"][0]["rev"], 2);
        let task = ws.get::<Task>(&id_of(&id)).unwrap();
        assert!(task.is_done() && task.due.is_none() && task.description == "Short");
        assert_eq!(json!(task.subtasks[0].id), kept);
        let error = store(&mut ws, json!({"items": [change]})).unwrap_err();
        assert_eq!((error.code, &error.more["current_rev"]), (Code::Conflict, &json!(2)));
        assert_eq!(ws.next_undo(), Some("Vouy: save 1 task"));
    }

    #[test]
    fn a_task_is_planned_for_a_day_and_an_hour() {
        let mut ws = open(&scratch("items-plan"));
        let task = json!({"kind": "task", "title": "Proofs", "start": "2026-12-28", "at": "14:00",
            "minutes": "45", "state": "doing", "spent": 10});
        let saved = store(&mut ws, json!({"items": [task]})).unwrap()["saved"][0]["id"].clone();
        let mut rev = 1;
        let mut change = |fields: Value| {
            let mut item = json!({"kind": "task", "id": saved, "base_rev": rev});
            item.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
            let done = store(&mut ws, json!({"items": [item]}));
            rev += u64::from(done.is_ok());
            done?;
            let read = load(&mut ws, json!({"kind": "task", "ids": [saved]}))?["items"][0].clone();
            let names = ["start", "at", "minutes", "spent", "evening", "someday", "state"];
            let short = names.map(|name| read[name].to_string().replace('"', ""));
            Ok::<_, ApiError>(short.join(" "))
        };
        for (fields, wanted) in [
            (json!({"title": "Proof"}), "2026-12-28 14:00 45 10 null null doing"),
            (json!({"start": "2026-12-29"}), "2026-12-29 14:00 45 10 null null doing"),
            (json!({"at": null, "minutes": null}), "2026-12-29 null null 10 null null doing"),
            (json!({"evening": true, "spent": 0}), "2026-12-29 null null null true null doing"),
            (json!({"start": "2026-12-30", "state": "todo"}), "2026-12-30 null null null null null todo"),
            (json!({"at": "20:15"}), "2026-12-30 20:15 null null true null todo"),
            (json!({"someday": true}), "null null null null null true todo"),
            (json!({"start": "2026-12-28"}), "2026-12-28 null null null null null todo"),
            (json!({"start": null}), "null null null null null null todo"),
        ] {
            assert_eq!(change(fields.clone()).unwrap(), wanted, "{fields}");
        }
        for (fields, wanted) in [
            (json!({"at": "14:00"}), "items[0]: \"at\" and \"evening\" need the day in \"start\"."),
            (json!({"at": "25:00"}), "items[0]: \"at\" must be an hour such as 14:30."),
            (json!({"minutes": 0}), "items[0]: \"minutes\" must be between 1 and 1440."),
            (
                json!({"someday": true, "start": "2026-12-28"}),
                "items[0]: a task for \"someday\" has no \"start\" and no \"at\".",
            ),
            (json!({"state": "done"}), "items[0]: \"done\" does not fit \"state\"; use one of todo, doing, waiting."),
        ] {
            assert_eq!(change(fields).unwrap_err().message, wanted);
        }
        change(json!({"someday": true})).unwrap();
        assert_eq!(titles(&load(&mut ws, json!({"kind": "task", "view": "someday"})).unwrap()), ["Proof"]);
        assert!(titles(&load(&mut ws, json!({"kind": "task"})).unwrap()).is_empty());
    }

    #[test]
    fn one_wrong_item_saves_nothing() {
        let mut ws = open(&scratch("items-wrong"));
        let good = json!({"kind": "note", "title": "Good"});
        for (bad, wanted) in [
            (json!({"kind": "note"}), "items[1]: a new note needs a \"title\"."),
            (json!({"kind": "note", "title": "A", "done": true}), "items[1]: a note has no \"done\"."),
            (json!({"kind": "task", "title": "A", "text": "x"}), "items[1]: a task has no \"text\"."),
            (
                json!({"kind": "task", "title": "A", "due": "tomorrow"}),
                "items[1]: \"due\" must be a date such as 2026-12-31.",
            ),
            (
                json!({"kind": "task", "title": "A", "project": "p_1"}),
                "items[1]: there is no project p_1 that you may see.",
            ),
            (
                json!({"kind": "task", "title": "A", "links": [{"kind": "note", "id": "n_1"}]}),
                "items[1]: there is no note n_1 that you may see.",
            ),
            (json!({"kind": "task", "id": "t_1", "base_rev": 1}), "items[1]: there is no task t_1."),
            (json!({"kind": "event", "title": "A"}), "items[1]: only a task, note or document can be saved."),
            (json!({"title": "A"}), "items[1]: the field \"kind\" is missing."),
            (json!("A"), "items[1]: an item must be an object."),
        ] {
            assert_eq!(store(&mut ws, json!({"items": [good, bad]})).unwrap_err().message, wanted);
        }
        assert!(store(&mut ws, json!({})).is_err());
        let many = vec![good; MAX_ITEMS + 1];
        assert_eq!(store(&mut ws, json!({"items": many})).unwrap_err().code, Code::TooLarge);
        assert!(ws.pages.is_empty() && ws.tasks.items().is_empty());
    }

    #[test]
    fn a_text_that_an_agent_replaces_is_kept_for_a_while() {
        let dir = scratch("items-note");
        let mut ws = open(&dir);
        let note = ws.pages.create(Shelf::Notes, "", "Diary", "By hand");
        let rev = ws.pages.get(&note).unwrap().rev;
        let change =
            json!({"kind": "note", "id": note, "base_rev": rev, "text": "Better", "title": "Journal", "tags": "own"});
        store(&mut ws, json!({"items": [change, {"kind": "document", "title": "Report", "text": "# One"}]})).unwrap();
        assert_eq!(ws.pages.body(&note).as_deref(), Some("Better"));
        let page = ws.pages.get(&note).unwrap();
        assert_eq!((page.title.as_str(), page.tags.as_slice()), ("Journal", &["own".to_string()][..]));
        let agent = Author::Agent("Vouy".into());
        let versions = ws.pages.versions(&note, &ws.writer);
        let by: Vec<_> = versions.iter().map(|v| (&*v.text, &v.by)).collect();
        assert_eq!(by, [("Better", &agent), ("By hand", &Author::You)]);
        let report = ws.pages.find_title("Report").unwrap().id.clone();
        assert_eq!(ws.pages.versions(&report, &ws.writer)[0].by, agent);
        let old = std::fs::read_to_string(earlier_texts(&dir).join(format!("{note}.{rev}.md"))).unwrap();
        assert_eq!(old, "By hand");
        assert_eq!(store(&mut ws, json!({"items": [change]})).unwrap_err().code, Code::Conflict);
        let read = load(&mut ws, json!({"kind": "document", "ids": [note]})).unwrap();
        assert_eq!(read["missing"], json!([note]), "it is a note");
        let both = json!({"kind": "document", "id": note, "base_rev": 9});
        assert_eq!(store(&mut ws, json!({"items": [both]})).unwrap_err().code, Code::NotFound);
        let twice = json!({"kind": "note", "id": note, "base_rev": ws.pages.get(&note).unwrap().rev, "text": "x"});
        assert!(store(&mut ws, json!({"items": [twice, twice]})).unwrap_err().message.contains("twice"));
    }

    #[test]
    fn a_page_that_a_person_has_open_for_typing_is_busy() {
        let mut ws = open(&scratch("items-busy"));
        let note = ws.pages.create(Shelf::Notes, "", "Diary", "By hand");
        let rev = ws.pages.get(&note).unwrap().rev;
        let args = json!({"items": [{"kind": "note", "id": note, "base_rev": rev, "text": "x"}]});
        let args: Save = fields::args(args.as_object().unwrap()).unwrap();
        let editing = (note.clone(), vec![note]);
        let error = save(&mut ws, &everything(), "Vouy", Some(&editing), &args).err().unwrap();
        assert_eq!(error.code, Code::Busy);
    }

    #[test]
    fn levels_decide_what_is_read_and_saved() {
        let mut ws = open(&scratch("items-levels"));
        let note = ws.pages.create(Shelf::Notes, "", "Private", "");
        ws.put("Add", Task { links: vec![Ref::new(RefKind::Note, note.clone())], ..Task::new("Read it") });
        let access = Access { notes: Level::None, tasks: Level::View, ..everything() };
        let query = |args: Value| fields::args::<Query>(args.as_object().unwrap()).unwrap();
        for kind in ["note", "document"] {
            let error = get(&mut ws, &access, &query(json!({"kind": kind}))).err().unwrap();
            assert_eq!(error.code, Code::Forbidden);
        }
        let tasks = get(&mut ws, &access, &query(json!({"kind": "task"}))).unwrap_or_else(|e| panic!("{e}")).value;
        assert!(titles(&tasks) == ["Read it"] && !tasks.to_string().contains("Private"));
        for kind in ["task", "note"] {
            let args = json!({"items": [{"kind": kind, "title": "New"}]});
            assert_eq!(save_as(&mut ws, &access, args).unwrap_err().code, Code::Forbidden);
        }
        let access = Access { notes: Level::None, ..everything() };
        let link = json!({"items": [{"kind": "task", "title": "A", "links": [{"kind": "note", "id": note}]}]});
        assert_eq!(save_as(&mut ws, &access, link).unwrap_err().code, Code::NotFound);
    }

    #[test]
    fn objects_become_tasks_once_and_are_linked() {
        let mut ws = open(&scratch("items-canvas"));
        let canvas = ws.boards.create(Info::new("Plan"));
        let note = ws.pages.create(Shelf::Notes, "", "Private", "");
        let board = ws.boards.get_mut(&canvas).unwrap();
        let mut draft = board.edit(Actor::Human, "Add");
        let ids: Vec<Id> = ["Buy milk\nTwo litres", "Call Ana"]
            .map(|t| draft.put(Node::new(Kind::Sticky { text: t.into() }, 0.0, 0.0)))
            .into();
        let target = Ref::new(RefKind::Note, note);
        let item = draft.put(Node::new(Kind::Item { target, title: "Private".into() }, 0.0, 0.0));
        draft.commit().unwrap();
        let args = json!({"from_canvas": {"canvas": canvas, "ids": ids}});
        let made = store(&mut ws, args.clone()).unwrap();
        assert_eq!((&made["made"][0]["title"], made["made"].as_array().unwrap().len()), (&json!("Buy milk"), 2));
        let board = ws.boards.get(&canvas).unwrap();
        assert_eq!(json!(board.node(&ids[1]).unwrap().links[0].id), made["made"][1]["task"]);
        assert_eq!(json!(board.next_undo().unwrap().id), made["tx"]);
        assert_eq!(store(&mut ws, args).unwrap()["made"], json!([]));
        let access = Access { notes: Level::None, ..everything() };
        let hidden = json!({"from_canvas": {"canvas": canvas, "ids": [item]}});
        assert_eq!(save_as(&mut ws, &access, hidden).unwrap_err().code, Code::Forbidden);
        let missing = json!({"from_canvas": {"canvas": canvas, "ids": ["k_1"]}});
        assert_eq!(store(&mut ws, missing).unwrap_err().code, Code::NotFound);
        assert_eq!(ws.tasks.items().len(), 2);
    }

    #[test]
    fn lists_are_filtered_and_paged() {
        let mut ws = open(&scratch("items-lists"));
        let project = ws.put("Add", Project::new("Launch", Tint::Blue));
        for i in 0..60 {
            let mut task = Task { description: "word ".repeat(100), ..Task::new(format!("Task {i}")) };
            task.project = (i % 2 == 0).then(|| project.clone());
            task.tags = if i % 3 == 0 { vec!["Three".into()] } else { vec![] };
            ws.put("Add", task);
        }
        let (mut query, mut seen) = (json!({"kind": "task"}), 0);
        loop {
            let page = load(&mut ws, query.clone()).unwrap();
            assert!(page.to_string().len() <= crate::view::REPLY_BYTES);
            seen += titles(&page).len();
            if page["next"].is_null() {
                break;
            }
            query["cursor"] = page["next"].clone();
        }
        assert_eq!(seen, 60);
        let some = load(&mut ws, json!({"kind": "task", "project": project, "tag": "#three", "limit": 5})).unwrap();
        assert_eq!((titles(&some).len(), &some["matching"], &some["next"]), (5, &json!(10), &json!(5)));
        assert_eq!(load(&mut ws, json!({"kind": "project"})).unwrap()["items"][0]["open_tasks"], 30);
        assert!(load(&mut ws, json!({"kind": "note", "view": "today"})).is_err());
        assert!(load(&mut ws, json!({"kind": "canvas"})).is_err());
    }

    #[test]
    fn events_of_some_days_include_the_repeating_ones() {
        let mut ws = open(&scratch("items-events"));
        let day = |text: &str| text.parse::<Date>().unwrap();
        let trip = When::Day { first: day("2026-03-02"), last: day("2026-03-04") };
        ws.put("Add", Event::new("Trip", trip));
        ws.put("Add", Event::new("Later", When::Day { first: day("2026-05-01"), last: day("2026-05-01") }));
        let found = load(&mut ws, json!({"kind": "event", "from": "2026-03-04", "to": "2026-03-04"})).unwrap();
        assert_eq!(titles(&found), ["Trip"]);
        assert_eq!(
            (&found["items"][0]["first_day"], &found["items"][0]["last_day"]),
            (&json!("2026-03-02"), &json!("2026-03-04"))
        );
        assert_eq!(titles(&load(&mut ws, json!({"kind": "event"})).unwrap()), ["Trip", "Later"]);
        assert!(load(&mut ws, json!({"kind": "event", "from": "2026-03-04"})).is_err());
        assert!(load(&mut ws, json!({"kind": "event", "from": "2026-03-04", "to": "2026-03-01"})).is_err());
    }

    #[test]
    fn subtasks_stay_done_and_keep_different_ids() {
        let mut ws = open(&scratch("items-steps"));
        let steps = json!([{"title": "Call", "done": true}, "Call", "Write"]);
        let saved = store(&mut ws, json!({"items": [{"kind": "task", "title": "T", "subtasks": steps}]})).unwrap();
        let id = id_of(&saved["saved"][0]["id"]);
        let steps = |ws: &Workspace| ws.get::<Task>(&id).unwrap().subtasks.clone();
        let before = steps(&ws);
        let wish =
            |rev: u64, steps: Value| json!({"items": [{"kind": "task", "id": id, "base_rev": rev, "subtasks": steps}]});
        store(&mut ws, wish(1, json!(["Call", {"title": "Call"}, "Call", {"title": "Write", "done": true}]))).unwrap();
        let after = steps(&ws);
        assert_eq!(after.iter().map(|s| s.done).collect::<Vec<_>>(), [true, false, false, true]);
        assert_eq!((&after[..2], &after[3].id), (&before[..2], &before[2].id));
        assert!(before.iter().all(|s| s.id != after[2].id));
        store(&mut ws, wish(2, json!([{"title": "Call", "done": false}]))).unwrap();
        assert!(!steps(&ws)[0].done);
    }

    #[test]
    fn an_object_named_twice_becomes_one_task() {
        let mut ws = open(&scratch("items-twice"));
        let canvas = ws.boards.create(Info::new("Plan"));
        let mut draft = ws.boards.get_mut(&canvas).unwrap().edit(Actor::Human, "Add");
        let sticky = |text: &str| Node::new(Kind::Sticky { text: text.into() }, 0.0, 0.0);
        let (milk, bread) = (draft.put(sticky("Milk")), draft.put(sticky("Bread")));
        draft.commit().unwrap();
        let made = store(&mut ws, json!({"from_canvas": {"canvas": canvas, "ids": [bread, milk, bread]}})).unwrap();
        let made: Vec<_> = made["made"].as_array().unwrap().iter().map(|m| m["title"].clone()).collect();
        assert_eq!((made, ws.tasks.items().len()), (vec![json!("Bread"), json!("Milk")], 2));
        let many: Vec<Id> = (0..=MAX_ITEMS).map(|_| Id::new("k")).collect();
        let error = store(&mut ws, json!({"from_canvas": {"canvas": canvas, "ids": many}})).unwrap_err();
        assert_eq!(error.code, Code::TooLarge);
    }

    #[test]
    fn what_an_agent_may_not_see_is_not_lost_when_it_changes_the_rest() {
        let mut ws = open(&scratch("items-hidden"));
        let project = ws.put("Add", Project::new("Launch", Tint::Blue));
        let note = ws.pages.create(Shelf::Notes, "", "Diary", "By hand");
        ws.pages.edit(&note, |p| p.project = Some(project.clone()));
        let link = Ref::new(RefKind::Note, note.clone());
        let other = Ref::new(RefKind::Task, ws.put("Add", Task::new("Other")));
        let task = ws.put("Add", Task { links: vec![link.clone()], ..Task::new("T") });
        let access = Access { notes: Level::None, ..everything() };
        let change = json!({"kind": "task", "id": task, "base_rev": 1, "links": [other]});
        save_as(&mut ws, &access, json!({"items": [change]})).unwrap();
        assert_eq!(ws.get::<Task>(&task).unwrap().links, [other, link]);
        let access = Access { tasks: Level::None, ..everything() };
        let rev = ws.pages.get(&note).unwrap().rev;
        let change = json!({"kind": "note", "id": note, "base_rev": rev, "project": null});
        let error = save_as(&mut ws, &access, json!({"items": [change]})).unwrap_err();
        assert_eq!((error.code, ws.pages.get(&note).unwrap().project.as_ref()), (Code::Forbidden, Some(&project)));
    }
}
