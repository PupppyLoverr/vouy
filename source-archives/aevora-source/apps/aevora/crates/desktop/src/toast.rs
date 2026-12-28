use crate::icons;
use crate::kit::{Btn, Txt};
use crate::shell::Cmd;
use crate::theme::{self, raised, theme};
use core_model::store::Level;
use eframe::egui;
use egui::{Align, Align2, Area, Frame, Id, Key, Layout, Margin, Order, Sense, vec2};
use std::time::Duration;

struct Toast {
    key: u64,
    /// What an agent did, by agent and place.
    topic: Option<String>,
    level: Level,
    text: String,
    actions: Vec<(String, Cmd)>,
    /// What the cross does besides closing.
    on_close: Option<Cmd>,
    icon: &'static str,
    until: Option<f64>,
    /// Without an end it waits for an answer.
    seconds: f64,
}

/// A message without the numbers that the system adds to its own.
pub fn plain(text: &str) -> String {
    let mut parts = text.split(" (os error ");
    let start = parts.next().unwrap_or_default();
    parts.fold(start.into(), |done, part| done + part.split_once(')').map_or("", |(_, rest)| rest))
}

/// How many messages are shown at once.
const MOST: usize = 3;
/// How long a message stays.
const STAY: f64 = 6.0;

/// Short messages at the bottom of the window.
#[derive(Default)]
pub struct Toasts {
    list: Vec<Toast>,
    next: u64,
    /// Room to leave free at the bottom, set by a page that shows a bar there.
    /// It counts for one frame.
    pub lift: f32,
    /// The keyboard is on one of the messages, so they all wait.
    pub focused: bool,
}

impl Toasts {
    fn push(&mut self, level: Level, text: String, actions: Vec<(String, Cmd)>, seconds: f64) {
        let text = plain(&text);
        self.list.retain(|t| t.text != text);
        self.next += 1;
        self.list.push(Toast {
            key: self.next,
            topic: None,
            level,
            text,
            actions,
            on_close: None,
            icon: "info",
            until: None,
            seconds,
        });
        // What waits for an answer goes last, and what is new is always seen.
        let older = &self.list[..self.list.len() - 1];
        if older.len() >= MOST
            && let Some(first) = older.iter().position(|t| t.seconds.is_finite()).or((older.len() > MOST).then_some(0))
        {
            self.list.remove(first);
        }
    }

    pub fn info(&mut self, text: impl Into<String>) {
        self.push(Level::Info, text.into(), Vec::new(), STAY);
    }

    pub fn error(&mut self, text: impl Into<String>) {
        self.push(Level::Error, text.into(), Vec::new(), 12.0);
    }

    pub fn notice(&mut self, level: Level, text: String) {
        self.push(level, text, Vec::new(), if level == Level::Info { STAY } else { 12.0 });
    }

    /// A message with something to do about it.
    pub fn offer(&mut self, text: impl Into<String>, label: &str, cmd: Cmd) {
        self.push(Level::Info, text.into(), vec![(label.into(), cmd)], STAY);
    }

    /// A message that stays until it is answered, with one or two words that act.
    /// `on_close` is what the cross does.
    pub fn ask(&mut self, text: impl Into<String>, actions: Vec<(&str, Cmd)>, on_close: Option<Cmd>) {
        debug_assert!(matches!(actions.len(), 1..=2));
        let actions = actions.into_iter().map(|(label, cmd)| (label.to_string(), cmd)).collect();
        self.push(Level::Info, text.into(), actions, f64::INFINITY);
        if let Some(toast) = self.list.last_mut() {
            (toast.on_close, toast.icon) = (on_close, "timer");
        }
    }

    /// Gives the last message another icon.
    pub fn sign(&mut self, icon: &'static str) {
        if let Some(toast) = self.list.last_mut() {
            toast.icon = icon;
        }
    }

    /// What an agent did. It takes the place of the last message about `topic`,
    /// and only two such messages stay, so that a busy agent does not fill the
    /// window.
    pub fn agent(&mut self, topic: &str, text: String, actions: Vec<(String, Cmd)>) {
        self.drop_topic(topic);
        if self.list.iter().filter(|t| t.topic.is_some()).count() > 1
            && let Some(oldest) = self.list.iter().position(|t| t.topic.is_some())
        {
            self.list.remove(oldest);
        }
        self.push(Level::Info, text, actions, 9.0);
        if let Some(toast) = self.list.last_mut() {
            toast.topic = Some(topic.into());
        }
    }

    pub fn has(&self, topic: &str) -> bool {
        self.list.iter().any(|t| t.topic.as_deref() == Some(topic))
    }

    pub fn drop_topic(&mut self, topic: &str) {
        self.list.retain(|t| t.topic.as_deref() != Some(topic));
    }

    pub fn drop_text(&mut self, text: &str) {
        self.list.retain(|t| t.text != text);
    }

    /// Takes away the messages that offer something that went another way.
    pub fn drop_offers(&mut self, gone: impl Fn(&Cmd) -> bool) {
        self.list.retain(|t| !t.actions.iter().any(|(_, cmd)| gone(cmd)));
    }

    pub fn texts(&self) -> Vec<&str> {
        self.list.iter().map(|t| t.text.as_str()).collect()
    }

    /// Draws the messages and returns the action a person chose.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<Cmd> {
        let now = ctx.input(|i| i.time);
        let (mut chosen, mut closed) = (None, None);
        let (mut hovered, mut focused) = (false, false);
        let shown_before = self.list.len();
        let mut lift = 24.0_f32.max(std::mem::take(&mut self.lift));
        for toast in self.list.iter_mut().rev() {
            let until = *toast.until.get_or_insert(now + toast.seconds);
            let t = theme();
            let id = Id::unique(("toast", toast.key));
            let mut buttons = Vec::new();
            let area = Area::new(id).order(Order::Foreground).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -lift));
            let shown = area.show(ctx, |ui| {
                crate::kit::appear(ui, id);
                let slot = ui.painter().add(egui::Shape::Noop);
                let margin = Margin { left: 14, right: 8, top: 6, bottom: 6 };
                let shown = Frame::new().inner_margin(margin).show(ui, |ui| {
                    let window = ctx.content_rect().width();
                    let below = window < 480.0 && toast.actions.len() > 1;
                    let tools: f32 = toast.actions.iter().map(|(label, _)| Btn::word(label).width(ui) + 4.0).sum();
                    let most = (window - 32.0 - 22.0).min(560.0);
                    ui.set_max_width(most);
                    let room = most - 26.0 - 38.0 - if below { 0.0 } else { tools };
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let mut act = |ui: &mut egui::Ui| {
                        for (label, cmd) in &toast.actions {
                            let button = Btn::word(label).show(ui);
                            buttons.push(button.id);
                            if button.clicked() {
                                chosen = Some(cmd.clone());
                                closed = Some(toast.key);
                            }
                        }
                    };
                    let mut close = None;
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let (icon, color) = match toast.level {
                            _ if toast.topic.is_some() => ("agent", t.agent),
                            Level::Info => (toast.icon, t.muted),
                            Level::Warning => ("warning", t.warn),
                            Level::Error => ("warning", t.danger),
                        };
                        ui.set_min_height(32.0);
                        let (rect, _) = ui.allocate_exact_size(vec2(16.0, 32.0), Sense::hover());
                        icons::paint(ui.painter(), icon, rect.center(), 16.0, color, false);
                        ui.add_space(6.0);
                        ui.scope(|ui| {
                            ui.set_max_width(room.max(100.0));
                            let text = Txt::new(toast.text.as_str()).lines(3).show(ui);
                            ui.ctx().accesskit_node_builder(text.id, |node| {
                                node.set_live(egui::accesskit::Live::Polite);
                            });
                        });
                        ui.add_space(8.0);
                        if !below {
                            act(ui);
                        }
                        close = Some(crate::kit::IconBtn::new("close", "Dismiss").sized(28.0, 14.0).show(ui));
                    });
                    if below {
                        ui.horizontal(|ui| {
                            ui.add_space(14.0);
                            act(ui);
                        });
                    }
                    if let Some(close) = close {
                        buttons.push(close.id);
                        if close.clicked() {
                            chosen = toast.on_close.clone();
                            closed = Some(toast.key);
                        }
                    }
                });
                ui.painter().set(slot, raised(shown.response.rect, 10, t.menu, theme::Level::Two));
            });
            hovered |= shown.response.contains_pointer();
            focused |= ctx.memory(|m| m.focused()).is_some_and(|id| buttons.contains(&id));
            lift += shown.response.rect.height() + 8.0;
            if now >= until {
                closed = closed.or(Some(toast.key));
            }
        }
        self.focused = focused;
        if hovered || focused {
            for toast in &mut self.list {
                toast.until = toast.until.map(|u| u.max(now + 1.5));
            }
        } else if let Some(key) = closed {
            self.list.retain(|t| t.key != key);
        }
        let used = ctx.input(|i| i.pointer.any_click() || i.key_pressed(Key::Enter) || i.key_pressed(Key::Space));
        if chosen.is_some() || ((hovered || focused) && used) {
            self.list.retain(|t| Some(t.key) != closed);
        }
        if self.list.len() < shown_before {
            // What went away is still in this frame.
            ctx.request_repaint();
        }
        if let Some(next) = self.list.iter().filter_map(|t| t.until).filter(|u| u.is_finite()).reduce(f64::min) {
            ctx.request_repaint_after(Duration::from_secs_f64((next - now).max(0.02)));
        }
        chosen
    }
}

#[cfg(test)]
mod tests {
    use super::plain;
    use crate::shell::Cmd;
    use crate::testing;
    use egui_kittest::kittest::Queryable;
    use std::time::Duration;

    #[test]
    fn a_message_that_has_ended_is_wiped_off_without_input() {
        let mut app = testing::app("toast-end");
        app.state_mut().shell.toasts.info("Done.");
        app.run_steps(2);
        assert_eq!(app.state().shell.toasts.texts(), ["Done."]);
        while !app.state().shell.toasts.texts().is_empty() {
            app.step();
        }
        let next = app.output().viewport_output.values().map(|v| v.repaint_delay).min();
        assert_eq!(next, Some(Duration::ZERO));
    }

    #[test]
    fn a_question_waits_for_its_answer() {
        let mut app = testing::app("toast-ask");
        let toasts = &mut app.state_mut().shell.toasts;
        toasts.ask("The timer ran on for 3 h.", vec![("Keep 24 min", Cmd::Undo), ("All", Cmd::Redo)], Some(Cmd::Undo));
        for text in ["One", "Two", "Three"] {
            toasts.info(text);
        }
        assert_eq!(toasts.texts(), ["The timer ran on for 3 h.", "Two", "Three"], "three at most, and it stays");
        for _ in 0..600 {
            app.step();
        }
        assert_eq!(app.state().shell.toasts.texts(), ["The timer ran on for 3 h."]);
        app.get_by_label("Keep 24 min").click();
        app.run_steps(3);
        assert!(app.state().shell.toasts.texts().iter().all(|text| !text.contains("timer")));
    }

    #[test]
    fn a_new_message_is_seen_while_others_wait() {
        let mut app = testing::app("toast-many");
        let toasts = &mut app.state_mut().shell.toasts;
        for text in ["A", "B", "C"] {
            toasts.ask(text, vec![("Yes", Cmd::Undo)], None);
        }
        toasts.error("The file could not be written.");
        assert_eq!(toasts.texts(), ["A", "B", "C", "The file could not be written."]);
        toasts.info("Done.");
        assert_eq!(toasts.texts(), ["A", "B", "C", "Done."]);
        toasts.ask("D", vec![("Yes", Cmd::Undo)], None);
        toasts.ask("E", vec![("Yes", Cmd::Undo)], None);
        assert_eq!(toasts.texts(), ["B", "C", "D", "E"]);
    }

    #[test]
    fn messages_carry_no_error_numbers() {
        assert_eq!(plain("Could not open a: No such file (os error 2)"), "Could not open a: No such file");
        assert_eq!(plain("One (os error 2). Two (os error 13)."), "One. Two.");
        assert_eq!(plain("Nothing (to change)"), "Nothing (to change)");
    }
}
