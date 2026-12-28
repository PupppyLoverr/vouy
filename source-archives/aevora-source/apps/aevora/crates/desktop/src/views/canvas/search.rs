use super::view::CanvasView;
use crate::kit::{Field, IconBtn, Txt};
use crate::shell::Shell;
use core_model::Id;
use core_model::canvas::Board;
use eframe::egui;
use egui::{Key, Modifiers, Ui, vec2};

/// Search among the words on one canvas.
#[derive(Default)]
pub struct Search {
    pub query: String,
    pub matches: Vec<Id>,
    pub at: usize,
    of: Option<(String, u64)>,
    /// The field wants the keyboard as soon as it is there.
    pub grab: bool,
    /// The field had the keyboard in the last frame. The window takes it away
    /// with Escape before the canvas hears about the key.
    pub had_keyboard: bool,
}

impl Search {
    pub fn field() -> egui::Id {
        Field::new("canvas search", "").id()
    }

    /// Finds the matches again when the words or the canvas changed.
    fn refresh(&mut self, board: &Board, names: impl Fn(&Id) -> Option<String>) {
        let now = (self.query.clone(), board.seq());
        if self.of.as_ref() == Some(&now) {
            return;
        }
        let old = self.matches.get(self.at).cloned();
        self.matches = find(board, &self.query, names);
        self.at = old.and_then(|id| self.matches.iter().position(|m| *m == id)).unwrap_or(0);
        self.of = Some(now);
    }
}

/// Everything with these words, in reading order. All words have to be there.
fn find(board: &Board, query: &str, names: impl Fn(&Id) -> Option<String>) -> Vec<Id> {
    let query = query.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let holds = |text: &str| {
        let text = text.to_lowercase();
        words.iter().all(|w| text.contains(w))
    };
    let nodes = board.nodes().filter(|n| holds(&n.all_text()) || names(&n.id).is_some_and(|name| holds(&name)));
    let mut ids = super::clip::reading_order(board, &nodes.map(|n| n.id.clone()).collect::<Vec<_>>());
    let mut edges: Vec<Id> = board.edges().filter(|e| holds(&e.label)).map(|e| e.id.clone()).collect();
    edges.sort();
    ids.extend(edges);
    ids
}

impl CanvasView {
    pub(super) fn search_bar(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let Some(mut search) = self.search.take() else { return };
        let id = Search::field();
        let typing = ui.memory(|m| m.has_focus(id));
        let mut step = 0;
        let mut close = false;
        if typing {
            ui.input_mut(|i| {
                if i.consume_key(Modifiers::SHIFT, Key::Enter) {
                    step = -1;
                } else if i.consume_key(Modifiers::NONE, Key::Enter) {
                    step = 1;
                }
            });
        }
        let changed = ui
            .horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let width = (self.area().width() - 196.0).clamp(90.0, 220.0);
                let field = Field::new("canvas search", "Find on this canvas").icon("search").width(width).size(13.0);
                let response = field.show(ui, &mut search.query);
                if search.grab {
                    response.request_focus();
                    search.grab = ui.is_sizing_pass();
                }
                search.had_keyboard = response.has_focus();
                let changed = response.changed();
                let state = match (search.query.trim().is_empty(), search.matches.len()) {
                    (true, _) => String::new(),
                    (_, 0) => "None".into(),
                    (_, n) => format!("{} of {n}", search.at + 1),
                };
                ui.add_space(6.0);
                ui.allocate_ui_with_layout(vec2(58.0, 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_min_width(58.0);
                    ui.add_space(4.0);
                    Txt::new(state).size(12.0).muted().one_line().show(ui);
                });
                let many = !search.matches.is_empty();
                if IconBtn::new("chevron-up", "Previous match").enabled(many).show(ui).clicked() {
                    step = -1;
                }
                if IconBtn::new("chevron-down", "Next match").enabled(many).show(ui).clicked() {
                    step = 1;
                }
                if IconBtn::new("close", "Close the search").show(ui).clicked() {
                    close = true;
                }
                changed
            })
            .inner;
        if let Some(board) = self.board(shell) {
            search.refresh(board, |id| match board.node(id).map(|n| &n.kind) {
                Some(core_model::canvas::Kind::Item { target, .. }) => shell.name_of(target),
                _ => None,
            });
        }
        let count = search.matches.len();
        if step != 0 && count > 0 {
            search.at = (search.at + count).saturating_add_signed(step) % count;
        }
        let target = search.matches.get(search.at).filter(|_| changed || step != 0).cloned();
        if !close {
            self.search = Some(search);
        } else {
            self.take_keyboard(shell);
        }
        if let Some(target) = target {
            self.reveal(shell, &target);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::Actor;
    use core_model::canvas::{Edge, End, Info, Kind, Node};

    #[test]
    fn matches_come_in_reading_order_and_connectors_last() {
        let mut board = Board::new(Info::new(""));
        let mut d = board.edit(Actor::Human, "Fill");
        let mut put = |text: &str, x: f64, y: f64| d.put(Node::new(Kind::Sticky { text: text.into() }, x, y));
        let low = put("Red apple", 0.0, 500.0);
        let right = put("An APPLE pie", 400.0, 0.0);
        let left = put("apple", 0.0, 0.0);
        let other = put("pear", 800.0, 0.0);
        let mut edge = Edge::new(End::on(other), End::on(low.clone()));
        edge.label = "Apples too".into();
        let edge = d.put_edge(edge);
        d.commit().unwrap();
        assert_eq!(find(&board, "apple", |_| None), [left, right, low.clone(), edge]);
        assert_eq!(find(&board, "red  APPLE", |_| None), [low]);
        assert_eq!(find(&board, "  ", |_| None), Vec::<Id>::new());
    }
}
