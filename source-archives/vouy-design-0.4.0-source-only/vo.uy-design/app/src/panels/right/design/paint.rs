//! Fills and strokes.

use std::sync::Arc;

use gpui::{AnyElement, Context, RenderImage, SharedString, Window, div, img, prelude::*, px};
use vouy_design_core::Editor;
use vouy_design_core::doc::*;
use vouy_design_core::ops::GRADIENT_PRESETS;

use crate::overlays::picker::Target;
use crate::panels::right::bind::Slot;
use crate::panels::right::*;
use crate::theme::Theme;
use crate::thumbs;
use crate::ui::{self, Tips, section};
use crate::workspace::Workspace;

impl Workspace {
    pub fn has_paints(&self, stroke: bool) -> bool {
        self.nodes().any(|n| !paints(n, stroke).is_empty())
    }

    pub fn add_paint(&mut self, stroke: bool, cx: &mut Context<Self>) {
        self.change(cx, |n| {
            let color = if stroke || matches!(n.kind, NodeKind::Text(_)) { Color::BLACK } else { Color::rgb(0xD9, 0xD9, 0xD9) };
            if stroke && n.stroke.weight <= 0. {
                n.stroke.weight = 1.;
            }
            edit_paints(n, stroke, |list| list.push(Paint::solid(color)));
        })
    }

    pub fn paint_section(&mut self, stroke: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let same = self.common(|n| Some(paints(n, stroke).clone()));
        let add = ui::tool(if stroke { "add-stroke" } else { "add-fill" }, "plus", false, true, cx)
            .debug_selector(move || if stroke { "add-stroke" } else { "add-fill" }.into())
            .tip(if stroke { "Add a stroke" } else { "Add a fill" })
            .on_click(cx.listener(move |this, _, _, cx| this.add_paint(stroke, cx)));
        let head = div()
            .flex()
            .gap(px(1.))
            .children((stroke && matches!(same, Common::One(_))).then(|| ui::more("Stroke", self.stroke_is_special(), cx)))
            .child(self.style_button(if stroke { StyleProperty::Stroke } else { StyleProperty::Fill }, cx))
            .child(
                ui::tool(if stroke { "stroke-ready" } else { "fill-ready" }, "star", self.samples.gradients_open[stroke as usize], true, cx)
                    .debug_selector(move || if stroke { "stroke-ready" } else { "fill-ready" }.into())
                    .tip("Ready gradients")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.samples.gradients_open[stroke as usize] ^= true;
                        cx.notify();
                    })),
            )
            .child(add)
            .into_any_element();
        let mut rows = Vec::new();
        match same {
            Common::One(list) => {
                // The last paint is on top, so it comes first.
                for i in (0..list.len()).rev() {
                    let target = if stroke { Target::Stroke(i as u8) } else { Target::Fill(i as u8) };
                    let shown = list[i].visible;
                    let color = self.color_row(target, window, cx);
                    rows.push(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(2.))
                            .child(color)
                            .child(
                                ui::tool((if stroke { "stroke-eye" } else { "fill-eye" }, i), if shown { "eye" } else { "eye-off" }, false, true, cx)
                                    .tip(if shown { "Hide" } else { "Show" })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.change(cx, |n| {
                                            edit_paints(n, stroke, |list| {
                                                if let Some(p) = list.get_mut(i) {
                                                    p.visible = !shown;
                                                }
                                            })
                                        })
                                    })),
                            )
                            .child(ui::tool((if stroke { "stroke-remove" } else { "fill-remove" }, i), "minus", false, true, cx).tip("Remove").on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.picker = None;
                                    this.change(cx, |n| {
                                        edit_paints(n, stroke, |list| {
                                            if i < list.len() {
                                                list.remove(i);
                                            }
                                        })
                                    })
                                }),
                            ))
                            .into_any_element(),
                    );
                }
                if stroke && !list.is_empty() {
                    rows.extend(self.stroke_rows(window, cx));
                }
            }
            Common::Mixed => {
                let t = Theme::get(cx);
                rows.push(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_color(t.faint)
                        .child("These layers differ")
                        .child(
                            ui::word(if stroke { "clear-stroke" } else { "clear-fill" }, "Remove all", false, cx)
                                .on_click(cx.listener(move |this, _, _, cx| this.change(cx, |n| edit_paints(n, stroke, Vec::clear)))),
                        )
                        .into_any_element(),
                );
            }
            Common::None => {}
        }
        if self.samples.gradients_open[stroke as usize] {
            rows.extend(self.gradient_tiles(stroke, cx));
        }
        section(if stroke { "Stroke" } else { "Fill" }, Some(head), rows, cx)
    }

    fn gradient_tiles(&mut self, stroke: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.samples.gradients.is_empty() {
            self.samples.gradients = GRADIENT_PRESETS.iter().map(|p| gradient_picture(p.paints())).collect();
        }
        let t = Theme::get(cx);
        let tiles: Vec<AnyElement> = GRADIENT_PRESETS
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let name = p.name;
                ui::reachable(div().id((if stroke { "stroke-gradient" } else { "fill-gradient" }, i)), cx)
                    .debug_selector(move || format!("gradient {name}"))
                    .w(px(44.))
                    .h(px(30.))
                    .rounded(px(6.))
                    .overflow_hidden()
                    .border_1()
                    .border_color(t.ring)
                    .cursor_pointer()
                    .tip(name)
                    .children(self.samples.gradients[i].clone().map(|image| img(image).size_full().rounded(px(5.))))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.picker = None;
                        this.end_text(cx);
                        let ids = this.ed.editable_selection();
                        let done = this.ed.apply_gradient(&ids, name, stroke);
                        this.check(done, cx);
                    }))
                    .into_any_element()
            })
            .collect();
        vec![div().flex().flex_wrap().gap(px(5.)).children(tiles).into_any_element()]
    }

    /// Swatch, hex value and opacity of one colour.
    pub fn color_row(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(chip) = self.bound_paint(target, cx) {
            return chip;
        }
        let t = Theme::get(cx);
        let paint = self.paint_of(target);
        let solid = self.color_of(target);
        let text = match (&paint, solid) {
            (_, Some(c)) => c.to_hex(),
            (Some(p), None) => paint_name(p).to_string(),
            _ => String::new(),
        };
        let field = if solid.is_some() {
            div().flex_1().min_w_0().child(self.field(Key::Hex(target), &text, window, cx)).into_any_element()
        } else {
            div().flex_1().min_w_0().truncate().child(text).into_any_element()
        };
        let open = self.picker.as_ref().is_some_and(|p| p.target == target);
        let opacity = (!matches!(target, Target::Page | Target::Screen)).then(|| {
            let prop = Prop::PaintOpacity(target);
            let value = shown(self.read(prop), prop);
            let field = self.field(Key::Num(prop), &value, window, cx);
            div()
                .w(px(44.))
                .flex_none()
                .flex()
                .items_center()
                .child(div().flex_1().min_w_0().child(field))
                .child(div().text_size(px(11.5)).text_color(t.faint).child("%"))
        });
        ui::field_box(SharedString::from(format!("color-{target:?}")), cx)
            .pl(px(5.))
            .gap(px(7.))
            .child(
                ui::stop(crate::overlays::picker::swatch(paint.as_ref(), 17., cx).id(SharedString::from(format!("swatch-{target:?}"))))
                    .cursor_pointer()
                    .when(open, |d| d.border_color(t.text))
                    .tip("Edit the color")
                    .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| this.open_picker(target, e.position(), cx))),
            )
            .child(field)
            .map(|d| self.with_bind_button(d, Slot::Paint(target), cx))
            .children(opacity)
            .into_any_element()
    }
}

pub fn paint_name(p: &Paint) -> &'static str {
    match p.kind {
        PaintKind::Solid(_) => "Solid",
        PaintKind::LinearGradient { .. } => "Linear",
        PaintKind::RadialGradient { .. } => "Radial",
        PaintKind::AngularGradient { .. } => "Angular",
        PaintKind::DiamondGradient { .. } => "Diamond",
        PaintKind::Image { .. } => "Image",
    }
}

fn gradient_picture(paints: Vec<Paint>) -> Option<Arc<RenderImage>> {
    let mut ed = Editor::blank("Sample");
    let page = ed.page();
    let mut n = Node::frame(NodeId(0), Rect::new(0., 0., 44., 30.));
    n.fills = paints;
    let id = ed.insert(n, page, None).ok()?;
    thumbs::upload(thumbs::layer(&ed.doc, id, (88, 60))?)
}
