//! The control switch in the centre of the top bar (7.1), and the menu when more than one AI edits (7.10).

use std::cell::Cell;
use std::rc::Rc;

use gpui::{App, AppContext, Bounds, Context, Entity, Global, Hsla, IntoElement, Pixels, Render, SharedString, Window, div, prelude::*, px};

use super::{at_work, go_to_steps, hand, live, pause, questions, resume, sheet, sheets, take_back};
use crate::ai_state::{self, AgentAtWork, WorkState};
use crate::commands;
use crate::connections::own;
use crate::state::app;
use crate::theme::{BW, R_BTN, R_FIELD, Sizes, Theme};
use crate::ui::{Item, Place, control_context, h, item, key_focus, measure, open_menu_with, outline, presses, tip, tip_delay};

/// Where the switch was drawn last. What an AI asks hangs under it.
struct At(Rc<Cell<Bounds<Pixels>>>);

impl Global for At {}

pub fn place(cx: &App) -> Option<Bounds<Pixels>> {
    cx.try_global::<At>().map(|a| a.0.get())
}

pub struct Switch {
    at: Rc<Cell<Bounds<Pixels>>>,
}

/// What one half of the switch says and how it looks.
#[derive(Clone, Debug, PartialEq)]
pub struct Half {
    pub words: SharedString,
    pub look: Look,
    /// The key that presses it, for the half that changes who edits or that waits for an answer.
    pub key: Option<SharedString>,
    /// It names an agent that proves no name.
    pub unproven: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// The person edits.
    Person,
    /// An AI edits, or asks.
    Ai,
    /// Words in the colour of the AI: it is done, or an agent asks to begin.
    Words,
    /// The AI is paused: the same with a line around it.
    Paused,
    Quiet,
}

/// What more than one AI does, in one phrase.
pub fn several(all: &[&AgentAtWork]) -> String {
    let n = all.len();
    match all.iter().filter(|a| works(a)).count() {
        0 if all.iter().all(|a| a.away) => format!("{n} AIs are not connected"),
        0 if all.iter().all(|a| !a.away) => format!("{n} AIs are paused"),
        0 => format!("{n} AIs hold a part"),
        1 => format!("1 of {n} AIs edits"),
        w if w < n => format!("{w} of {n} AIs edit"),
        _ => format!("{n} AIs edit"),
    }
}

/// It is there and not paused.
fn works(a: &AgentAtWork) -> bool {
    a.state != WorkState::Paused && !a.away
}

/// Both halves for what goes on now. `asks` is an agent that asks while none holds a part: its name, and whether it
/// proves none.
pub fn halves(view: &ai_state::AiView, s: &vv_core::Sequence, built_in: &str, asks: Option<(&str, bool)>, key: Option<SharedString>, yes: Option<SharedString>) -> (Half, Half) {
    let half = |words: String, look: Look| Half { words: words.into(), look, key: None, unproven: false };
    let of = |a: &AgentAtWork, look: Look| Half { unproven: a.unproven, key: yes.clone().filter(|_| a.state == WorkState::Asking && !a.away), ..half(a.says(s), look) };
    let you = half("You edit".into(), Look::Person);
    let back = Half { key: key.clone(), ..half("Take back".into(), Look::Quiet) };
    let working: Vec<_> = view.agents.iter().filter(|a| a.holds()).collect();
    match working.as_slice() {
        [] => {
            let right = match (asks, view.done()) {
                (Some((who, unproven)), _) => Half { unproven, key: yes, ..half(format!("{who} asks"), Look::Words) },
                (None, Some(done)) => of(done, Look::Words),
                (None, None) => Half { key, ..half(format!("Hand to {built_in}"), Look::Quiet) },
            };
            (you, right)
        }
        [one] => {
            let look = if one.state == WorkState::Paused || one.away { Look::Paused } else { Look::Ai };
            (back, of(one, look))
        }
        all => {
            let right = match all.iter().filter(|a| a.state == WorkState::Asking && !a.away).collect::<Vec<_>>().as_slice() {
                [] if !all.iter().any(|a| works(a)) => half(several(all), Look::Paused),
                [] => half(several(all), Look::Ai),
                [one] => of(one, Look::Ai),
                asking => Half { key: yes, ..half(format!("{} AIs ask", asking.len()), Look::Ai) },
            };
            (back, right)
        }
    }
}

impl Switch {
    pub fn new(_: &mut Window, cx: &mut App) -> Entity<Self> {
        let at = Rc::new(Cell::new(Bounds::default()));
        cx.set_global(At(at.clone()));
        cx.new(|cx| {
            cx.observe(&app(cx), |_, _, cx| cx.notify()).detach();
            Self { at }
        })
    }

    fn half(&self, id: &'static str, half: &Half, about: SharedString, window: &mut Window, cx: &mut Context<Self>, press: fn(&mut Window, &mut App)) -> impl IntoElement + use<> {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let (focus, by_key) = key_focus(&id.into(), window, cx);
        let clear = gpui::transparent_black();
        let (fill, ink, edge): (Hsla, Hsla, Hsla) = match half.look {
            Look::Person => (t.solid, t.on_solid, clear),
            Look::Ai => (t.ai_bg, t.on_ai, if t.dark { clear } else { t.ai_edge }),
            Look::Words => (clear, t.ai, clear),
            Look::Paused => (clear, t.ai, t.ai),
            Look::Quiet => (clear, t.dim, clear),
        };
        z.body
            .medium()
            .on(h())
            .id(id)
            .relative()
            .h_full()
            .px(px(12.))
            .gap(px(8.))
            .rounded(R_BTN)
            .bg(fill)
            .border(BW)
            .border_color(edge)
            .text_color(ink)
            .whitespace_nowrap()
            .key_context(control_context())
            .track_focus(&focus)
            .role(gpui::Role::Button)
            .aria_label(if half.unproven { format!("{}, not proven", half.words) } else { half.words.to_string() })
            .aria_description(about.clone())
            .when(half.look == Look::Quiet, |d| d.hover(|s| s.text_color(t.text)))
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(move |e, window, cx| {
                if presses(e) {
                    press(window, cx)
                }
            })
            .tooltip(tip(about, None))
            .tooltip_show_delay(tip_delay(cx))
            .child(div().child(half.words.clone()))
            .when(half.unproven, |d| d.child(z.label.on(div()).child("not proven")))
            // Under 1100 the key gives way first, so that the names of the film keep their room.
            .children(half.key.clone().filter(|_| window.viewport_size().width >= px(1100.)).map(|k| z.label.on(div()).text_color(if half.look == Look::Ai { t.on_ai.opacity(0.7) } else { t.faint }).child(k)))
            .when(by_key, |d| d.child(outline(R_BTN, window, cx)))
    }
}

impl Render for Switch {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let view = ai_state::current(cx);
        let state = app(cx);
        let s = state.read(cx).sequence().clone();
        let built_in = ai_state::built_in(cx);
        let asks = sheets(cx).first().map(|x| (live::shown_name(&x.who, &built_in), !x.proven)).or_else(|| questions::open(cx).first().map(|r| (live::shown_name(&r.who, &built_in), questions::unproven(r, cx))));
        let (left, right) = halves(&view, &s, &built_in, asks.as_ref().map(|(who, unproven)| (who.as_str(), *unproven)), crate::keymap::label("ai.hand", cx), crate::keymap::label("ai.yes", cx));
        let held = view.agents.iter().any(|a| a.holds());
        let more = view.agents.iter().filter(|a| a.holds()).count() > 1;
        let (about_left, about_right): (SharedString, SharedString) = if held {
            let part = view.agents.iter().find(|a| a.holds()).map(|a| a.gets.label(&s)).unwrap_or_default();
            (if more { "Choose whose part you take back".into() } else { format!("{part} is yours again, at once").into() }, if more { "Show what each of them does".into() } else { "Show its steps".into() })
        } else {
            let right = match right.look {
                Look::Words if asks.is_some() => "Open its question",
                Look::Words => "See what it changed",
                _ if own::answers(cx).is_none() && !ai_state::made_up(cx) => "Connect a model first",
                _ => "Hand it the film or a part of it",
            };
            ("You edit the film".into(), right.into())
        };
        div()
            .relative()
            .child(measure(self.at.clone()))
            .child(
                h().id("who-edits")
                    .role(gpui::Role::Group)
                    .aria_label("Who edits")
                    .h(z.h_switch)
                    .p(px(2.))
                    .gap(px(2.))
                    .rounded(R_FIELD)
                    .border(BW)
                    .border_color(t.line2)
                    .child(self.half("switch-left", &left, about_left, window, cx, |window, cx| {
                        if !at_work(cx).is_empty() {
                            hand(window, cx)
                        }
                    }))
                    .child(self.half("switch-right", &right, about_right, window, cx, press_right)),
            )
    }
}

fn press_right(window: &mut Window, cx: &mut App) {
    let working = at_work(cx);
    match working.as_slice() {
        [] if !sheets(cx).is_empty() => sheet::open_first(window, cx),
        [] if !questions::open(cx).is_empty() => questions::show(window, cx),
        [] if !ai_state::current(cx).agents.is_empty() => commands::run("assistant.activity", window, cx),
        [] => hand(window, cx),
        [_] if !questions::open(cx).is_empty() => questions::show(window, cx),
        [_] => go_to_steps(cx),
        _ => menu(window, cx),
    }
}

/// One row for each AI at work: its name, its part and its state, with Pause and Take back for that one.
pub fn menu(window: &mut Window, cx: &mut App) {
    let s = app(cx).read(cx).sequence().clone();
    let mut items: Vec<Item> = vec![];
    for a in at_work(cx) {
        let state = match a.state {
            WorkState::Editing | WorkState::Asking if a.away => "is not connected",
            WorkState::Editing => "edits",
            WorkState::Paused => "is paused",
            WorkState::Asking => "asks",
            WorkState::Done => "is done",
        };
        let name = if a.unproven { format!("{} (not proven)", a.first()) } else { a.first().to_string() };
        items.push(Item::Heading(format!("{name}, {}, {state}", a.gets.words(&s)).into()));
        let (who, paused) = (a.who.clone(), a.state == WorkState::Paused);
        items.push(item(if paused { "Resume" } else { "Pause" }, move |_, cx| if paused { resume(&who, cx) } else { pause(&who, cx) }).icon(if paused { "player-play" } else { "player-pause" }).into());
        let who = a.who.clone();
        items.push(item("Take back", move |_, cx| take_back(&who, cx)).icon("arrow-back-up").into());
        items.push(Item::Line);
    }
    let who: Vec<String> = at_work(cx).into_iter().map(|a| a.who).collect();
    items.push(
        item("Take everything back", move |_, cx| {
            for w in &who {
                take_back(w, cx);
            }
        })
        .into(),
    );
    let at = place(cx).map_or(Place::Upper, Place::Below);
    open_menu_with(at, items, px(300.), None, window, cx);
    crate::ui::name_top("Who edits", cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_state::{AiView, fixture};

    fn says(name: &str, asks: Option<&str>) -> (String, Look, String, Look) {
        let p = ai_state::film::project().unwrap();
        let view: AiView = fixture(name).unwrap();
        let (a, b) = halves(&view, p.active(), "Claude", asks.map(|a| (a, false)), Some("Shift H".into()), Some("Alt Enter".into()));
        let asking = asks.is_some() || name == "asks";
        assert_eq!(b.key.as_deref() == Some("Alt Enter"), asking, "{name}: the half that asks shows the key of the answer");
        let (a, b) = (a, Half { key: b.key.filter(|_| !asking), ..b });
        assert_eq!(a.key.is_some() as u8 + b.key.is_some() as u8, u8::from(view.agents.iter().any(|a| a.holds()) || (view.agents.is_empty() && asks.is_none())), "only the half that changes who edits shows its key");
        (a.words.to_string(), a.look, b.words.to_string(), b.look)
    }

    #[test]
    fn the_switch_says_who_edits() {
        let is = |name, asks, left: &str, a, right: &str, b| assert_eq!(says(name, asks), (left.to_string(), a, right.to_string(), b), "{name}");
        is("nobody", None, "You edit", Look::Person, "Hand to Claude", Look::Quiet);
        is("nobody", Some("Codex"), "You edit", Look::Person, "Codex asks", Look::Words);
        is("edits", None, "Take back", Look::Quiet, "Claude edits scene 33", Look::Ai);
        is("paused", None, "Take back", Look::Quiet, "Claude is paused", Look::Paused);
        is("asks", None, "Take back", Look::Quiet, "Claude asks", Look::Ai);
        is("done", None, "You edit", Look::Person, "Claude is done. Look", Look::Words);
        is("two", None, "Take back", Look::Quiet, "2 AIs edit", Look::Ai);
        is("tracks", None, "Take back", Look::Quiet, "Claude edits 2 tracks", Look::Ai);
        is("range", None, "Take back", Look::Quiet, "Claude edits 12:35 to 12:42", Look::Ai);
    }

    #[test]
    fn an_agent_that_proves_no_name_has_its_mark() {
        let p = ai_state::film::project().unwrap();
        let mut view: AiView = fixture("edits").unwrap();
        let right = |view: &AiView, asks| halves(view, p.active(), "Claude", asks, None, None).1;
        assert!(!right(&view, None).unproven);
        view.agents[0].unproven = true;
        assert!(right(&view, None).unproven);
        assert!(right(&AiView::default(), Some(("Codex", true))).unproven && !right(&AiView::default(), Some(("Codex", false))).unproven);
    }

    #[test]
    fn an_agent_whose_program_is_closed_edits_nothing() {
        let p = ai_state::film::project().unwrap();
        for name in ["edits", "asks"] {
            let mut view: AiView = fixture(name).unwrap();
            view.agents[0].away = true;
            let right = halves(&view, p.active(), "Claude", None, None, None).1;
            assert_eq!((right.words.as_ref(), right.look), ("Claude is not connected", Look::Paused), "{name}");
        }
    }

    #[test]
    fn when_all_are_paused_none_edits() {
        let p = ai_state::film::project().unwrap();
        let mut view: AiView = fixture("two").unwrap();
        view.agents[0].state = WorkState::Paused;
        let right = halves(&view, p.active(), "Claude", None, None, None).1;
        assert_eq!((right.words.as_ref(), right.look), ("1 of 2 AIs edits", Look::Ai));
        view.agents[1].away = true;
        let right = halves(&view, p.active(), "Claude", None, None, None).1;
        assert_eq!((right.words.as_ref(), right.look), ("2 AIs hold a part", Look::Paused));
        view.agents[1] = AgentAtWork { away: false, state: WorkState::Paused, ..view.agents[1].clone() };
        let right = halves(&view, p.active(), "Claude", None, None, None).1;
        assert_eq!((right.words.as_ref(), right.look), ("2 AIs are paused", Look::Paused));
    }

    #[test]
    fn with_no_model_the_switch_names_the_ai() {
        let p = ai_state::film::project().unwrap();
        let (_, right) = halves(&AiView::default(), p.active(), "the AI", None, None, None);
        assert_eq!(right.words.as_ref(), "Hand to the AI");
    }
}
