//! The menus of the canvas.

use super::actions::can_align_text;
use super::bars::shape_choice;
use super::view::{CanvasView, Tool, task_of};
use crate::kit::{Item, context, menu_line, menu_title, tint_choice};
use crate::shell::{Cmd, Shell};
use core_model::Id;
use core_model::canvas::layout::{Align, Arrange, Axis};
use core_model::canvas::{Head, Kind, Node, Route, ShapeKind, TextAlign, TextSize, TreeDirection, TreeLayout};
use core_model::projects::Tint;
use core_model::{Ref, RefKind};
use eframe::egui;
use egui::{Key, Response, Ui};

pub const ROUTES: [(Route, &str); 3] =
    [(Route::Curve, "Curved line"), (Route::Straight, "Straight line"), (Route::Elbow, "Line with corners")];

const DIRECTIONS: [(TreeDirection, &str); 3] =
    [(TreeDirection::Both, "To both sides"), (TreeDirection::Right, "To the right"), (TreeDirection::Down, "Down")];

const ALIGN: [(Align, &str, &str); 6] = [
    (Align::Left, "align-left", "Align left"),
    (Align::Center, "align-center", "Align centers"),
    (Align::Right, "align-right", "Align right"),
    (Align::Top, "align-top", "Align top"),
    (Align::Middle, "align-middle", "Align middles"),
    (Align::Bottom, "align-bottom", "Align bottom"),
];

pub const TEXT_ALIGN: [(TextAlign, &str, &str); 3] = [
    (TextAlign::Left, "text-left", "Text on the left"),
    (TextAlign::Center, "text-center", "Text in the middle"),
    (TextAlign::Right, "text-right", "Text on the right"),
];

const ARRANGE: [(Arrange, &str); 5] = [
    (Arrange::Grid, "Grid"),
    (Arrange::Row, "Row"),
    (Arrange::Column, "Column"),
    (Arrange::Flow, "Along the connectors"),
    (Arrange::Organic, "Connected things close together"),
];

/// Buttons for everything that lines up several objects, and their words, in rows.
pub fn align_buttons(view: &mut CanvasView, ui: &mut Ui, shell: &mut Shell) {
    let button = |ui: &mut Ui, icon, label| crate::kit::IconBtn::new(icon, label).sized(31.0, 17.0).show(ui).clicked();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (to, icon, label) in ALIGN {
            if button(ui, icon, label) {
                view.align(shell, to);
            }
        }
    });
    let texts: Vec<TextAlign> = view.board(shell).map_or(Vec::new(), |board| {
        view.chosen(board).filter(|n| can_align_text(&n.kind)).map(Node::text_align).collect()
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if view.selected.len() > 2 {
            if button(ui, "distribute-h", "Equal gaps from left to right") {
                view.distribute(shell, Axis::Horizontal);
            }
            if button(ui, "distribute-v", "Equal gaps from top to bottom") {
                view.distribute(shell, Axis::Vertical);
            }
            // One place stays empty, so the sides of the text stand apart.
            ui.add_space(31.0);
        }
        if let Some(first) = texts.first() {
            text_align_buttons(view, ui, shell, Some(*first).filter(|f| texts.iter().all(|t| t == f)));
        }
    });
}

/// Buttons for the sides that the lines of a text can stand on.
pub fn text_align_buttons(view: &mut CanvasView, ui: &mut Ui, shell: &mut Shell, now: Option<TextAlign>) {
    ui.spacing_mut().item_spacing.x = 2.0;
    for (to, icon, label) in TEXT_ALIGN {
        let button = crate::kit::IconBtn::new(icon, label).sized(31.0, 17.0).on(now == Some(to));
        if button.show(ui).clicked() {
            view.set_text_align(shell, to);
        }
    }
}

pub fn shapes(view: &mut CanvasView, ui: &mut Ui, shell: &mut Shell, now: ShapeKind, filled: bool) {
    if let Some(shape) = ui.horizontal(|ui| shape_choice(ui, now)).inner {
        view.set_shape(shell, shape);
    }
    menu_line(ui);
    if Item::new("Filled").checked(filled).show(ui) {
        view.update_nodes(shell, "Change", |n| {
            if let Kind::Shape { filled: old, .. } = &mut n.kind {
                *old = !filled;
            }
        });
    }
}

/// Puts a canvas under the favorites of the sidebar, or takes it away.
pub fn favorite_item(ui: &mut Ui, shell: &mut Shell, id: &Id) {
    let target = Ref::new(RefKind::Canvas, id.clone());
    let kept = shell.is_favorite(&target);
    let label = if kept { "Remove from favorites" } else { "Add to favorites" };
    if Item::new(label).icon("star").show(ui) {
        shell.set_favorite(&target, !kept);
    }
}

impl CanvasView {
    pub(super) fn set_shape(&mut self, shell: &mut Shell, shape: ShapeKind) {
        self.defaults.shape = shape;
        self.update_nodes(shell, "Change", |n| {
            if let Kind::Shape { shape: old, .. } = &mut n.kind {
                *old = shape;
            }
        });
    }

    pub(super) fn context_menu(&mut self, response: &Response, shell: &mut Shell) {
        if !self.gesture.is_idle() {
            return;
        }
        if response.secondary_clicked() && self.typing.is_some() {
            self.finish_typing(shell);
        }
        let by_key = shell.ctx.input(|i| i.key_pressed(Key::F10) || i.key_pressed(Key::Menu));
        if by_key && self.has_keyboard(&shell.ctx) {
            self.take_keyboard(shell);
            self.menu_at = (self.camera.x, self.camera.y);
        }
        let width = 246.0;
        context(response, width, |ui| {
            if !self.selected.is_empty() {
                self.thing_menu(ui, shell);
            } else if !self.wires.is_empty() {
                self.wire_menu(ui, shell);
            } else {
                self.empty_menu(ui, shell);
            }
        });
    }

    /// The menu on the empty canvas.
    fn empty_menu(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let at = self.menu_at;
        if Item::new("Paste").icon("paste").keys("Ctrl+V").show(ui) {
            self.paste_at = Some(at);
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            self.take_keyboard(shell);
        }
        menu_line(ui);
        let things = [
            (Tool::Card, "card", "Card", "C"),
            (Tool::Sticky, "sticky", "Sticky note", "S"),
            (Tool::Text, "text", "Text", "T"),
            (Tool::Shape, "shape", "Shape", "R"),
            (Tool::Frame, "frame", "Frame", "F"),
            (Tool::Mind, "mindmap", "Mind map", "M"),
        ];
        for (tool, icon, label, keys) in things {
            if Item::new(label).icon(icon).keys(keys).show(ui) {
                self.make(shell, tool, at, None);
            }
        }
        if Item::new("Image").icon("image").show(ui) {
            self.ask_images(shell, Some(at));
        }
        if Item::new("Web link").icon("link").show(ui) {
            self.ask_link(shell, Some(at));
        }
        if Item::new("Note, task, event or project").icon("search").show(ui) {
            self.ask_reference(shell, Some(at));
        }
        menu_line(ui);
        if Item::new("Select all").icon("select").keys("Ctrl+A").show(ui) {
            self.select_all(shell);
        }
        if Item::new("Show everything").icon("fit").keys("Shift+1").show(ui) {
            self.fit(shell, None);
        }
        self.view_items(ui, shell);
    }

    /// What can be done with the chosen objects.
    pub(super) fn thing_menu(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let Some(board) = self.board(shell) else { return };
        let nodes: Vec<Node> = self.chosen(board).cloned().collect();
        let Some(first) = nodes.first() else { return };
        let (one, locked) = (nodes.len() == 1, nodes.iter().all(|n| n.locked));
        if locked {
            if Item::new("Unlock").icon("unlock").keys("Ctrl+Shift+L").show(ui) {
                self.lock(shell, false);
            }
            if Item::new("Copy").icon("copy").keys("Ctrl+C").show(ui) {
                self.copy(shell);
            }
            return;
        }
        let mut tint = first.tint;
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            ui.spacing_mut().item_spacing.x = 0.0;
            if tint_choice(ui, &mut tint) {
                self.paint(shell, tint);
                ui.close();
            }
        });
        if one {
            self.look_of_one(ui, shell, first);
        } else {
            align_buttons(self, ui, shell);
        }
        menu_line(ui);
        if one {
            self.one_thing_menu(ui, shell, first);
        }
        if Item::new("Cut").icon("cut").keys("Ctrl+X").show(ui) {
            self.cut(shell);
        }
        if Item::new("Copy").icon("copy").keys("Ctrl+C").show(ui) {
            self.copy(shell);
        }
        if Item::new("Duplicate").icon("duplicate").keys("Ctrl+D").show(ui) {
            self.duplicate(shell);
        }
        menu_line(ui);
        if !one && Item::new("Connect").icon("connector").keys("Shift+A").show(ui) {
            self.connect_chosen(shell);
        }
        if !one && Item::new("Group").icon("group").keys("Ctrl+G").show(ui) {
            self.group(shell);
        }
        if nodes.iter().any(Node::is_group) && Item::new("Ungroup").icon("ungroup").keys("Ctrl+Shift+G").show(ui) {
            self.ungroup(shell);
        }
        if Item::new("Bring to front").icon("front").keys("Ctrl+]").show(ui) {
            self.order(shell, true);
        }
        if Item::new("Send to back").icon("back").keys("Ctrl+[").show(ui) {
            self.order(shell, false);
        }
        if Item::new("Lock").icon("lock").keys("Ctrl+Shift+L").show(ui) {
            self.lock(shell, true);
        }
        menu_line(ui);
        let words = nodes.iter().any(|n| !matches!(n.kind, Kind::Ink { .. } | Kind::Image { .. }));
        let tasks = nodes.iter().any(|n| task_of(n).is_none()) && words;
        if tasks && Item::new(if one { "Make a task" } else { "Make tasks" }).icon("tasks").show(ui) {
            self.make_tasks(shell);
        }
        if words && Item::new("Make a note").icon("notes").show(ui) {
            self.make_note(shell);
        }
        if words && Item::new("Copy as text").icon("text").show(ui) {
            self.copy_text(shell);
        }
        if Item::new("Export as SVG").icon("export").show(ui) {
            self.export_svg(shell);
        }
        if Item::new("Export as a canvas").icon("export").show(ui) {
            self.export_chosen(shell);
        }
        menu_line(ui);
        if Item::new("Delete").icon("trash").keys("Del").danger().show(ui) {
            self.remove_chosen(shell);
        }
    }

    /// Rows of buttons for how one object looks.
    fn look_of_one(&mut self, ui: &mut Ui, shell: &mut Shell, node: &Node) {
        if let Kind::Shape { shape, .. } = node.kind
            && let Some(other) = ui.horizontal(|ui| shape_choice(ui, shape)).inner
        {
            self.set_shape(shell, other);
        }
        if can_align_text(&node.kind) {
            ui.horizontal(|ui| text_align_buttons(self, ui, shell, Some(node.text_align())));
        }
        if let Kind::Text { size, .. } = node.kind {
            let at = TextSize::ALL.iter().position(|s| *s == size).unwrap_or(0);
            let larger = TextSize::ALL.get(at + 1);
            let smaller = at.checked_sub(1).and_then(|at| TextSize::ALL.get(at));
            for (label, to) in [("Larger text", larger), ("Smaller text", smaller)] {
                if let Some(to) = to
                    && Item::new(label).icon("text").show(ui)
                {
                    self.set_text_size(shell, *to);
                }
            }
        }
    }

    fn one_thing_menu(&mut self, ui: &mut Ui, shell: &mut Shell, node: &Node) {
        match &node.kind {
            Kind::Topic { collapsed, .. } => {
                if Item::new("Add a topic below").icon("subtask").keys("Tab").show(ui) {
                    self.add_topic(shell, &node.id, false);
                }
                if Item::new("Add a topic next to it").icon("plus").keys("Enter").show(ui) {
                    self.add_topic(shell, &node.id, true);
                }
                let has_branch = self.index.children.get(&node.id).is_some_and(|c| !c.is_empty());
                if has_branch {
                    let (label, icon) =
                        if *collapsed { ("Unfold branch", "expand") } else { ("Fold branch", "collapse") };
                    if Item::new(label).icon(icon).keys(".").show(ui) {
                        self.fold(shell, &node.id);
                    }
                    if Item::new("Tidy branch").icon("tidy").show(ui) {
                        self.ask_to_tidy(shell, &node.id, false);
                    }
                }
            }
            Kind::Item { .. } | Kind::Link { .. } => {
                if Item::new("Open").icon("external").keys("Enter").show(ui) {
                    self.open_thing(shell, &node.id, None);
                }
            }
            Kind::Image { .. } | Kind::Ink { .. } => return,
            _ => {
                if Item::new("Edit text").icon("edit").keys("Enter").show(ui) {
                    self.open_thing(shell, &node.id, None);
                }
            }
        }
        menu_line(ui);
    }

    pub(super) fn wire_menu(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let Some(edge) = self.wires.first().and_then(|id| self.board(shell)?.edge(id)).cloned() else { return };
        let mut tint = edge.tint;
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            if tint_choice(ui, &mut tint) {
                self.paint(shell, tint);
                ui.close();
            }
        });
        menu_line(ui);
        for (route, label) in ROUTES {
            if Item::new(label).checked(edge.route == route).show(ui) {
                self.update_wires(shell, |e| e.route = route);
            }
        }
        if Item::new("Dashed").checked(edge.dashed).show(ui) {
            self.update_wires(shell, |e| e.dashed = !edge.dashed);
        }
        menu_line(ui);
        for (label, start) in [("Start", true), ("End", false)] {
            menu_title(ui, label);
            let now = if start { edge.start } else { edge.end };
            for (head, name) in [(Head::None, "Nothing"), (Head::Arrow, "Arrow"), (Head::Dot, "Dot")] {
                if Item::new(name).checked(now == head).show(ui) {
                    self.update_wires(shell, |e| if start { e.start = head } else { e.end = head });
                }
            }
        }
        menu_line(ui);
        if Item::new("Turn around").icon("repeat").show(ui) {
            self.update_wires(shell, |e| std::mem::swap(&mut e.from, &mut e.to));
        }
        if self.wires.len() == 1 && Item::new("Label").icon("text").keys("Enter").show(ui) {
            self.type_in(shell, &edge.id, super::words::Part::Label, true);
        }
        if Item::new("Delete").icon("trash").keys("Del").danger().show(ui) {
            self.remove_chosen(shell);
        }
    }

    pub(super) fn align_menu(&mut self, ui: &mut Ui, shell: &mut Shell) {
        ui.add_space(4.0);
        align_buttons(self, ui, shell);
        menu_line(ui);
        menu_title(ui, "Tidy up as");
        for (how, label) in ARRANGE {
            if Item::new(label).show(ui) {
                self.arrange(shell, how);
            }
        }
    }

    pub(super) fn map_menu(&mut self, ui: &mut Ui, shell: &mut Shell, topic: &Id) {
        let Some((root, layout)) = self.board(shell).and_then(|b| self.map_layout(b, topic)) else { return };
        menu_title(ui, "The map grows");
        for (direction, label) in DIRECTIONS {
            if Item::new(label).checked(layout.direction == direction).show(ui) {
                self.set_map_layout(shell, &root, TreeLayout { direction, auto: true });
            }
        }
        menu_line(ui);
        if Item::new("Keep it tidy").checked(layout.auto).show(ui) {
            self.set_map_layout(shell, &root, TreeLayout { auto: !layout.auto, ..layout });
        }
        if Item::new("Tidy branch").icon("tidy").show(ui) {
            self.ask_to_tidy(shell, topic, false);
        }
        if Item::new("Tidy the whole map").icon("tidy").show(ui) {
            self.ask_to_tidy(shell, topic, true);
        }
    }

    /// The menu in the bar of the window, about the canvas as a whole.
    pub(super) fn canvas_menu(&mut self, ui: &mut Ui, shell: &mut Shell) {
        if Item::new("Find on this canvas").icon("search").keys("Ctrl+F").show(ui) {
            self.open_search(shell);
        }
        if Item::new("Rename").icon("edit").show(ui) {
            self.ask_title(shell);
        }
        if let Some(id) = &self.id {
            favorite_item(ui, shell, id);
        }
        menu_line(ui);
        if Item::new("Make a note").icon("notes").show(ui) {
            self.select(Vec::new());
            self.make_note(shell);
        }
        if Item::new("Copy as text").icon("text").show(ui) {
            self.select(Vec::new());
            self.copy_text(shell);
        }
        if Item::new("Export as SVG").icon("export").show(ui) {
            self.select(Vec::new());
            self.export_svg(shell);
        }
        if Item::new("Export canvas").icon("export").show(ui) {
            self.export_board(shell);
        }
        menu_line(ui);
        if Item::new("Delete").icon("trash").danger().show(ui)
            && let Some(id) = self.id.clone()
        {
            shell.run(Cmd::Delete(vec![Ref::new(RefKind::Canvas, id)]));
        }
    }

    pub(super) fn paint_now(&self, shell: &Shell) -> Tint {
        self.selected.first().map_or(Tint::Neutral, |id| self.first_tint(shell, id))
    }
}
