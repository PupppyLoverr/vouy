use super::{flag, named};
use crate::icons;
use crate::kit::{Txt, tag_tint};
use crate::shell::Shell;
use crate::theme::{Marked, theme};
use core_model::tasks::{Part, PartKind, Priority, QuickTask, Task, parse_quick};
use core_model::time;
use eframe::egui;
use egui::{CornerRadius, Rect, Role, Sense, Ui, WidgetInfo, pos2, vec2};
use jiff::civil::Date;
use std::ops::Range;

/// The words of a typed task that were read as something, with the mark that
/// lies behind them. For `Field::marks`. A project that is meant has its color.
pub fn quick_marks(shell: &Shell, text: &str) -> Vec<(Range<usize>, Marked)> {
    marks_of(shell, &read(text, shell.today), text)
}

/// The same for the line of an event, which keeps less of it.
pub fn event_marks(shell: &Shell, text: &str) -> Vec<(Range<usize>, Marked)> {
    marks_of(shell, &crate::capture::quick_event(shell, text), text)
}

pub fn marks_of(shell: &Shell, quick: &QuickTask, text: &str) -> Vec<(Range<usize>, Marked)> {
    let mut marks = marks(quick, text);
    let project = quick.project.as_ref().and_then(|name| crate::capture::find_project(shell, name));
    if let Some(project) = shell.ws.project(project.as_ref()) {
        let look = theme().tint(project.color);
        for (_, mark) in marks.iter_mut().filter(|(range, _)| text[range.clone()].starts_with('@')) {
            *mark = (look.paper, look.text);
        }
    }
    marks
}

fn read(text: &str, today: Date) -> QuickTask {
    parse_quick(text, today.to_datetime(time::local_now().time()))
}

fn marks(quick: &QuickTask, text: &str) -> Vec<(Range<usize>, Marked)> {
    let t = theme();
    let look = |part: &Part| match part.kind {
        PartKind::Tag => t.sticky(tag_tint(text[part.range.clone()].trim_start_matches('#'))),
        PartKind::Project => (t.hover, t.text),
        PartKind::Priority => t.priority_mark(),
        _ => t.date_mark(),
    };
    let inside = quick.parts.iter().filter(|part| part.range.end <= text.len());
    inside.map(|part| (part.range.clone(), look(part))).collect()
}

const CHIP: f32 = 24.0;

/// What a typed task will become, as small signs in one line: its day, its
/// priority, its project and its tags. `words` says it to a screen reader.
pub fn reading(ui: &mut Ui, shell: &Shell, task: &Task, words: &str) {
    let t = theme();
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), CHIP), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, words));
    let mut x = rect.min.x;
    let mut chip = |label: &str, (fill, ink): Marked, sign: &dyn Fn(&Ui, Rect)| {
        let galley = Txt::new(label).size(12.5).line(18.0).one_line().galley(ui, 180.0);
        let width = galley.size().x + 38.0;
        if x + width > rect.max.x && x > rect.min.x {
            return;
        }
        let shape = Rect::from_min_size(pos2(x, rect.min.y), vec2(width, CHIP));
        ui.painter().rect_filled(shape, CornerRadius::same(5), fill);
        sign(ui, Rect::from_center_size(pos2(x + 16.0, rect.center().y), vec2(16.0, 16.0)));
        ui.painter().galley(pos2(x + 28.0, rect.center().y - galley.size().y / 2.0), galley, ink);
        x += width + 6.0;
    };
    let quiet = (t.hover, t.text);
    let icon = |name: &'static str, ink| {
        move |ui: &Ui, at: Rect| icons::paint(ui.painter(), name, at.center(), 14.0, ink, false)
    };
    let project = shell.ws.project(task.project.as_ref());
    if let Some(day) = task.day() {
        let mark = t.date_mark();
        chip(&time::friendly_date(day, shell.today), mark, &icon("today", mark.1));
    } else if project.is_none() {
        chip("Inbox", quiet, &icon("inbox", t.muted));
    }
    if task.priority != Priority::None {
        let mark = if task.priority == Priority::High { t.priority_mark() } else { quiet };
        chip(task.priority.label(), mark, &|ui, at| flag(ui.painter(), at.center(), task.priority, 14.0));
    }
    if let Some(project) = project {
        let share = super::project_share(shell, &project.id);
        let look = t.tint(project.color);
        chip(named(&project.name), (look.paper, look.text), &|ui, at| {
            crate::kit::progress_ring(ui.painter(), at.center(), 13.0, look.solid, share.unwrap_or(0.0))
        });
    }
    for tag in &task.tags {
        let mark = t.sticky(tag_tint(tag));
        chip(tag, mark, &icon("tag", mark.1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_that_were_read_get_a_mark() {
        let text = "Pay  rent next friday !high #home @garden friday !loud #";
        let today = jiff::civil::date(2026, 4, 16);
        let found = marks(&read(text, today), text);
        let found: Vec<&str> = found.iter().map(|(range, _)| &text[range.clone()]).collect();
        assert_eq!(found, ["next friday", "!high", "#home", "@garden"]);
        assert!(marks(&read("", today), "").is_empty());
    }
}
