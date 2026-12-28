//! The narrow column at the left: every place of the app, finding, and what
//! can be made.

use crate::commands::keys_for;
use crate::kit::{Item, Txt, focus_ring, menu, menu_line, touch};
use crate::route::{Route, Section};
use crate::shell::{Cmd, Shell};
use crate::theme::theme;
use crate::{brand, icons};
use core_model::Ref;
use eframe::egui;
use egui::{
    CornerRadius, Id, Rect, RectAlign, Response, Role, ScrollArea, Sense, Stroke, Ui, UiBuilder, Vec2, WidgetInfo,
    pos2, vec2,
};

pub const RAIL: f32 = 52.0;
const SIZE: f32 = 34.0;
const GAP: f32 = 4.0;
/// Under this height of the window the foot scrolls with the rest.
const LOW: f32 = 640.0;
const FOOT: [Section; 3] = [Section::Agents, Section::Trash, Section::Settings];

/// Goes to a place, or opens a tab for it with Ctrl or the middle button.
pub fn follow(shell: &mut Shell, response: &Response, route: &Route) {
    let apart = response.ctx.input(|i| i.modifiers.command);
    if response.middle_clicked() || (response.clicked() && apart) {
        shell.run(Cmd::OpenTab(route.clone()));
    } else if response.clicked() {
        shell.run(Cmd::Go(route.clone()));
    }
}

/// `follow` for a thing. One without a page of its own opens at the side.
pub fn follow_thing(shell: &mut Shell, response: &Response, target: &Ref) {
    match shell.route_to(target) {
        Some(route) => follow(shell, response, &route),
        None if response.clicked() => shell.open(target),
        None => {}
    }
}

pub fn show(ui: &mut Ui, shell: &mut Shell, rect: Rect) {
    let mark = Rect::from_center_size(pos2(rect.center().x, rect.min.y + 21.0), Vec2::splat(24.0));
    brand::paint(ui.painter(), mark);
    let room = Rect::from_min_max(pos2(rect.min.x, rect.min.y + 40.0), rect.max);
    let mut rail = ui.new_child(UiBuilder::new().id_salt("rail").max_rect(room));
    let apart = rect.height() >= LOW;
    let foot = (SIZE + GAP) * FOOT.len() as f32 + 6.0;
    if !apart {
        ScrollArea::vertical().id_salt("rail").auto_shrink(false).show(&mut rail, |ui| {
            places(ui, shell);
            FOOT.into_iter().for_each(|section| place(ui, shell, section));
            ui.add_space(6.0);
        });
        return;
    }
    places(&mut rail, shell);
    let under = Rect::from_min_max(pos2(room.min.x, room.max.y - foot), room.max);
    let mut end = ui.new_child(UiBuilder::new().id_salt("rail foot").max_rect(under));
    FOOT.into_iter().for_each(|section| place(&mut end, shell, section));
}

fn places(ui: &mut Ui, shell: &mut Shell) {
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.add_space(2.0);
    for section in Section::MAIN {
        place(ui, shell, section);
    }
    let (line, _) = ui.allocate_exact_size(vec2(RAIL, 1.0), Sense::hover());
    let across = egui::Rangef::point(line.center().x).expand(10.0);
    ui.painter().hline(across, line.center().y, Stroke::new(1.0, theme().line));
    ui.add_space(GAP);
    let searching = shell.section() == Section::Search;
    if button(ui, "search", "Search or run a command", &keys_for(&Cmd::Palette), searching).clicked() {
        shell.run(Cmd::Palette);
    }
    let new = button(ui, "plus", "New", "", false);
    menu(&new, 230.0, |ui| new_menu(ui, shell));
}

fn place(ui: &mut Ui, shell: &mut Shell, section: Section) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let on = match shell.section() {
        Section::Search => false,
        Section::Trash => section == Section::Trash,
        _ => section == shell.mode,
    };
    let route = section.route();
    let response = button(ui, section.icon(), section.label(), &keys_for(&Cmd::Go(route.clone())), on);
    if section == Section::Agents && !on && shell.has_news() {
        let dot = response.rect.center() + vec2(9.0, -9.0);
        ui.painter().circle(dot, 3.0, theme().agent, Stroke::new(1.5, theme().sidebar));
    }
    follow(shell, &response, &route);
}

fn button(ui: &mut Ui, icon: &str, label: &str, keys: &str, on: bool) -> Response {
    let t = theme();
    let (slot, _) = ui.allocate_exact_size(vec2(RAIL, SIZE + GAP), Sense::hover());
    let rect = Rect::from_min_size(pos2(slot.center().x - SIZE / 2.0, slot.min.y), Vec2::splat(SIZE));
    let id = Id::unique(("rail", label));
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| {
        let role = if matches!(icon, "search" | "plus") { Role::Button } else { Role::ListItem };
        let mut info = WidgetInfo::labeled(role, true, label);
        info.selected = (role == Role::ListItem).then_some(on);
        info
    });
    ui.painter().rect_filled(rect, CornerRadius::same(8), if on { t.selected } else { touch(&response) });
    let ink = match on {
        true => t.accent,
        false if response.hovered() => t.text,
        false => t.muted,
    };
    icons::paint(ui.painter(), icon, rect.center(), 18.0, ink, on);
    focus_ring(ui, &response, rect, 8);
    let mut tip = egui::Tooltip::for_enabled(&response);
    tip.popup = tip.popup.align(RectAlign::RIGHT).gap(6.0);
    tip.show(|ui| {
        let ink = t.tip_text;
        let keys = if keys.is_empty() { String::new() } else { format!("  {}", crate::kit::written_keys(keys)) };
        let keys = Txt::new(keys).size(12.5).line(18.0).color(ink.gamma_multiply(0.7));
        Txt::new(label).size(12.5).line(18.0).color(ink).then(keys).show(ui);
    });
    response
}

/// Everything that can be made.
fn new_menu(ui: &mut Ui, shell: &mut Shell) {
    let mut item = |ui: &mut Ui, icon, label, cmd: Cmd| {
        if Item::new(label).icon(icon).keys(keys_for(&cmd)).show(ui) {
            shell.run(cmd);
        }
    };
    item(ui, "tasks", "Task", Cmd::NewTask);
    item(ui, "calendar", "Event", Cmd::NewEvent(None));
    item(ui, "notes", "Note", Cmd::NewNote);
    item(ui, "documents", "Document", Cmd::NewDocument);
    item(ui, "canvas", "Canvas", Cmd::NewCanvas);
    item(ui, "projects", "Project", Cmd::NewProject);
    menu_line(ui);
    item(ui, "bulb", "Quick capture", Cmd::Capture);
}
