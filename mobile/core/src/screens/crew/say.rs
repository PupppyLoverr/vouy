use super::data::Mate;
use super::look;
use crate::app::{Cmd, Cx, Event, Screen};
use crate::kit::{self, Tab};
use crate::ui::{Node, Return, center, div, icon, input, row, text};

pub const MOST: usize = 6000;

#[derive(Default)]
pub struct Say {
    pub open: bool,
    pub text: String,
    pub reply: Option<(String, String)>,
}

pub trait Talks: Screen + Sized {
    fn say(&mut self) -> &mut Say;
    fn sent(&mut self, cx: &mut Cx, text: String);
    fn stop(&mut self, _cx: &mut Cx) {}
    fn start(&mut self, _cx: &mut Cx) {
        self.say().open = true;
    }
    fn more(&mut self, cx: &mut Cx);
}

pub struct Bar<'a> {
    pub hint: &'a str,
    pub wave: &'a str,
    pub stop: bool,
    pub mates: &'a [Mate],
}

pub fn last_word(s: &str) -> &str {
    s.rsplit(char::is_whitespace).next().unwrap_or("")
}

pub fn mention_query(s: &str) -> Option<&str> {
    last_word(s).strip_prefix('@')
}

pub fn put_mention(s: &str, name: &str) -> String {
    let cut = s.len() - last_word(s).len();
    format!("{}@{name} ", &s[..cut])
}

pub fn too_long(s: &str) -> Option<String> {
    let n = s.chars().count();
    (n > MOST).then(|| format!("This message is {} characters too long.", n - MOST))
}

pub fn send<S: Talks>(s: &mut S, cx: &mut Cx) {
    let words = s.say().text.trim().to_string();
    if words.is_empty() {
        return;
    }
    if let Some(why) = too_long(&words) {
        return cx.sorry(why);
    }
    let say = s.say();
    say.text.clear();
    say.open = false;
    cx.blur();
    cx.tap(crate::app::Tap::Light);
    s.sent(cx, words);
}

pub fn heard<S: Talks>(s: &mut S, event: &Event) {
    if let Event::Heard { text, .. } = event {
        let say = s.say();
        say.open = true;
        say.text = text.clone();
    }
}

fn open<S: Talks>(s: &mut S, cx: &mut Cx) {
    s.start(cx);
}

pub fn bar<S: Talks>(cx: &mut Cx, say: &Say, b: Bar) -> Node {
    let t = cx.t;
    let plus = center().wh(44., 46.).say("Add").shrink0().child(icon("plus", 25.)).tap(|s: &mut S, cx| s.more(cx));
    let mic = center().wh(44., 46.).say("Dictate").shrink0().color(t.text).child(icon("mic", 23.)).tap(|s: &mut S, cx| {
        open(s, cx);
        cx.cmd(Cmd::Listen { on: true });
    });
    let middle = if say.open {
        input(say.text.clone(), b.hint)
            .flex1()
            .font(17., 24.)
            .pl(6.)
            .hint_color(t.soft)
            .keys(crate::ui::Keys::Text, Return::Send)
            .focus_now(true)
            .typed(|s: &mut S, _cx, words| s.say().text = words.into())
            .submit(send::<S>)
    } else {
        let pad = if b.stop { 40. } else { 0. };
        text(b.hint).font(17., 24.).color(t.soft).text_center().one_line().flex1().pl(pad).tap(open::<S>)
    };
    let last = if say.open {
        let ready = !say.text.trim().is_empty();
        Some(kit::round_button(&t, "arrow-up", "Send", ready, !ready).tap(send::<S>))
    } else if b.stop {
        let mark = kit::stop_mark().bg(t.bg);
        Some(center().size(40.).shrink0().round(20.).bg(t.text).say("Stop").child(mark).tap(|s: &mut S, cx| s.stop(cx)))
    } else {
        None
    };
    let pill = kit::tinted(row().h(48.).px(4.), &t, kit::pill_tint(&t), 10., 24.).child(plus).child(middle).child(mic).kids(last);
    let mut inside = div();
    if say.open {
        if let Some(q) = mention_query(&say.text).filter(|_| !b.mates.is_empty()) {
            inside = inside.kids(mentions::<S>(cx, q, b.mates));
        }
        if let Some((_, name)) = &say.reply {
            inside = inside.child(reply_bar::<S>(cx, name));
        }
    }
    inside = inside.child(pill);
    if cx.keyboard <= 0. {
        inside = inside.child(kit::tab_row(&t, Tab::Crew));
    }
    kit::foot(cx, b.wave, inside)
}

fn reply_bar<S: Talks>(cx: &Cx, name: &str) -> Node {
    let t = &cx.t;
    kit::glass(row().h(40.).pl(16.).pr(4.).mb(10.).gap(8.), t, 20.)
        .child(icon("reply", 17.).color(t.muted))
        .child(text(format!("Replying to {name}")).text_size(15.).color(t.muted).one_line().flex1())
        .child(center().size(36.).say("Don't reply").child(icon("close", 17.)).tap(|s: &mut S, _cx| s.say().reply = None))
}

fn mentions<S: Talks>(cx: &mut Cx, q: &str, mates: &[Mate]) -> Option<Node> {
    let q = q.to_lowercase();
    let mut rows = Vec::new();
    for m in mates.iter().filter(|m| m.name.to_lowercase().starts_with(&q)).take(6) {
        let name = m.name.clone();
        let face = look::face(cx, m, 34., false);
        rows.push(mention_row(cx, face, &m.name, &m.job, rows.is_empty()).tap(move |s: &mut S, _cx| {
            let say = s.say();
            say.text = put_mention(&say.text, &name);
        }));
    }
    if "everyone".starts_with(&q) {
        let face = center().size(34.).child(icon("crew", 22.));
        rows.push(mention_row(cx, face, "everyone", "The whole crew, up to 4", rows.is_empty()).tap(|s: &mut S, _cx| {
            let say = s.say();
            say.text = put_mention(&say.text, "everyone");
        }));
    }
    if rows.is_empty() {
        return None;
    }
    Some(kit::glass(crate::ui::col().p(6.).mb(10.), &cx.t, 20.).kids(rows))
}

fn mention_row(cx: &Cx, face: Node, name: &str, job: &str, on: bool) -> Node {
    let t = &cx.t;
    row()
        .gap(12.)
        .h(48.)
        .px(12.)
        .round(14.)
        .when(on, |n| n.bg(t.fill2))
        .child(face)
        .child(text(name).text_size(17.).weight(500).nowrap())
        .child(text(job).text_size(15.).color(t.muted).one_line().flex1().text_right())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mentions_replace_the_last_word() {
        assert_eq!(mention_query("hi @Sc"), Some("Sc"));
        assert_eq!(mention_query("hi Sc"), None);
        assert_eq!(mention_query("@"), Some(""));
        assert_eq!(put_mention("ok then @sc", "Scout"), "ok then @Scout ");
        assert_eq!(put_mention("@", "Critic"), "@Critic ");
        assert!(too_long(&"a".repeat(MOST)).is_none());
        assert_eq!(too_long(&"a".repeat(MOST + 120)).as_deref(), Some("This message is 120 characters too long."));
    }
}
