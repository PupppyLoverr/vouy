//! The treatment of the film as a sheet: what it says, for whom, how long, and what is still open.

use std::rc::Rc;

use gpui::{App, Context, Entity, IntoElement, Render, Window, div, prelude::*, px};
use vv_core::edit::Command;
use vv_core::papers::{Source, Treatment, TreatmentPatch};

use crate::names::length_name;
use crate::papers::{self, Last, follow, seconds_of, written};
use crate::state::app;
use crate::theme::{Sizes, Theme};
use crate::ui::{InputEvent, Look, Scroller, TextInput, Tone, answer, close_top, field, form, h, measure, nth, scroll_area, toast, toggle, v};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Request,
    Says,
    Audience,
    Length,
    Style,
    Order,
    Open,
}

use Field::*;

const FIELDS: [(Field, &str, &str); 7] = [
    (Request, "What you asked for", "What should the film be?"),
    (Says, "What the film says", "The one thing that people keep"),
    (Audience, "For whom", ""),
    (Length, "How long", "Such as 45 or 1:20"),
    (Style, "Style", "How it looks and sounds"),
    (Order, "How it runs", "From the first picture to the last"),
    (Open, "Still open", "One question in each line"),
];

fn read(t: &Treatment, f: Field) -> String {
    match f {
        Request => t.request.clone(),
        Says => t.says.clone(),
        Audience => t.audience.clone(),
        Length if t.seconds > 0. => length_name(t.seconds),
        Length => String::new(),
        Style => t.style.clone(),
        Order => t.order.clone(),
        Open => t.open.join("\n"),
    }
}

/// Only what the person changed is written, so what an AI wrote meanwhile in another field stays.
fn patch(changed: &[(Field, String)]) -> (TreatmentPatch, bool) {
    let (mut p, mut wrong) = (TreatmentPatch::default(), false);
    for (f, text) in changed {
        let text = text.trim().to_string();
        match f {
            Request => p.request = Some(text),
            Says => p.says = Some(text),
            Audience => p.audience = Some(text),
            Length if text.is_empty() => p.seconds = Some(0.),
            Length => {
                p.seconds = seconds_of(&text);
                wrong = p.seconds.is_none();
            }
            Style => p.style = Some(text),
            Order => p.order = Some(text),
            Open => p.open = Some(text.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect()),
        }
    }
    (p, wrong)
}

struct Sheet {
    /// Each field, its input and the text that it opened with.
    fields: Vec<(Field, Entity<TextInput>, String)>,
    sources: Vec<Source>,
    was: Vec<Source>,
    scroll: Scroller,
    last: Last,
    high: Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
}

impl Sheet {
    fn save(&self, cx: &mut App) {
        let changed: Vec<(Field, String)> = self.fields.iter().map(|(f, i, was)| (*f, i.read(cx).text().to_string(), was)).filter(|x| x.1.trim() != x.2.trim()).map(|x| (x.0, x.1)).collect();
        let (mut p, wrong) = patch(&changed);
        p.sources = (self.sources != self.was).then(|| self.sources.clone());
        if p != TreatmentPatch::default() {
            app(cx).update(cx, |s, cx| _ = s.edit_all("Change the treatment", vec![Command::treatment(p, 0)], cx));
        }
        if wrong {
            toast(Tone::Warn, "The length stays as it was. Write it such as 45 or 1:20.", cx);
        }
    }
}

/// Opens the sheet with the caret in the first field that is empty.
pub fn open(window: &mut Window, cx: &mut App) {
    let project = app(cx).read(cx).project.clone();
    if papers::elsewhere(&project) {
        return toast(Tone::Info, format!("{}.", papers::ELSEWHERE), cx);
    }
    let t = papers::of(&project).map(|p| p.treatment.clone()).unwrap_or_default();
    let fields: Vec<(Field, Entity<TextInput>, String)> = FIELDS
        .iter()
        .map(|(f, _, hint)| {
            let was = read(&t, *f);
            let input = cx.new(|cx| {
                let i = TextInput::new(*hint, cx).with_text(was.clone());
                if matches!(f, Audience | Length) { i } else { i.multiline().rows(6) }
            });
            (*f, input, was)
        })
        .collect();
    let first = fields.iter().find(|f| f.2.is_empty()).unwrap_or(&fields[0]).1.clone();
    let inputs: Vec<Entity<TextInput>> = fields.iter().map(|f| f.1.clone()).collect();
    let view = cx.new(|_| Sheet { fields, sources: t.sources.clone(), was: t.sources.clone(), scroll: Scroller::new(), last: Last::default(), high: Rc::default() });
    for i in inputs {
        let view = view.downgrade();
        window
            .subscribe(&i, cx, move |_, e: &InputEvent, window, cx| {
                if matches!(e, InputEvent::Submit(_)) {
                    let view = view.clone();
                    window.defer(cx, move |window, cx| {
                        let Some(view) = view.upgrade() else { return };
                        close_top(window, cx);
                        view.update(cx, |s, cx| s.save(cx));
                    });
                }
            })
            .detach();
    }
    let note = written(&t.mark, &crate::ai_state::built_in_first(cx)).unwrap_or_else(|| "What the film should be, before it is cut. An AI that makes the film reads it.".into());
    let keep = view.clone();
    let answers = vec![answer("Cancel", Look::Soft, |_, _| {}), answer("Keep", Look::Primary, move |_, cx| keep.update(cx, |s, cx| s.save(cx)))];
    form("Treatment", note, Some(view.into()), px(600.), answers, window, cx);
    first.update(cx, |i, cx| i.focus_over(window, cx));
}

impl Render for Sheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let one = |i: usize| {
            let (f, input, _) = &self.fields[i];
            let on = gpui::Focusable::focus_handle(input.read(cx), cx).is_focused(window);
            let named = FIELDS.iter().find(|x| x.0 == *f).map_or("", |x| x.1);
            v().relative()
                .w_full()
                .gap(px(4.))
                .child(s.body.on(div()).text_color(t.dim).child(named))
                .child(field(input).side().high(px(50.)))
                .child(follow(on, 1 + i as u64, &self.last, &self.scroll))
        };
        let me = cx.weak_entity();
        let sources = self.sources.iter().enumerate().map(|(i, x)| {
            let me = me.clone();
            let mut name = x.what.replace('_', " ");
            if let Some(c) = name.get(..1) {
                name = format!("{}{}", c.to_uppercase(), &name[1..]);
            }
            let set = move |on: bool, _: &mut Window, cx: &mut App| {
                _ = me.update(cx, |s, cx| {
                    s.sources[i].wanted = on;
                    cx.notify();
                })
            };
            h().w_full()
                .min_h(s.h_row)
                .gap(px(12.))
                .child(div().flex_none().child(name.clone()))
                .child(div().flex_1().min_w_0().truncate().text_color(t.faint).child(x.note.clone()))
                .child(toggle(nth("treatment-source", i as u64), x.wanted).label(name).on_change(set))
        });
        let sources: Vec<_> = sources.collect();
        let made = (!sources.is_empty()).then(|| v().w_full().child(s.body.on(div()).text_color(t.dim).child("Made from")).children(sources));
        let two = h().w_full().items_start().gap(px(12.)).child(div().flex_1().child(one(2))).child(div().flex_none().w(px(150.)).child(one(3)));
        let rows = v().relative().flex_none().w_full().px(px(4.)).py(px(4.)).gap(px(10.)).child(one(0)).child(one(1)).child(two).child(one(4)).child(one(5)).child(one(6)).children(made);
        // As high as its fields, or as the window has room for.
        // The sheet begins below the upper fifth, and has its title, its answers and the bottom line around the fields.
        let most = f32::from(window.viewport_size().height) * 0.775 - 250.;
        let now = f32::from(self.high.get().size.height);
        if now == 0. {
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        let high = if now == 0. { most.min(480.) } else { now.min(most) };
        let rows = rows.child(measure(self.high.clone()));
        div().mx(px(-4.)).h(px(high.max(120.))).child(scroll_area("treatment").track(&self.scroll).on(t.pop).child(rows))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_was_changed_is_written() {
        let (p, wrong) = patch(&[(Says, " Light is kept ".into()), (Length, "1:20".into()), (Open, "Which music?\n\n Who speaks? ".into())]);
        assert!(!wrong);
        assert_eq!((p.says.as_deref(), p.seconds, p.style.as_deref()), (Some("Light is kept"), Some(80.), None));
        assert_eq!(p.open, Some(vec!["Which music?".to_string(), "Who speaks?".into()]));
        let (p, wrong) = patch(&[(Length, "soon".into())]);
        assert!(wrong && p == TreatmentPatch::default());
    }

    #[test]
    fn each_field_reads_back_what_it_wrote() {
        let mut project = vv_core::model::Project::new("Test");
        let all: Vec<(Field, String)> = FIELDS.iter().map(|(f, name, _)| (*f, if *f == Length { "2:05".into() } else { name.to_string() })).collect();
        vv_core::ops::apply(&mut project, &Command::treatment(patch(&all).0, 0)).unwrap();
        let t = &papers::of(&project).unwrap().treatment;
        assert!(all.iter().all(|(f, text)| read(t, *f) == *text));
    }
}
