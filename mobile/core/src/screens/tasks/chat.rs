use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::ask::{self, Asking};
use super::compose::{self, Bar, Writes, Writing};
use super::rows::{self, Look};
use crate::app::{Cmd, Cx, Draft, Event, Route, Screen};
use crate::core::{TaskState, TaskView};
use crate::kit::{self, Tab};
use crate::screens::settings::Phone;
use crate::screens::voice::{RATES, VoiceSet};
use crate::ui::{Node, On, Row as StackRow, act, col, div, hash, icon, one, rgba, scroll, stack, text};
use crate::view::{Row, RowKind};

const KEEP: usize = 80;

pub fn first_steps(v: &TaskView) -> Option<i64> {
    v.changed.iter().find(|r| matches!(r.kind, RowKind::Steps { running: false, .. })).map(|r| r.id)
}

pub fn helper_steps(v: &TaskView) -> Option<i64> {
    v.changed.iter().rev().find(|r| matches!(&r.kind, RowKind::Steps { steps, .. } if steps.iter().any(|s| s.icon == crate::view::StepIcon::Agent))).map(|r| r.id)
}

struct Turn {
    edits: Vec<crate::view::FileChange>,
    end: i64,
    answer: Option<i64>,
}

pub struct Chat {
    id: String,
    upto: Option<i64>,
    since: u64,
    tick: u64,
    rows: HashMap<i64, (Arc<Row>, u64)>,
    order: Vec<i64>,
    open: HashSet<i64>,
    details: HashSet<String>,
    away: bool,
    loading: bool,
    speaking: Option<i64>,
    asking: Asking,
    writing: Writing,
    watched: bool,
    keep: usize,
    heard: Option<i64>,
    told: (Option<i64>, Option<String>),
}

fn fresh(heard: &mut Option<i64>, last: i64, ready: bool) -> bool {
    if !ready {
        return false;
    }
    heard.replace(last).is_some_and(|was| was != last)
}

impl Chat {
    pub fn new(id: &str, upto: Option<i64>) -> Self {
        Self {
            id: id.into(),
            upto,
            since: 0,
            tick: 0,
            rows: HashMap::new(),
            order: Vec::new(),
            open: upto.into_iter().collect(),
            details: HashSet::new(),
            away: false,
            loading: false,
            speaking: None,
            asking: Asking::default(),
            writing: Writing::default(),
            watched: false,
            keep: KEEP,
            heard: None,
            told: (None, None),
        }
    }

    fn merge(&mut self, v: &mut TaskView) {
        for r in std::mem::take(&mut v.changed) {
            self.tick += 1;
            let same = self.rows.get(&r.id).is_some_and(|(old, _)| **old == r);
            if !same {
                self.rows.insert(r.id, (Arc::new(r), self.tick));
            }
        }
        self.order = std::mem::take(&mut v.order);
        self.since = v.rev;
    }

    fn pull(&mut self, cx: &mut Cx) -> Option<TaskView> {
        let task = cx.task(&self.id)?;
        let mut v = task.view(self.since);
        if v.rev < self.since {
            self.rows.clear();
            self.since = 0;
            v = task.view(0);
        }
        self.merge(&mut v);
        if self.order.iter().any(|id| !self.rows.contains_key(id)) {
            let mut all = task.view(0);
            self.rows.clear();
            self.merge(&mut all);
        }
        if !v.order.is_empty() && self.rows.len() > self.order.len() {
            let keep: HashSet<i64> = self.order.iter().copied().collect();
            self.rows.retain(|id, _| keep.contains(id));
        }
        Some(v)
    }

    pub fn retry(&mut self, cx: &mut Cx, key: String) {
        if let Some(task) = cx.task(&self.id) {
            task.retry(key);
        }
    }

    pub fn discard(&mut self, cx: &mut Cx, key: String) {
        if let Some(task) = cx.task(&self.id) {
            task.discard(key);
        }
    }

    pub fn toggle_steps(&mut self, cx: &mut Cx, id: i64) {
        if self.upto.is_some() {
            return cx.back();
        }
        if !self.open.remove(&id) {
            self.open.insert(id);
        }
    }

    pub fn toggle_detail(&mut self, _cx: &mut Cx, id: &str) {
        if !self.details.remove(id) {
            self.details.insert(id.to_string());
        }
    }

    pub fn speak(&mut self, cx: &mut Cx, words: &str) {
        if self.speaking.is_some() {
            self.speaking = None;
            return cx.cmd(Cmd::Hush);
        }
        let id = self.rows.values().find(|(r, _)| matches!(&r.kind, RowKind::Answer { text, .. } if text == words)).map(|(r, _)| r.id);
        self.speaking = id.or(Some(0));
        let set = cx.parts.get::<VoiceSet>().clone();
        cx.cmd(Cmd::Speak { text: words.to_string(), voice: set.voice.to_lowercase(), rate: RATES[set.speed.min(2)] });
    }

    pub fn play(&mut self, cx: &mut Cx, id: i64, file: &str) {
        let again = self.speaking == Some(id);
        if self.speaking.take().is_some() {
            cx.cmd(Cmd::Hush);
        }
        if !again {
            self.speaking = Some(id);
            cx.cmd(Cmd::Play { path: file.to_string() });
        }
    }

    fn aloud(&mut self, cx: &mut Cx, v: &TaskView) {
        let last = self.order.iter().rev().find_map(|id| match self.rows.get(id).map(|(r, _)| &r.kind) {
            Some(RowKind::Answer { text, .. }) => Some((*id, text.clone())),
            _ => None,
        });
        let (id, words) = last.unwrap_or((0, String::new()));
        let ready = self.upto.is_none() && !v.opening && v.online && v.state == TaskState::Idle;
        let answered = fresh(&mut self.told.0, id, ready) && !words.is_empty();
        let ask = v.asks.first().filter(|_| self.upto.is_none());
        let asked = ask.map(|a| a.id.clone());
        if self.told.1 != asked {
            if let Some(a) = ask {
                cx.announce(format!("Vouy asks: {}", a.question));
            }
            self.told.1 = asked;
        }
        let aloud = cx.parts.get::<Phone>().aloud;
        if answered && !aloud {
            cx.announce("Vouy answered.");
        }
        if fresh(&mut self.heard, id, ready) && !words.is_empty() && self.speaking.is_none() && aloud {
            self.speak(cx, &words);
        }
    }

    pub fn older(&mut self, cx: &mut Cx) {
        if self.loading {
            return;
        }
        let Some(task) = cx.task(&self.id) else { return };
        self.loading = true;
        cx.wait(task.load_older(), |s: &mut Chat, cx, got| {
            s.loading = false;
            if let Err(e) = got {
                cx.sorry(e.to_string());
            }
        });
    }

    pub fn approve(&mut self, cx: &mut Cx, ask: String, option: String) {
        if self.asking.settled(&ask) {
            self.answer(cx, ask, option);
        }
    }

    pub fn answer(&mut self, cx: &mut Cx, ask: String, option: String) {
        if self.asking.sending {
            return;
        }
        let Some(task) = cx.task(&self.id) else { return };
        self.asking.sending = true;
        cx.wait(task.answer(ask, option), |s: &mut Chat, cx, got| {
            s.asking.sending = false;
            match got {
                Ok(crate::core::Answered::Late(by)) => cx.toast(super::ask::late(by.as_deref())),
                Ok(_) => {}
                Err(e) => cx.sorry(e.to_string()),
            }
        });
    }

    fn current(&self, cx: &mut Cx) -> Option<crate::view::AskView> {
        cx.task(&self.id)?.view(u64::MAX).asks.into_iter().next()
    }

    pub fn pick_option(&mut self, _cx: &mut Cx, i: usize) {
        let step = self.asking.step;
        if let Some(p) = self.asking.picks.get_mut(step) {
            *p = Some(i);
        }
        if let Some(o) = self.asking.other.get_mut(step) {
            o.clear();
        }
        self.asking.typing = false;
    }

    pub fn start_other(&mut self, _cx: &mut Cx) {
        self.asking.typing = true;
        if let Some(p) = self.asking.picks.get_mut(self.asking.step) {
            *p = None;
        }
    }

    pub fn type_other(&mut self, words: &str) {
        if let Some(o) = self.asking.other.get_mut(self.asking.step) {
            *o = words.to_string();
        }
    }

    pub fn skip_question(&mut self, cx: &mut Cx) {
        let step = self.asking.step;
        if let Some(p) = self.asking.picks.get_mut(step) {
            *p = None;
        }
        if let Some(o) = self.asking.other.get_mut(step) {
            o.clear();
        }
        self.advance(cx);
    }

    pub fn next_question(&mut self, cx: &mut Cx) {
        let step = self.asking.step;
        let ready = self.asking.picks.get(step).copied().flatten().is_some() || self.asking.other.get(step).is_some_and(|o| !o.trim().is_empty());
        if ready {
            self.advance(cx);
        }
    }

    fn advance(&mut self, cx: &mut Cx) {
        let Some(a) = self.current(cx) else { return };
        self.asking.typing = false;
        cx.blur();
        if self.asking.step + 1 < a.questions.len() {
            self.asking.step += 1;
            let step = self.asking.step;
            if self.asking.picks.get(step).copied().flatten().is_none() && self.asking.other.get(step).is_none_or(|o| o.is_empty()) {
                self.asking.picks[step] = (!a.questions[step].options.is_empty()).then_some(0);
            }
            return;
        }
        let words = ask::reply(&a, &self.asking);
        self.answer(cx, a.id, words);
    }

    fn more(&mut self, cx: &mut Cx) {
        if self.upto.is_none() && self.order.len() > self.keep {
            self.keep += KEEP;
        } else {
            self.older(cx);
        }
    }

    fn turns(&self, order: &[i64]) -> Vec<Turn> {
        let mut out: Vec<Turn> = Vec::new();
        for id in order {
            let Some((r, _)) = self.rows.get(id) else { continue };
            if matches!(r.kind, RowKind::User { .. }) || out.is_empty() {
                out.push(Turn { edits: Vec::new(), end: *id, answer: None });
            }
            let Some(turn) = out.last_mut() else { continue };
            turn.end = *id;
            match &r.kind {
                RowKind::Steps { steps, .. } => {
                    turn.answer = None;
                    turn.edits.extend(steps.iter().flat_map(|s| s.files.iter().cloned()));
                }
                RowKind::Answer { .. } => turn.answer = Some(*id),
                RowKind::User { .. } => turn.answer = None,
                _ => {}
            }
        }
        out
    }

    fn shown(&self) -> Vec<i64> {
        let Some(at) = self.upto.and_then(|u| self.order.iter().position(|id| *id == u)) else {
            let mut from = self.order.len().saturating_sub(self.keep);
            while from > 0 && !self.rows.get(&self.order[from]).is_some_and(|(r, _)| matches!(r.kind, RowKind::User { .. })) {
                from -= 1;
            }
            return self.order[from..].to_vec();
        };
        let mut end = at;
        while end + 1 < self.order.len() && !self.rows.get(&self.order[end + 1]).is_some_and(|(r, _)| matches!(r.kind, RowKind::User { .. })) {
            end += 1;
        }
        self.order[..=end].to_vec()
    }

    fn answer_menu(&self, cx: &mut Cx, id: i64) {
        if let Some(RowKind::Answer { text, .. }) = self.rows.get(&id).map(|(r, _)| &r.kind) {
            reply_menu(cx, text);
        }
    }

    fn list(&self, cx: &mut Cx, v: &TaskView, cwd: &str, pad: f32) -> Node {
        let t = cx.t;
        let order = self.shown();
        let turns = self.turns(&order);
        let ends: HashMap<i64, usize> = turns.iter().enumerate().map(|(i, turn)| (turn.end, i)).collect();
        let busy = matches!(v.state, TaskState::Working | TaskState::Waiting) && self.upto.is_none();
        let room = (cx.room.w.min(800.) - 2. * kit::edge(cx)).max(0.) as u16;
        let every = self.upto.is_none() && cx.parts.get::<Phone>().steps == "all";
        let scale = (cx.reading() * 100.).round() as u16;
        let mut kids: Vec<StackRow> = Vec::with_capacity(order.len() + turns.len() + 2);
        if v.older && self.loading && self.upto.is_none() {
            kids.push(one("older", u64::from(t.dark), move || rows::older(&t)));
        }
        for id in &order {
            let Some((r, rev)) = self.rows.get(id) else { continue };
            let look = Look {
                open: self.open.contains(id) != every,
                details: if self.details.is_empty() { vec![] } else { step_ids(r).into_iter().filter(|s| self.details.contains(s)).collect() },
                cwd: cwd.to_string(),
                room,
                scale,
            };
            if let RowKind::Media { path, sound } = &r.kind {
                let (id, path, sound, kept, playing, cwd) = (*id, path.clone(), *sound, super::media::kept(cx, path), self.speaking == Some(*id), cwd.to_string());
                let h = hash((rev, &kept, playing, t.dark));
                kids.push(one(("row", id), h, move || super::media::draw(&t, id, &path, sound, &kept, playing, &cwd)));
                continue;
            }
            match &r.kind {
                RowKind::Answer { blocks, .. } if blocks.len() > rows::PART => {
                    for (k, at) in rows::parts(blocks).into_iter().enumerate() {
                        let h = hash((&blocks[at.0..at.1], &look, t.dark, k == 0));
                        let (id, r, look) = (*id, r.clone(), look.clone());
                        kids.push(one(("row", id, k), h, move || rows::part(&t, &r, &look, at).hold(move |c: &mut Chat, cx| c.answer_menu(cx, id))));
                    }
                }
                _ => {
                    let h = hash((rev, &look, t.dark));
                    let (id, r, answer) = (*id, r.clone(), matches!(r.kind, RowKind::Answer { .. }));
                    kids.push(one(("row", id), h, move || rows::draw(&t, &r, &look).when(answer, |n| n.hold(move |c: &mut Chat, cx| c.answer_menu(cx, id)))));
                }
            }
            let Some(&i) = ends.get(id) else { continue };
            let last = i + 1 == turns.len();
            if last && busy {
                continue;
            }
            let turn = &turns[i];
            let (files, added, removed) = rows::sums(&turn.edits);
            let undo = (files > 0).then(|| self.id.clone());
            let words = turn.answer.and_then(|a| match self.rows.get(&a).map(|(r, _)| &r.kind) {
                Some(RowKind::Answer { text, .. }) => Some(text.clone()),
                _ => None,
            });
            if let Some(words) = words.filter(|_| files > 0 || (last && v.state == TaskState::Idle)) {
                let speaking = self.speaking == Some(*id);
                let h = hash((&words, files, speaking, t.dark));
                kids.push(one(("acts", *id), h, move || div().child(rows::actions(&t, words.clone(), undo.clone(), speaking).mt(-4.))));
            }
            if files > 0 && !cx.pane {
                let cwd = cwd.to_string();
                let narrow = room < 300;
                let h = hash((files, added, removed, &cwd, t.dark, narrow));
                kids.push(one(("changes", *id), h, move || rows::changes(&t, files, added, removed, cwd.clone(), narrow)));
            }
        }
        if order.is_empty() && !v.opening {
            kids.push(one("empty", u64::from(t.dark), move || text("Nothing here yet. Tell Vouy what to do.").font(17., 26.).color(t.muted)));
        }
        let top = cx.room.top + 69. + if v.online { 0. } else { 34. };
        let side = ((cx.room.w - 760.) / 2.).max(kit::edge(cx));
        let body = col().min_h(cx.room.h).at_end().pad(top, side, pad, side).child(stack(16., kids));
        scroll()
            .inset(0.)
            .key("chat")
            .starts_at_end()
            .act(On::Top, act(|s: &mut Chat, cx, _| s.more(cx)))
            .act(On::Scrolled, act(|s: &mut Chat, _, said| s.away = !said.on))
            .child(body)
    }

    fn jump(&self, cx: &Cx, pad: f32) -> Node {
        let t = &cx.t;
        kit::glass(crate::ui::center().size(44.).color(t.text).say("Jump to the end").role(crate::ui::Role::Button), t, 22.)
            .abs()
            .right(20.)
            .bottom(pad - 54.)
            .key("jump")
            .child(icon("arrow-down", 21.))
            .tap(|s: &mut Chat, cx| {
                s.away = false;
                cx.scroll_to_end();
            })
    }

    fn gone(cx: &Cx) -> Node {
        let t = &cx.t;
        let list = kit::list(cx, "", 120., [kit::failed(t, "This task isn't here anymore. It may have been deleted on your server.")]);
        kit::page(cx, list, [kit::top(cx, kit::back(t), "", "", None)])
    }
}

fn step_ids(r: &Row) -> Vec<String> {
    match &r.kind {
        RowKind::Steps { steps, .. } => steps.iter().map(|s| s.id.clone()).collect(),
        _ => vec![],
    }
}

impl Writes for Chat {
    fn writing(&mut self) -> &mut Writing {
        &mut self.writing
    }

    fn send(&mut self, cx: &mut Cx, d: Draft) {
        if self.upto.is_some() {
            let id = self.id.clone();
            cx.swap(Route::Task(id));
            cx.under(move |c: &mut Chat, cx| c.send(cx, d.clone()));
            return;
        }
        let Some(task) = cx.task(&self.id) else {
            compose::put_back(cx, &self.id, &d);
            return cx.sorry("This task isn't here anymore.");
        };
        let plan = d.plan.then(|| crate::screens::write::plan_first(&task.view(0).options));
        if matches!(plan, Some(None)) {
            compose::put_back(cx, &self.id, &d);
            return cx.sorry("This task can't plan first.");
        }
        self.away = false;
        cx.draft(&self.id).plan = false;
        if d.files.is_empty() && plan.is_none() {
            return task.send(crate::screens::write::plain(&d), vec![]);
        }
        let key = self.id.clone();
        let server = self.id.split_once('/').map_or_else(|| cx.here(), |(s, _)| s.to_string());
        let up = crate::screens::write::Up { core: cx.core.clone(), server, cwd: task.cwd(), all: false };
        let (first, ready) = (task.clone(), crate::screens::write::prepare(d.clone(), Some(up)));
        let work = async move {
            if let Some(p) = plan.flatten() {
                first.set_option(p.option, p.value).await.map_err(|e| e.to_string())?;
            }
            ready.await
        };
        cx.finish(work, move |_: Option<&mut Chat>, cx, got| match got {
            Ok(ready) => task.clone().send(ready.text, ready.pictures),
            Err(why) => {
                compose::put_back(cx, &key, &d);
                cx.sorry(why);
            }
        });
    }

    fn stop(&mut self, cx: &mut Cx) {
        let Some(task) = cx.task(&self.id) else { return };
        cx.wait(task.stop(), |_: &mut Chat, cx, got| {
            if let Err(e) = got {
                cx.sorry(e.to_string());
            }
        });
    }
}

fn reply_menu(cx: &mut Cx, words: &str) {
    let words = words.to_string();
    let items = vec![("copy".to_string(), "Copy".to_string()), ("report".into(), "Report this reply".into())];
    crate::screens::settings::choose(cx, "", items, "", move |cx, pick| {
        if pick == "report" {
            crate::screens::settings::report(cx, &words, "A reply in a task");
        } else {
            cx.copy(words.clone());
            cx.toast("Copied");
        }
    });
}

impl Screen for Chat {
    fn close(&mut self, cx: &mut Cx) {
        if self.speaking.take().is_some() {
            cx.cmd(Cmd::Hush);
        }
        if self.watched
            && let Some(task) = cx.task(&self.id)
        {
            task.unwatch();
        }
    }

    fn event(&mut self, _cx: &mut Cx, event: &Event) {
        if matches!(event, Event::Spoke) {
            self.speaking = None;
        }
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        if !self.watched
            && let Some(task) = cx.task(&self.id)
        {
            task.watch();
            self.watched = true;
        }
        let Some(v) = self.pull(cx) else { return Self::gone(cx) };
        self.aloud(cx, &v);
        let key = self.id.clone();
        self.writing.settle(cx, &key);
        let t = cx.t;
        let cwd = cx.task(&self.id).map(|task| task.cwd()).unwrap_or_default();
        let ask = if self.upto.is_none() { v.asks.first().cloned() } else { None };
        if let Some(a) = &ask {
            self.asking.fit(a);
        }
        let big = cx.grow().max(1.);
        let pad = if self.writing.on {
            crate::screens::write::low(cx) + (120. + if cx.draft(&key).files.is_empty() { 0. } else { 76. }) * big
        } else {
            ask.as_ref().map_or(if cx.pane { 198. } else { 206. }, ask::room) * big
        };
        let wall = cx.style().chat_wall.clone();
        let mut page = div().key("task");
        match wall.as_ref().and_then(|w| kit::wall(cx, w)) {
            Some(w) => page = page.child(w),
            None => page = page.bg(t.bg),
        }
        let content = if v.opening && self.order.is_empty() {
            div().inset(0.).child(div().pt(cx.room.top + 160.).child(kit::loading(&t)))
        } else {
            self.list(cx, &v, &cwd, pad)
        };
        page = page.child(content);
        if wall.is_some() {
            page = page.child(chat_top(cx));
        } else {
            page = page.child(kit::top_fade(cx));
        }
        let sub = format!("{} on {}", v.project, super::short(&v.server));
        if cx.pane {
            let words = col().abs().left(24.).right(14.).top(cx.room.top).key("top").child(text(v.title.clone()).font(17., 21.).weight(600).one_line());
            page = page.child(words.child(text(sub).font(14., 19.).color(t.muted).one_line()));
        } else {
            let tools = kit::clus(&t, [kit::part("todo", "Plan").go(Route::Plan(self.id.clone())), kit::part("more", "More").go(Route::TaskMenu(self.id.clone()))]);
            page = page.child(kit::top(cx, kit::back(&t), &v.title, &sub, Some(tools)));
        }
        if !v.online {
            page = page.child(
                text("Offline. You're seeing what was saved.")
                    .font(14., 20.)
                    .color(t.muted)
                    .text_center()
                    .abs()
                    .left(20.)
                    .right(20.)
                    .top(cx.room.top + 58.)
                    .key("offline"),
            );
        }
        if let Some(note) = v.note.clone() {
            page = page.child(
                kit::glass(crate::ui::row().gap(10.).px(16.).py(10.).abs().left(20.).right(20.).top(cx.room.top + 56.).key("note"), &t, 18.)
                    .child(text(note).font(14., 20.).flex1())
                    .child(text("OK").weight(600).text_size(15.).role(crate::ui::Role::Button).tap(|s: &mut Chat, cx| {
                        if let Some(task) = cx.task(&s.id) {
                            task.dismiss_note();
                        }
                    })),
            );
        }
        match &ask {
            Some(a) if a.kind == "question" => page = page.child(ask::question(cx, a, &self.asking)),
            Some(a) => page = page.child(ask::approval(cx, a, &v.project, self.asking.sending)),
            None => {
                let running = v.state == TaskState::Working && self.upto.is_none();
                let bar = Bar { hint: if running && cx.room.w < 360. { "Tell Vouy" } else { "Tell Vouy more" }, key: &self.id, running, voice: Some(self.id.clone()) };
                page = page.child(compose::composer::<Chat>(cx, &self.writing, bar, Tab::Tasks, wall.is_some()));
            }
        }
        if self.away && self.upto.is_none() {
            page = page.child(self.jump(cx, pad));
        }
        page
    }
}

fn chat_top(cx: &Cx) -> Node {
    let h = cx.room.top + 69.;
    let shade = if cx.t.dark { rgba(8, 11, 30, 1.) } else { rgba(255, 255, 255, 1.) };
    div()
        .abs()
        .left(0.)
        .right(0.)
        .top(0.)
        .h(180.)
        .child(div().abs().left(0.).right(0.).top(0.).h(h).blur(5.).fade(180., &[(0., 1.), (0.6, 1.), (1., 0.)]))
        .child(div().abs().left(0.).right(0.).top(0.).h(180.).gradient(180., &[(0., shade.alpha(0.42)), (84. / 180., shade.alpha(0.38)), (1., shade.alpha(0.))]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::{FileChange, StepIcon, StepView};

    #[test]
    fn only_answers_that_come_later_are_read() {
        let mut heard = None;
        assert!(!fresh(&mut heard, 0, false));
        assert!(!fresh(&mut heard, 7, false));
        assert!(!fresh(&mut heard, 7, true));
        assert!(!fresh(&mut heard, 7, true));
        assert!(!fresh(&mut heard, 9, false));
        assert!(fresh(&mut heard, 9, true));
    }

    fn row(id: i64, kind: RowKind) -> Row {
        Row { id, kind }
    }

    fn user(id: i64) -> Row {
        row(id, RowKind::User { text: "hi".into(), pictures: 0, key: None, waiting: false, failed: false })
    }

    fn steps(id: i64, files: u32) -> Row {
        let f = FileChange { path: format!("f{id}"), added: files, removed: 1, lines: vec![] };
        let s = StepView { id: format!("s{id}"), icon: StepIcon::Edit, verb: "Edited".into(), label: "f".into(), running: false, failed: false, output: String::new(), files: vec![f], note: None };
        row(id, RowKind::Steps { summary: "Edited 1 file".into(), running: false, failed: false, steps: vec![s] })
    }

    fn answer(id: i64) -> Row {
        row(id, RowKind::Answer { blocks: vec![], text: format!("a{id}") })
    }

    fn chat(rows: Vec<Row>, upto: Option<i64>) -> Chat {
        let mut c = Chat::new("demo/x", upto);
        c.order = rows.iter().map(|r| r.id).collect();
        for r in rows {
            c.rows.insert(r.id, (Arc::new(r), 1));
        }
        c
    }

    #[test]
    fn turns_collect_edits_and_last_answer() {
        let c = chat(vec![user(1), steps(2, 3), answer(3), user(4), answer(5)], None);
        let turns = c.turns(&c.order);
        assert_eq!(turns.len(), 2);
        assert_eq!((turns[0].end, turns[0].edits.len(), turns[0].answer), (3, 1, Some(3)));
        assert_eq!((turns[1].end, turns[1].edits.len()), (5, 0));
    }

    #[test]
    fn steps_view_ends_with_its_turn() {
        let c = chat(vec![user(1), steps(2, 3), answer(3), user(4), answer(5)], Some(2));
        assert_eq!(c.shown(), vec![1, 2, 3]);
        assert!(c.open.contains(&2));
    }
}
