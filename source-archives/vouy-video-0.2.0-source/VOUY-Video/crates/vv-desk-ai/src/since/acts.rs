//! What the person can do with a change of an AI, and with a version of the film.

use std::rc::Rc;

use gpui::{App, Context, Entity, SharedString, Window};
use vv_core::Command;
use vv_core::control::Part;

use super::column::{Column, Cursor};
use super::model::{self, Row, some};
use crate::ai_state::{self, Verdict};
use crate::commands::complain;
use crate::control::{self, Terms, live, named};
use crate::state::app;
use crate::ui::{Look, Tone, answer, dialog, toast, toast_with};
use crate::{asks, commands};

/// "14:06" for today, "23 Dec, 14:06" for another day.
pub fn when(seconds: u64) -> String {
    let Ok(t) = jiff::Timestamp::from_second(seconds as i64) else { return String::new() };
    let (t, now) = (t.to_zoned(jiff::tz::TimeZone::system()), jiff::Zoned::now());
    t.strftime(if t.date() == now.date() { "%H:%M" } else { "%-d %b, %H:%M" }).to_string()
}

fn made_up(cx: &mut App) -> bool {
    let so = ai_state::made_up(cx);
    if so {
        toast(Tone::Info, "This is a made-up state to look at. Nothing here changes the film.", cx);
    }
    so
}

/// "Trim, 33 Walkers".
fn words(r: &Row, cx: &App) -> String {
    format!("{}, {}", r.what, r.place(&app(cx).read(cx).project))
}

pub fn keep(c: &mut Column, cx: &mut Context<Column>) {
    let Some(r) = c.row().cloned() else { return };
    if made_up(cx) {
        return;
    }
    if r.verdict == Verdict::Undone {
        return toast(Tone::Info, "It is undone already, so there is nothing to keep.", cx);
    }
    app(cx).read(cx).session.clone().keep_change(r.id);
    c.read(cx);
    c.next(cx);
    c.looked(cx);
}

pub fn undo(me: &Entity<Column>, window: &mut Window, cx: &mut App) {
    let Some(r) = me.read(cx).row().cloned() else { return };
    if made_up(cx) {
        return;
    }
    if r.verdict == Verdict::Undone {
        return toast(Tone::Info, "It is undone already.", cx);
    }
    let session = app(cx).read(cx).session.clone();
    match session.undo_change(r.id) {
        Ok(_) => again(me, cx),
        Err(e) => {
            let (with, mine) = session.goes_with(r.id);
            if with.is_empty() && !mine {
                return complain(named(&e.to_string(), cx), cx);
            }
            offer(me, r, with, mine, window, cx);
        }
    }
}

fn again(me: &Entity<Column>, cx: &mut App) {
    me.update(cx, |c, cx| {
        c.read(cx);
        c.looked(cx);
    });
}

/// Another change stands on this one, or an edit of the person does. Both can go back, or none.
fn offer(me: &Entity<Column>, r: Row, with: Vec<u64>, mine: bool, window: &mut Window, cx: &mut App) {
    let project = app(cx).read(cx).project.clone();
    let session = app(cx).read(cx).session.clone();
    let mut names: Vec<String> = vec![];
    let jobs: Vec<u64> = session.versions().iter().filter_map(|v| v.job).chain(me.read(cx).changes.as_ref().map(|c| c.job)).collect();
    for id in &with {
        let found = jobs.iter().filter_map(|j| model::read(*j, cx)).find_map(|c| c.rows.iter().find(|r| r.id == *id).map(|r| (c.who.clone(), r.clone())));
        if let Some((who, r)) = found {
            names.push(format!("'{}' by {who} in {}", r.what, r.place(&project)));
        }
    }
    let inside = session.goes_inside(r.id).len();
    let label = match with.len() + inside + mine as usize {
        1 => "Undo both".to_string(),
        n => format!("Undo all {}", n + 1),
    };
    let me = me.clone();
    let run = move |_: &mut Window, cx: &mut App| {
        let session = app(cx).read(cx).session.clone();
        match session.undo_together(r.id, mine) {
            Ok(_) => again(&me, cx),
            Err(e) => complain(named(&e.to_string(), cx), cx),
        }
    };
    let cancel = answer("Cancel", Look::Soft, |_, _| {});
    dialog("It cannot go back alone", stands(&names, with.len() + inside, mine), vec![cancel, answer(label, Look::Primary, run)], window, cx);
}

/// What stands on a change: "'Move' by Claude in 12 Reeds came later on the same place."
fn stands(names: &[String], count: usize, mine: bool) -> String {
    const NAMED: usize = 3;
    let mut all: Vec<String> = names.iter().take(NAMED).cloned().collect();
    let more = count.saturating_sub(all.len());
    if more > 0 {
        all.push(if all.is_empty() { some(more, "more change") } else { format!("{more} more") });
    }
    if mine {
        all.push("an edit of yours".into());
    }
    let mut text = model::listed(&all);
    if let Some(c) = text.get(..1) {
        text = format!("{}{}", c.to_uppercase(), &text[1..]);
    }
    format!("{text} came later on the same place. Ctrl Z brings everything back.")
}

pub fn undo_all(c: &mut Column, cx: &mut Context<Column>) {
    let Some(job) = c.changes.as_ref().map(|c| c.job) else { return };
    if made_up(cx) {
        return;
    }
    let session = app(cx).read(cx).session.clone();
    match session.undo_all(job) {
        Ok((done, left)) => {
            c.read(cx);
            c.looked(cx);
            let text = match left {
                0 => format!("{} undone.", some(done, "change")),
                1 => format!("{} undone. One could not go back alone.", some(done, "change")),
                n => format!("{} undone. {n} could not go back alone.", some(done, "change")),
            };
            toast_with(Tone::Good, text, "Bring them back", |_, cx| app(cx).update(cx, |s, cx| s.undo(cx)), cx);
        }
        Err(e) => complain(named(&e.to_string(), cx), cx),
    }
}

/// Opens the field with the change as a chip.
pub fn ask(me: &Entity<Column>, window: &mut Window, cx: &mut App) {
    let Some(r) = me.read(cx).row().cloned() else { return };
    let Some((agent, who, built_in)) = me.read(cx).changes.as_ref().map(|c| (c.agent.clone(), c.who.clone(), c.built_in)) else { return };
    if made_up(cx) {
        return;
    }
    if built_in && !asks::assistant::connected(cx) {
        return toast_with(Tone::Info, "Connect a model first.", "Connections", |window, cx| commands::run("connections.model", window, cx), cx);
    }
    let chip = SharedString::from(words(&r, cx));
    let me = me.clone();
    let hint = SharedString::from(format!("Ask {who} about this change"));
    let send = move |text: String, window: &mut Window, cx: &mut App| {
        let sent = if built_in { to_built_in(&r, &text, cx) } else { as_note(&r, &agent, &text, cx) };
        match sent {
            Ok(()) => {
                app(cx).read(cx).session.clone().ask_about_change(r.id);
                me.update(cx, |c, cx| {
                    c.read(cx);
                    c.next(cx);
                    c.looked(cx);
                    window.focus(&c.focus, cx);
                });
            }
            Err(e) => complain(e, cx),
        }
    };
    asks::palette::about((chip, hint), Rc::new(send), window, cx);
}

/// The words for the AI, which must know what they are about.
fn about(r: &Row, text: &str, cx: &App) -> String {
    let p = &app(cx).read(cx).project;
    let time = p.sequence(r.sequence).zip(r.spans.iter().copied().reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))).map(|(s, (a, b))| format!(", {} to {}", s.settings.rate.timecode(a), s.settings.rate.timecode(b)));
    format!("About your change '{}' ({}{}): {text}", r.what, r.place(p), time.unwrap_or_default())
}

fn to_built_in(r: &Row, text: &str, cx: &mut App) -> Result<(), String> {
    let text = about(r, text, cx);
    if control::at_work(cx).iter().any(|a| a.who == vv_core::control::ASSISTANT) {
        return control::request(&text, false, cx);
    }
    let part = match (r.scene, r.spans.iter().copied().reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))) {
        (Some(scene), _) => Part::Scene { scene },
        (None, Some((start, end))) => Part::Range { start, end },
        (None, None) => Part::Film,
    };
    let asks = live::asks(app(cx).read(cx).session.control_defaults().asks);
    let sequence = (r.sequence != 0).then_some(r.sequence);
    control::begin(Terms { part, sequence, asks, request: text, begin: true, selection: false }, cx)
}

/// An agent of another program reads the notes of the film. It cannot be called.
fn as_note(r: &Row, agent: &str, text: &str, cx: &mut App) -> Result<(), String> {
    let text = about(r, text, cx);
    let a = app(cx);
    let (sequence, frame) = match r.frame().filter(|_| r.sequence != 0) {
        Some(f) => (r.sequence, f),
        None => (a.read(cx).project.active_sequence, 0),
    };
    let pinned = a.update(cx, |s, cx| s.edit(Command::AddNote { sequence, frame, text, by: String::new() }, cx)).is_some();
    if !pinned {
        return Err("The note could not be pinned.".into());
    }
    let at = a.read(cx).project.sequence(sequence).map(|s| s.settings.rate.timecode(frame)).unwrap_or_default();
    let holds = a.read(cx).session.control_view().known.iter().any(|x| x.name == agent && x.connected);
    let reads = if holds { "reads it with its next step" } else { "is not here now. It finds the note when it works on this film again" };
    toast(Tone::Good, format!("Your question stands as a note at {at}. {agent} {reads}."), cx);
    Ok(())
}

pub fn keep_version(c: &mut Column, cx: &mut Context<Column>) {
    match app(cx).read(cx).session.clone().keep_version("") {
        Ok(v) => {
            c.read(cx);
            c.go(Cursor::Version(v.id), cx);
        }
        Err(e) => complain(e, cx),
    }
}

/// The film becomes what it was. What came after stays as a version and as a step that can be undone.
pub fn go_back(c: &mut Column, id: u64, cx: &mut Context<Column>) {
    let session = app(cx).read(cx).session.clone();
    let Some(info) = c.versions.iter().find(|v| v.id == id).cloned() else { return };
    let same = session.differs_from_version(id).is_ok_and(|t| t.is_empty());
    if same {
        return toast(Tone::Info, "The film is the same now.", cx);
    }
    // The store holds a certain number of versions and lets the oldest go, which must not be this one.
    let full = c.versions.len() >= vv_engine::VERSIONS_KEPT && c.versions.last().is_some_and(|v| v.id == id);
    let kept = if full { None } else { session.keep_version("Before going back").ok() };
    match session.restore_version(id) {
        Ok(()) => {
            c.read(cx);
            c.point(Cursor::Version(id), cx);
            let name = when(info.time);
            let more = if kept.is_some() { " The film as it was a moment ago is kept as a version." } else { "" };
            toast_with(Tone::Good, format!("The film is as it was at {name}.{more}"), "Undo", |_, cx| app(cx).update(cx, |s, cx| s.undo(cx)), cx);
        }
        Err(e) => {
            if let Some(v) = kept {
                session.remove_version(v.id).ok();
            }
            c.read(cx);
            complain(named(&e.to_string(), cx), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_names_what_stands_on_the_change() {
        let one = ["'Move' by Claude in 12 Reeds".to_string()];
        assert_eq!(stands(&one, 1, false), "'Move' by Claude in 12 Reeds came later on the same place. Ctrl Z brings everything back.");
        assert!(stands(&one, 1, true).starts_with("'Move' by Claude in 12 Reeds and an edit of yours came later"));
        assert!(stands(&[], 0, true).starts_with("An edit of yours came later"));
        let four: Vec<String> = (1..=4).map(|i| format!("'Trim {i}'")).collect();
        assert!(stands(&four, 4, false).starts_with("'Trim 1', 'Trim 2', 'Trim 3' and 1 more came later"), "{}", stands(&four, 4, false));
        assert!(stands(&[], 2, false).starts_with("2 more changes came later"), "{}", stands(&[], 2, false));
    }
}
