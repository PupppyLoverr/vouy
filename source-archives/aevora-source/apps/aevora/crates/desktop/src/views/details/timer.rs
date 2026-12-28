use crate::fonts::MEDIUM;
use crate::kit::{Btn, IconBtn, Txt, digits, length_text, right};
use crate::shell::{Cmd, Shell};
use crate::theme::theme;
use crate::timer::clock;
use core_model::projects::Tint;
use core_model::tasks::Task;
use core_model::time;
use eframe::egui;
use egui::{CornerRadius, Layout, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use std::time::Duration;

const HEIGHT: f32 = 40.0;

/// The work on a task: what runs now, or how long it was worked on.
pub fn show(ui: &mut Ui, shell: &mut Shell, task: &Task) {
    if shell.timer.task.as_ref() == Some(&task.id) {
        return runs(ui, shell, task);
    }
    let worked = (task.spent() > 0).then(|| format!("{} worked", length_text(task.spent())));
    if task.is_done() && worked.is_none() {
        return;
    }
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        ui.spacing_mut().item_spacing.x = 10.0;
        if !task.is_done() && Btn::secondary("Start the timer").icon("play").show(ui).clicked() {
            shell.run(Cmd::StartTimer(task.id.clone()));
        }
        if let Some(worked) = worked {
            digits(worked, 12.0, crate::fonts::REGULAR).line(16.0).faint().show(ui);
        }
    });
}

fn runs(ui: &mut Ui, shell: &mut Shell, task: &Task) {
    let t = theme();
    let running = shell.timer.is_running();
    let seconds = shell.timer.seconds(time::now());
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(8), t.field);
    let y = rect.center().y;
    let dot = pos2(rect.min.x + 16.0, y);
    if running {
        ui.painter().circle_filled(dot, 4.0, t.text);
        ui.ctx().request_repaint_after(Duration::from_secs(1));
    } else {
        ui.painter().circle_stroke(dot, 3.25, Stroke::new(1.5, t.muted));
    }
    let inner = Rect::from_min_max(pos2(rect.min.x + 30.0, rect.min.y), pos2(rect.max.x - 6.0, rect.max.y));
    let layout = Layout::left_to_right(egui::Align::Center);
    let mut line = ui.new_child(UiBuilder::new().id_salt("timer").max_rect(inner).layout(layout));
    line.spacing_mut().item_spacing.x = 10.0;
    digits(clock(seconds), 13.5, MEDIUM).line(20.0).show(&mut line);
    if let Some(minutes) = task.minutes() {
        Txt::detail(format!("of {}", length_text(minutes))).even().muted().show(&mut line);
    }
    right(&mut line, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if IconBtn::new("stop", "Stop the timer").sized(28.0, 15.0).show(ui).clicked() {
            shell.run(Cmd::StopTimer);
        }
        let (icon, label, cmd) = shell.timer_button(&task.id);
        if IconBtn::new(icon, label).sized(28.0, 15.0).show(ui).clicked() {
            shell.run(cmd);
        }
        let Some(minutes) = task.minutes().filter(|_| ui.available_width() > 40.0) else { return };
        ui.add_space(8.0);
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
        let share = (seconds as f32 / (minutes * 60) as f32).min(1.0);
        let full = if share >= 1.0 { t.tint(Tint::Yellow).solid } else { t.text };
        ui.painter().rect_filled(bar, CornerRadius::same(2), t.selected);
        let done = bar.with_max_x(bar.min.x + bar.width() * share);
        ui.painter().rect_filled(done, CornerRadius::same(2), full);
    });
}
