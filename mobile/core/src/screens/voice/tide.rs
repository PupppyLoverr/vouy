use std::sync::atomic::Ordering;

use serde::Deserialize;
use serde_json::{Value, json};

use super::tides::{LISTEN, List, Tide};
use crate::app::{Cmd, Cx, Event, How, Screen, Theme};
use crate::kit::{self, Look};
use crate::ui::{Drag, Node, Phase, Role, center, col, div, icon, input, row, text, white};

pub const REPEATS: [(&str, &str, i64); 5] =
    [("daily", "Every day", 0), ("weekdays", "Weekdays", 0), ("every", "Every hour", 3600), ("every", "Every 2 hours", 7200), ("every", "Every 6 hours", 21_600)];
pub const ACCESS: [(&str, &str); 3] = [("read", "Only read"), ("edit", "Can edit files"), ("full", "Can do anything")];

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Folder {
    name: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Projects {
    projects: Vec<Folder>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Repeat,
    Project,
    Access,
}

pub struct Sheet {
    pub id: Option<String>,
    pub prompt: String,
    pub hour: i64,
    pub minute: i64,
    pub repeat: String,
    pub every: i64,
    pub days: Vec<u8>,
    pub when: String,
    pub project: Option<String>,
    pub access: String,
    pub notify: bool,
    pub touched: bool,
    pub loaded: bool,
    pub busy: bool,
    pub listening: Option<String>,
    pub next: Option<i64>,
    pub running: bool,
    pull: f32,
}

impl Sheet {
    pub fn new(id: Option<String>) -> Self {
        Self {
            id,
            prompt: String::new(),
            hour: 9,
            minute: 0,
            repeat: "daily".into(),
            every: 0,
            days: Vec::new(),
            when: String::new(),
            project: None,
            access: "read".into(),
            notify: true,
            touched: false,
            loaded: false,
            busy: false,
            listening: None,
            next: None,
            running: false,
            pull: 0.,
        }
    }

    pub fn fill(&mut self, x: &Tide) {
        self.prompt.clone_from(&x.prompt);
        if let Some((h, m)) = clock_of(&x.at) {
            (self.hour, self.minute) = (h, m);
        }
        self.repeat.clone_from(&x.repeat);
        self.every = x.every;
        self.days.clone_from(&x.days);
        self.when.clone_from(&x.when);
        self.project.clone_from(&x.project);
        self.access.clone_from(&x.access);
        self.notify = x.notify;
        self.next = x.next;
        self.running = x.running;
        self.loaded = true;
    }

    pub fn set(&mut self, field: Field, value: &str) {
        self.touched = true;
        match field {
            Field::Repeat => {
                if let Some((r, _, e)) = REPEATS.iter().find(|(_, name, _)| *name == value) {
                    self.repeat = (*r).into();
                    self.every = *e;
                    self.days.clear();
                }
            }
            Field::Project => self.project = (value != "Home folder").then(|| value.to_string()),
            Field::Access => self.access = ACCESS.iter().find(|(_, n)| *n == value).map_or("read", |a| a.0).into(),
        }
    }

    fn repeat_name(&self) -> String {
        match self.repeat.as_str() {
            "daily" => "Every day".into(),
            "weekdays" => "Weekdays".into(),
            "every" => every_words(self.every),
            _ if !self.when.is_empty() => self.when.split(" at ").next().unwrap_or_default().to_string(),
            _ => "Some days".into(),
        }
    }

    fn args(&self) -> Value {
        let mut a = json!({
            "prompt": self.prompt.trim(),
            "repeat": self.repeat,
            "at": format!("{:02}:{:02}", self.hour, self.minute),
            "days": self.days,
            "every": self.every,
            "project": self.project,
            "access": self.access,
            "notify": self.notify,
        });
        if let Some(id) = &self.id {
            a["tide"] = json!(id);
        }
        a
    }

    fn step(&mut self, hour: bool, by: i64) {
        self.touched = true;
        if hour {
            self.hour = (self.hour + by).rem_euclid(24);
        } else {
            self.minute = ((self.minute / 10 + by) * 10).rem_euclid(60);
        }
    }

    fn save(&mut self, cx: &mut Cx) {
        if self.busy {
            return;
        }
        if self.prompt.trim().is_empty() {
            return cx.sorry("A Tide needs something to do.");
        }
        self.busy = true;
        if self.id.is_none() && !self.touched {
            let args = json!({"text": self.prompt.trim(), "project": self.project});
            return cx.post("tides.ask", args, |s: &mut Sheet, cx, got| {
                s.busy = false;
                match got {
                    Ok(v) => {
                        let heard = v["heard"].as_str().unwrap_or_default();
                        let name = v["tide"]["name"].as_str().unwrap_or("The Tide");
                        cx.toast(if heard.is_empty() { format!("{name} is set") } else { format!("{name}: {heard}") });
                        cx.back();
                    }
                    Err(why) => cx.sorry(why),
                }
            });
        }
        let op = if self.id.is_some() { "tides.edit" } else { "tides.new" };
        cx.post(op, self.args(), |s: &mut Sheet, cx, got| {
            s.busy = false;
            match got {
                Ok(_) => cx.back(),
                Err(why) => cx.sorry(why),
            }
        });
    }

    fn listen(&mut self, cx: &mut Cx) {
        if self.listening.is_some() {
            self.listening = None;
            cx.cmd(Cmd::Listen { on: false });
            return;
        }
        self.listening = Some(self.prompt.clone());
        cx.blur();
        cx.cmd(Cmd::Listen { on: true });
    }
}

fn soon_day(cx: &crate::app::App, at: i64) -> String {
    let d = kit::date(cx, at);
    match -kit::days_ago(cx, at) {
        ..=0 => "today".into(),
        1 => "tomorrow".into(),
        2..7 => d.weekday().into(),
        _ => format!("{} {}", d.date, d.month_name()),
    }
}

pub fn clock_of(at: &str) -> Option<(i64, i64)> {
    let (h, m) = at.trim().split_once(':')?;
    let (h, m) = (h.parse::<i64>().ok()?, m.parse::<i64>().ok()?);
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some((h, m))
}

pub fn every_words(s: i64) -> String {
    match s {
        3600 => "Every hour".into(),
        x if x > 0 && x % 3600 == 0 => format!("Every {} hours", x / 3600),
        x if x > 0 && x % 60 == 0 => format!("Every {} minutes", x / 60),
        _ => "Every hour".into(),
    }
}

fn field_row(t: &Theme, name: &str, words: &str, value: Node) -> Node {
    row()
        .min_h(52.)
        .px(18.)
        .child(icon(name, 22.).color(t.text))
        .child(div().w(16.).shrink0())
        .child(text(words.to_string()).font(17., 24.).one_line().flex1())
        .child(row().ml(12.).shrink0().text_size(15.).color(t.muted).child(value))
}

fn wheel(t: &Theme, hour: i64, minute: i64) -> Node {
    let col_of = |hour: bool, v: i64, wrap: i64, step: i64, fmt: fn(i64) -> String| {
        let prev = fmt((v - step).rem_euclid(wrap));
        let next = fmt((v + step).rem_euclid(wrap));
        col()
            .w(60.)
            .items_center()
            .font(25., 44.)
            .weight(500)
            .child(text(prev).color(t.faint).role(Role::Button).tap(move |s: &mut Sheet, _| s.step(hour, -1)))
            .child(text(fmt(v)))
            .child(text(next).color(t.faint).role(Role::Button).tap(move |s: &mut Sheet, _| s.step(hour, 1)))
            .drag(move |s: &mut Sheet, _, d: Drag| {
                let moved = d.y - s.pull;
                let by = (moved / 44.).trunc();
                if by != 0. {
                    s.step(hour, -(by as i64));
                    s.pull += by * 44.;
                }
                if d.phase != Phase::Move {
                    s.pull = 0.;
                }
            })
    };
    div()
        .h(132.)
        .mx(18.)
        .child(div().abs().left(0.).right(0.).top(44.).h(44.).round(22.).bg(white(0.10)))
        .child(
            row()
                .abs()
                .inset(0.)
                .middle()
                .child(col_of(true, hour, 24, 1, |h| h.to_string()))
                .child(col_of(false, minute, 60, 10, |m| format!("{m:02}"))),
        )
        .say(format!("Time {hour}:{minute:02}"))
}

impl Screen for Sheet {
    fn open(&mut self, cx: &mut Cx) {
        if LISTEN.swap(false, Ordering::AcqRel) {
            self.listen(cx);
        }
    }

    fn close(&mut self, cx: &mut Cx) {
        if self.listening.is_some() {
            cx.cmd(Cmd::Listen { on: false });
        }
    }

    fn event(&mut self, cx: &mut Cx, event: &Event) {
        let Some(base) = self.listening.clone() else { return };
        match event {
            Event::Heard { text, done } => {
                self.prompt = if base.trim().is_empty() { text.clone() } else { format!("{} {text}", base.trim_end()) };
                if *done {
                    self.listening = None;
                    cx.cmd(Cmd::Listen { on: false });
                }
            }
            Event::HeardError { reason } => {
                self.listening = None;
                cx.sorry(reason.clone());
            }
            _ => {}
        }
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        if let Some(id) = self.id.clone()
            && !self.loaded
            && let Some(list) = cx.get::<List>("tides.list", json!({})).data
            && let Some(x) = list.tides.iter().find(|x| x.id == id)
        {
            self.fill(x);
        }
        let head = if self.id.is_some() { "Edit Tide" } else { "New Tide" };
        let hint = "Check the open pull requests every weekday at 9";
        let mut field = input(self.prompt.clone(), hint).multi(4).font(17., 25.).typed(|s: &mut Sheet, _, v| s.prompt = v.into());
        if self.id.is_none() && self.prompt.is_empty() && self.listening.is_none() {
            field = field.focus_now(true);
        }
        let words: Node = if self.listening.is_some() { text(self.prompt.clone()).font(17., 25.).when(self.prompt.is_empty(), |n| n.child(text("Listening").color(t.muted))) } else { field };
        let mic = center()
            .size(36.)
            .round(18.)
            .abs()
            .right(6.)
            .bottom(6.)
            .say(if self.listening.is_some() { "Stop listening" } else { "Dictate" })
            .role(Role::Button)
            .when(self.listening.is_some(), |n| n.bg(t.info).color(white(1.)))
            .when(self.listening.is_none(), |n| n.color(t.muted))
            .child(icon("mic", 19.))
            .tap(|s: &mut Sheet, cx| s.listen(cx));
        let on = self.listening.is_some();
        let boxed = div()
            .mx(18.)
            .mb(14.)
            .pad(13., if on { 40. } else { 16. }, 13., 16.)
            .min_h(76.)
            .round(14.)
            .bg(crate::ui::black(0.34))
            .child(words)
            .when(on, |n| n.child(mic));
        let mut kids = vec![boxed];
        if self.repeat != "every" {
            kids.push(wheel(&t, self.hour, self.minute));
        }
        let open = |field: Field, title: &'static str, items: Vec<String>, on: String| {
            move |cx: &mut Cx| cx.present(Choose { field, title, items: items.clone(), on: on.clone() }, How::Sheet)
        };
        let repeats: Vec<String> = REPEATS.iter().map(|r| r.1.to_string()).collect();
        kids.push(field_row(&t, "retry", "Repeat", kit::val(&t, self.repeat_name())).role(Role::Button).does(open(Field::Repeat, "Repeat", repeats, self.repeat_name())));
        let mut folders = vec!["Home folder".to_string()];
        if let Some(p) = cx.get::<Projects>("files.projects", json!({})).data {
            folders.extend(p.projects.iter().map(|f| f.name.clone()));
        }
        let project = self.project.clone().unwrap_or_else(|| "Home folder".into());
        kids.push(field_row(&t, "folder", "Project", kit::val(&t, project.clone())).role(Role::Button).does(open(Field::Project, "Project", folders, project)));
        let allowed = ACCESS.iter().find(|a| a.0 == self.access).map_or("Only read", |a| a.1).to_string();
        let names: Vec<String> = ACCESS.iter().map(|a| a.1.to_string()).collect();
        kids.push(field_row(&t, "shield", "Allowed to", kit::val(&t, allowed.clone())).role(Role::Button).does(open(Field::Access, "Allowed to", names, allowed)));
        kids.push(field_row(
            &t,
            "bell",
            "Tell me when it's done",
            kit::tog(&t, self.notify).say("Tell me").switched(|s: &mut Sheet, _, on| {
                s.notify = on;
                s.touched = true;
            }),
        ));
        if let Some(id) = self.id.clone() {
            let next = match (self.running, self.next) {
                (true, _) => "Running now".to_string(),
                (_, Some(at)) => format!("Next {} at {}", soon_day(cx, at), kit::date(cx, at).clock()),
                _ => "Paused".into(),
            };
            let run_id = id.clone();
            kids.push(field_row(&t, "play", "Run now", text(next)).role(Role::Button).does(move |cx| {
                cx.save("tides.run", json!({"tide": run_id}));
                cx.toast("Started");
                cx.back();
            }));
            kids.push(
                field_row(&t, "trash", "Delete", div())
                    .color(t.bad)
                    .role(Role::Button)
                    .does(move |cx| cx.present(Sure { id: id.clone() }, How::Sheet)),
            );
        }
        let action = if self.id.is_some() { "Save" } else { "Create Tide" };
        let pair = row()
            .gap(8.)
            .pad(14., 18., 0., 18.)
            .child(kit::bt(&t, "Cancel", Look::Fill).grow(0.).basis(140.).does(|cx| cx.back()))
            .child(kit::bt(&t, if self.busy { "Saving" } else { action }, Look::Main).tap(|s: &mut Sheet, cx| s.save(cx)));
        kids.push(pair);
        kit::sheet(cx, head, None, kids)
    }
}

pub struct Choose {
    pub field: Field,
    pub title: &'static str,
    pub items: Vec<String>,
    pub on: String,
}

impl Screen for Choose {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let rows: Vec<Node> = self
            .items
            .iter()
            .map(|item| {
                let (field, value) = (self.field, item.clone());
                row()
                    .min_h(52.)
                    .px(18.)
                    .role(Role::Button)
                    .picked(*item == self.on)
                    .child(text(item.clone()).font(17., 24.).one_line().flex1())
                    .when(*item == self.on, |n| n.child(icon("check", 21.).color(t.info).mr(-3.)))
                    .does(move |cx| {
                        cx.back();
                        cx.under::<Sheet>(|s, _| s.set(field, &value));
                    })
            })
            .collect();
        kit::sheet(cx, self.title, None, rows)
    }
}

pub struct Sure {
    pub id: String,
}

impl Screen for Sure {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let note = text("It stops running and its schedule is gone. Past runs stay in your tasks.").font(16., 23.).color(t.muted).pad(0., 18., 16., 18.);
        let id = self.id.clone();
        let pair = row()
            .gap(8.)
            .px(18.)
            .child(kit::bt(&t, "Cancel", Look::Fill).grow(0.).basis(140.).does(|cx| cx.back()))
            .child(kit::bt(&t, "Delete", Look::Bad).does(move |cx| {
                let key = id.clone();
                cx.guess("tides.list", &json!({}), |v| {
                    if let Some(a) = v["tides"].as_array_mut() {
                        a.retain(|x| x["id"] != key.as_str());
                    }
                });
                cx.save("tides.delete", json!({"tide": id}));
                cx.back();
                cx.close_over();
            }));
        kit::sheet(cx, "Delete this Tide?", None, [note, pair])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_and_repeats_read_well() {
        assert_eq!(clock_of("09:40"), Some((9, 40)));
        assert_eq!(clock_of("25:00"), None);
        assert_eq!(clock_of(""), None);
        assert_eq!(every_words(7200), "Every 2 hours");
        assert_eq!(every_words(1800), "Every 30 minutes");
    }

    #[test]
    fn the_wheel_wraps() {
        let mut s = Sheet::new(None);
        s.step(true, -10);
        assert_eq!(s.hour, 23);
        s.step(false, -1);
        assert_eq!(s.minute, 50);
        s.step(false, 2);
        assert_eq!(s.minute, 10);
        assert!(s.touched);
        s.set(Field::Repeat, "Every 2 hours");
        assert_eq!((s.repeat.as_str(), s.every), ("every", 7200));
        s.set(Field::Project, "Home folder");
        assert_eq!(s.project, None);
    }
}
