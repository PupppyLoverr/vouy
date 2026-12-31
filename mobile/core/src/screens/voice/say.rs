use crate::app::{Cmd, Cx, Event, Screen};
use crate::kit::{self, Look};
use crate::ui::{Node, Role, center, div, icon, input, row, text, white};

pub type Send = fn(&mut Cx, String);

pub struct Say {
    pub head: &'static str,
    pub hint: &'static str,
    pub action: &'static str,
    pub text: String,
    pub send: Send,
    pub listen: bool,
    heard: Option<String>,
}

impl Say {
    pub fn new(head: &'static str, hint: &'static str, action: &'static str, send: Send) -> Self {
        Self { head, hint, action, text: String::new(), send, listen: false, heard: None }
    }

    pub fn listening(mut self) -> Self {
        self.listen = true;
        self
    }

    fn mic(&mut self, cx: &mut Cx) {
        if self.heard.take().is_some() {
            cx.cmd(Cmd::Listen { on: false });
            return;
        }
        self.heard = Some(self.text.clone());
        cx.blur();
        cx.cmd(Cmd::Listen { on: true });
    }

    fn go(&mut self, cx: &mut Cx) {
        let words = self.text.trim().to_string();
        if words.is_empty() {
            return;
        }
        if self.heard.take().is_some() {
            cx.cmd(Cmd::Listen { on: false });
        }
        self.text.clear();
        cx.back();
        (self.send)(cx, words);
    }
}

impl Screen for Say {
    fn open(&mut self, cx: &mut Cx) {
        if self.listen && !super::live::on() {
            self.mic(cx);
        }
    }

    fn close(&mut self, cx: &mut Cx) {
        if self.heard.take().is_some() {
            cx.cmd(Cmd::Listen { on: false });
        }
    }

    fn event(&mut self, cx: &mut Cx, event: &Event) {
        let Some(base) = self.heard.clone() else { return };
        match event {
            Event::Heard { text, done } => {
                self.text = if base.trim().is_empty() { text.clone() } else { format!("{} {text}", base.trim_end()) };
                if *done {
                    self.heard = None;
                    cx.cmd(Cmd::Listen { on: false });
                }
            }
            Event::HeardError { reason } => {
                self.heard = None;
                cx.sorry(reason.clone());
            }
            _ => {}
        }
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let on = self.heard.is_some();
        let words = if on {
            let shown = if self.text.is_empty() { text("Listening").color(t.muted) } else { text(self.text.clone()) };
            shown.font(17., 25.)
        } else {
            input(self.text.clone(), self.hint)
                .multi(5)
                .font(17., 25.)
                .focus_now(true)
                .typed(|s: &mut Say, _, v| s.text = v.into())
                .submit(|s: &mut Say, cx| s.go(cx))
        };
        let mic = center()
            .size(36.)
            .round(18.)
            .abs()
            .right(6.)
            .bottom(6.)
            .say(if on { "Stop listening" } else { "Dictate" })
            .role(Role::Button)
            .when(on, |n| n.bg(t.info).color(white(1.)))
            .when(!on, |n| n.color(t.muted))
            .child(icon("mic", 19.))
            .tap(|s: &mut Say, cx| s.mic(cx));
        let can = on || !super::live::on();
        let boxed = div().mx(18.).mb(14.).pad(13., if can { 40. } else { 16. }, 13., 16.).min_h(76.).round(14.).bg(super::tides::well(&t)).child(words).when(can, |n| n.child(mic));
        let pair = row()
            .gap(8.)
            .px(18.)
            .child(kit::bt(&t, "Cancel", Look::Fill).grow(0.).basis(140.).does(|cx| cx.back()))
            .child(kit::bt(&t, self.action, Look::Main).when(self.text.trim().is_empty(), |n| n.opacity(0.45)).tap(|s: &mut Say, cx| s.go(cx)));
        kit::sheet(cx, self.head, None, [boxed, pair])
    }
}
