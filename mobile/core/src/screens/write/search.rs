use serde::{Deserialize, Serialize};
use serde_json::json;

use super::compose::Found;
use crate::app::{Cx, Part, Route, Screen, Theme};
use crate::kit;
use crate::ui::{Color, Keys, Mood, Node, Return, Span, col, div, hash, icon, input, later, rich, row, scroll, span, text};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Recent {
    pub words: Vec<String>,
}

impl Part for Recent {
    const NAME: &'static str = "recent-searches";
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct TaskHit {
    pub session: String,
    pub title: String,
    pub project: String,
    pub updated: i64,
    pub state: String,
    pub archived: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct SaidHit {
    pub session: String,
    pub title: String,
    pub project: String,
    pub snippet: String,
    pub at: i64,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Hits {
    pub tasks: Vec<TaskHit>,
    pub messages: Vec<SaidHit>,
    pub cut: bool,
}

pub const KEY: &str = "search";

pub fn in_task(task: &str) -> String {
    format!("find:{task}")
}

#[derive(Default)]
pub struct Search {
    asked: Option<String>,
    pending: String,
    task: Option<String>,
    pages: u8,
    loading: bool,
}

pub fn snippet(words: &str, q: &str) -> Option<String> {
    let flat = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let low = flat.to_lowercase();
    let at = low.find(&q.trim().to_lowercase())?;
    let at = if low.len() == flat.len() { at } else { 0 };
    let mut from = at.saturating_sub(40);
    while !flat.is_char_boundary(from) {
        from -= 1;
    }
    let cut: String = flat[from..].chars().take(160).collect();
    Some(if from > 0 { format!("…{}", cut.trim_start()) } else { cut })
}

pub fn marked(words: &str, q: &str, hit: Color) -> Vec<Span> {
    let q = q.trim();
    if q.is_empty() {
        return vec![span(words)];
    }
    let low = words.to_lowercase();
    let needle = q.to_lowercase();
    if low.len() != words.len() {
        return vec![span(words)];
    }
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = low[from..].find(&needle) {
        let at = from + i;
        let end = at + needle.len();
        if !words.is_char_boundary(at) || !words.is_char_boundary(end) {
            break;
        }
        if at > from {
            out.push(span(&words[from..at]));
        }
        out.push(span(&words[at..end]).color(hit));
        from = end;
    }
    if from < words.len() {
        out.push(span(&words[from..]));
    }
    out
}

pub fn long_ago(now: i64, then: i64) -> String {
    let s = (now - then).max(0);
    let n = |v: i64, one: &str| format!("{v} {one}{} ago", if v == 1 { "" } else { "s" });
    match s {
        0..60 => "just now".into(),
        60..3600 => n(s / 60, "minute"),
        3600..86_400 => n(s / 3600, "hour"),
        86_400..604_800 => n(s / 86_400, "day"),
        604_800..2_592_000 => n(s / 604_800, "week"),
        _ => n(s / 2_592_000, "month"),
    }
}

fn mood_of(state: &str) -> Mood {
    match state {
        "working" => Mood::Work,
        "waiting" => Mood::Need,
        "failed" => Mood::Fail,
        _ => Mood::Done,
    }
}

fn label(t: &Theme, words: &str, first: bool) -> Node {
    row().items_end().h(28.).px(24.).when(!first, |n| n.mt(12.)).text_size(16.).color(t.muted).child(text(words))
}

fn hit_row(t: &Theme, title: Vec<Span>, sub: &str, right: Option<Node>, line: bool) -> Node {
    let words = col()
        .flex1()
        .child(rich(title).font(17., 24.).weight(500).color(t.text).one_line())
        .child(text(sub).font(15., 21.).color(t.muted).one_line());
    row().min_h(71.).px(24.).child(words).kids(right.map(|r| row().ml(12.).shrink0().child(r))).when(line, |n| n.child(kit::hair(t, 24., 24.)))
}

impl Search {
    pub fn in_task(task: &str) -> Self {
        Self { task: Some(task.to_string()), ..Default::default() }
    }

    fn task_results(&mut self, cx: &mut Cx, task_id: &str, q: &str) -> Vec<Node> {
        let t = cx.t;
        let Some(task) = cx.task(task_id) else { return vec![kit::failed(&t, "This task isn't here any more.")] };
        let v = task.view(0);
        if v.older && !self.loading && self.pages < 20 {
            self.loading = true;
            self.pages += 1;
            cx.wait(task.load_older(), |s: &mut Search, cx, got| {
                s.loading = false;
                if let Err(e) = got {
                    s.pages = u8::MAX;
                    cx.sorry(e.to_string());
                }
            });
        }
        let mut hits = Vec::new();
        for id in &v.order {
            let Some(r) = v.changed.iter().find(|r| r.id == *id) else { continue };
            let (who, words) = match &r.kind {
                crate::view::RowKind::User { text, .. } if !text.trim().is_empty() => ("You", text),
                _ if q.is_empty() => continue,
                crate::view::RowKind::Answer { text, .. } => ("Vouy", text),
                _ => continue,
            };
            if let Some(cut) = snippet(words, q) {
                hits.push((r.id, who, cut));
            }
        }
        if hits.is_empty() {
            let none = if q.is_empty() { ("Search this task", "What you and Vouy wrote here.") } else { ("Nothing found", "Try other words.") };
            return vec![if self.loading { kit::loading(&t) } else { kit::empty(&t, Mood::Idle, none.0, none.1) }];
        }
        let old = hits.len().saturating_sub(200);
        hits.drain(..old);
        let mut kids = vec![label(&t, if q.is_empty() { "What you wrote" } else { "Messages" }, true)];
        for (i, (id, who, cut)) in hits.into_iter().enumerate().rev() {
            let (to, q2, line) = (task_id.to_string(), q.to_string(), i > 0);
            let rev = hash((&cut, who, q, line, t.dark));
            kids.push(later(format!("f{id}"), rev, move || {
                let (to, q2) = (to.clone(), q2.clone());
                hit_row(&t, marked(&cut, &q2, t.info), who, None, line).does(move |cx| {
                    cx.back();
                    cx.open(Route::Steps(to.clone(), id));
                })
            }));
        }
        kids
    }

    fn remember(cx: &mut Cx, q: &str) {
        let q = q.trim().to_string();
        if q.chars().count() < 2 {
            return;
        }
        cx.parts.set::<Recent>(|r| {
            r.words.retain(|w| !w.eq_ignore_ascii_case(&q));
            r.words.insert(0, q.clone());
            r.words.truncate(8);
        });
    }

    fn results(cx: &mut Cx, q: &str) -> Vec<Node> {
        let t = cx.t;
        let q = q.trim().to_string();
        let server = cx.here();
        let got = cx.get::<Hits>("sessions.search", json!({"q": q}));
        let files = cx.get::<Found>("files.find", json!({"q": q, "text": false}));
        let now = cx.now();
        let mut kids = Vec::new();
        if let Some(h) = &got.data {
            let tasks: Vec<&TaskHit> = h.tasks.iter().filter(|x| !x.archived).collect();
            if !tasks.is_empty() {
                kids.push(label(&t, "Tasks", kids.is_empty()));
            }
            let n = tasks.len();
            for (i, x) in tasks.into_iter().enumerate() {
                let sub = format!("{}, {}", x.project, long_ago(now, x.updated));
                let (to, q2, title, state, line) = (format!("{server}/{}", x.session), q.clone(), x.title.clone(), x.state.clone(), i + 1 < n);
                let rev = hash((&title, &sub, &state, &q, line, t.dark));
                kids.push(later(&x.session, rev, move || {
                    let face = kit::face(&t, mood_of(&state), 28.);
                    let (to, q2) = (to.clone(), q2.clone());
                    hit_row(&t, marked(&title, &q2, t.info), &sub, Some(face), line).does(move |cx| {
                        Search::remember(cx, &q2);
                        cx.open(Route::Task(to.clone()));
                    })
                }));
            }
            if !h.messages.is_empty() {
                kids.push(label(&t, "Messages", kids.is_empty()));
            }
            let n = h.messages.len();
            for (i, m) in h.messages.iter().enumerate() {
                let (to, q2, snippet, title, line) = (format!("{server}/{}", m.session), q.clone(), m.snippet.clone(), m.title.clone(), i + 1 < n);
                let rev = hash((&snippet, &title, &q, line, t.dark));
                kids.push(later(format!("m{}-{}-{i}", m.session, m.at), rev, move || {
                    let (to, q2) = (to.clone(), q2.clone());
                    hit_row(&t, marked(&snippet, &q2, t.info), &title, None, line).does(move |cx| {
                        Search::remember(cx, &q2);
                        cx.open(Route::Task(to.clone()));
                    })
                }));
            }
        }
        if let Some(f) = &files.data
            && !f.names.is_empty()
        {
            kids.push(label(&t, "Files", kids.is_empty()));
            let n = f.names.len();
            for (i, x) in f.names.iter().enumerate() {
                let (srv, path, q2, name, place, line) = (server.clone(), x.path.clone(), q.clone(), x.name.clone(), x.place.clone(), i + 1 < n);
                let rev = hash((&name, &place, &q, line, t.dark));
                kids.push(later(&x.path, rev, move || {
                    let (srv, path, q2) = (srv.clone(), path.clone(), q2.clone());
                    hit_row(&t, marked(&name, &q2, t.info), &place, None, line).does(move |cx| {
                        Search::remember(cx, &q2);
                        cx.open(Route::File(srv.clone(), path.clone()));
                    })
                }));
            }
        }
        if got.data.as_ref().is_some_and(|h| h.cut) || files.data.as_ref().is_some_and(|f| f.cut) {
            kids.push(kit::note(&t, "Showing the first matches. Add words to narrow it down.").px(24.).mt(12.));
        }
        let missed: Vec<String> = [got.error.clone().filter(|_| got.data.is_none()), files.error.clone().filter(|_| files.data.is_none())].into_iter().flatten().collect();
        if kids.is_empty() {
            let waiting = (got.busy && got.data.is_none()) || (files.busy && files.data.is_none());
            kids.push(match (waiting, missed.first()) {
                (busy, Some(why)) if !busy || why == crate::app::SLOW_WORDS => super::place::oops(cx, why, "sessions"),
                (true, _) => kit::loading(&t),
                _ => kit::empty(&t, Mood::Idle, "Nothing found", "Try other words."),
            });
        } else if let Some(why) = missed.first() {
            kids.push(kit::note(&t, why.clone()).px(24.).mt(12.));
        }
        kids
    }

    fn recent(cx: &mut Cx) -> Vec<Node> {
        let t = cx.t;
        let words = cx.parts.get::<Recent>().words.clone();
        if words.is_empty() {
            return vec![kit::empty(&t, Mood::Idle, "Search everything", "Tasks, messages and files.")];
        }
        let mut kids = vec![row().between().items_end().h(28.).px(24.).text_size(16.).color(t.muted).child(text("Recent")).child(
            text("Clear").color(t.info).does(|cx| cx.parts.set::<Recent>(|r| r.words.clear())),
        )];
        let n = words.len();
        for (i, w) in words.into_iter().enumerate() {
            let q = w.clone();
            kids.push(
                row()
                    .gap(14.)
                    .h(52.)
                    .px(24.)
                    .key(&w)
                    .child(icon("history", 20.).color(t.muted))
                    .child(text(w).font(17., 24.).one_line().flex1())
                    .when(i + 1 < n, |r| r.child(kit::hair(&t, 58., 24.)))
                    .does(move |cx| cx.draft(KEY).text = q.clone()),
            );
        }
        kids
    }
}

impl Screen for Search {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let key = self.task.as_deref().map_or_else(|| KEY.to_string(), in_task);
        let q = cx.draft(&key).text.clone();
        let asked = self.asked.get_or_insert_with(|| q.clone()).clone();
        if kit::ask_later(&q, &asked, &mut self.pending) {
            let (want, k) = (q.clone(), key.clone());
            cx.after(200, move |s: &mut Search, cx| {
                if cx.draft(&k).text == want {
                    s.asked = Some(want);
                }
            });
        }
        let ready = q.trim().chars().count() >= 2 && asked.trim().chars().count() >= 2;
        let kids = match self.task.clone() {
            Some(task) if ready => self.task_results(cx, &task, &asked),
            Some(task) => self.task_results(cx, &task, ""),
            None if ready => Self::results(cx, &asked),
            None => Self::recent(cx),
        };
        let (k1, k2) = (key.clone(), key.clone());
        let bottom = if cx.keyboard > 0. { cx.keyboard + 10. } else { (cx.room.bottom - 9.).max(14.) };
        let kb = cx.keyboard.max(0.);
        let list = scroll().abs().left(0.).right(0.).top(0.).bottom(kb).key("list").child(kit::column(col().pt(cx.room.top + 19.).pb(bottom - kb + 70.).kids(kids)));
        let strip = |n: Node| n.abs().left(0.).right(0.).top(0.).h(cx.room.top + 13.);
        let fade = div()
            .abs()
            .left(0.)
            .right(0.)
            .top(0.)
            .child(strip(div()).blur(5.).fade(180., &[(0., 1.), (0.6, 1.), (1., 0.)]))
            .child(strip(div()).gradient(180., &[(0., t.bg.alpha(0.92)), (0.52, t.bg.alpha(0.72)), (1., t.bg.alpha(0.))]));
        let field = input(q.clone(), "Search")
            .flex1()
            .text_size(17.)
            .leading(24.)
            .hint_color(t.muted)
            .spec(|s| s.tint = Some(t.info))
            .keys(Keys::Search, Return::Search)
            .focus_now(true)
            .key("q")
            .typed(move |_: &mut Search, cx, words| cx.draft(&k1).text = words.to_string())
            .submit(move |s: &mut Search, cx| {
                let q = cx.draft(&k2).text.clone();
                if s.task.is_none() {
                    Search::remember(cx, &q);
                }
                cx.blur();
            });
        let pill = kit::glass(row().flex1().h(48.).px(16.).gap(12.).color(t.text), &t, 24.).child(icon("search", 20.)).child(field);
        let shut = kit::glass(crate::ui::center().size(48.).shrink0().color(t.text).say("Close search"), &t, 24.).child(icon("close", 22.)).does(|cx| cx.back());
        let bar = row().abs().left(16. + kit::read_side(cx)).right(16. + kit::read_side(cx)).bottom(bottom).gap(10.).key("bar").child(pill).child(shut);
        div().bg(t.bg).child(list).child(fade).child(bar)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::hex;

    #[test]
    fn marks_every_match_ignoring_case() {
        let got = marked("Slow Login on the login page", "login", hex(0x7aa2ff));
        let words: Vec<&str> = got.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(words, ["Slow ", "Login", " on the ", "login", " page"]);
    }

    #[test]
    fn marks_at_the_start() {
        let got = marked("login.rs", "login", hex(0x7aa2ff));
        let words: Vec<&str> = got.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(words, ["login", ".rs"]);
    }

    #[test]
    fn a_hit_shows_the_words_around_it() {
        assert_eq!(snippet("fix the\nlogin  page", "LOGIN").as_deref(), Some("fix the login page"));
        let long = format!("{} login here", "word ".repeat(30));
        let got = snippet(&long, "login").unwrap();
        assert!(got.starts_with('…') && got.contains("login here"), "{got}");
        assert_eq!(snippet("nothing", "login"), None);
        assert_eq!(snippet("İstanbul uçuşu", "").as_deref(), Some("İstanbul uçuşu"));
        assert_eq!(snippet("İstanbul uçuşu", "uçuş").as_deref(), Some("İstanbul uçuşu"));
    }

    #[test]
    fn times_read_as_words() {
        assert_eq!(long_ago(10_000, 10_000 - 1500), "25 minutes ago");
        assert_eq!(long_ago(1_000_000, 1_000_000 - 3 * 86_400 - 4000), "3 days ago");
        assert_eq!(long_ago(100, 100), "just now");
        assert_eq!(long_ago(10_000, 10_000 - 3600), "1 hour ago");
    }
}
