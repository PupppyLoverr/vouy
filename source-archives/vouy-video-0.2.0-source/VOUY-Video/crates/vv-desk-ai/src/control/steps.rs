//! The steps of an AI in the right side (7.4): what it was asked, what it holds, its steps, what the built-in AI says,
//! and the question it waits with. Below them, always in sight, Pause and Take back.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gpui::{AnyElement, App, AppContext, Bounds, Context, Entity, IntoElement, Pixels, Render, SharedString, Window, div, prelude::*, px};
use vv_core::Id;
use vv_core::control::ASSISTANT;
use vv_core::papers::{SceneCard, SceneState};

use super::talk::{self, Kept};
use super::{Control, answer, hide_steps, pause, resume, set_asks, show_steps, start_now, take_back, turn_wide};
use crate::ai_state::{self, About, AgentAtWork, Asks, StepState, WorkState};
use crate::assistant::talk::room;
use crate::state::app;
use crate::theme::{BW, R_SEL, Sizes, Theme};
use crate::ui::{Choose, Look, Reachable, Scroller, button, h, icon, measure, nth, presses, property_row, scroll_area, select, tip, v};

/// Rows of steps that show beside a talk, before the ones that are done or to come fold.
const BESIDE_A_TALK: usize = 7;

pub struct Steps {
    kept: Kept,
    scroller: Scroller,
    drawn: talk::Drawn,
    /// The rows that count the done steps and the ones to come, opened by a click.
    done_open: bool,
    next_open: bool,
    /// The same for the scenes of a film in stages.
    scenes_done: bool,
    scenes_next: bool,
    /// The room of the body in the last frame, for the folding, and where the steps stood in it.
    body: Rc<Cell<Bounds<Pixels>>>,
    listed: Rc<Cell<Bounds<Pixels>>>,
    /// The question that stands here: whose it is, its words, and since when.
    asks: Option<(Id, String, Instant)>,
    /// Its plan waits for a yes, so the plan is in sight and not the end of the talk.
    planned: bool,
}

/// Whether it has told its plan and waits for the yes to begin.
fn waits_to_start(a: &AgentAtWork) -> bool {
    a.question.as_ref().is_some_and(|q| q.about == About::Stage) && !a.steps.is_empty() && a.steps.iter().all(|s| s.state == StepState::Next)
}

/// A row of the list of steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// So many steps are done.
    Done(usize),
    Step(usize),
    /// So many steps are to come.
    Next(usize),
}

/// The rows for these steps where `room` of them fit. The step it is at always shows. First the done ones become one
/// row, then the ones to come.
pub fn rows(steps: &[StepState], room: usize, done_open: bool, next_open: bool) -> Vec<Row> {
    let all = steps.len();
    let done = steps.iter().take_while(|s| **s == StepState::Done).count();
    let fold_done = !done_open && done > 1 && all > room;
    let mut out: Vec<Row> = if fold_done { vec![Row::Done(done)] } else { (0..done).map(Row::Step).collect() };
    let rest = all - done;
    // The one it is at, and as many after it as there is room for, with a row that counts the others.
    let left = room.saturating_sub(out.len()).max(2);
    if next_open || rest <= left {
        out.extend((done..all).map(Row::Step));
    } else {
        out.extend((done..done + left - 1).map(Row::Step));
        out.push(Row::Next(rest - (left - 1)));
    }
    out
}

/// The agents whose steps can be shown: those that hold a part, or the one that has just finished.
fn shown(cx: &App) -> Vec<AgentAtWork> {
    let view = ai_state::current(cx);
    let held: Vec<_> = view.agents.iter().filter(|a| a.holds()).cloned().collect();
    if held.is_empty() { view.done().cloned().into_iter().collect() } else { held }
}

/// The one of them that the person chose, or the one that asks, or the first.
fn chosen<'a>(all: &'a [AgentAtWork], cx: &App) -> Option<&'a AgentAtWork> {
    let job = cx.try_global::<Control>().and_then(|c| c.whose);
    all.iter().find(|a| Some(a.id) == job).or_else(|| all.iter().find(|a| a.question.is_some())).or(all.first())
}

/// The title of the right side while it shows the steps.
pub fn title(cx: &App) -> SharedString {
    let all = shown(cx);
    match chosen(&all, cx) {
        Some(a) if a.state == WorkState::Done => format!("{} is done", a.first()).into(),
        Some(a) => a.says(app(cx).read(cx).sequence()).into(),
        None => format!("The talk with {}", ai_state::built_in(cx)).into(),
    }
}

/// The row above the head of the right side. It leads from the settings of the selection to the steps and back.
pub fn above(_: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let view = ai_state::current(cx);
    let steps = super::shows_steps(cx);
    let state = app(cx);
    let s = state.read(cx);
    let nothing = super::nothing_selected(s);
    let (words, note, square): (SharedString, Option<&'static str>, bool) = if steps {
        if nothing {
            return None;
        }
        (s.selected().1.into(), Some("your selection"), false)
    } else {
        let held: Vec<_> = view.agents.iter().filter(|a| a.holds()).collect();
        let words = match held.as_slice() {
            [] => return super::film::waits(cx).map(|text| film_offer(text, cx)),
            [one] => {
                let step = one.step().map(|(at, of)| format!(", step {at} of {of}")).unwrap_or_default();
                format!("{}{step}", one.says(s.sequence()))
            }
            all => super::switch::several(all),
        };
        (words.into(), None, true)
    };
    let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
    Some(
        z.body
            .on(h())
            .id("other-face")
            .flex_none()
            .h(z.h_row)
            .mb(px(8.))
            .pb(px(8.))
            .gap(px(8.))
            .border_b_1()
            .border_color(t.line)
            .text_color(if steps { t.text } else { t.dim })
            .hover(|s| s.text_color(t.text))
            .reachable(&t)
            .role(gpui::Role::Button)
            .aria_label(match note {
                Some(n) => format!("{words}, {n}"),
                None => words.to_string(),
            })
            .tooltip(tip(if steps { "Show its settings" } else { "Show the steps" }, None))
            .on_click(move |e, _, cx| {
                if presses(e) {
                    if steps { hide_steps(cx) } else { show_steps(cx) }
                }
            })
            .when(square, |d| d.child(div().flex_none().size(px(8.)).rounded(px(2.)).bg(t.ai_bg)))
            .child(div().flex_1().min_w_0().truncate().child(words))
            .children(note.map(|n| div().flex_none().text_color(t.faint).child(n)))
            .child(icon("chevron-right", 16., t.faint))
            .into_any_element(),
    )
}

/// A film that was begun waits. This says where it stands, and leads to where it goes on.
fn film_offer(text: String, cx: &App) -> AnyElement {
    let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
    let words = text.strip_suffix(" Go on?").unwrap_or(&text).to_owned();
    v().flex_none()
        .w_full()
        .gap(px(8.))
        .mb(px(8.))
        .pb(px(12.))
        .border_b_1()
        .border_color(t.line)
        .child(z.body.on(div()).text_color(t.dim).child(words))
        .child(h().child(button("film-go-on", "Go on with the film").look(Look::Soft).on_click(|_, window, cx| super::sheet::open_go_on(window, cx))))
        .into_any_element()
}

/// Whether a scene of a film in stages is done, is the one it is at, or is to come.
fn scene_step(card: &SceneCard, at: Option<Id>) -> StepState {
    match card.state {
        _ if at == Some(card.id) => StepState::Now,
        SceneState::Cut | SceneState::Reviewed | SceneState::Done => StepState::Done,
        SceneState::Planned | SceneState::Laid => StepState::Next,
    }
}

fn scene_word(card: &SceneCard, now: bool) -> &'static str {
    match card.state {
        _ if now => "now",
        SceneState::Planned => "planned",
        SceneState::Laid => "laid",
        SceneState::Cut => "cut",
        SceneState::Reviewed => "checked",
        SceneState::Done => "done",
    }
}

/// The scene is shown: in the timeline where it stands in the film, and as a card where it is only planned.
fn go_to_scene(card: &SceneCard, cx: &mut App) {
    let state = app(cx);
    let start = card.scene.and_then(|id| state.read(cx).sequence().scene(id).map(|x| x.start));
    match start {
        Some(at) => crate::state::transport(cx).update(cx, |t, cx| t.seek(at, cx)),
        None if !state.read(cx).frame.whole_film => state.update(cx, |s, cx| s.turn_whole_film(cx)),
        None => {}
    }
}

impl Steps {
    /// Scene by scene, how far a film in stages is.
    fn scenes(&self, a: &AgentAtWork, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let p = app(cx).read(cx).project.clone();
        let papers = p.papers.as_deref().filter(|x| a.film && x.sequence == p.active_sequence && !x.scenes.is_empty())?;
        let at = papers.run.card.filter(|_| a.holds());
        let states: Vec<StepState> = papers.scenes.iter().map(|c| scene_step(c, at)).collect();
        let done = states.iter().filter(|s| **s == StepState::Done).count();
        let head = h()
            .px(px(8.))
            .gap(px(8.))
            .child(z.body.medium().on(div()).flex_1().child("Scenes"))
            .child(z.label.number().on(div()).text_color(t.dim).child(format!("{done} of {} cut", states.len())));
        let fold = |id: &'static str, words: String, next: bool, cx: &mut Context<Self>| {
            crate::ui::list_row(id, words)
                .on_click(cx.listener(move |f, _, _, cx| {
                    if next { f.scenes_next = true } else { f.scenes_done = true }
                    cx.notify();
                }))
                .into_any_element()
        };
        let list: Vec<AnyElement> = rows(&states, BESIDE_A_TALK, self.scenes_done, self.scenes_next)
            .into_iter()
            .map(|r| match r {
                Row::Done(n) => fold("scenes-done", format!("{n} cut"), false, cx),
                Row::Next(n) => fold("scenes-next", format!("{n} more"), true, cx),
                Row::Step(i) => {
                    let c = papers.scenes[i].clone();
                    let (now, name) = (states[i] == StepState::Now, format!("{}  {}", i + 1, c.name));
                    crate::ui::list_row(nth("scene-at", c.id), name).chosen(now).fact(scene_word(&c, now)).on_click(move |_, _, cx| go_to_scene(&c, cx)).into_any_element()
                }
            })
            .collect();
        Some(v().pt(px(8.)).mx(px(-8.)).border_t_1().border_color(t.line).child(head).children(list).into_any_element())
    }

    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let state = app(cx);
            cx.observe(&state, |_, _, cx| cx.notify()).detach();
            let room = room(cx);
            cx.observe(&room, |_, _, cx| cx.notify()).detach();
            Self { kept: Kept::default(), scroller: Scroller::default(), drawn: Default::default(), done_open: false, next_open: false, scenes_done: false, scenes_next: false, body: Rc::default(), listed: Rc::default(), asks: None, planned: false }
        })
    }

    /// The job whose question stands here, and since when.
    pub fn asked(&self) -> Option<(Id, Instant)> {
        self.asks.as_ref().map(|a| (a.0, a.2))
    }

    /// One row for each AI, when more than one holds a part.
    fn chooser(&self, all: &[AgentAtWork], on: Id, cx: &mut Context<Self>) -> Option<AnyElement> {
        if all.len() < 2 {
            return None;
        }
        let s = app(cx).read(cx).sequence().clone();
        let rows = all.iter().map(|a| {
            let id = a.id;
            let does = match a.state {
                WorkState::Editing | WorkState::Asking if a.away => "not connected".into(),
                WorkState::Paused => "paused".into(),
                WorkState::Asking => "asks".into(),
                WorkState::Done => "done".into(),
                WorkState::Editing => a.step().map(|(at, of)| format!("{at} of {of}")).unwrap_or_default(),
            };
            crate::ui::list_row(nth("whose", id), a.tab(&s)).chosen(id == on).fact(does).on_click(cx.listener(move |f, _, _, cx| {
                cx.global_mut::<Control>().whose = Some(id);
                (f.done_open, f.next_open, f.scenes_done, f.scenes_next) = (false, false, false, false);
                cx.notify();
            }))
        });
        let rows: Vec<_> = rows.collect();
        Some(v().pb(px(8.)).children(rows).into_any_element())
    }

    fn one_step(&self, a: &AgentAtWork, i: usize, cx: &App) -> AnyElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let step = &a.steps[i];
        let square = |fill: gpui::Hsla, edge: gpui::Hsla| div().flex_none().w(px(16.)).flex().justify_center().child(div().size(px(8.)).rounded(px(1.)).bg(fill).border(BW).border_color(edge));
        let clear = gpui::transparent_black();
        let line = z.body.on(h()).flex_none().h(z.h_row).px(px(8.)).gap(px(8.)).rounded(R_SEL);
        let name = div().id(nth("step-name", i as u64)).flex_1().min_w_0().truncate().child(step.name.clone()).tooltip(tip(step.name.clone(), None));
        match step.state {
            StepState::Done => line.text_color(t.dim).child(icon("check", 16., t.dim)).child(name).into_any_element(),
            StepState::Now => line
                .bg(t.raise)
                .text_color(t.text)
                .child(if a.state == WorkState::Editing { square(t.ai_bg, clear) } else { square(clear, t.ai) })
                .child(name)
                .children(a.step().map(|(n, of)| z.body.number().on(div()).flex_none().text_color(t.ai).child(format!("{n} of {of}"))))
                .into_any_element(),
            StepState::Next => line.text_color(t.faint).child(square(clear, t.faint)).child(name).into_any_element(),
        }
    }

    fn step_rows(&self, a: &AgentAtWork, room: usize, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let states: Vec<StepState> = a.steps.iter().map(|s| s.state).collect();
        let count = |n: usize, words: &str, done: bool, cx: &mut Context<Self>| {
            z.body
                .on(h())
                .id(if done { "steps-done" } else { "steps-next" })
                .flex_none()
                .h(z.h_row)
                .px(px(8.))
                .gap(px(8.))
                .text_color(t.dim)
                .hover(|s| s.text_color(t.text))
                .reachable(&t)
                .role(gpui::Role::Button)
                .aria_label(format!("{n} {words}"))
                .on_click(cx.listener(move |f, e, _, cx| {
                    if presses(e) {
                        if done { f.done_open = true } else { f.next_open = true }
                        cx.notify();
                    }
                }))
                .child(if done { icon("check", 16., t.dim).into_any_element() } else { icon("chevron-right", 16., t.faint).into_any_element() })
                .child(format!("{n} {words}"))
                .into_any_element()
        };
        let list = rows(&states, room, self.done_open, self.next_open).into_iter().map(|r| match r {
            Row::Done(n) => count(n, "done", true, cx),
            Row::Next(n) => count(n, "next", false, cx),
            Row::Step(i) => self.one_step(a, i, cx),
        });
        list.collect()
    }

    fn holds(&self, a: &AgentAtWork, cx: &mut Context<Self>) -> AnyElement {
        let s = app(cx).read(cx).sequence().clone();
        let without = match a.taken.len() {
            0 => String::new(),
            1 => ", without what you took back".into(),
            n => format!(", without {n} places you took back"),
        };
        let held = format!("{}{without}", a.gets.label(&s));
        let (who, now) = (a.who.clone(), a.asks);
        let on = Asks::ALL.iter().position(|x| *x == now);
        let asks = select("asks-now", Asks::ALL.map(|x| Choose::from(x.words())).to_vec(), on, move |i, _, cx| set_asks(&who, Asks::ALL[i], cx));
        let z = *Sizes::get(cx);
        let t = *Theme::get(cx);
        v().child(property_row("holds", "Holds").value(z.body.on(div()).id("held").min_w_0().truncate().child(held.clone()).tooltip(tip(held, None))))
            .child(property_row("asks", "Asks").value(asks))
            .when(a.unproven, |d| d.child(property_row("proven", "Name").value(super::sheet::unproven_mark(cx))))
            .when(a.steps.is_empty() && a.changes > 0, |d| d.child(property_row("so-far", "So far").value(div().text_color(t.text).child(talk::many(a.changes, "change", "changes")))))
            .into_any_element()
    }

    /// Its program is closed, so nothing goes on until it comes again.
    fn is_away(&self, a: &AgentAtWork, cx: &App) -> AnyElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        // Without a key nothing shows that the one who comes again is the same.
        let next = if a.unproven { "Take the part back. It asks again when it comes." } else { "Take the part back, or wait until it comes." };
        z.label.on(div()).text_color(t.dim).child(format!("Its program is not running. What it changed stays in the film. {next}")).into_any_element()
    }

    /// Until it has told its plan it changes nothing. The person need not wait for that.
    fn before_the_plan(&self, a: &AgentAtWork, cx: &App) -> AnyElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let who = a.who.clone();
        let words = z.label.on(div()).flex_1().min_w_0().text_color(t.dim).child("It tells its plan before it changes anything.");
        h().gap(px(8.)).child(words).child(button("no-plan", "Start now").look(Look::Soft).tip("Let it edit without a plan").on_click(move |_, _, cx| start_now(&who, cx))).into_any_element()
    }

    fn question(&self, a: &AgentAtWork, cx: &mut Context<Self>) -> Option<AnyElement> {
        let q = a.question.as_ref()?;
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        // Something outside the film is answered on its sheet, where all of it stands.
        let keys = if matches!(q.about, About::Outside(_)) { [None, None] } else { ["ai.yes", "ai.no"].map(|id| crate::keymap::label(id, cx)) };
        let answers = q.answers.iter().enumerate().map(|(i, words)| {
            let a = a.clone();
            button(nth("answer", i as u64), words.clone()).look(Look::Soft).map(|b| match keys.get(i).cloned().flatten() {
                Some(k) => b.key(k),
                None => b,
            }).on_click(move |_, window, cx| answer(&a, i, window, cx))
        });
        let answers: Vec<_> = answers.collect();
        // Its plan is listed right above, when there is room for it.
        let start = self.plan_fits() == Some(true) && waits_to_start(a) && q.text.ends_with("Start?");
        let text = if start { format!("{} plans {}. Start?", a.first(), talk::many(a.steps.len(), "stage", "stages")) } else { q.text.clone() };
        Some(
            v().id("question")
                .role(gpui::Role::Alert)
                .aria_label(q.text.clone())
                .gap(px(8.))
                .child(z.body.on(div()).id("question-text").max_h(px(132.)).overflow_y_scroll().text_color(t.ai).child(text))
                .when(q.answers.is_empty(), |d| d.child(button("reply", "Answer in the field below").look(Look::Soft).on_click(|_, window, cx| crate::asks::palette::ask(window, cx))))
                .child(h().gap(px(8.)).flex_wrap().children(answers))
                .into_any_element(),
        )
    }

    /// Whether the whole list of stages is in sight. `None` before it was laid out.
    fn plan_fits(&self) -> Option<bool> {
        let (list, body) = (self.listed.get(), self.body.get());
        (list.size.height > px(0.)).then(|| list.top() >= body.top() && list.bottom() <= body.bottom())
    }

    /// Pause and Take back, with their keys.
    fn acts(&self, a: &AgentAtWork, cx: &App) -> AnyElement {
        let paused = a.state == WorkState::Paused;
        let (p, b) = (a.who.clone(), a.who.clone());
        let act = |id: &'static str, label: &'static str, command: &'static str| {
            let b = button(id, label).look(Look::Soft);
            match crate::keymap::label(command, cx) {
                Some(k) => b.key(k),
                None => b,
            }
        };
        h().gap(px(8.))
            .child(act("pause", if paused { "Resume" } else { "Pause" }, "ai.pause").on_click(move |_, _, cx| if paused { resume(&p, cx) } else { pause(&p, cx) }))
            .child(act("take-back", "Take back", "ai.hand").on_click(move |_, _, cx| take_back(&b, cx)))
            .into_any_element()
    }
}

impl Render for Steps {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let all = shown(cx);
        let one = chosen(&all, cx).cloned();
        // The talk belongs to the built-in AI. A design picture has none.
        let talks = !ai_state::made_up(cx) && one.as_ref().is_none_or(|a| a.who == ASSISTANT);
        let room = room(cx);
        let planned = one.as_ref().is_some_and(waits_to_start);
        if planned != self.planned {
            self.planned = planned;
            // From the top while it waits, and from there on the end of the talk again.
            self.scroller.handle.set_offset(Default::default());
            self.drawn = Default::default();
            self.listed.set(Default::default());
            // Whether the plan stands in sight is known once it was laid out.
            window.request_animation_frame();
        }
        if talks && !planned {
            talk::follow(&self.scroller, &mut self.drawn, room.read(cx));
        }
        // The whole talk is open over the picture, so it need not stand here too.
        let wide = super::wide(cx);
        // Without room for its plan the question names the stages. Neither the list nor the talk begins above it then.
        let short = planned && self.plan_fits() == Some(false);
        let lines = if talks && !wide && !short { talk::lines(|f: &mut Steps| &mut f.kept, &self.kept, true, cx) } else { vec![] };
        let body = f32::from(self.body.get().size.height);
        let row = f32::from(z.h_row);
        // The request and the two rows stand above the steps.
        let fits = if lines.is_empty() { (((body - 4.8 * row) / row) as usize).max(3) } else { BESIDE_A_TALK };
        let holds = one.as_ref().filter(|a| a.holds()).is_some();
        let fits = if body > 0. && !planned { fits } else { 99 };
        // The step it is at stays in sight, at the edge it went out of.
        let step = one.as_ref().filter(|a| a.holds()).and_then(|a| {
            let states: Vec<StepState> = a.steps.iter().map(|s| s.state).collect();
            let at = states.iter().position(|s| *s == StepState::Now)?;
            let row = rows(&states, fits, self.done_open, self.next_open).iter().position(|r| *r == Row::Step(at))?;
            let (list, body) = (self.listed.get(), self.body.get());
            let top = list.top() + px(8.) + z.h_row * row as f32;
            let (above, below) = (top < body.top() - z.h_row / 4., top + z.h_row * 0.75 > body.bottom());
            (list.size.height > px(0.) && (above || below)).then(|| (above, self.one_step(a, at, cx)))
        });
        let (trouble, used) = if talks { (talk::trouble(cx), talk::used(cx)) } else { (None, None) };
        let chooser = one.as_ref().and_then(|a| self.chooser(&all, a.id, cx));
        let about = one.as_ref().map(|a| {
            let request = a.request.trim().to_string();
            let steps = if short { vec![] } else { self.step_rows(a, fits, cx) };
            v().gap(px(8.))
                .children((!request.is_empty()).then(|| {
                    z.body.on(div()).id("request").text_color(t.dim).line_clamp(2).text_ellipsis().child(request.clone()).tooltip(tip(request.clone(), None))
                }))
                .when(a.holds(), |d| d.child(self.holds(a, cx)))
                .when(a.away && a.holds(), |d| d.child(self.is_away(a, cx)))
                .when(a.plans && !a.away, |d| d.child(self.before_the_plan(a, cx)))
                .when(!steps.is_empty(), |d| d.child(v().relative().pt(px(8.)).mx(px(-8.)).border_t_1().border_color(t.line).child(measure(self.listed.clone())).children(steps)))
                .children(self.scenes(a, cx))
                .into_any_element()
        });
        // While the sheet under the switch asks about something outside the film, it is not asked twice.
        let twice = super::questions::shown(cx);
        let question = one.as_ref().filter(|a| !twice || a.question.as_ref().is_none_or(|q| !matches!(q.about, About::Outside(_)))).and_then(|a| self.question(a, cx));
        let now = one.as_ref().filter(|_| question.is_some()).and_then(|a| Some((a.id, a.question.as_ref()?.text.clone())));
        if self.asks.as_ref().map(|a| (a.0, a.1.as_str())) != now.as_ref().map(|n| (n.0, n.1.as_str())) {
            self.asks = now.map(|(id, text)| (id, text, Instant::now()));
        }
        let (has_talk, has_used) = (!lines.is_empty(), used.is_some());
        v().size_full()
            .id("steps")
            .role(gpui::Role::Group)
            .aria_label(title(cx))
            .children(chooser)
            // The row of the step it is at is wider than the text of the others.
            .child(
                div().flex_1().min_h_0().mx(px(-8.)).relative().child(measure(self.body.clone())).child(
                    scroll_area("steps-and-talk").track(&self.scroller).child(
                        v().gap(px(8.)).px(px(8.)).pb(px(8.)).children(about).when(has_talk, |d| d.child(v().pt(px(8.)).gap(px(8.)).border_t_1().border_color(t.line).children(lines))),
                    ),
                )
                .children(step.map(|(above, s)| div().absolute().left_0().right_0().rounded(R_SEL).bg(t.stage).map(|d| if above { d.top_0() } else { d.bottom_0() }).child(s))),
            )
            .child(
                v().flex_none()
                    .gap(px(8.))
                    .pt(px(8.))
                    .children(question)
                    .when(talks && has_talk && !holds && trouble.is_none() && super::changed_nothing(cx), |d| d.child(z.body.on(div()).id("no-change").text_color(t.text).child("This job changed nothing in the film.")))
                    .children(trouble)
                    .when(talks && (has_talk || has_used || wide), |d| {
                        d.child(
                            h().gap(px(8.))
                                .children(used.map(|(short, all)| z.label.on(div()).id("used").flex_1().min_w_0().truncate().text_color(t.dim).tooltip(tip(all, None)).child(short)))
                                .when(!has_used, |d| d.child(div().flex_1()))
                                .child(button("open-talk", if wide { "Close the talk" } else { "Open the talk" }).look(Look::Ghost).on_click(|_, _, cx| turn_wide(cx))),
                        )
                    })
                    .children(one.as_ref().filter(|_| holds).map(|a| self.acts(a, cx)))
                    .when(!holds, |d| {
                        // What it did is one press away, also when the person took the part back.
                        let changed = one.as_ref().is_some_and(|a| a.changes > 0) || super::changed_something(cx);
                        let see = button("see-changes", "See what changed").look(Look::Soft).command("assistant.activity").with_key();
                        d.child(h().gap(px(8.)).flex_wrap().when(changed, |d| d.child(see)).child(button("close-steps", "Close").look(Look::Soft).on_click(|_, _, cx| hide_steps(cx))))
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps(done: usize, now: bool, next: usize) -> Vec<StepState> {
        [vec![StepState::Done; done], vec![StepState::Now; usize::from(now)], vec![StepState::Next; next]].concat()
    }

    #[test]
    fn no_step_leaves_without_a_row_that_counts_it() {
        for (done, now, next) in [(0, true, 0), (4, true, 4), (9, true, 0), (0, true, 12), (20, true, 20), (3, false, 9), (5, false, 0)] {
            let all = steps(done, now, next);
            for room in 1..30 {
                let list = rows(&all, room, false, false);
                let counted: usize = list.iter().map(|r| if let Row::Done(n) | Row::Next(n) = r { *n } else { 1 }).sum();
                assert_eq!(counted, all.len(), "{done} {now} {next} in {room}");
                assert!(!now || list.contains(&Row::Step(done)), "the step it is at always shows");
                assert!(room < 4 || list.len() <= room.max(3), "{} rows in {room}", list.len());
            }
        }
    }

    #[test]
    fn a_scene_that_was_only_laid_is_still_to_be_cut() {
        let card = |id, state| SceneCard { id, state, ..Default::default() };
        let all = [card(1, SceneState::Reviewed), card(2, SceneState::Cut), card(3, SceneState::Laid), card(4, SceneState::Planned)];
        let of = |at| all.iter().map(|c| scene_step(c, at)).collect::<Vec<_>>();
        assert_eq!(of(Some(3)), [StepState::Done, StepState::Done, StepState::Now, StepState::Next]);
        assert_eq!(of(None), [StepState::Done, StepState::Done, StepState::Next, StepState::Next]);
        assert_eq!((scene_word(&all[2], true), scene_word(&all[2], false), scene_word(&all[0], false)), ("now", "laid", "checked"));
    }

    #[test]
    fn the_done_steps_fold_first_and_a_click_opens_them() {
        let all = steps(4, true, 4);
        assert_eq!(rows(&all, 9, false, false).len(), 9, "they fit");
        assert_eq!(rows(&all, 8, false, false), [Row::Done(4), Row::Step(4), Row::Step(5), Row::Step(6), Row::Step(7), Row::Step(8)]);
        assert_eq!(rows(&all, 4, false, false), [Row::Done(4), Row::Step(4), Row::Step(5), Row::Next(3)]);
        assert_eq!(rows(&all, 4, true, true).len(), 9);
    }
}
