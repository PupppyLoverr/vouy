mod about;
#[cfg(test)]
mod cases;
mod data;
mod themes;

#[cfg(test)]
pub use cases::cases;
pub use data::{KEEP, rescanned};

use super::View;
use super::event_details::zone;
use crate::kit::{
    Btn, IconBtn, Item, TITLE_TOP, Txt, chip, clock_text, column, group_row, line, section, segmented, select, space,
    toggle,
};
use crate::route::{Part, Route};
use crate::shell::{Cmd, Shell};
use crate::theme::theme;
use crate::welcome::short_path;
use core_model::brand;
use core_model::config::{Config, RowHeight};
use eframe::egui;
use egui::{CornerRadius, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, vec2};
use jiff::civil::Time;

const COLUMN: f32 = 680.0;

const ZOOM: [i32; 2] = [80, 160];
const REMINDERS: [Option<u32>; 8] = [None, Some(0), Some(5), Some(10), Some(15), Some(30), Some(60), Some(24 * 60)];
const RESTS: [(Option<u32>, &str); 3] = [(Some(25), "25 min"), (Some(50), "50 min"), (None, "Never")];
const HEIGHTS: [(RowHeight, &str); 3] =
    [(RowHeight::Compact, "Compact"), (RowHeight::Normal, "Normal"), (RowHeight::Roomy, "Roomy")];

/// Everything a person can choose. A change counts at once and is saved.
#[derive(Default)]
pub struct Settings {
    data: data::Data,
    about: about::About,
}

/// Whether a view shows the places of the sidebar itself, because there is no
/// sidebar.
pub fn stands_alone(shell: &Shell) -> bool {
    !shell.config.sidebar_open || shell.ctx.content_rect().width() <= crate::app::NARROW
}

impl View for Settings {
    /// The name of the part is on the page.
    fn bar(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let Route::Settings(now) = shell.route else { return };
        if !stands_alone(shell) {
            return;
        }
        select(ui, Some(now.icon()), now.label(), None, 220.0, |ui| {
            for part in Part::ALL {
                if Item::new(part.label()).icon(part.icon()).checked(part == now).show(ui) {
                    shell.run(Cmd::Go(Route::Settings(part)));
                }
            }
        });
    }

    fn show(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let Route::Settings(part) = shell.route else { return };
        let before = shell.config.clone();
        column(ui, ("settings", part.label()), COLUMN, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            space(ui, TITLE_TOP);
            if part != Part::About {
                Txt::view(part.label()).show(ui);
                space(ui, 2.0);
                Txt::new(about_part(part)).muted().show(ui);
                space(ui, 12.0);
            }
            match part {
                Part::General => general(ui, shell),
                Part::Appearance => appearance(ui, shell),
                Part::CalendarAndTasks => calendar(ui, shell),
                Part::Canvas => canvas(ui, shell),
                Part::Agents => super::agents::settings(ui, shell),
                Part::Data => self.data.show(ui, shell),
                Part::Shortcuts => {
                    space(ui, 8.0);
                    crate::sheets::shortcut_list(ui);
                }
                Part::About => self.about.show(ui),
            }
            space(ui, 40.0);
        });
        apply(shell, &before);
        self.data.overlays(shell);
        self.about.overlays(shell);
    }

    fn leave(&mut self, _shell: &mut Shell) {
        self.data.forget();
    }
}

fn about_part(part: Part) -> &'static str {
    match part {
        Part::General => "Where things are, how the app starts and how it reaches you.",
        Part::Appearance => "How Aevora looks on this computer.",
        Part::CalendarAndTasks => "Your week, your hours and the timer.",
        Part::Canvas => "What helps you to keep things in line.",
        Part::Agents => "Other programs that may work in this workspace, if you let them.",
        Part::Data => "Everything is in one folder on this computer, in files that other programs can read.",
        Part::Shortcuts => "The keys of every view.",
        Part::About => "",
    }
}

fn general(ui: &mut Ui, shell: &mut Shell) {
    group_row(ui, "Workspace", &short_path(shell.ws.root()), |ui| {
        if Btn::secondary("Change").show(ui).clicked() {
            shell.run(Cmd::Go(Route::Settings(Part::Data)));
        }
    });
    let mut resume = shell.ws.state("resume").and_then(|v| v.as_bool()).unwrap_or(false);
    let detail = "Opens the last page, canvas or project instead of Home.";
    if switch(ui, "Start where I left off", detail, &mut resume) {
        shell.ws.set_state("resume", resume.into());
    }
    let detail = format!(
        "Also shows them as notifications of your system, while {} is running. When you start it, you still see those \
         of the last hour.",
        brand::NAME
    );
    switch(ui, "Reminders outside the window", &detail, &mut shell.config.system_notifications);
}

/// Makes a changed setting count and writes it down.
fn apply(shell: &mut Shell, before: &Config) {
    let now = &shell.config;
    if now == before {
        return;
    }
    if (now.theme, now.zoom, now.reduce_motion) != (before.theme, before.zoom, before.reduce_motion) {
        shell.restyle = true;
    }
    if now.history_days != before.history_days {
        shell.ws.pages.history.limits.days = now.history_days;
    }
    if now.system_frame != before.system_frame {
        shell.ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(now.system_frame));
    }
    shell.save_config();
}

fn appearance(ui: &mut Ui, shell: &mut Shell) {
    let config = &mut shell.config;
    space(ui, 12.0);
    themes::choice(ui, &mut config.theme);
    space(ui, 22.0);
    line(ui);
    let detail = "Everything grows and shrinks together, text too.";
    group_row(ui, "Size", detail, |ui| zoom(ui, &mut config.zoom));
    group_row(ui, "Row height", "For lists of tasks and pages.", |ui| {
        segmented(ui, &mut config.row_height, &HEIGHTS);
    });
    group_row(ui, "Width of the text", "For notes and documents.", |ui| {
        segmented(ui, &mut config.text_wide, &[(false, "Column"), (true, "Wide")]);
    });
    switch(ui, "Show tabs", "Pages stay open next to each other.", &mut config.show_tabs);
    switch(ui, "Move less", "Menus and pages appear at once.", &mut config.reduce_motion);
    // In a narrow window the sidebar only comes for a moment.
    if ui.ctx().content_rect().width() > crate::app::NARROW {
        let detail = format!("{} shows and hides it too.", crate::commands::keys_for(&Cmd::ToggleSidebar));
        switch(ui, "Sidebar", &detail, &mut config.sidebar_open);
    }
    let detail = "Uses the title bar and buttons of your desktop.";
    switch(ui, "Frame of the system", detail, &mut config.system_frame);
}

/// One box: smaller, how large it is, larger.
fn zoom(ui: &mut Ui, zoom: &mut f32) {
    let t = theme();
    let mut percent = (*zoom * 100.0).round() as i32;
    let step = |percent: i32, by: i32| ((percent + by) / 10 * 10).clamp(ZOOM[0], ZOOM[1]);
    let (rect, _) = ui.allocate_exact_size(vec2(106.0, 28.0), Sense::hover());
    ui.painter().rect(rect, CornerRadius::same(7), t.menu, Stroke::new(1.0, t.line_strong), StrokeKind::Inside);
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout));
    inside.spacing_mut().item_spacing.x = 0.0;
    let smaller = IconBtn::new("minus", "Smaller").sized(28.0, 14.0).enabled(percent > ZOOM[0]);
    if smaller.show(&mut inside).clicked() {
        percent = step(percent, -10);
    }
    inside.allocate_ui_with_layout(
        vec2(50.0, 28.0),
        egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
        |ui| {
            Txt::control(format!("{percent} %")).one_line().show(ui);
        },
    );
    if IconBtn::new("plus", "Larger").sized(28.0, 14.0).enabled(percent < ZOOM[1]).show(&mut inside).clicked() {
        percent = step(percent, 10);
    }
    *zoom = percent as f32 / 100.0;
}

fn calendar(ui: &mut Ui, shell: &mut Shell) {
    let config = &mut shell.config;
    group_row(ui, "Weeks start on", "", |ui| {
        segmented(ui, &mut config.sunday_first, &[(false, "Monday"), (true, "Sunday")]);
    });
    group_row(ui, "Hours", "", |ui| {
        segmented(ui, &mut config.twelve_hour, &[(false, "14:30"), (true, "2:30 pm")]);
    });
    let twelve = config.twelve_hour;
    group_row(ui, "Day starts", "The calendar opens at this hour.", |ui| {
        if let Some(chosen) = hour(ui, "Day starts", config.day_starts, 0..=12, twelve) {
            config.day_starts = chosen;
            config.day_ends = config.day_ends.max(chosen + 1);
        }
    });
    group_row(ui, "Day ends", "Free time is counted up to this hour.", |ui| {
        if let Some(chosen) = hour(ui, "Day ends", config.day_ends, config.day_starts + 1..=24, twelve) {
            config.day_ends = chosen;
        }
    });
    group_row(ui, "Second time zone", "Its hours stand beside yours in the calendar.", |ui| {
        if config.second_zone.is_some() && IconBtn::new("close", "No second time zone").show(ui).clicked() {
            config.second_zone = None;
        }
        let label = config.second_zone.as_deref().map_or("None".into(), zone::city);
        let button = chip(ui, None, &label, None, false);
        button.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Second time zone: {label}")));
        let here = core_model::time::zone_name(&core_model::time::local_zone());
        let now = config.second_zone.clone().unwrap_or_default();
        if let Some(chosen) = zone::choose(&button, &now, &here) {
            config.second_zone = Some(chosen);
        }
    });
    group_row(ui, "Reminder for new events", "Each event can have its own.", |ui| {
        let now = config.default_reminder;
        select(ui, None, &reminder_text(now), None, 190.0, |ui| {
            for choice in REMINDERS {
                if Item::new(&reminder_text(choice)).checked(choice == now).show(ui) {
                    config.default_reminder = choice;
                }
            }
        });
    });
    group_row(ui, "Rest after", "The timer of a task reminds you of a break.", |ui| {
        segmented(ui, &mut config.rest_after, &RESTS);
    });
}

fn hour(ui: &mut Ui, name: &str, now: u8, choices: std::ops::RangeInclusive<u8>, twelve: bool) -> Option<u8> {
    let text = |h: u8| match h {
        24 if twelve => "12 am".to_string(),
        24 => "24:00".into(),
        h => clock_text(Time::constant(h as i8, 0, 0, 0), twelve),
    };
    let button = chip(ui, None, &text(now), None, false);
    button.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{name}: {}", text(now))));
    let mut chosen = None;
    crate::kit::menu(&button, 130.0, |ui| {
        crate::kit::menu_scroll(ui, 270.0, |ui| {
            for h in choices {
                if Item::new(&text(h)).checked(h == now).show(ui) {
                    chosen = Some(h);
                }
            }
        });
    });
    chosen
}

fn reminder_text(minutes: Option<u32>) -> String {
    match minutes {
        None => "None".into(),
        Some(0) => "When it starts".into(),
        Some(60) => "1 hour before".into(),
        Some(1440) => "1 day before".into(),
        Some(m) if m % 1440 == 0 => format!("{} days before", m / 1440),
        Some(m) if m % 60 == 0 => format!("{} hours before", m / 60),
        Some(m) => format!("{m} minutes before"),
    }
}

fn canvas(ui: &mut Ui, shell: &mut Shell) {
    let config = &mut shell.config;
    switch(ui, "Grid", "Shows dots, and what you move keeps to them.", &mut config.canvas_grid);
    let detail = "Shows guides and lines up what you move with what is near.";
    switch(ui, "Snap to other objects", detail, &mut config.canvas_snap);
}

/// The name of a part of a page, with room over it unless it is the first.
pub fn head(ui: &mut Ui, label: &str, first: bool) {
    space(ui, if first { 6.0 } else { 26.0 });
    section(ui, label, |_| {});
    line(ui);
}

/// A line with a switch. Returns true when it was turned.
fn switch(ui: &mut Ui, title: &str, detail: &str, on: &mut bool) -> bool {
    let before = *on;
    group_row(ui, title, detail, |ui| {
        toggle(ui, on, title);
    });
    *on != before
}

#[cfg(test)]
mod tests;
