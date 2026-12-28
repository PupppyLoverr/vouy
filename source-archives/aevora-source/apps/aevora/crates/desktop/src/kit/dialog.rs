use super::{Btn, IconBtn, Txt, right};
use crate::theme::{Level, raised_frame, theme};
use eframe::egui;
use egui::{Align, Context, Frame, Id, Layout, Margin, Modal, ScrollArea, Ui, vec2};

/// A sheet over the window that waits for an answer.
pub struct Dialog<'a> {
    id: Id,
    title: &'a str,
    width: f32,
    top: bool,
    cross: bool,
}

impl<'a> Dialog<'a> {
    pub fn new(id: &str, title: &'a str) -> Self {
        Self { id: Id::unique(("dialog", egui::util::hash(id))), title, width: 420.0, top: false, cross: true }
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Near the top of the window, for something with a list that grows.
    pub fn top(mut self) -> Self {
        self.top = true;
        self
    }

    /// Without the cross, for a dialog that has "Cancel".
    pub fn answered(mut self) -> Self {
        self.cross = false;
        self
    }

    /// Returns false when it was dismissed with Escape, the cross or a click
    /// outside.
    pub fn show(self, ctx: &Context, add: impl FnOnce(&mut Ui)) -> bool {
        let t = theme();
        ask(ctx);
        let window = ctx.content_rect().size();
        let above = if self.top { if window.y < 600.0 { 32.0 } else { 104.0 } } else { 16.0 };
        let mut area = Modal::default_area(self.id);
        if self.top {
            area = area.anchor(egui::Align2::CENTER_TOP, vec2(0.0, above));
        }
        let (margin, title) =
            if self.title.is_empty() { (0.0, 0.0) } else { (if window.x < 480.0 { 16.0 } else { 22.0 }, 34.0) };
        let room = window - vec2(32.0, above + 16.0) - egui::Vec2::splat(margin * 2.0) - vec2(0.0, title);
        let shown = Modal::new(self.id).area(area).frame(Frame::NONE).backdrop_color(t.scrim).show(ctx, |ui| {
            super::appear(ui, self.id);
            raised_frame(ui, Margin::same(margin as i8), 14, Level::Three, |ui| {
                ui.set_width(self.width.min(room.x));
                if !self.title.is_empty() {
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), 28.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            Txt::dialog(self.title).show(ui);
                            right(ui, |ui| {
                                if self.cross && IconBtn::new("close", "Close").show(ui).clicked() {
                                    ui.close();
                                }
                            });
                        },
                    );
                    ui.add_space(6.0);
                }
                // What the window has no room for is reached by scrolling.
                let body = ScrollArea::vertical().id_salt("sheet").max_height(room.y).min_scrolled_height(room.y);
                // The scroll bar then stands beside the content, not over its end.
                let long = Id::unique((self.id, "long"));
                let was_long = !self.title.is_empty() && ui.data(|d| d.get_temp(long)).unwrap_or(false);
                let around = if was_long { Margin { right: 14, ..super::RING } } else { super::RING };
                let shown = body.content_margin(around).auto_shrink([false, true]).show(ui, add);
                let is_long = shown.content_size.y > shown.inner_rect.height() + 1.0;
                ui.data_mut(|d| d.insert_temp(long, is_long));
                if is_long != was_long && !self.title.is_empty() {
                    ui.ctx().request_discard("the sheet makes room for its scroll bar");
                }
            });
        });
        let open = !shown.should_close();
        if !open {
            super::disappear(ctx, self.id);
        }
        open
    }
}

/// Says that a sheet is in front of the window in this frame. `Dialog` does so.
pub fn ask(ctx: &Context) {
    let now = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(Id::unique("asking"), now));
}

/// Whether a sheet is in front of the window in this frame.
pub fn is_asking(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp(Id::unique("asking"))) == Some(ctx.cumulative_pass_nr())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Waiting,
    Yes,
    No,
}

/// Asks before something that is hard to take back.
pub fn confirm(ctx: &Context, id: &str, title: &str, text: &str, yes: &str, danger: bool) -> Answer {
    let mut answer = Answer::Waiting;
    let open = Dialog::new(id, title).answered().show(ctx, |ui| {
        Txt::new(text).muted().line(21.0).show(ui);
        ui.add_space(16.0);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 28.0), Layout::right_to_left(Align::Center), |ui| {
            let accepted = if danger { Btn::danger(yes) } else { Btn::primary(yes) }.show(ui).clicked();
            let cancel = Btn::secondary("Cancel").show(ui);
            let nowhere = ui.memory(|m| m.focused()).is_none();
            if accepted || (!danger && nowhere && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                answer = Answer::Yes;
            } else if cancel.clicked() {
                answer = Answer::No;
            } else if danger && nowhere {
                // Enter must not do what is hard to take back.
                cancel.request_focus();
            }
        });
    });
    if !open && answer == Answer::Waiting { Answer::No } else { answer }
}
