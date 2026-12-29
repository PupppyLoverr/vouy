//! One row of buttons for everything the selection does not have yet. Each of them gets a section of its own once it is there.

use gpui::{AnyElement, Context, div, prelude::*, px};
use vouy_design_core::doc::*;

use crate::overlays::menus::Menu;
use crate::panels::right::*;
use crate::theme::Theme;
use crate::ui;
use crate::workspace::Workspace;

impl Workspace {
    pub fn add_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let all = |f: fn(&Node) -> bool| self.nodes().all(f);
        let mut chips = Vec::new();
        // The line of an arrow has its own section, and there is nothing to fill.
        let arrows = all(|n| matches!(n.kind, NodeKind::Connector(_)));
        if !arrows && all(|n| !matches!(n.kind, NodeKind::Group | NodeKind::Line)) && !self.has_paints(false) {
            let add = ui::add_chip("add-fill", "Fill", "Add a fill", cx).on_click(cx.listener(|this, _, _, cx| this.add_paint(false, cx)));
            chips.extend([Some(add.into_any_element()), self.empty_style(StyleProperty::Fill, cx)]);
        }
        if !arrows && all(|n| !matches!(n.kind, NodeKind::Group)) && !self.has_paints(true) {
            let add = ui::add_chip("add-stroke", "Stroke", "Add a stroke", cx).on_click(cx.listener(|this, _, _, cx| this.add_paint(true, cx)));
            chips.extend([Some(add.into_any_element()), self.empty_style(StyleProperty::Stroke, cx)]);
        }
        if !arrows && !self.has_effects() {
            let add = ui::add_chip("add-effect", "Effect", "Add an effect", cx)
                .on_click(cx.listener(|this, e, _, cx| this.open_menu(Menu::Choose(Choice::AddEffect), e, cx)));
            chips.extend([Some(add.into_any_element()), self.empty_style(StyleProperty::Effect, cx)]);
        }
        let points = self.precise.points.is_some();
        if !points && all(|n| n.kind.frame_props().is_some()) && !self.has_grids() {
            chips.push(Some(
                ui::add_chip("add-grid", "Grid", "Add a layout grid", cx).on_click(cx.listener(|this, _, _, cx| this.add_grid(cx))).into_any_element(),
            ));
        }
        if !points && !self.has_presets() {
            chips.push(Some(
                ui::add_chip("add-export", "Export", "Add an export", cx).on_click(cx.listener(|this, _, _, cx| this.add_preset(cx))).into_any_element(),
            ));
        }
        let chips: Vec<_> = chips.into_iter().flatten().collect();
        let t = Theme::get(cx);
        (!chips.is_empty()).then(|| div().p(px(12.)).flex().flex_wrap().gap(px(5.)).border_t_1().border_color(t.ring).children(chips).into_any_element())
    }

    /// The list of styles behind a chip, once the document has one that fits.
    fn empty_style(&self, property: StyleProperty, cx: &mut Context<Self>) -> Option<AnyElement> {
        let any = self.ed.styles().into_iter().any(|s| s.property == property);
        any.then(|| self.style_button(property, cx).ml(px(-4.)).into_any_element())
    }
}
