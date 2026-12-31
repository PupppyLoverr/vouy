use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use super::Answer;
use super::data::{Card, Check, Hats, Last, Leg, Mate, Msg, Person, Relay, Shot, Step, Steps};
use super::look::{FURS, key};
use super::mate::access_words;

pub const TASK: &str = "relay-1798708320000";
const DAY0: i64 = crate::demo::NOW - (9 * 3600 + 41 * 60);
const NOW_PNG: &[u8] = include_bytes!("../../../../assets/pictures/demo-price-now.webp");
const BETTER_PNG: &[u8] = include_bytes!("../../../../assets/pictures/demo-price-better.webp");

fn at(days: i64, h: i64, m: i64) -> i64 {
    DAY0 - days * 86_400 + h * 3600 + m * 60
}

struct Waiting {
    with: String,
    msg: Msg,
    due: Instant,
    doing: String,
}

struct State {
    mates: Vec<Mate>,
    away: Vec<Mate>,
    chats: Vec<(String, Vec<Msg>, bool, u32)>,
    tasks: Vec<Relay>,
    waiting: Vec<Waiting>,
    made: u32,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| Mutex::new(fresh()));

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn reset() {
    *state() = fresh();
}

pub fn before_asking(id: &str) {
    let mut st = state();
    if let Some(c) = st.chats.iter_mut().find(|c| c.0 == id) {
        c.1.pop();
    }
    if let Some(m) = st.mates.iter_mut().find(|m| m.id == id) {
        m.state = "idle".into();
        m.doing = None;
    }
}

fn mate(k: &str, name: &str, job: &str, rules: &str, access: &str, colour: &str, head: &str) -> Mate {
    Mate {
        id: format!("crew:{k}"),
        name: name.into(),
        job: job.into(),
        rules: rules.into(),
        model: None,
        access: access.into(),
        allowed: access_words(access).into(),
        first: true,
        look: k.into(),
        colour: colour.into(),
        hats: Hats { head: Some(head.into()), ..Hats::default() },
        fur: format!("fur-{k}"),
        state: "idle".into(),
        doing: None,
        last: None,
        unread: 0,
        ready: true,
    }
}

fn you(id: &str, text: &str, when: i64) -> Msg {
    Msg { id: id.into(), from: "you".into(), name: "You".into(), text: text.into(), at: when, ..Msg::default() }
}

fn them(id: &str, k: &str, text: &str, when: i64) -> Msg {
    let name = name_of(k);
    Msg { id: id.into(), from: format!("crew:{k}"), name, text: text.into(), at: when, ..Msg::default() }
}

fn name_of(k: &str) -> String {
    let mut c = k.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

fn steps(said: &str, list: &[(&str, &str)]) -> Option<Steps> {
    Some(Steps { said: said.into(), list: list.iter().map(|(title, kind)| Step { title: (*title).into(), kind: (*kind).into(), ok: true }).collect() })
}

fn person(k: &str) -> Person {
    Person { id: format!("crew:{k}"), name: name_of(k), look: k.into() }
}

fn fresh() -> State {
    let mut mates = vec![
        mate("scout", "Scout", "Looks things up", "Read the code, keep it short", "read", "#E8772E", "goggles"),
        mate("maker", "Maker", "Builds it", "Small changes, one at a time", "edit", "#3E6FE0", "headphones"),
        mate("critic", "Critic", "Finds what's wrong", "Be direct, say why", "read", "#9EA3B5", "glasses"),
        mate("tester", "Tester", "Tries it out", "Try it on small screens first", "edit", "#7DB443", "antenna"),
        mate("writer", "Writer", "Writes it down", "Plain words, short titles", "edit", "#DE5A8A", "beret"),
        mate("keeper", "Keeper", "Remembers decisions", "Keep notes short and dated", "read", "#7F62DE", "cap"),
    ];
    for (m, (doing, text, when, unread)) in mates.iter_mut().zip([
        (Some("Searching support mail"), "did anyone ask for it back?", at(0, 9, 28), 0),
        (Some("Building pricing.html"), "Sure, it's one file and the old price list.", at(0, 9, 19), 0),
        (None, "A bit, yeah. It's 14 px in light grey", at(0, 8, 52), 0),
        (None, "Works now on all three sizes", at(0, 9, 31), 1),
        (None, "Two titles, pick one", at(2, 16, 13), 0),
        (None, "Removed the old logo rule", at(3, 11, 6), 0),
    ]) {
        if let Some(d) = doing {
            m.state = "working".into();
            m.doing = Some(d.into());
        }
        m.last = Some(Last { text: text.into(), from: m.id.clone(), name: Some(m.name.clone()), at: when });
        m.unread = unread;
    }
    let mut scout_steps = them("s4", "scout", "Mainly the yearly toggle and the questions at the bottom. The toggle got a lot of use, about 60% of visitors clicked it last month.", at(0, 9, 25));
    scout_steps.steps = steps("Read 4 files", &[("Read pricing.html", "read"), ("Read pricing-old.html", "read"), ("Read stats.csv", "read"), ("Read faq.md", "read")]);
    let mut maker_card = them("m4", "maker", "Sure, it's one file and the old price list. I've set up a crew task. It can start when I'm done with pricing.html.", at(0, 9, 19));
    maker_card.steps = steps("Read 2 files", &[("Read pricing.html", "read"), ("Read prices.json", "read")]);
    maker_card.card = Some(Card { kind: "task".into(), goal: "Bring the toggle back".into(), project: Some("site".into()), people: vec![person("maker"), person("tester")], ..Card::default() });
    let mut critic_card = them("c4", "critic", "A bit, yeah. It's 14 px in light grey, so it reads like a footnote. I'd make the number bigger and leave the button alone.", at(0, 8, 52));
    critic_card.card = Some(Card {
        kind: "pictures".into(),
        project: Some("site".into()),
        pictures: vec![Shot { path: "shots/price-now.png".into(), label: "Now".into() }, Shot { path: "shots/price-better.png".into(), label: "Better".into() }],
        ..Card::default()
    });
    let mut tester_card = them("t4", "tester", "Works now on all three sizes. The button stays above the keyboard.", at(0, 9, 31));
    tester_card.steps = steps("Ran 6 checks", &[("Login on iPhone SE", "execute"), ("Keyboard on iPhone SE", "execute"), ("Login on iPhone 17", "execute"), ("Keyboard on iPhone 17", "execute"), ("Login on iPad", "execute"), ("Keyboard on iPad", "execute")]);
    let check = |label: &str, detail: &str| Check { label: label.into(), detail: detail.into(), ok: true };
    tester_card.card = Some(Card { kind: "checks".into(), checks: vec![check("iPhone SE", "4.7 inch"), check("iPhone 17", "6.3 inch"), check("iPad", "11 inch")], ..Card::default() });
    let mut writer_card = them("w4", "writer", "Two titles, pick one. Both lead with the login fix, since that's what people will notice.", at(2, 16, 13));
    writer_card.steps = steps("Read the launch notes", &[("Read launch-notes.md", "read")]);
    writer_card.card = Some(Card { kind: "choices".into(), choices: vec!["Logging in no longer loses your page".into(), "Aurora 0.4.2 keeps your place".into()], ..Card::default() });
    let mut keeper_card = them("k4", "keeper", "Geist. Inter looked cramped in the sidebar.", at(3, 11, 5));
    keeper_card.card = Some(Card { kind: "note".into(), title: "Use Geist on the site".into(), at: Some(at(19, 12, 0)), ..Card::default() });
    let mut asked = you("e2", "@Scout can you tell the others about the yearly toggle?", at(0, 9, 36));
    asked.mentions = vec!["crew:scout".into()];
    let mut maker_said = them("e4", "maker", "It's one file, so easy to add back. @Critic any reason we shouldn't?", at(0, 9, 37));
    maker_said.mentions = vec!["crew:critic".into()];
    let chats = vec![
        (
            "crew:scout".to_string(),
            vec![
                you("s1", "where do the rates come from?", at(0, 8, 40)),
                them("s2", "scout", "The ECB feed, in rates.ts. It updates once a day around 16:00, so mornings show yesterday's rate.", at(0, 8, 41)),
                you("s3", "what did we lose when we redid the pricing page?", at(0, 9, 24)),
                scout_steps,
                you("s5", "did anyone ask for it back?", at(0, 9, 28)),
            ],
            true,
            0,
        ),
        (
            "crew:maker".into(),
            vec![
                you("m1", "is the build still slow?", at(0, 8, 30)),
                them("m2", "maker", "Not since Tuesday. It was building the icons twice. It takes 40 seconds now.", at(0, 8, 31)),
                you("m3", "bring back the yearly toggle", at(0, 9, 18)),
                maker_card,
            ],
            true,
            0,
        ),
        (
            "crew:critic".into(),
            vec![
                them("c1", "critic", "The new footer is better. I'd still drop two links, Press and Partners.", at(0, 8, 12)),
                you("c2", "ok, taking them out", at(0, 8, 13)),
                you("c3", "is the price too small on phones?", at(0, 8, 51)),
                critic_card,
            ],
            true,
            0,
        ),
        (
            "crew:tester".into(),
            vec![
                you("t1", "login is broken on my old phone", at(0, 9, 2)),
                them("t2", "tester", "The keyboard covers the button on the SE. I've sent it to Maker.", at(0, 9, 3)),
                you("t3", "try it again on a small screen", at(0, 9, 30)),
                tester_card,
            ],
            true,
            1,
        ),
        (
            "crew:writer".into(),
            vec![
                you("w1", "can you shorten the invite email?", at(3, 10, 20)),
                them("w2", "writer", "It's four lines now. I kept the free month in, since that's the part people reply to.", at(3, 10, 21)),
                you("w3", "need a title for the 0.4.2 post", at(2, 16, 12)),
                writer_card,
            ],
            false,
            0,
        ),
        (
            "crew:keeper".into(),
            vec![
                you("k1", "who owns the staging server?", at(13, 15, 40)),
                them("k2", "keeper", "Theo set it up in October. The notes are in staging.md, in the site project.", at(13, 15, 41)),
                you("k3", "which font did we settle on?", at(3, 11, 5)),
                keeper_card,
                you("k5", "you can forget the old logo rule", at(3, 11, 6)),
                them("k6", "keeper", "Removed the old logo rule. It stays in the archive for 30 days.", at(3, 11, 6)),
            ],
            false,
            0,
        ),
        (
            "everyone".into(),
            vec![
                them("e1", "tester", "Login works on the SE again. The keyboard no longer covers the button.", at(0, 9, 31)),
                asked,
                them("e3", "scout", "We lost it in the redesign. About 60% of visitors clicked it last month.", at(0, 9, 37)),
                maker_said,
                them("e5", "critic", "Fine by me, start on monthly though. People thought we cut the price.", at(0, 9, 38)),
            ],
            false,
            3,
        ),
    ];
    let leg = |k: &str, state: &str, said: &str, doing: Option<&str>, seconds: Option<i64>| Leg {
        id: format!("crew:{k}"),
        name: name_of(k),
        look: k.into(),
        state: state.into(),
        said: said.into(),
        doing: doing.map(Into::into),
        seconds,
        files: vec![],
    };
    let tasks = vec![Relay {
        id: TASK.into(),
        title: "One pricing page".into(),
        goal: "Merge the two pricing pages.".into(),
        project: Some("site".into()),
        state: "running".into(),
        reason: String::new(),
        started: Some(at(0, 9, 12)),
        people: vec![
            leg("scout", "done", "Compared both pages, 6 notes", None, Some(48)),
            leg("maker", "working", "", Some("Building pricing.html"), None),
            leg("tester", "next", "Tries it on a phone", None, None),
            leg("critic", "waiting", "Says yes or sends it back", None, None),
            leg("writer", "waiting", "Writes up what changed", None, None),
        ],
        files: vec!["pricing.html".into()],
        session: Some("s-77d1".into()),
        pausing: false,
    }];
    State { mates, away: vec![], chats, tasks, waiting: vec![], made: 0 }
}

fn now() -> i64 {
    crate::core::now()
}

impl State {
    fn settle(&mut self) {
        let due: Vec<Waiting> = {
            let (done, wait): (Vec<Waiting>, Vec<Waiting>) = std::mem::take(&mut self.waiting).into_iter().partition(|w| w.due <= Instant::now());
            self.waiting = wait;
            done
        };
        let busy: Vec<String> = self.waiting.iter().filter(|w| w.with != "everyone").map(|w| w.with.clone()).collect();
        for w in due {
            if let Some(m) = self.mates.iter_mut().find(|m| m.id == w.with && !busy.contains(&m.id) && m.doing.is_none()) {
                m.state = "idle".into();
            }
            self.push(&w.with, w.msg);
        }
        for m in &mut self.mates {
            if busy.contains(&m.id) {
                m.state = "working".into();
            }
        }
    }

    fn push(&mut self, with: &str, msg: Msg) {
        if let Some(m) = self.mates.iter_mut().find(|m| m.id == with) {
            m.last = Some(Last { text: msg.text.clone(), from: msg.from.clone(), name: Some(msg.name.clone()), at: msg.at });
        }
        match self.chats.iter_mut().find(|c| c.0 == with) {
            Some(c) => c.1.push(msg),
            None => self.chats.push((with.to_string(), vec![msg], false, 0)),
        }
    }

    fn list(&self) -> Value {
        let ev = self.chats.iter().find(|c| c.0 == "everyone");
        let last = ev.and_then(|c| c.1.last()).map(|m| json!({"text": m.text.split(',').next(), "from": m.from, "name": m.name, "at": m.at}));
        let running = self.tasks.iter().filter(|t| t.state == "running").count();
        json!({
            "mates": self.mates,
            "everyone": {"count": self.mates.len(), "last": last, "unread": ev.map_or(0, |c| c.3)},
            "tasks": running,
            "project": "site",
        })
    }

    fn chat(&mut self, with: &str, before: Option<&str>, limit: usize) -> Option<Value> {
        if with != "everyone" && !self.mates.iter().any(|m| m.id == with) {
            return None;
        }
        if let Some(m) = self.mates.iter_mut().find(|m| m.id == with) {
            m.unread = 0;
        }
        let answering: Vec<Value> = self
            .waiting
            .iter()
            .filter(|w| w.with == with)
            .map(|w| json!({"id": w.msg.from, "name": w.msg.name, "doing": w.doing}))
            .chain(self.mates.iter().filter(|m| m.id == with && m.busy() && m.doing.is_some() && with == "crew:scout").map(|m| json!({"id": m.id, "name": m.name, "doing": m.doing})))
            .collect();
        let chat = self.chats.iter_mut().find(|c| c.0 == with);
        let (msgs, more) = match chat {
            Some(c) => {
                c.3 = 0;
                let end = before.and_then(|b| c.1.iter().position(|m| m.id == b)).unwrap_or(c.1.len());
                let start = end.saturating_sub(limit);
                (c.1[start..end].to_vec(), start > 0 || (before.is_none() && c.2))
            }
            None => (vec![], false),
        };
        Some(json!({"with": with, "messages": msgs, "more": more, "answering": answering, "count": self.mates.len()}))
    }

    fn send(&mut self, with: &str, text: &str, reply: Option<String>) -> Result<Value, String> {
        let words = text.trim();
        if words.is_empty() {
            return Err("There is nothing to send.".into());
        }
        let n = words.chars().count();
        if n > super::say::MOST {
            return Err(format!("This message is {} characters too long.", n - super::say::MOST));
        }
        if with != "everyone" && !self.mates.iter().any(|m| m.id == with) {
            return Err("That teammate isn't there anymore.".into());
        }
        self.made += 1;
        let mentions: Vec<String> = self.mates.iter().filter(|m| words.contains(&format!("@{}", m.name))).map(|m| m.id.clone()).collect();
        let mut msg = you(&format!("msg-{}-{}", now(), self.made), words, now());
        msg.mentions = mentions.clone();
        msg.reply_to = reply;
        self.push(with, msg.clone());
        let who: Vec<String> = if with == "everyone" {
            if words.contains("@everyone") {
                self.mates.iter().take(4).map(|m| m.id.clone()).collect()
            } else if mentions.is_empty() {
                self.mates.iter().find(|m| key(&m.id) == "critic").or(self.mates.first()).map(|m| vec![m.id.clone()]).unwrap_or_default()
            } else {
                mentions
            }
        } else {
            vec![with.to_string()]
        };
        for (i, id) in who.iter().enumerate() {
            let Some(m) = self.mates.iter().find(|m| &m.id == id) else { continue };
            self.made += 1;
            let reply = Msg {
                id: format!("msg-{}-{}", now() + 1, self.made),
                from: m.id.clone(),
                name: m.name.clone(),
                text: canned(key(&m.id)).into(),
                at: now() + 2 + i as i64,
                ..Msg::default()
            };
            let due = Instant::now() + Duration::from_millis(2200 + 600 * i as u64);
            self.waiting.push(Waiting { with: with.to_string(), msg: reply, due, doing: "Writing".into() });
        }
        Ok(json!({"message": msg, "answering": who}))
    }
}

fn canned(k: &str) -> &'static str {
    match k {
        "scout" => "I'll look it up and come back with what I find.",
        "maker" => "I can do that. I'll start once pricing.html is done.",
        "critic" => "Looks fine to me. Keep it small.",
        "tester" => "I'll try it on the three sizes and tell you.",
        "writer" => "I'll write two short versions and you pick one.",
        "keeper" => "Noted. I'll remember that.",
        _ => "Got it. I'll get back to you.",
    }
}

fn s<'a>(ask: &'a Value, k: &str) -> Option<&'a str> {
    ask[k].as_str()
}

fn mate_out(st: &State, id: &str) -> Result<Value, String> {
    st.mates.iter().find(|m| m.id == id).map(|m| json!(m)).ok_or_else(|| "That teammate isn't there anymore.".into())
}

fn apply(m: &mut Mate, ask: &Value) {
    if let Some(v) = s(ask, "name").map(str::trim).filter(|v| !v.is_empty()) {
        m.name = v.into();
    }
    if let Some(v) = s(ask, "job").filter(|_| !m.ready) {
        m.job = v.into();
    }
    if let Some(v) = s(ask, "rules") {
        m.rules = v.into();
    }
    if let Some(v) = s(ask, "fur") {
        m.fur = v.into();
        if let Some((_, _, c)) = FURS.iter().find(|(f, _, _)| *f == v) {
            m.colour = format!("#{c:06X}");
        }
    }
    if let Some(h) = ask["hats"].is_object().then(|| serde_json::from_value::<Hats>(ask["hats"].clone()).ok()).flatten() {
        m.hats = h;
    }
    if ask.get("model").is_some() {
        m.model = s(ask, "model").map(Into::into);
    }
    if let Some(v) = s(ask, "access").filter(|v| matches!(*v, "read" | "edit" | "full")) {
        m.access = v.into();
        m.allowed = access_words(v).into();
    }
    if let Some(v) = ask["first"].as_bool() {
        m.first = v;
    }
}

fn task_out(st: &State, id: &str) -> Result<Value, String> {
    st.tasks.iter().find(|t| t.id == id).map(|t| json!(t)).ok_or_else(|| "That crew task isn't there anymore.".into())
}

pub fn answer(op: &str, ask: &Value) -> Answer {
    if op == "files.picture" {
        let path = s(ask, "path").unwrap_or_default();
        let bytes = match path {
            "site/shots/price-now.png" => NOW_PNG,
            "site/shots/price-better.png" => BETTER_PNG,
            _ => return None,
        };
        return Some(Ok(json!({"path": format!("/work/{path}"), "name": path.rsplit('/').next(), "type": "image/webp", "size": bytes.len(), "limit": 8_388_608, "data": STANDARD.encode(bytes)})));
    }
    if !op.starts_with("crew.") {
        return None;
    }
    let mut st = state();
    st.settle();
    let id = ["mate", "task", "message"].iter().find_map(|k| s(ask, k)).unwrap_or_default().to_string();
    Some(match op {
        "crew.list" => Ok(st.list()),
        "crew.mate" => mate_out(&st, &id),
        "crew.chat" => {
            let with = s(ask, "with").unwrap_or("everyone");
            let limit = ask["limit"].as_u64().unwrap_or(60).clamp(1, 200) as usize;
            st.chat(with, s(ask, "before"), limit).ok_or_else(|| "That teammate isn't there anymore.".into())
        }
        "crew.send" => {
            let reply = s(ask, "reply_to").map(Into::into);
            st.send(s(ask, "to").unwrap_or("everyone"), s(ask, "text").unwrap_or_default(), reply)
        }
        "crew.pick" => {
            let with = st.chats.iter().find(|c| c.1.iter().any(|m| m.id == id)).map(|c| c.0.clone()).unwrap_or_else(|| "everyone".into());
            st.send(&with, s(ask, "choice").unwrap_or_default(), None)
        }
        "crew.stop" => {
            let with = s(ask, "with").unwrap_or_default().to_string();
            st.waiting.retain(|w| w.with != with);
            if let Some(m) = st.mates.iter_mut().find(|m| m.id == with) {
                m.state = "idle".into();
                m.doing = None;
            }
            Ok(json!({}))
        }
        "crew.new" => {
            let name = s(ask, "name").map(str::trim).unwrap_or_default();
            if name.is_empty() {
                Err("A teammate needs a name.".into())
            } else {
                st.made += 1;
                let mut m = Mate {
                    id: name.to_lowercase().replace(' ', "-"),
                    state: "idle".into(),
                    access: "read".into(),
                    allowed: access_words("read").into(),
                    first: true,
                    fur: "fur-teal".into(),
                    colour: "#1D9F8C".into(),
                    ..Mate::default()
                };
                if st.mates.iter().any(|o| o.id == m.id) {
                    m.id = format!("{}-{}", m.id, st.made);
                }
                apply(&mut m, ask);
                m.look = format!("{} {}", m.fur, m.hats.head.clone().unwrap_or_default());
                st.mates.push(m.clone());
                Ok(json!(m))
            }
        }
        "crew.edit" => match st.mates.iter_mut().find(|m| m.id == id) {
            Some(m) => {
                apply(m, ask);
                Ok(json!(m))
            }
            None => Err("That teammate isn't there anymore.".into()),
        },
        "crew.remove" => match st.mates.iter().position(|m| m.id == id) {
            Some(i) => {
                let m = st.mates.remove(i);
                if m.ready {
                    st.away.push(m);
                }
                Ok(json!({}))
            }
            None => Err("That teammate isn't there anymore.".into()),
        },
        "crew.away" => Ok(json!({"mates": st.away})),
        "crew.bring" => match st.away.iter().position(|m| m.id == id) {
            Some(i) => {
                let m = st.away.remove(i);
                st.mates.push(m.clone());
                Ok(json!(m))
            }
            None => Err("That teammate isn't there anymore.".into()),
        },
        "crew.looks" => Ok(json!({
            "colours": FURS.iter().map(|(f, n, c)| json!({"fur": f, "name": n, "colour": format!("#{c:06X}")})).collect::<Vec<_>>(),
            "head": [{"id": "beanie", "name": "Beanie"}, {"id": "cap", "name": "Cap"}, {"id": "crown", "name": "Crown"}, {"id": "headphones", "name": "Headphones"}, {"id": "party", "name": "Party hat"}],
            "face": [{"id": "glasses", "name": "Glasses"}, {"id": "goggles", "name": "Goggles"}],
            "neck": [{"id": "scarf", "name": "Scarf"}, {"id": "bowtie", "name": "Bow tie"}],
            "feet": [{"id": "shoes", "name": "Sneakers"}, {"id": "boots", "name": "Boots"}],
        })),
        "crew.tasks" => Ok(json!({"tasks": st.tasks.iter().map(|t| json!({
            "id": t.id, "title": t.title, "goal": t.goal, "project": t.project, "state": t.state, "started": t.started,
            "now": t.people.iter().find(|l| l.state == "working").map(|l| l.name.clone()), "people": t.people.len(),
        })).collect::<Vec<_>>()})),
        "crew.task" => task_out(&st, &id),
        "crew.task_new" => new_task(&mut st, ask),
        "crew.task_pause" | "crew.task_start" | "crew.task_stop" => {
            let to = match op {
                "crew.task_pause" => "paused",
                "crew.task_start" => "running",
                _ => "stopped",
            };
            match st.tasks.iter_mut().find(|t| t.id == id) {
                Some(t) if to == "running" && t.state == "running" => Err("This crew task is already running.".into()),
                Some(t) => {
                    t.state = to.into();
                    t.reason = if to == "stopped" { "You stopped it.".into() } else { String::new() };
                    for l in t.people.iter_mut() {
                        if to == "stopped" && l.state == "working" {
                            l.state = "stopped".into();
                        }
                        if to == "running" && l.state == "stopped" {
                            l.state = "working".into();
                        }
                    }
                    let out = json!(t);
                    Ok(out)
                }
                None => Err("That crew task isn't there anymore.".into()),
            }
        }
        "crew.task_tell" => {
            let text = s(ask, "text").unwrap_or_default().trim().to_string();
            if text.is_empty() {
                Err("There is nothing to send.".into())
            } else if !st.tasks.iter().any(|t| t.id == id) {
                Err("That crew task isn't there anymore.".into())
            } else {
                st.made += 1;
                let m = you(&format!("msg-{}-{}", now(), st.made), &text, now());
                st.push("everyone", m);
                Ok(json!({}))
            }
        }
        _ => return None,
    })
}

fn new_task(st: &mut State, ask: &Value) -> Result<Value, String> {
    let from = s(ask, "from").map(str::to_string);
    let card = from.as_ref().and_then(|f| st.chats.iter().flat_map(|c| c.1.iter()).find(|m| &m.id == f)).and_then(|m| m.card.clone());
    let mut people: Vec<String> = ask["people"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(Into::into)).collect();
    let mut goal = s(ask, "goal").unwrap_or_default().trim().to_string();
    let mut project = s(ask, "project").map(str::to_string);
    if let Some(c) = &card {
        if people.is_empty() {
            people = c.people.iter().map(|p| p.id.clone()).collect();
        }
        if goal.is_empty() {
            goal = c.goal.clone();
        }
        project = project.or_else(|| c.project.clone());
    }
    if people.is_empty() {
        return Err("Pick who does it.".into());
    }
    if goal.is_empty() {
        return Err("Say what the crew should do.".into());
    }
    let title = s(ask, "title").filter(|t| !t.is_empty()).map_or_else(|| goal.trim_end_matches('.').chars().take(40).collect(), str::to_string);
    let id = format!("relay-{}", now() * 1000 + i64::from(st.made));
    st.made += 1;
    let legs: Vec<Leg> = people
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let m = st.mates.iter().find(|m| &m.id == p);
            Leg {
                id: p.clone(),
                name: m.map_or_else(|| p.clone(), |m| m.name.clone()),
                look: m.map_or_else(String::new, |m| m.look.clone()),
                state: if i == 0 { "working".into() } else if i == 1 { "next".into() } else { "waiting".into() },
                said: m.map_or_else(String::new, |m| m.job.clone()),
                doing: (i == 0).then(|| "Reading the goal".to_string()),
                seconds: None,
                files: vec![],
            }
        })
        .collect();
    let relay = Relay {
        id: id.clone(),
        title,
        goal: goal.clone(),
        project,
        state: "running".into(),
        reason: String::new(),
        started: Some(now()),
        people: legs,
        files: vec![],
        session: Some(format!("s-{}", st.made)),
        pausing: false,
    };
    st.tasks.insert(0, relay.clone());
    if let Some(f) = from {
        for c in st.chats.iter_mut() {
            for m in c.1.iter_mut().filter(|m| m.id == f) {
                if let Some(card) = m.card.as_mut() {
                    card.started = Some(id.clone());
                }
            }
        }
    }
    Ok(json!(relay))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_chat_and_send() {
        reset();
        let list = answer("crew.list", &json!({})).and_then(Result::ok).unwrap_or_default();
        assert_eq!(list["mates"].as_array().map(Vec::len), Some(6));
        assert_eq!(list["everyone"]["unread"], 3);
        let chat = answer("crew.chat", &json!({"with": "crew:writer"})).and_then(Result::ok).unwrap_or_default();
        assert_eq!(chat["more"], false);
        assert_eq!(chat["messages"].as_array().map(Vec::len), Some(4));
        let last = chat["messages"][3]["id"].as_str().unwrap_or_default().to_string();
        let older = answer("crew.chat", &json!({"with": "crew:writer", "before": last, "limit": 2})).and_then(Result::ok).unwrap_or_default();
        assert_eq!(older["messages"].as_array().map(Vec::len), Some(2));
        assert_eq!(older["more"], true);
        let sent = answer("crew.send", &json!({"to": "everyone", "text": "@Scout hi"})).and_then(Result::ok).unwrap_or_default();
        assert_eq!(sent["answering"], json!(["crew:scout"]));
        let bad = answer("crew.send", &json!({"to": "everyone", "text": "  "}));
        assert!(matches!(bad, Some(Err(_))));
        let made = answer("crew.task_new", &json!({"from": "m4"})).and_then(Result::ok).unwrap_or_default();
        assert_eq!(made["people"].as_array().map(Vec::len), Some(2));
        assert!(answer("files.read", &json!({})).is_none());
        reset();
    }
}
