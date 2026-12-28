use super::hit::is_frame;
use super::index::Index;
use super::search::Search;
use super::view::{CanvasView, Tool, desk};
use crate::shell::{Cmd, Shell};
use core_model::Id;
use core_model::canvas::{Board, Node};
use eframe::egui;
use egui::{Event, EventFilter, FocusDirection, Key, Modifiers, Popup, Response, Ui};

/// A key that was pressed on the canvas.
#[derive(Clone, Copy, Debug)]
struct Press {
    key: Key,
    place: Option<Key>,
    modifiers: Modifiers,
    again: bool,
}

/// Whether a menu or a dialog lies over the canvas.
fn is_covered(ctx: &egui::Context) -> bool {
    Popup::is_any_open(ctx) || ctx.memory(|m| m.top_modal_layer()).is_some()
}

impl CanvasView {
    /// Whether keys are meant for the canvas and not for a field, a menu or a dialog.
    pub(super) fn has_keyboard(&self, ctx: &egui::Context) -> bool {
        let focus = ctx.memory(|m| m.focused());
        self.typing.is_none() && self.ask.is_none() && focus.is_none_or(|id| id == desk()) && !is_covered(ctx)
    }

    pub(super) fn keys(&mut self, ui: &Ui, shell: &mut Shell) {
        if self.search.as_ref().is_some_and(|s| s.had_keyboard)
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.search = None;
            self.take_keyboard(shell);
        }
        if self.typing.is_some() && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
            self.finish_typing(shell);
            self.open_search(shell);
        }
        if self.typing.is_none() && self.ask.is_none() && !is_covered(ui.ctx()) {
            for (modifiers, back) in [(Modifiers::SHIFT, true), (Modifiers::NONE, false)] {
                // What does not move here goes on to the next part of the window.
                let pressed = ui.input(|i| i.modifiers.shift == back && i.key_pressed(Key::F6));
                if pressed && self.next_bar(shell, back) {
                    ui.input_mut(|i| i.consume_key(modifiers, Key::F6));
                    return;
                }
            }
        }
        let mut left = Vec::new();
        let mut taken = false;
        // A slow frame holds several keys. The letter of a key goes with it, and
        // what follows a key that opened a text belongs to that text.
        for event in ui.input(|i| i.events.clone()) {
            taken = match event {
                Event::Key { key, physical_key, pressed: true, repeat, modifiers } if self.has_keyboard(ui.ctx()) => {
                    self.key(ui, shell, Press { key, place: physical_key, modifiers, again: repeat })
                }
                Event::Text(_) => taken,
                _ => false,
            };
            if !taken {
                left.push(event);
            }
        }
        ui.input_mut(|i| i.events = left);
    }

    /// The canvas has the keyboard when nothing else wants it, and keeps the
    /// arrows and Tab unless a menu is open.
    pub(super) fn hold_keyboard(&self, ui: &Ui, response: &Response) {
        let on = self.has_keyboard(ui.ctx());
        if on && ui.memory(|m| m.focused()).is_none() {
            ui.memory_mut(|m| m.request_focus(desk()));
        }
        if response.has_focus() {
            let filter = EventFilter { tab: on, horizontal_arrows: on, vertical_arrows: on, escape: true };
            ui.memory_mut(|m| m.set_focus_lock_filter(desk(), filter));
        }
    }

    fn key(&mut self, ui: &Ui, shell: &mut Shell, press: Press) -> bool {
        let Modifiers { alt, shift, command, .. } = press.modifiers;
        if press.key == Key::Escape {
            // It was meant for the field that the person just left.
            return !self.field_had_keyboard && self.escape();
        }
        if !self.gesture.is_idle() {
            let is_undo = command && press.key == Key::Z;
            if is_undo {
                // What is not done yet is taken back first.
                self.cancel_gesture();
            }
            return is_undo || !command;
        }
        match (command, alt) {
            (true, false) => self.command_key(shell, press, shift),
            (false, true) => self.alt_key(shell, press, shift),
            (false, false) => self.plain_key(ui, shell, press, shift),
            _ => false,
        }
    }

    /// One step out: the drag, the tool, what is chosen, the group.
    fn escape(&mut self) -> bool {
        if !self.gesture.is_idle() {
            self.cancel_gesture();
            // The button is still down. Letting go of it must do nothing.
        } else if self.tool != Tool::Select {
            self.use_tool(Tool::Select, false);
        } else if let Some(group) = self.entered.take() {
            self.select(vec![group]);
        } else if !self.is_choosing_nothing() {
            self.select(Vec::new());
        } else if self.search.is_some() {
            self.search = None;
        } else {
            return false;
        }
        true
    }

    fn command_key(&mut self, shell: &mut Shell, press: Press, shift: bool) -> bool {
        match (press.key, shift) {
            (Key::A, false) => self.select_all(shell),
            (Key::D, false) => self.duplicate(shell),
            (Key::G, false) => self.group(shell),
            (Key::G, true) => self.ungroup(shell),
            (Key::L, true) => {
                let all = self.board(shell).is_some_and(|b| self.chosen(b).all(|n| n.locked));
                self.lock(shell, !all);
            }
            (Key::F, false) => self.open_search(shell),
            (Key::Equals | Key::Plus, _) => self.zoom_to(shell, self.bound_for().next_step()),
            (Key::Minus, _) => self.zoom_to(shell, self.bound_for().previous_step()),
            (Key::Num0, false) => self.zoom_to(shell, 1.0),
            (Key::CloseBracket, false) => self.order(shell, true),
            (Key::OpenBracket, false) => self.order(shell, false),
            // The window leaves these keys to whatever has the keyboard.
            (Key::Z, false) => shell.run(Cmd::Undo),
            (Key::Z, true) | (Key::Y, false) => shell.run(Cmd::Redo),
            _ => return false,
        }
        true
    }

    /// Goes to the neighbour of an object, or with Shift chooses it as well.
    fn alt_key(&mut self, shell: &mut Shell, press: Press, shift: bool) -> bool {
        let Some((dx, dy)) = arrow(press.key) else { return false };
        let Some(board) = self.board(shell) else { return false };
        let last = self.selected.last().filter(|_| shift).and_then(|id| board.node(id));
        let Some(from) = last.or_else(|| self.only_node(board)) else {
            match dx {
                -1 if shell.can_go_back() => shell.run(Cmd::Back),
                1 if shell.can_go_forward() => shell.run(Cmd::Forward),
                _ => {}
            }
            return true;
        };
        let Some(next) = nearest(board, &self.index, from, dx, dy) else { return true };
        let before = if shift { std::mem::take(&mut self.selected) } else { Vec::new() };
        self.choose_and_show(shell, next.clone());
        self.selected = before.into_iter().filter(|id| *id != next).chain([next.clone()]).collect();
        true
    }

    fn plain_key(&mut self, ui: &Ui, shell: &mut Shell, press: Press, shift: bool) -> bool {
        let topic = self.board(shell).and_then(|b| self.chosen_topic(b)).map(|n| n.id.clone());
        if let Some((dx, dy)) = arrow(press.key) {
            return self.arrow_key(shell, topic.is_some(), (dx, dy), shift);
        }
        if shift && (press.key == Key::Num1 || press.place == Some(Key::Num1)) {
            self.fit(shell, None);
            return true;
        }
        if shift && (press.key == Key::Num2 || press.place == Some(Key::Num2)) {
            let area = self.board(shell).and_then(|b| b.bounds(&self.selected));
            self.fit(shell, area);
            return true;
        }
        match press.key {
            Key::Tab => return self.tab(ui, shell, topic, shift),
            _ if press.again => return false,
            Key::Enter | Key::F2 if self.selected.len() + self.wires.len() == 1 => {
                match topic.filter(|_| press.key == Key::Enter && !shift) {
                    Some(topic) => self.add_topic(shell, &topic, true),
                    None => {
                        if let Some(id) = self.selected.first().or(self.wires.first()).cloned() {
                            self.open_thing(shell, &id, None);
                        }
                    }
                }
                return true;
            }
            Key::Enter if !shift && self.make_in_view(shell) => return true,
            Key::A if shift && self.selected.len() > 1 => {
                self.connect_chosen(shell);
                return true;
            }
            Key::Delete | Key::Backspace if !self.is_choosing_nothing() => {
                self.remove_chosen(shell);
                return true;
            }
            Key::Period => {
                let Some(topic) = topic else { return false };
                self.fold(shell, &topic);
                return true;
            }
            _ => {}
        }
        let tool = match press.key {
            _ if shift => return false,
            Key::V => Tool::Select,
            Key::H => Tool::Hand,
            Key::C => Tool::Card,
            Key::S => Tool::Sticky,
            Key::T => Tool::Text,
            Key::R => Tool::Shape,
            Key::O => {
                self.defaults.shape = core_model::canvas::ShapeKind::Ellipse;
                Tool::Shape
            }
            Key::A => Tool::Connector,
            Key::P => Tool::Pen,
            Key::E => Tool::Eraser,
            Key::M => Tool::Mind,
            Key::F => Tool::Frame,
            _ => return false,
        };
        if press.key == Key::R && self.defaults.shape == core_model::canvas::ShapeKind::Ellipse {
            self.defaults.shape = core_model::canvas::ShapeKind::Rounded;
        }
        // The pen and the eraser are used many times in a row.
        self.use_tool(tool, matches!(tool, Tool::Hand | Tool::Pen | Tool::Eraser));
        true
    }

    fn arrow_key(&mut self, shell: &mut Shell, on_topic: bool, (dx, dy): (i32, i32), shift: bool) -> bool {
        if on_topic && !shift {
            let next = self.board(shell).and_then(|b| self.topic_towards(b, dx, dy));
            if let Some(next) = next {
                self.choose_and_show(shell, next);
            }
            return true;
        }
        let step: f64 = if shift { 10.0 } else { 1.0 };
        let still = self.selected.is_empty() && self.board(shell).is_none_or(|b| self.loose_wires(b).is_empty());
        if still {
            let far = 60.0 * step.min(3.0) as f32;
            self.stop_glide();
            self.camera = self.camera.panned(egui::vec2(-dx as f32, -dy as f32) * far);
        } else {
            self.nudge(shell, f64::from(dx) * step, f64::from(dy) * step);
        }
        true
    }

    /// Tab makes a topic below the chosen one. Elsewhere it goes through the
    /// objects in reading order and then through the connectors, and leaves the
    /// canvas after the last one.
    fn tab(&mut self, ui: &Ui, shell: &mut Shell, topic: Option<Id>, back: bool) -> bool {
        if let Some(topic) = topic {
            if back {
                self.choose_parent(shell)
            } else {
                self.add_topic(shell, &topic, false)
            }
            return true;
        }
        let Some(board) = self.board(shell) else { return false };
        let shown = board.nodes().filter(|n| !self.index.hidden.contains(&n.id));
        let outer = shown.filter(|n| n.group.as_ref().and_then(|g| board.node(g)).is_none_or(is_frame));
        let mut order = super::clip::reading_order(board, &outer.map(|n| n.id.clone()).collect::<Vec<_>>());
        let mut wires: Vec<_> = self.index.wires.iter().map(|w| (w.path.start(), &w.edge)).collect();
        wires.sort_by(|((ax, ay), a), ((bx, by), b)| (ay.total_cmp(by)).then(ax.total_cmp(bx)).then(a.cmp(b)));
        order.extend(wires.into_iter().map(|(_, id)| id.clone()));
        let last = self.selected.last().or(self.wires.last());
        let at = last.and_then(|id| order.iter().position(|o| o == id));
        let next = match (at, back) {
            (None, false) => order.first(),
            (None, true) => order.last(),
            (Some(at), false) => order.get(at + 1),
            (Some(at), true) => at.checked_sub(1).and_then(|at| order.get(at)),
        };
        match next.cloned() {
            Some(next) => self.choose_and_show(shell, next),
            None => {
                self.select(Vec::new());
                let to = if back { FocusDirection::Previous } else { FocusDirection::Next };
                ui.memory_mut(|m| m.move_focus(to));
            }
        }
        true
    }

    pub(super) fn open_search(&mut self, shell: &Shell) {
        let mut old = self.search.take().unwrap_or_default();
        old.grab = true;
        crate::kit::focus(&shell.ctx, Search::field(), &old.query);
        self.search = Some(old);
    }
}

fn arrow(key: Key) -> Option<(i32, i32)> {
    match key {
        Key::ArrowLeft => Some((-1, 0)),
        Key::ArrowRight => Some((1, 0)),
        Key::ArrowUp => Some((0, -1)),
        Key::ArrowDown => Some((0, 1)),
        _ => None,
    }
}

/// The object closest to `from` in one direction. Things straight ahead win
/// over nearer things to the side.
fn nearest(board: &Board, index: &Index, from: &Node, dx: i32, dy: i32) -> Option<Id> {
    let (x, y) = from.center();
    let around = board.members_deep(&from.id);
    let mut above = Vec::new();
    let mut group = from.group.as_ref();
    while let Some(id) = group.filter(|id| !above.contains(id)) {
        above.push(id);
        group = board.node(id).and_then(|n| n.group.as_ref());
    }
    let fits = |n: &&Node| {
        n.id != from.id && !index.hidden.contains(&n.id) && !around.contains(&n.id) && !above.contains(&&n.id)
    };
    let ways = board.nodes().filter(fits).filter_map(|n| {
        let (nx, ny) = n.center();
        let (ahead, aside) =
            if dx != 0 { ((nx - x) * f64::from(dx), ny - y) } else { ((ny - y) * f64::from(dy), nx - x) };
        (ahead > 1.0 && aside.abs() <= ahead * 2.5).then_some((ahead + aside.abs() * 2.0, n))
    });
    ways.min_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.id.cmp(&b.1.id))).map(|(_, n)| n.id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::Actor;
    use core_model::canvas::{Info, Kind};

    #[test]
    fn the_nearest_object_lies_in_the_direction_of_the_key() {
        let mut board = Board::new(Info::new(""));
        let mut d = board.edit(Actor::Human, "Fill");
        let mut at = |x: f64, y: f64| d.put(Node::new(Kind::Sticky { text: String::new() }, x, y));
        let (middle, right, far, below) = (at(0.0, 0.0), at(300.0, 40.0), at(260.0, 700.0), at(20.0, 400.0));
        d.commit().unwrap();
        let mut index = Index::default();
        index.refresh(&board);
        let from = board.node(&middle).unwrap();
        assert_eq!(nearest(&board, &index, from, 1, 0), Some(right.clone()));
        assert_eq!(nearest(&board, &index, from, 0, 1), Some(below));
        assert_eq!(nearest(&board, &index, from, -1, 0), None);
        assert_eq!(nearest(&board, &index, board.node(&right).unwrap(), 0, 1), Some(far));
    }
}
