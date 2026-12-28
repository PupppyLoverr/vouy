//! Shows what a plan will do, and lets the user leave parts out before it is carried out.

use std::rc::Rc;

use gpui::{App, Context, EventEmitter, IntoElement, Render, SharedString, UniformListScrollHandle, Window, div, prelude::*, px};
use vv_core::Command;
use vv_engine::ai::Plan;

use super::{length, note};
use crate::names::length_name;
use crate::state::{app, transport};
use crate::theme::{O_OFF, R_SEL, Sizes, Theme};
use crate::ui::{Tone, button, checkbox, h, toast_with, v, virtual_list};

/// The plan was carried out or put away.
pub struct Closed;

impl EventEmitter<Closed> for Review {}

pub struct Review {
    plan: Rc<Plan>,
    keep: Vec<bool>,
    /// The button that carries the plan out: "Cut" or "Do".
    verb: &'static str,
    /// The steps in the order of the film. Plans often go from the end to the start.
    order: Rc<Vec<usize>>,
    scroll: UniformListScrollHandle,
    seen: Option<usize>,
}

fn by_time(plan: &Plan) -> Vec<usize> {
    let mut order: Vec<usize> = (0..plan.steps.len()).collect();
    order.sort_by_key(|i| plan.steps[*i].at.map_or(i64::MIN, |a| a[0]));
    order
}

/// Seconds that the kept steps take out of the film.
fn shorter(plan: &Plan, keep: &[bool], fps: f64) -> f64 {
    let frames: i64 = (plan.steps.iter().zip(keep).filter(|(_, k)| **k))
        .flat_map(|(s, _)| &s.commands)
        .map(|c| if let Command::Extract { from, to, .. } = c { to - from } else { 0 })
        .sum();
    frames as f64 / fps
}

impl Review {
    pub fn new(plan: Plan, verb: &'static str, _: &mut Context<Self>) -> Self {
        Self {
            keep: vec![true; plan.steps.len()],
            order: Rc::new(by_time(&plan)),
            plan: Rc::new(plan),
            verb,
            scroll: UniformListScrollHandle::new(),
            seen: None,
        }
    }

    fn set(&mut self, i: usize, on: bool, cx: &mut Context<Self>) {
        self.keep[i] = on || self.plan.steps[i].required;
        cx.notify();
    }

    fn look(&mut self, i: usize, cx: &mut Context<Self>) {
        self.seen = Some(i);
        if let Some(at) = self.plan.steps[i].at {
            transport(cx).update(cx, |t, cx| t.seek(at[0], cx));
        }
        cx.notify();
    }

    fn carry_out(&mut self, cx: &mut Context<Self>) {
        let kept: Vec<usize> = (0..self.keep.len()).filter(|i| self.keep[*i]).collect();
        let (plan, count) = (self.plan.clone(), kept.len());
        let done = app(cx).read(cx).session.apply_plan("user", &plan, Some(&kept));
        match done {
            Ok(_) => {
                let text: SharedString = if count == 1 { "One step was done.".into() } else { format!("{count} steps were done.").into() };
                toast_with(Tone::Good, text, "Undo", |_, cx| app(cx).update(cx, |s, cx| s.undo(cx)), cx);
                cx.emit(Closed);
            }
            Err(e) => crate::ui::toast(Tone::Bad, e.to_string(), cx),
        }
    }
}

impl Render for Review {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *Theme::get(cx);
        let rate = app(cx).read(cx).sequence().settings.rate;
        let kept = self.keep.iter().filter(|k| **k).count();
        let saved = shorter(&self.plan, &self.keep, rate.fps());
        let title =
            if saved > 0. { format!("{kept} of {} parts, {} shorter", self.keep.len(), length(saved)) } else { format!("{kept} of {} steps", self.keep.len()) };
        let me = cx.entity();
        let (plan, keep, seen, order) = (self.plan.clone(), self.keep.clone(), self.seen, self.order.clone());
        let line = move |i: usize, _: &mut Window, cx: &mut App| {
            let i = order[i];
            let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
            let s = &plan.steps[i];
            let (me, look) = (me.clone(), me.clone());
            h().id(("step", i))
                .w_full()
                .h(px(44.))
                .px(px(8.))
                .gap(px(8.))
                .rounded(R_SEL)
                .when(seen == Some(i), |d| d.bg(t.hover))
                .hover(|d| d.bg(t.raise))
                .on_click(move |_, _, cx| look.update(cx, |r, cx| r.look(i, cx)))
                .child(checkbox(("keep", i), keep[i], "", move |on, _, cx| me.update(cx, |r, cx| r.set(i, on, cx)), cx))
                .child(
                    v().flex_1()
                        .min_w_0()
                        .when(!keep[i], |d| d.opacity(O_OFF))
                        .child(z.body.on(div()).text_color(t.text).truncate().child(SharedString::from(s.title.clone())))
                        .child(z.label.on(div()).text_color(t.dim).truncate().child(SharedString::from(s.reason.clone()))),
                )
                .children(s.at.map(|a| z.label.number().on(div()).flex_none().text_color(t.faint).child(length_name(rate.seconds(a[0])))))
        };
        let all = self.keep.iter().all(|k| *k);
        let z = *Sizes::get(cx);
        v().size_full()
            .child(h().flex_none().child(z.body.on(div()).flex_1().min_w_0().text_color(t.text).truncate().child(title)).child(
                button("all", if all { "None" } else { "All" }).ghost().on_click(cx.listener(move |r, _, _, cx| {
                    (0..r.keep.len()).for_each(|i| r.set(i, !all, cx));
                })),
            ))
            .children(self.plan.warnings.iter().take(2).map(|w| note(w.clone(), cx).flex_none().py(px(4.))))
            .child(div().flex_1().min_h_0().mx(px(-8.)).child(virtual_list("steps", self.keep.len(), &self.scroll, line)))
            .child(
                h().flex_none()
                    .pt(px(8.))
                    .gap(px(8.))
                    .child(button("go", format!("{} {kept}", self.verb)).primary().off((kept == 0).then(|| "Nothing is ticked".into())).on_click(cx.listener(|r, _, _, cx| r.carry_out(cx))))
                    .child(button("leave", "Change nothing").on_click(cx.listener(|_, _, _, cx| cx.emit(Closed)))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_engine::ai::Step;

    #[test]
    fn only_kept_cuts_make_the_film_shorter() {
        let cut = |from, to| Step { commands: vec![Command::Extract { sequence: 1, from, to }], ..Default::default() };
        let plan = Plan { steps: vec![cut(0, 30), cut(60, 75), Step::default()], ..Default::default() };
        assert_eq!(shorter(&plan, &[true, true, true], 30.), 1.5);
        assert_eq!(shorter(&plan, &[false, true, true], 30.), 0.5);
    }

    #[test]
    fn steps_are_shown_in_the_order_of_the_film() {
        let at = |a| Step { at: Some([a, a + 1]), ..Default::default() };
        assert_eq!(by_time(&Plan { steps: vec![at(90), at(30), Step::default(), at(60)], ..Default::default() }), [2, 1, 3, 0]);
    }
}
