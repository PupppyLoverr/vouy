//! Everything about the chosen object, or about the canvas when nothing is chosen.

use super::actions::{can_align_text, web_address};
use super::live::{count, look_up};
use super::menu::{align_buttons, text_align_buttons};
use super::view::{CanvasView, MOST_IN_TITLE, kind_label};
use crate::kit::{
    Btn, Field, Item, Row, Txt, checkbox, scroll, segmented, select, space, submitted, tint_choice, toggle,
};
use crate::parts::named;
use crate::route::icon_of;
use crate::shell::Shell;
use crate::theme::theme;
use core_model::canvas::{Edge, Kind, Node, TextSize};
use core_model::projects::Tint;
use core_model::{Actor, Id, Ref, RefKind};
use eframe::egui;
use egui::{Align, Layout, Ui, vec2};
use jiff::Timestamp;

const STEPS_SHOWN: usize = 40;

/// The name of a part of the details, with room over it.
fn part(ui: &mut Ui, label: &str) {
    space(ui, 8.0);
    Txt::detail(label).medium().muted().show(ui);
}

/// "Just now", "12 min ago", "Yesterday".
pub fn age(shell: &Shell, at: Timestamp) -> String {
    let seconds = shell.now.as_second() - at.as_second();
    match seconds {
        ..60 => "Just now".into(),
        60..3_600 => format!("{} min ago", seconds / 60),
        3_600..21_600 => format!("{} h ago", seconds / 3_600),
        _ => core_model::time::friendly_date(core_model::time::local(at).date(), shell.today),
    }
}

fn quiet(ui: &mut Ui, text: impl Into<String>) {
    Txt::new(text).size(12.5).muted().line(18.0).show(ui);
}

impl CanvasView {
    /// The words over the details.
    pub(super) fn inspect_bar(&mut self, ui: &mut Ui, shell: &Shell) {
        let Some(board) = self.board(shell) else { return };
        let node = self.only_node(board);
        let title = match (node, self.selected.len(), self.wires.len()) {
            (Some(node), ..) => kind_label(&node.kind).to_string(),
            (_, 0, 0) => "About this canvas".into(),
            (_, 0, 1) => "Connector".into(),
            (_, n, 0) => count(n, "object"),
            (_, 0, w) => count(w, "connector"),
            (_, n, w) => format!("{} and {}", count(n, "object"), count(w, "connector")),
        };
        Txt::control(title).show(ui);
        if node.is_some_and(|n| n.locked) {
            Txt::detail("Locked").show(ui);
        }
    }

    pub(super) fn inspect(&mut self, ui: &mut Ui, shell: &mut Shell) {
        scroll(ui, "canvas inspector", |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.set_width(ui.available_width() - 4.0);
            let Some(board) = self.board(shell) else { return };
            let node = self.only_node(board).cloned();
            let edge = self.only_edge(board).cloned();
            match (node, edge) {
                (Some(node), _) => self.about_node(ui, shell, &node),
                (_, Some(edge)) => self.about_edge(ui, shell, &edge),
                _ if !self.is_choosing_nothing() => self.about_many(ui, shell),
                _ => self.about_canvas(ui, shell),
            }
            space(ui, 24.0);
        });
    }

    // One object

    fn about_node(&mut self, ui: &mut Ui, shell: &mut Shell, node: &Node) {
        self.note_seen(shell, &node.id);
        if !node.locked {
            self.words_of(ui, shell, node);
        }
        self.special(ui, shell, node);
        if !matches!(node.kind, Kind::Image { .. }) {
            part(ui, "Color");
            self.color_row(ui, shell, node.tint);
        }
        if can_align_text(&node.kind) && !node.locked {
            part(ui, "Text");
            ui.horizontal(|ui| text_align_buttons(self, ui, shell, Some(node.text_align())));
        }
        self.place_of(ui, shell, node);
        self.linked(ui, shell, node);
        self.connected(ui, shell, &node.id);
        space(ui, 8.0);
        changed_by(ui, shell, &node.by, node.updated);
    }

    fn color_row(&mut self, ui: &mut Ui, shell: &mut Shell, now: Tint) {
        let mut tint = now;
        if tint_choice(ui, &mut tint) {
            self.paint(shell, tint);
        }
    }

    /// The words of an object in fields. Every change is on the canvas at once.
    fn words_of(&mut self, ui: &mut Ui, shell: &mut Shell, node: &Node) {
        let field = |part: &'static str| ("canvas words", node.id.as_str(), part);
        let mut new = node.clone();
        let mut changed = false;
        match &mut new.kind {
            Kind::Card { title, text } => {
                changed |= Field::new(field("title"), "Title").show(ui, title).changed();
                changed |= Field::new(field("text"), "Text").rows(4).show(ui, text).changed();
            }
            Kind::Link { url, title } => {
                changed |= Field::new(field("title"), "Title").show(ui, title).changed();
                let mut address = self.draft_of(node, url);
                let response = address_field(&node.id).show(ui, &mut address);
                if response.changed() {
                    self.address = Some((node.id.clone(), address));
                }
                if given_up(ui, &response) {
                    self.address = None;
                }
            }
            Kind::Group { title } => {
                let hint = "Name, to make it a frame";
                changed |= Field::new(field("title"), hint).name("Name of the frame").show(ui, title).changed();
            }
            Kind::Image { alt, .. } => {
                changed |= Field::new(field("alt"), "What the image shows").show(ui, alt).changed();
            }
            Kind::Topic { .. } => {
                let mut text = node.kind.text().unwrap_or("").to_string();
                if Field::new(field("text"), "Topic").rows(2).show(ui, &mut text).changed() {
                    self.write_topic(shell, &node.id, &text);
                }
            }
            Kind::Sticky { text } | Kind::Text { text, .. } | Kind::Shape { text, .. } => {
                changed |= Field::new(field("text"), "Text").rows(3).show(ui, text).changed();
            }
            Kind::Item { .. } | Kind::Ink { .. } => {}
        }
        if changed {
            let ctx = shell.ctx.clone();
            self.edit_joined(shell, "Edit text", Some("typing"), |d| {
                d.update(&node.id, |n| {
                    n.kind = new.kind;
                    super::typing::grow(&ctx, n, node.h, false);
                });
            });
        }
    }

    fn draft_of(&self, node: &Node, url: &str) -> String {
        match &self.address {
            Some((id, text)) if *id == node.id => text.clone(),
            _ => url.to_string(),
        }
    }

    /// Settings that only this kind of object has.
    fn special(&mut self, ui: &mut Ui, shell: &mut Shell, node: &Node) {
        match &node.kind {
            Kind::Item { target, title } => {
                space(ui, 2.0);
                linked_row(ui, shell, target, title);
            }
            Kind::Link { .. } => {
                if Btn::secondary("Open in the browser").icon("external").small().show(ui).clicked() {
                    self.open_thing(shell, &node.id, None);
                }
            }
            Kind::Text { size, .. } => {
                part(ui, "Size of the text");
                let mut now = *size;
                let choices = TextSize::ALL.map(|s| (s, super::bars::size_label(s)));
                if segmented(ui, &mut now, &choices) {
                    self.set_text_size(shell, now);
                }
            }
            Kind::Shape { shape, filled, .. } => {
                part(ui, "Shape");
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if let Some(other) = super::bars::shape_choice(ui, *shape) {
                        self.set_shape(shell, other);
                    }
                });
                let mut on = *filled;
                setting(ui, "Filled", |ui| {
                    if toggle(ui, &mut on, "Filled").clicked() {
                        self.update_nodes(shell, "Change", |n| {
                            if let Kind::Shape { filled, .. } = &mut n.kind {
                                *filled = on;
                            }
                        });
                    }
                });
            }
            Kind::Topic { .. } => self.about_topic(ui, shell, node),
            _ => {}
        }
    }

    fn about_topic(&mut self, ui: &mut Ui, shell: &mut Shell, node: &Node) {
        let below = self.index.branch_of(&node.id).len() - 1;
        quiet(ui, if below == 0 { "No topics below".into() } else { format!("{} below", count(below, "topic")) });
        part(ui, "Map");
        let button = crate::kit::Btn::secondary("Layout of the map").icon("mindmap").small().show(ui);
        crate::kit::menu(&button, 226.0, |ui| self.map_menu(ui, shell, &node.id));
    }

    fn place_of(&mut self, ui: &mut Ui, shell: &mut Shell, node: &Node) {
        part(ui, "Position and size");
        let free = !node.locked;
        let sized = free && !matches!(node.kind, Kind::Topic { .. });
        let half = (ui.available_width() - 8.0) / 2.0;
        let names = [("X", "Position from the left"), ("Y", "Position from the top"), ("W", "Width"), ("H", "Height")];
        for (row, pair) in names.chunks(2).enumerate() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (n, (short, name)) in pair.iter().enumerate() {
                    let on = if row == 0 { free } else { sized };
                    self.number(ui, node, row * 2 + n, (short, name), half, on);
                }
            });
        }
        if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            self.keep_fields(shell, false);
        }
    }

    /// Takes over what was typed in fields that nobody types in any more.
    pub(super) fn keep_fields(&mut self, shell: &mut Shell, all: bool) {
        // The inspector gives up what is left with Escape.
        if !all && shell.ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            return;
        }
        let is_left = |id: egui::Id| all || !shell.ctx.memory(|m| m.has_focus(id));
        let number = self.number.take_if(|(id, at, _)| is_left(number_field(id, *at).id()));
        let address = self.address.take_if(|(id, _)| is_left(address_field(id).id()));
        let tag = if is_left(tag_field().id()) { std::mem::take(&mut self.tag) } else { String::new() };
        if let Some((id, at, text)) = number {
            self.set_place(shell, &id, at, &text);
        }
        if let Some((id, text)) = address {
            self.set_address(shell, &id, &text);
        }
        self.add_tag(shell, &tag);
    }

    fn set_place(&mut self, shell: &mut Shell, id: &Id, at: usize, text: &str) {
        let Some(node) = self.board(shell).and_then(|b| b.node(id)).filter(|n| !n.locked).cloned() else { return };
        let mut place = [node.x, node.y, node.w, node.h];
        let new = text.trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite());
        let (Some(new), Some(old)) = (new, place.get_mut(at)) else { return };
        if text == shown(*old) {
            return;
        }
        *old = new;
        let [x, y, w, h] = place;
        self.edit(shell, "Change place", |d| {
            let ids = core_model::canvas::mind::with_branch(d, id);
            if (x, y) != (node.x, node.y) {
                super::tree::keep_places(d, &ids);
                core_model::canvas::layout::translate(d, &ids, x - node.x, y - node.y);
            }
            d.update(id, |n| (n.w, n.h) = (w.max(8.0), h.max(8.0)));
        });
    }

    fn set_address(&mut self, shell: &mut Shell, id: &Id, text: &str) {
        let Some(new) = web_address(text) else { return shell.toasts.error("This is not a web address.") };
        self.edit(shell, "Change address", |d| {
            d.update(id, |n| {
                if let Kind::Link { url, .. } = &mut n.kind {
                    *url = new;
                }
            })
        });
    }

    fn add_tag(&mut self, shell: &mut Shell, text: &str) {
        let tag = text.trim().trim_start_matches('#').to_string();
        let is_new = self.board(shell).is_some_and(|b| !b.info().tags.contains(&tag));
        if is_new && !tag.is_empty() {
            self.edit(shell, "Add tag", |d| d.info(|i| i.tags.push(tag)));
        }
    }

    /// A field for a number, which counts when the field is left.
    fn number(&mut self, ui: &mut Ui, node: &Node, at: usize, names: (&str, &str), width: f32, enabled: bool) {
        let now = [node.x, node.y, node.w, node.h].get(at).copied().unwrap_or_default();
        let mut text = match &self.number {
            Some((id, of, text)) if (id, *of) == (&node.id, at) => text.clone(),
            _ => shown(now),
        };
        let row = ui.allocate_ui_with_layout(vec2(width, 32.0), Layout::left_to_right(Align::Center), |ui| {
            let add = |ui: &mut Ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (rect, _) = ui.allocate_exact_size(vec2(12.0, 32.0), egui::Sense::hover());
                Txt::new(names.0).size(12.0).faint().paint_in(ui, rect);
                number_field(&node.id, at).name(names.1).width(width - 18.0).show(ui, &mut text)
            };
            ui.add_enabled_ui(enabled, add).inner
        });
        if row.inner.changed() {
            self.number = Some((node.id.clone(), at, text));
        }
        if given_up(ui, &row.inner) {
            self.number = None;
        }
    }

    /// Tasks and pages made from an object.
    fn linked(&mut self, ui: &mut Ui, shell: &mut Shell, node: &Node) {
        let canvas = self.id.clone();
        let links: Vec<_> = node.links.iter().filter(|l| shell.ws.title_of(l).is_some()).collect();
        if links.is_empty() {
            let has_words = !matches!(node.kind, Kind::Ink { .. } | Kind::Image { .. } | Kind::Item { .. });
            if has_words && canvas.is_some() {
                space(ui, 4.0);
                if Btn::secondary("Make a task").icon("tasks").small().show(ui).clicked() {
                    self.make_tasks(shell);
                }
            }
            return;
        }
        part(ui, "Made from this");
        for link in links {
            linked_row(ui, shell, link, "");
        }
    }

    fn connected(&mut self, ui: &mut Ui, shell: &mut Shell, id: &Id) {
        let Some(board) = self.board(shell) else { return };
        let others: Vec<(Id, String, String)> = board
            .edges_of(id)
            .filter_map(|edge| {
                let from = edge.from.node() == Some(id);
                let other = if from { edge.to.node() } else { edge.from.node() }?;
                let node = board.node(other)?;
                Some((other.clone(), self.name_of(node), edge.label.clone()))
            })
            .collect();
        if others.is_empty() {
            return;
        }
        part(ui, "Connected to");
        let mut go = None;
        for (other, name, label) in others.iter().take(12) {
            let row = Row::new(("connected", other), name).height(30.0).pad(8.0).show(ui, |ui, _| {
                Txt::new(name).one_line().show(ui);
                if !label.is_empty() {
                    Txt::new(label).size(12.0).faint().one_line().show(ui);
                }
            });
            if row.clicked() {
                go = Some(other.clone());
            }
        }
        if others.len() > 12 {
            quiet(ui, format!("and {} more", others.len() - 12));
        }
        if let Some(other) = go {
            self.reveal(shell, &other);
        }
    }

    // A connector

    fn about_edge(&mut self, ui: &mut Ui, shell: &mut Shell, edge: &Edge) {
        self.note_seen(shell, &edge.id);
        let mut label = edge.label.clone();
        if Field::new(("canvas label", edge.id.as_str()), "Label").show(ui, &mut label).changed() {
            self.edit_joined(shell, "Edit label", Some("typing"), |d| d.update_edge(&edge.id, |e| e.label = label));
        }
        part(ui, "Line");
        let mut route = edge.route;
        let choices = [
            (core_model::canvas::Route::Curve, "Curved"),
            (core_model::canvas::Route::Straight, "Straight"),
            (core_model::canvas::Route::Elbow, "Corners"),
        ];
        if segmented(ui, &mut route, &choices) {
            self.update_wires(shell, |e| e.route = route);
        }
        let mut dashed = edge.dashed;
        setting(ui, "Dashed", |ui| {
            if toggle(ui, &mut dashed, "Dashed").clicked() {
                self.update_wires(shell, |e| e.dashed = dashed);
            }
        });
        for (name, start) in [("Start", true), ("End", false)] {
            let mut head = if start { edge.start } else { edge.end };
            use core_model::canvas::Head;
            setting(ui, name, |ui| {
                if segmented(ui, &mut head, &[(Head::None, "None"), (Head::Arrow, "Arrow"), (Head::Dot, "Dot")]) {
                    self.update_wires(shell, |e| if start { e.start = head } else { e.end = head });
                }
            });
        }
        part(ui, "Color");
        self.color_row(ui, shell, edge.tint);
        let ends: Vec<(Id, String)> = [&edge.from, &edge.to]
            .into_iter()
            .filter_map(|end| self.board(shell)?.node(end.node()?))
            .map(|n| (n.id.clone(), self.name_of(n)))
            .collect();
        if !ends.is_empty() {
            part(ui, "Between");
        }
        for (n, (id, name)) in ends.iter().enumerate() {
            let row = Row::new(("end", n, id), name).height(30.0).pad(8.0);
            if row.show(ui, |ui, _| drop(Txt::new(name).one_line().show(ui))).clicked() {
                self.reveal(shell, id);
            }
        }
        space(ui, 8.0);
        changed_by(ui, shell, &edge.by, edge.updated);
    }

    // Several objects

    fn about_many(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let nodes = self.selected.len();
        part(ui, "Color");
        self.color_row(ui, shell, self.paint_now(shell));
        if nodes < 2 {
            return;
        }
        part(ui, "Align");
        align_buttons(self, ui, shell);
        space(ui, 8.0);
        let arrange = Btn::secondary("Tidy up").icon("tidy").small().show(ui);
        crate::kit::menu(&arrange, 232.0, |ui| self.align_menu(ui, shell));
        space(ui, 6.0);
        if Btn::secondary("Make tasks").icon("tasks").small().show(ui).clicked() {
            self.make_tasks(shell);
        }
        if Btn::secondary("Make a note").icon("notes").small().show(ui).clicked() {
            self.make_note(shell);
        }
    }

    // The canvas

    fn about_canvas(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let Some(board) = self.board(shell) else { return };
        let info = board.info().clone();
        let (objects, wires) = (board.len(), board.edges().count());
        let steps: Vec<Step> = board
            .log()
            .iter()
            .rev()
            .take(STEPS_SHOWN)
            .map(|l| Step {
                id: l.tx.id.clone(),
                who: l.tx.by.label().to_string(),
                what: l.tx.label.clone(),
                count: l.tx.changes.len(),
                at: l.tx.at,
                reverted: l.reverted,
            })
            .collect();
        let mut title = info.title.clone();
        let field = Field::new(("canvas name", info.id.as_str()), "Untitled canvas").name("Title of the canvas");
        if field.show(ui, &mut title).changed() {
            title.truncate(title.floor_char_boundary(MOST_IN_TITLE));
            self.rename(shell, &title);
        }
        quiet(ui, format!("{}, {}", count(objects, "object"), count(wires, "connector")));
        let mut about = info.description.clone();
        let field = Field::new(("canvas about", info.id.as_str()), "What this canvas is for").rows(2);
        if field.show(ui, &mut about).changed() {
            self.edit_joined(shell, "Describe canvas", Some("about"), |d| d.info(|i| i.description = about));
        }
        part(ui, "Project");
        self.project_choice(ui, shell, info.project.as_ref());
        part(ui, "Tags");
        self.tags(ui, shell, &info.tags);
        part(ui, "What agents did");
        if steps.is_empty() {
            quiet(ui, "Nothing yet. Changes by agents are listed here and can be undone one by one.");
        }
        for step in &steps {
            self.agent_step(ui, shell, step);
        }
        space(ui, 8.0);
        quiet(ui, format!("Created {}", age(shell, info.created).to_lowercase()));
    }

    fn project_choice(&mut self, ui: &mut Ui, shell: &mut Shell, now: Option<&Id>) {
        let t = theme();
        let current = shell.ws.project(now).map(|p| (named(&p.name).to_string(), t.tint(p.color).solid));
        let label = current.as_ref().map_or("No project", |(name, _)| name.as_str());
        let mut chosen: Option<Option<Id>> = None;
        select(ui, Some("folder"), label, current.as_ref().map(|(_, color)| *color), 220.0, |ui| {
            if Item::new("No project").checked(now.is_none()).show(ui) {
                chosen = Some(None);
            }
            for project in shell.ws.projects.items().iter().filter(|p| !p.archived) {
                let item = Item::new(named(&project.name)).dot(t.tint(project.color).solid);
                if item.checked(now == Some(&project.id)).show(ui) {
                    chosen = Some(Some(project.id.clone()));
                }
            }
        });
        if let Some(project) = chosen {
            self.edit(shell, "Change project", |d| d.info(|i| i.project = project));
        }
    }

    fn tags(&mut self, ui: &mut Ui, shell: &mut Shell, tags: &[String]) {
        let mut gone = None;
        if !tags.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                for tag in tags {
                    let response = crate::kit::chip(ui, Some("close"), tag, None, false);
                    if response.on_hover_text("Remove this tag").clicked() {
                        gone = Some(tag.clone());
                    }
                }
            });
        }
        if let Some(gone) = gone {
            self.edit(shell, "Remove tag", |d| d.info(|i| i.tags.retain(|t| *t != gone)));
        }
        let response = tag_field().show(ui, &mut self.tag);
        if given_up(ui, &response) {
            self.tag.clear();
        }
        if submitted(ui, &response) {
            self.keep_fields(shell, false);
            response.request_focus();
        }
    }

    fn agent_step(&mut self, ui: &mut Ui, shell: &mut Shell, step: &Step) {
        let mut undo = false;
        ui.horizontal(|ui| {
            let room = (ui.available_width() - 62.0).max(60.0);
            ui.allocate_ui_with_layout(vec2(room, 38.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(room);
                ui.spacing_mut().item_spacing.y = 1.0;
                Txt::new(&step.what).lines(2).strike(step.reverted).show(ui);
                let detail = format!("{}  ·  {}  ·  {}", step.who, count(step.count, "change"), age(shell, step.at));
                Txt::new(detail).size(12.0).faint().one_line().show(ui);
            });
            if step.reverted {
                Txt::new("Undone").size(12.0).faint().show(ui);
            } else {
                undo = Btn::plain("Undo").small().show(ui).clicked();
            }
        });
        if undo {
            self.revert(shell, std::slice::from_ref(&step.id));
        }
    }
}

fn number_field(id: &Id, at: usize) -> Field<'static> {
    Field::new(("canvas number", id.as_str(), at), "0").size(12.5)
}

fn address_field(id: &Id) -> Field<'static> {
    Field::new(("canvas words", id.as_str(), "url"), "Web address").icon("link")
}

fn tag_field() -> Field<'static> {
    Field::new("canvas tag", "Add a tag").icon("tag").size(12.5)
}

fn shown(value: f64) -> String {
    value.round().to_string()
}

/// Whether the person left the field with Escape.
fn given_up(ui: &Ui, field: &egui::Response) -> bool {
    field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape))
}

struct Step {
    id: Id,
    who: String,
    what: String,
    count: usize,
    at: Timestamp,
    reverted: bool,
}

fn setting(ui: &mut Ui, label: &str, control: impl FnOnce(&mut Ui)) {
    let size = vec2(ui.available_width(), 30.0);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_height(30.0);
        Txt::new(label).soft().one_line().show(ui);
        crate::kit::right(ui, |ui| ui.push_id(label, control));
    });
}

fn changed_by(ui: &mut Ui, shell: &Shell, by: &Actor, at: Timestamp) {
    let when = age(shell, at);
    quiet(ui, format!("Changed by {}, {}", if by.is_agent() { by.label() } else { "you" }, when.to_lowercase()));
}

/// A thing of the workspace that belongs to an object.
fn linked_row(ui: &mut Ui, shell: &mut Shell, target: &Ref, last: &str) {
    let t = theme();
    let live = look_up(shell, target, last);
    let label = format!("{}: {}", target.kind.label(), live.title);
    let mut toggled = false;
    let response = Row::new(("linked", target.id.as_str()), &label).height(42.0).pad(8.0).show(ui, |ui, _| {
        if let Some(done) = live.done {
            let name = if done { "Reopen the task" } else { "Complete the task" };
            toggled = checkbox(ui, done, name, live.color.unwrap_or(t.faint)).clicked();
        } else {
            let (rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::hover());
            let color = live.color.unwrap_or(t.muted);
            crate::icons::paint(ui.painter(), icon_of(target.kind), rect.center(), 16.0, color, false);
        }
        ui.with_layout(Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.add_space(4.0);
            let title = Txt::new(&live.title).medium().strike(live.done == Some(true));
            if live.missing { title.faint() } else { title }.one_line().show(ui);
            let line = Txt::new(&live.line).size(12.0);
            if live.late { line.color(t.danger) } else { line.faint() }.one_line().show(ui);
        });
    });
    if toggled && target.kind == RefKind::Task {
        crate::parts::toggle_done(shell, &target.id);
    } else if response.clicked() && !live.missing {
        shell.open(target);
    }
}
