//! Asks the person about what an agent may not decide alone.

use super::{FRAME, Question, allow, refuse};
use crate::app::in_front;
use crate::icons;
use crate::kit::{Btn, Txt, appear, disappear};
use crate::shell::{Cmd, Shell};
use crate::theme::{Level, raised_frame, theme};
use core_model::{Ref, RefKind};
use eframe::egui;
use egui::{
    Align, Align2, Area, Context, CornerRadius, Frame, Id, Key, Layout, Margin, Modal, Modifiers, Order, Rect,
    ScrollArea, Sense, Ui, UiBuilder, vec2,
};
use std::time::{Duration, Instant};

/// A card takes no answer before the person had this long to read it without a
/// click or a key that was meant for something else.
const SETTLE: f64 = 0.6;
/// It also waits until the person has stopped typing for this long, which is
/// more than someone needs to find the next key.
const PAUSE: f64 = 2.0;
const ROW: f32 = 24.0;
pub const PILL_TOP: f32 = 60.0;
/// The sentence names this many things.
pub(super) const NAMED: usize = 3;
/// Below this width the answers have a line of their own.
const WIDE: f32 = 280.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    Later,
    Refuse,
    Allow,
    LookFirst,
}

/// Shows the first question that waits, over everything else.
pub fn ask(shell: &mut Shell) {
    let ctx = shell.ctx.clone();
    let focus = ctx.memory(|m| m.focused());
    let before = std::mem::replace(&mut shell.agents.asking, false);
    let asking = question(shell);
    shell.agents.asking = asking;
    match (before, asking) {
        (false, true) => shell.agents.held = focus,
        // Nothing below a card can have the keyboard in the frame of the card.
        (true, false) => ctx.request_repaint(),
        (false, false) => {
            if let Some(held) = shell.agents.held.take() {
                ctx.memory_mut(|m| m.request_focus(held));
            }
        }
        (true, true) => {}
    }
}

/// Returns true while a card is up.
fn question(shell: &mut Shell) -> bool {
    let ctx = shell.ctx.clone();
    let (now, mouse) = ctx.input(|i| (i.time, i.pointer.any_down() || i.pointer.any_pressed()));
    let key = shell.agents.typed == now;
    let focused = ctx.memory(|m| m.focused().is_some());
    let front = in_front(&ctx);
    let was_front = std::mem::replace(&mut shell.agents.in_front, front);
    // The text of a page is no text field of egui.
    let writing = focused || !shell.focus.editing.is_empty();
    let (quiet, more) = (shell.agents.quiet, shell.agents.questions.len().saturating_sub(1));
    let Some(question) = shell.agents.questions.front_mut() else { return false };
    if question.aside {
        let back = waiting_pill(&ctx, &question.approval.agent);
        question.aside = !back;
        if back {
            question.since = None;
            ctx.request_repaint();
        }
        return false;
    }
    let fresh = question.since.is_none();
    if fresh {
        if mouse {
            return false;
        }
        if writing && quiet < PAUSE {
            ctx.request_repaint_after(Duration::from_secs_f64(FRAME));
            return false;
        }
    }
    let since = *question.since.get_or_insert(now);
    let settled = front && was_front && now - since >= SETTLE;
    if !settled && (key || mouse || !front || !was_front) {
        question.since = Some(now);
    }
    let choice = card(&ctx, question, more, fresh);
    if choice == Choice::Later || !settled {
        return true;
    }
    disappear(&ctx, card_id());
    let Some(mut question) = shell.agents.questions.pop_front() else { return false };
    match choice {
        Choice::Allow => allow(shell, question),
        Choice::LookFirst => {
            let canvas = question.approval.canvas.clone();
            shell.run(match question.first {
                Some(ref node) => Cmd::OpenNode(canvas, node.clone()),
                None => Cmd::Open(Ref::new(RefKind::Canvas, canvas)),
            });
            question.aside = true;
            shell.agents.questions.push_front(question);
            shell.agents.held = None;
        }
        _ => refuse(shell, question),
    }
    shell.agents.questions.front().is_some_and(|q| !q.aside)
}

fn card_id() -> Id {
    Id::unique("agent question")
}

fn card(ctx: &Context, question: &Question, more: usize, fresh: bool) -> Choice {
    let t = theme();
    let mut choice = Choice::Later;
    let id = card_id();
    // The card keeps 12 points away from each side of the window.
    let room = ctx.content_rect().size() - vec2(72.0, 72.0);
    let width = room.x.min(440.0);
    let wide = width >= WIDE;
    let shown = Modal::new(id).frame(Frame::NONE).backdrop_color(t.scrim).show(ctx, |ui| {
        appear(ui, id);
        raised_frame(ui, Margin::same(24), 18, Level::Three, |ui| {
            ui.set_width(width);
            // The answers stay in the window, however much there is to read.
            let height = room.y - if wide { 46.0 } else { 80.0 };
            let text = ScrollArea::vertical().id_salt("agent question").max_height(height).auto_shrink([false, true]);
            text.show(ui, |ui| words(ui, question, more));
            ui.add_space(16.0);
            buttons(ui, &mut choice, fresh, wide);
        });
    });
    if shown.is_top_modal && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        choice = Choice::Refuse;
    }
    choice
}

fn words(ui: &mut Ui, question: &Question, more: usize) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 9.0;
        let (rect, _) = ui.allocate_exact_size(vec2(20.0, 28.0), Sense::hover());
        icons::paint(ui.painter(), "agent", rect.center(), 20.0, theme().agent, false);
        let title = format!("{} asks for permission", question.approval.agent);
        Txt::title(title).lines(3).show(ui);
    });
    ui.add_space(10.0);
    let sentence = Txt::new(question.approval.sentence.as_str()).soft().line(21.0).show(ui);
    ui.ctx().accesskit_node_builder(sentence.id, |node| node.set_live(egui::accesskit::Live::Assertive));
    if !question.things.is_empty() {
        ui.add_space(12.0);
        things(ui, &question.things);
    }
    ui.add_space(12.0);
    Txt::new(limit(ui.ctx(), question.until, more)).size(12.0).faint().line(17.0).show(ui);
}

/// Everything that goes, when the sentence does not name it all.
fn things(ui: &mut Ui, things: &[(&'static str, String)]) {
    let t = theme();
    let frame = Frame::new().fill(t.field).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(12, 6));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        // Half a line shows that there is more.
        let list = ScrollArea::vertical().id_salt("agent things").max_height(ROW * 5.5).auto_shrink([false, true]);
        list.show_rows(ui, ROW, things.len(), |ui, rows| {
            for (icon, name) in things.get(rows).unwrap_or_default() {
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), ROW),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.set_min_height(ROW);
                        let (rect, _) = ui.allocate_exact_size(vec2(16.0, ROW), Sense::hover());
                        icons::paint(ui.painter(), icon, rect.center(), 14.5, t.muted, false);
                        Txt::new(name.as_str()).size(13.0).one_line().show(ui);
                    },
                );
            }
        });
    });
}

fn limit(ctx: &Context, until: Instant, more: usize) -> String {
    let left = until.saturating_duration_since(Instant::now()).as_secs();
    ctx.request_repaint_after(Duration::from_secs(left % 60 + 1));
    let time = match left.div_ceil(60) {
        0 | 1 => "within a minute".to_string(),
        minutes => format!("in {minutes} minutes"),
    };
    let queue = match more {
        0 => String::new(),
        1 => " One more question waits.".into(),
        n => format!(" {n} more questions wait."),
    };
    format!("Without an answer it is refused {time}.{queue}")
}

fn look_first(ui: &mut Ui) -> bool {
    ui.set_min_height(32.0);
    // Its words start where the text above starts.
    let place = UiBuilder::new().max_rect(ui.max_rect().translate(vec2(-14.0, 0.0))).layout(*ui.layout());
    Btn::plain("Look first").icon("eye").show(&mut ui.new_child(place)).clicked()
}

/// The keyboard starts on "Refuse" and comes back to it, so Enter never allows
/// something by accident.
fn buttons(ui: &mut Ui, choice: &mut Choice, fresh: bool, wide: bool) {
    let row = vec2(ui.available_width(), 32.0);
    let mut look = false;
    if !wide {
        look = ui.allocate_ui_with_layout(row, Layout::left_to_right(Align::Center), look_first).inner;
        ui.add_space(4.0);
    }
    ui.allocate_ui_with_layout(row, Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_height(32.0);
        if look || wide && look_first(ui) {
            *choice = Choice::LookFirst;
        }
        // From the left to the right, because Tab goes the same way.
        let id = card_id().with("answers");
        let width = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or_default();
        ui.add_space(ui.available_width() - width);
        let answers = ui.scope(|ui| {
            let no = Btn::secondary("Refuse").show(ui);
            let yes = Btn::danger("Allow once").show(ui);
            if yes.clicked() {
                *choice = Choice::Allow;
            }
            if no.clicked() {
                *choice = Choice::Refuse;
            }
            if fresh || ui.memory(|m| m.focused()).is_none() {
                no.request_focus();
            }
        });
        let now = answers.response.rect.width();
        if now != width {
            ui.data_mut(|d| d.insert_temp(id, now));
            ui.ctx().request_discard("the answers have another width");
        }
    });
}

/// Stays on the screen while the person looks at the canvas. Returns true when
/// they want the card back.
fn waiting_pill(ctx: &Context, agent: &str) -> bool {
    let t = theme();
    let area =
        Area::new(Id::unique("agent waits")).order(Order::Foreground).anchor(Align2::CENTER_TOP, vec2(0.0, PILL_TOP));
    let shown = area.show(ctx, |ui| {
        let shown = raised_frame(ui, Margin { left: 16, right: 6, top: 6, bottom: 6 }, 14, Level::Two, |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(16.0, 26.0), Sense::hover());
                icons::paint(ui.painter(), "agent", rect.center(), 16.0, t.agent, false);
                ui.scope(|ui| {
                    ui.set_max_width((ctx.content_rect().width() - 190.0).max(80.0));
                    Txt::new(format!("{agent} waits for your answer")).size(13.0).one_line().show(ui);
                });
                ui.add_space(4.0);
                Btn::primary("Answer").small().show(ui).clicked()
            })
            .inner
        });
        let bar = shown.response.rect;
        let bar = Rect::from_min_size(bar.min + vec2(6.0, 9.0), vec2(3.0, bar.height() - 18.0));
        ui.painter().rect_filled(bar, 2, t.agent);
        shown.inner
    });
    shown.inner
}
