//! Takes a plain background away from the selected picture.

use gpui::{AnyElement, Context, prelude::*, px};
use vouy_design_core::doc::PaintKind;
use vouy_design_core::ops::cutout::cut_out;

use crate::commands::Cmd;
use crate::extra::ExtraCmd;
use crate::ui::{self, Tips};
use crate::workspace::Workspace;

const TOLERANCE: f32 = 28.;

impl Workspace {
    /// The picture of the one layer that is selected.
    pub(super) fn lone_picture(&self) -> Option<String> {
        let [id] = self.ed.editable_selection()[..] else { return None };
        self.ed.doc.get(id)?.fills.iter().rev().filter(|p| p.visible).find_map(|p| match &p.kind {
            PaintKind::Image { image_ref, .. } => Some(image_ref.clone()),
            _ => None,
        })
    }

    pub fn can_cut_out(&self) -> bool {
        !self.extra.cutting && self.lone_picture().is_some()
    }

    pub fn remove_backdrop(&mut self, cx: &mut Context<Self>) {
        self.settle(cx);
        let Some(hash) = self.lone_picture() else { return };
        let Some(bytes) = self.ed.doc.images.get(&hash).cloned() else { return };
        let ids = self.ed.editable_selection();
        self.extra.cutting = true;
        cx.spawn(async move |this, cx| {
            let made = cx.background_executor().spawn(async move { cut_out(&bytes, TOLERANCE) }).await;
            let _ = this.update(cx, |this, cx| {
                this.extra.cutting = false;
                // The layer may be gone by now, or another file may be open.
                let done = made.and_then(|bytes| this.ed.swap_picture(&ids, &hash, bytes));
                this.check(done, cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn cut_out_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.lone_picture()?;
        let busy = self.extra.cutting;
        let button = ui::button("cut-out", if busy { "Working" } else { "Remove plain background" }, false, cx)
            .debug_selector(|| "cut-out".into())
            .flex_1()
            .rounded(px(8.))
            .h(px(ui::LINE))
            .text_size(px(12.5))
            .cmd_tip(Cmd::Extra(ExtraCmd::CutOut))
            .when(busy, |d| d.opacity(0.5))
            .when(!busy, |d| d.on_click(cx.listener(|this, _, _, cx| this.remove_backdrop(cx))));
        Some(ui::row(vec![button.into_any_element()]))
    }
}
