//! The bar over the calendar: where we are, ways through time and the views.

use super::layout::{month_title, range_title};
use super::{Calendar, Mode};
use crate::kit::{
    Btn, IconBtn, Item, Txt, day_grid, focus_ring, menu, menu_line, popover, right, segmented, select, submenu, touch,
};
use crate::parts;
use crate::shell::{Cmd, Shell};
use crate::theme::theme;
use crate::views::event_details::{self, zone};
use crate::views::main_action;
use core_model::time::{self, add_days, week_start};
use eframe::egui;
use egui::{CornerRadius, Response, Role, Sense, Ui, UiBuilder, WidgetInfo, pos2, vec2};
use jiff::civil::Date;
use std::collections::HashSet;

/// Below this the views share one button.
const TIGHT: f32 = 660.0;
/// Below this the button for today is in a menu.
const TINY: f32 = 360.0;
/// Below this the button for a new event is there too.
const FEW: f32 = 250.0;
/// Below this the way through time is in the menu too.
const LEAST: f32 = 220.0;
/// Below this the button for a new event has no words.
const ICON: f32 = 560.0;
/// From this width the period is named in full.
const LONG: f32 = 860.0;

/// A way back or forward.
const STEP: f32 = 24.0;

impl Calendar {
    pub fn tools(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let room = ui.available_width();
        let (tight, tiny, few, least) = (room < TIGHT, room < TINY, room < FEW, room < LEAST);
        // What stands beside the bar comes and goes. An open menu must not close then.
        let own = UiBuilder::new().scope_id(egui::Id::unique("calendar bar")).max_rect(ui.available_rect_before_wrap());
        let mut bar = ui.new_child(own.layout(*ui.layout()));
        right(&mut bar, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if !few && self.new_button(ui) {
                self.new_here(shell);
            }
            if tight {
                self.views_menu(ui, shell, [tiny, few, least]);
            } else {
                self.options(ui, shell);
                let mut mode = self.mode;
                if segmented(ui, &mut mode, &Mode::ALL) {
                    self.set_mode(mode);
                }
            }
            if !tiny && Btn::secondary("Today").show(ui).on_hover_text("Today  T").clicked() {
                self.go_today(shell);
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                self.place_in_time(ui, shell, !least)
            });
        });
    }

    /// Only one button is filled: the one of the small form while it is open.
    fn new_button(&self, ui: &mut Ui) -> bool {
        const NAME: &str = "New event";
        let button = if self.quick.is_some() && self.width >= ICON {
            Btn::secondary(NAME).icon("plus").show(ui)
        } else if self.quick.is_some() {
            IconBtn::new("plus", NAME).show(ui)
        } else {
            main_action(ui, NAME, if self.width < ICON { 10_000.0 } else { 0.0 })
        };
        button.on_hover_text("New event  E").clicked()
    }

    /// "November 2026", the number of its week, and the ways back and forward.
    /// The words open a small month to jump from.
    fn place_in_time(&mut self, ui: &mut Ui, shell: &Shell, steps: bool) {
        ui.spacing_mut().item_spacing.x = 0.0;
        let day = self.mode == Mode::Day;
        let words = ["%B %Y", "%b %Y", "%b"].map(|month| {
            let form = if day { format!("%-d {month}") } else { month.to_string() };
            self.date.strftime(&form).to_string()
        });
        let week =
            matches!(self.mode, Mode::Day | Mode::Week).then(|| format!("W{}", self.date.iso_week_date().week()));
        let week = week.map(|week| Txt::new(week).size(12.0).line(16.0).medium().even().muted().galley(ui, 60.0));
        let steps_wide = if steps { STEP * 2.0 + 6.0 } else { 0.0 };
        let room = ui.available_width() - steps_wide;
        let chip = week.as_ref().map_or(0.0, |week| week.size().x + 18.0);
        let wide = |word: &String| period(word).galley(ui, f32::INFINITY).size().x + 14.0;
        let ways = [(0, true), (0, false), (1, true), (1, false)];
        let fits = |(word, with): &(usize, bool)| wide(&words[*word]) + if *with { chip } else { 0.0 } <= room;
        let (word, with) = ways.into_iter().find(fits).unwrap_or((2, false));
        let title = self.title(shell);
        let button = period_button(ui, &title, &words[word]);
        self.jump(shell, &button);
        if let Some(week) = week.filter(|_| with) {
            let (rect, _) = ui.allocate_exact_size(vec2(chip, 20.0), Sense::hover());
            let rect = rect.with_min_x(rect.min.x + 4.0).with_max_x(rect.max.x - 2.0);
            ui.painter().rect_filled(rect, CornerRadius::same(5), theme().hover);
            ui.painter().galley(rect.center() - week.size() / 2.0, week, theme().muted);
        }
        if steps {
            ui.add_space(6.0);
            let step = |ui: &mut Ui, icon, name| IconBtn::new(icon, name).sized(STEP, 14.0).show(ui).clicked();
            if step(ui, "chevron-left", "Previous") {
                self.turn(shell, -1);
            }
            if step(ui, "chevron-right", "Next") {
                self.turn(shell, 1);
            }
        }
    }

    /// What a screen reader says for the period, which is as long as the window
    /// allows. The least of several days is their month, as each of them has
    /// its date above it.
    fn title(&self, shell: &Shell) -> String {
        let short = self.width < LONG;
        if matches!(self.mode, Mode::Month | Mode::Agenda) {
            return month_title(self.date, self.width < TIGHT);
        }
        let (first, days) = self.span(shell);
        match days {
            1 if self.width < TIGHT => first.strftime("%-d %b %Y").to_string(),
            _ if self.width < TIGHT => month_title(self.date, true),
            _ => range_title(first, add_days(first, days as i64 - 1), shell.today, short),
        }
    }

    /// A small month under the name of the period.
    fn jump(&mut self, shell: &Shell, button: &Response) {
        let shown = button.id.with("month");
        let ctx = button.ctx.clone();
        if button.clicked() {
            ctx.data_mut(|d| d.insert_temp(shown, self.date.first_of_month()));
        }
        popover(button, 236.0, |ui| {
            let mut month = ctx.data(|d| d.get_temp::<Date>(shown)).unwrap_or(self.date.first_of_month());
            let busy = self.busy_days(shell, month);
            if let Some(date) =
                day_grid(ui, &mut month, shell.dates(false), Some(self.date), |d| usize::from(busy.contains(&d)))
            {
                self.go_to(date);
                ui.close();
            }
            ctx.data_mut(|d| d.insert_temp(shown, month));
        });
    }

    /// The days of a small month that have events.
    fn busy_days(&mut self, shell: &Shell, month: Date) -> HashSet<Date> {
        let generation = shell.ws.generation();
        if let Some((_, _, days)) = self.dots.as_ref().filter(|(m, g, _)| (*m, *g) == (month, generation)) {
            return days.clone();
        }
        let first = week_start(month, shell.config.first_weekday());
        let last = add_days(first, 41);
        let mut days = HashSet::new();
        for event in parts::agenda(shell, first, last) {
            let mut day = event.start.date().max(first);
            while day <= super::layout::last_day(&event).min(last) {
                days.insert(day);
                day = add_days(day, 1);
            }
        }
        self.dots = Some((month, generation, days.clone()));
        days
    }

    /// `hidden` says whether Today, the button for a new event and the way
    /// through time are left out of the bar.
    fn views_menu(&mut self, ui: &mut Ui, shell: &mut Shell, hidden: [bool; 3]) {
        let [tiny, few, least] = hidden;
        let three = self.width < super::NARROW;
        let label = |mode: Mode| if three && mode == Mode::Week { "3 days" } else { mode.name() };
        select(ui, None, label(self.mode), None, 200.0, |ui| {
            for ((mode, _), key) in Mode::ALL.into_iter().zip(["D", "W", "M", "A"]) {
                let item = Item::new(label(mode)).keys(key).checked(mode == self.mode);
                if item.show(ui) {
                    self.set_mode(mode);
                }
            }
            menu_line(ui);
            if least {
                if Item::new("Previous").icon("chevron-left").keys("Left").show(ui) {
                    self.turn(shell, -1);
                }
                if Item::new("Next").icon("chevron-right").keys("Right").show(ui) {
                    self.turn(shell, 1);
                }
            }
            if tiny && Item::new("Today").icon("today").keys("T").show(ui) {
                self.go_today(shell);
            }
            if few && Item::new("New event").icon("plus").keys("E").show(ui) {
                self.new_here(shell);
            }
            self.option_items(ui, shell);
        });
    }

    fn options(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let button = IconBtn::new("more", "Calendar options").show(ui);
        menu(&button, 200.0, |ui| self.option_items(ui, shell));
    }

    fn option_items(&mut self, ui: &mut Ui, shell: &mut Shell) {
        if Item::new("Show tasks").icon("tasks").checked(self.tasks).show(ui) {
            self.tasks = !self.tasks;
        }
        if !super::Side::is_shown(ui.ctx()) && Item::new("Open the task list").icon("sidebar").show(ui) {
            shell.run(Cmd::ToggleSidebar);
        }
        if Item::new("Show the weekend").icon("sun").checked(self.weekend).show(ui) {
            self.weekend ^= true;
        }
        let here = time::zone_name(&time::local_zone());
        let second = shell.config.second_zone.clone();
        let chosen = submenu(ui, Item::new("Second time zone").icon("globe"), 252.0, |ui| {
            let mut chosen = None;
            if second.is_some() {
                chosen = Item::new("None").icon("close").show(ui).then_some(None);
                menu_line(ui);
            }
            let id = egui::Id::unique("second zone in the options");
            let picked = zone::list(ui, id, second.as_deref().unwrap_or_default(), &here);
            picked.map(|zone| Some(zone).filter(|zone| *zone != here)).or(chosen)
        });
        if let Some(chosen) = chosen.flatten() {
            shell.config.second_zone = chosen;
            shell.save_config();
        }
        menu_line(ui);
        if Item::new("Import a calendar file").icon("import").show(ui) {
            shell.run(Cmd::ImportCalendar);
        }
        let any = !shell.ws.events.items().is_empty();
        if Item::new("Export all events").icon("export").enabled(any).show(ui) {
            event_details::export_all(shell);
        }
    }
}

fn period(word: &str) -> Txt {
    Txt::new(word).size(15.0).line(20.0).semibold().even().one_line()
}

fn period_button(ui: &mut Ui, name: &str, word: &str) -> Response {
    let t = theme();
    let galley = period(word).galley(ui, f32::INFINITY);
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 14.0, 28.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&response));
    let fill = if open { t.picked } else { touch(&response) };
    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    ui.painter().galley(pos2(rect.min.x + 7.0, rect.center().y - galley.size().y / 2.0), galley, t.text);
    focus_ring(ui, &response, rect, 6);
    response
}
