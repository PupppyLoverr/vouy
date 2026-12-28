//! Questions about things outside the film (7.9): an AI wants to write a file, spend money or send something away. One
//! small sheet hangs under the switch, and nothing outside the film happens before an answer.

use std::time::{Duration, Instant};

use gpui::{App, AppContext, Context, IntoElement, KeyBinding, Render, SharedString, Window, actions, div, prelude::*, px};
use vv_connect::permissions::{Request, Scope};

use super::{live, under_the_switch};
use crate::agents;
use crate::ai_state;
use crate::assistant::desk::{Waiting, desk};
use crate::theme::{BW, R_POP, Sizes, Theme};
use crate::ui::{Kind, Look, Place, button, close_layer, h, name_top, open_layer, spacer, v};

actions!(outside_the_film, [AllowOnce, Refuse]);

const CONTEXT: &str = "OutsideTheFilm";

/// The questions that wait, oldest first. Empty in a design picture.
pub fn open(cx: &mut App) -> Vec<Request> {
    if ai_state::made_up(cx) { vec![] } else { desk(cx).read(cx).waiting.iter().map(|w| w.request.clone()).collect() }
}

/// Whether one of them waits.
pub fn waits(cx: &App) -> bool {
    !ai_state::made_up(cx) && crate::assistant::desk::waits(cx)
}

/// What the sheet says in the bottom line while it is open.
pub fn in_words(cx: &App) -> Option<crate::asks::Question> {
    let r = crate::assistant::desk::first(cx).filter(|_| shown(cx))?;
    let who = live::shown_name(&r.who, &ai_state::built_in_first(cx));
    Some(crate::asks::Question { sentence: format!("{who} asks.").into(), yes: "allow once", no: "no", choices: false })
}

/// Puts a question before the person that was not there before, unless they are writing or answering something else.
/// Then the switch says that it waits.
pub fn fresh(window: &mut Window, cx: &mut App) {
    if !crate::ui::typing(window) && !crate::ui::blocked(cx) && crate::hand::now(cx).is_none() {
        show(window, cx);
    }
}

pub fn show(window: &mut Window, cx: &mut App) {
    if open(cx).is_empty() || shown(cx) {
        return;
    }
    if !cx.has_global::<Shown>() {
        cx.bind_keys([KeyBinding::new("enter", AllowOnce, Some(CONTEXT)), KeyBinding::new("escape", Refuse, Some(CONTEXT)), KeyBinding::new("alt-enter", AllowOnce, Some(CONTEXT)), KeyBinding::new("alt-shift-enter", Refuse, Some(CONTEXT))]);
    }
    let view = cx.new(|cx| {
        let desk = desk(cx);
        cx.observe(&desk, |_, _, cx| cx.notify()).detach();
        cx.spawn(async move |this, cx| {
            // The time that is left.
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.update(cx, |_: &mut Ask, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();
        Ask { focus: cx.focus_handle(), on: None, layer: 0 }
    });
    cx.set_global(Shown(view.downgrade()));
    let place = match under_the_switch(cx) {
        Place::Below(at) => Place::Below(super::centred(at, px(WIDE))),
        other => other,
    };
    let focus = view.read(cx).focus.clone();
    let layer = open_layer(Kind::Dialog, place, view.clone(), focus, window, cx);
    name_top("A question of an AI", cx);
    view.update(cx, |s, _| s.layer = layer);
}

struct Shown(gpui::WeakEntity<Ask>);

impl gpui::Global for Shown {}

/// Whether the sheet with the question is open.
pub fn shown(cx: &App) -> bool {
    cx.try_global::<Shown>().is_some_and(|s| s.0.upgrade().is_some())
}

const WIDE: f32 = 460.;

fn is_full_path(text: &str) -> bool {
    text.starts_with('/') || text.get(1..3) == Some(":\\")
}

/// The path in a request such as "Save a picture to /home/me/My films/a.png". The tools write it without quotes at the
/// end, so spaces belong to it.
fn path_at_end(what: &str) -> Option<&str> {
    let after = |sign: &str| what.match_indices(sign).map(|(i, _)| &what[i + sign.len()..]).find(|t| is_full_path(t));
    ["Read ", "Replace "].iter().filter_map(|s| what.strip_prefix(s)).find(|t| is_full_path(t)).or_else(|| after(" to ")).map(|p| p.trim_end_matches('.'))
}

/// The end of a path: the folder and the file.
fn near(path: &str) -> String {
    let parts: Vec<&str> = path.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    parts[parts.len().saturating_sub(2)..].join("/")
}

/// What an AI wants to do, in one sentence: "Claude wants to write a file: Desktop/still.png".
pub fn sentence(r: &Request, built_in: &str) -> String {
    let who = live::shown_name(&r.who, built_in);
    let what = r.what.trim().trim_end_matches('.');
    if let (Some(path), Some(act)) = (path_at_end(what), match r.scope {
        Scope::Files => Some("write a file"),
        Scope::Outside => Some("read a file"),
        Scope::Destroy => Some("replace a file"),
        _ => None,
    }) {
        return format!("{who} wants to {act}: {}", near(path));
    }
    let mut c = what.chars();
    match c.next() {
        Some(first) => format!("{who} wants to {}{}", first.to_lowercase(), c.as_str()),
        None => format!("{who} wants to {}", r.scope.label()),
    }
}

/// What it costs and what it touches, under the sentence.
fn more(r: &Request) -> Vec<String> {
    let mut out = vec![];
    if let Some(path) = path_at_end(&r.what) {
        out.push(path.to_owned());
    }
    match (&r.cost, r.scope) {
        (Some(c), _) if !c.trim().is_empty() => out.push(format!("Cost: {}", c.trim())),
        (_, Scope::Spend) => out.push("Cost: not known, the service does not say".into()),
        _ => {}
    }
    let detail = r.detail.trim();
    // Raw data says nothing to a person.
    if !detail.is_empty() && !detail.starts_with(['{', '[']) && !out.iter().any(|x| x == detail) {
        out.push(detail.to_owned());
    }
    out
}

/// The answers of a question, with whether they allow it, and for always. "Always allow" stands there only where the
/// engine can keep it, and never for reading outside the open folders: that would open every file of this computer.
pub fn answers(r: &Request, cx: &App) -> Vec<(&'static str, bool, bool)> {
    let always = r.scope != Scope::Outside && agents::app(cx).approvals.offers_always(r.id);
    [("Allow once", true, false)].into_iter().chain(always.then_some(("Always allow", true, true))).chain([("No", false, false)]).collect()
}

/// The person chose the answer with this number.
pub fn answer(id: u64, i: usize, cx: &mut App) {
    let Some(r) = open(cx).into_iter().find(|r| r.id == id) else { return };
    let Some((_, allow, always)) = answers(&r, cx).get(i).copied() else { return };
    agents::app(cx).approvals.answer(id, allow, always);
    desk(cx).update(cx, |d, cx| {
        d.waiting.retain(|w| w.request.id != id);
        cx.notify();
    });
}

/// Whether an agent asks that proves no name. The built-in AI needs no proof.
pub fn unproven(r: &Request, cx: &App) -> bool {
    r.who != vv_core::control::ASSISTANT && !agents::app(cx).session.control_view().known.iter().any(|a| a.name == r.who && a.proven)
}

/// "4:05" for the time that is left of what the question waits.
fn left(patience: Duration, since: Instant, now: Instant) -> String {
    let s = patience.saturating_sub(now.saturating_duration_since(since)).as_secs();
    format!("{}:{:02}", s / 60, s % 60)
}

pub struct Ask {
    focus: gpui::FocusHandle,
    /// The question on the sheet and when it appeared.
    on: Option<(u64, Instant)>,
    layer: u64,
}

impl Ask {
    fn answer(&mut self, i: usize, cx: &mut Context<Self>) {
        // The first press on a sheet that has just appeared was on its way to something else.
        let Some((id, _)) = self.on.filter(|(_, at)| at.elapsed() > super::sheet::SETTLE) else { return };
        answer(id, i, cx);
        super::refresh(cx);
        cx.notify();
    }
}

impl Render for Ask {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let waiting: Vec<Waiting> = desk(cx).read(cx).waiting.clone();
        let Some(Waiting { request: r, since }) = waiting.first().cloned() else {
            let id = self.layer;
            window.defer(cx, move |window, cx| close_layer(id, window, cx));
            return div();
        };
        let now = Instant::now();
        if self.on.is_none_or(|(id, _)| id != r.id) {
            self.on = Some((r.id, now));
        }
        let all = answers(&r, cx);
        let no = all.len() - 1;
        let unproven = unproven(&r, cx);
        // An agent from outside waits a shorter time than the built-in AI.
        let patience = agents::app(cx).approvals.patience_for(&r.who);
        let built_in = ai_state::built_in_first(cx);
        let line = |text: SharedString| z.body.on(div()).text_color(t.dim).child(text);
        let queue = waiting.len();
        div().child(
            v().id("outside")
                .key_context(CONTEXT)
                .track_focus(&self.focus)
                .role(gpui::Role::Dialog)
                .aria_label(sentence(&r, &built_in))
                .on_action(cx.listener(|s, _: &AllowOnce, _, cx| s.answer(0, cx)))
                .on_action(cx.listener(move |s, _: &Refuse, _, cx| s.answer(no, cx)))
                .w(px(WIDE))
                .p(px(20.))
                .gap(px(8.))
                .rounded(R_POP)
                .bg(t.pop)
                .border(BW)
                .border_color(t.line2)
                .shadow(t.shadow_pop.boxes())
                .text_color(t.text)
                .child(z.title.on(div()).child(sentence(&r, &built_in)))
                .when(unproven, |d| d.child(h().child(super::sheet::unproven_mark(cx))))
                .children(more(&r).into_iter().map(|x| line(x.into())))
                // Beside three answers it would push the last one over the edge.
                .child(z.label.on(div()).text_color(t.dim).child(match queue {
                    1 => format!("{} left, then it is refused", left(patience, since, now)),
                    n => format!("1 of {n}, {} left", left(patience, since, now)),
                }))
                .child(
                    h().pt(px(12.))
                        .gap(px(8.))
                        .child(spacer())
                        .children(all.iter().enumerate().skip(1).rev().map(|(i, (name, ..))| {
                            let b = button(crate::ui::nth("outside", i as u64), *name).look(Look::Soft).on_click(cx.listener(move |s, _, _, cx| s.answer(i, cx)));
                            if i == no { b.key("Esc") } else { b.tip("Until this program closes. The rules are in Settings, Control") }
                        }))
                        .child(button("allow-once", "Allow once").primary().key("Enter").on_click(cx.listener(|s, _, _, cx| s.answer(0, cx)))),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(scope: Scope, what: &str, detail: &str, cost: Option<&str>) -> Request {
        Request { id: 1, who: "assistant".into(), scope, what: what.into(), detail: detail.into(), cost: cost.map(Into::into) }
    }

    #[test]
    fn the_sheet_names_the_act_and_what_it_touches() {
        let says = |scope, what| sentence(&r(scope, what, "", None), "Claude");
        assert_eq!(says(Scope::Files, "Save a picture to /home/me/Desktop/osprey-still.png"), "Claude wants to write a file: Desktop/osprey-still.png");
        assert_eq!(says(Scope::Outside, "Read /home/me/My films/a.mp4"), "Claude wants to read a file: My films/a.mp4");
        assert_eq!(says(Scope::Destroy, "Replace /home/me/a.mp4."), "Claude wants to replace a file: me/a.mp4");
        assert_eq!(says(Scope::Destroy, "Throw away unsaved changes"), "Claude wants to throw away unsaved changes");
        assert_eq!(says(Scope::Spend, "Generate with Runway: a red car"), "Claude wants to generate with Runway: a red car");
        assert_eq!(says(Scope::Outside, "Open the folder /home/me/films to agents"), "Claude wants to open the folder /home/me/films to agents");
        assert_eq!(says(Scope::Run, ""), "Claude wants to start other programs");
        assert_eq!(sentence(&Request { who: "Codex".into(), ..r(Scope::Network, "Download Voice (60 MB)", "", None) }, "Claude"), "Codex wants to download Voice (60 MB)");
    }

    #[test]
    fn a_price_that_is_not_known_is_said_openly_and_raw_data_stays_away() {
        assert_eq!(more(&r(Scope::Spend, "Generate with x", "", Some("5 credits"))), ["Cost: 5 credits"]);
        assert!(more(&r(Scope::Spend, "Generate with x", "", None))[0].contains("not known"));
        assert!(more(&r(Scope::Network, "Use play_song of studio", "{\"a\": 1}", None)).is_empty());
        assert_eq!(more(&r(Scope::Files, "Save a picture to /tmp/a.png", "/tmp/a.png", None)), ["/tmp/a.png"]);
    }

    #[test]
    fn the_time_left_counts_down() {
        let at = Instant::now();
        let patience = Duration::from_secs(300);
        assert_eq!(left(patience, at, at), "5:00");
        assert_eq!(left(patience, at, at + Duration::from_secs(243)), "0:57");
        assert_eq!(left(patience, at, at + Duration::from_secs(900)), "0:00");
        assert_eq!(left(Duration::from_secs(120), at, at), "2:00", "an agent from outside");
    }
}
