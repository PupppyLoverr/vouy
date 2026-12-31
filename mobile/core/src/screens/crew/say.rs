use serde_json::{Value, json};

use crate::app::{Cx, Draft, Screen};
use crate::kit::{self, Tab};
use crate::screens::write::{self, Ask};
use crate::ui::{Node, Role, center, div, icon, row, text};

pub const MOST: usize = 6000;

#[derive(Default)]
pub struct Say {
    pub open: bool,
    pub fresh: bool,
    pub reply: Option<(String, String)>,
}

impl Say {
    pub fn settle(&mut self, cx: &mut Cx, key: &str) {
        let back = cx.uncovered();
        if std::mem::take(&mut cx.draft(key).added) || (self.open && back) {
            self.open = true;
            self.fresh = cx.keyboard <= 0.;
        } else if cx.keyboard > 0. {
            self.fresh = false;
            self.open |= cx.draft(key).ready();
        } else if self.open && !self.fresh && !cx.covered() && !cx.draft(key).ready() && !write::listening(key) {
            self.open = false;
            self.reply = None;
        }
    }

    pub fn begin(&mut self) {
        self.open = true;
        self.fresh = true;
    }
}

pub trait Talks: Screen + Sized {
    fn say(&mut self) -> &mut Say;
    fn ask(&self) -> Option<(&'static str, Value)> {
        None
    }
    fn sent(&mut self, _cx: &mut Cx, _got: Value) {}
    fn stop(&mut self, _cx: &mut Cx) {}
    fn start(&mut self, _cx: &mut Cx) {
        self.say().begin();
    }
    fn more(&mut self, cx: &mut Cx);
}

pub struct Bar<'a> {
    pub key: &'a str,
    pub hint: &'a str,
    pub wave: &'a str,
    pub stop: bool,
}

pub fn too_long(s: &str) -> Option<String> {
    let n = s.chars().count();
    (n > MOST).then(|| format!("This message is {} characters too long.", n - MOST))
}

fn send<S: Talks>(s: &mut S, cx: &mut Cx, key: String, d: Draft) {
    let phone = d.files.iter().any(|f| write::needs_upload(f, true));
    let cwd = if phone { write::crew_place(cx, &d) } else { String::new() };
    if phone && cwd.is_empty() {
        cx.draft(&key).give_back(&d);
        return cx.sorry("Pick a project first, so the files have a place on the server.");
    }
    let Some((op, mut args)) = s.ask() else {
        return cx.draft(&key).give_back(&d);
    };
    cx.blur();
    s.say().open = false;
    let reply = s.say().reply.take();
    args["op"] = json!(op);
    if op == "crew.send" {
        args["reply_to"] = json!(reply.as_ref().map(|(id, _)| id));
        args["model"] = json!(write::picked_model(&d));
    }
    let (core, server) = (cx.core.clone(), cx.here());
    let up = phone.then(|| write::Up { core: core.clone(), server: server.clone(), cwd, all: true });
    let ready = write::prepare(d.clone(), up);
    let work = async move {
        let words = ready.await?.text;
        if let Some(why) = too_long(&words) {
            return Err(why);
        }
        args["text"] = json!(words);
        core.call(&server, args).await
    };
    cx.finish(work, move |s: Option<&mut S>, cx, got| {
        cx.forget("crew");
        match got {
            Ok(v) => {
                if let Some(s) = s {
                    s.sent(cx, v);
                }
            }
            Err(why) => {
                cx.draft(&key).give_back(&d);
                if let Some(s) = s {
                    s.say().begin();
                    s.say().reply = reply;
                }
                cx.sorry(why);
            }
        }
    });
}

pub fn bar<S: Talks>(cx: &mut Cx, say: &Say, b: Bar) -> Node {
    let t = cx.t;
    if say.open {
        let key = b.key.to_string();
        let mut ask = Ask::new(move |s: &mut S, cx, d| send(s, cx, key.clone(), d)).busy(b.stop).focus(say.fresh && !cx.covered()).crew().stop(|s: &mut S, cx| s.stop(cx));
        if let Some((_, name)) = &say.reply {
            ask = ask.above(reply_bar::<S>(cx, name));
        }
        return write::composer(cx, b.key, b.hint, ask);
    }
    let plus = center().wh(44., 46.).say("Add").shrink0().child(icon("plus", 25.)).tap(|s: &mut S, cx| s.more(cx));
    let key = b.key.to_string();
    let mic = center().wh(44., 46.).say("Dictate").shrink0().color(t.text).child(icon("mic", 23.)).tap(move |s: &mut S, cx| {
        s.start(cx);
        write::dictate(cx, &key);
    });
    let draft = cx.draft(b.key).text.lines().next().map(str::to_string).filter(|l| !l.trim().is_empty());
    let ink = if draft.is_some() { t.text } else { t.soft };
    let words = draft.unwrap_or_else(|| b.hint.to_string());
    let pad = if b.stop { 40. } else { 0. };
    let middle = text(words).font(17., 24.).color(ink).text_center().one_line().flex1().pl(pad).role(Role::Button).tap(|s: &mut S, cx| s.start(cx));
    let last = b.stop.then(|| {
        let mark = kit::stop_mark().bg(t.bg);
        center().size(40.).shrink0().round(20.).bg(t.text).say("Stop").child(mark).tap(|s: &mut S, cx| s.stop(cx))
    });
    let pill = kit::tinted(row().h(48.).px(4.), &t, kit::pill_tint(&t), 10., 24.).child(plus).child(middle).child(mic).kids(last);
    kit::foot(cx, b.wave, div().child(pill).child(kit::tab_row(&t, Tab::Crew)))
}

fn reply_bar<S: Talks>(cx: &Cx, name: &str) -> Node {
    let t = &cx.t;
    kit::glass(row().h(40.).pl(16.).pr(4.).mb(10.).gap(8.), t, 20.)
        .child(icon("reply", 17.).color(t.muted))
        .child(text(format!("Replying to {name}")).text_size(15.).color(t.muted).one_line().flex1())
        .child(center().size(36.).say("Don't reply").child(icon("close", 17.)).tap(|s: &mut S, _cx| s.say().reply = None))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_messages_say_by_how_much() {
        assert!(too_long(&"a".repeat(MOST)).is_none());
        assert_eq!(too_long(&"a".repeat(MOST + 120)).as_deref(), Some("This message is 120 characters too long."));
    }
}
