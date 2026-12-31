use std::sync::Arc;

use serde_json::Value;

use crate::app::{App, Cx, How, Screen};
use crate::kit::{self, Look};
use crate::ui::{Keys, Node, Return, Role, col, icon, input, row, scroll, text};

type Pick = Arc<dyn Fn(&mut Cx, &str) + Send + Sync>;

pub struct Choose {
    head: String,
    items: Vec<(String, String)>,
    on: String,
    pick: Pick,
}

pub fn choose(cx: &mut App, head: &str, items: Vec<(String, String)>, on: &str, pick: impl Fn(&mut Cx, &str) + Send + Sync + 'static) {
    cx.present(Choose { head: head.into(), items, on: on.into(), pick: Arc::new(pick) }, How::Sheet);
}

impl Screen for Choose {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let rows: Vec<Node> = self
            .items
            .iter()
            .map(|(id, name)| {
                let id = id.clone();
                let on = id == self.on;
                row()
                    .h(52.)
                    .px(18.)
                    .key(&id)
                    .role(Role::Button)
                    .picked(on)
                    .child(text(name.clone()).font(17., 24.).flex1().one_line())
                    .when(on, |n| n.child(icon("check", 21.).color(t.info)))
                    .tap(move |s: &mut Choose, cx| {
                        let pick = s.pick.clone();
                        cx.back();
                        pick(cx, &id);
                    })
            })
            .collect();
        kit::sheet(cx, &self.head, None, [scroll().max_h((cx.room.h * 0.6).max(240.)).child(col().kids(rows))])
    }
}

pub enum Save {
    Post(&'static str, Value),
    Done,
    Wrong(String),
}

type Saver = Arc<dyn Fn(&mut Cx, &str) -> Save + Send + Sync>;
type After = Arc<dyn Fn(&mut App, &Value) + Send + Sync>;

pub struct Typed {
    pub head: String,
    pub text: String,
    pub hint: String,
    pub note: String,
    pub word: String,
    pub keys: Keys,
    pub secure: bool,
    pub why: Option<String>,
    pub busy: bool,
    save: Saver,
    after: Option<After>,
}

impl Typed {
    pub fn new(head: &str, text: &str, hint: &str, save: impl Fn(&mut Cx, &str) -> Save + Send + Sync + 'static) -> Self {
        Self {
            head: head.into(),
            text: text.into(),
            hint: hint.into(),
            note: String::new(),
            word: "Save".into(),
            keys: Keys::Text,
            secure: false,
            why: None,
            busy: false,
            save: Arc::new(save),
            after: None,
        }
    }

    pub fn note(mut self, words: &str) -> Self {
        self.note = words.into();
        self
    }

    pub fn word(mut self, words: &str) -> Self {
        self.word = words.into();
        self
    }

    pub fn keys(mut self, keys: Keys) -> Self {
        self.keys = keys;
        self
    }

    pub fn secure(mut self) -> Self {
        self.secure = true;
        self
    }

    pub fn then(mut self, f: impl Fn(&mut App, &Value) + Send + Sync + 'static) -> Self {
        self.after = Some(Arc::new(f));
        self
    }

    pub fn open(self, cx: &mut App) {
        cx.present(self, How::Sheet);
    }

    fn go(&mut self, cx: &mut Cx) {
        if self.busy {
            return;
        }
        let save = self.save.clone();
        match save(cx, self.text.trim()) {
            Save::Done => cx.back(),
            Save::Wrong(why) => self.why = Some(why),
            Save::Post(op, args) => {
                self.busy = true;
                self.why = None;
                cx.post(op, args, |s: &mut Typed, cx, got| {
                    s.busy = false;
                    match got {
                        Ok(v) => {
                            let after = s.after.clone();
                            cx.back();
                            if let Some(f) = after {
                                f(cx, &v);
                            }
                        }
                        Err(why) => s.why = Some(why),
                    }
                });
            }
        }
    }
}

impl Screen for Typed {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let mut field = input(self.text.clone(), self.hint.clone())
            .h(52.)
            .px(16.)
            .bg(t.fill2)
            .round(14.)
            .text_size(17.)
            .key("field")
            .focus_now(true)
            .keys(self.keys, Return::Done)
            .typed(|s: &mut Typed, _cx, words| {
                s.text = words.into();
                s.why = None;
            })
            .submit(|s: &mut Typed, cx| s.go(cx));
        if self.secure {
            field = field.secure();
        }
        let note = match &self.why {
            Some(why) => Some(text(why.clone()).color(t.bad)),
            None => (!self.note.is_empty()).then(|| text(self.note.clone()).color(t.muted)),
        };
        let word = if self.busy { "Saving" } else { self.word.as_str() };
        kit::sheet(
            cx,
            &self.head,
            None,
            [
                row().px(18.).child(field.flex1()),
                note.map_or_else(col, |n| col().px(18.).pt(10.).child(n.font(15., 21.))),
                row().px(18.).pt(18.).child(kit::bt(&t, word, Look::Main).when(self.busy, |n| n.opacity(0.6)).tap(|s: &mut Typed, cx| s.go(cx))),
            ],
        )
    }
}

type Then = Arc<dyn Fn(&mut Cx) + Send + Sync>;

pub struct Confirm {
    head: String,
    words: String,
    word: String,
    then: Then,
}

pub fn confirm(cx: &mut App, head: &str, words: &str, word: &str, then: impl Fn(&mut Cx) + Send + Sync + 'static) {
    cx.present(Confirm { head: head.into(), words: words.into(), word: word.into(), then: Arc::new(then) }, How::Sheet);
}

impl Screen for Confirm {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let yes = kit::bt(&t, self.word.clone(), Look::Bad).tap(|s: &mut Confirm, cx| {
            let then = s.then.clone();
            cx.back();
            then(cx);
        });
        kit::sheet(
            cx,
            &self.head,
            None,
            [
                col().px(18.).child(text(self.words.clone()).font(16., 23.).color(t.muted)),
                row().px(18.).pt(20.).gap(10.).child(kit::bt(&t, "Cancel", Look::Fill).does(|cx| cx.back())).child(yes),
            ],
        )
    }
}

pub struct Words {
    head: String,
    lines: Vec<String>,
}

pub fn words(cx: &mut App, head: &str, lines: &[&str]) {
    cx.present(Words { head: head.into(), lines: lines.iter().map(|l| (*l).to_string()).collect() }, How::Sheet);
}

impl Screen for Words {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let body = col().gap(12.).px(18.).kids(self.lines.iter().map(|l| text(l.clone()).font(16., 23.).color(t.soft).can_pick()));
        kit::sheet(cx, &self.head, None, [scroll().max_h((cx.room.h * 0.62).max(240.)).child(body)])
    }
}
