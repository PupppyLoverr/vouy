//! A whole film that the built-in AI makes in stages: how it begins, the yes to its treatment, and how it goes on.

use gpui::{App, AppContext, Window, px};
use serde_json::{Value, json};
use vv_core::control::{ASSISTANT, Asks};
use vv_tools::director::{End, StopAt};

use super::{Control, act, at_work, go_to_steps, in_sight, live_job, refresh, show_steps};
use crate::agents;
use crate::ai_state;
use crate::assistant::talk::film::{Go, stop_at};
use crate::assistant::talk::room;
use crate::commands;
use crate::state::{Page, app};
use crate::ui::{Look, TextInput, Tone, answer, close_top, field, form, toast_with};

/// Hands the whole film over and lets it be made in stages. The director does the hand-over itself.
pub fn start(request: String, asks: Asks, stop: StopAt, cx: &mut App) -> Result<(), String> {
    go(Go::Start { request, asks, stop }, cx)
}

/// Goes on where the film stands, also after a restart. Only a press of the person comes here.
pub fn go_on(stop: Option<StopAt>, cx: &mut App) -> Result<(), String> {
    go(Go::On(stop), cx)
}

fn go(what: Go, cx: &mut App) -> Result<(), String> {
    room(cx).update(cx, |r, cx| r.make_film(what, cx))?;
    let c = cx.global_mut::<Control>();
    (c.part, c.whose, c.own) = (None, None, None);
    show_steps(cx);
    refresh(cx);
    Ok(())
}

/// The same from a button, where nothing else would say why it did not begin.
pub fn on(cx: &mut App) {
    if let Err(why) = go_on(None, cx) {
        commands::complain(why, cx);
    }
}

/// After an answer to whoever makes a film. An agent from outside goes on by itself.
pub fn answered(who: &str, cx: &mut App) {
    if who == ASSISTANT && !room(cx).read(cx).shown.running {
        on(cx);
    }
}

/// The limit was raised by the person.
pub fn past_limit(cx: &mut App) {
    let stop = room(cx).read(cx).next.as_ref().map(stop_at);
    if let Err(why) = go_on(stop, cx) {
        commands::complain(why, cx);
    }
}

/// The treatment as a sheet, where it is read and changed.
pub fn read(window: &mut Window, cx: &mut App) {
    commands::run("film.treatment", window, cx);
}

/// Asks what should be different, and gives the treatment back with these words.
pub fn send_back(who: &str, window: &mut Window, cx: &mut App) {
    let input = cx.new(|cx| TextInput::new("What should be different?", cx).multiline().submit_on_enter().rows(5));
    let (name, text) = (who.to_owned(), input.clone());
    let send = move |cx: &mut App| {
        let words = text.read(cx).text().trim().to_owned();
        if !words.is_empty() {
            back(&name, &words, cx);
        }
    };
    let by_enter = send.clone();
    window
        .subscribe(&input, cx, move |_, e: &crate::ui::InputEvent, window, cx| {
            if matches!(e, crate::ui::InputEvent::Submit(_)) {
                let send = by_enter.clone();
                window.defer(cx, move |window, cx| {
                    close_top(window, cx);
                    send(cx);
                });
            }
        })
        .detach();
    let body = cx.new(|_| Words(input.clone()));
    let first = ai_state::current(cx).agents.iter().find(|a| a.who == who).map_or_else(String::new, |a| a.first().to_owned());
    let answers = vec![answer("Cancel", Look::Soft, |_, _| {}), answer("Send back", Look::Primary, move |_, cx| send(cx))];
    form("Send the treatment back", format!("{first} writes it again and asks once more. The cut stays as it is."), Some(body.into()), px(480.), answers, window, cx);
    input.update(cx, |i, cx| i.focus_over(window, cx));
}

struct Words(gpui::Entity<TextInput>);

impl gpui::Render for Words {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        field(&self.0)
    }
}

/// The words of the person go with the treatment, and it is written again.
pub fn back(who: &str, words: &str, cx: &mut App) {
    if act("send_back", who, json!({ "text": words }), cx) {
        answered(who, cx);
    }
    refresh(cx);
}

/// The person's yes to the question with this number, and to no other.
pub fn yes(who: &str, question: u64, cx: &mut App) {
    if act("yes", who, json!({ "question": question }), cx) {
        answered(who, cx);
    }
}

/// The question about the treatment that the built-in AI has open now.
pub fn asked(cx: &App) -> Option<End> {
    let q = agents::app(cx).session.control_view().of(ASSISTANT)?.question.clone().filter(|q| q.gate && q.treatment.is_some())?;
    Some(End::Yes { question: q.id, text: q.text })
}

/// The run ended or waits. The hand-over follows it.
pub fn ended(end: &End, cx: &mut App) {
    let session = agents::app(cx).session.clone();
    let held = session.control_view().of(ASSISTANT).is_some_and(live_job);
    match end {
        End::Paused | End::Failed { .. } if held => _ = session.pause(ASSISTANT),
        End::Stopped if held => _ = act("take_back", ASSISTANT, Value::Null, cx),
        _ => {}
    }
    if let End::Failed { .. } = end
        && !in_sight(cx)
    {
        toast_with(Tone::Bad, format!("{} stopped before the film was done.", ai_state::built_in_first(cx)), "Show why", |_, cx| go_to_steps(cx), cx);
    }
    refresh(cx);
}

/// What is said about a film that waits, with the built-in AI by its shown name.
pub fn waits(cx: &mut App) -> Option<String> {
    if !at_work(cx).is_empty() || app(cx).read(cx).page != Page::Editor || ai_state::made_up(cx) {
        return None;
    }
    let room = room(cx);
    let text = room.read(cx).film_waits()?.text.clone();
    Some(named(&text, &ai_state::built_in_first(cx)))
}

fn named(text: &str, name: &str) -> String {
    text.strip_prefix("The built-in AI").map_or_else(|| text.to_owned(), |rest| format!("{name}{rest}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sentence_names_the_ai_as_the_window_does() {
        assert_eq!(named("The built-in AI was at scene 3 of 6 of this film. Go on?", "Claude"), "Claude was at scene 3 of 6 of this film. Go on?");
        assert_eq!(named("Something else.", "Claude"), "Something else.");
    }
}
