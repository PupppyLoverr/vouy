use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use super::cards::{self, card, steps_line};
use super::data::{Answering, Chat, Crew, Mate, Msg};
use super::list::TasksSheet;
use super::look::{self, face};
use super::say::{self, Bar, Say, Talks};
use crate::app::{Cx, How, Route, Screen};
use crate::kit;
use crate::screens::write;
use crate::ui::{Node, Role, Span, act, center, col, div, one, rich, row, scroll, span, stack, text};

pub struct ChatScreen {
    with: String,
    say: Say,
    older: Vec<Msg>,
    more: Option<bool>,
    asking: bool,
    made: HashMap<String, (u64, Node)>,
}

impl ChatScreen {
    pub fn new(with: &str) -> Self {
        Self { with: with.into(), say: Say::default(), older: Vec::new(), more: None, asking: false, made: HashMap::new() }
    }

    fn everyone(&self) -> bool {
        self.with == "everyone"
    }

    pub fn pick(&mut self, cx: &mut Cx, id: &str, choice: &str) {
        let args = json!({"message": id, "choice": choice});
        cx.post("crew.pick", args, |s: &mut ChatScreen, cx, got| s.after_send(cx, got));
    }

    fn after_send(&mut self, cx: &mut Cx, got: Result<Value, String>) {
        match got {
            Ok(v) => {
                let with = self.with.clone();
                cx.guess("crew.chat", &json!({"with": with}), |chat| add_sent(chat, &v));
                if cx.demo() {
                    cx.after(2600, |_: &mut ChatScreen, cx| cx.forget("crew"));
                    cx.after(5000, |_: &mut ChatScreen, cx| cx.forget("crew"));
                }
            }
            Err(why) => cx.sorry(why),
        }
    }

    fn older_page(&mut self, cx: &mut Cx, first: Option<String>) {
        let Some(before) = first.filter(|_| !self.asking && self.more != Some(false)) else { return };
        self.asking = true;
        let args = json!({"with": self.with, "before": before, "limit": 60});
        cx.post("crew.chat", args, |s: &mut ChatScreen, cx, got| {
            s.asking = false;
            match got.and_then(|v| serde_json::from_value::<Chat>(v).map_err(|e| e.to_string())) {
                Ok(page) => {
                    s.more = Some(page.more);
                    let mut all = page.messages;
                    all.append(&mut s.older);
                    s.older = all;
                }
                Err(why) => cx.sorry(why),
            }
        });
    }
}

pub fn add_sent(chat: &mut Value, sent: &Value) {
    if let Some(list) = chat["messages"].as_array_mut() {
        list.push(sent["message"].clone());
    }
    let ids: Vec<Value> = sent["answering"].as_array().cloned().unwrap_or_default();
    let names = chat["answering"].as_array().cloned().unwrap_or_default();
    let mut now = names;
    for id in ids {
        if !now.iter().any(|a| a["id"] == id) {
            now.push(json!({"id": id, "name": "", "doing": null}));
        }
    }
    chat["answering"] = Value::Array(now);
}

pub fn needs_divider(prev: Option<&Msg>, m: &Msg, more: bool, same_day: impl Fn(i64, i64) -> bool) -> bool {
    match prev {
        None => !more,
        Some(p) => m.at - p.at >= 300 || !same_day(p.at, m.at),
    }
}

pub fn spans(t: &crate::app::Theme, words: &str, names: &[String]) -> Vec<Span> {
    let mut out = Vec::new();
    let mut plain = String::new();
    for (i, word) in words.split(' ').enumerate() {
        let sep = if i > 0 { " " } else { "" };
        let bare = word.trim_end_matches(|c: char| !c.is_alphanumeric());
        let hit = bare.strip_prefix('@').is_some_and(|n| n.eq_ignore_ascii_case("everyone") || names.iter().any(|x| x.eq_ignore_ascii_case(n)));
        if hit {
            plain.push_str(sep);
            if !plain.is_empty() {
                out.push(span(std::mem::take(&mut plain)));
            }
            out.push(span(bare.to_string()).color(t.info).weight(500));
            plain.push_str(&word[bare.len()..]);
        } else {
            plain.push_str(sep);
            plain.push_str(word);
        }
    }
    if !plain.is_empty() {
        out.push(span(plain));
    }
    out
}

fn bubble(t: &crate::app::Theme, words: Vec<Span>) -> Node {
    col().items_end().pl(64.).child(div().bg(t.bub).round(20.).py(10.).px(16.).child(rich(words).font(17., 25.).color(t.text).balance().can_pick()))
}

fn quote(t: &crate::app::Theme, who: &str, words: &str) -> Node {
    row()
        .gap(8.)
        .mb(4.)
        .child(div().w(2.).h(18.).round(1.).bg(t.fill2))
        .child(text(format!("{who}: {words}")).font(14., 19.).color(t.muted).one_line().flex1())
}

fn answering_line(cx: &Cx, a: &Answering, everyone: bool, mates: &[Mate]) -> Node {
    let t = &cx.t;
    let name = if a.name.is_empty() { mates.iter().find(|m| m.id == a.id).map(|m| m.name.clone()).unwrap_or_default() } else { a.name.clone() };
    let doing = a.doing.clone().unwrap_or_else(|| "Writing".into());
    let words = if everyone && !name.is_empty() { format!("{name}: {doing}") } else { doing };
    row()
        .gap(11.)
        .h(32.)
        .text_size(16.)
        .color(t.muted)
        .child(center().size(19.).shrink0().child(kit::spin(t)))
        .child(text(words).one_line().shrink(1.))
}

impl Talks for ChatScreen {
    fn say(&mut self) -> &mut Say {
        &mut self.say
    }

    fn sent(&mut self, cx: &mut Cx, words: String, model: Option<String>) {
        let reply = self.say.reply.take().map(|(id, _)| id);
        let args = json!({"to": self.with, "text": words, "reply_to": reply, "model": model});
        cx.post("crew.send", args, |s: &mut ChatScreen, cx, got| s.after_send(cx, got));
    }

    fn stop(&mut self, cx: &mut Cx) {
        let with = self.with.clone();
        cx.guess("crew.chat", &json!({"with": with}), |chat| chat["answering"] = json!([]));
        cx.save("crew.stop", json!({"with": self.with}));
    }

    fn more(&mut self, cx: &mut Cx) {
        cx.present(Extras { with: self.with.clone() }, How::Sheet);
    }
}

impl Screen for ChatScreen {
    fn open(&mut self, _cx: &mut Cx) {
        if super::take_type_next() {
            self.say.begin();
        }
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let with = self.with.clone();
        self.say.settle(cx, &with);
        let everyone = self.everyone();
        let crew = cx.get::<Crew>("crew.list", json!({}));
        let mates: Vec<Mate> = crew.data.as_ref().map(|c| c.mates.clone()).unwrap_or_default();
        let mate = mates.iter().find(|m| m.id == self.with).cloned();
        let got = cx.get::<Chat>("crew.chat", json!({"with": self.with}));
        let names: Vec<String> = mates.iter().map(|m| m.name.clone()).collect();
        let mut rows = Vec::new();
        let mut first = None;
        let mut answering = Vec::new();
        let gap = if everyone { 18. } else { 16. };
        match (&got.data, &got.error) {
            (Some(chat), _) => {
                let chat = chat.clone();
                answering = chat.answering.clone();
                let more = self.more.unwrap_or(chat.more);
                let have: HashSet<&str> = self.older.iter().map(|o| o.id.as_str()).collect();
                let mut all = self.older.clone();
                all.extend(chat.messages.iter().filter(|m| !have.contains(m.id.as_str())).cloned());
                first = all.first().map(|m| m.id.clone());
                let simple = cx.style().crew == crate::app::CrewStyle::Simple;
                let looks = crate::ui::hash(mates.iter().map(|m| (&m.id, &m.name, &m.fur, &m.hats.head, &m.colour)).collect::<Vec<_>>());
                let mut made = HashMap::with_capacity(all.len());
                let mut shown = None;
                for (i, m) in all.iter().enumerate() {
                    let prev = if i > 0 { all.get(i - 1) } else { None };
                    if needs_divider(prev, m, more, |a, b| kit::date(cx, a).day == kit::date(cx, b).day) {
                        let day = kit::date(cx, m.at).day;
                        let words = if shown == Some(day) { kit::date(cx, m.at).clock() } else { super::divider_words(cx, m.at) };
                        shown = Some(day);
                        rows.push((format!("d-{}", m.id), text(words.clone()).font(14., 24.).color(t.muted).text_center(), crate::ui::hash(&words)));
                    }
                    let quoted = m.reply_to.as_ref().and_then(|r| all.iter().find(|o| &o.id == r)).map(|o| (&o.name, &o.text));
                    let rev = crate::ui::hash((m, quoted, cards::loaded(cx, m), looks, t.dark, simple));
                    let node = match self.made.remove(&m.id) {
                        Some((old, n)) if old == rev => n,
                        _ => self.message(cx, m, &all, &mates, &names),
                    };
                    made.insert(m.id.clone(), (rev, node.clone()));
                    rows.push((m.id.clone(), node, rev));
                }
                self.made = made;
                if all.is_empty() && answering.is_empty() {
                    let who = mate.as_ref().map_or("the crew".to_string(), |m| m.name.clone());
                    rows.push(("empty".into(), text(format!("Say hello to {who}.")).font(16., 23.).color(t.muted).text_center().pt(40.), 1));
                }
                for a in &answering {
                    rows.push((format!("a-{}", a.id), answering_line(cx, a, everyone, &mates), crate::ui::hash(format!("{a:?}"))));
                }
                if !answering.is_empty() || mates.iter().any(|m| m.busy()) {
                    cx.again(4000);
                }
            }
            (None, Some(why)) => {
                let why = why.clone();
                let retry = center().pt(16.).child(kit::cap(&t, "Try again", false).does(|cx| cx.forget("crew")));
                rows.push(("failed".into(), col().child(kit::failed(&t, &why)).child(retry), 2));
            }
            _ => rows.push(("loading".into(), kit::loading(&t), 3)),
        }
        let room = cx.room;
        let bottom = if self.say.open {
            let files = if cx.draft(&self.with).files.is_empty() { 0. } else { 76. };
            write::low(cx) + 120. + files + if self.say.reply.is_some() { 50. } else { 0. }
        } else if everyone {
            214.
        } else {
            206.
        };
        let stacked = stack(gap, rows.into_iter().map(|(k, n, rev)| one(k, rev, move || n.clone())));
        let body = col().min_h(room.h).at_end().px(20. + super::side(cx)).pt(room.top + 69.).pb(bottom).child(stacked);
        let list = scroll()
            .inset(0.)
            .key(("chat", self.with.as_str()))
            .starts_at_end()
            .act(crate::ui::On::Top, act(move |s: &mut ChatScreen, cx, _| s.older_page(cx, first.clone())))
            .child(body);
        let stop = !answering.is_empty();
        let hint = mate.as_ref().map_or(if everyone { "Message everyone" } else { "Message" }.to_string(), |m| format!("Message {}", m.name));
        let wave = if everyone || !cx.style().crew_dots { "blue" } else { look::wave_of(mate.as_ref()) };
        let bar = say::bar::<ChatScreen>(cx, &self.say, Bar { key: &self.with, hint: &hint, wave, stop });
        let top = self.header(cx, mate.as_ref(), crew.data.as_ref().map_or(0, |c| c.everyone.count));
        kit::page(cx, list, top.into_iter().chain([bar]))
    }
}

impl ChatScreen {
    fn header(&self, cx: &mut Cx, mate: Option<&Mate>, count: u32) -> Vec<Node> {
        let t = cx.t;
        if self.everyone() {
            let tools = kit::clus(
                &t,
                [
                    kit::part("wave", "Call everyone").go(super::call("everyone")),
                    kit::part("todo", "Crew tasks").does(|cx| cx.present(TasksSheet, How::Sheet)),
                ],
            );
            let sub = match count {
                0 => String::new(),
                1 => "1 teammate".to_string(),
                n => format!("{n} teammates"),
            };
            return vec![kit::top(cx, kit::back(&t), "Everyone", &sub, Some(tools))];
        }
        let id = self.with.clone();
        let tools = kit::clus(
            &t,
            [kit::part("wave", "Talk").go(super::call(&id)), kit::part("more", "More").go(Route::Mate(id.clone()))],
        );
        let bar = kit::top(cx, kit::back(&t), "", "", Some(tools));
        let Some(m) = mate else { return vec![bar] };
        let busy = m.busy();
        let sub = if busy { m.doing.clone().unwrap_or_else(|| m.job.clone()) } else { m.job.clone() };
        let avatar = div().w(40.).shrink0().child(face(cx, m, 40., busy));
        let words = col()
            .flex1()
            .child(text(m.name.clone()).font(16., 20.).weight(600).one_line())
            .child(text(sub).font(13., 17.).color(if busy { t.info } else { t.muted }).one_line());
        let who = row()
            .abs()
            .left(70.)
            .top(cx.room.top)
            .w((cx.room.w - 200.).clamp(100., 400.))
            .h(44.)
            .gap(11.)
            .key("who")
            .role(Role::Button)
            .say(format!("About {}", m.name))
            .child(avatar)
            .child(words)
            .go(Route::Mate(id));
        vec![bar, who]
    }

    fn message(&self, cx: &mut Cx, m: &Msg, all: &[Msg], mates: &[Mate], names: &[String]) -> Node {
        let t = cx.t;
        let replied = m.reply_to.as_ref().and_then(|r| all.iter().find(|o| &o.id == r)).map(|o| quote(&t, &o.name, &o.text));
        if m.mine() {
            let b = bubble(&t, spans(&t, &m.text, names));
            let n = match replied {
                Some(q) => col().items_end().child(q.pl(64.)).child(b),
                None => b,
            };
            return n;
        }
        let mut body = Vec::new();
        if let Some(steps) = m.steps.as_ref().filter(|s| !s.said.is_empty()) {
            body.push(steps_line(&t, steps, &m.id));
        }
        if !m.text.is_empty() {
            let (size, line) = if self.everyone() { (17., 25.) } else { (17., 26.) };
            body.push(rich(spans(&t, &m.text, names)).font(size, line).can_pick());
        }
        if let Some(c) = &m.card {
            body.extend(card(cx, m, c, mates, &self.with));
        }
        let (id, name, words) = (m.id.clone(), m.name.clone(), m.text.clone());
        let reply = move |_: &mut ChatScreen, cx: &mut Cx| {
            cx.tap(crate::app::Tap::Light);
            let (id, name, words) = (id.clone(), name.clone(), words.clone());
            let mut items = vec![("reply".to_string(), "Reply".to_string())];
            if !words.trim().is_empty() {
                items.extend([("copy".to_string(), "Copy".to_string()), ("report".into(), "Report this reply".into())]);
            }
            crate::screens::settings::choose(cx, "", items, "", move |cx, pick| match pick {
                "reply" => {
                    let (id, name) = (id.clone(), name.clone());
                    cx.under::<ChatScreen>(move |s, _| {
                        s.say.reply = Some((id, name));
                        s.say.begin();
                    });
                }
                "copy" => {
                    cx.copy(words.clone());
                    cx.toast("Copied");
                }
                _ => crate::screens::settings::report(cx, &words, &format!("Crew chat, {name}")),
            });
        };
        if !self.everyone() {
            return col().gap(16.).kids(replied).kids(body).hold(reply);
        }
        let mate = mates.iter().find(|x| x.id == m.from).cloned();
        let avatar = match &mate {
            Some(x) => face(cx, x, 40., false),
            None => kit::head(cx, look::key(&m.from), 40., false),
        };
        let color = look::name_color(&t, mate.as_ref(), &m.from);
        let mut inner = col().flex1().child(text(m.name.clone()).font(14., 19.).weight(500).color(color)).kids(replied);
        for (i, b) in body.into_iter().enumerate() {
            inner = inner.child(if i > 0 { b.mt(10.) } else { b });
        }
        let from = m.from.clone();
        row()
            .gap(12.)
            .items_start()
            .child(div().w(40.).shrink0().child(avatar).go(Route::Chat(from)))
            .child(inner)
            .hold(reply)
    }
}

pub struct Extras {
    with: String,
}

impl Screen for Extras {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let line = |icon_name: &str, words: &str| {
            row().gap(14.).h(52.).px(18.).role(Role::Button).child(crate::ui::icon(icon_name, 21.)).child(text(words.to_string()).text_size(17.))
        };
        let mut rows = vec![line("todo", "New crew task").does(|cx| cx.swap(Route::NewTeam))];
        if self.with == "everyone" {
            rows.push(line("crew", "Crew tasks").does(|cx| {
                cx.back();
                cx.present(TasksSheet, How::Sheet);
            }));
        } else {
            let id = self.with.clone();
            rows.push(line("wave", "Call").does(move |cx| cx.swap(super::call(&id))));
            let id = self.with.clone();
            rows.push(line("info", "About this teammate").does(move |cx| cx.swap(Route::Mate(id.clone()))));
        }
        if self.with != "everyone" {
            rows.push(line("crew", "Everyone").does(|cx| cx.swap(Route::Everyone)));
        }
        kit::sheet(cx, "", None, rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dividers_on_gaps_and_new_days() {
        let m = |at| Msg { at, ..Default::default() };
        let same = |a: i64, b: i64| a / 86_400 == b / 86_400;
        assert!(needs_divider(None, &m(10), false, same));
        assert!(!needs_divider(None, &m(10), true, same));
        assert!(!needs_divider(Some(&m(1000)), &m(1200), true, same));
        assert!(needs_divider(Some(&m(1000)), &m(1300), true, same));
        assert!(needs_divider(Some(&m(86_390)), &m(86_401), true, same));
    }

    #[test]
    fn mentions_are_coloured() {
        let t = crate::app::DARK;
        let s = spans(&t, "@Scout can you tell the others?", &["Scout".into()]);
        assert_eq!(s.len(), 2);
        let s = spans(&t, "easy. @Critic, any reason?", &["Critic".into()]);
        assert_eq!(s.len(), 3);
        let s = spans(&t, "mail me @bob", &["Scout".into()]);
        assert_eq!(s.len(), 1);
    }
}
