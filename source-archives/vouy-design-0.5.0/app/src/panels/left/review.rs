//! The review: what could be wrong on this page. A click selects the layers, a button repairs them.

use std::sync::Arc;

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px};
use vouy_design_core::doc::NodeId;
use vouy_design_core::review::Finding;

use crate::panels::left::LeftTab;
use crate::theme::Theme;
use crate::ui::{self, Tips};
use crate::workspace::Workspace;

#[derive(Default)]
pub struct Review {
    /// The state of the document and the page that were looked at.
    seen: Option<(u64, NodeId)>,
    pub found: Arc<Vec<Finding>>,
}

fn count(n: usize) -> String {
    match n {
        1 => "1 thing to look at".into(),
        n => format!("{n} things to look at"),
    }
}

impl Workspace {
    /// Looks at the page again after a change, but not while something is dragged.
    fn look_again(&mut self) {
        let now = (self.ed.state(), self.ed.page());
        if self.review.seen == Some(now) || (self.ed.is_live() && self.review.seen.is_some()) {
            return;
        }
        self.review = Review { seen: Some(now), found: Arc::new(self.ed.review(now.1).unwrap_or_default()) };
    }

    pub fn review_tab(&mut self, cx: &mut Context<Self>) -> AnyElement {
        self.look_again();
        let t = Theme::get(cx);
        let found = self.review.found.clone();
        let fixable = found.iter().filter(|f| f.fix.is_some()).count();
        let close = ui::tool("review-close", "close", false, true, cx).debug_selector(|| "review-close".into()).tip("Back to the layers").on_click(
            cx.listener(|this, _, _, cx| {
                this.left_tab = LeftTab::Layers;
                cx.notify();
            }),
        );
        let head = div()
            .h(px(32.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .pl(px(8.))
            .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::MEDIUM).text_color(t.text).child("Review"))
            .when(fixable > 1, |d| {
                d.child(
                    ui::button("review-fix-all", format!("Fix all {fixable}"), false, cx)
                        .h(px(26.))
                        .px(px(11.))
                        .text_size(px(12.5))
                        .debug_selector(|| "review-fix-all".into())
                        .on_click(cx.listener(|this, _, _, cx| this.repair(None, cx))),
                )
            })
            .child(close);
        let body = if found.is_empty() {
            ui::empty_state("check-circle", "Nothing to repair", "Contrast, text, sizes and spacing on this page look right.", cx)
        } else {
            let rows: Vec<AnyElement> = found.iter().enumerate().map(|(i, f)| self.finding(i, f, cx)).collect();
            div().id("findings").flex_1().min_h_0().overflow_y_scroll().flex().flex_col().gap(px(2.)).pb(px(8.)).children(rows).into_any_element()
        };
        div()
            .debug_selector(|| "review".into())
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(head)
            .when(!found.is_empty(), |d| d.child(div().px(px(8.)).pb(px(4.)).text_size(px(12.5)).text_color(t.muted).child(count(found.len()))))
            .child(body)
            .into_any_element()
    }

    fn finding(&self, i: usize, f: &Finding, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let on = !f.ids.is_empty() && f.ids.iter().all(|id| self.ed.selection().contains(id));
        let ids = f.ids.clone();
        let label = format!("{}. {}", f.kind.label(), f.message);
        ui::stop(div().id(("finding", i)))
            .role(gpui::Role::Button)
            .aria_label(label)
            .debug_selector(|| format!("finding-{i}"))
            .flex_none()
            .px(px(8.))
            .py(px(7.))
            .flex()
            .flex_col()
            .items_start()
            .gap(px(2.))
            .rounded(px(9.))
            .cursor_pointer()
            .when(on, |d| d.bg(t.selected))
            .when(!on, |d| d.hover(|s| s.bg(t.hover)))
            .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(t.text).child(f.kind.label()))
            .child(div().w_full().text_size(px(12.5)).text_color(t.soft).child(f.message.clone()))
            .children(f.fix.as_ref().map(|fix| {
                ui::button(("fix", i), fix.label(), false, cx)
                    .mt(px(4.))
                    .h(px(24.))
                    .max_w_full()
                    .px(px(10.))
                    .text_size(px(12.5))
                    .debug_selector(|| format!("fix-{i}"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.repair(Some(i), cx);
                    }))
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.settle(cx);
                this.ed.select(ids.iter().copied());
                let area = this.ed.selection_bounds();
                this.bring_into_view(area, cx);
                cx.notify();
            }))
            .into_any_element()
    }

    /// Repairs one finding, or all that can be repaired, as one step.
    fn repair(&mut self, one: Option<usize>, cx: &mut Context<Self>) {
        self.settle(cx);
        self.look_again();
        let found = self.review.found.clone();
        let chosen = match one {
            Some(i) => found.get(i).map(std::slice::from_ref).unwrap_or_default(),
            None => &found[..],
        };
        let done = self.ed.fix_findings(chosen);
        self.check(done, cx);
    }
}
