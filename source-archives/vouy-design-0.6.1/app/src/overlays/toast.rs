//! Short messages over the tools, or under the header where there are none.

use gpui::{AnyElement, Context, SharedString, div, prelude::*, px};

use crate::shell::{DOCK, EDGE};
use crate::theme::Theme;
use crate::ui::{self, GAP};
use crate::workspace::Workspace;

impl Workspace {
    pub fn toast_layer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = Theme::get(cx);
        let toast = self.toast.as_ref()?;
        let body = ui::float(&t)
            .id("toast")
            .role(gpui::Role::Alert)
            .aria_label(toast.text.clone())
            .max_w(px(520.))
            .px(px(14.))
            .py(px(9.))
            .flex()
            .items_center()
            .gap(px(8.))
            .occlude()
            .cursor_pointer()
            .text_color(t.soft)
            .child(ui::icon(toast.icon(), 13., if toast.bad { t.danger } else { t.soft }))
            .child(div().flex_1().min_w_0().child(toast.text.clone()))
            .on_click(cx.listener(|this, _, _, cx| {
                this.toast = None;
                cx.notify();
            }));
        let body = ui::appear(SharedString::from(format!("toast-{}", toast.serial)), body, 6., cx);
        let line = div().absolute().flex().justify_center().child(body);
        let line = if self.home || self.preview || self.dialog.is_some() {
            line.top(px(60.)).left_0().right_0()
        } else {
            let free = self.free();
            line.left(px(free.x)).w(px(free.w)).bottom(px(EDGE + GAP + self.timeline_height() + DOCK.max(self.ai_height()) + 8.))
        };
        // Above the dialogs, which may be what it is about.
        Some(gpui::deferred(line).priority(4).into_any_element())
    }
}
