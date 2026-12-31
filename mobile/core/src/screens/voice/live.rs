use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::call::{Ask, Call, Line, Out, Phase, QUIET, To};
use crate::app::{App, Cmd, Event, Here, Need, Part, Route};
use crate::core::{Task, TaskState};
use crate::view::{RowKind, StepIcon};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Voice {
    pub voice: String,
    pub speed: usize,
    pub speaker: bool,
    pub interrupt: bool,
}

impl Default for Voice {
    fn default() -> Self {
        Self { voice: "Reed".into(), speed: 1, speaker: true, interrupt: true }
    }
}

impl Part for Voice {
    const NAME: &'static str = "voice";
}

pub const RATES: [f32; 3] = [0.42, 0.5, 0.58];

pub struct Live {
    pub call: Call,
    pub name: String,
    armed: bool,
    from: usize,
    old: Option<HashSet<String>>,
    done: HashSet<String>,
    seen: u64,
    task: Option<Arc<Task>>,
    pub look: super::look::Look,
}

impl Live {
    fn new(call: Call, name: String, task: Option<Arc<Task>>) -> Self {
        Self { call, name, armed: false, from: 0, old: None, done: HashSet::new(), seen: 0, task, look: super::look::Look::default() }
    }
}

static LIVE: Mutex<Option<Live>> = Mutex::new(None);
static BASE: LazyLock<Instant> = LazyLock::new(Instant::now);

pub fn live() -> MutexGuard<'static, Option<Live>> {
    LIVE.lock().unwrap_or_else(|e| e.into_inner())
}

fn ms() -> u64 {
    BASE.elapsed().as_millis() as u64
}

pub fn on() -> bool {
    live().as_ref().is_some_and(|l| l.call.phase != Phase::Ended)
}

pub fn target(route: Option<&str>) -> To {
    match route {
        None | Some("") => To::Vouy(None),
        Some("everyone") => To::Everyone,
        Some(id) if id.starts_with("crew:") => To::Mate(id.into()),
        Some(id) if id.contains('/') => To::Vouy(Some(id.into())),
        Some(id) => To::Mate(id.into()),
    }
}

pub fn same(to: &To, route: Option<&str>) -> bool {
    route.is_none() || *to == target(route)
}

pub fn mate_name(id: &str) -> String {
    let bare = id.strip_prefix("crew:").unwrap_or(id);
    let mut c = bare.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

pub fn start(app: &mut App, to: To) {
    if on() {
        end(app);
    }
    let set = app.parts.get::<Voice>().clone();
    let (mut call, out) = Call::new(to.clone(), app.now());
    call.interrupt = set.interrupt;
    call.think = app.parts.get::<crate::screens::settings::Phone>().answers == "think";
    let (name, task) = match &to {
        To::Vouy(Some(id)) => match app.task(id) {
            Some(t) => {
                let v = t.view(0);
                t.clone().watch();
                (v.project, Some(t))
            }
            None => ("Vouy".into(), None),
        },
        To::Vouy(None) => (project(app).map_or_else(|| "Vouy".into(), |c| crate::view::base(&c).to_string()), None),
        To::Mate(id) => (mate_name(id), None),
        To::Everyone => ("Everyone".into(), None),
    };
    *live() = Some(Live::new(call, name, task));
    app.cmd(Cmd::Call { on: true, speaker: set.speaker });
    app.cmd(Cmd::Awake { on: true });
    run(app, out);
}

pub fn end(app: &mut App) {
    super::look::stop(app);
    let Some(mut l) = live().take() else { return };
    let out = l.call.end();
    if let Some(t) = l.task.take() {
        t.unwatch();
    }
    run(app, out);
    app.cmd(Cmd::Call { on: false, speaker: false });
    app.cmd(Cmd::Awake { on: false });
    app.dirty();
}

pub fn with(app: &mut App, f: impl FnOnce(&mut Call) -> Vec<Out>) {
    let out = {
        let mut g = live();
        let Some(l) = g.as_mut() else { return };
        f(&mut l.call)
    };
    run(app, out);
    app.dirty();
}

fn project(app: &mut App) -> Option<String> {
    let here = app.here();
    if let Some(c) = app.parts.get::<Here>().cwd.clone() {
        return Some(c);
    }
    let mut rows: Vec<_> = app.tasks().into_iter().filter(|r| r.server == here && !r.cwd.is_empty()).collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.updated));
    if let Some(r) = rows.first() {
        return Some(r.cwd.clone());
    }
    let got = app.get::<serde_json::Value>("files.projects", json!({})).data;
    got.and_then(|v| v["projects"][0]["path"].as_str().map(str::to_string))
}

pub fn run(app: &mut App, out: Vec<Out>) {
    for o in out {
        match o {
            Out::Listen(on) => app.cmd(Cmd::Listen { on }),
            Out::Hush => app.cmd(Cmd::Hush),
            Out::Speak(text) => {
                let set = app.parts.get::<Voice>().clone();
                app.cmd(Cmd::Speak { text, voice: set.voice.to_lowercase(), rate: RATES[set.speed.min(2)] });
            }
            Out::Send(text) => send(app, text),
            Out::Answer { ask, choice } => {
                let task = live().as_ref().and_then(|l| l.task.clone());
                if let Some(t) = task {
                    app.spawn(t.answer(ask, choice), |app, got| {
                        if let Err(why) = got {
                            with(app, |c| {
                                c.failed();
                                vec![]
                            });
                            app.sorry(why.to_string());
                        }
                    });
                }
            }
        }
    }
}

fn send(app: &mut App, text: String) {
    let to = live().as_ref().map(|l| l.call.to.clone());
    let Some(to) = to else { return };
    let (text, pictures) = if matches!(to, To::Vouy(_)) { super::look::attach(app, text) } else { (text, vec![]) };
    match to {
        To::Vouy(Some(_)) => {
            let task = arm(app);
            if let Some(t) = task {
                t.send(text, pictures);
            }
        }
        To::Vouy(None) => {
            let server = app.here();
            let Some(cwd) = project(app).filter(|_| !server.is_empty()) else {
                with(app, |c| {
                    c.failed();
                    vec![]
                });
                app.sorry("Connect your server and pick a project first.");
                return;
            };
            match app.core.new_task(server, cwd.clone(), text, pictures, vec![]) {
                Ok(t) => {
                    app.parts.set::<Here>(|h| h.cwd = Some(cwd));
                    t.clone().watch();
                    if let Some(l) = live().as_mut() {
                        l.call.to = To::Vouy(Some(t.id()));
                        l.task = Some(t);
                        l.armed = true;
                        l.from = 0;
                    }
                }
                Err(why) => {
                    with(app, |c| {
                        c.failed();
                        vec![]
                    });
                    app.sorry(why.to_string());
                }
            }
        }
        To::Mate(id) => crew_send(app, &id, text),
        To::Everyone => crew_send(app, "everyone", text),
    }
}

fn arm(app: &mut App) -> Option<Arc<Task>> {
    let mut g = live();
    let l = g.as_mut()?;
    let t = l.task.clone()?;
    if !l.armed {
        l.armed = true;
        l.from = t.view(0).changed.len();
    }
    drop(g);
    app.dirty();
    Some(t)
}

fn crew_send(app: &mut App, with: &str, text: String) {
    let old = app.get::<Chat>("crew.chat", json!({"with": with})).data.map(|c| c.messages.iter().map(|m| m.id.clone()).collect());
    if let Some(l) = live().as_mut()
        && !l.armed
    {
        l.armed = true;
        l.old = old;
    }
    let server = app.here();
    let work = app.core.call(&server, json!({"op": "crew.send", "to": with, "text": text}));
    app.spawn(work, |app, got| {
        app.forget("crew");
        if let Err(why) = got {
            self::with(app, |c| {
                c.failed();
                vec![]
            });
            app.sorry(why);
        }
        app.dirty();
    });
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Message {
    pub id: String,
    pub from: String,
    pub name: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Busy {
    pub id: String,
    pub name: String,
    pub doing: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Chat {
    pub messages: Vec<Message>,
    pub answering: Vec<Busy>,
}

pub fn heard(event: &Event, app: &mut App) {
    if !on() {
        return;
    }
    match event {
        Event::Heard { text, done } => {
            with(app, |c| c.heard(text, *done, ms()));
            app.soon(QUIET + 40, |_| {});
        }
        Event::Spoke => with(app, Call::spoke),
        Event::HeardError { .. } => {
            let muted = live().as_ref().is_none_or(|l| l.call.muted);
            if !muted {
                app.soon(600, |app| {
                    if live().as_ref().is_some_and(|l| !l.call.muted && l.call.phase != Phase::Ended) {
                        app.cmd(Cmd::Listen { on: true });
                    }
                });
            }
        }
        Event::Allowed { need: Need::Microphone | Need::Speech, yes: false } => {
            end(app);
            close_screen(app);
            crate::screens::settings::no_mic(app);
        }
        _ => {}
    }
}

pub fn close_screen(app: &mut App) {
    while matches!(app.top_route(), Some(Route::Voice(_) | Route::VoicePick))
        && let Some(id) = app.at_top()
        && app.depth() > 1
    {
        app.close_from(id);
    }
}

static WAITING: AtomicBool = AtomicBool::new(false);

fn due() -> bool {
    let now = ms();
    let mut g = live();
    let Some(l) = g.as_mut() else { return false };
    if now.saturating_sub(l.seen) < 150 {
        return false;
    }
    l.seen = now;
    true
}

pub fn tick(app: &mut App) {
    if !on() || crate::core::day_stands_still() {
        return;
    }
    let to = live().as_ref().map(|l| l.call.to.clone());
    let watching = !matches!(to, Some(To::Vouy(None)) | None);
    let look = watching && due();
    if watching && !look && !WAITING.swap(true, Ordering::AcqRel) {
        app.soon(160, |app| {
            WAITING.store(false, Ordering::Release);
            app.dirty();
        });
    }
    let out = match to {
        _ if !look => vec![],
        Some(To::Vouy(Some(_))) => watch_task(),
        Some(To::Mate(id)) => watch_crew(app, &id),
        Some(To::Everyone) => watch_crew(app, "everyone"),
        _ => vec![],
    };
    let quiet = {
        let mut g = live();
        g.as_mut().map(|l| l.call.tick(ms())).unwrap_or_default()
    };
    let changed = !out.is_empty() || !quiet.is_empty();
    run(app, out);
    run(app, quiet);
    if changed {
        app.dirty();
    }
}

fn speakable(q: &str) -> String {
    q.replace("Allow Vouy to ", "Can I ")
}

fn watch_task() -> Vec<Out> {
    let mut g = live();
    let Some(l) = g.as_mut() else { return vec![] };
    let Some(task) = l.task.clone() else { return vec![] };
    let v = task.view(0);
    let busy = v.state == TaskState::Working;
    let rows = &v.changed;
    let start = if l.armed { l.from.min(rows.len()) } else { rows.len() };
    let mut lines = Vec::new();
    let mut doing = None;
    for r in &rows[start..] {
        match &r.kind {
            RowKind::User { text, .. } => lines.push(Line::You(super::look::plain(text))),
            RowKind::Steps { summary, steps, .. } => {
                lines.push(Line::Did(summary.clone()));
                doing = steps.iter().rev().find(|s| s.running).map(|s| if s.icon == StepIcon::Terminal { s.label.clone() } else { format!("{} {}", s.verb, s.label) });
            }
            RowKind::Answer { text, .. } => lines.push(Line::Said(super::speech::plain(text))),
            _ => {}
        }
    }
    let mut out = Vec::new();
    if l.armed {
        let last_user = rows.iter().rposition(|r| matches!(r.kind, RowKind::User { .. })).unwrap_or(0).max(start);
        let n = rows.len();
        for (i, r) in rows.iter().enumerate().skip(last_user) {
            let RowKind::Answer { text, .. } = &r.kind else { continue };
            let key = r.id.to_string();
            if l.done.contains(&key) {
                continue;
            }
            let finished = i + 1 < n || !busy;
            out.extend(l.call.answer(&key, None, text, finished));
            if finished {
                l.done.insert(key);
            }
        }
    }
    l.call.work(busy, doing);
    let (auto, rest) = super::look::sort(&mut l.look, &v.asks);
    out.extend(auto.into_iter().map(|(ask, choice)| Out::Answer { ask, choice }));
    let ask = rest.first().map(|a| {
        let (yes, no) = picks(&a.choices);
        Ask { id: a.id.clone(), question: speakable(&a.question), detail: crate::safe::shown_plainly(&a.detail), note: "You can just say yes".into(), more: String::new(), yes, no }
    });
    out.extend(l.call.asked(ask));
    if l.armed {
        l.call.log = lines;
    }
    out
}

fn picks(choices: &[crate::view::AskChoice]) -> (String, String) {
    let find = |kind: &str| choices.iter().find(|c| c.kind == kind);
    let mut some = choices.iter().filter(|c| !c.kind.ends_with("_always"));
    let yes = find("allow_once").or_else(|| choices.iter().find(|c| c.kind.starts_with("allow") && c.kind != "allow_always"));
    let no = find("reject_once").or_else(|| choices.iter().find(|c| c.kind.starts_with("reject")));
    let yes = yes.or_else(|| if no.is_none() { some.clone().next() } else { None });
    let no = no.or_else(|| some.next_back());
    (yes.map(|c| c.id.clone()).unwrap_or_default(), no.map(|c| c.id.clone()).unwrap_or_default())
}

fn watch_crew(app: &mut App, with: &str) -> Vec<Out> {
    let got = app.get::<Chat>("crew.chat", json!({"with": with}));
    let Some(chat) = got.data else { return vec![] };
    let mut g = live();
    let Some(l) = g.as_mut() else { return vec![] };
    let busy = !chat.answering.is_empty();
    let doing = chat.answering.first().and_then(|b| b.doing.clone());
    let mut out = Vec::new();
    if l.armed {
        let old = l.old.get_or_insert_with(|| {
            let mine = chat.messages.iter().rposition(|m| m.from == "you").unwrap_or(chat.messages.len());
            chat.messages[..mine].iter().map(|m| m.id.clone()).collect()
        });
        let fresh: Vec<&Message> = chat.messages.iter().filter(|m| !old.contains(&m.id)).collect();
        let mut lines = Vec::new();
        for m in fresh {
            if m.from == "you" {
                lines.push(Line::You(m.text.clone()));
                continue;
            }
            lines.push(Line::Said(super::speech::plain(&m.text)));
            if l.done.insert(m.id.clone()) {
                out.extend(l.call.answer(&m.id, Some(&m.name), &m.text, true));
            }
        }
        l.call.log = lines;
    }
    l.call.work(busy, doing);
    out
}

pub fn pretend(call: Call, name: &str) {
    *live() = Some(Live::new(call, name.into(), None));
}

#[cfg(test)]
mod tests {
    use crate::view::AskChoice;

    fn c(id: &str, kind: &str) -> AskChoice {
        AskChoice { id: id.into(), name: String::new(), kind: kind.into() }
    }

    #[test]
    fn a_spoken_yes_never_means_always() {
        let all = [c("always", "allow_always"), c("once", "allow_once"), c("no", "reject_once")];
        assert_eq!(super::picks(&all), ("once".to_string(), "no".to_string()));
        let odd = [c("always", "allow_always"), c("no", "reject_always")];
        assert_eq!(super::picks(&odd).0, "");
        assert_eq!(super::picks(&[c("a", "other"), c("b", "other")]), ("a".to_string(), "b".to_string()));
    }
}
