//! What screen readers hear about a canvas.

use super::camera::Lens;
use super::live::{Lives, count};
use super::view::{CanvasView, EMPTY, desk, kind_label, object_id};
use core_model::Id;
use core_model::canvas::{Board, Edge, Kind, Node};
use eframe::egui;
use egui::accesskit::Rect;
use egui::{Role, Ui};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Far away there are more things than anybody wants to hear about.
const MOST_NAMED: usize = 500;
const MOST_KEPT: usize = 4_000;

/// The words on the objects. Finding them takes too long to do it in every frame.
#[derive(Default)]
pub struct Names {
    kept: HashMap<Id, (u64, Arc<str>)>,
}

impl Names {
    fn words(&mut self, node: &Node, lives: &Lives) -> Arc<str> {
        // The title of a note or a task changes without its object.
        if matches!(node.kind, Kind::Item { .. }) {
            return words_on(node, lives).into();
        }
        if let Some((_, words)) = self.kept.get(&node.id).filter(|(rev, _)| *rev == node.rev) {
            return words.clone();
        }
        if self.kept.len() >= MOST_KEPT {
            self.kept.clear();
        }
        let words: Arc<str> = words_on(node, lives).into();
        self.kept.insert(node.id.clone(), (node.rev, words.clone()));
        words
    }

    /// "Connector from Brief to Offers: yes"
    fn connector(&mut self, board: &Board, edge: &Edge, lives: &Lives) -> String {
        let mut name = String::with_capacity(64);
        name.push_str("Connector");
        for (word, end) in [(" from ", &edge.from), (" to ", &edge.to)] {
            let Some(node) = end.node().and_then(|id| board.node(id)) else { continue };
            let words = self.words(node, lives);
            name.push_str(word);
            if words.is_empty() {
                name.push_str(&kind_label(&node.kind).to_lowercase());
            } else {
                name.push_str(&words);
            }
        }
        let label = edge.label.trim();
        if label.is_empty() { name } else { format!("{name}: {label}") }
    }
}

/// What stands on an object, or nothing when there are no words.
fn words_on(node: &Node, lives: &Lives) -> String {
    match &node.kind {
        Kind::Item { target, title } => lives.get(target).map_or(title.clone(), |l| l.title.clone()),
        _ if node.all_text().trim().is_empty() => String::new(),
        _ => node.title(),
    }
}

/// "Card: Brief", or just "Card" when it has no words.
fn with_kind(node: &Node, words: &str) -> String {
    let kind = kind_label(&node.kind);
    if words.is_empty() { kind.to_string() } else { format!("{kind}: {words}") }
}

fn place_of(rect: egui::Rect) -> Rect {
    let [(x0, y0), (x1, y1)] = [rect.min, rect.max].map(|p| (f64::from(p.x), f64::from(p.y)));
    Rect { x0, y0, x1, y1 }
}

impl CanvasView {
    pub(super) fn name_of(&self, node: &Node) -> String {
        with_kind(node, &words_on(node, &self.lives))
    }

    /// Tells screen readers what is on the canvas and what is chosen.
    pub(super) fn describe(&self, ui: &Ui, board: &Board, nodes: &[&Node], lens: &Lens, names: &mut Names) {
        let ctx = ui.ctx();
        let chosen = self.selected.len() + self.wires.len();
        let state = match chosen {
            0 if board.is_empty() => EMPTY.to_string(),
            0 => count(board.len(), "object"),
            n => format!("{n} selected"),
        };
        let lead = self.selected.first().or(self.wires.first()).filter(|_| chosen == 1).map(object_id);
        let on = ctx.accesskit_node_builder(desk(), |node| {
            node.set_label("Canvas");
            node.set_description(state);
            if let Some(lead) = lead {
                node.set_active_descendant(lead.accesskit_id());
            }
        });
        if on.is_none() {
            return;
        }
        let tell = |id: &Id, name: String, is_chosen: bool, rect: egui::Rect| {
            ctx.accesskit_node_builder(object_id(id), |known| {
                known.set_role(Role::ListItem);
                known.set_label(name);
                known.set_selected(is_chosen);
                known.set_bounds(place_of(rect.intersect(lens.area)));
            });
        };
        let chosen: HashSet<&Id> = self.selected.iter().chain(&self.wires).collect();
        let is_chosen = |id: &Id| chosen.contains(id);
        let near = nodes.iter().take(MOST_NAMED);
        let rest = nodes.iter().skip(MOST_NAMED).filter(|n| is_chosen(&n.id)).take(MOST_NAMED);
        for node in near.chain(rest) {
            let name = with_kind(node, &names.words(node, &self.lives));
            tell(&node.id, name, is_chosen(&node.id), lens.rect(node.rect()));
        }
        // Connectors are named while there are not too many things.
        let mut left = MOST_NAMED.saturating_sub(nodes.len());
        if left == 0 && self.wires.is_empty() {
            return;
        }
        let mut most = MOST_NAMED;
        for wire in self.index.wires_in(lens.visible()) {
            let is_chosen = is_chosen(&wire.edge);
            if most == 0 || (left == 0 && !is_chosen) {
                continue;
            }
            let rect = lens.rect(wire.path.bounds()).expand(4.0);
            let Some(edge) = board.edge(&wire.edge).filter(|_| rect.intersects(lens.area)) else { continue };
            (left, most) = (left.saturating_sub(1), most - 1);
            tell(&edge.id, names.connector(board, edge, &self.lives), is_chosen, rect);
        }
    }
}
