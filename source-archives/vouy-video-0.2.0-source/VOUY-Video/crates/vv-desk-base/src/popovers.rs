//! Small windows that open from the title bar: undo history and background work.

use gpui::{
    App, AppContext, Bounds, Context, FocusHandle, Focusable, IntoElement, KeyDownEvent, Pixels, Render, UniformListScrollHandle, Window, div, prelude::*, px,
};
use vv_engine::JobState;

use crate::state::app;
use crate::theme::{BW, R_BTN, R_POP, Sizes, Theme};
use crate::ui::{Place, busy, icon_button, nth, peak_dot, percent, placeholder, popover, progress, scroll_area, tip, v, virtual_list, h};

struct History {
    focus: FocusHandle,
    scroll: UniformListScrollHandle,
}

impl Focusable for History {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// Every step that was made or can be done again. A click on a step of the person goes back to it or forward to it.
/// What an AI did is listed as its step and stays: it is undone where its changes are listed (7.7).
pub fn open_history(at: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        cx.observe(&app(cx), |_, _, cx| cx.notify()).detach();
        let h = History { focus: cx.focus_handle(), scroll: UniformListScrollHandle::new() };
        let done = app(cx).read(cx).history().iter().filter(|s| !s.ahead).count();
        h.scroll.scroll_to_item(done, gpui::ScrollStrategy::Center);
        h
    });
    popover("Undo history", Place::BelowEnd(at), view, window, cx);
}

/// The changes as a count: those of the person, which are the ones that Undo takes back.
fn changes(own: usize, others: bool) -> String {
    let of = if others { " of yours" } else { "" };
    match own {
        0 => format!("No changes{of}"),
        1 => format!("1 change{of}"),
        n => format!("{n} changes{of}"),
    }
}

/// What stands after a step of someone else.
fn made_by(who: &str, built_in: &str) -> String {
    format!("by {}", if who == "assistant" || who.is_empty() { built_in } else { who })
}

/// The head of a small window: its name, and a fact about it at the right.
fn head(name: &'static str, fact: Option<String>, cx: &App) -> gpui::Div {
    let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
    h().px(px(8.))
        .h(s.h_row)
        .gap(px(8.))
        .child(s.body.medium().on(div()).text_color(t.text).child(name))
        .child(div().flex_1())
        .children(fact.map(|f| s.label.on(div()).text_color(t.dim).child(f)))
}

/// The box of a small window.
fn pop_box(width: f32, cx: &App) -> gpui::Div {
    let t = *Theme::get(cx);
    v().w(px(width)).p(px(4.)).rounded(R_POP).bg(t.pop).border(BW).border_color(t.line2).shadow(t.shadow_pop.boxes())
}

impl Render for History {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let state = app(cx);
        let steps = state.read(cx).history();
        // Line 0 is the film as it was opened.
        let done = steps.iter().filter(|s| !s.ahead).count();
        let own = steps.iter().filter(|s| !s.ahead && s.who.is_none()).count();
        let (all, others) = (steps.iter().filter(|s| s.who.is_none()).count(), steps.iter().any(|s| s.who.is_some()));
        let n = steps.len() + 1;
        let row_h = s.h_row;
        let name = crate::ai_state::built_in(cx);
        let rows = virtual_list("history", n, &self.scroll, move |i, _, cx| {
            let step = i.checked_sub(1).and_then(|i| steps.get(i)).cloned();
            let ahead = i > done;
            let who = step.as_ref().and_then(|s| s.who.clone());
            let to = step.as_ref().map_or(0, |s| s.own);
            let note = who.as_ref().map(|w| made_by(w, &name)).or((i == done).then(|| "Now".into()));
            s.body
                .on(h())
                .id(nth("step", i as u64))
                .h(row_h)
                .w_full()
                .px(px(8.))
                .gap(px(8.))
                .rounded(R_BTN)
                .text_color(if ahead || who.is_some() { t.dim } else { t.text })
                .when(i == done, |d| d.bg(t.raise))
                .when(i != done && who.is_none(), |d| d.hover(|s| s.bg(t.raise)))
                .child(div().flex_1().min_w_0().truncate().child(step.map_or("Film opened".to_string(), |s| s.label)))
                .children(note.map(|n| s.label.on(div()).flex_none().text_color(t.dim).child(n)))
                .map(|d| match who {
                    Some(_) => d.tooltip(tip("What an AI did is undone in Since", None)).tooltip_show_delay(crate::ui::tip_delay(cx)),
                    None => d.on_click(move |_, _, cx| app(cx).update(cx, |s, cx| s.go_to_step(to, cx))),
                })
        });
        pop_box(300., cx)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(move |_, e: &KeyDownEvent, _, cx| match e.keystroke.key.as_str() {
                "up" if own > 0 => app(cx).update(cx, |s, cx| s.go_to_step(own - 1, cx)),
                "down" if own < all => app(cx).update(cx, |s, cx| s.go_to_step(own + 1, cx)),
                _ => {}
            }))
            .child(head("Undo history", Some(changes(own, others)), cx))
            .child(div().h(px((n as f32 * f32::from(row_h)).min(420.))).child(rows))
    }
}

struct Jobs {
    focus: FocusHandle,
}

impl Focusable for Jobs {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// What the app is working on in the background, and what it finished lately.
pub fn open_jobs(at: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        cx.observe(&app(cx), |_, _, cx| cx.notify()).detach();
        Jobs { focus: cx.focus_handle() }
    });
    popover("Work in progress", Place::BelowEnd(at), view, window, cx);
}

/// What a piece of work says about itself at the right of its name.
fn job_state(state: JobState, progress: f64) -> String {
    match state {
        JobState::Waiting => "Waiting".to_string(),
        JobState::Running => percent(progress as f32),
        JobState::Done => "Done".into(),
        JobState::Failed => "Failed".into(),
        JobState::Cancelled => "Stopped".into(),
    }
}

impl Render for Jobs {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, sz) = (*Theme::get(cx), *Sizes::get(cx));
        let state = app(cx);
        let s = state.read(cx);
        let mut jobs: Vec<_> = s.jobs.iter().rev().take(40).cloned().collect();
        jobs.sort_by_key(|j| j.state.is_over());
        let over = jobs.iter().any(|j| j.state.is_over());
        let rows: Vec<_> = jobs
            .iter()
            .map(|j| {
                let id = j.id;
                let note = j.error.clone().unwrap_or_else(|| j.note.clone());
                let running = j.state == JobState::Running;
                h().w_full()
                    .px(px(8.))
                    .py(px(6.))
                    .gap(px(8.))
                    .items_start()
                    .child(h().flex_none().size(px(18.)).justify_center().map(|d| match j.state {
                        JobState::Running => d.child(busy(cx)),
                        JobState::Failed => d.child(peak_dot(cx)),
                        _ => d,
                    }))
                    .child(
                        v().flex_1()
                            .min_w_0()
                            .gap(px(4.))
                            .child(
                                h().gap(px(8.))
                                    .child(sz.body.on(div()).flex_1().min_w_0().truncate().text_color(t.text).child(j.title.clone()))
                                    .child(sz.label.number().on(div()).flex_none().text_color(t.dim).child(job_state(j.state, j.progress))),
                            )
                            .when(!note.is_empty(), |d| d.child(sz.label.on(div()).text_color(t.dim).child(note)))
                            .when(running, |d| d.child(progress((j.progress > 0.).then_some(j.progress as f32), t.dim, cx))),
                    )
                    .when(!j.state.is_over(), |d| {
                        d.child(icon_button(nth("stop", id), "x").tip("Stop").on_click(move |_, _, cx| app(cx).read(cx).session.cancel_job(id)))
                    })
            })
            .collect();
        let running = jobs.iter().filter(|j| !j.state.is_over()).count();
        pop_box(360., cx)
            .track_focus(&self.focus)
            .child(head("Background work", (running > 0).then(|| format!("{running} running")), cx).when(over, |d| {
                d.child(crate::ui::button("clear", "Clear finished").ghost().on_click(|_, _, cx| {
                    app(cx).update(cx, |s, cx| {
                        s.jobs.retain(|j| !j.state.is_over());
                        cx.notify();
                    })
                }))
            }))
            .child(if rows.is_empty() {
                div().h(px(96.)).child(placeholder("Nothing is running. Light copies and other long work show here.", None, cx)).into_any_element()
            } else {
                div().max_h(px(420.)).flex().flex_col().child(scroll_area("jobs").on(t.pop).children(rows)).into_any_element()
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_says_its_state_in_words() {
        assert_eq!(job_state(JobState::Running, 0.42), "42 %");
        assert_eq!(job_state(JobState::Failed, 0.9), "Failed");
        assert_eq!(job_state(JobState::Cancelled, 0.), "Stopped");
        assert_eq!(changes(0, false), "No changes");
        assert_eq!(changes(1, false), "1 change");
        assert_eq!(changes(7, true), "7 changes of yours");
        assert_eq!((made_by("assistant", "GPT").as_str(), made_by("Codex", "GPT").as_str()), ("by GPT", "by Codex"));
    }
}
