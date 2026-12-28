//! The talk with the built-in AI: its lines, for the right side and for the whole of it over the picture, the limits at
//! which the app stops it, and what it used.

use std::collections::HashSet;
use std::sync::Arc;

use gpui::{AnyElement, App, AppContext, Bounds, Context, Entity, FontWeight, HighlightStyle, Image, IntoElement, ObjectFit, Pixels, Render, StyledText, Window, div, img, prelude::*, px};
use vv_connect::ai::{Usage, thousands};
use vv_core::control::ASSISTANT;
use vv_tools::assistant::{Limits, Line, Question};

use super::{refresh, turn_wide};
use crate::ai_state;
use crate::assistant::step;
use crate::assistant::talk::{Room, room};
use crate::assistant::words::{Mark, marked};
use crate::connections::{self, own};
use crate::state::{app, transport};
use crate::theme::{BW, R_SEL, Sizes, Theme};
use crate::ui::{Item, Look, Place, Scroller, busy, busy_line, button, h, icon, icon_button, item, nth, open_menu, presses, progress, Reachable, scroll_area, spacer, tip, v};

/// Lines that are drawn at first, and as many more with each press.
pub const SOME: usize = 80;

/// Lines longer than this are hard to read.
const WIDEST: f32 = 680.;

/// Steps that follow each other and are shown at once. The ones before them become a row that counts them.
const TAIL: usize = 3;

fn length(seconds: f64) -> String {
    crate::names::length_name(seconds)
}

pub fn many(n: usize, one: &str, more: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {more}") }
}

/// The question at a limit, in words, with its answers. The job goes on only with a yes.
pub fn limit_words(q: &Question, next: Option<Limits>, name: &str) -> (String, Vec<String>) {
    let tokens = |l: Option<Limits>| l.and_then(|l| l.budget.tokens).map(thousands);
    let money = |l: Option<Limits>| l.and_then(|l| l.budget.money);
    let text = match q {
        Question::Budget { used, .. } => {
            let more = match (tokens(next), money(next)) {
                (Some(t), _) => format!(" Go on with {t} tokens?"),
                (None, Some(m)) => format!(" Go on with {m:.2} in all?"),
                _ => " Go on?".into(),
            };
            format!("{name} used {} tokens, and the next step would go over the budget of this job.{more}", thousands(used.tokens()))
        }
        Question::NoPrices { .. } => {
            let more = tokens(next).map_or(String::new(), |t| format!(" Go on with a budget of {t} tokens?"));
            format!("The budget is in money and the prices of this service are not known, so nothing was sent.{more}")
        }
        Question::Steps { done, .. } => format!("{name} made {} in this job. Go on?", many(*done as usize, "request", "requests")),
        Question::Time { minutes } => format!("{name} has worked for {}. Go on?", many(*minutes as usize, "minute", "minutes")),
        Question::Repeats { times, .. } => format!("{name} tried the same thing {times} times and got the same answer. Go on?"),
    };
    (text, vec!["Go on".into(), "Stop here".into()])
}

/// The person answered the question at a limit.
pub fn answer_limit(i: usize, _: &mut Window, cx: &mut App) {
    let room = room(cx);
    if i == 0 {
        let limits = room.read(cx).next;
        room.update(cx, |r, cx| r.go_on(limits, cx));
    } else {
        room.update(cx, |r, cx| r.leave(cx));
        super::take_back(ASSISTANT, cx);
    }
}

/// What the engine wrote when the job waits. Without a part it does not wait: the person took the part back.
const PAUSED: &str = "Paused. The job waits.";

/// A line of the engine as the person reads it. `held` tells whether the built-in AI still has the part of this line.
fn noted(text: &str, held: bool) -> String {
    match (text, held) {
        (PAUSED, true) => "Paused.".into(),
        (PAUSED, false) => "Stopped here.".into(),
        _ => step::note(text),
    }
}

/// Text of an answer, with its marks for strong words and code.
fn say(text: &str, cx: &App) -> gpui::Div {
    let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
    let (text, marks) = marked(text);
    let styles: Vec<_> = marks
        .into_iter()
        .map(|(r, m)| {
            let style = match m {
                Mark::Strong => HighlightStyle { font_weight: Some(FontWeight::MEDIUM), ..Default::default() },
                Mark::Code => HighlightStyle { background_color: Some(t.raise), ..Default::default() },
            };
            (r, style)
        })
        .collect();
    z.body.on(div()).text_color(t.text).child(StyledText::new(text).with_highlights(styles))
}

/// What the lines of one view remember: how many are drawn and which runs of steps are open.
#[derive(Default)]
pub struct Kept {
    pub open: HashSet<usize>,
    pub more: usize,
}

/// One row of the talk: a line, or several steps folded into one that counts them.
#[derive(Debug, PartialEq)]
enum Row {
    Line(usize),
    Folded { from: usize, count: usize },
}

/// Folds long runs of steps. The newest stay in sight, and so does every step that did not work.
fn rows(lines: &[Line], from: usize, open: &HashSet<usize>) -> Vec<Row> {
    let mut out = vec![];
    let mut i = from;
    while i < lines.len() {
        let run = lines[i..].iter().take_while(|l| matches!(l, Line::Step { .. })).count();
        if run == 0 {
            out.push(Row::Line(i));
            i += 1;
            continue;
        }
        let hidden = if run > TAIL + 1 { run - TAIL } else { 0 };
        if hidden > 0 && !open.contains(&i) {
            let (mut start, mut count) = (i, 0);
            for (k, line) in lines.iter().enumerate().skip(i).take(hidden) {
                if matches!(line, Line::Step { failed: Some(true), .. }) {
                    if count > 0 {
                        out.push(Row::Folded { from: start, count });
                    }
                    out.push(Row::Line(k));
                    (start, count) = (k + 1, 0);
                } else {
                    count += 1;
                }
            }
            if count > 0 {
                out.push(Row::Folded { from: start, count });
            }
            out.extend((i + hidden..i + run).map(Row::Line));
        } else {
            out.extend((i..i + run).map(Row::Line));
        }
        i += run;
    }
    out
}

/// The lines of the talk, oldest first. `keep` belongs to the view that draws them.
pub fn lines<V: 'static>(kept: fn(&mut V) -> &mut Kept, state: &Kept, side: bool, cx: &mut Context<V>) -> Vec<AnyElement> {
    let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
    let room = room(cx);
    let r = room.read(cx);
    let shown = r.shown.clone();
    let total = shown.lines.len();
    let from = total.saturating_sub(SOME + state.more);
    let mut out: Vec<AnyElement> = vec![];
    if from > 0 {
        out.push(
            h().child(button("earlier", format!("Show {} earlier", from.min(SOME))).look(Look::Ghost).on_click(cx.listener(move |v, _, _, cx| {
                kept(v).more += SOME;
                cx.notify();
            })))
            .into_any_element(),
        );
    }
    // What stopped it is asked below, so it is not said here as well.
    let said = matches!(shown.lines.last(), Some(Line::Note { .. })) && shown.asks.is_some();
    for row in rows(&shown.lines[..total - usize::from(said)], from, &state.open) {
        out.push(match row {
            Row::Folded { from, count } => z
                .body
                .on(h())
                .id(nth("folded", from as u64))
                .h(z.h_row)
                .gap(px(8.))
                .text_color(t.dim)
                .hover(|s| s.text_color(t.text))
                .reachable(&t)
                .role(gpui::Role::Button)
                .aria_label(many(count, "step", "steps"))
                .on_click(cx.listener(move |v, e, _, cx| {
                    if presses(e) {
                        kept(v).open.insert(from);
                        cx.notify();
                    }
                }))
                .child(icon("chevron-right", 16., t.faint))
                .child(many(count, "step", "steps"))
                .into_any_element(),
            Row::Line(i) => line(&shown.lines[i], i == from, i + 1 == total, side, cx),
        });
    }
    if !shown.coming.is_empty() {
        out.push(say(&shown.coming, cx).into_any_element());
    }
    if shown.running && shown.working.is_none() && shown.coming.is_empty() {
        let text = if shown.stopping {
            "Stopping".to_owned()
        } else if shown.pausing {
            "Pausing after this step".into()
        } else {
            thinking(&ai_state::built_in_first(cx), shown.thinks_for())
        };
        out.push(busy_line(text, None, cx).into_any_element());
    }
    if shown.cut_off() && !holds(cx) {
        out.push(z.body.on(div()).text_color(t.dim).child("The program closed before this job was done. Ask again, and it goes on from here.").into_any_element());
    }
    out
}

/// What stands there while the service has not answered. A long wait is counted, so that nobody takes it for a fault.
fn thinking(name: &str, since: Option<std::time::Duration>) -> String {
    match since.map(|d| d.as_secs()) {
        Some(s) => format!("{name} is thinking, {}:{:02}", s / 60, s % 60),
        None => format!("{name} is thinking"),
    }
}

/// Whether the built-in AI has a part of the film now.
fn holds(cx: &App) -> bool {
    super::at_work(cx).iter().any(|a| a.who == ASSISTANT)
}

fn line<V: 'static>(l: &Line, first: bool, last: bool, side: bool, cx: &mut Context<V>) -> AnyElement {
    let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
    match l {
        Line::Person { text } => z
            .body
            .on(div())
            .when(!first, |d| d.mt(px(8.)))
            .px(px(10.))
            .py(px(6.))
            .rounded(R_SEL)
            .bg(t.raise)
            .text_color(t.text)
            .child(text.clone())
            .into_any_element(),
        Line::Assistant { text } => say(text, cx).into_any_element(),
        Line::Note { text } => {
            // Only the last pause can still hold. The ones before it ended.
            let held = last && holds(cx);
            z.body.on(div()).text_color(t.dim).child(noted(text, held)).into_any_element()
        }
        Line::Step { call, tool, title, arguments, failed, summary, pictures } => {
            let room = room(cx);
            let r = room.read(cx);
            let working = r.shown.working.as_ref().filter(|w| w.call == *call && r.shown.running && failed.is_none()).cloned();
            let seen = r.pictures_of(*call);
            let text = step::says(tool, title, arguments, *failed, working.is_some(), &app(cx).read(cx).project);
            let why = if *failed == Some(true) { step::why(summary) } else { String::new() };
            let time = arguments["time"].as_f64();
            let sign: AnyElement = match failed {
                _ if working.is_some() => busy(cx),
                None => icon("circle-dashed", 16., t.faint).into_any_element(),
                Some(true) => icon("x", 16., t.dim).into_any_element(),
                Some(false) => icon("check", 16., t.dim).into_any_element(),
            };
            let missing = pictures.saturating_sub(seen.len());
            v().gap(px(4.))
                .child(
                    h().items_start().gap(px(8.)).child(div().flex_none().pt(px(1.)).child(sign)).child(
                        v().flex_1()
                            .min_w_0()
                            .child(z.body.on(div()).text_color(if *failed == Some(false) { t.dim } else { t.text }).child(text))
                            .when(!why.is_empty(), |d| d.child(z.label.on(div()).text_color(t.dim).child(why))),
                    ),
                )
                .when_some(working, |d, w| {
                    let note = step::note(&w.note);
                    // Without a known end the engine counts seconds, which are no share.
                    let share = Some(w.part as f32).filter(|p| *p > 0. && *p < 1.);
                    d.child(
                        v().pl(px(24.))
                            .gap(px(4.))
                            .when(!note.is_empty(), |d| d.child(z.label.on(div()).text_color(t.dim).truncate().child(note)))
                            .when(share.is_some(), |d| d.child(progress(share, t.dim, cx))),
                    )
                })
                .when(!seen.is_empty(), |d| {
                    let high = if side { 64. } else { 120. };
                    d.child(h().pl(px(24.)).gap(px(4.)).flex_wrap().children(seen.into_iter().enumerate().map(|(i, p)| picture(*call, i, p, time, high, cx))))
                })
                .when(missing > 0, |d| d.child(z.label.on(div()).pl(px(24.)).text_color(t.dim).child(format!("Looked at {}", many(missing, "picture", "pictures")))))
                .into_any_element()
        }
    }
}

/// A small picture of what the AI saw. A click goes to its frame.
fn picture(call: u64, i: usize, picture: Arc<Image>, time: Option<f64>, high: f32, cx: &App) -> AnyElement {
    let t = *Theme::get(cx);
    div()
        .id(nth("seen", call * 100 + i as u64))
        .flex_none()
        .rounded(R_SEL)
        .overflow_hidden()
        .bg(t.black)
        .role(gpui::Role::Image)
        .aria_label("What the AI looked at")
        .tooltip(tip(if time.is_some() { "It looked at this frame. Click to go there" } else { "It looked at this" }, None))
        .child(img(picture).h(px(high)).max_w(px(high * 3.)).object_fit(ObjectFit::Contain))
        .when_some(time, |d, s| {
            d.on_click(move |_, _, cx| {
                let frame = app(cx).read(cx).sequence().settings.rate.frames(s);
                transport(cx).update(cx, |x, cx| x.seek(frame, cx));
            })
        })
        .into_any_element()
}

/// Something stands in the way of the talk: why nothing was sent, or a job that broke off. With its one next step.
pub fn trouble(cx: &mut App) -> Option<AnyElement> {
    let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
    let room = room(cx);
    let r = room.read(cx);
    let s = &r.shown;
    if s.running || s.asks.is_some() {
        return None;
    }
    let entry = r.entry().cloned();
    let unfit = entry.as_ref().and_then(|e| e.ready().err());
    let last = match s.lines.last() {
        Some(Line::Note { text }) => text.clone(),
        _ => String::new(),
    };
    let waits = s.waits.is_some();
    // The reason is the last line of the talk already, unless nothing was ever sent.
    let said = s.refused.clone().or_else(|| unfit.clone().filter(|_| waits));
    let mend = said.is_some() || entry.as_ref().is_some_and(|e| waits && own::lasts(e, &last));
    // A step that can be tried again needs no button of its own: Resume stands beside Take back.
    if !mend {
        return None;
    }
    Some(
        v().gap(px(8.))
            .children(said.map(|w| z.body.on(div()).text_color(t.text).child(step::note(&w))))
            .child(h().child(button("to-connection", "Open the connection").look(Look::Soft).on_click(|_, window, cx| connections::open(connections::Page::Model, window, cx))))
            .into_any_element(),
    )
}

/// "41,200 of 200,000 tokens" while a job runs, then what the talk used, and the same with what it cost. Unknown stays
/// unknown.
pub fn used(cx: &mut App) -> Option<(String, String)> {
    let room = room(cx);
    let r = room.read(cx);
    r.entry()?;
    if let Some(s) = r.standing.as_ref().filter(|s| r.film && s.requests > 0) {
        let share = crate::assistant::talk::film::used(s);
        let all = format!("{share}, {} of {} requests, cost {}, {} of {} at most", s.requests, s.stop.requests, r.cost(&s.used), length(s.seconds as f64), length(s.stop.hours * 3600.));
        return Some((share, all));
    }
    let s = &r.shown;
    let tokens = |u: &Usage| format!("{}{} tokens", if u.estimated { "about " } else { "" }, thousands(u.tokens()));
    let budget = r.allowed().map(|l| l.budget).unwrap_or_default();
    let of = if s.job.requests > 0 { &s.job } else { &s.talk };
    if of.requests == 0 {
        return None;
    }
    let share = match (budget.tokens, s.job.requests) {
        (Some(all), 1..) => format!("{} of {} tokens", thousands(of.tokens()), thousands(all)),
        _ => tokens(of),
    };
    let all = format!("{share}, cost {}", r.cost(of));
    Some((share, all))
}

/// A row with what was used. Kinds of tokens that a service does not count stay out.
fn sum(name: &'static str, u: &Usage, cost: String) -> (&'static str, String) {
    if u.requests == 0 {
        return (name, "Nothing yet".into());
    }
    let mut kinds = vec![format!("{} read", thousands(u.input + u.cached_input + u.cache_write))];
    if u.cached_input > 0 {
        kinds.push(format!("{} of them at the price of a cache", thousands(u.cached_input)));
    }
    kinds.push(format!("{} written", thousands(u.output)));
    if u.pictures > 0 {
        kinds.push(many(u.pictures as usize, "picture", "pictures"));
    }
    let about = if u.estimated { "about " } else { "" };
    (name, format!("{about}{} tokens: {}. Cost: {cost}", thousands(u.tokens()), kinds.join(", ")))
}

/// What was drawn last, to follow the talk.
#[derive(Default)]
pub struct Drawn {
    fresh: u64,
    /// How far the list could be scrolled. It grows with every line and once more when a picture is there.
    most: Pixels,
}

/// Keeps the end in view while words come, unless the person scrolled up to read.
pub fn follow(scroller: &Scroller, was: &mut Drawn, r: &Room) {
    let handle = &scroller.handle;
    let most = handle.max_offset().y;
    if was.fresh != r.fresh || was.most + handle.offset().y < px(48.) {
        handle.scroll_to_bottom();
    }
    *was = Drawn { fresh: r.fresh, most };
}

/// The whole talk, over the picture and never over the timeline.
pub struct Wide {
    kept: Kept,
    scroller: Scroller,
    drawn: Drawn,
    sums: bool,
}

impl Wide {
    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let room = room(cx);
            cx.observe(&room, |_, _, cx| cx.notify()).detach();
            Self { kept: Kept::default(), scroller: Scroller::default(), drawn: Default::default(), sums: false }
        })
    }
}

impl Render for Wide {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let room = room(cx);
        follow(&self.scroller, &mut self.drawn, room.read(cx));
        let lines = lines(|w: &mut Wide| &mut w.kept, &self.kept, false, cx);
        let name = ai_state::built_in(cx);
        let r = room.read(cx);
        let entry = r.entry().cloned();
        let (running, empty) = (r.shown.running, lines.is_empty());
        let rows: Vec<(&'static str, String)> =
            [("This request", r.shown.job), ("This talk", r.shown.talk), ("This film", r.shown.film)].map(|(n, u)| sum(n, &u, r.cost(&u))).to_vec();
        let sent = entry.as_ref().map(own::sent_to);
        let (sums, short) = (self.sums, used(cx));
        v().size_full()
            .id("the-talk")
            .role(gpui::Role::Dialog)
            .aria_label(format!("The talk with {name}"))
            .bg(t.pop)
            .border(BW)
            .border_color(t.line2)
            .rounded(crate::theme::R_POP)
            .occlude()
            .child(
                h().flex_none()
                    .h(px(44.))
                    .pl(px(20.))
                    .pr(px(8.))
                    .gap(px(8.))
                    .child(z.title.on(div()).text_color(t.text).child(format!("The talk with {name}")))
                    .child(spacer())
                    .children(entry.as_ref().map(|e| button("connection", own::called(e)).look(Look::Ghost).tip("Who answers").on_open(choose)))
                    .child(
                        button("clear-talk", "Clear")
                            .look(Look::Ghost)
                            .off(if running { Some("Pause it first".into()) } else { empty.then(|| "Nothing was said yet".into()) })
                            .tip("Forget what was said. The film stays as it is")
                            .on_click(|_, _, cx| crate::assistant::talk::room(cx).update(cx, |r, cx| r.clear(cx))),
                    )
                    .child(icon_button("close-talk", "x").tip("Close the talk").on_click(|_, _, cx| turn_wide(cx))),
            )
            .child(div().flex_1().min_h_0().child(scroll_area("whole-talk").track(&self.scroller).on(t.pop).child(
                h().justify_center().child(v().w_full().max_w(px(WIDEST)).px(px(20.)).pb(px(20.)).gap(px(8.)).when(empty, |d| {
                    d.child(z.body.on(div()).text_color(t.text).child(format!("Say in the field below what {name} should change. It edits only the part you give it.")))
                        .children(sent.map(|s| z.body.on(div()).text_color(t.dim).child(s)))
                }).children(lines)),
            )))
            .children(short.map(|s| {
                v().flex_none()
                    .px(px(20.))
                    .py(px(8.))
                    .gap(px(4.))
                    .border_t_1()
                    .border_color(t.line)
                    .when(sums, |d| {
                        d.children(rows.into_iter().map(|(n, x)| {
                            z.label.on(h()).items_start().gap(px(8.)).child(div().flex_none().w(px(88.)).text_color(t.dim).child(n)).child(div().flex_1().min_w_0().text_color(t.text).child(x))
                        }))
                    })
                    .child(h().child(button("sums", s.1).look(Look::Ghost).tip(if sums { "Hide what was used" } else { "Show what was used" }).on_click(cx.listener(|w, _, _, cx| {
                        w.sums = !w.sums;
                        cx.notify();
                    }))))
            }))
    }
}

/// The menu with everyone who can answer.
fn choose(at: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let links = own::links(cx).read(cx);
    let now = links.answers().map(|e| e.connection.name.clone());
    let list: Vec<(String, String, Result<(), String>)> = links.list().iter().map(|e| (e.connection.name.clone(), own::called(e), e.ready())).collect();
    let mut items: Vec<Item> = vec![];
    for (name, called, usable) in list {
        let on = now.as_deref() == Some(&name);
        let mut row = item(called, move |window, cx| {
            if let Err(why) = own::choose(&name, cx) {
                crate::commands::complain(why, cx);
                connections::open(connections::Page::Model, window, cx);
            }
            refresh(cx);
        })
        .checked(on);
        if usable.is_err() {
            row = row.note("Needs a look");
        }
        items.push(row.into());
    }
    items.push(Item::Line);
    items.push(item("Connections", |window, cx| connections::open(connections::Page::Model, window, cx)).icon("settings").into());
    open_menu(Place::BelowEnd(at), items, window, cx);
    crate::ui::name_top("Who answers", cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use vv_connect::ai::Budget;

    fn step(failed: Option<bool>) -> Line {
        Line::Step { call: 0, tool: "x".into(), title: String::new(), arguments: json!({}), failed, summary: String::new(), pictures: 0 }
    }

    #[test]
    fn after_take_back_nothing_says_that_it_waits() {
        assert_eq!((noted(PAUSED, true).as_str(), noted(PAUSED, false).as_str()), ("Paused.", "Stopped here."));
        assert_eq!(noted("Stopped by the person.", false), "You stopped it.");
    }

    #[test]
    fn long_runs_of_steps_fold_and_a_failed_one_stays_in_sight() {
        let ok = || step(Some(false));
        let text = || Line::Assistant { text: "So".into() };
        let none = HashSet::new();
        let short = [text(), ok(), ok(), ok(), ok(), text()];
        assert_eq!(rows(&short, 0, &none).len(), 6, "one hidden step would need a row of its own");
        let long = [ok(), ok(), step(Some(true)), ok(), ok(), ok(), step(None)];
        assert_eq!(rows(&long, 0, &none), [Row::Folded { from: 0, count: 2 }, Row::Line(2), Row::Folded { from: 3, count: 1 }, Row::Line(4), Row::Line(5), Row::Line(6)]);
        assert_eq!(rows(&long, 0, &HashSet::from([0])).len(), 7, "opened, it lists them all");
    }

    #[test]
    fn a_limit_is_asked_with_what_was_used_and_what_comes() {
        let limits = |t| Limits { budget: Budget { tokens: Some(t), money: None }, steps: 60, minutes: 30 };
        let used = Usage { input: 180_000, requests: 4, ..Default::default() };
        let (text, answers) = limit_words(&Question::Budget { used, cost: "unknown".into(), next: 30_000, limits: limits(200_000) }, Some(limits(410_000)), "Claude");
        assert_eq!(text, "Claude used 180,000 tokens, and the next step would go over the budget of this job. Go on with 410,000 tokens?");
        assert_eq!(answers, ["Go on", "Stop here"]);
        let (text, _) = limit_words(&Question::Repeats { tool: "clip_add".into(), times: 5 }, None, "Claude");
        assert!(!text.contains("clip_add"), "names of tools do not reach the person");
    }

    #[test]
    fn what_was_used_is_told_as_it_is() {
        assert_eq!(sum("This talk", &Usage::default(), "unknown".into()).1, "Nothing yet");
        let u = Usage { input: 12_000, output: 340, cached_input: 9_000, requests: 2, pictures: 1, ..Default::default() };
        assert_eq!(sum("This talk", &u, "unknown".into()).1, "21,340 tokens: 21,000 read, 9,000 of them at the price of a cache, 340 written, 1 picture. Cost: unknown");
        assert!(sum("This talk", &Usage { estimated: true, ..u }, "unknown".into()).1.starts_with("about 21,340"), "a count by length says so");
    }
}
