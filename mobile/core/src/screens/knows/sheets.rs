use crate::app::{Cx, Screen};
use crate::kit::{self, Look};
use crate::ui::{Node, Role, col, div, icon, input, row, text};

type Then = Box<dyn Fn(&mut Cx) + Send + Sync>;
type ThenText = Box<dyn Fn(&mut Cx, &str) + Send + Sync>;

pub struct Confirm {
    pub head: String,
    pub words: String,
    pub yes: String,
    pub then: Then,
}

impl Confirm {
    pub fn new(head: &str, words: &str, yes: &str, then: impl Fn(&mut Cx) + Send + Sync + 'static) -> Self {
        Self { head: head.into(), words: words.into(), yes: yes.into(), then: Box::new(then) }
    }
}

impl Screen for Confirm {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let cancel = kit::bt(&t, "Cancel", Look::Fill).basis(140.).grow(0.).does(|cx| cx.back());
        let yes = kit::bt(&t, self.yes.clone(), Look::Bad).tap(|s: &mut Confirm, cx| {
            (s.then)(cx);
            cx.back();
        });
        kit::sheet(
            cx,
            &self.head,
            None,
            [
                text(self.words.clone()).font(16., 23.).color(t.muted).px(18.),
                row().gap(8.).px(18.).pt(18.).child(cancel).child(yes),
            ],
        )
    }
}

pub struct Choose {
    pub head: String,
    pub items: Vec<(String, String, String)>,
    pub on: String,
    pub then: ThenText,
}

impl Choose {
    pub fn new(head: &str, items: Vec<(String, String, String)>, on: &str, then: impl Fn(&mut Cx, &str) + Send + Sync + 'static) -> Self {
        Self { head: head.into(), items, on: on.into(), then: Box::new(then) }
    }
}

impl Screen for Choose {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let rows: Vec<Node> = self
            .items
            .iter()
            .map(|(id, title, about)| {
                let id = id.clone();
                let picked = id == self.on;
                let mut line = kit::line(title.clone(), about.clone());
                if picked {
                    line = line.right(icon("check", 20.).color(t.text));
                }
                line.node(&t).role(Role::Button).say(title.clone()).picked(picked).tap(move |s: &mut Choose, cx| {
                    (s.then)(cx, &id);
                    cx.back();
                })
            })
            .collect();
        kit::sheet(cx, &self.head, None, [kit::grp(&t, rows).mx(10.)])
    }
}

pub struct Field {
    pub head: String,
    pub text: String,
    pub hint: String,
    pub note: String,
    pub yes: String,
    pub lines: usize,
    pub then: ThenText,
}

impl Field {
    pub fn new(head: &str, text: &str, hint: &str, yes: &str, then: impl Fn(&mut Cx, &str) + Send + Sync + 'static) -> Self {
        Self { head: head.into(), text: text.into(), hint: hint.into(), note: String::new(), yes: yes.into(), lines: 1, then: Box::new(then) }
    }

    pub fn note(mut self, words: &str) -> Self {
        self.note = words.into();
        self
    }

    fn done(&mut self, cx: &mut Cx) {
        let words = self.text.trim().to_string();
        if words.is_empty() {
            return;
        }
        (self.then)(cx, &words);
        cx.back();
    }
}

impl Screen for Field {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let mut field = input(self.text.clone(), self.hint.clone())
            .px(16.)
            .py(14.)
            .bg(t.fill2)
            .round(14.)
            .font(17., 24.)
            .hint_color(t.muted)
            .key("field")
            .focus_now(true)
            .typed(|s: &mut Field, _cx, words| s.text = words.into());
        field = if self.lines > 1 { field.multi(self.lines).min_h(120.) } else { field.submit(|s: &mut Field, cx| s.done(cx)) };
        let cancel = kit::bt(&t, "Cancel", Look::Fill).basis(140.).grow(0.).does(|cx| cx.back());
        let yes = kit::bt(&t, self.yes.clone(), Look::Main).tap(|s: &mut Field, cx| s.done(cx)).when(self.text.trim().is_empty(), |n| n.opacity(0.45));
        let note = (!self.note.is_empty()).then(|| text(self.note.clone()).font(15., 21.).color(t.muted).px(18.).pt(10.));
        kit::sheet(cx, &self.head, None, [div().px(18.).child(field)].into_iter().chain(note).chain([row().gap(8.).px(18.).pt(18.).child(cancel).child(yes)]))
    }
}

pub fn words_page(cx: &Cx, head: &str, sub: &str, body: &str, mono: bool) -> Node {
    let t = cx.t;
    let words = text(body.to_string()).font(if mono { 14. } else { 16. }, if mono { 21. } else { 24. }).can_pick();
    let words = if mono { words.mono() } else { words };
    col()
        .child(super::heading(head))
        .when(!sub.is_empty(), |n| n.child(text(sub.to_string()).font(15., 21.).color(t.muted).px(24.).mt(-10.).pb(16.)))
        .child(div().mx(16.).p(16.).bg(t.code).round(14.).child(words))
}
