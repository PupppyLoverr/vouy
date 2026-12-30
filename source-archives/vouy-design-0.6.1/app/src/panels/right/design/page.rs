//! What shows while nothing is selected.

use gpui::{AnyElement, Context, Window, div, prelude::*, px};

use super::*;
use crate::overlays::picker::Target;
use crate::theme::Theme;
use crate::ui::{self, Tips, row, section};
use crate::workspace::Workspace;

impl Workspace {
    pub fn page_section(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = Theme::get(cx);
        let color = self.color_row(Target::Page, window, cx);
        let mut out = vec![section("Page", None, vec![row(vec![color])], cx)];
        out.extend(self.mode_section(cx));
        let styles = self.ed.styles();
        if !styles.is_empty() {
            let rows = styles.iter().enumerate().map(|(i, style)| {
                let key = style.key.clone();
                div()
                    .h(px(28.))
                    .px(px(7.))
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .child(ui::icon(style_icon(style.property), 12., t.muted))
                    .child(div().flex_1().min_w_0().truncate().child(style.name.clone()))
                    .child(ui::tool(("style-delete", i), "minus", false, true, cx).tip("Delete this style. Layers keep their look.").on_click(cx.listener(
                        move |this, _, _, cx| {
                            let done = this.ed.delete_style(&key);
                            this.check(done, cx);
                        },
                    )))
                    .into_any_element()
            });
            out.push(section("Styles", None, rows.collect(), cx));
        }
        out
    }
}
