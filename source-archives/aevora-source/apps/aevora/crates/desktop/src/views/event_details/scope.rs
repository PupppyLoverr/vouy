//! Which appearances of a repeating event a change is for.

use super::edit::nearest;
use crate::kit::{Btn, Dialog, Txt, disappear};
use crate::parts::{day_in_text, named};
use crate::shell::{Cmd, Shell};
use core_model::calendar::{Event, Scope, recur};
use core_model::workspace::Stored;
use core_model::{Id, Ref, RefKind};
use eframe::egui;
use jiff::civil::Date;

#[derive(Clone, Debug, PartialEq)]
enum Wanted {
    Edit(Box<Event>),
    Delete,
}

#[derive(Clone, Debug, PartialEq)]
struct Question {
    event: Id,
    key: Date,
    wanted: Wanted,
    /// What the message says once it is done.
    done: String,
    /// Was asked because the person left the inspector.
    left: bool,
}

fn slot() -> egui::Id {
    egui::Id::unique("which appearances")
}

/// The scopes that make sense for a change. A new rule cannot be for one date.
pub fn choices(before: &Event, after: &Event) -> &'static [Scope] {
    if before.repeats == after.repeats {
        &[Scope::This, Scope::Following, Scope::All]
    } else {
        &[Scope::Following, Scope::All]
    }
}

pub fn label(scope: Scope) -> &'static str {
    match scope {
        Scope::This => "This event",
        Scope::Following => "This and following",
        Scope::All => "All events",
    }
}

/// Stores `edited`, the appearance at `key` as the person now wants it. Asks
/// first when the event repeats. `done` is the message that offers the way back.
pub fn change(shell: &mut Shell, id: &Id, key: Date, edited: Event, done: String) {
    let Some(event) = shell.ws.get::<Event>(id) else { return };
    if event.repeats.is_none() {
        if apply(shell, id, key, Scope::All, &edited) {
            shell.offer_undo(done);
        }
        return;
    }
    ask(shell, Question { event: id.clone(), key, wanted: Wanted::Edit(Box::new(edited)), done, left: false });
}

/// The inspector closes with a change to a repeating event that is not saved.
pub fn ask_on_leaving(shell: &mut Shell, id: &Id, key: Date, edited: Event) {
    let done = format!("Saved \"{}\"", named(&edited.title));
    ask(shell, Question { event: id.clone(), key, wanted: Wanted::Edit(Box::new(edited)), done, left: true });
}

/// Deletes an event, or asks which of its appearances when it repeats.
pub fn delete(shell: &mut Shell, id: &Id, key: Option<Date>) {
    let repeats = shell.ws.get::<Event>(id).is_some_and(|e| e.repeats.is_some());
    match key.filter(|_| repeats) {
        Some(key) => {
            let question =
                Question { event: id.clone(), key, wanted: Wanted::Delete, done: String::new(), left: false };
            ask(shell, question);
        }
        None => shell.run(Cmd::Delete(vec![Ref::new(RefKind::Event, id.clone())])),
    }
}

fn ask(shell: &mut Shell, question: Question) {
    settle(shell);
    shell.ctx.data_mut(|d| d.insert_temp(slot(), question));
    shell.ctx.request_repaint();
}

/// Stores an edit as one step. The inspector goes on showing what was edited.
/// Returns false when nothing changed.
pub fn apply(shell: &mut Shell, id: &Id, key: Date, scope: Scope, edited: &Event) -> bool {
    let Some(event) = shell.ws.get::<Event>(id).cloned() else { return false };
    let list = recur::edit_occurrence(&event, key, scope, edited);
    if list == [event] {
        return false;
    }
    if let Some(last) = list.last() {
        let stays = scope == Scope::This && last.repeats.is_some();
        let day = if stays { key } else { nearest(last, edited.when.first_date()) };
        let peeked = shell.peek.as_ref().is_some_and(|p| p.id == *id);
        if peeked && shell.peek_day.is_none_or(|d| d == key) {
            shell.peek = Some(Ref::new(RefKind::Event, last.id.clone()));
            shell.peek_day = Some(day);
        }
    }
    shell.ws.put_all("Change event", list.into_iter().map(Stored::wrap).collect())
}

fn remove(shell: &mut Shell, id: &Id, key: Date, scope: Scope) {
    let Some(event) = shell.ws.get::<Event>(id).cloned() else { return };
    let title = recur::appearance(&event, key).map_or(event.title.clone(), |e| e.title);
    let Some(rest) = recur::remove_occurrence(&event, key, scope) else {
        return shell.run(Cmd::Delete(vec![Ref::new(RefKind::Event, id.clone())]));
    };
    let open = shell.peek.as_ref().is_some_and(|p| p.id == *id);
    if open && shell.peek_day.is_none_or(|day| recur::appearance(&rest, day).is_none()) {
        shell.run(Cmd::CloseInspector);
    }
    shell.ws.put("Delete event", rest);
    let date = day_in_text(key, shell.today);
    let what = if scope == Scope::This { date } else { format!("everything from {date} on") };
    shell.offer_undo(format!("Deleted \"{}\": {what}", named(&title)));
}

fn answer(shell: &mut Shell, question: &Question, scope: Scope) {
    match &question.wanted {
        Wanted::Edit(edited) => {
            let ctx = shell.ctx.clone();
            let edited = super::with_draft(&ctx, &question.event, question.key, edited);
            if apply(shell, &question.event, question.key, scope, &edited) {
                super::forget(&ctx);
                shell.offer_undo(question.done.clone());
            }
        }
        Wanted::Delete => remove(shell, &question.event, question.key, scope),
    }
}

fn take(ctx: &egui::Context) -> Option<Question> {
    ctx.data_mut(|d| {
        let question = d.get_temp::<Question>(slot());
        d.remove::<Question>(slot());
        question
    })
}

/// Answers a question that cannot wait any longer, because the app closes.
/// Typed changes go to as few appearances as they can.
pub fn settle(shell: &mut Shell) {
    let Some(question) = take(&shell.ctx) else { return };
    let Wanted::Edit(edited) = question.wanted else { return };
    let Some(shown) = shell.ws.get::<Event>(&question.event).and_then(|e| recur::appearance(e, question.key)) else {
        return;
    };
    if question.left
        && let Some(scope) = choices(&shown, &edited).first()
    {
        apply(shell, &question.event, question.key, *scope, &edited);
    }
}

/// Shows the question over the window. Returns an edit that goes back to the
/// inspector, when the person closed the sheet that came up on leaving it.
pub fn show(shell: &mut Shell) -> Option<(Id, Date, Event)> {
    let ctx = shell.ctx.clone();
    let question = ctx.data(|d| d.get_temp::<Question>(slot()))?;
    let Some(shown) = shell.ws.get::<Event>(&question.event).and_then(|e| recur::appearance(e, question.key)) else {
        take(&ctx);
        return None;
    };
    let (title, text, scopes) = match &question.wanted {
        Wanted::Edit(edited) => {
            let edited = super::with_draft(&ctx, &question.event, question.key, edited);
            let title = if question.left { "Save the changes" } else { "Change a repeating event" };
            let text = format!("\"{}\" repeats. Choose which events change.", named(&shown.title));
            (title, text, choices(&shown, &edited))
        }
        Wanted::Delete => {
            let text = format!("\"{}\" repeats. Choose which events to delete.", named(&shown.title));
            ("Delete a repeating event", text, &[Scope::This, Scope::Following, Scope::All][..])
        }
    };
    let (mut chosen, mut dropped) = (None, false);
    let open = Dialog::new("which appearances", title).width(340.0).show(&ctx, |ui| {
        Txt::new(text).size(13.5).soft().line(21.0).show(ui);
        ui.add_space(16.0);
        for scope in scopes {
            let button = if question.wanted == Wanted::Delete { Btn::danger } else { Btn::secondary };
            if button(label(*scope)).wide().show(ui).clicked() {
                chosen = Some(*scope);
            }
            ui.add_space(8.0);
        }
        if question.left {
            dropped = Btn::plain("Discard the changes").wide().show(ui).clicked();
        }
    });
    if open && chosen.is_none() && !dropped {
        return None;
    }
    take(&ctx);
    disappear(&ctx, egui::Id::unique(("dialog", egui::util::hash("which appearances"))));
    if let Some(scope) = chosen {
        answer(shell, &question, scope);
    } else if let (false, true, Wanted::Edit(edited)) = (dropped, question.left, question.wanted) {
        return Some((question.event, question.key, *edited));
    }
    None
}
