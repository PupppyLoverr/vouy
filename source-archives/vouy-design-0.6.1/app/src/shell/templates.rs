//! Whole designs to start from: a row on the start screen, and a page with all of them.

use gpui::{AnyElement, Context, FontWeight, Role, div, prelude::*, px};
use vouy_design_core::Editor;
use vouy_design_core::blocks::{self, Block};

use super::home::{CARD_GAP, card_width, words};
use crate::panels::left::blocks::block_picture;
use crate::theme::Theme;
use crate::ui::{self, Tips};
use crate::workspace::Workspace;

/// A kind of template on the page with all of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sort {
    All,
    Apps,
    Websites,
    Slides,
    Social,
}

impl Sort {
    const EACH: [(Sort, &str); 5] =
        [(Sort::All, "All"), (Sort::Apps, "Apps"), (Sort::Websites, "Websites"), (Sort::Slides, "Slides"), (Sort::Social, "Social")];

    fn of(template: &Block) -> Sort {
        match template.id {
            "pitch" => Sort::Slides,
            "social" => Sort::Social,
            "dashboard" => Sort::Apps,
            id if id.ends_with("-app") || id.ends_with("-flow") => Sort::Apps,
            _ => Sort::Websites,
        }
    }
}

impl Workspace {
    pub fn show_templates(&mut self, sort: Option<Sort>, cx: &mut Context<Self>) {
        self.recents.templates = sort;
        self.scrolls.home.set_offset(Default::default());
        cx.notify();
    }

    pub fn template_cards(&mut self, list: Vec<&'static Block>, across: usize, room: f32, cx: &mut Context<Self>) -> AnyElement {
        self.draw_blocks(list.iter().copied(), cx);
        let t = Theme::get(cx);
        let card = card_width(across, room);
        let cards = list.into_iter().map(|b| {
            ui::stop(div().id(b.id))
                .role(Role::Button)
                .aria_label(format!("{}. {}", b.name, b.about))
                .debug_selector(|| format!("template-{}", b.id))
                .w(px(card))
                .rounded(px(12.))
                .cursor_pointer()
                .group("card")
                .tip("Start with this design")
                .child(
                    block_picture(self.shelf.blocks.get(b), (card * 0.6).round(), &t)
                        .p(px(12.))
                        .rounded(px(12.))
                        .group_hover("card", |s| s.border_color(t.faint)),
                )
                .child(words(b.name, b.about, &t))
                .on_click(cx.listener(move |this, _, _, cx| this.start_from(b, cx)))
        });
        div().flex().flex_wrap().gap_x(px(CARD_GAP)).gap_y(px(26.)).children(cards.collect::<Vec<_>>()).into_any_element()
    }

    /// All templates, or one kind of them.
    pub fn templates_page(&mut self, sort: Sort, room: f32, cx: &mut Context<Self>) -> AnyElement {
        let room = room.min(960.);
        let across = (room / 200.).floor().clamp(2., 4.) as usize;
        let back = ui::tool("templates-back", "chevron-left", false, true, cx)
            .debug_selector(|| "templates-back".into())
            .tip("Back to the start")
            .on_click(cx.listener(|this, _, _, cx| this.show_templates(None, cx)));
        let title = div().text_size(px(24.)).line_height(px(32.)).font_weight(FontWeight::SEMIBOLD).child("Templates");
        let kinds = Sort::EACH.map(|(kind, name)| {
            ui::word(name, name, kind == sort, cx)
                .debug_selector(move || format!("kind-{name}"))
                .aria_selected(kind == sort)
                .h(px(28.))
                .text_size(px(13.))
                .on_click(cx.listener(move |this, _, _, cx| this.show_templates(Some(kind), cx)))
        });
        let list = blocks::templates().filter(|b| sort == Sort::All || Sort::of(b) == sort).collect();
        div()
            .w(px(room))
            .pt(px(64.))
            .pb(px(40.))
            .flex()
            .flex_col()
            .child(div().flex().items_center().gap(px(6.)).child(back).child(title))
            .child(div().mt(px(14.)).mb(px(20.)).flex().flex_wrap().gap(px(4.)).children(kinds))
            .child(self.template_cards(list, across, room, cx))
            .into_any_element()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_templates() {
        for (kind, name) in &Sort::EACH[1..] {
            assert!(blocks::templates().any(|b| Sort::of(b) == *kind), "{name}");
        }
    }
}
