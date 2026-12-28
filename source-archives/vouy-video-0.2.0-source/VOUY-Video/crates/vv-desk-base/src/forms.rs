//! Small dialogs made of labelled fields, for things that need two or three values.

use std::rc::Rc;

use gpui::{App, AppContext, Context, Entity, IntoElement, Render, SharedString, Window, div, prelude::*, px};

use crate::theme::{Sizes, Theme};
use crate::ui::{Choose, InputEvent, Look, Rgb, TextInput, answer, choice, close_top, color_field, field, form, h, nth, number, segmented, select, to_hex, toggle, v};

/// How many labels a thing can have. A label is a number in the film file and has no colour.
const LABEL_COUNT: usize = 8;

/// The names of the labels, "None" first.
fn label_names() -> Vec<String> {
    std::iter::once("None".to_string()).chain((1..=LABEL_COUNT).map(|n| format!("Label {n}"))).collect()
}

enum Kind {
    Text(Entity<TextInput>),
    Number { value: f64, min: f64, max: f64, unit: &'static str },
    Toggle(bool),
    Choice { names: Vec<&'static str>, on: usize },
    Label(u8),
    Color(Rgb),
}

enum Spec {
    Text(String, bool),
    Kind(Kind),
}

/// The fields of a form, in order.
#[derive(Default)]
pub struct Fields(Vec<(SharedString, Spec)>);

impl Fields {
    pub fn new() -> Self {
        Self::default()
    }

    fn add(mut self, name: &str, s: Spec) -> Self {
        self.0.push((name.to_string().into(), s));
        self
    }

    pub fn text(self, name: &str, value: &str) -> Self {
        self.add(name, Spec::Text(value.into(), false))
    }

    /// Text on several lines.
    pub fn lines(self, name: &str, value: &str) -> Self {
        self.add(name, Spec::Text(value.into(), true))
    }

    pub fn number(self, name: &str, value: f64, min: f64, max: f64, unit: &'static str) -> Self {
        self.add(name, Spec::Kind(Kind::Number { value, min, max, unit }))
    }

    pub fn toggle(self, name: &str, on: bool) -> Self {
        self.add(name, Spec::Kind(Kind::Toggle(on)))
    }

    pub fn choice(self, name: &str, names: &[&'static str], on: usize) -> Self {
        self.add(name, Spec::Kind(Kind::Choice { names: names.to_vec(), on }))
    }

    pub fn color(self, name: &str, c: Rgb) -> Self {
        self.add(name, Spec::Kind(Kind::Color(c)))
    }

    /// One of the labels, 0 for none.
    pub fn label(self, name: &str, on: u8) -> Self {
        self.add(name, Spec::Kind(Kind::Label(on)))
    }
}

/// What was filled in, by position. The text of a colour is its hex value.
pub struct Values(Vec<(String, f64)>);

impl Values {
    pub fn text(&self, i: usize) -> String {
        self.0[i].0.clone()
    }

    /// Numbers, and the index of a choice or label.
    pub fn number(&self, i: usize) -> f64 {
        self.0[i].1
    }

    pub fn on(&self, i: usize) -> bool {
        self.0[i].1 != 0.
    }
}

struct Form {
    fields: Vec<(SharedString, Kind)>,
    /// The main answer, for Enter in a number.
    submit: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
}

impl Form {
    fn values(&self, cx: &App) -> Values {
        let of = |k: &Kind| match k {
            Kind::Text(t) => (t.read(cx).text().trim().to_string(), 0.),
            Kind::Number { value, .. } => (String::new(), *value),
            Kind::Toggle(on) => (String::new(), *on as u8 as f64),
            Kind::Choice { on, .. } => (String::new(), *on as f64),
            Kind::Label(on) => (String::new(), *on as f64),
            Kind::Color(c) => (to_hex(*c), 0.),
        };
        Values(self.fields.iter().map(|(_, k)| of(k)).collect())
    }
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let me = cx.entity();
        let rows = self.fields.iter().enumerate().map(|(i, (name, kind))| {
            let me = me.clone();
            let id = nth("field", i as u64);
            let set = move |cx: &mut App, f: &dyn Fn(&mut Kind)| {
                me.update(cx, |s, cx| {
                    f(&mut s.fields[i].1);
                    cx.notify();
                })
            };
            let label = s.body.on(div()).text_color(t.dim).child(name.clone());
            let beside = |el: gpui::AnyElement| h().justify_between().gap(px(12.)).min_h(s.h_row).child(label).child(el).into_any_element();
            match kind {
                Kind::Text(input) => {
                    let name = s.body.on(div()).text_color(t.dim).child(name.clone());
                    v().gap(px(4.)).child(name).child(field(input)).into_any_element()
                }
                Kind::Number { value, min, max, unit } => beside(
                    number(id, *value)
                        .range(*min, *max)
                        .unit(*unit)
                        .decimals(2)
                        .width(px(96.))
                        .open(i == 0)
                        .on_enter({
                            let submit = self.submit.clone();
                            move |window, cx| submit.iter().for_each(|f| f(window, cx))
                        })
                        .on_change(move |n, _, _, cx| {
                            set(cx, &|k| {
                                if let Kind::Number { value, .. } = k {
                                    *value = n;
                                }
                            })
                        })
                        .into_any_element(),
                ),
                Kind::Toggle(on) => beside(toggle(id, *on).on_change(move |on, _, cx| set(cx, &|k| *k = Kind::Toggle(on))).into_any_element()),
                Kind::Choice { names, on } => beside(
                    segmented(id, names.iter().map(|n| choice(*n)).collect(), *on, move |i, _, cx| {
                        set(cx, &|k| {
                            if let Kind::Choice { on, .. } = k {
                                *on = i;
                            }
                        })
                    })
                    .into_any_element(),
                ),
                Kind::Color(c) => {
                    beside(div().w(px(132.)).child(color_field(id, *c, move |c, _, _, cx| set(cx, &|k| *k = Kind::Color(c))).solid()).into_any_element())
                }
                Kind::Label(on) => {
                    let names: Vec<Choose> = label_names().into_iter().map(Choose::from).collect();
                    let on = (*on as usize).min(LABEL_COUNT);
                    beside(div().w(px(132.)).child(select(id, names, Some(on), move |n, _, cx| set(cx, &|k| *k = Kind::Label(n as u8)))).into_any_element())
                }
            }
        });
        let rows: Vec<_> = rows.collect();
        v().gap(s.gap_rows).children(rows)
    }
}

/// Opens a form. `then` gets the values when the user agrees.
pub fn open(title: &str, note: &str, fields: Fields, yes: &str, window: &mut Window, cx: &mut App, then: impl Fn(&Values, &mut Window, &mut App) + 'static) {
    let then = Rc::new(then);
    let mut first = None;
    let mut inputs = vec![];
    let fields = fields.0.into_iter().map(|(name, spec)| {
        let kind = match spec {
            Spec::Kind(k) => k,
            Spec::Text(value, lines) => {
                let input = cx.new(|cx| {
                    let i = TextInput::new("", cx);
                    if lines { i.multiline().rows(4) } else { i }.with_text(value)
                });
                if !lines {
                    inputs.push(input.clone());
                }
                first.get_or_insert(input.clone());
                Kind::Text(input)
            }
        };
        (name, kind)
    });
    let fields: Vec<_> = fields.collect();
    let view = cx.new(|_| Form { fields, submit: None });
    let finish = {
        let (view, then) = (view.clone(), then.clone());
        move |window: &mut Window, cx: &mut App| {
            let values = view.read(cx).values(cx);
            then(&values, window, cx);
        }
    };
    let submit = finish.clone();
    // Weak, or the form would hold itself.
    let (weak, main) = (view.downgrade(), then.clone());
    view.update(cx, |f, _| {
        f.submit = Some(Rc::new(move |window, cx| {
            let Some(view) = weak.upgrade() else { return };
            let values = view.read(cx).values(cx);
            close_top(window, cx);
            main(&values, window, cx);
        }))
    });
    for i in inputs {
        let submit = submit.clone();
        window
            .subscribe(&i, cx, move |_, e: &InputEvent, window, cx| {
                if matches!(e, InputEvent::Submit(_)) {
                    let submit = submit.clone();
                    window.defer(cx, move |window, cx| {
                        close_top(window, cx);
                        submit(window, cx);
                    });
                }
            })
            .detach();
    }
    form(
        title.to_string(),
        note.to_string(),
        Some(view.into()),
        crate::files::FORM,
        vec![answer("Cancel", Look::Soft, |_, _| {}), answer(yes.to_string(), Look::Primary, finish)],
        window,
        cx,
    );
    if let Some(i) = first {
        i.update(cx, |i, cx| i.focus_all(window, cx));
    }
}

/// Asks for one line of text. An empty answer changes nothing.
pub fn ask(title: &str, name: &str, value: &str, yes: &str, window: &mut Window, cx: &mut App, then: impl Fn(String, &mut Window, &mut App) + 'static) {
    open(title, "", Fields::new().text(name, value), yes, window, cx, move |v, window, cx| {
        let text = v.text(0);
        if !text.is_empty() {
            then(text, window, cx);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_is_a_number_with_a_name_and_no_colour() {
        let names = label_names();
        assert_eq!(names.len(), LABEL_COUNT + 1);
        assert_eq!((names[0].as_str(), names[3].as_str(), names[8].as_str()), ("None", "Label 3", "Label 8"));
    }
}
