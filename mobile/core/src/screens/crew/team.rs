use serde::Deserialize;
use serde_json::{Value, json};

use super::data::{Card, Crew, Leg, Mate, Relay};
use super::look::{self, face};
use super::say::{self, Bar, Say, Talks};
use crate::app::{Cx, How, Route, Screen};
use crate::kit::{self, Look};
use crate::ui::{Mood, Node, Phase, Role, act, center, col, div, icon, input, row, scroll, text};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub goal: String,
    pub people: Vec<String>,
    pub project: Option<String>,
    pub from: Option<String>,
}

impl Plan {
    pub fn with(id: &str) -> Self {
        Self { people: vec![id.to_string()], ..Self::default() }
    }

    pub fn from_card(c: &Card, msg: &str) -> Self {
        Self { goal: c.goal.clone(), people: c.people.iter().map(|p| p.id.clone()).collect(), project: c.project.clone(), from: Some(msg.into()) }
    }

    pub fn example() -> Self {
        Self {
            goal: "Bring the yearly toggle back, but start on monthly.".into(),
            people: vec!["crew:maker".into(), "crew:tester".into()],
            project: Some("site".into()),
            from: None,
        }
    }
}

pub fn moved(list: &mut Vec<String>, from: usize, by: i32) {
    if from >= list.len() {
        return;
    }
    let to = (from as i32 + by).clamp(0, list.len() as i32 - 1) as usize;
    let one = list.remove(from);
    list.insert(to, one);
}

pub fn leg_mood(state: &str) -> Option<Mood> {
    match state {
        "done" => Some(Mood::Done),
        "working" => Some(Mood::Work),
        "blocked" | "failed" => Some(Mood::Fail),
        "stopped" => Some(Mood::Idle),
        "unsure" => Some(Mood::Need),
        _ => None,
    }
}

pub struct TeamPage {
    id: String,
    say: Say,
}

impl TeamPage {
    pub fn new(id: &str) -> Self {
        Self { id: id.into(), say: Say::default() }
    }

    fn act(&mut self, cx: &mut Cx, op: &str) {
        let id = self.id.clone();
        cx.post(op, json!({"task": self.id}), move |_: &mut TeamPage, cx, got| match got {
            Ok(v) => cx.guess("crew.task", &json!({"task": id}), |old| *old = v),
            Err(why) => cx.sorry(why),
        });
    }
}

impl Talks for TeamPage {
    fn say(&mut self) -> &mut Say {
        &mut self.say
    }

    fn ask(&self) -> Option<(&'static str, Value)> {
        Some(("crew.task_tell", json!({"task": self.id})))
    }

    fn sent(&mut self, cx: &mut Cx, _got: Value) {
        cx.toast("Told the crew");
    }

    fn more(&mut self, cx: &mut Cx) {
        cx.present(TeamMore { id: self.id.clone() }, How::Sheet);
    }
}

fn leg_row(cx: &mut Cx, leg: &Leg, mates: &[Mate], last: bool) -> Node {
    let t = cx.t;
    let working = leg.state == "working";
    let waiting = matches!(leg.state.as_str(), "next" | "waiting");
    let person = super::data::Person { id: leg.id.clone(), name: leg.name.clone(), look: leg.look.clone() };
    let avatar = match mates.iter().find(|m| m.id == leg.id) {
        Some(m) => face(cx, &m.clone(), 50., working),
        None => look::person(cx, &person, mates, 50.),
    };
    let sub = if working { leg.doing.clone().unwrap_or_else(|| leg.said.clone()) } else { leg.said.clone() };
    let words = col()
        .flex1()
        .child(text(leg.name.clone()).font(17., 23.).weight(600).one_line())
        .child(text(sub).font(15., 21.).color(if working { t.info } else { t.muted }).one_line());
    let right = match leg_mood(&leg.state) {
        Some(mood) => kit::face(&t, mood, 28.),
        None => kit::tag(&t, if leg.state == "next" { "Next" } else { "" }, None),
    };
    let link = div().abs().left(48.).top(66.).w(2.).h(16.).round(1.).bg(t.fill2);
    let id = leg.id.clone();
    row()
        .gap(15.)
        .h(74.)
        .px(24.)
        .role(Role::Button)
        .when(!last, |n| n.child(link))
        .child(div().opacity(if waiting { 0.6 } else { 1. }).child(avatar))
        .child(words)
        .child(right)
        .go(Route::Chat(id))
}

impl Screen for TeamPage {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got = cx.get::<Relay>("crew.task", json!({"task": self.id}));
        let crew = cx.get::<Crew>("crew.list", json!({}));
        let mates: Vec<Mate> = crew.data.as_ref().map(|c| c.mates.clone()).unwrap_or_default();
        let relay = got.data.as_ref().map(|r| (**r).clone());
        let mut kids = Vec::new();
        match (&relay, &got.error) {
            (Some(r), _) => {
                let title = if r.title.is_empty() { r.goal.clone() } else { r.title.clone() };
                let mut about = r.goal.clone();
                if let Some(at) = r.started {
                    about = format!("{} Started {}.", about.trim_end(), kit::date(cx, at).clock());
                }
                let state = match r.state.as_str() {
                    "running" if r.pausing => Some("Pausing after this step.".to_string()),
                    "paused" => Some("Paused. The next teammate waits for you.".to_string()),
                    "stopped" if !r.reason.is_empty() => Some(r.reason.clone()),
                    "stopped" => Some("Stopped.".into()),
                    "done" => Some("Done.".into()),
                    _ => None,
                };
                kids.push(
                    col()
                        .px(24.)
                        .child(kit::title(title))
                        .child(text(about).font(16., 23.).color(t.muted).mt(23.))
                        .kids(state.map(|s| text(s).font(16., 23.).color(t.text).mt(6.))),
                );
                let n = r.people.len();
                let mut legs = col().mt(14.);
                for (i, leg) in r.people.iter().enumerate() {
                    legs = legs.child(leg_row(cx, leg, &mates, i + 1 == n).key(&leg.id));
                }
                kids.push(legs);
                if r.state == "running" || r.people.iter().any(|l| l.state == "working") {
                    cx.again(4000);
                }
            }
            (None, Some(why)) => {
                let why = why.clone();
                kids.push(kit::failed(&t, &why));
                kids.push(center().pt(16.).child(kit::cap(&t, "Try again", false).does(|cx| cx.forget("crew"))));
            }
            _ => kids.push(kit::loading(&t)),
        }
        let list = scroll().inset(0.).key("team").child(col().px(super::side(cx)).pt(cx.room.top + 69.).pb(220.).kids(kids));
        let running = relay.as_ref().is_some_and(|r| r.state == "running" && !r.pausing);
        let can_stop = relay.as_ref().is_some_and(|r| matches!(r.state.as_str(), "running" | "paused"));
        let pause = if running {
            kit::part("pause", "Pause").tap(|s: &mut TeamPage, cx| s.act(cx, "crew.task_pause"))
        } else {
            kit::part("play", "Go on").tap(|s: &mut TeamPage, cx| s.act(cx, "crew.task_start"))
        };
        let stop = center()
            .wh(45., 44.)
            .say("Stop")
            .role(Role::Button)
            .when(!can_stop, |n| n.opacity(0.4))
            .child(kit::stop_mark().bg(t.text))
            .tap(move |s: &mut TeamPage, cx| {
                if can_stop {
                    s.act(cx, "crew.task_stop");
                }
            });
        let more = kit::part("more", "More").tap(|s: &mut TeamPage, cx| s.more(cx));
        let tools = kit::clus(&t, [pause, stop, more]);
        let key = super::draft_key(cx, &format!("crew-task {}", self.id));
        self.say.settle(cx, &key);
        let bar = say::bar::<TeamPage>(cx, &self.say, Bar { key: &key, hint: "Tell the crew something", wave: "blue", stop: false });
        let top = kit::top(cx, kit::back(&t), "", "", Some(tools));
        kit::page(cx, list, [top, bar])
    }
}

struct TeamMore {
    id: String,
}

impl Screen for TeamMore {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let got = cx.get::<Relay>("crew.task", json!({"task": self.id}));
        let line = |name: &str, words: &str| row().gap(14.).h(52.).px(18.).role(Role::Button).child(icon(name, 21.)).child(text(words.to_string()).text_size(17.));
        let mut rows = Vec::new();
        if let Some(r) = &got.data {
            if let Some(session) = r.session.clone().filter(|_| r.state == "running") {
                let server = cx.here();
                rows.push(line("eyes", "Watch the step that runs").does(move |cx| cx.swap(Route::Task(format!("{server}/{session}")))));
            }
            if r.state == "stopped" {
                let id = self.id.clone();
                rows.push(line("play", "Go on").does(move |cx| {
                    let id = id.clone();
                    cx.post("crew.task_start", json!({"task": id}), |_: &mut TeamMore, cx, got| match got {
                        Ok(_) => {
                            cx.forget("crew");
                            cx.back();
                        }
                        Err(why) => cx.sorry(why),
                    });
                }));
            }
        }
        rows.push(line("crew", "Everyone chat").does(|cx| cx.swap(Route::Everyone)));
        rows.push(line("todo", "New crew task").does(|cx| cx.swap(Route::NewTeam)));
        kit::sheet(cx, "", None, rows)
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Project {
    name: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Projects {
    projects: Vec<Project>,
}

const MOST: usize = 8;

pub struct NewTeam {
    plan: Plan,
    busy: bool,
    drag: f32,
    held: Option<usize>,
}

impl NewTeam {
    pub fn new(plan: Plan) -> Self {
        Self { plan, busy: false, drag: 0., held: None }
    }

    fn add(&mut self, id: &str) {
        if self.plan.people.len() < MOST && !self.plan.people.iter().any(|p| p == id) {
            self.plan.people.push(id.to_string());
        }
    }

    fn start(&mut self, cx: &mut Cx, project: Option<String>) {
        let goal = self.plan.goal.trim().to_string();
        if self.plan.people.is_empty() {
            return cx.sorry("Pick who does it.");
        }
        if goal.is_empty() && self.plan.from.is_none() {
            return cx.sorry("Say what the crew should do.");
        }
        self.busy = true;
        let args = json!({"goal": goal, "title": "", "people": self.plan.people, "project": project, "from": self.plan.from});
        cx.post("crew.task_new", args, |s: &mut NewTeam, cx, got| {
            s.busy = false;
            match got {
                Ok(v) => {
                    let r: Relay = serde_json::from_value(v).unwrap_or_default();
                    cx.forget("crew");
                    cx.back();
                    if !r.id.is_empty() {
                        cx.open(Route::Team(r.id));
                    }
                }
                Err(why) => cx.sorry(why),
            }
        });
    }
}

impl Screen for NewTeam {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let crew = cx.get::<Crew>("crew.list", json!({}));
        let mates: Vec<Mate> = crew.data.as_ref().map(|c| c.mates.clone()).unwrap_or_default();
        let project = self.plan.project.clone().or_else(|| crew.data.as_ref().and_then(|c| c.project.clone()));
        let goal = input(self.plan.goal.clone(), "What should the crew do?")
            .multi(6)
            .font(17., 25.)
            .typed(|s: &mut NewTeam, _cx, w| s.plan.goal = w.into());
        let mut kids = vec![
            div().mx(18.).py(14.).px(18.).min_h(78.).round(14.).bg(t.veil(0.34)).child(goal),
            text("Who does it, in this order").font(16., 22.).color(t.muted).pad(20., 18., 4., 18.),
        ];
        let n = self.plan.people.len();
        for (i, id) in self.plan.people.clone().into_iter().enumerate() {
            let Some(m) = mates.iter().find(|m| m.id == id).cloned() else { continue };
            let avatar = face(cx, &m, 44., false);
            let shift = if self.held == Some(i) { self.drag } else { 0. };
            let grip = row()
                .mr(-4.)
                .size(44.)
                .middle()
                .say(format!("Move {}", m.name))
                .child(icon("grip", 20.).color(t.faint))
                .when(i > 0, |g| g.also("Move up", act(move |s: &mut NewTeam, _, _| moved(&mut s.plan.people, i, -1))))
                .when(i + 1 < n, |g| g.also("Move down", act(move |s: &mut NewTeam, _, _| moved(&mut s.plan.people, i, 1))))
                .drag(move |s: &mut NewTeam, _cx, d| match d.phase {
                    Phase::Start | Phase::Move => {
                        s.held = Some(i);
                        s.drag = d.dy;
                    }
                    Phase::End | Phase::Cancel => {
                        moved(&mut s.plan.people, i, (d.dy / 62.).round() as i32);
                        s.held = None;
                        s.drag = 0.;
                    }
                });
            let who = id.clone();
            let r = row()
                .gap(14.)
                .h(62.)
                .px(18.)
                .shift(0., shift)
                .when(i + 1 < n, |r| r.child(div().abs().left(39.).top(56.).w(2.).h(12.).round(1.).bg(t.fill2)))
                .child(center().w(44.).shrink0().child(avatar))
                .child(col().flex1().child(text(m.name.clone()).font(17., 23.).weight(600).one_line()).child(text(m.job.clone()).font(15., 21.).color(t.muted).one_line()))
                .when(n > 1, |r| r.child(grip))
                .key(&id)
                .swipe("Take out", "trash", t.bad, move |s: &mut NewTeam, _cx| s.plan.people.retain(|p| *p != who));
            kids.push(r);
        }
        let others: Vec<Mate> = mates.iter().filter(|m| !self.plan.people.contains(&m.id)).cloned().collect();
        let mut faces = row().gap(6.).opacity(0.5);
        let room = if cx.room.w < 360. { 2 } else { 4 };
        for m in others.iter().take(room) {
            let id = m.id.clone();
            faces = faces.child(center().size(36.).mx(-3.).my(-3.).child(face(cx, m, 30., false)).say(format!("Add {}", m.name)).tap(move |s: &mut NewTeam, _cx| s.add(&id)));
        }
        let full = self.plan.people.len() >= MOST;
        kids.push(
            row()
                .gap(14.)
                .h(58.)
                .px(18.)
                .child(center().w(44.).shrink0().child(center().size(42.).round(21.).bg(t.fill2).child(icon("plus", 22.))))
                .child(text("Add someone").font(17., 23.).one_line().flex1().role(Role::Button).does(move |cx| {
                    if full {
                        cx.sorry(format!("A crew task has at most {MOST} people."));
                    } else {
                        cx.present(AddSomeone, How::Sheet);
                    }
                }))
                .child(faces),
        );
        kids.push(div().h(1.).my(6.).mx(18.).bg(t.line));
        let shown = project.clone().unwrap_or_else(|| "Choose".into());
        kids.push(
            row()
                .gap(14.)
                .h(52.)
                .px(18.)
                .role(Role::Button)
                .child(center().w(44.).shrink0().child(icon("folder", 22.)))
                .child(text("Project").font(17., 23.).flex1())
                .child(row().text_size(15.).color(t.muted).child(kit::val(&t, shown)))
                .does(|cx| cx.present(PickProject, How::Sheet)),
        );
        let start = kit::bt(&t, "Start", Look::Main).when(self.busy, |n| n.opacity(0.6)).tap(move |s: &mut NewTeam, cx| {
            if !s.busy {
                s.start(cx, project.clone());
            }
        });
        let cancel = kit::bt(&t, "Cancel", Look::Fill).does(|cx| cx.back());
        kids.push(super::pair(cancel, start).pt(12.));
        super::panel(cx, "New crew task", kids)
    }
}

struct AddSomeone;

impl Screen for AddSomeone {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let crew = cx.get::<Crew>("crew.list", json!({}));
        let mates: Vec<Mate> = crew.data.as_ref().map(|c| c.mates.clone()).unwrap_or_default();
        let mut have = Vec::new();
        cx.under(|s: &mut NewTeam, _cx| have = s.plan.people.clone());
        let mut rows = Vec::new();
        for m in mates.iter().filter(|m| !have.contains(&m.id)) {
            let id = m.id.clone();
            let f = face(cx, m, 36., false);
            rows.push(
                row()
                    .gap(14.)
                    .h(56.)
                    .px(18.)
                    .role(Role::Button)
                    .child(f)
                    .child(col().flex1().child(text(m.name.clone()).text_size(17.).weight(500)).child(text(m.job.clone()).text_size(15.).color(t.muted).one_line()))
                    .does(move |cx| {
                        let id = id.clone();
                        cx.under(move |s: &mut NewTeam, _cx| s.add(&id));
                        cx.back();
                    }),
            );
        }
        if rows.is_empty() {
            rows.push(text("Everyone is in it already.").font(16., 23.).color(t.muted).px(18.).py(12.));
        }
        kit::sheet(cx, "Add someone", None, rows)
    }
}

struct PickProject;

impl Screen for PickProject {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got = cx.get::<Projects>("files.projects", json!({}));
        let mut rows = Vec::new();
        match (&got.data, &got.error) {
            (Some(p), _) => {
                for one in &p.projects {
                    let name = one.name.clone();
                    rows.push(row().gap(14.).h(52.).px(18.).role(Role::Button).child(icon("folder", 21.)).child(text(one.name.clone()).text_size(17.)).does(move |cx| {
                        let name = name.clone();
                        cx.under(move |s: &mut NewTeam, _cx| s.plan.project = Some(name));
                        cx.back();
                    }));
                }
            }
            (None, Some(why)) => {
                rows.push(text(why.clone()).font(16., 23.).color(t.muted).px(18.));
                rows.push(center().py(8.).child(kit::cap(&t, "Try again", false).does(|cx| cx.forget("files"))));
            }
            _ => rows.push(kit::loading(&t)),
        }
        if rows.is_empty() {
            rows.push(text("No projects on this server yet.").font(16., 23.).color(t.muted).px(18.).py(12.));
        }
        kit::sheet(cx, "Project", None, [scroll().max_h(420.).child(col().kids(rows))])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_move_in_order() {
        let mut l: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        moved(&mut l, 0, 1);
        assert_eq!(l, ["b", "a", "c"]);
        moved(&mut l, 2, -5);
        assert_eq!(l, ["c", "b", "a"]);
        moved(&mut l, 9, 1);
        assert_eq!(l.len(), 3);
        assert_eq!(leg_mood("next"), None);
        assert!(matches!(leg_mood("done"), Some(Mood::Done)));
        assert!(matches!(leg_mood("stopped"), Some(Mood::Idle)), "a teammate you stopped does not say it needs you");
    }
}
