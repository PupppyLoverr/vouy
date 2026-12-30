//! Contrast and shades in the color picker, and the colors of a picture.

use std::collections::HashMap;

use gpui::{AnyElement, ClipboardItem, Context, FontWeight, SharedString, div, prelude::*, px};
use vouy_design_core::doc::{Color, NodeKind, Paint, PaintKind};
use vouy_design_core::ops::colors::{Legible, STEPS, hue_name, palette, scale};

use crate::overlays::picker::{Target, paint_color, swatch};
use crate::theme::Theme;
use crate::ui::{self, Tips};
use crate::workspace::Workspace;

const IN_PICTURE: usize = 6;

#[derive(Default)]
pub struct Shades {
    /// The scale that is shown. It stays while one of its colors is picked.
    shown: Vec<Color>,
    /// The colors of pictures by their hash. Empty while they are being worked out.
    pictures: HashMap<String, Vec<Color>>,
}

impl Workspace {
    pub fn picker_extras(&mut self, target: Target, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(color) = self.picker_color() else { return Vec::new() };
        let mut out = vec![self.shade_row(color, cx)];
        let texts = self.nodes().all(|n| matches!(n.kind, NodeKind::Text(_)));
        if texts
            && matches!(target, Target::Fill(_))
            && let Some(now) = self.ed.editable_selection().first().and_then(|id| self.ed.legible(*id))
        {
            out.insert(0, self.contrast_row(now, cx));
        }
        out
    }

    fn contrast_row(&self, now: Legible, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let sample = div()
            .w(px(30.))
            .h(px(24.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .border_1()
            .border_color(t.ring)
            .bg(paint_color(now.back))
            .text_color(paint_color(now.front))
            .font_weight(FontWeight::MEDIUM)
            .child("Aa");
        let level = |name: &'static str, least: f32, cx: &mut Context<Self>| {
            let id = SharedString::from(format!("contrast-{name}"));
            if now.ratio >= least {
                let done = div().id(id).h(px(24.)).px(px(6.)).flex().items_center().gap(px(4.)).text_color(t.soft);
                return done.child(ui::icon("check", 11., t.soft)).child(name).help(format!("Passes {name}: at least {least}")).into_any_element();
            }
            ui::word(id, format!("Fix {name}"), true, cx)
                .debug_selector(move || format!("fix-{name}"))
                .h(px(24.))
                .px(px(7.))
                .text_size(px(12.5))
                .tip(format!("Use the closest color with a contrast of {least}"))
                .on_click(cx.listener(move |this, _, _, cx| this.fix_contrast(least, cx)))
                .into_any_element()
        };
        div()
            .flex()
            .items_center()
            .gap(px(7.))
            .text_size(px(12.5))
            .child(sample)
            .child(
                div()
                    .id("contrast")
                    .debug_selector(|| "contrast".into())
                    .flex_1()
                    .font_weight(FontWeight::MEDIUM)
                    .child(format!("{:.2}", (now.ratio * 100.).floor() / 100.))
                    .help("Contrast with what is behind the text"),
            )
            .child(level("AA", now.needs(), cx))
            .child(level("AAA", now.best(), cx))
            .into_any_element()
    }

    pub fn fix_contrast(&mut self, least: f32, cx: &mut Context<Self>) {
        self.ed.commit_live();
        let ids = self.ed.editable_selection();
        let done = self.ed.make_legible(&ids, Some(least));
        self.check(done, cx);
        self.reread_pick();
        cx.notify();
    }

    fn shade_row(&mut self, color: Color, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let plain = color.to_hex();
        if !self.extra.shades.shown.iter().any(|c| c.to_hex() == plain) {
            self.extra.shades.shown = scale(color).map(|(_, c)| c).to_vec();
        }
        let shown = self.extra.shades.shown.clone();
        let cells = shown.into_iter().enumerate().map(|(i, c)| {
            let on = c.to_hex() == plain;
            let mark = if vouy_design_core::ops::colors::to_oklch(c).l > 0.6 { gpui::black() } else { gpui::white() };
            ui::stop(div().id(("shade", i)))
                .debug_selector(move || format!("shade-{i}"))
                .role(gpui::Role::Button)
                .aria_label(SharedString::from(format!("Shade {}", STEPS[i])))
                .flex_1()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .bg(paint_color(c))
                .when(i == 0, |d| d.rounded_l(px(5.)))
                .when(i + 1 == STEPS.len(), |d| d.rounded_r(px(5.)))
                .when(on, |d| d.child(div().size(px(5.)).rounded_full().bg(mark)))
                .tip(format!("{}  #{}", STEPS[i], c.to_hex()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.pick_color(c, cx);
                    this.ed.commit_live();
                }))
        });
        let cells: Vec<_> = cells.collect();
        div()
            .flex()
            .items_center()
            .gap(px(5.))
            .child(div().flex_1().h(px(20.)).flex().rounded(px(6.)).overflow_hidden().border_1().border_color(t.ring).children(cells))
            .child(
                ui::tool("shades-save", "plus", false, true, cx)
                    .debug_selector(|| "shades-save".into())
                    .tip("Save these shades as color variables")
                    .on_click(cx.listener(move |this, _, _, cx| this.save_shades(color, cx))),
            )
            .into_any_element()
    }

    pub fn save_shades(&mut self, color: Color, cx: &mut Context<Self>) {
        self.ed.commit_live();
        let made = self.ed.add_color_scale(color, hue_name(color));
        if let Some(ids) = self.check(made, cx) {
            let name = ids.first().and_then(|id| self.ed.doc.variables.get(id)).map(|v| v.name.trim_end_matches("/50").to_string()).unwrap_or_default();
            self.say(format!("{name}/50 to {name}/950 are in the variables now."), false, cx);
        }
    }

    /// The main colors of the picture in the selected layer, worked out away from the main thread.
    pub fn picture_colors(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let hash = self.nodes().next()?.fills.iter().rev().find_map(|p| match &p.kind {
            PaintKind::Image { image_ref, .. } => Some(image_ref.clone()),
            _ => None,
        })?;
        let Some(colors) = self.extra.shades.pictures.get(&hash) else {
            let bytes = self.ed.doc.images.get(&hash)?.clone();
            self.extra.shades.pictures.insert(hash.clone(), Vec::new());
            cx.spawn(async move |this, cx| {
                let found = cx.background_executor().spawn(async move { palette(&bytes, IN_PICTURE).unwrap_or_default() }).await;
                let _ = this.update(cx, |this, cx| {
                    this.extra.shades.pictures.insert(hash, found);
                    cx.notify();
                });
            })
            .detach();
            return None;
        };
        if colors.is_empty() {
            return None;
        }
        let t = Theme::get(cx);
        let colors = colors.clone();
        let all = colors.clone();
        let cells: Vec<_> = colors
            .into_iter()
            .enumerate()
            .map(|(i, c)| {
                ui::stop(swatch(Some(&Paint::solid(c)), 22., cx).id(("picture-color", i)))
                    .debug_selector(move || format!("picture-color-{i}"))
                    .role(gpui::Role::Button)
                    .aria_label(SharedString::from(format!("Copy #{}", c.to_hex())))
                    .cursor_pointer()
                    .tip(format!("Copy #{}", c.to_hex()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(format!("#{}", c.to_hex())));
                        this.hint(format!("#{} is copied. Paste it onto a layer to fill it.", c.to_hex()), cx);
                    }))
            })
            .collect();
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(div().flex_none().text_color(t.muted).child("Colors"))
                .child(div().flex_1().min_w_0().flex().flex_wrap().justify_end().gap(px(4.)).children(cells))
                .child(
                    ui::tool("picture-colors-save", "plus", false, true, cx)
                        .debug_selector(|| "picture-colors-save".into())
                        .tip("Save these colors as variables")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let named: Vec<(String, Color)> = all.iter().enumerate().map(|(i, c)| (format!("Picture/{}", i + 1), *c)).collect();
                            let made = this.ed.add_colors(&named);
                            if this.check(made, cx).is_some() {
                                this.say("The colors are in the variables now.", false, cx);
                            }
                        })),
                )
                .into_any_element(),
        )
    }
}
