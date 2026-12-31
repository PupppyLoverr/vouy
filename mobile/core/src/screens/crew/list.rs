use serde_json::json;

use super::data::{Away, Crew, Last, Mate, Tasks};
use super::look::face;
use super::say::{self, Bar, Say, Talks};
use crate::app::{Cx, How, Route, Screen};
use crate::kit;
use crate::ui::{Mood, Node, Role, center, col, div, icon, row, text};

#[derive(Default)]
pub struct CrewList {
    say: Say,
}

pub fn order(mates: &[Mate]) -> Vec<Mate> {
    let mut all = mates.to_vec();
    all.sort_by_key(|m| (!m.busy(), std::cmp::Reverse(m.last.as_ref().map_or(0, |l| l.at))));
    all
}

pub fn preview_words(m: &Mate) -> String {
    match (&m.doing, &m.last) {
        (Some(d), _) if m.busy() => d.clone(),
        (_, Some(l)) => l.text.clone(),
        _ => m.job.clone(),
    }
}

pub fn everyone_words(last: Option<&Last>, mates: &[Mate]) -> String {
    let Some(l) = last else { return "Talk to the whole crew".into() };
    let name = match &l.name {
        Some(n) if !n.is_empty() => n.clone(),
        _ if l.from == "you" => "You".into(),
        _ => mates.iter().find(|m| m.id == l.from).map_or_else(|| super::look::key(&l.from).to_string(), |m| m.name.clone()),
    };
    format!("{name}: {}", l.text)
}

fn when_col(cx: &Cx, at: Option<i64>, unread: u32) -> Node {
    let t = &cx.t;
    let mut c = col().items_end().gap(5.).min_w(34.).shrink0();
    if let Some(at) = at {
        c = c.child(text(super::short_day(cx, at)).font(14., 18.).color(if unread > 0 { t.info } else { t.muted }).nowrap());
    }
    if unread > 0 {
        let n = text(unread.to_string()).text_size(13.).weight(600).color(t.bg);
        c.child(center().min_w(21.).h(21.).px(6.).round(11.).bg(t.info).child(n))
    } else {
        c.child(div().h(21.))
    }
}

pub fn row_of(cx: &Cx, avatar: Node, name: &str, sub: &str, right: Node, last: bool) -> Node {
    let t = &cx.t;
    let words = col()
        .flex1()
        .child(text(name).font(17., 23.).weight(600).one_line())
        .child(text(sub).font(15., 21.).color(t.muted).one_line());
    let inside = row().gap(15.).h(70.).px(24.).child(center().size(50.).shrink0().child(avatar)).child(words).child(right);
    div().role(Role::Button).child(inside).when(!last, |n| n.child(kit::hair(t, 89., 24.)))
}

fn trio(cx: &mut Cx, crew: &Crew) -> Node {
    let first = crew.everyone.last.as_ref().map(|l| l.from.clone()).unwrap_or_default();
    let mut ids: Vec<Mate> = crew.mates.iter().filter(|m| m.id == first).cloned().collect();
    ids.extend(crew.mates.iter().filter(|m| m.id != first).take(3 - ids.len().min(3)).cloned());
    let bg = cx.t.bg;
    let mut out = div().size(50.);
    let spots = [(12., 1.), (0., 23.), (24., 23.)];
    for (m, (x, y)) in ids.iter().zip(spots) {
        let f = face(cx, m, 26., false).shadow(0., 0., 0., 2.5, bg).round(13.);
        out = out.child(div().abs().left(x).top(y).child(f));
    }
    out
}

impl Talks for CrewList {
    fn say(&mut self) -> &mut Say {
        &mut self.say
    }

    fn start(&mut self, cx: &mut Cx) {
        super::type_next();
        cx.open(Route::Everyone);
    }

    fn sent(&mut self, _cx: &mut Cx, _text: String, _model: Option<String>) {}

    fn more(&mut self, cx: &mut Cx) {
        cx.open(Route::NewTeam);
    }
}

impl Screen for CrewList {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got = cx.get::<Crew>("crew.list", json!({}));
        let mut kids = vec![kit::title("Crew").px(24.).pb(8.)];
        match (&got.data, &got.error) {
            (Some(crew), _) => {
                let mates = order(&crew.mates);
                let ev = &crew.everyone;
                let right = when_col(cx, ev.last.as_ref().map(|l| l.at), ev.unread);
                let avatar = trio(cx, crew);
                kids.push(row_of(cx, avatar, "Everyone", &everyone_words(ev.last.as_ref(), &crew.mates), right, mates.is_empty())
                    .key("everyone")
                    .go(Route::Everyone)
                    .swipe("Call", "wave", t.info, |_: &mut CrewList, cx| cx.open(super::call("everyone"))));
                let n = mates.len();
                for (i, m) in mates.iter().enumerate() {
                    let right = if m.busy() {
                        col().items_end().min_w(34.).shrink0().child(kit::face(&t, Mood::Work, 28.))
                    } else {
                        when_col(cx, m.last.as_ref().map(|l| l.at), m.unread)
                    };
                    let avatar = face(cx, m, 50., m.busy());
                    let id = m.id.clone();
                    kids.push(row_of(cx, avatar, &m.name, &preview_words(m), right, i + 1 == n).key(&m.id).go(Route::Chat(m.id.clone())).swipe("Call", "wave", t.info, move |_: &mut CrewList, cx| cx.open(super::call(&id))));
                }
                if mates.is_empty() {
                    kids.push(kit::empty(&t, Mood::Idle, "No teammates yet", "Make one with the plus button."));
                }
                let away = cx.get::<Away>("crew.away", json!({})).data.map(|a| a.mates.clone()).unwrap_or_default();
                if !away.is_empty() {
                    kids.push(center().pt(18.).child(text(away_words(&away)).font(15., 21.).color(t.muted).role(Role::Button).does(|cx| cx.present(AwaySheet, How::Sheet))));
                }
            }
            (None, Some(why)) => {
                let why = why.clone();
                kids.push(kit::failed(&t, &why));
                kids.push(center().pt(16.).child(kit::cap(&t, "Try again", false).does(|cx| cx.forget("crew"))));
            }
            _ => kids.push(kit::loading(&t)),
        }
        let list = kit::list(cx, "", 180., [col().px(super::side(cx)).kids(kids)]);
        let tools = kit::clus(
            &t,
            [
                kit::part("todo", "Crew tasks").does(|cx| cx.present(TasksSheet, How::Sheet)),
                kit::part("plus", "New teammate").go(Route::NewMate),
            ],
        );
        let bar = say::bar::<CrewList>(cx, &Say::default(), Bar { key: "everyone", hint: "Message everyone", wave: "blue", stop: false });
        kit::page(cx, list, [kit::top(cx, kit::side(&t), "", "", Some(tools)), bar])
    }
}

pub fn away_words(away: &[Mate]) -> String {
    match away {
        [one] => format!("{} is put away", one.name),
        all => format!("{} teammates are put away", all.len()),
    }
}

pub struct AwaySheet;

impl Screen for AwaySheet {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let away = cx.get::<Away>("crew.away", json!({})).data.map(|a| a.mates.clone()).unwrap_or_default();
        let mut rows = Vec::new();
        for m in &away {
            let id = m.id.clone();
            let avatar = face(cx, m, 34., false);
            rows.push(kit::line(m.name.clone(), m.job.clone()).left(avatar).right(text("Bring back").font(16., 22.).color(t.info)).node(&t).key(&m.id).does(move |cx| {
                let id = id.clone();
                cx.post("crew.bring", json!({"mate": id}), |_: &mut AwaySheet, cx, got| match got {
                    Ok(_) => {
                        cx.forget("crew");
                        cx.back();
                    }
                    Err(why) => cx.sorry(why),
                });
            }));
        }
        if rows.is_empty() {
            rows.push(text("Nobody is put away.").font(16., 23.).color(t.muted).px(18.).py(12.));
        }
        kit::sheet(cx, "Put away", None, rows)
    }
}

pub struct TasksSheet;

impl Screen for TasksSheet {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got = cx.get::<Tasks>("crew.tasks", json!({}));
        let mut rows = Vec::new();
        match (&got.data, &got.error) {
            (Some(list), _) => {
                for r in &list.tasks {
                    let mood = match r.state.as_str() {
                        "running" => Mood::Work,
                        "paused" => Mood::Need,
                        "done" => Mood::Done,
                        "stopped" => Mood::Fail,
                        _ => Mood::Idle,
                    };
                    let sub = match (&r.now, r.state.as_str()) {
                        (Some(who), "running") => format!("{who} is on it"),
                        (_, "paused") => "Paused".into(),
                        (_, "stopped") => "Stopped".into(),
                        _ => r.project.clone().unwrap_or_else(|| "Done".into()),
                    };
                    let id = r.id.clone();
                    rows.push(kit::task_row_in(&t, 18., mood, &r.title, &sub, None, true).key(&r.id).does(move |cx| cx.swap(Route::Team(id.clone()))));
                }
                if list.tasks.is_empty() {
                    rows.push(text("No crew tasks yet.").font(16., 23.).color(t.muted).px(18.).py(12.));
                }
            }
            (None, Some(why)) => {
                rows.push(text(why.clone()).font(16., 23.).color(t.muted).px(18.).py(12.));
                rows.push(center().pb(8.).child(kit::cap(&t, "Try again", false).does(|cx| cx.forget("crew"))));
            }
            _ => rows.push(kit::loading(&t)),
        }
        let new = row()
            .gap(14.)
            .h(52.)
            .px(18.)
            .role(Role::Button)
            .child(center().size(34.).child(icon("plus", 22.)))
            .child(text("New crew task").text_size(17.))
            .does(|cx| cx.swap(Route::NewTeam));
        kit::sheet(cx, "Crew tasks", None, [col().kids(rows), new])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mate(id: &str, state: &str, at: i64) -> Mate {
        Mate { id: id.into(), state: state.into(), last: Some(Last { at, ..Default::default() }), ..Default::default() }
    }

    #[test]
    fn put_away_reads_plainly() {
        let keeper = Mate { name: "Keeper".into(), ..Default::default() };
        assert_eq!(away_words(std::slice::from_ref(&keeper)), "Keeper is put away");
        assert_eq!(away_words(&[keeper.clone(), keeper]), "2 teammates are put away");
    }

    #[test]
    fn working_first_then_newest() {
        let all = [mate("a", "idle", 5), mate("b", "working", 1), mate("c", "idle", 9), mate("d", "working", 3)];
        let ids: Vec<String> = order(&all).into_iter().map(|m| m.id).collect();
        assert_eq!(ids, ["d", "b", "c", "a"]);
        let l = Last { text: "Fine by me".into(), from: "crew:critic".into(), name: Some("Critic".into()), at: 0 };
        assert_eq!(everyone_words(Some(&l), &[]), "Critic: Fine by me");
        let l = Last { name: None, ..l };
        let critic = Mate { id: "crew:critic".into(), name: "Critic".into(), ..Default::default() };
        assert_eq!(everyone_words(Some(&l), &[critic]), "Critic: Fine by me");
        assert_eq!(everyone_words(Some(&l), &[]), "critic: Fine by me");
    }
}
