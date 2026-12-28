//! The bars that float over the canvas.

use super::actions::can_align_text;
use super::marks::{Around, beside};
use super::menu;
use super::scene::in_view;
use super::view::{CanvasView, MINIMAP, Tool};
use super::words::Part;
use crate::icons;
use crate::kit::{Btn, IconBtn, Item, focus_ring, menu as open_menu, menu_line, popover, tint_choice, touch};
use crate::shell::{Cmd, Shell};
use crate::theme::{Level, raised_frame, theme};
use core_model::Id;
use core_model::canvas::{Head, Kind, Node, Route, ShapeKind, TextSize, TreeDirection};
use core_model::projects::Tint;
use eframe::egui;
use egui::{
    Align2, Area, Color32, EventFilter, Key, LayerId, Margin, Modifiers, Order, Painter, Pos2, Response, Role, Sense,
    Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};
use std::collections::HashSet;

/// About as large as the bars at chosen objects and connectors get.
const BAR: egui::Vec2 = vec2(340.0, 44.0);
const WIRE_BAR: egui::Vec2 = vec2(300.0, 44.0);
/// From this width on all colors stand in the bar at what is chosen.
const COLORS: f32 = 560.0;
/// From this width on there is room for a map of the canvas.
const MAP: f32 = 560.0;
/// The buttons of the bars around the dock, and those of the dock.
const SIDE: f32 = 32.0;
const TOOL: f32 = 36.0;
const PERCENT: f32 = 52.0;
const DIVIDER: f32 = 9.0;
/// The room between buttons, between bars, and from a bar to the edge.
const BETWEEN: f32 = 2.0;
const APART: f32 = 8.0;
const EDGE: f32 = 14.0;
/// The round button that adds a topic, and how far it is from the chosen one.
const PLUS: f32 = 26.0;
const PLUS_GAP: f32 = 8.0;

/// A tool in the dock. The first ones stay when there is little room.
struct Choice {
    tool: Option<Tool>,
    icon: &'static str,
    label: &'static str,
    keys: &'static str,
    rank: usize,
    group: usize,
}

type Named = (&'static str, &'static str, &'static str);

const fn choice(tool: Tool, (icon, label, keys): Named, rank: usize, group: usize) -> Choice {
    Choice { tool: Some(tool), icon, label, keys, rank, group }
}

const DOCK: [Choice; 12] = [
    choice(Tool::Select, ("select", "Select", "V"), 0, 0),
    choice(Tool::Hand, ("hand", "Move the view", "H"), 5, 0),
    choice(Tool::Card, ("card", "Card", "C"), 1, 1),
    choice(Tool::Sticky, ("sticky", "Sticky note", "S"), 2, 1),
    choice(Tool::Text, ("text", "Text", "T"), 3, 1),
    choice(Tool::Shape, ("shape", "Shape", "R"), 4, 1),
    choice(Tool::Frame, ("frame", "Frame", "F"), 6, 1),
    choice(Tool::Connector, ("connector", "Connector", "A"), 7, 2),
    choice(Tool::Pen, ("pen", "Pen", "P"), 8, 2),
    choice(Tool::Mind, ("mindmap", "Mind map", "M"), 9, 2),
    Choice { tool: None, icon: "image", label: "Image", keys: "", rank: 10, group: 2 },
    // The dock never shows this one, its menu always does.
    choice(Tool::Eraser, ("eraser", "Eraser", "E"), 11, 3),
];
/// How many tools the dock has at most.
const ALL: usize = DOCK.len() - 1;
/// With fewer tools than this the buttons for the zoom give way.
const LEAST: usize = 4;

/// The tools of the dock while there is room for `count`. A line stands before
/// those that begin a group.
fn tools(count: usize) -> impl Iterator<Item = (bool, &'static Choice)> {
    let mut last = 0;
    DOCK.iter().filter(move |c| c.rank < count).map(move |c| (std::mem::replace(&mut last, c.group) != c.group, c))
}

/// How wide the dock is with so many tools.
fn dock_width(count: usize) -> f32 {
    let lines = tools(count).filter(|(line, _)| *line).count() + 1;
    let pieces = count + 1 + lines;
    2.0 * 4.0 + (count + 1) as f32 * TOOL + lines as f32 * DIVIDER + (pieces - 1) as f32 * BETWEEN
}

fn zoom_width(small: bool, map: bool) -> f32 {
    let buttons = if small { 0.0 } else { 2.0 } + if map { 1.0 } else { 0.0 };
    2.0 * 6.0 + PERCENT + buttons * (SIDE + BETWEEN)
}

/// A button with the outline of a shape.
pub fn shape_button(ui: &mut Ui, shape: ShapeKind, label: &str, keys: &str, size: f32, on: bool) -> Response {
    let t = theme();
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::Button, true, label);
        info.selected = on.then_some(true);
        info
    });
    if on || response.hovered() {
        ui.painter().rect_filled(rect, 7, if on { t.chosen } else { t.hover });
    }
    let color = if on || response.hovered() { t.text } else { t.soft };
    shape_picture(ui.painter(), rect.center(), size, shape, color);
    focus_ring(ui, &response, rect, 7);
    let tip = if keys.is_empty() { label.to_string() } else { format!("{label}  {keys}") };
    response.on_hover_text(tip)
}

/// The outline of a shape, as large as an icon in a button of `size`.
fn shape_picture(painter: &Painter, center: Pos2, size: f32, shape: ShapeKind, color: Color32) {
    let line = Stroke::new((size / 34.0).max(1.15), color);
    let around = egui::Rect::from_center_size(center, vec2(size * 0.42, size * 0.34));
    painter.add(match shape {
        ShapeKind::Rectangle => egui::Shape::rect_stroke(around, 0, line, egui::StrokeKind::Middle),
        ShapeKind::Rounded => egui::Shape::rect_stroke(around, 4, line, egui::StrokeKind::Middle),
        ShapeKind::Ellipse => egui::epaint::EllipseShape::stroke(around.center(), around.size() / 2.0, line).into(),
        ShapeKind::Diamond => {
            let r = around.expand2(vec2(0.0, size * 0.04));
            egui::Shape::closed_line(vec![r.center_top(), r.right_center(), r.center_bottom(), r.left_center()], line)
        }
        ShapeKind::Hexagon => {
            let (r, cut) = (around, around.width() * 0.25);
            let at = |x: f32, y: f32| pos2(x, y);
            let top = [at(r.min.x + cut, r.min.y), at(r.max.x - cut, r.min.y), at(r.max.x, r.center().y)];
            let below = [at(r.max.x - cut, r.max.y), at(r.min.x + cut, r.max.y), at(r.min.x, r.center().y)];
            egui::Shape::closed_line([top, below].concat(), line)
        }
    });
}

/// All shapes in a row. Returns the one that was clicked.
pub fn shape_choice(ui: &mut Ui, now: ShapeKind) -> Option<ShapeKind> {
    let shapes = ShapeKind::ALL.into_iter();
    shapes.filter(|shape| shape_button(ui, *shape, shape.label(), "", 30.0, *shape == now).clicked()).last()
}

pub fn size_label(size: TextSize) -> &'static str {
    match size {
        TextSize::Small => "Small",
        TextSize::Medium => "Medium",
        TextSize::Large => "Large",
        TextSize::Huge => "Huge",
    }
}

/// The bars that F6 goes to, one after the other.
const TOUR: [&str; 8] = ["selection", "add topic", "agent", "search", "tool options", "dock", "history", "zoom"];

fn layer_of(bar: &str) -> LayerId {
    LayerId::new(Order::Middle, egui::Id::unique(("canvas bar", egui::util::hash(bar))))
}

/// The controls of a bar that can have the keyboard, as they were in the last frame.
fn stops(ctx: &egui::Context, bar: &str) -> Vec<egui::Id> {
    ctx.viewport(|v| {
        let all = v.prev_pass.widgets.get_layer(layer_of(bar));
        all.filter(|w| w.enabled && w.sense.is_focusable()).map(|w| w.id).collect()
    })
}

/// A small bar with round corners that floats over the canvas.
fn float<R>(
    ctx: &egui::Context,
    id: &str,
    (at, pivot): (Pos2, Align2),
    within: egui::Rect,
    add: impl FnOnce(&mut Ui) -> R,
) -> egui::Rect {
    let (radius, pad) = match id {
        "selection" | "history" | "zoom" => (12, Margin::same(6)),
        _ => (12, Margin::same(4)),
    };
    over(ctx, id, (at, pivot), within, |ui| {
        raised_frame(ui, pad, radius, Level::Two, |ui| {
            ui.spacing_mut().item_spacing = vec2(BETWEEN, 0.0);
            add(ui);
        });
    })
}

/// Something that floats over the canvas, without a ground of its own.
fn over(
    ctx: &egui::Context,
    id: &str,
    (at, pivot): (Pos2, Align2),
    within: egui::Rect,
    add: impl FnOnce(&mut Ui),
) -> egui::Rect {
    let layer = layer_of(id);
    let area = Area::new(layer.id).order(layer.order).pivot(pivot).fixed_pos(at).constrain_to(within);
    area.fade_in(false).show(ctx, add).response.rect
}

fn divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(DIVIDER, 20.0), Sense::hover());
    ui.painter().vline(rect.center().x, rect.y_range(), Stroke::new(1.0, theme().line_strong));
}

/// What stands on a button of the dock.
#[derive(Clone, Copy)]
enum Sign {
    Icon(&'static str),
    Shape(ShapeKind),
}

fn dock_tool(ui: &mut Ui, sign: Sign, label: &str, keys: &str, on: bool) -> Response {
    let t = theme();
    let (rect, response) = ui.allocate_exact_size(vec2(TOOL, TOOL), Sense::click());
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::Button, true, label);
        info.selected = on.then_some(true);
        info
    });
    let painter = ui.painter();
    painter.rect_filled(rect, 8, if on { t.text } else { touch(&response) });
    let ink = match on {
        true => t.canvas,
        false if response.hovered() => t.text,
        false => t.soft,
    };
    match sign {
        Sign::Icon(name) => icons::paint(painter, name, rect.center(), 18.0, ink, false),
        Sign::Shape(shape) => shape_picture(painter, rect.center(), 40.0, shape, ink),
    }
    focus_ring(ui, &response, rect, 8);
    let tip = if keys.is_empty() { label.to_string() } else { format!("{label}  {keys}") };
    response.on_hover_text(tip)
}

/// A swatch, and a ring around the one that is chosen.
fn swatch(painter: &Painter, center: Pos2, tint: Tint, on: bool, over: bool) {
    let t = theme();
    let place = egui::Rect::from_center_size(center, vec2(16.0, 16.0)).expand(if over && !on { 1.0 } else { 0.0 });
    painter.rect_filled(place, 5, t.tint(tint).solid);
    if on {
        painter.rect_stroke(place.expand(2.0), 7, Stroke::new(1.5, t.text), StrokeKind::Outside);
    }
}

/// A button that shows a color.
fn color_button(ui: &mut Ui, tint: Tint, size: f32, name: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    ui.painter().rect_filled(rect, 7, touch(&response));
    swatch(ui.painter(), rect.center(), tint, false, false);
    focus_ring(ui, &response, rect, 7);
    response.on_hover_text(name)
}

/// All colors in a row. It is one stop for the keyboard, and the arrows go
/// from color to color. Returns the one that was chosen.
fn colors(ui: &mut Ui, now: Tint) -> Option<Tint> {
    const STEP: f32 = 28.0;
    let count = Tint::ALL.len();
    let size = vec2(STEP * count as f32, SIDE);
    let (rect, row) = ui.allocate_exact_size(size, Sense::focusable_noninteractive());
    row.widget_info(|| WidgetInfo::labeled(Role::RadioGroup, true, "Color"));
    let mut chosen = None;
    for (at, tint) in Tint::ALL.into_iter().enumerate() {
        let place = egui::Rect::from_min_size(rect.min + vec2(at as f32 * STEP, 0.0), vec2(STEP, SIDE));
        let response = ui.interact(place, row.id.with(at), Sense::CLICK);
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, tint == now, tint.label()));
        swatch(ui.painter(), place.center(), tint, tint == now, response.hovered());
        if response.on_hover_text(tint.label()).clicked() {
            chosen = Some(tint);
        }
    }
    focus_ring(ui, &row, rect, 7);
    if row.has_focus() {
        let filter = EventFilter { horizontal_arrows: true, ..EventFilter::default() };
        ui.memory_mut(|m| m.set_focus_lock_filter(row.id, filter));
        let pressed = |key| ui.input_mut(|i| i.count_and_consume_key(Modifiers::NONE, key));
        let steps = pressed(Key::ArrowRight) + count - pressed(Key::ArrowLeft) % count;
        let at = Tint::ALL.iter().position(|tint| *tint == now).unwrap_or(0);
        chosen = chosen.or(Tint::ALL.get((at + steps) % count).copied());
    }
    chosen.filter(|tint| *tint != now)
}

impl CanvasView {
    pub(super) fn bars(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let area = self.area();
        let ctx = ui.ctx().clone();
        let bottom = area.max.y - EDGE;
        self.floating.clear();
        // The dock is in the middle as long as the bars beside it leave it there.
        // It has fewer tools before it would touch them.
        let history = if area.width() > 330.0 { 2.0 * 6.0 + 2.0 * SIDE + BETWEEN + APART } else { 0.0 };
        let map = area.width() > MAP;
        let room = |small: bool| area.width() - 2.0 * EDGE - history - zoom_width(small, map) - APART;
        let small = room(false) < dock_width(LEAST);
        let count = (2..=ALL).rev().find(|n| dock_width(*n) <= room(small)).unwrap_or(2);
        let half = dock_width(count) / 2.0;
        let (low, high) =
            (area.min.x + EDGE + history + half, area.max.x - EDGE - zoom_width(small, map) - APART - half);
        let middle = area.center().x.min(high).max(low);
        let dock = float(&ctx, "dock", (pos2(middle, bottom), Align2::CENTER_BOTTOM), area, |ui| {
            self.dock(ui, shell, count);
        });
        self.floating.push(dock);
        let above = dock.min.y - APART;
        let options = matches!(self.tool, Tool::Shape | Tool::Sticky | Tool::Pen);
        let lost = self.lost && self.tool == Tool::Select && self.gesture.is_idle();
        if options || lost {
            let at = (pos2(area.center().x, above), Align2::CENTER_BOTTOM);
            let rect = float(&ctx, "tool options", at, area, |ui| {
                if options {
                    self.tool_options(ui);
                } else if Btn::plain("Show everything").icon("fit").small().show(ui).clicked() {
                    self.fit(shell, None);
                }
            });
            self.floating.push(rect);
        }
        if history > 0.0 {
            let at = (pos2(area.min.x + EDGE, bottom), Align2::LEFT_BOTTOM);
            let rect = float(&ctx, "history", at, area, |ui| self.history_buttons(ui, shell));
            self.floating.push(rect);
        }
        let at = (pos2(area.max.x - EDGE, bottom), Align2::RIGHT_BOTTOM);
        let zoom = float(&ctx, "zoom", at, area, |ui| self.zoom_buttons(ui, shell, small, map));
        self.floating.push(zoom);
        let highest = self.floating.iter().map(|r| r.min.y).fold(bottom, f32::min);
        shell.toasts.lift = ctx.content_rect().max.y - highest + 10.0;
        if self.shows_minimap(area) {
            let at = (pos2(area.max.x - EDGE, zoom.min.y - APART), Align2::RIGHT_BOTTOM);
            let rect = float(&ctx, "minimap", at, area, |ui| self.small_map(ui, shell));
            self.floating.push(rect);
        }
        let mut top = area.min.y.max(shell.agents.reach()) + 12.0;
        if self.search.is_some() {
            let at = (pos2(area.max.x - EDGE, top), Align2::RIGHT_TOP);
            let rect = float(&ctx, "search", at, area, |ui| self.search_bar(ui, shell));
            let agent = ctx.memory(|m| m.area_rect(layer_of("agent").id)).map_or(360.0, |r| r.width());
            if area.center().x + agent / 2.0 + 8.0 > rect.min.x {
                top = rect.max.y + 8.0;
            }
            self.floating.push(rect);
        }
        if !self.index.marked.is_empty() {
            let at = (pos2(area.center().x, top), Align2::CENTER_TOP);
            let rect = float(&ctx, "agent", at, area, |ui| self.agent_bar(ui, shell));
            self.floating.push(rect);
        }
        self.selection_bar(shell, &ctx);
    }

    /// Gives the keyboard to the first control of the next bar. The canvas comes
    /// before the first bar. Returns false when the next stop is another part
    /// of the window.
    pub(super) fn next_bar(&self, shell: &Shell, back: bool) -> bool {
        let ctx = &shell.ctx;
        let focused = ctx.memory(|m| m.focused());
        let bars: Vec<Vec<egui::Id>> = TOUR.iter().map(|bar| stops(ctx, bar)).filter(|s| !s.is_empty()).collect();
        let at = bars.iter().position(|stops| stops.iter().any(|id| Some(*id) == focused));
        let next = match (at, back) {
            (None, _) if focused.is_some_and(|id| id != super::view::desk()) => None,
            (None, false) => bars.first(),
            (None, true) => None,
            (Some(at), false) => bars.get(at + 1),
            (Some(0), true) => {
                self.take_keyboard(shell);
                return true;
            }
            (Some(at), true) => bars.get(at - 1),
        };
        let stop = next.and_then(|stops| stops.first());
        stop.into_iter().for_each(|id| crate::kit::bring(ctx, *id));
        stop.is_some()
    }

    /// The keyboard comes from another part of the window: to the canvas, or
    /// backwards to its last bar.
    pub(super) fn come_in(&self, shell: &Shell, back: bool) {
        let last = TOUR.iter().rev().find_map(|bar| stops(&shell.ctx, bar).first().copied());
        match last.filter(|_| back) {
            Some(id) => crate::kit::bring(&shell.ctx, id),
            None => self.take_keyboard(shell),
        }
    }

    fn shows_minimap(&self, area: egui::Rect) -> bool {
        self.minimap && area.width() > MAP && area.height() > 420.0
    }

    fn dock(&mut self, ui: &mut Ui, shell: &mut Shell, count: usize) {
        ui.horizontal(|ui| {
            for (line, choice) in tools(count) {
                if line {
                    divider(ui);
                }
                self.dock_button(ui, shell, choice);
            }
            divider(ui);
            let more = dock_tool(ui, Sign::Icon("more"), "More to add", "", false);
            open_menu(&more, 236.0, |ui| self.more_to_add(ui, shell, count));
        });
    }

    fn dock_button(&mut self, ui: &mut Ui, shell: &mut Shell, choice: &Choice) {
        let Some(tool) = choice.tool else {
            if dock_tool(ui, Sign::Icon(choice.icon), choice.label, choice.keys, false).clicked() {
                self.ask_images(shell, None);
            }
            return;
        };
        let on = self.tool == tool;
        let sign = if tool == Tool::Shape { Sign::Shape(self.defaults.shape) } else { Sign::Icon(choice.icon) };
        let button = dock_tool(ui, sign, choice.label, choice.keys, on);
        let stays = matches!(tool, Tool::Hand | Tool::Pen | Tool::Eraser);
        if on && self.keep_tool && !stays {
            // The tool stays until another one is chosen.
            let at = button.rect.center_bottom() - vec2(0.0, 4.5);
            ui.painter().circle_filled(at, 1.75, theme().canvas);
        }
        if button.double_clicked() {
            self.use_tool(tool, true);
        } else if button.clicked() {
            let back = on && tool != Tool::Select && !self.keep_tool;
            self.use_tool(if back { Tool::Select } else { tool }, stays);
        }
        if button.clicked() {
            self.take_keyboard(shell);
        }
    }

    fn more_to_add(&mut self, ui: &mut Ui, shell: &mut Shell, count: usize) {
        for choice in DOCK.iter().filter(|c| c.rank >= count) {
            if Item::new(choice.label).icon(choice.icon).keys(choice.keys).show(ui) {
                match choice.tool {
                    Some(tool) => self.use_tool(tool, matches!(tool, Tool::Hand | Tool::Pen | Tool::Eraser)),
                    None => self.ask_images(shell, None),
                }
            }
        }
        menu_line(ui);
        if Item::new("Note, task, event or project").icon("search").show(ui) {
            self.ask_reference(shell, None);
        }
        if Item::new("Web link").icon("link").show(ui) {
            self.ask_link(shell, None);
        }
    }

    /// What the chosen tool will make.
    fn tool_options(&mut self, ui: &mut Ui) {
        let small = self.area().width() < 370.0;
        ui.horizontal(|ui| match self.tool {
            Tool::Shape => {
                if let Some(shape) = shape_choice(ui, self.defaults.shape) {
                    self.defaults.shape = shape;
                }
            }
            Tool::Sticky => {
                ui.add_space(3.0);
                tint_choice(ui, &mut self.defaults.sticky);
            }
            _ => {
                ui.add_space(3.0);
                tint_choice(ui, &mut self.defaults.pen);
                if !small {
                    divider(ui);
                    self.line_widths(ui);
                }
            }
        });
        if small && self.tool == Tool::Pen {
            ui.horizontal(|ui| self.line_widths(ui));
        }
    }

    fn line_widths(&mut self, ui: &mut Ui) {
        for (width, label) in [(1.5, "Thin line"), (3.0, "Medium line"), (7.0, "Thick line")] {
            let on = self.defaults.width == width;
            let (rect, response) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
            response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, label));
            if on || response.hovered() {
                ui.painter().rect_filled(rect, 7, if on { theme().chosen } else { theme().hover });
            }
            ui.painter().circle_filled(rect.center(), 1.5 + width * 0.7, theme().soft);
            focus_ring(ui, &response, rect, 7);
            if response.on_hover_text(label).clicked() {
                self.defaults.width = width;
            }
        }
    }

    fn history_buttons(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let Some(board) = self.board(shell) else { return };
        let back = board.can_undo() || self.is_elsewhere(shell, false);
        let forth = self.can_redo(board) || self.is_elsewhere(shell, true);
        ui.horizontal(|ui| {
            for (icon, label, on, cmd) in [("undo", "Undo", back, Cmd::Undo), ("redo", "Redo", forth, Cmd::Redo)] {
                let keys = crate::commands::keys_for(&cmd);
                if IconBtn::new(icon, label).sized(SIDE, 17.0).keys(keys).enabled(on).show(ui).clicked() {
                    shell.run(cmd);
                }
            }
        });
    }

    fn zoom_buttons(&mut self, ui: &mut Ui, shell: &mut Shell, small: bool, map: bool) {
        ui.horizontal(|ui| {
            if !small && IconBtn::new("minus", "Zoom out").sized(SIDE, 16.0).keys("Ctrl+-").show(ui).clicked() {
                self.zoom_to(shell, self.bound_for().previous_step());
            }
            let label = format!("{:.0} %", self.camera.zoom * 100.0);
            let (rect, response) = ui.allocate_exact_size(vec2(PERCENT, SIDE), Sense::click());
            response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Zoom, {label}")));
            if response.hovered() {
                ui.painter().rect_filled(rect, 7, theme().hover);
            }
            let galley = crate::kit::Txt::control(label).one_line().galley(ui, 60.0);
            ui.painter().galley(rect.center() - galley.size() / 2.0, galley, theme().text);
            focus_ring(ui, &response, rect, 7);
            open_menu(&response, 226.0, |ui| self.zoom_menu(ui, shell));
            if !small && IconBtn::new("plus", "Zoom in").sized(SIDE, 16.0).keys("Ctrl+=").show(ui).clicked() {
                self.zoom_to(shell, self.bound_for().next_step());
            }
            if map {
                let button = IconBtn::new("minimap", "Map of the canvas").sized(SIDE, 17.0).on(self.minimap);
                if button.show(ui).clicked() {
                    self.minimap = !self.minimap;
                    shell.ws.set_state(MINIMAP, self.minimap.into());
                }
            }
        });
    }

    fn zoom_menu(&mut self, ui: &mut Ui, shell: &mut Shell) {
        if Item::new("Show everything").icon("fit").keys("Shift+1").show(ui) {
            self.fit(shell, None);
        }
        if Item::new("Show selection").icon("select").keys("Shift+2").enabled(!self.selected.is_empty()).show(ui) {
            let area = self.board(shell).and_then(|b| b.bounds(&self.selected));
            self.fit(shell, area);
        }
        menu_line(ui);
        for (zoom, label) in [(0.5, "50 %"), (1.0, "100 %"), (2.0, "200 %")] {
            let item = Item::new(label).checked((self.camera.zoom - zoom).abs() < 0.001);
            if (if zoom == 1.0 { item.keys("Ctrl+0") } else { item }).show(ui) {
                self.zoom_to(shell, zoom);
            }
        }
        menu_line(ui);
        self.view_items(ui, shell);
    }

    pub(super) fn view_items(&mut self, ui: &mut Ui, shell: &mut Shell) {
        if Item::new("Dot grid").icon("grid").checked(shell.config.canvas_grid).show(ui) {
            shell.config.canvas_grid = !shell.config.canvas_grid;
            shell.save_config();
        }
        if Item::new("Snap to objects").icon("snap").checked(shell.config.canvas_snap).show(ui) {
            shell.config.canvas_snap = !shell.config.canvas_snap;
            shell.save_config();
        }
    }

    // The bar over the selection

    fn selection_bar(&mut self, shell: &mut Shell, ctx: &egui::Context) {
        let quiet = self.gesture.is_idle() && self.typing.is_none() && self.ask.is_none() && self.tool == Tool::Select;
        let known = self.bar_size.take();
        let (true, Some(lens)) = (quiet, self.lens) else { return };
        let Some(board) = self.board(shell) else { return };
        let mut around = Around { fixed: self.floating.clone(), ..Around::default() };
        let names = self.chosen(board).map(super::scene::whole).reduce(geometry::Rect::union);
        let area = match (board.bounds(&self.selected), self.only_edge(board)) {
            (Some(area), _) => names.map_or(area, |names| area.union(names)),
            (_, Some(edge)) => {
                let Some(path) = self.index.line(edge, |id| board.node(id)) else { return };
                let points: Vec<Pos2> = path.flat().map(|(x, y)| lens.at(x, y)).collect();
                around.fixed.extend(points.windows(2).map(egui::Rect::from_points));
                let (x, y) = path.midpoint();
                geometry::Rect::new(x, y, x, y)
            }
            _ => return,
        };
        let rect = lens.rect(area);
        if !rect.intersects(lens.area.shrink(4.0)) {
            return;
        }
        let guess = if self.selected.is_empty() { WIRE_BAR } else { BAR };
        let size = known.unwrap_or(guess);
        let near = lens.world_rect(rect.expand2(vec2(size.x + 60.0, 260.0)));
        let chosen: HashSet<&Id> = self.selected.iter().collect();
        let others = in_view(board, &self.index, &self.overlay, near).into_iter();
        let others = others.filter(|n| !n.is_group() && !chosen.contains(&n.id)).map(|n| lens.rect(n.rect()));
        around.things = others.collect();
        if let Some((topic, place)) = self.plus_place(board) {
            let topic = topic.clone();
            around.fixed.push(place);
            let button = self.plus_button(shell, ctx, &topic, place);
            self.floating.push(button);
        }
        let place = (beside(rect, lens.area, size, &around), Align2::CENTER_CENTER);
        let bar = float(ctx, "selection", place, lens.area.shrink(6.0), |ui| {
            ui.horizontal(|ui| {
                if self.selected.is_empty() { self.wire_tools(ui, shell) } else { self.node_tools(ui, shell) }
            });
        });
        // The next frame knows how large the bar is with these buttons.
        if (bar.size() - size).length() > 0.5 {
            ctx.request_repaint();
        }
        self.bar_size = Some(bar.size());
        self.floating.push(bar);
    }

    /// Where the button is that adds a topic to the only chosen one: under it,
    /// or beside it when something else is there.
    pub(super) fn plus_place<'a>(&self, board: &'a core_model::canvas::Board) -> Option<(&'a Id, egui::Rect)> {
        let lens = self.lens.filter(|l| l.zoom > 0.3)?;
        let quiet = self.gesture.is_idle() && self.typing.is_none() && self.ask.is_none() && self.tool == Tool::Select;
        let node = self.only_node(board).filter(|n| quiet && n.is_topic() && !n.locked)?;
        let rect = lens.rect(node.rect());
        let away = PLUS_GAP + PLUS / 2.0;
        let beside = if self.index.children.get(&node.id).is_some_and(|c| !c.is_empty()) { away + 24.0 } else { away };
        let under = rect.center_bottom() + vec2(0.0, away);
        let right = rect.right_center() + vec2(beside, 0.0);
        let left = rect.left_center() - vec2(beside, 0.0);
        let over = rect.center_top() - vec2(0.0, away);
        let places = match self.index.direction(&node.id) {
            TreeDirection::Down => [rect.right_center() + vec2(away, 0.0), rect.left_center() - vec2(away, 0.0), over],
            TreeDirection::Both if matches!(node.kind, Kind::Topic { left: true, .. }) => [under, left, over],
            _ => [under, right, over],
        };
        let places = places.map(|center| egui::Rect::from_center_size(center, vec2(PLUS, PLUS)));
        let area = lens.area.shrink(2.0);
        let near = lens.world_rect(rect.expand(PLUS + beside));
        let others = in_view(board, &self.index, &self.overlay, near);
        let free = |place: &&egui::Rect| {
            let covers = |n: &&Node| n.id != node.id && !n.is_group() && lens.rect(n.rect()).intersects(**place);
            area.contains_rect(**place) && !others.iter().any(covers)
        };
        let place = places.iter().find(free).or_else(|| places.iter().find(|p| area.contains_rect(**p)))?;
        Some((&node.id, *place))
    }

    fn plus_button(&mut self, shell: &mut Shell, ctx: &egui::Context, topic: &Id, place: egui::Rect) -> egui::Rect {
        let mut clicked = false;
        let rect = over(ctx, "add topic", (place.min, Align2::LEFT_TOP), place.expand(1.0), |ui| {
            let t = theme();
            let (rect, response) = ui.allocate_exact_size(place.size(), Sense::click());
            response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Add a topic below"));
            let fill = if response.hovered() { t.hover } else { t.menu };
            crate::theme::raise(ui.painter(), rect, (PLUS / 2.0) as u8, fill, Level::Two);
            icons::paint(ui.painter(), "plus", rect.center(), 15.0, t.text, false);
            focus_ring(ui, &response, rect, (PLUS / 2.0) as u8);
            clicked = response.on_hover_text("Add a topic below  Tab").clicked();
        });
        if clicked {
            self.add_topic(shell, topic, false);
        }
        rect
    }

    fn color_tool(&mut self, ui: &mut Ui, shell: &mut Shell, now: Tint) {
        if self.area().width() >= COLORS {
            if let Some(tint) = colors(ui, now) {
                self.paint(shell, tint);
            }
            return divider(ui);
        }
        let button = color_button(ui, now, SIDE, "Color");
        let mut tint = now;
        if popover(&button, 262.0, |ui| tint_choice(ui, &mut tint)) == Some(true) {
            self.paint(shell, tint);
        }
    }

    fn node_tools(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let Some(board) = self.board(shell) else { return };
        let nodes: Vec<Node> = self.chosen(board).cloned().collect();
        let Some(first) = nodes.first().cloned() else { return };
        let small = |icon, label| IconBtn::new(icon, label).sized(SIDE, 17.0);
        if nodes.iter().all(|n| n.locked) {
            if small("unlock", "Unlock").show(ui).clicked() {
                self.lock(shell, false);
            }
            return;
        }
        if nodes.iter().any(|n| !matches!(n.kind, Kind::Image { .. })) {
            self.color_tool(ui, shell, first.tint);
        }
        if nodes.len() == 1 {
            self.one_node(ui, shell, &first);
            self.connect_and_write(ui, shell, &first);
        } else {
            let align = small("align-left", "Align and arrange").show(ui);
            open_menu(&align, 232.0, |ui| self.align_menu(ui, shell));
        }
        if nodes.len() > 1 && small("group", "Group").keys("Ctrl+G").show(ui).clicked() {
            self.group(shell);
        }
        let more = small("more", "More").show(ui);
        open_menu(&more, 246.0, |ui| self.thing_menu(ui, shell));
    }

    /// A shape has its own buttons in place of these.
    fn connect_and_write(&mut self, ui: &mut Ui, shell: &mut Shell, node: &Node) {
        let small = |icon, label| IconBtn::new(icon, label).sized(SIDE, 17.0);
        if matches!(node.kind, Kind::Shape { .. } | Kind::Ink { .. } | Kind::Group { .. } | Kind::Image { .. }) {
            return;
        }
        if small("connector", "Draw a connector").keys("A").show(ui).clicked() {
            self.use_tool(Tool::Connector, false);
        }
        let writes = matches!(node.kind, Kind::Topic { .. } | Kind::Sticky { .. } | Kind::Card { .. });
        if writes && small("edit", "Edit the text").show(ui).clicked() {
            let empty = node.kind.text().is_none_or(|text| text.trim().is_empty());
            let part = if empty && matches!(node.kind, Kind::Card { .. }) { Part::Title } else { Part::Text };
            self.type_in(shell, &node.id, part, false);
        }
    }

    fn one_node(&mut self, ui: &mut Ui, shell: &mut Shell, node: &Node) {
        let small = |icon, label| IconBtn::new(icon, label).sized(SIDE, 17.0);
        match &node.kind {
            Kind::Text { size, .. } => {
                let button = small("text", "Text size").show(ui);
                open_menu(&button, 170.0, |ui| {
                    for other in TextSize::ALL {
                        if Item::new(size_label(other)).checked(other == *size).show(ui) {
                            self.set_text_size(shell, other);
                        }
                    }
                });
            }
            Kind::Shape { shape, filled, .. } => {
                let button = shape_button(ui, *shape, "Shape", "", SIDE, false);
                open_menu(&button, 190.0, |ui| menu::shapes(self, ui, shell, *shape, *filled));
            }
            Kind::Topic { .. } => {
                let button = small("mindmap", "Map").show(ui);
                open_menu(&button, 226.0, |ui| self.map_menu(ui, shell, &node.id));
            }
            _ => {}
        }
        if can_align_text(&node.kind) {
            let now = menu::TEXT_ALIGN.into_iter().find(|(to, ..)| *to == node.text_align());
            let button = small(now.map_or("text-left", |(_, icon, _)| icon), "Align text").show(ui);
            open_menu(&button, 190.0, |ui| {
                for (to, icon, label) in menu::TEXT_ALIGN {
                    if Item::new(label).icon(icon).checked(to == node.text_align()).show(ui) {
                        self.set_text_align(shell, to);
                    }
                }
            });
        }
        let opens = matches!(node.kind, Kind::Item { .. } | Kind::Link { .. });
        if opens && small("external", "Open").keys("Enter").show(ui).clicked() {
            self.open_thing(shell, &node.id, None);
        }
        let plain_group = matches!(&node.kind, Kind::Group { title } if title.trim().is_empty());
        if plain_group && small("ungroup", "Ungroup").keys("Ctrl+Shift+G").show(ui).clicked() {
            self.ungroup(shell);
        }
    }

    fn wire_tools(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let Some(edge) = self.board(shell).and_then(|b| self.only_edge(b)).cloned() else { return };
        self.color_tool(ui, shell, edge.tint);
        for (route, label) in menu::ROUTES {
            let (rect, response) = ui.allocate_exact_size(vec2(SIDE, SIDE), Sense::click());
            let on = edge.route == route;
            response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, label));
            if on || response.hovered() {
                ui.painter().rect_filled(rect, 7, if on { theme().chosen } else { theme().hover });
            }
            route_picture(ui, rect, route);
            focus_ring(ui, &response, rect, 7);
            if response.on_hover_text(label).clicked() {
                self.update_wires(shell, |e| e.route = route);
            }
        }
        divider(ui);
        let toggle = |on: bool| if on { Head::None } else { Head::Arrow };
        let (start, end) = (edge.start != Head::None, edge.end != Head::None);
        let small = |icon, label| IconBtn::new(icon, label).sized(SIDE, 17.0);
        if small("arrow-left", "Arrow at the start").on(start).show(ui).clicked() {
            self.update_wires(shell, |e| e.start = toggle(start));
        }
        if small("arrow-right", "Arrow at the end").on(end).show(ui).clicked() {
            self.update_wires(shell, |e| e.end = toggle(end));
        }
        if small("text", "Label").keys("Enter").show(ui).clicked() {
            self.type_in(shell, &edge.id, super::words::Part::Label, true);
        }
        divider(ui);
        let more = small("more", "More").show(ui);
        open_menu(&more, 236.0, |ui| self.wire_menu(ui, shell));
    }

    pub(super) fn first_tint(&self, shell: &Shell, id: &Id) -> Tint {
        self.board(shell).and_then(|b| b.node(id)).map_or(Tint::Neutral, |n| n.tint)
    }
}

/// How a connector runs, as a small drawing.
fn route_picture(ui: &Ui, rect: egui::Rect, route: Route) {
    let line = Stroke::new(1.6, theme().soft);
    let (a, b) = (rect.center() + vec2(-8.0, 5.0), rect.center() + vec2(8.0, -5.0));
    let points = match route {
        Route::Straight => vec![a, b],
        Route::Elbow => vec![a, pos2(rect.center().x, a.y), pos2(rect.center().x, b.y), b],
        Route::Curve => (0..=12)
            .map(|n| {
                let part = n as f32 / 12.0;
                let eased = part * part * (3.0 - 2.0 * part);
                pos2(egui::lerp(a.x..=b.x, part), egui::lerp(a.y..=b.y, eased))
            })
            .collect(),
    };
    ui.painter().line(points, line);
}
