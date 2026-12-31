use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::app::{App, Cx, Route, Screen, Theme};
use crate::core::TaskState;
use crate::kit::{self, Tab};
use crate::ui::{Color, Mood, Node, Role, black, center, col, div, hash, icon, one, row, stack, text, white};

pub static LISTEN: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Tide {
    pub id: String,
    pub name: String,
    pub prompt: String,
    pub repeat: String,
    pub at: String,
    pub days: Vec<u8>,
    pub every: i64,
    pub when: String,
    pub on: bool,
    pub running: bool,
    pub next: Option<i64>,
    pub project: Option<String>,
    pub access: String,
    pub allowed: String,
    pub model: Option<String>,
    pub notify: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Run {
    pub tide: String,
    pub name: String,
    pub state: String,
    pub started: i64,
    pub ended: Option<i64>,
    pub seconds: Option<i64>,
    pub session: Option<String>,
    pub by: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct List {
    pub tides: Vec<Tide>,
    pub runs: Vec<Run>,
    pub zone: i64,
    pub runner: String,
    pub cut: bool,
}

pub fn took(seconds: i64) -> String {
    match seconds {
        ..=0 => "took a moment".into(),
        1 => "took 1 second".into(),
        2..=89 => format!("took {seconds} seconds"),
        90..=5399 => format!("took {} minutes", (seconds + 30) / 60),
        _ => format!("took {} hours", (seconds + 1800) / 3600),
    }
}

pub fn run_words(cx: &App, r: &Run) -> String {
    match r.state.as_str() {
        "running" => "Running now".into(),
        "failed" => r.error.clone().unwrap_or_else(|| "Failed".into()),
        _ => {
            let at = format!("{} at {}", kit::day_name(cx, r.started), kit::date(cx, r.started).clock());
            match r.seconds {
                Some(s) => format!("{at}, {}", took(s)),
                None => at,
            }
        }
    }
}

pub fn row_line(t: &Theme, title: &str, sub: &str, right: Option<Node>, last: bool) -> Node {
    let mut l = kit::line(title, sub).wide().strong();
    if let Some(r) = right {
        l = l.right(r);
    }
    div().child(l.node(t)).when(!last, |n| n.child(kit::hair(t, 24., 24.)))
}

pub fn label(t: &Theme, words: &str) -> Node {
    row().mt(14.).px(24.).h(28.).items_end().font(16., 24.).color(t.muted).child(text(words.to_string()))
}

pub fn pill(t: &Theme, hint: &str, add: impl FnOnce(Node) -> Node, words: impl FnOnce(Node) -> Node, mic: impl FnOnce(Node) -> Node) -> Node {
    let left = add(center().wh(44., 46.).say("Add").role(Role::Button).child(icon("plus", 25.)));
    let hint = words(text(hint.to_string()).font(17., 24.).color(t.soft).text_center().one_line().flex1().role(Role::Button));
    let right = mic(center().wh(44., 46.).say("Dictate").role(Role::Button).color(t.text).child(icon("mic", 23.)));
    kit::tinted(row().h(48.).px(4.), t, kit::pill_tint(t), 10., 24.).child(left).child(hint).child(right)
}

pub fn well(t: &Theme) -> Color {
    if t.dark { black(0.34) } else { black(0.05) }
}

pub fn glow(t: &Theme) -> Color {
    if t.dark { white(0.10) } else { black(0.06) }
}

pub struct Tides;

impl Tides {
    fn rows(cx: &mut Cx, list: &List) -> Vec<Node> {
        let t = cx.t;
        let mut kids = Vec::new();
        let n = list.tides.len();
        let lines = list.tides.iter().enumerate().map(|(i, tide)| {
            let (id, on, name, when, last) = (tide.id.clone(), tide.on, tide.name.clone(), tide.when.clone(), i + 1 == n);
            let rev = hash((&id, on, &name, &when, last, format!("{t:?}")));
            one(id.clone(), rev, move || {
                let key = id.clone();
                let toggle = kit::tog(&t, on).say(format!("Run {name} on its schedule")).switched(move |_: &mut Tides, cx, now| {
                    let args = json!({"tide": key, "on": now});
                    let key = key.clone();
                    cx.guess("tides.list", &json!({}), |v| {
                        for x in v["tides"].as_array_mut().into_iter().flatten().filter(|x| x["id"] == key.as_str()) {
                            x["on"] = json!(now);
                        }
                    });
                    cx.save("tides.set", args);
                });
                row_line(&t, &name, &when, Some(toggle), last).key(&id).go(Route::Tide(Some(id.clone())))
            })
        });
        kids.push(stack(0., lines.collect::<Vec<_>>()));
        if !list.runs.is_empty() {
            kids.push(label(&t, "Last runs"));
            let runs: Vec<&Run> = list.runs.iter().take(6).collect();
            let m = runs.len();
            for (i, r) in runs.into_iter().enumerate() {
                let mood = match r.state.as_str() {
                    "running" => Mood::Work,
                    "failed" => Mood::Fail,
                    _ => Mood::Done,
                };
                let sub = run_words(cx, r);
                let to = open_run(cx, r);
                let n = row_line(&t, &r.name, &sub, Some(kit::face(&t, mood, 28.)), i + 1 == m).key(("run", &r.tide, r.started));
                kids.push(match to {
                    Some(route) => n.go(route),
                    None => n,
                });
            }
        }
        kids
    }
}

pub fn open_run(cx: &mut Cx, r: &Run) -> Option<Route> {
    let server = cx.here();
    if let Some(s) = &r.session {
        return Some(Route::Task(if s.contains('/') { s.clone() } else { format!("{server}/{s}") }));
    }
    let found = cx.tasks().into_iter().find(|t| t.title == r.name && t.state == TaskState::Working && t.more.from.as_deref() == Some("tide"));
    found.map(|t| Route::Task(t.id))
}

impl Screen for Tides {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got = cx.get::<List>("tides.list", json!({}));
        let mut kids = Vec::new();
        let mut intro = "Tasks that run on a schedule, even when your phone is off.".to_string();
        match (&got.data, &got.error) {
            (Some(list), _) => {
                if list.runner == "desktop" {
                    intro.push_str(" The desktop app on this computer runs them now.");
                }
                if list.tides.iter().any(|x| x.running) || list.runs.iter().any(|r| r.state == "running") {
                    cx.again(5000);
                }
                if cx.zone() != list.zone {
                    intro.push_str(" Times are on your server's clock.");
                }
                kids.push(text(intro).font(16., 23.).color(t.muted).pad(12., 24., 16., 24.));
                if list.tides.is_empty() {
                    kids.push(kit::empty(&t, Mood::Idle, "No Tides yet", "Tell Vouy what to do and when, like every weekday at 9 check the open pull requests."));
                } else {
                    let list = list.clone();
                    kids.extend(Self::rows(cx, &list));
                }
            }
            (None, Some(why)) => {
                kids.push(kit::failed(&t, why));
                kids.push(row().middle().mt(16.).child(kit::cap(&t, "Try again", false).does(|cx| cx.forget("tides"))));
            }
            (None, None) => {
                kids.push(text(intro).font(16., 23.).color(t.muted).pad(12., 24., 16., 24.));
                kids.push(kit::loading(&t));
            }
        }
        let list = kit::list(cx, "Tides", 200., [col().kids(kids)]);
        let add = kit::circ(&t, "plus", "New Tide").go(Route::Tide(None));
        let pill = composer(&t, "Tell Vouy what to do and when");
        let foot = kit::foot(cx, "blue", div().child(crate::screens::call_bar(cx).unwrap_or(pill)).child(kit::tab_row(&t, Tab::More)));
        kit::page(cx, list, [kit::top(cx, kit::back(&t), "", "", Some(add)), foot])
    }
}

fn composer(t: &Theme, hint: &str) -> Node {
    pill(
        t,
        hint,
        |n| n.go(Route::Tide(None)),
        |n| n.go(Route::Tide(None)),
        |n| {
            n.does(|cx| {
                LISTEN.store(true, Ordering::Release);
                cx.open(Route::Tide(None));
            })
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_length_in_words() {
        assert_eq!(took(41), "took 41 seconds");
        assert_eq!(took(1), "took 1 second");
        assert_eq!(took(150), "took 3 minutes");
        assert_eq!(took(7200), "took 2 hours");
    }

    #[test]
    fn rows_read_an_older_server() {
        let l: List = serde_json::from_value(json!({"tides": [{"id": "t", "name": "x"}]})).unwrap_or_default();
        assert_eq!(l.tides[0].next, None);
        assert!(l.runs.is_empty());
    }
}
