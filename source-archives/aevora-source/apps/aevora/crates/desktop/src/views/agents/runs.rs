//! What agents did, as one line for each run that opens to its steps.

use super::{changes, named, plain};
use crate::agent::runs::{self, Run, Standing};
use crate::fonts::REGULAR;
use crate::icons;
use crate::kit::{Btn, Row, Txt, clock_text, digits, focus_ring, letter, line, right, section, tag_tint};
use crate::parts;
use crate::route::icon_of;
use crate::shell::{Cmd, Shell};
use crate::theme::theme;
use bridge::activity::Activity;
use core_model::{Ref, time};
use eframe::egui;
use egui::{Align, CursorIcon, Frame, Layout, Margin, Rect, Role, Sense, Stroke, Ui, WidgetInfo, pos2, vec2};
use jiff::Timestamp;
use jiff::civil::Date;
use std::collections::HashSet;
use std::time::Instant;

/// How far the words stand from the edge that lights up.
pub const PAD: f32 = 8.0;
const ROW: f32 = 50.0;
const STEP: f32 = 28.0;
/// How many runs are shown at first, and how many more each time.
const PART: usize = 40;
/// With less room than this the number of steps is left out.
const TIGHT: f32 = 520.0;

/// Which runs are open, and how far the person went back.
#[derive(Default)]
pub struct Runs {
    open: HashSet<(String, Timestamp)>,
    more: usize,
}

impl Runs {
    /// The runs of `agent`, or of all of them.
    pub fn show(&mut self, ui: &mut Ui, shell: &mut Shell, agent: Option<&str>) {
        let all = shell.agents.records.runs();
        let list: Vec<&Run> = all.iter().filter(|run| agent.is_none_or(|name| run.agent == name)).collect();
        if list.is_empty() {
            ui.add_space(14.0);
            return super::quiet(ui, "Nothing yet. What agents read, change or are refused is listed here.");
        }
        let began = Instant::now();
        let shown = PART * (self.more + 1);
        let mut day = None;
        for run in list.iter().take(shown) {
            let date = time::local(run.began()).date();
            if day.replace(date) != Some(date) {
                let head = Frame::new().inner_margin(Margin::symmetric(PAD as i8, 0));
                head.show(ui, |ui| {
                    ui.add_space(20.0);
                    section(ui, &day_name(date, shell.today), |_| {});
                    line(ui);
                });
            }
            self.run(ui, shell, run, agent.is_none(), began);
        }
        if list.len() > shown {
            ui.add_space(12.0);
            if Btn::plain("Show earlier").show(ui).clicked() {
                self.more += 1;
            }
        }
    }

    fn run(&mut self, ui: &mut Ui, shell: &mut Shell, run: &Run, with_name: bool, began: Instant) {
        let t = theme();
        let key = (run.agent.clone(), run.began());
        let open = self.open.contains(&key);
        let steps = if run.entries.len() == 1 { "1 step".into() } else { format!("{} steps", run.entries.len()) };
        let clock = clock_text(time::local(run.began()).time(), shell.config.twelve_hour);
        let what = summary(shell, run);
        let standing = runs::standing(shell, &run.entries, began);
        let label = format!("{} {what}, {steps}, {clock}", run.agent);
        let mut row = Row::new(("run", &key), &label).height(ROW).pad(PAD);
        if !open {
            row = row.ruled(PAD);
        }
        let response = row.show(ui, |ui, over| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let tight = ui.available_width() < TIGHT;
            if with_name {
                let (tile, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                letter(ui, tile.center(), 22.0, &run.agent, tag_tint(&run.agent));
                ui.add_space(10.0);
            }
            right(ui, |ui| {
                let slot = |ui: &mut Ui, width: f32, add: &mut dyn FnMut(&mut Ui)| {
                    let layout = Layout::right_to_left(Align::Center);
                    ui.allocate_ui_with_layout(vec2(width, ROW), layout, |ui| {
                        ui.set_min_width(width);
                        add(ui);
                    });
                };
                slot(ui, 54.0, &mut |ui| undo(ui, shell, &standing, &format!("Undo: {} {what}", run.agent)));
                ui.add_space(10.0);
                slot(ui, if shell.config.twelve_hour { 62.0 } else { 40.0 }, &mut |ui| {
                    digits(&clock, 12.0, REGULAR).faint().show(ui);
                });
                ui.add_space(10.0);
                let icon = if open { "chevron-down" } else { "chevron-right" };
                let ink = if over { t.text } else { t.muted };
                let count = if tight { String::new() } else { steps.clone() };
                slot(ui, if tight { 17.0 } else { 68.0 }, &mut |ui| {
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let (rect, _) = ui.allocate_exact_size(vec2(17.0, 17.0), Sense::hover());
                        icons::paint(ui.painter(), icon, rect.center() - vec2(2.0, 0.0), 13.0, ink, false);
                        digits(&count, 12.0, REGULAR).muted().show(ui);
                    });
                });
                ui.add_space(12.0);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    if with_name {
                        ui.scope(|ui| {
                            ui.set_max_width(ui.available_width() * 0.5);
                            Txt::new(run.agent.as_str()).medium().one_line().show(ui);
                        });
                        ui.add_space(8.0);
                    }
                    let words = if with_name { what.clone() } else { sentence(&what) };
                    let words = Txt::new(words).one_line();
                    if with_name { words.soft() } else { words }.show(ui);
                });
            });
        });
        if response.clicked() && !self.open.remove(&key) {
            self.open.insert(key);
        }
        if open {
            ui.add_space(4.0);
            for (at, entry) in run.entries.iter().enumerate() {
                step(ui, shell, entry, at + 1 == run.entries.len(), run.entries.len() > 1, began);
            }
            ui.add_space(8.0);
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            ui.painter().hline(rect.shrink2(vec2(PAD, 0.0)).x_range(), rect.center().y, Stroke::new(1.0, t.line));
        }
    }
}

fn undo(ui: &mut Ui, shell: &mut Shell, standing: &Standing, label: &str) {
    if standing.open {
        if named(Btn::secondary("Undo").small().show(ui), label).clicked() {
            shell.run(Cmd::TakeBackAgent(standing.steps.clone()));
        }
    } else if standing.undone {
        Txt::new("Undone").size(12.0).faint().one_line().show(ui);
    }
}

/// One step of an open run: what was done, to what, and when. A step that can
/// be taken back alone offers that under the pointer.
fn step(ui: &mut Ui, shell: &mut Shell, entry: &Activity, last: bool, alone: bool, began: Instant) {
    let t = theme();
    let things = runs::things(shell, entry);
    let (verb, first) = told(shell, entry, &things);
    let clock = clock_text(time::local(entry.at).time(), shell.config.twelve_hour);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), STEP), Sense::hover());
    let name = first.as_ref().map(|(_, title)| format!(" {title}")).unwrap_or_default();
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("{verb}{name}, {clock}")));
    let dot = pos2(rect.min.x + PAD + 11.0, rect.center().y);
    if !last {
        let ends = dot.y + 6.0..=dot.y + STEP - 6.0;
        ui.painter().vline(dot.x, ends, Stroke::new(1.0, t.line_strong));
    }
    ui.painter().circle_filled(dot, 3.5, if entry.ok { t.toggle_off } else { t.danger });
    let inner = Rect::from_min_max(pos2(dot.x + 21.0, rect.min.y), pos2(rect.max.x - PAD, rect.max.y));
    let layout = Layout::right_to_left(Align::Center);
    let mut line = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
    line.spacing_mut().item_spacing.x = 0.0;
    digits(&clock, 12.0, REGULAR).faint().show(&mut line);
    line.add_space(12.0);
    if alone && entry.ok {
        let standing = runs::standing(shell, std::slice::from_ref(entry), began);
        single_undo(&mut line, shell, &standing, rect, &format!("Undo: {}", plain(&entry.summary)));
    }
    line.with_layout(Layout::left_to_right(Align::Center), |ui| {
        let words = Txt::new(&verb).one_line();
        if entry.ok { words.soft() } else { words }.show(ui);
        let Some((target, title)) = first else { return };
        ui.add_space(10.0);
        thing(ui, shell, &target, &title);
        if things.len() > 1 {
            ui.add_space(6.0);
            Txt::new(format!("and {} more", things.len() - 1)).muted().one_line().show(ui);
        }
    });
}

fn single_undo(ui: &mut Ui, shell: &mut Shell, standing: &Standing, row: Rect, label: &str) {
    if !standing.open {
        if standing.undone {
            Txt::new("Undone").size(12.0).faint().one_line().show(ui);
            ui.add_space(12.0);
        }
        return;
    }
    let galley = Txt::new("Undo").size(12.0).medium().galley(ui, 80.0);
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    if ui.rect_contains_pointer(row) || response.has_focus() {
        let ink = if response.hovered() { theme().text } else { theme().muted };
        ui.painter().galley_with_override_text_color(rect.min, galley, ink);
    }
    focus_ring(ui, &response, rect.expand2(vec2(5.0, 2.0)), 5);
    ui.add_space(12.0);
    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        shell.run(Cmd::TakeBackAgent(standing.steps.clone()));
    }
}

/// The icon and the name of something, which open it.
fn thing(ui: &mut Ui, shell: &mut Shell, target: &Ref, title: &str) {
    let t = theme();
    let (sign, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
    icons::paint(ui.painter(), icon_of(target.kind), sign.center(), 15.0, t.muted, false);
    ui.add_space(6.0);
    let galley = Txt::new(title).medium().one_line().galley(ui, ui.available_width());
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Link, true, title));
    if response.hovered() {
        ui.painter().hline(rect.x_range(), rect.max.y - 1.5, Stroke::new(1.0, t.line_strong));
    }
    ui.painter().galley(rect.min, galley, t.text);
    focus_ring(ui, &response, rect.expand2(vec2(4.0, 1.0)), 5);
    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        shell.run(Cmd::Open(target.clone()));
    }
}

/// The words for a step, and the first thing that is still there.
fn told(shell: &Shell, entry: &Activity, things: &[Ref]) -> (String, Option<(Ref, String)>) {
    let title = |r: &Ref| Some((r.clone(), parts::named(&shell.name_of(r)?).to_string()));
    let first = things.iter().find_map(title);
    let whole = plain(&entry.summary);
    let short = match entry.summary.as_str() {
        _ if !entry.ok || first.is_none() => None,
        _ if entry.tool == "create_canvas" => Some("Created"),
        "Read the canvas" => Some("Read"),
        "Added 1 item" if things.len() == 1 => Some("Added"),
        "Changed 1 item" if things.len() == 1 => Some("Changed"),
        _ => None,
    };
    (short.map_or(whole, String::from), first)
}

/// What a run was about, to be read after the name of the agent.
fn summary(shell: &Shell, run: &Run) -> String {
    let done: Vec<&Activity> = run.entries.iter().filter(|e| e.ok && changes(&e.tool)).collect();
    let failed = run.entries.iter().filter(|e| !e.ok).count();
    let read: Vec<&Activity> = run.entries.iter().filter(|e| e.ok).collect();
    let text = match (done.as_slice(), read.as_slice()) {
        ([one], _) | ([], [one]) => about_one(shell, one),
        ([], []) => match run.entries.as_slice() {
            [one] => return format!("tried, and it did not work. {}", plain(&one.summary)),
            _ => return format!("tried {failed} times, and nothing worked"),
        },
        ([], list) => match names(shell, list) {
            None => "looked around".into(),
            Some(names) => format!("read {names}"),
        },
        (list, _) => match names(shell, list) {
            None => format!("made {} changes", list.len()),
            Some(names) if list.iter().all(|e| e.summary.starts_with("Added") && e.canvas.is_none()) => {
                format!("added {names}")
            }
            Some(names) => format!("changed {names}"),
        },
    };
    match failed {
        0 => text,
        1 => format!("{text}, 1 step did not work"),
        n => format!("{text}, {n} steps did not work"),
    }
}

fn about_one(shell: &Shell, entry: &Activity) -> String {
    let things = runs::things(shell, entry);
    let (verb, first) = told(shell, entry, &things);
    let mut chars = verb.chars();
    let verb: String = chars.next().map(|c| c.to_lowercase().chain(chars).collect()).unwrap_or_default();
    match first {
        None => verb,
        Some((_, title)) if !verb.contains(' ') => format!("{verb} {title}"),
        Some((_, title)) if entry.canvas.is_some() => format!("{verb} in {title}"),
        Some(_) => verb,
    }
}

/// "Print notes and Studio wall", without anything twice.
fn names(shell: &Shell, entries: &[&Activity]) -> Option<String> {
    let mut seen: Vec<Ref> = Vec::new();
    for thing in entries.iter().flat_map(|e| runs::things(shell, e)) {
        if !seen.contains(&thing) {
            seen.push(thing);
        }
    }
    let titles: Vec<String> = seen.iter().filter_map(|r| shell.name_of(r)).collect();
    let titles: Vec<&str> = titles.iter().map(|t| parts::named(t)).collect();
    Some(match titles.as_slice() {
        [] => return None,
        [one] => (*one).into(),
        [one, two] => format!("{one} and {two}"),
        [one, two, rest @ ..] => format!("{one}, {two} and {} more", rest.len()),
    })
}

fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

fn day_name(day: Date, today: Date) -> String {
    match today.since(day).map_or(i32::MAX, |s| s.get_days()) {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        2..=6 => day.strftime("%A").to_string(),
        _ if day.year() == today.year() => day.strftime("%-d %B").to_string(),
        _ => day.strftime("%-d %B %Y").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn days_have_names_near_today() {
        let today = date(2026, 12, 24);
        for (day, name) in [
            (date(2026, 12, 24), "Today"),
            (date(2026, 12, 23), "Yesterday"),
            (date(2026, 12, 21), "Monday"),
            (date(2026, 12, 17), "17 December"),
            (date(2025, 12, 30), "30 December 2025"),
        ] {
            assert_eq!(day_name(day, today), name);
        }
    }
}
