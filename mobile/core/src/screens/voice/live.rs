use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::call::{Ask, Call, Line, Out, Phase, QUIET, To};
use crate::app::{App, Cmd, Event, Need, Part, Route};
use crate::core::{Task, TaskState, TaskView};
use crate::view::{Row, RowKind, StepIcon};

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
    pub server: String,
    armed: bool,
    from: usize,
    old: Option<HashSet<String>>,
    done: HashSet<String>,
    seen: u64,
    told: HashSet<String>,
    task: Option<Arc<Task>>,
    drawn: Option<(crate::core::Stamp, Arc<TaskView>)>,
    moved: u64,
    pub look: super::look::Look,
}

impl Live {
    fn new(call: Call, name: String, server: String, task: Option<Arc<Task>>) -> Self {
        Self { call, name, server, armed: false, from: 0, old: None, done: HashSet::new(), seen: 0, told: HashSet::new(), task, drawn: None, moved: ms(), look: super::look::Look::default() }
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

pub fn here(app: &mut App) -> String {
    let kept = live().as_ref().map(|l| l.server.clone());
    kept.unwrap_or_else(|| app.here())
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
    let server = match &to {
        To::Vouy(Some(id)) => id.split_once('/').map_or_else(|| app.here(), |(s, _)| s.to_string()),
        _ => app.here(),
    };
    let (name, task) = match &to {
        To::Vouy(Some(id)) => match app.task(id) {
            Some(t) => {
                let v = t.view(0);
                t.clone().watch();
                (v.project, Some(t))
            }
            None => ("Vouy".into(), None),
        },
        To::Vouy(None) => (project(app, &server).map_or_else(|| "Vouy".into(), |c| crate::view::base(&c).to_string()), None),
        To::Mate(id) => (mate_name(id), None),
        To::Everyone => ("Everyone".into(), None),
    };
    *live() = Some(Live::new(call, name, server, task));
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
    if app.behind {
        app.core.on_background(false);
    }
    app.dirty();
}

const FORGOTTEN: u64 = 5 * 60_000;

fn forgotten(quiet: u64, phase: Phase, busy: bool) -> bool {
    quiet >= FORGOTTEN && phase == Phase::Listening && !busy
}

pub fn unseen(app: &mut App) {
    app.soon(30_000, |app| {
        if !app.behind || !on() {
            return;
        }
        let left = live().as_ref().is_some_and(|l| forgotten(ms().saturating_sub(l.moved), l.call.phase, l.call.busy));
        if left { end(app) } else { unseen(app) }
    });
}

pub fn with(app: &mut App, f: impl FnOnce(&mut Call) -> Vec<Out>) {
    if let Some(l) = live().as_mut() {
        l.moved = ms();
    }
    quietly(app, f);
}

fn quietly(app: &mut App, f: impl FnOnce(&mut Call) -> Vec<Out>) {
    let out = {
        let mut g = live();
        let Some(l) = g.as_mut() else { return };
        f(&mut l.call)
    };
    run(app, out);
    app.dirty();
}

fn project(app: &mut App, here: &str) -> Option<String> {
    if let Some(c) = app.on_server(Some(here.to_string()), App::folder) {
        return Some(c);
    }
    let mut rows: Vec<_> = app.tasks().into_iter().filter(|r| r.server == here && !r.cwd.is_empty()).collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.updated));
    if let Some(r) = rows.first() {
        return Some(r.cwd.clone());
    }
    let got = app.get_at::<serde_json::Value>(here, "files.projects", json!({})).data;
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
            let server = here(app);
            let Some(cwd) = project(app, &server).filter(|_| !server.is_empty()) else {
                with(app, |c| {
                    c.failed();
                    vec![]
                });
                app.sorry("Connect your server and pick a project first.");
                return;
            };
            match app.core.new_task(server.clone(), cwd.clone(), text, pictures, vec![]) {
                Ok(t) => {
                    app.keep_folder(&server, &cwd);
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
    let server = here(app);
    let old = app.get_at::<Chat>(&server, "crew.chat", json!({"with": with})).data.map(|c| c.messages.iter().map(|m| m.id.clone()).collect());
    if let Some(l) = live().as_mut()
        && !l.armed
    {
        l.armed = true;
        l.old = old;
    }
    let work = app.core.call(&server, json!({"op": "crew.send", "to": with, "text": text}));
    app.spawn(work, move |app, got| {
        app.forget_at(&server, "crew");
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
            let mut again = false;
            if !text.trim().is_empty()
                && let Some(l) = live().as_mut()
            {
                l.moved = ms();
            }
            quietly(app, |c| {
                let out = c.heard(text, *done, ms());
                again = *done && c.listens() && !out.contains(&Out::Listen(true));
                out
            });
            app.soon(QUIET + 40, |_| {});
            if again {
                listen_again(app);
            }
        }
        Event::Spoke => with(app, Call::spoke),
        Event::HeardError { .. } => {
            if live().as_ref().is_some_and(|l| l.call.listens()) {
                listen_again(app);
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

fn listen_again(app: &mut App) {
    app.soon(600, |app| {
        if live().as_ref().is_some_and(|l| l.call.listens()) {
            quietly(app, Call::again);
        }
    });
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
    let stamp = task.stamp();
    let v = match &l.drawn {
        Some((was, v)) if *was == stamp => v.clone(),
        _ => {
            let v = Arc::new(task.view(0));
            l.moved = ms();
            l.drawn = Some((stamp, v.clone()));
            v
        }
    };
    let busy = v.state == TaskState::Working;
    let rows = &v.changed;
    let start = if l.armed { l.from.min(rows.len()) } else { rows.len() };
    let (lines, faults, doing) = read(&rows[start..], v.note.as_deref());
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
        out.extend(tell(&mut l.call, &mut l.told, faults));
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

type Read = (Vec<Line>, Vec<(String, String)>, Option<String>);

fn read(rows: &[Row], note: Option<&str>) -> Read {
    let mut lines = Vec::new();
    let mut doing = None;
    let mut faults = Vec::new();
    for r in rows {
        match &r.kind {
            RowKind::User { text, failed, .. } => {
                lines.push(Line::You(super::look::plain(text)));
                if *failed {
                    let why = note.unwrap_or("Your message was not sent.").to_string();
                    lines.push(Line::Failed(why.clone()));
                    faults.push((format!("u{}", r.id), why));
                }
            }
            RowKind::Error { text } => {
                lines.push(Line::Failed(text.clone()));
                faults.push((format!("e{}", r.id), text.clone()));
            }
            RowKind::Steps { summary, steps, .. } => {
                lines.push(Line::Did(summary.clone()));
                doing = steps.iter().rev().find(|s| s.running).map(|s| if s.icon == StepIcon::Terminal { s.label.clone() } else { format!("{} {}", s.verb, s.label) });
            }
            RowKind::Answer { text, .. } => lines.push(Line::Said(super::speech::plain(text))),
            _ => {}
        }
    }
    (lines, faults, doing)
}

fn tell(call: &mut Call, told: &mut HashSet<String>, faults: Vec<(String, String)>) -> Vec<Out> {
    let mut out = Vec::new();
    for (key, why) in faults {
        if told.insert(key) {
            out.extend(call.fault(&why));
        }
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
    let server = here(app);
    let got = app.get_at::<Chat>(&server, "crew.chat", json!({"with": with}));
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
    *live() = Some(Live::new(call, name.into(), crate::demo::ID.into(), None));
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::Arc;

    use super::{Call, Line, Out, Phase, To};
    use crate::view::{AskChoice, Row, RowKind};

    fn c(id: &str, kind: &str) -> AskChoice {
        AskChoice { id: id.into(), name: String::new(), kind: kind.into() }
    }

    #[test]
    fn a_call_nobody_uses_ends_in_the_background() {
        use super::{FORGOTTEN, forgotten};
        use crate::screens::voice::call::Phase;
        assert!(forgotten(FORGOTTEN, Phase::Listening, false));
        assert!(!forgotten(FORGOTTEN - 1, Phase::Listening, false));
        assert!(!forgotten(FORGOTTEN, Phase::Listening, true));
        assert!(!forgotten(FORGOTTEN, Phase::Speaking, false));
    }

    #[test]
    fn a_spoken_yes_never_means_always() {
        let all = [c("always", "allow_always"), c("once", "allow_once"), c("no", "reject_once")];
        assert_eq!(super::picks(&all), ("once".to_string(), "no".to_string()));
        let odd = [c("always", "allow_always"), c("no", "reject_always")];
        assert_eq!(super::picks(&odd).0, "");
        assert_eq!(super::picks(&[c("a", "other"), c("b", "other")]), ("a".to_string(), "b".to_string()));
    }

    fn user(id: i64, failed: bool) -> Row {
        Row { id, kind: RowKind::User { text: "run the tests".into(), pictures: 0, key: None, waiting: false, failed } }
    }

    #[test]
    fn a_failed_turn_is_shown_and_said_once() {
        let (lines, faults, _) = super::read(&[user(1, true)], Some("The model is busy. Try again soon."));
        assert_eq!(lines, vec![Line::You("run the tests".into()), Line::Failed("The model is busy. Try again soon.".into())]);
        let (mut c, _) = Call::new(To::Vouy(Some("demo/t".into())), 0);
        c.typed("run the tests");
        let mut told = HashSet::new();
        assert_eq!(super::tell(&mut c, &mut told, faults.clone()), vec![Out::Speak("That didn't work. The model is busy.".into())]);
        assert_eq!(c.spoke(), vec![Out::Listen(true)]);
        assert_eq!(c.phase, Phase::Listening);
        assert!(super::tell(&mut c, &mut told, faults).is_empty());
        let error = Row { id: 2, kind: RowKind::Error { text: "The engine stopped.".into() } };
        let (lines, faults, _) = super::read(&[user(1, false), error], None);
        assert_eq!(lines.last(), Some(&Line::Failed("The engine stopped.".into())));
        assert_eq!(super::tell(&mut c, &mut told, faults).len(), 1);
        let (_, faults, _) = super::read(&[user(3, true)], None);
        assert_eq!(faults, vec![("u3".to_string(), "Your message was not sent.".to_string())]);
    }

    struct Quiet;

    impl crate::app::Host for Quiet {
        fn wake(&self) {}

        fn measure(&self, text: String, _: bool, size: f32) -> f32 {
            text.chars().count() as f32 * size * 0.6
        }

        fn key_get(&self, _: String) -> Option<String> {
            None
        }

        fn key_set(&self, _: String, _: String) -> bool {
            true
        }

        fn key_remove(&self, _: String) {}
    }

    #[test]
    fn a_call_from_a_task_stays_on_that_server() {
        let dir = std::env::temp_dir().join(format!("vouy-call-server-{}", std::process::id()));
        let at = dir.display().to_string();
        let mut app = crate::app::App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
        app.core.start_demo();
        assert_eq!(app.here(), "demo");
        super::start(&mut app, To::Vouy(Some("office/s1".into())));
        assert_eq!(super::here(&mut app), "office");
        super::end(&mut app);
        super::start(&mut app, To::Mate("crew:scout".into()));
        assert_eq!(super::here(&mut app), "demo");
        super::end(&mut app);
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }
}
