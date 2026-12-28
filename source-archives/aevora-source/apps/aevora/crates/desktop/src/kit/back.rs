use eframe::egui;
use egui::{Context, FocusDirection, Id};

/// How many passes something that closed may keep the keyboard for itself.
const PATIENCE: u8 = 4;

/// Gives the keyboard back to the control that had it before something opened
/// over or beside it, unless another control took it.
#[derive(Default)]
pub struct Return {
    /// The control, and whether it showed its ring.
    from: Option<(Id, bool)>,
    /// What opens lies over everything, so its own controls go with it.
    covers: bool,
    within: Option<Id>,
    open: bool,
    left: u8,
}

impl Return {
    pub fn covering() -> Self {
        Self { covers: true, ..Self::default() }
    }

    /// Belongs at the end of every frame. `open` is about what covers the
    /// control.
    pub fn settle(&mut self, ctx: &Context, open: bool) {
        if std::mem::replace(&mut self.open, open) && !open {
            self.left = PATIENCE;
        }
        let focused = ctx.memory(|m| m.focused());
        if open {
            self.within = focused.filter(|_| self.covers);
            return;
        }
        if self.left == 0 {
            self.from = focused.map(|id| (id, shows_ring(ctx, id)));
            return;
        }
        if focused.is_some() && focused != self.within {
            self.left -= 1;
            ctx.request_repaint();
            return;
        }
        self.left = 0;
        let Some((id, ring)) = self.from.filter(|(id, _)| ctx.read_response(*id).is_some()) else { return };
        ctx.memory_mut(|m| m.request_focus(id));
        if ring && !ctx.input(|i| i.pointer.any_pressed()) {
            ctx.data_mut(|d| d.insert_temp(returned(), id));
        }
    }
}

fn returned() -> Id {
    Id::unique("the keyboard came back")
}

/// Gives a control the keyboard after a key that led to it, so that it shows
/// its ring.
pub fn bring(ctx: &Context, id: Id) {
    ctx.memory_mut(|m| m.request_focus(id));
    ctx.data_mut(|d| d.insert_temp(returned(), id));
}

/// Whether the keyboard was brought to a control with keys and not by a click.
pub fn shows_ring(ctx: &Context, id: Id) -> bool {
    let (focused, via) = ctx.memory(|m| (m.has_focus(id), m.focused_via()));
    if !focused || via.is_some_and(|via| via != FocusDirection::None) {
        return focused;
    }
    if ctx.input(|i| i.pointer.any_pressed()) {
        ctx.data_mut(|d| d.remove::<Id>(returned()));
    }
    ctx.data(|d| d.get_temp(returned())) == Some(id)
}
