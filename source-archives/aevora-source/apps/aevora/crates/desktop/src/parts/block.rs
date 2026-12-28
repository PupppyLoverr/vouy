use crate::kit::{Txt, checkbox_sized, focus_ring};
use crate::theme::{Level, raise, theme};
use core_model::projects::Tint;
use eframe::egui;
use egui::{Color32, CornerRadius, Id, Painter, Rangef, Rect, Response, Sense, Stroke, StrokeKind, Ui};
use egui::{UiBuilder, Vec2, WidgetInfo, pos2, vec2};

const RADIUS: u8 = 5;
/// The least height that has room for the line under the title.
const TALL: f32 = 34.0;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Event,
    /// A task with an hour, and whether it is done.
    Task(bool),
}

/// An event or a planned task in a grid of hours, or as one line in a month.
#[derive(Clone, Copy)]
pub struct Block<'a> {
    title: &'a str,
    under: &'a str,
    tint: Tint,
    kind: Kind,
    past: bool,
    selected: bool,
    lifted: bool,
    dragged: bool,
    /// Where something that lies over it begins.
    until: f32,
}

pub struct BlockShown {
    pub response: Response,
    pub toggled: bool,
    /// Where the words end. The line of now goes on after them.
    pub words: f32,
}

impl<'a> Block<'a> {
    fn new(title: &'a str, tint: Tint, kind: Kind) -> Self {
        Self {
            title,
            under: "",
            tint,
            kind,
            past: false,
            selected: false,
            lifted: false,
            dragged: false,
            until: f32::INFINITY,
        }
    }

    pub fn event(title: &'a str, tint: Tint) -> Self {
        Self::new(title, tint, Kind::Event)
    }

    /// `tint` is that of the project.
    pub fn task(title: &'a str, tint: Tint, done: bool) -> Self {
        Self::new(title, tint, Kind::Task(done))
    }

    /// The hours or the length. It has a line of its own in a block that is
    /// high enough, else it stands at the right end.
    pub fn under(mut self, under: &'a str) -> Self {
        self.under = under;
        self
    }

    pub fn past(mut self, past: bool) -> Self {
        self.past = past;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// The words end before `x`, where another block lies over it.
    pub fn until(mut self, x: f32) -> Self {
        self.until = x;
        self
    }

    /// What stays in its place while it is dragged.
    pub fn dragged(mut self, dragged: bool) -> Self {
        self.dragged = dragged;
        self
    }

    /// Draws the block and takes the pointer. `label` is what a screen reader
    /// says, such as "Check the proofs, 11:30 to 12:15, planned task".
    pub fn show(self, ui: &mut Ui, id: Id, rect: Rect, label: &str) -> BlockShown {
        let response = ui.interact(rect, id, Sense::click_and_drag());
        response.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, self.selected, label));
        let words = self.paint(ui, rect);
        let mut toggled = false;
        if let Kind::Task(done) = self.kind {
            let mut child = ui.new_child(UiBuilder::new().id_salt(id).max_rect(Self::box_in(rect)));
            if self.dragged {
                child.multiply_opacity(crate::kit::drag::LEFT);
            }
            child.set_clip_rect(rect.intersect(ui.clip_rect()));
            let name = format!("Done: {}", self.title);
            toggled = checkbox_sized(&mut child, done, &name, theme().muted, 13.0).clicked();
        }
        focus_ring(ui, &response, rect, RADIUS);
        BlockShown { response, toggled, words }
    }

    fn box_in(rect: Rect) -> Rect {
        let top = if rect.height() < 24.0 { (rect.height() - 17.0) / 2.0 } else { 3.0 };
        Rect::from_min_size(rect.min + vec2(9.0, top), Vec2::splat(17.0))
    }

    /// Draws all but the box. Returns where the words end.
    pub fn paint(self, ui: &Ui, rect: Rect) -> f32 {
        let t = theme();
        let look = t.tint(self.tint);
        let mut painter = ui.painter().clone();
        if self.dragged {
            painter.multiply_opacity(crate::kit::drag::LEFT);
        }
        let planned = self.kind == Kind::Task(false);
        let done = self.kind == Kind::Task(true);
        let fill = match self.kind {
            Kind::Task(false) => t.canvas,
            Kind::Task(true) => look.wash,
            Kind::Event if self.past => look.wash,
            Kind::Event => look.paper,
        };
        if self.lifted {
            raise(&painter, rect, RADIUS, fill, Level::Two);
        } else {
            painter.rect_filled(rect, CornerRadius::same(RADIUS), fill);
        }
        if planned {
            let line = Stroke::new(1.0, t.line_strong);
            painter.rect_stroke(rect, CornerRadius::same(RADIUS), line, StrokeKind::Inside);
        }
        if self.selected {
            let line = Stroke::new(1.5, look.solid);
            painter.rect_stroke(rect, CornerRadius::same(RADIUS), line, StrokeKind::Inside);
        }
        let bar = Rect::from_min_max(rect.min + vec2(3.0, 3.0), pos2(rect.min.x + 6.0, rect.max.y - 3.0));
        painter.rect_filled(bar, 2.0, look.solid);

        let left = rect.min.x + if self.kind == Kind::Event { 10.0 } else { 30.0 };
        let room = Rect::from_min_max(pos2(left, rect.min.y), pos2(rect.max.x.min(self.until) - 6.0, rect.max.y));
        if room.width() < 6.0 {
            return left;
        }
        let ink = match self.kind {
            Kind::Event => look.text,
            _ if done => t.faint,
            _ => t.text,
        };
        let side = if self.kind == Kind::Event { look.text.gamma_multiply(0.86) } else { t.muted };
        let line = |text: &str, color: Color32| Txt::new(text).size(12.0).line(16.0).color(color).one_line();
        let title = line(self.title, ink).medium().strike(done);
        let under = line(self.under, side).even();
        let low = rect.height() < 24.0;
        let top = if low { rect.center().y - 8.0 } else { rect.min.y + 3.0 };
        let painter = painter.with_clip_rect(painter.clip_rect().intersect(rect));
        if !self.under.is_empty() && rect.height() >= TALL {
            let (title, under) = (title.galley(ui, room.width()), under.galley(ui, room.width()));
            let end = left + title.size().x.max(under.size().x);
            painter.galley(pos2(left, top), title, ink);
            painter.galley(pos2(left, top + 16.0), under, side);
            return end;
        }
        let under = under.galley(ui, room.width());
        let wanted = title.galley(ui, f32::INFINITY).size().x + 8.0 + under.size().x;
        let beside = !self.under.is_empty() && low && wanted <= room.width();
        if beside {
            painter.galley(pos2(room.max.x - under.size().x, top), under, side);
        }
        let title = title.galley(ui, room.width());
        let end = left + title.size().x;
        painter.galley(pos2(left, top), title, ink);
        if beside { room.max.x } else { end }
    }
}

/// The place that something will take when it is let go.
pub fn drop_block(ui: &Ui, rect: Rect, hours: &str, length: &str) {
    let ink = theme().accent_text;
    crate::kit::drag::paint_place(ui, rect, RADIUS);
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let line = |text: &str| Txt::new(text).size(12.0).line(16.0).color(ink).even();
    let at = rect.min + vec2(8.0, if rect.height() < 24.0 { (rect.height() - 16.0) / 2.0 } else { 4.0 });
    painter.galley(at, line(hours).medium().one_line().galley(ui, rect.width() - 12.0), ink);
    if rect.height() >= TALL {
        painter.galley(at + vec2(0.0, 16.0), line(length).one_line().galley(ui, rect.width() - 12.0), ink);
    }
}

/// The line of now over the column of today, with an upright mark at its left.
/// `blocks` are those that it crosses, with where their words end: there it is
/// weaker, and it leaves the words free.
pub fn now_line(painter: &Painter, x: Rangef, y: f32, blocks: &[(Rect, f32)]) {
    let color = theme().accent;
    let mut from = x.min;
    let mut crossed: Vec<_> = blocks.iter().filter(|(rect, _)| rect.y_range().contains(y)).collect();
    crossed.sort_by(|a, b| a.0.min.x.total_cmp(&b.0.min.x));
    let line = |from: f32, to: f32, strong: f32| {
        if to > from {
            painter.hline(from..=to, y, Stroke::new(2.0, color.gamma_multiply(strong)));
        }
    };
    for (rect, words) in crossed {
        line(from, rect.min.x, 1.0);
        line((words + 6.0).max(from), rect.max.x.min(x.max), 0.45);
        from = from.max(rect.max.x);
    }
    line(from, x.max, 1.0);
    painter.rect_filled(Rect::from_center_size(pos2(x.min, y), vec2(3.0, 12.0)), 1.5, color);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn a_planned_task_is_ticked_in_its_block_at_every_height() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let told = seen.clone();
        let mut harness = Harness::builder().with_size([400.0, 200.0]).build_ui(move |ui| {
            crate::fonts::install(ui.ctx());
            crate::theme::apply(ui.ctx(), crate::theme::Theme::light(), true);
            for (i, height) in [18.0, 24.0, 90.0].into_iter().enumerate() {
                let rect = Rect::from_min_size(pos2(10.0 + 120.0 * i as f32, 10.0), vec2(110.0, height));
                let name = ["one", "two", "three"][i];
                let block = Block::task(name, Tint::Pink, false).under("1 h 30");
                let shown = block.show(ui, Id::unique(name), rect, name);
                assert!(shown.words <= rect.max.x);
                if shown.toggled {
                    told.borrow_mut().push(format!("{name} done"));
                }
                if shown.response.clicked() {
                    told.borrow_mut().push(name.to_string());
                }
            }
        });
        harness.run_steps(2);
        for name in ["Done: one", "Done: two", "Done: three", "two"] {
            harness.get_by_label(name).click();
            harness.run_steps(2);
        }
        assert_eq!(*seen.borrow(), ["one done", "two done", "three done", "two"]);
    }
}
