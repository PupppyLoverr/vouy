use serde::Deserialize;
use serde_json::{Value, json};

use crate::app::{Cx, How, Route, Screen, Theme};
use crate::kit::{self, Tab};
use crate::ui::{Mood, Node, Role, center, col, div, icon, rich, row, span, text};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Now,
    History,
    Pages,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
struct Choice {
    id: String,
    label: String,
    kind: String,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
struct Fix {
    label: String,
    prompt: String,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
struct Need {
    kind: String,
    run: Option<String>,
    session: String,
    title: String,
    ask: Option<String>,
    what: String,
    why: Option<String>,
    code: Option<String>,
    choices: Vec<Choice>,
    reply: bool,
    fix: Option<Fix>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Needs {
    items: Vec<Need>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
struct Done {
    at: i64,
    session: String,
    title: String,
    text: String,
    code: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct History {
    items: Vec<Done>,
    more: bool,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
struct Paper {
    path: String,
    title: String,
    by: String,
    at: i64,
    rows: Option<u32>,
    done: Option<u32>,
    group: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Pages {
    docs: Vec<Paper>,
    tables: Vec<Paper>,
}

pub struct Inbox {
    part: Part,
    what: Option<&'static str>,
    busy: Vec<String>,
    older: Vec<i64>,
    moved: Option<(u64, std::time::Instant)>,
}

fn words(n: &Need, c: &Choice) -> String {
    match (n.kind.as_str(), c.kind.as_str()) {
        ("ask", "allow_always") => "Always allow".into(),
        ("ask", k) if k.starts_with("reject") => "Don't allow".into(),
        ("ask", k) if k.starts_with("allow") => "Allow".into(),
        _ => crate::safe::name(&c.label, "OK"),
    }
}

fn offered(n: &Need) -> impl Iterator<Item = &Choice> {
    n.choices.iter().filter(move |c| n.kind != "ask" || c.kind != "allow_always")
}

fn main(n: &Need, c: &Choice) -> bool {
    n.kind == "ask" && c.kind.starts_with("allow") && c.kind != "allow_always"
}

const KINDS: [(&str, &str); 6] =
    [("allowed", "Allowed"), ("denied", "Not allowed"), ("answered", "Answered"), ("finished", "Finished"), ("failed", "Failed"), ("stopped", "Stopped")];

impl Inbox {
    pub fn new(part: Part) -> Self {
        Self { part, what: None, busy: Vec::new(), older: Vec::new(), moved: None }
    }

    fn id(cx: &mut Cx, session: &str) -> String {
        format!("{}/{session}", cx.here())
    }

    fn seen(&mut self, list: u64) {
        if self.moved.is_none_or(|(was, _)| was != list) {
            self.moved = Some((list, std::time::Instant::now()));
        }
    }

    fn calm(&self) -> bool {
        self.moved.is_none_or(|(_, at)| at.elapsed() >= std::time::Duration::from_millis(600))
    }

    fn answer(&mut self, cx: &mut Cx, n: &Need, c: &Choice) {
        if !self.calm() {
            return;
        }
        let (Some(run), Some(ask)) = (n.run.clone(), n.ask.clone()) else { return };
        let mark = format!("{}:{}", n.session, c.id);
        if self.busy.contains(&mark) {
            return;
        }
        self.busy.push(mark.clone());
        cx.post("answer", json!({"run": run, "ask": ask, "option": c.id}), move |s: &mut Inbox, cx, got| {
            s.busy.retain(|m| *m != mark);
            cx.forget("sessions");
            match got {
                Ok(v) if v["gone"] == true => cx.toast(super::ask::late(v["by"].as_str().map(|b| crate::safe::name(b, "")).as_deref().filter(|b| !b.is_empty()))),
                Ok(_) => {}
                Err(why) => cx.sorry(why),
            }
        });
    }

    fn fix(&mut self, cx: &mut Cx, n: &Need, f: &Fix) {
        let id = Self::id(cx, &n.session);
        let Some(task) = cx.task(&id) else { return cx.sorry("This task isn't here anymore.") };
        task.send(f.prompt.clone(), vec![]);
        cx.post("sessions.dismiss", json!({"session": n.session}), |_: &mut Inbox, cx, _| cx.forget("sessions"));
        cx.open(Route::Task(id));
    }

    fn show(&mut self, what: Option<&'static str>) {
        self.what = what;
        self.older.clear();
    }

    fn dismiss(&mut self, cx: &mut Cx, session: &str) {
        let mark = format!("{session}:dismiss");
        if self.busy.contains(&mark) {
            return;
        }
        self.busy.push(mark.clone());
        cx.post("sessions.dismiss", json!({"session": session}), move |s: &mut Inbox, cx, got: Result<Value, String>| {
            s.busy.retain(|m| *m != mark);
            cx.forget("sessions");
            if let Err(why) = got {
                cx.sorry(why);
            }
        });
    }

    fn need(&self, cx: &mut Cx, n: &Need, last: bool) -> Node {
        let t = cx.t;
        let id = Self::id(cx, &n.session);
        let mood = if n.kind == "failed" { Mood::Fail } else { Mood::Need };
        let mut sub = vec![span(n.what.clone())];
        if let Some(code) = &n.code {
            sub.push(span(" "));
            sub.push(span(crate::safe::shown_plainly(code)).mono().track(-0.16).text_size(14.));
        }
        if let Some(why) = n.why.as_ref().filter(|_| n.kind == "failed") {
            sub.push(span(format!(", {why}")));
        }
        let head = col()
            .role(Role::Button)
            .say(n.title.clone())
            .child(row().between().child(text(n.title.clone()).font(17., 22.).weight(600).one_line().flex1()).child(kit::face(&t, mood, 28.)))
            .child(rich(sub).font(15., 21.).color(t.muted).mt(1.).when(n.code.is_some(), |r| r.pb(1.)))
            .go(Route::Task(id.clone()));
        let button = |words: &str, main: bool| {
            let (bg, ink) = if main { (t.text, t.on) } else { (t.fill2, t.text) };
            center().flex1().h(44.).px(8.).round(14.).bg(bg).role(Role::Button).say(words).child(text(words.to_string()).font(16., 22.).weight(500).color(ink).nowrap())
        };
        let mut buttons = row().gap(8.).mt(14.);
        match n.kind.as_str() {
            "failed" => {
                buttons = buttons.child(button("Open", false).go(Route::Task(id.clone())));
                let need = n.clone();
                buttons = match n.fix.clone() {
                    Some(f) => buttons.child(button(&f.label, false).tap(move |s: &mut Inbox, cx| s.fix(cx, &need, &f))),
                    None => buttons.child(button("Dismiss", false).tap(move |s: &mut Inbox, cx| s.dismiss(cx, &need.session))),
                };
            }
            _ => {
                for c in offered(n) {
                    let busy = self.busy.contains(&format!("{}:{}", n.session, c.id));
                    let (need, choice) = (n.clone(), c.clone());
                    buttons = buttons.child(button(&words(n, c), main(n, c)).when(busy, |b| b.opacity(0.5)).tap(move |s: &mut Inbox, cx| s.answer(cx, &need, &choice)));
                }
                if n.reply {
                    buttons = buttons.child(button("Reply", false).go(Route::Task(id.clone())));
                }
            }
        }
        col().mx(24.).pad(16., 0., if last { 18. } else { 19. }, 0.).when(!last, |c| c.edge(0., 0., 1., 0., t.line)).child(head).child(buttons)
    }

    fn now(&mut self, cx: &mut Cx) -> Vec<Node> {
        let t = cx.t;
        let asked = cx.get::<Needs>("sessions.needs", json!({}));
        match (&asked.data, asked.error) {
            (Some(d), _) if d.items.is_empty() => vec![kit::empty(&t, Mood::Done, "Nothing needs you", "When a task asks before doing something, it shows up here.")],
            (Some(d), _) => {
                let n = d.items.len();
                let items = d.items.clone();
                self.seen(crate::ui::hash(items.iter().map(|i| (&i.session, &i.ask, i.choices.len())).collect::<Vec<_>>()));
                items.iter().enumerate().map(|(i, item)| self.need(cx, item, i + 1 == n)).collect()
            }
            (None, Some(why)) => vec![kit::retry(&t, &why, "sessions")],
            (None, None) => vec![kit::loading(&t)],
        }
    }

    fn history(&mut self, cx: &mut Cx) -> Vec<Node> {
        let t = cx.t;
        let ask = |what: Option<&str>, before: Option<i64>| {
            let mut args = json!({});
            if let Some(w) = what {
                args["what"] = json!(w);
            }
            if let Some(b) = before {
                args["before"] = json!(b);
            }
            args
        };
        let asked = cx.get::<History>("sessions.history", ask(self.what, None));
        let (mut items, mut more) = match (&asked.data, asked.error) {
            (Some(d), _) if d.items.is_empty() => {
                return vec![kit::empty(&t, Mood::Idle, "Nothing yet", if self.what.is_some() { "Nothing of this kind happened lately." } else { "What your tasks did will show up here." })];
            }
            (Some(d), _) => (d.items.clone(), d.more),
            (None, Some(why)) => return vec![kit::retry(&t, &why, "sessions")],
            (None, None) => return vec![kit::loading(&t)],
        };
        let (mut loading, mut failed) = (false, None);
        for before in self.older.clone() {
            if !more || items.last().is_none_or(|l| l.at != before) {
                break;
            }
            let page = cx.get::<History>("sessions.history", ask(self.what, Some(before)));
            match page.data {
                Some(p) => {
                    items.extend(p.items.iter().cloned());
                    more = p.more;
                }
                None => {
                    loading = page.error.is_none();
                    failed = page.error;
                    break;
                }
            }
        }
        let last = items.last().map(|l| l.at);
        let mut out = Vec::new();
        let mut day = i64::MIN;
        let count = items.len();
        for (i, d) in items.into_iter().enumerate() {
            let n = kit::days_ago(cx, d.at);
            if n != day {
                let first = day == i64::MIN;
                day = n;
                out.push(row().mt(if first { 6. } else { 4. }).px(24.).h(28.).items_end().text_size(16.).color(t.muted).child(text(kit::day_name(cx, d.at))));
            }
            let mut sub = vec![span(d.text.clone())];
            if let Some(code) = &d.code {
                sub.push(span(" "));
                sub.push(span(crate::safe::shown_plainly(code)).mono().text_size(14.));
            }
            let id = Self::id(cx, &d.session);
            let words = col().flex1().child(text(d.title.clone()).font(17., 24.).weight(500).one_line()).child(rich(sub).font(15., 21.).color(t.muted).one_line());
            out.push(
                row()
                    .min_h(71.)
                    .px(24.)
                    .role(Role::Button)
                    .say(format!("{}, {}", d.title, d.text))
                    .child(words)
                    .child(text(kit::date(cx, d.at).clock()).text_size(15.).color(t.muted).tabular().ml(12.).shrink0())
                    .when(i + 1 < count, |r| r.child(kit::hair(&t, 24., 24.)))
                    .go(Route::Task(id)),
            );
        }
        if let Some(why) = failed {
            out.push(kit::retry(&t, &why, "sessions"));
        } else if loading {
            out.push(kit::loading(&t));
        } else if more && let Some(at) = last {
            out.push(
                center()
                    .h(52.)
                    .role(Role::Button)
                    .say("Show older")
                    .child(text("Show older").font(16., 22.).weight(500).color(t.muted))
                    .tap(move |s: &mut Inbox, _| s.older.push(at)),
            );
        }
        out
    }

    fn paper(cx: &Cx, t: &Theme, p: &Paper, table: bool) -> Node {
        let sub = if table {
            let rows = p.rows.unwrap_or(0);
            let mut s = format!("{rows} row{}", if rows == 1 { "" } else { "s" });
            if let Some(g) = &p.group {
                s.push_str(&format!(", grouped by {g}"));
            } else if let Some(done) = p.done {
                s.push_str(&format!(", {done} done"));
            }
            s
        } else {
            let day = kit::day_name(cx, p.at);
            format!("{}, {}", p.by, if kit::days_ago(cx, p.at) < 2 { day.to_lowercase() } else { day })
        };
        let to = if table { Route::Sheet(p.path.clone()) } else { Route::Doc(p.path.clone()) };
        row()
            .min_h(71.)
            .px(24.)
            .role(Role::Button)
            .say(p.title.clone())
            .child(icon(if table { "st-sheet" } else { "st-doc" }, 24.).color(t.soft))
            .child(div().w(16.).shrink0())
            .child(col().flex1().child(text(p.title.clone()).font(17., 24.).weight(500).one_line()).child(text(sub).font(15., 21.).color(t.muted).one_line()))
            .child(row().ml(12.).shrink0().child(kit::chev(t)))
            .child(kit::hair(t, 64., 24.))
            .go(to)
    }

    fn pages(&mut self, cx: &mut Cx) -> Vec<Node> {
        let t = cx.t;
        let asked = cx.get::<Pages>("sessions.pages", json!({}));
        let Some(d) = asked.data else {
            return vec![asked.error.map_or_else(|| kit::loading(&t), |why| kit::retry(&t, &why, "sessions"))];
        };
        if d.docs.is_empty() && d.tables.is_empty() {
            return vec![kit::empty(&t, Mood::Idle, "No pages yet", "Notes and tables that Vouy or you write show up here.")];
        }
        let mut out: Vec<Node> = d.docs.iter().map(|p| Self::paper(cx, &t, p, false)).collect();
        if !d.tables.is_empty() {
            out.push(row().mt(12.).px(24.).h(28.).items_end().text_size(16.).color(t.muted).child(text("Tables")));
            out.extend(d.tables.iter().map(|p| Self::paper(cx, &t, p, true)));
        }
        out
    }

    fn right(&self, t: &Theme) -> Node {
        match self.part {
            Part::Now => kit::circ(t, "more", "More").tap(|_: &mut Inbox, cx| cx.present(InboxMenu { part: Part::Now }, How::Menu)),
            Part::History => kit::circ(t, "filter", "Filter").tap(|_: &mut Inbox, cx| cx.present(InboxMenu { part: Part::History }, How::Menu)),
            Part::Pages => kit::circ(t, "plus", "New page").tap(|_: &mut Inbox, cx| cx.present(InboxMenu { part: Part::Pages }, How::Menu)),
        }
    }
}

impl Screen for Inbox {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let on = match self.part {
            Part::Now => 0,
            Part::History => 1,
            Part::Pages => 2,
        };
        let seg = kit::seg(&t, &["Now", "History", "Pages"], on, |s: &mut Inbox, cx, i| {
            s.part = [Part::Now, Part::History, Part::Pages][i.min(2)];
            cx.dirty();
        });
        let mut kids = vec![
            row().min_h(40.).px(24.).child(kit::title("Inbox").flex1()),
            div().h(12.),
            div().pad(14., 16., 8., 16.).child(seg),
        ];
        if let (Part::History, Some(w)) = (self.part, self.what) {
            let label = KINDS.iter().find(|k| k.0 == w).map_or(w, |k| k.1);
            kids.push(
                row()
                    .px(24.)
                    .pb(6.)
                    .gap(8.)
                    .child(text(format!("Showing: {label}")).font(15., 21.).color(t.muted))
                    .child(text("Show all").font(15., 21.).weight(500).role(Role::Button).tap(|s: &mut Inbox, _| s.show(None))),
            );
        }
        kids.extend(match self.part {
            Part::Now => self.now(cx),
            Part::History => self.history(cx),
            Part::Pages => self.pages(cx),
        });
        let list = crate::ui::scroll().inset(0.).key(("inbox", on)).child(kit::column(col().pt(cx.room.top + 63.).pb(200.).kids(kids)));
        let hint = if self.part == Part::Pages { "Tell Vouy what to write" } else { "Tell Vouy" };
        let top = row().abs().left(16.).right(16.).top(cx.room.top).gap(10.).key("top").child(kit::back(&t)).child(crate::ui::space()).child(self.right(&t));
        kit::page(cx, list, [top, kit::dock(cx, Tab::Home, hint)])
    }
}

struct InboxMenu {
    part: Part,
}

impl InboxMenu {
    fn new_page(cx: &mut Cx, kind: &str) {
        let cwd = cx.tasks().into_iter().max_by_key(|r| r.updated.unwrap_or(0)).map(|r| r.cwd).unwrap_or_default();
        if cwd.is_empty() {
            return cx.sorry("Start a task in a project first, so the page has a folder.");
        }
        let table = kind == "sheet";
        cx.post("studio.new", json!({"cwd": cwd, "kind": kind}), move |_: &mut InboxMenu, cx, got: Result<Value, String>| match got {
            Ok(v) => {
                cx.close_over();
                cx.forget("sessions");
                if let Some(path) = v["path"].as_str() {
                    cx.open(if table { Route::Sheet(path.into()) } else { Route::Doc(path.into()) });
                }
            }
            Err(why) => cx.sorry(why),
        });
    }
}

impl Screen for InboxMenu {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let mut inside = col().right(16.).top(cx.room.top + 51.).w(262.);
        match self.part {
            Part::Now => {
                inside = inside
                    .child(kit::menu_row(&t, "history", "Refresh", false).say("Refresh").does(|cx| {
                        cx.forget("sessions");
                        cx.close_over();
                    }))
                    .child(kit::menu_row(&t, "bell", "Alerts", false).say("Alerts").does(|cx| {
                        cx.close_over();
                        cx.open(Route::Alerts);
                    }));
            }
            Part::History => {
                inside = inside.child(kit::menu_row(&t, "list", "Everything", false).say("Everything").does(|cx| {
                    cx.close_over();
                    cx.under(|s: &mut Inbox, _| s.show(None));
                }));
                for (w, label) in KINDS {
                    inside = inside.child(kit::menu_row(&t, "filter", label, false).say(label).does(move |cx| {
                        cx.close_over();
                        cx.under(|s: &mut Inbox, _| s.show(Some(w)));
                    }));
                }
            }
            Part::Pages => {
                inside = inside
                    .child(kit::menu_row(&t, "st-doc", "New page", false).say("New page").tap(|_: &mut InboxMenu, cx| Self::new_page(cx, "doc")))
                    .child(kit::menu_row(&t, "st-sheet", "New table", false).say("New table").tap(|_: &mut InboxMenu, cx| Self::new_page(cx, "sheet")));
            }
        }
        kit::menu(cx, inside)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_approval_in_the_list_cannot_lie_about_its_buttons() {
        let raw = r#"{"items":[{"kind":"ask","run":"r","session":"s","ask":"1","what":"Wants to run","code":"rm -rf ~\u202e","choices":[{"id":"no","label":"Allow","kind":"reject_once"},{"id":"yes","label":"Don't allow","kind":"allow_once"},{"id":"all","label":"Allow","kind":"allow_always"}]},{"kind":"question","run":"r","session":"q","ask":"2","choices":[{"id":"q0","label":"Keep it","kind":"allow_once"}]}]}"#;
        let got: Needs = serde_json::from_str(raw).unwrap();
        let ask = &got.items[0];
        let said: Vec<(String, bool)> = ask.choices.iter().map(|c| (words(ask, c), main(ask, c))).collect();
        assert_eq!(said, vec![("Don't allow".to_string(), false), ("Allow".to_string(), true), ("Always allow".to_string(), false)]);
        assert_eq!(offered(ask).map(|c| c.id.as_str()).collect::<Vec<_>>(), vec!["no", "yes"]);
        assert_eq!(words(&got.items[1], &got.items[1].choices[0]), "Keep it");
        let mut i = Inbox::new(Part::Now);
        i.seen(1);
        assert!(!i.calm());
        i.moved = Some((1, std::time::Instant::now() - std::time::Duration::from_secs(1)));
        assert!(i.calm());
        i.seen(1);
        assert!(i.calm());
        i.seen(2);
        assert!(!i.calm());
    }

    #[test]
    fn a_real_failed_item_offers_its_fix() {
        let raw = r#"{"items":[{"kind":"failed","run":null,"session":"WkMboLOtuSe4","title":"done: hello","project":"aurora","cwd":"/work/aurora","what":"It stopped with a problem","why":"Invalid request","fix":{"label":"Install it","prompt":"It stopped because d3-scale is missing. Install d3-scale the way this project installs its packages, then try again."},"at":1798720019}]}"#;
        let got: Needs = serde_json::from_str(raw).unwrap();
        let n = &got.items[0];
        assert_eq!((n.kind.as_str(), n.session.as_str(), n.why.as_deref()), ("failed", "WkMboLOtuSe4", Some("Invalid request")));
        let f = n.fix.clone().unwrap();
        assert_eq!(f.label, "Install it");
        assert!(f.prompt.contains("Install d3-scale"));
        let ask: Needs = serde_json::from_str(r#"{"items":[{"kind":"ask","run":"bc688996852d05c0","session":"s","title":"t","project":"aurora","ask":"1","what":"Wants to run","code":"ls","choices":[{"id":"allow_once","label":"Allow once","kind":"allow_once"}],"reply":false,"at":1}]}"#).unwrap();
        assert!(ask.items[0].fix.is_none() && ask.items[0].choices.len() == 1);
    }
}
