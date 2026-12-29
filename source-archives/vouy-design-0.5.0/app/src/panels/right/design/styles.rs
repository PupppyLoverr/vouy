//! Named styles that layers share.

use gpui::{AnyElement, Context, SharedString, Window, div, prelude::*, px};
use vouy_design_core::doc::*;

use crate::overlays::menus::Menu;
use crate::panels::right::*;
use crate::ui::{self, Tips};
use crate::workspace::Workspace;

impl Workspace {
    pub fn style_button(&self, property: StyleProperty, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let linked = self.common(|n| n.style_refs.get(style_slot(property)).cloned()).any();
        ui::tool(SharedString::from(format!("styles-{property:?}")), "grid", linked, true, cx)
            .tip("Styles")
            .on_click(cx.listener(move |this, e, _, cx| this.open_menu(Menu::Choose(Choice::Style(property)), e, cx)))
    }

    pub fn style_menu(&mut self, property: StyleProperty, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(name) = self.naming_style.as_ref().map(|key| self.ed.doc.style_name(key).to_string()) {
            let field = self.field(Key::StyleName, &name, window, cx);
            let field = ui::field_box("style-name", cx).flex_none().w_full().child(field);
            return div().p(px(4.)).flex().flex_col().gap(px(4.)).child(ui::menu_title("Name of the style", cx)).child(field).into_any_element();
        }
        let slot = style_slot(property);
        let linked = self.common(|n| n.style_refs.get(slot).cloned());
        let styles: Vec<_> = self.ed.styles().into_iter().filter(|s| s.property == property).collect();
        let rows = styles.iter().enumerate().map(|(i, style)| {
            let key = style.key.clone();
            ui::menu_row(("style", i), style.name.clone(), None, linked == Common::One(style.key.clone()), true, cx).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.menu = None;
                    this.end_text(cx);
                    let ids = this.ed.editable_selection();
                    let done = this.ed.apply_style(&ids, &key);
                    this.check(done, cx);
                },
            ))
        });
        let rows: Vec<_> = rows.collect();
        let first = self.ed.top_selection().first().copied();
        let mut body = div().flex().flex_col().child(ui::menu_title(if rows.is_empty() { "No styles yet" } else { "Styles" }, cx)).children(rows);
        if let (Some(id), false) = (first, linked.any()) {
            body = body.child(ui::menu_row("style-new", "Save as a style", None, false, true, cx).on_click(cx.listener(move |this, _, _, cx| {
                this.menu = None;
                this.end_text(cx);
                let name = this.ed.doc.get(id).map(|n| n.name.clone()).unwrap_or_else(|| "Style".into());
                let made = this.ed.create_style(&name, property, id);
                if this.check(made, cx).is_some() {
                    this.say(format!("Saved the style {name}."), false, cx);
                }
            })));
        }
        if linked.any() {
            if let (Some(id), Some(key)) = (first, linked.clone().one()) {
                body =
                    body.child(ui::menu_row("style-update", "Update from this layer", None, false, true, cx).on_click(cx.listener(move |this, _, _, cx| {
                        this.menu = None;
                        let done = this.ed.update_style_from(&key, id);
                        this.check(done, cx);
                    })));
            }
            if let Some(key) = linked.one() {
                body = body.child(ui::menu_row("style-rename", "Rename", None, false, true, cx).debug_selector(|| "style-rename".into()).on_click(
                    cx.listener(move |this, _, window, cx| {
                        let name = this.ed.doc.style_name(&key).to_string();
                        this.naming_style = Some(key.clone());
                        this.field(Key::StyleName, &name, window, cx).update(cx, |f, cx| {
                            f.sync(&name, cx);
                            f.edit(window, cx);
                        });
                        cx.notify();
                    }),
                ));
            }
            body = body.child(ui::menu_row("style-unlink", "Unlink", None, false, true, cx).on_click(cx.listener(move |this, _, _, cx| {
                this.menu = None;
                let ids = this.ed.editable_selection();
                let done = this.ed.unlink_style(&ids, property);
                this.check(done, cx);
            })));
        }
        body.into_any_element()
    }
}

/// The name under which a layer keeps its link to a style.
pub fn style_slot(property: StyleProperty) -> &'static str {
    match property {
        StyleProperty::Fill => "fill",
        StyleProperty::Stroke => "stroke",
        StyleProperty::Text => "text",
        StyleProperty::Effect => "effect",
        StyleProperty::Grid => "grid",
    }
}

pub fn style_icon(property: StyleProperty) -> &'static str {
    match property {
        StyleProperty::Text => "st-text",
        StyleProperty::Effect => "opacity",
        StyleProperty::Stroke => "weight",
        _ => "st-box",
    }
}
