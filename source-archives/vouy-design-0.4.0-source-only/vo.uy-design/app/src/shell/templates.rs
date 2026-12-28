//! Whole designs to start from, on the start screen.

use gpui::{AnyElement, Context, FontWeight, Role, div, prelude::*, px};
use vouy_design_core::Editor;
use vouy_design_core::blocks::{self, Block};

use crate::panels::left::blocks::block_picture;
use crate::theme::Theme;
use crate::ui::{self, Tips};
use crate::workspace::Workspace;

impl Workspace {
    pub fn templates_found(wanted: &str) -> Vec<&'static Block> {
        blocks::templates().filter(|b| b.name.to_lowercase().contains(wanted)).collect()
    }

    /// The templates whose names contain `wanted`, or nothing when there is none. `room` is how wide the row may be.
    pub fn home_templates(&mut self, wanted: &str, room: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let found = Self::templates_found(wanted);
        if found.is_empty() {
            return None;
        }
        self.draw_blocks(blocks::templates(), cx);
        let t = Theme::get(cx);
        let across = (room / 165.).floor().clamp(1., 6.);
        let card = ((room - 16. * (across - 1.)) / across).floor();
        let cards = found.into_iter().map(|b| {
            ui::stop(div().id(b.id))
                .role(Role::Button)
                .aria_label(format!("{}. {}", b.name, b.about))
                .debug_selector(|| format!("template-{}", b.id))
                .w(px(card))
                .flex()
                .flex_col()
                .cursor_pointer()
                .group("template")
                .tip(format!("Start with this design. {}.", b.about))
                .child(
                    block_picture(self.shelf.blocks.get(b), (card * 0.6).min(200.).round(), &t).p(px(12.)).group_hover("template", |s| s.border_color(t.faint)),
                )
                .child(div().px(px(2.)).pt(px(8.)).truncate().font_weight(FontWeight::MEDIUM).child(b.name))
                .child(div().px(px(2.)).truncate().text_size(px(11.5)).text_color(t.faint).child(b.about))
                .on_click(cx.listener(move |this, _, _, cx| this.start_from(b, cx)))
        });
        let cards: Vec<_> = cards.collect();
        Some(div().flex().flex_wrap().gap(px(16.)).gap_y(px(20.)).children(cards).into_any_element())
    }

    /// The template is the start of the document, not a step to undo.
    pub fn start_from(&mut self, template: &Block, cx: &mut Context<Self>) {
        let made = template.document();
        if let Some(ed) = self.check(made, cx) {
            self.begin(Editor::open(ed.doc));
            cx.notify();
        }
    }
}
