//! What agents did on the canvas, and what the person does about it.

use super::live::count;
use super::view::CanvasView;
use crate::kit::{Btn, Txt};
use crate::shell::Shell;
use crate::theme::theme;
use core_model::Id;
use core_model::canvas::{Board, Mark};
use eframe::egui::{Sense, Ui, vec2};
use std::collections::HashSet;

fn mark_of<'a>(board: &'a Board, id: &Id) -> Option<&'a Mark> {
    match board.node(id) {
        Some(node) => node.mark.as_ref(),
        None => board.edge(id)?.mark.as_ref(),
    }
}

/// "Atlas", or "2 agents".
fn who(board: &Board, marked: &[Id]) -> String {
    let mut names: Vec<&str> = marked.iter().filter_map(|id| mark_of(board, id)).map(|m| m.agent.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    match names.as_slice() {
        [only] => (*only).to_string(),
        many => format!("{} agents", many.len()),
    }
}

/// Takes back agent steps, the newest first. Says how many objects went back
/// and how many were kept because they changed since.
pub fn take_back(board: &mut Board, steps: &[Id]) -> (usize, usize) {
    let (mut undone, mut kept) = (0, 0);
    let newest: Vec<Id> = board.log().iter().rev().map(|l| l.tx.id.clone()).filter(|id| steps.contains(id)).collect();
    for step in newest {
        if let Some(done) = board.revert(&step) {
            undone += done.undone;
            kept += done.kept.len();
        }
    }
    (undone, kept)
}

impl CanvasView {
    /// Looking at a thing up close counts as having seen what an agent did.
    pub(super) fn note_seen(&mut self, shell: &mut Shell, id: &Id) {
        if self.index.marked.contains(id)
            && let Some(board) = self.board_mut(shell)
        {
            board.accept(std::slice::from_ref(id));
        }
    }

    pub(super) fn revert(&mut self, shell: &mut Shell, steps: &[Id]) {
        self.finish_typing(shell);
        let Some(board) = self.board_mut(shell) else { return };
        let (undone, kept) = take_back(board, steps);
        shell.toasts.info(match (undone, kept) {
            (0, _) => "Nothing was undone, because everything changed since.".to_string(),
            (_, 0) => format!("Undid {}.", count(undone, "change")),
            (_, 1) => format!("Undid {}. One object was kept because it changed since.", count(undone, "change")),
            _ => format!("Undid {}. {kept} objects were kept because they changed since.", count(undone, "change")),
        });
        self.sync(shell);
    }

    /// Chooses what agents changed and shows all of it.
    fn show_marked(&mut self, shell: &Shell, marked: Vec<Id>) {
        let Some(board) = self.board(shell) else { return };
        let (nodes, wires): (Vec<Id>, Vec<Id>) = marked.into_iter().partition(|id| board.node(id).is_some());
        let known: HashSet<&Id> = wires.iter().collect();
        let lines = self.index.wires.iter().filter(|w| known.contains(&w.edge)).map(|w| w.path.bounds());
        let area = lines.chain(board.bounds(&nodes)).reduce(|a, b| a.union(b));
        (self.selected, self.wires) = (nodes, wires);
        self.fit(shell, area);
    }

    pub(super) fn agent_bar(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let Some(board) = self.board(shell) else { return };
        let marked = self.index.marked.clone();
        let text = format!("{} changed {}", who(board, &marked), count(marked.len(), "thing"));
        let mut steps: Vec<Id> = marked.iter().filter_map(|id| mark_of(board, id)).map(|m| m.tx.clone()).collect();
        steps.sort();
        steps.dedup();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.add_space(8.0);
            let (rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
            crate::icons::paint(ui.painter(), "agent", rect.center(), 16.0, theme().agent, false);
            ui.add_space(3.0);
            let room = (self.area().width() - 214.0).max(40.0);
            let long = Txt::new(&text).medium().one_line();
            if long.galley(ui, f32::INFINITY).size().x <= room {
                long.show(ui);
            } else {
                Txt::new(count(marked.len(), "thing")).medium().one_line().show(ui).on_hover_text(text);
            }
            ui.add_space(6.0);
            if Btn::plain("Show").small().show(ui).clicked() {
                self.show_marked(shell, marked.clone());
            }
            if Btn::plain("Undo").small().show(ui).clicked() {
                self.revert(shell, &steps);
            }
            if Btn::secondary("Keep").small().show(ui).clicked()
                && let Some(board) = self.board_mut(shell)
            {
                board.accept(&marked);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::Actor;
    use core_model::canvas::{Info, Kind, Node};

    #[test]
    fn taking_back_agent_steps_keeps_what_the_person_changed_since() {
        let mut board = Board::new(Info::new(""));
        let add = |board: &mut Board, who: Actor, text: &str| {
            let mut d = board.edit(who, "Add");
            let id = d.put(Node::new(Kind::Sticky { text: text.into() }, 0.0, 0.0));
            (id, d.commit().unwrap().unwrap())
        };
        let atlas = || Actor::Agent("Atlas".into());
        let (first, one) = add(&mut board, atlas(), "one");
        let (second, two) = add(&mut board, atlas(), "two");
        assert_eq!(who(&board, &[first.clone(), second.clone()]), "Atlas");
        let mut d = board.edit(Actor::Human, "Move");
        d.update(&first, |n| n.x = 90.0);
        d.commit().unwrap();
        assert_eq!(take_back(&mut board, &[one, two]), (1, 1));
        assert!(board.node(&first).is_some() && board.node(&second).is_none());
    }
}
