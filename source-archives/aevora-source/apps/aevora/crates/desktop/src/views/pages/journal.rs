//! A page for every day. It is made at the first letter, never by looking.

use super::common::{reference, shown_title};
use super::page::{Dress, PageView};
use crate::icons;
use crate::kit::{
    IconBtn, SmallMonth, Stepped, Txt, checkbox, focus_ring, length_text, menu, popover, right, row_ring, stepper,
    touch,
};
use crate::parts::{agenda, hours_in_words, named, open_event, project_name, toggle_done};
use crate::route::{Place, Route, icon_of};
use crate::shell::{Cmd, Shell};
use crate::theme::theme;
use crate::views::{View, path};
use core_model::calendar::Occurrence;
use core_model::pages::Shelf;
use core_model::projects::Tint;
use core_model::tasks::Task;
use core_model::{Id, Ref, RefKind, time};
use eframe::egui;
use egui::{Align, CornerRadius, Layout, Rect, Response, Role, Sense, Ui, WidgetInfo, pos2, vec2};
use jiff::civil::Date;
use std::collections::BTreeSet;

#[derive(Default)]
pub struct JournalView {
    page: PageView,
    facts: Facts,
    /// The parts under the text that are folded the other way than at first.
    turned: [bool; 3],
    /// The buttons for the day before and after keep the keyboard.
    stepped: bool,
}

/// What happened on a day, kept until something changes.
#[derive(Default)]
struct Facts {
    of: Option<(Date, u64)>,
    done: Vec<Id>,
    events: Vec<Occurrence>,
    changed: Vec<Ref>,
    written: BTreeSet<Date>,
}

const PARTS: [&str; 3] = ["Done on this day", "Events", "Pages changed"];

impl Facts {
    fn refresh(&mut self, shell: &Shell, day: Date) {
        let now = (day, shell.ws.generation());
        if self.of == Some(now) {
            return;
        }
        self.of = Some(now);
        let is_on = |at: jiff::Timestamp| time::local(at).date() == day;
        let mut done: Vec<&Task> = shell.ws.tasks.items().iter().filter(|t| t.done.is_some_and(is_on)).collect();
        done.sort_by_key(|task| task.done);
        self.done = done.into_iter().map(|task| task.id.clone()).collect();
        self.events = agenda(shell, day, day);
        let mut changed: Vec<_> =
            shell.ws.pages.iter().filter(|page| page.journal.is_none() && is_on(page.updated)).collect();
        changed.sort_by_key(|page| std::cmp::Reverse(page.updated));
        self.changed = changed.into_iter().map(reference).collect();
        self.written = shell.ws.pages.journal_days();
    }
}

fn day_of(shell: &Shell) -> Option<Date> {
    match shell.route {
        Route::Journal(day) => Some(day.unwrap_or(shell.today)),
        _ => None,
    }
}

fn go(shell: &mut Shell, day: Date) {
    let day = (day != shell.today).then_some(day);
    shell.run(Cmd::Go(Route::Journal(day)));
}

impl View for JournalView {
    fn bar(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let Some(day) = day_of(shell) else { return };
        self.facts.refresh(shell, day);
        right(ui, |ui| {
            let more = IconBtn::new("more", "More").show(ui);
            menu(&more, 210.0, |ui| self.page.more_of_day(ui, shell));
            let month = IconBtn::new("calendar", "Choose a day").show(ui);
            let mut chosen = None;
            popover(&month, 244.0, |ui| {
                let written = &self.facts.written;
                let events = |day: Date| match written.contains(&day) {
                    true => (vec![Tint::Neutral], 1),
                    false => (Vec::new(), 0),
                };
                let small = SmallMonth { choice: shell.dates(false), selected: Some(day), events: &events };
                chosen = small.show(ui, ui.scope_id().with("journal month"));
                if chosen.is_some() {
                    ui.close();
                }
            });
            if let Some(day) = chosen {
                go(shell, day);
            }
            let step = stepper(ui, "Today", ["The day before", "The day after"]);
            self.stepped |= match step {
                Some(Stepped::Back) => time::add_days(day, -1) == shell.today,
                Some(Stepped::On) => time::add_days(day, 1) == shell.today,
                _ => false,
            };
            match step {
                Some(Stepped::Back) => go(shell, time::add_days(day, -1)),
                Some(Stepped::Middle) => go(shell, shell.today),
                Some(Stepped::On) => go(shell, time::add_days(day, 1)),
                None => {}
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                if path(ui, &["Notes", "Journal"]).is_some() {
                    shell.run(Cmd::Go(Route::Shelf(Shelf::Notes, Place::All)));
                }
            });
        });
    }

    fn show(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let Some(day) = day_of(shell) else { return };
        self.facts.refresh(shell, day);
        self.page.open_day(ui, shell, day);
        if std::mem::take(&mut shell.write) && !std::mem::take(&mut self.stepped) {
            self.page.write_at_end(ui);
        }
        let (facts, turned) = (&self.facts, &mut self.turned);
        let mut head = |ui: &mut Ui, shell: &mut Shell| {
            ui.add_space(14.0);
            week(ui, shell, day, &facts.written);
            ui.add_space(30.0);
            title(ui, day, shell.today);
            ui.add_space(10.0);
        };
        let mut foot = |ui: &mut Ui, shell: &mut Shell| under(ui, shell, day, facts, turned);
        let hint = match day {
            day if day == shell.today => "What was today like?",
            day if day < shell.today => "What was this day like?",
            _ => "What is this day for?",
        };
        self.page.sheet(ui, shell, Dress { head: Some(&mut head), foot: Some(&mut foot), hint: Some(hint) });
    }

    fn undo(&mut self, shell: &mut Shell, redo: bool) -> bool {
        self.page.undo(shell, redo)
    }

    fn store(&mut self, shell: &mut Shell) {
        self.page.store(shell);
    }

    fn leave(&mut self, shell: &mut Shell) {
        self.page.leave(shell);
    }
}

/// The seven days around the one that is open.
fn week(ui: &mut Ui, shell: &mut Shell, day: Date, written: &BTreeSet<Date>) {
    let t = theme();
    let first = time::week_start(day, shell.dates(false).first);
    let (_, strip) = ui.allocate_space(vec2(ui.available_width(), 44.0));
    // The number of the first day stands over the first letter of the text.
    let left = strip.min.x - 13.0;
    let pitch = ((strip.width() - 18.0) / 6.0).min(70.0).floor();
    for i in 0..7 {
        let one = time::add_days(first, i);
        let rect = Rect::from_min_size(pos2(left + i as f32 * pitch, strip.min.y), vec2(44.0, 44.0));
        let response = ui.interact(rect, ui.scope_id().with(("day", i)), Sense::click());
        let (on, today) = (one == day, one == shell.today);
        let has = written.contains(&one);
        let spoken = format!("{}{}", one.strftime("%A, %-d %B"), if has { ", written" } else { "" });
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, on, &spoken));
        let fill = if on { t.selected } else { touch(&response) };
        ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
        let ink = if one > shell.today && !on { t.faint } else { t.text };
        let letter: String = one.strftime("%a").to_string().chars().take(1).collect();
        let letter = Txt::tick(letter).galley(ui, 40.0);
        let x = rect.center().x;
        ui.painter().galley(
            pos2(x - letter.size().x / 2.0, rect.min.y + 12.0 - letter.size().y / 2.0),
            letter,
            t.muted,
        );
        let ink = if today { t.on_accent } else { ink };
        let number = Txt::control(one.day().to_string()).color(ink).galley(ui, 40.0);
        let center = pos2(x, rect.min.y + 29.0);
        if today {
            let place = Rect::from_center_size(center, vec2(22.0, 20.0));
            ui.painter().rect_filled(place, CornerRadius::same(5), t.accent);
        }
        ui.painter().galley(center - number.size() / 2.0, number, ink);
        if has {
            ui.painter().circle_filled(pos2(x, rect.max.y - 2.5), 1.5, if on { t.text } else { t.muted });
        }
        focus_ring(ui, &response, rect, 8);
        if response.clicked() && !on {
            go(shell, one);
        }
    }
}

fn title(ui: &mut Ui, day: Date, today: Date) {
    let t = theme();
    let narrow = ui.available_width() < 560.0;
    let name = Txt::title(day.strftime("%A").to_string()).narrow(narrow);
    let date = day.strftime(if day.year() == today.year() { "%-d %B" } else { "%-d %B %Y" }).to_string();
    let date = Txt::new(date).size(if narrow { 17.0 } else { 20.0 }).line(28.0);
    let (up, down) = (name.baseline(ui), date.baseline(ui));
    let (name, date) = (name.galley(ui, ui.available_width()), date.faint().galley(ui, 300.0));
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), name.size().y), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Heading, true, format!("{} {}", name.text(), date.text())));
    let x = rect.min.x + name.size().x + 12.0;
    ui.painter().galley(rect.min, name, t.text);
    ui.painter().galley(pos2(x, rect.min.y + up - down), date, t.faint);
}

/// What happened on the day, under what was written.
fn under(ui: &mut Ui, shell: &mut Shell, day: Date, facts: &Facts, turned: &mut [bool; 3]) {
    let counts = [facts.done.len(), facts.events.len(), facts.changed.len()];
    if counts == [0; 3] {
        return ui.add_space(40.0);
    }
    let t = theme();
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(line, 0, t.line);
    ui.add_space(13.0);
    for (i, count) in counts.into_iter().enumerate().filter(|(_, count)| *count > 0) {
        let open = (i == 0) != turned[i];
        if fold(ui, PARTS[i], count, open) {
            turned[i] = !turned[i];
        }
        if !open {
            continue;
        }
        match i {
            0 => {
                let long = |id: &Id| shell.ws.tasks.get(id).is_some_and(|task| task.minutes().is_some());
                let room = if facts.done.iter().any(long) { 70.0 } else { 0.0 };
                facts.done.iter().for_each(|id| done_row(ui, shell, id, room));
            }
            1 => facts.events.iter().for_each(|event| event_row(ui, shell, event, day)),
            _ => facts.changed.iter().for_each(|target| page_row(ui, shell, target)),
        }
        ui.add_space(4.0);
    }
    ui.add_space(48.0);
}

fn fold(ui: &mut Ui, name: &str, count: usize, open: bool) -> bool {
    let t = theme();
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 34.0));
    let place = rect.shrink2(vec2(0.0, 2.0)).expand2(vec2(6.0, 0.0));
    let response = ui.interact(place, ui.scope_id().with(("part", name)), Sense::click());
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::Button, true, format!("{name}, {count}"));
        info.selected = Some(open);
        info
    });
    ui.painter().rect_filled(place, CornerRadius::same(6), touch(&response));
    let y = rect.center().y;
    let icon = if open { "chevron-down" } else { "chevron-right" };
    icons::paint(ui.painter(), icon, pos2(rect.min.x + 6.0, y), 12.0, t.muted, false);
    let word = if open { Txt::section(name).size(13.0) } else { Txt::new(name).size(13.0).muted() };
    let width = word.one_line().paint_in(ui, rect.with_min_x(rect.min.x + 20.0));
    Txt::detail(count.to_string()).paint_in(ui, rect.with_min_x(rect.min.x + 27.0 + width));
    focus_ring(ui, &response, place, 6);
    response.clicked()
}

fn line(ui: &mut Ui, id: impl std::hash::Hash, spoken: &str) -> (Rect, Response) {
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 32.0));
    let place = Rect::from_min_max(pos2(rect.min.x + 12.0, rect.min.y), pos2(rect.max.x + 8.0, rect.max.y));
    let response = ui.interact(place, ui.scope_id().with(("of the day", egui::util::hash(id))), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::ListItem, true, spoken));
    ui.painter().rect_filled(place, CornerRadius::same(7), touch(&response));
    row_ring(ui, &response, place, 7);
    (rect.with_min_x(rect.min.x + 20.0), response)
}

/// The project and a short fact at the right end of a row. `room` is that of
/// the fact.
fn at_right(ui: &Ui, shell: &Shell, project: Option<&Id>, fact: &str, rect: Rect, room: f32) -> f32 {
    let fact = Txt::detail(fact).muted().galley(ui, 120.0);
    let x = rect.max.x - fact.size().x;
    ui.painter().galley(pos2(x, rect.center().y - fact.size().y / 2.0), fact, theme().muted);
    let Some(project) = shell.ws.project(project).filter(|_| rect.width() > 420.0) else { return x - 12.0 };
    let left = rect.max.x - room - 102.0;
    let color = theme().tint(project.color).solid;
    project_name(ui, rect.with_min_x(left).with_max_x(rect.max.x - room), named(&project.name), color);
    left - 12.0
}

fn done_row(ui: &mut Ui, shell: &mut Shell, id: &Id, room: f32) {
    let Some(task) = shell.ws.get::<Task>(id).cloned() else { return };
    let title = named(&task.title);
    let (rect, response) = line(ui, ("done", id), title);
    let place = Rect::from_center_size(pos2(rect.min.x + 8.5, rect.center().y), vec2(21.0, 21.0));
    let mut inside = ui.new_child(egui::UiBuilder::new().id_salt(("box", id)).max_rect(place));
    if checkbox(&mut inside, true, &format!("Done: {title}"), theme().accent).clicked() {
        toggle_done(shell, id);
    }
    let length = task.minutes().map(length_text).unwrap_or_default();
    let right = at_right(ui, shell, task.project.as_ref(), &length, rect, room);
    let name = Txt::new(title).size(13.0).line(20.0).one_line().muted().strike(true);
    name.paint_in(ui, rect.with_min_x(rect.min.x + 27.0).with_max_x(right));
    if response.clicked() {
        shell.open(&Ref::new(RefKind::Task, id.clone()));
    }
}

fn event_row(ui: &mut Ui, shell: &mut Shell, event: &Occurrence, day: Date) {
    let title = named(&event.title);
    let hours = hours_in_words(event, day, shell.config.twelve_hour);
    let (rect, response) = line(ui, ("event", &event.event, event.key), &format!("{title}, {hours}"));
    let bar = Rect::from_center_size(pos2(rect.min.x + 8.5, rect.center().y), vec2(3.0, 16.0));
    ui.painter().rect_filled(bar, 1, theme().tint(event.color).solid);
    let right = at_right(ui, shell, None, &hours, rect, 0.0);
    let name = Txt::new(title).size(13.0).line(20.0).one_line();
    name.paint_in(ui, rect.with_min_x(rect.min.x + 27.0).with_max_x(right));
    if response.clicked() {
        open_event(shell, event);
    }
}

fn page_row(ui: &mut Ui, shell: &mut Shell, target: &Ref) {
    let Some(page) = shell.ws.pages.get(&target.id).cloned() else { return };
    let title = shown_title(shell, &page);
    let (rect, response) = line(ui, ("page", &target.id), &title);
    let t = theme();
    let (own, tint) = page.icon().unwrap_or(("", None));
    let icon = if crate::kit::ICONS.contains(&own) { own } else { icon_of(target.kind) };
    let ink = tint.map_or(t.muted, |tint| t.tint(tint).solid);
    icons::paint(ui.painter(), icon, pos2(rect.min.x + 8.5, rect.center().y), 16.0, ink, false);
    let clock = crate::kit::clock_text(time::local(page.updated).time(), shell.config.twelve_hour);
    let right = at_right(ui, shell, page.project.as_ref(), &clock, rect, 60.0);
    let name = Txt::new(title.as_str()).size(13.0).line(20.0).one_line();
    name.paint_in(ui, rect.with_min_x(rect.min.x + 27.0).with_max_x(right));
    if response.clicked() {
        shell.open(target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::testing;
    use core_model::config::Config;
    use egui::{Event, Key, Modifiers};
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    fn app(name: &str) -> Harness<'static, App> {
        let mut h = testing::app_with(name, [1240.0, 800.0], Config::default(), |ws| {
            let mut task = Task::new("Pay the paper");
            task.done = Some(time::now());
            ws.put("Add task", task);
            ws.pages.create(Shelf::Notes, "", "Paper prices", "");
        });
        h.state_mut().shell.run(Cmd::Go(Route::Journal(None)));
        h.run_ok();
        h
    }

    fn click(h: &mut Harness<'static, App>, label: &str) {
        let nodes = h.query_all_by_label(label);
        nodes.max_by(|a, b| a.rect().min.x.total_cmp(&b.rect().min.x)).expect(label).click();
        h.run_ok();
    }

    fn files(h: &Harness<'static, App>) -> usize {
        std::fs::read_dir(h.state().shell.ws.root().join("notes/Journal")).map_or(0, Iterator::count)
    }

    #[test]
    fn a_day_gets_its_page_at_the_first_letter() {
        let mut h = app("journal-first");
        let today = h.state().shell.today;
        click(&mut h, "The day before");
        let day = time::add_days(today, -1);
        assert_eq!(h.state().shell.route, Route::Journal(Some(day)));
        h.get_by_label("Text of the page").click();
        h.run_ok();
        h.state_mut().shell.ws.save_and_wait().unwrap();
        assert!(h.state().shell.ws.pages.journal(day).is_none() && files(&h) == 0, "looking makes nothing");
        for letter in ["R", "a", "i", "n"] {
            h.event(Event::Text(letter.into()));
            h.run_ok();
        }
        let id = h.state().shell.ws.pages.journal(day).expect("it is made").id.clone();
        let text = |h: &mut Harness<'static, App>| h.state_mut().shell.ws.pages.body(&id).unwrap().to_string();
        assert_eq!(text(&mut h), "Rain");
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run_ok();
        assert_eq!(text(&mut h), "", "undo goes back over the making of the page");
        h.event(Event::Text("Sun".into()));
        h.run_ok();
        h.state_mut().shell.ws.save_and_wait().unwrap();
        assert_eq!(files(&h), 1);
        click(&mut h, "Today");
        assert_eq!(h.state().shell.route, Route::Journal(None));
        assert!(h.state().shell.ws.pages.journal(today).is_none());
        click(&mut h, "The day before");
        assert_eq!(h.get_by_label("Text of the page").value().as_deref(), Some("Sun"));
    }

    #[test]
    fn the_journal_of_today_opens_with_the_caret_in_it() {
        let mut h = app("journal-caret");
        let today = h.state().shell.today;
        for (from, text) in [(Route::Home(None), "Sun"), (Route::Journal(None), " Rain")] {
            h.state_mut().shell.run(Cmd::Go(from));
            h.run_ok();
            h.key_press_modifiers(Modifiers::COMMAND, Key::J);
            h.run_ok();
            h.event(Event::Text(text.into()));
            h.run_ok();
        }
        let id = h.state().shell.ws.pages.journal(today).expect("it is written").id.clone();
        assert_eq!(h.state_mut().shell.ws.pages.body(&id).as_deref(), Some("Sun Rain"));
        click(&mut h, "The day before");
        h.get_by_label("The day after").focus();
        h.run_ok();
        h.key_press(Key::Enter);
        h.run_ok();
        assert_eq!(h.state().shell.route, Route::Journal(None));
        assert!(!h.get_by_label("Text of the page").is_focused(), "the button keeps the keyboard");
    }

    #[test]
    fn a_day_has_one_name_and_opens_in_the_journal() {
        let mut h = app("journal-one-name");
        let today = h.state().shell.today;
        let day = time::add_days(today, -3);
        let id = h.state_mut().shell.ws.pages.create_journal(day, "Rain");
        let name = super::super::common::long_day(day, today);
        h.state_mut().shell.run(Cmd::Go(Route::Shelf(Shelf::Notes, Place::All)));
        h.run_ok();
        click(&mut h, &name);
        assert_eq!(h.state().shell.route, Route::Journal(Some(day)));
        click(&mut h, "More");
        click(&mut h, "Open as a page");
        assert_eq!(h.state().shell.route, Route::Page(id.clone()));
        assert_eq!(h.state().shell.title_of_route(&Route::Page(id.clone())), name);
        assert!(h.query_all_by_label(&name).count() > 1, "the bar and the head");
        assert!(h.query_by_label_contains(&day.to_string()).is_none());
        h.state_mut().shell.set_favorite(&Ref::new(RefKind::Note, id), true);
        h.key_press_modifiers(Modifiers::COMMAND, Key::K);
        h.run_ok();
        h.event(Event::Text(day.to_string()));
        h.run_ok();
        assert!(h.query_all_by_label_contains(&name).count() > 1);
        h.key_press(Key::Enter);
        h.run_ok();
        assert_eq!(h.state().shell.route, Route::Journal(Some(day)));
    }

    #[test]
    fn what_happened_stands_under_the_text() {
        let mut h = app("journal-under");
        assert!(h.query_by_label("Pay the paper").is_some());
        h.get_by_label("Text of the page").focus();
        h.run_ok();
        h.key_press(Key::ArrowDown);
        h.run_ok();
        assert!(h.get_by_label("Done on this day, 1").is_focused(), "the arrow leads out of the text");
        click(&mut h, "Done on this day, 1");
        assert!(h.query_by_label("Pay the paper").is_none());
        click(&mut h, "Pages changed, 1");
        click(&mut h, "Paper prices");
        assert!(matches!(h.state().shell.route, Route::Page(_)));
    }

    #[test]
    fn the_week_and_the_month_go_to_a_day() {
        let mut h = app("journal-week");
        let today = h.state().shell.today;
        let first = time::week_start(today, h.state().shell.dates(false).first);
        let other = time::add_days(first, if first == today { 1 } else { 0 });
        click(&mut h, &other.strftime("%A, %-d %B").to_string());
        assert_eq!(h.state().shell.route, Route::Journal(Some(other)));
        click(&mut h, "Choose a day");
        h.key_press(Key::Escape);
        h.run_ok();
        click(&mut h, "Notes");
        assert_eq!(h.state().shell.route, Route::Shelf(Shelf::Notes, Place::All));
    }
}
