//! A film that the built-in AI makes in stages: treatment, scenes, cut, review. The order of the work, what is sent and
//! where it stops is kept by `vv_tools::director`. Here it runs on a thread and tells the room what happens.

use std::sync::Arc;

use gpui::Context;
use vv_connect::ai::thousands;
use vv_core::control::Asks;
use vv_tools::assistant::{Ending, Event, Limits, Line, Question};
use vv_tools::director::{self, Director, End, Standing, StopAt};

use super::{News, Room, raised};
use crate::agents;
use crate::connections::own;

pub enum Go {
    Start { request: String, asks: Asks, stop: StopAt },
    On(Option<StopAt>),
}

/// The limits of a whole film as those of one job, which is how a question at a limit reads them.
pub fn limits(stop: &StopAt) -> Limits {
    Limits { budget: stop.budget, steps: stop.requests, minutes: (stop.hours * 60.).round() as u32 }
}

pub fn stop_at(l: &Limits) -> StopAt {
    StopAt { hours: l.minutes as f64 / 60., requests: l.steps, budget: l.budget }
}

/// Where the film stands, as a line of the talk.
fn told(e: &director::Event) -> Option<String> {
    match e {
        director::Event::Stage { stage, name } => Some(format!("Stage {stage} of 6: {name}.")),
        director::Event::Scene { name, number, of, .. } => Some(format!("Scene {number} of {of}: {name}.")),
        _ => None,
    }
}

/// "83,160 of 400,000 tokens".
pub fn used(s: &Standing) -> String {
    let about = if s.used.estimated { "about " } else { "" };
    match s.stop.budget.tokens {
        Some(all) => format!("{about}{} of {} tokens", thousands(s.used.tokens()), thousands(all)),
        None => format!("{about}{} tokens", thousands(s.used.tokens())),
    }
}

impl Room {
    /// Reads again where the film of the built-in AI stands.
    pub fn look_at_film(&mut self, cx: &mut Context<Self>) {
        self.standing = director::standing(&agents::app(cx));
        cx.notify();
    }

    /// A film that was begun and can go on when the person says so.
    pub fn film_waits(&self) -> Option<&Standing> {
        self.standing.as_ref().filter(|s| !s.done && !self.shown.running)
    }

    /// Begins a film in stages, or goes on with it. Only an act of the person comes here.
    pub fn make_film(&mut self, go: Go, cx: &mut Context<Self>) -> Result<(), String> {
        self.may_begin(cx)?;
        let Some(entry) = self.entry.clone() else { return Err("Connect a model first, in Settings, Connections.".into()) };
        let mut director = self.director.take().unwrap_or_else(|| Director::open(agents::app(cx), entry.clone()));
        director.set_entry(entry);
        self.film = true;
        (self.with, self.next, self.again) = (None, None, false);
        self.shown.begin(if let Go::Start { request, .. } = &go { Some(request) } else { None });
        self.turn += 1;
        self.fresh += 1;
        self.controls = Arc::default();
        let controls = self.controls.clone();
        let (tx, rx) = futures::channel::mpsc::unbounded();
        std::thread::spawn(move || {
            let on = |e| _ = tx.unbounded_send(News::Film(e));
            let end = match go {
                Go::Start { request, asks, stop } => director.start(&request, asks, stop, &controls, &on),
                Go::On(stop) => director.resume(stop, &controls, &on),
            };
            tx.unbounded_send(News::FilmEnd(end, Box::new(director))).ok();
        });
        self.listen(rx, cx);
        Ok(())
    }

    pub(super) fn hear_film(&mut self, e: director::Event, cx: &mut Context<Self>) {
        if let Some(text) = told(&e) {
            self.shown.hear(Event::Note(text));
            self.look_at_film(cx);
            return;
        }
        match e {
            director::Event::Talk(e) => {
                let spent = matches!(e, Event::Spent { .. });
                self.shown.hear(e);
                if spent {
                    // The next piece is another talk, and its words stand by themselves.
                    self.shown.end_words();
                    self.look_at_film(cx);
                }
            }
            director::Event::Note(text) => self.shown.hear(Event::Note(text)),
            _ => {}
        }
    }

    pub(super) fn film_ended(&mut self, end: End, director: Director, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.left) {
            return self.forget(cx);
        }
        own::job_ended(cx);
        self.director = Some(director);
        // The treatment was changed after the yes, so the next stage did not begin. That is a question and no fault.
        let end = match end {
            End::Failed { .. } => crate::control::film::asked(cx).unwrap_or(end),
            end => end,
        };
        self.shown.end_words();
        (self.shown.running, self.shown.pausing, self.shown.stopping, self.shown.working) = (false, false, false, None);
        self.look_at_film(cx);
        let ending = match &end {
            End::Done(text) => {
                if !text.trim().is_empty() {
                    self.shown.lines.push(Line::Assistant { text: text.clone() });
                }
                Ending::Done(text.clone())
            }
            End::Yes { text, .. } => Ending::Done(text.clone()),
            End::Asks(q) => {
                self.next = self.film_raised(q);
                Ending::Asks(q.clone())
            }
            End::Paused => Ending::Paused,
            End::Stopped => Ending::Stopped,
            End::Failed { text, .. } => Ending::Failed(text.clone()),
        };
        self.shown.end(ending);
        if std::mem::take(&mut self.again) && matches!(end, End::Paused) {
            _ = self.make_film(Go::On(None), cx);
            return;
        }
        // The hand-over reads this room, which is still busy with this change.
        cx.defer(move |cx| crate::control::film::ended(&end, cx));
    }

    fn film_raised(&self, q: &Question) -> Option<Limits> {
        let usual = limits(&StopAt::usual(self.entry.as_ref()?));
        let now = self.standing.as_ref().map_or(usual, |s| limits(&s.stop));
        Some(raised(q, now, usual))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_connect::ai::Budget;

    #[test]
    fn the_limits_of_a_film_go_there_and_back() {
        let s = StopAt { hours: 2.5, requests: 300, budget: Budget { tokens: Some(400_000), money: None } };
        let l = limits(&s);
        assert_eq!((l.minutes, l.steps, l.budget.tokens), (150, 300, Some(400_000)));
        let back = stop_at(&l);
        assert_eq!((back.hours, back.requests, back.budget), (2.5, 300, s.budget));
        let more = raised(&Question::Time { minutes: 150 }, l, l);
        assert_eq!(stop_at(&more).hours, 5.);
    }
}
