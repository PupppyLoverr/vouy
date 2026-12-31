use serde_json::{Value, json};

use super::data::{Accounts, Mate};
use super::look;
use super::maker::Maker;
use super::say::{self, Bar, Say, Talks};
use super::team::{NewTeam, Plan};
use crate::app::{Cx, How, Route, Screen};
use crate::kit::{self, Look};
use crate::ui::{Mood, Node, Role, center, col, div, icon, input, row, scroll, text};

pub const ACCESS: [(&str, &str); 3] = [("read", "Only read"), ("edit", "Can edit files"), ("full", "Can do anything")];

pub fn access_words(access: &str) -> &'static str {
    ACCESS.iter().find(|(id, _)| *id == access).map_or("Only read", |(_, w)| w)
}

fn guess_field(cx: &mut Cx, id: &str, field: &str, value: &Value) {
    let (f, v) = (field.to_string(), value.clone());
    cx.guess("crew.mate", &json!({"mate": id}), |m| m[f.as_str()] = v.clone());
    let (f, v, who) = (field.to_string(), value.clone(), id.to_string());
    cx.guess("crew.list", &json!({}), |c| {
        for m in c["mates"].as_array_mut().into_iter().flatten().filter(|m| m["id"] == who.as_str()) {
            m[f.as_str()] = v.clone();
        }
    });
}

pub fn edit(cx: &mut Cx, id: &str, field: &str, value: Value) {
    guess_field(cx, id, field, &value);
    let mut args = json!({"mate": id});
    args[field] = value;
    cx.save("crew.edit", args);
}

pub struct MatePage {
    id: String,
    say: Say,
}

impl MatePage {
    pub fn new(id: &str) -> Self {
        Self { id: id.into(), say: Say::default() }
    }
}

impl Talks for MatePage {
    fn say(&mut self) -> &mut Say {
        &mut self.say
    }

    fn start(&mut self, cx: &mut Cx) {
        super::type_next();
        cx.open(Route::Chat(self.id.clone()));
    }

    fn sent(&mut self, _cx: &mut Cx, _text: String, _model: Option<String>) {}

    fn more(&mut self, cx: &mut Cx) {
        cx.present(NewTeam::new(Plan::with(&self.id)), How::Sheet);
    }
}

fn button(t: &crate::app::Theme, name: &str, words: &str) -> Node {
    row().flex1().basis(0.).middle().gap(9.).h(44.).round(14.).bg(t.fill).text_size(16.).weight(500).role(Role::Button).child(icon(name, 21.)).child(text(words))
}

impl Screen for MatePage {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got = cx.get::<Mate>("crew.mate", json!({"mate": self.id}));
        let mut kids = Vec::new();
        let mate = got.data.as_ref().map(|m| (**m).clone());
        match (&mate, &got.error) {
            (Some(m), _) => {
                let id = m.id.clone();
                kids.push(row().middle().child(look::big(cx, m, 163.)));
                kids.push(
                    col()
                        .items_center()
                        .mt(8.)
                        .mb(14.)
                        .px(24.)
                        .child(text(m.name.clone()).font(24., 30.).weight(600).track(-0.53).one_line())
                        .child(text(m.job.clone()).font(16., 23.).color(t.muted).text_center()),
                );
                let task = id.clone();
                kids.push(
                    row()
                        .gap(8.)
                        .px(16.)
                        .pb(12.)
                        .child(button(&t, "wave", "Call").go(super::call(&id)))
                        .child(button(&t, "todo", "Give a task").does(move |cx| cx.present(NewTeam::new(Plan::with(&task)), How::Sheet))),
                );
                let model = m.model.clone().unwrap_or_else(|| "Same as the task".into());
                let allowed = if m.allowed.is_empty() { access_words(&m.access).to_string() } else { m.allowed.clone() };
                let (r1, r2, r3) = (m.clone(), m.clone(), m.clone());
                let rules = if m.rules.is_empty() { "None".to_string() } else { m.rules.clone() };
                let who = id.clone();
                kids.push(kit::grp(
                    &t,
                    [
                        kit::line("Rules", "").right(row().shrink(1.).max_w((cx.room.w.min(600.) - 160.).max(120.)).child(text(rules).one_line().shrink(1.).mr(6.)).child(kit::chev(&t))).node(&t).role(Role::Button).does(move |cx| cx.present(Rules::new(&r1), How::Sheet)),
                        kit::line("Model", "").right(kit::val(&t, model)).node(&t).role(Role::Button).does(move |cx| cx.present(Models { id: r2.id.clone(), now: r2.model.clone() }, How::Sheet)),
                        kit::line("Allowed to", "").right(kit::val(&t, allowed)).node(&t).role(Role::Button).does(move |cx| cx.present(Access { id: r3.id.clone(), now: r3.access.clone() }, How::Sheet)),
                        kit::line("May write to you first", "").right(kit::tog(&t, m.first).say("May write to you first").switched(move |_: &mut MatePage, cx, on| edit(cx, &who, "first", json!(on)))).node(&t),
                    ],
                ));
                kids.push(div().h(12.));
                let (gone, name) = (id.clone(), m.name.clone());
                let ready = m.ready;
                kids.push(kit::grp(
                    &t,
                    [kit::line("Remove from the crew", "").node(&t).color(t.bad).role(Role::Button).does(move |cx| {
                        cx.present(Remove { id: gone.clone(), name: name.clone(), ready }, How::Sheet)
                    })],
                ));
            }
            (None, Some(why)) => {
                let why = why.clone();
                kids.push(kit::failed(&t, &why));
                kids.push(center().pt(16.).child(kit::cap(&t, "Try again", false).does(|cx| cx.forget("crew"))));
            }
            _ => kids.push(kit::loading(&t)),
        }
        let list = scroll().inset(0.).key("mate").child(col().px(super::side(cx)).pt(cx.room.top + 50.).pb(220.).kids(kids));
        let edit_button = mate.clone().map(|m| {
            kit::glass(center().h(44.).px(17.).shrink0().text_size(16.).weight(500).color(t.text).role(Role::Button), &t, 22.)
                .child(text("Edit"))
                .does(move |cx| cx.present(Maker::new(Some(m.clone())), How::Sheet))
        });
        let hint = mate.as_ref().map_or("Message".to_string(), |m| format!("Message {}", m.name));
        let wave = if cx.style().crew_dots { look::wave_of(mate.as_ref()) } else { "blue" };
        let bar = say::bar::<MatePage>(cx, &Say::default(), Bar { key: &self.id, hint: &hint, wave, stop: false });
        let top = kit::top(cx, kit::back(&t), "", "", edit_button);
        kit::page(cx, list, [top, bar])
    }
}

pub struct Rules {
    id: String,
    words: String,
}

impl Rules {
    pub fn new(m: &Mate) -> Self {
        Self { id: m.id.clone(), words: m.rules.clone() }
    }
}

impl Screen for Rules {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let field = input(self.words.clone(), "What should it always do?")
            .multi(6)
            .font(17., 25.)
            .focus_now(true)
            .typed(|s: &mut Rules, _cx, w| s.words = w.into());
        let boxed = div().mx(18.).p(14.).px(18.).min_h(78.).round(14.).bg(t.veil(0.34)).child(field);
        let id = self.id.clone();
        let save = kit::bt(&t, "Save", Look::Main).tap(move |s: &mut Rules, cx| {
            edit(cx, &id, "rules", json!(s.words.trim()));
            cx.back();
        });
        let cancel = kit::bt(&t, "Cancel", Look::Fill).does(|cx| cx.back());
        super::panel(cx, "Rules", [boxed, super::pair(cancel, save).pt(16.)])
    }
}

pub struct Models {
    id: String,
    now: Option<String>,
}

impl Screen for Models {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got = cx.get::<Accounts>("accounts.list", json!({}));
        let mut choices: Vec<(Option<String>, String, String)> = vec![(None, "Same as the task".into(), String::new())];
        if let Some(a) = &got.data {
            for acct in a.accounts.iter().filter(|a| a.works) {
                for m in &acct.models {
                    choices.push((Some(m.clone()), format!("{m}, {}", acct.name), acct.id.clone()));
                }
            }
        }
        let rows: Vec<Node> = choices
            .into_iter()
            .map(|(id, words, account)| {
                let on = id == self.now;
                let who = self.id.clone();
                pick_row(&t, &words, on).does(move |cx| {
                    let (who, id, at) = (who.clone(), id.clone(), cx.at);
                    crate::screens::home::before_sending(cx, &account, move |cx| {
                        edit(cx, &who, "model", json!(id));
                        cx.app.close_from(at);
                    });
                })
            })
            .collect();
        let mut all = rows;
        match (&got.data, &got.error) {
            (None, Some(why)) => {
                all.push(text(why.clone()).font(16., 23.).color(t.muted).px(18.).py(12.));
                all.push(center().pb(8.).child(kit::cap(&t, "Try again", false).does(|cx| cx.forget("accounts"))));
            }
            (None, None) => all.push(kit::loading(&t)),
            _ => {}
        }
        kit::sheet(cx, "Model", None, all)
    }
}

fn pick_row(t: &crate::app::Theme, words: &str, on: bool) -> Node {
    row()
        .gap(12.)
        .h(52.)
        .px(18.)
        .role(Role::Button)
        .picked(on)
        .child(text(words.to_string()).text_size(17.).one_line().flex1())
        .kids(on.then(|| icon("check", 20.).color(t.info)))
}

pub struct Access {
    id: String,
    now: String,
}

impl Screen for Access {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let rows: Vec<Node> = ACCESS
            .iter()
            .map(|(id, words)| {
                let (who, id) = (self.id.clone(), id.to_string());
                pick_row(&t, words, self.now == id).does(move |cx| {
                    guess_field(cx, &who, "allowed", &json!(access_words(&id)));
                    edit(cx, &who, "access", json!(id));
                    cx.back();
                })
            })
            .collect();
        kit::sheet(cx, "Allowed to", None, rows)
    }
}

pub struct Remove {
    id: String,
    name: String,
    ready: bool,
}

impl Screen for Remove {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let words = if self.ready {
            format!("{} leaves the crew. You can bring them back later, and the chat stays.", self.name)
        } else {
            format!("{} leaves the crew for good. What they wrote stays in the chat.", self.name)
        };
        let id = self.id.clone();
        let remove = kit::bt(&t, "Remove", Look::Bad).does(move |cx| {
            let id = id.clone();
            cx.post("crew.remove", json!({"mate": id}), |_: &mut Remove, cx, got| match got {
                Ok(_) => {
                    cx.forget("crew");
                    cx.open(Route::Crew);
                }
                Err(why) => cx.sorry(why),
            });
        });
        let keep = kit::bt(&t, "Keep", Look::Fill).does(|cx| cx.back());
        let face = kit::face(&t, Mood::Need, 40.);
        let body = col().items_center().gap(10.).px(24.).pb(18.).child(face).child(text(words).font(16., 23.).color(t.muted).text_center().balance());
        kit::sheet(cx, &format!("Remove {}?", self.name), None, [body, row().gap(8.).px(18.).child(keep).child(remove)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_has_words() {
        assert_eq!(access_words("edit"), "Can edit files");
        assert_eq!(access_words("??"), "Only read");
    }
}
