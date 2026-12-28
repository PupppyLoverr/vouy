//! How the picture of a layer is placed and coloured.

use gpui::{AnyElement, Context, Window, div, prelude::*, px};
use vouy_design_core::doc::*;
use vouy_design_core::ops::PictureChange;

use crate::commands::Cmd;
use crate::panels::right::*;
use crate::theme::Theme;
use crate::ui::{self, Tips, row, section};
use crate::workspace::Workspace;

pub const MODES: [(ImageScaleMode, &str); 4] =
    [(ImageScaleMode::Fill, "Fill"), (ImageScaleMode::Fit, "Fit"), (ImageScaleMode::Crop, "Crop"), (ImageScaleMode::Tile, "Tile")];

impl Workspace {
    fn change_picture(&mut self, change: &PictureChange, cx: &mut Context<Self>) {
        self.settle(cx);
        let ids = self.ed.editable_selection();
        let done = self.ed.set_picture(&ids, change);
        self.check(done, cx);
    }

    pub fn picture_section(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let mode = self.common(|n| picture_of(n).map(|p| p.1));
        let plain = self.nodes().all(|n| picture_of(n).is_some_and(|(_, m, p)| m == ImageScaleMode::Fill && p.is_default()));
        let gray = self.nodes().all(|n| picture_of(n).is_some_and(|p| p.2.adjust.is_zero()));
        let reset = ui::tool("picture-reset", "retry", false, !plain, cx)
            .debug_selector(|| "picture-reset".into())
            .tip("Give the picture back as it was")
            .when(!plain, |d| d.on_click(cx.listener(|this, _, _, cx| this.change_picture(&PictureChange::Reset, cx))));
        let modes = MODES.map(|(m, name)| {
            ui::segment(name, mode == Common::One(m), cx).debug_selector(move || format!("picture-{name}")).aria_label(name).child(name).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.change_picture(&PictureChange::Mode(m), cx);
                    if m != ImageScaleMode::Crop {
                        this.end_crop();
                    } else if this.can(Cmd::Crop) {
                        this.start_crop(cx);
                    }
                },
            ))
        });
        let turn = ui::tool("picture-turn", "turn-right", false, true, cx)
            .debug_selector(|| "picture-turn".into())
            .size(px(28.))
            .tip("Turn the picture by 90 degrees")
            .on_click(cx.listener(|this, _, _, cx| this.change_picture(&PictureChange::Turn, cx)));
        let mut rows = vec![row(vec![ui::segments(cx).children(modes).into_any_element(), turn.into_any_element()])];
        if mode == Common::One(ImageScaleMode::Tile) {
            rows.push(self.value_row("Tile size", "Size of a tile. 100% is one pixel per unit.", Prop::Fx(FxProp::TileScale), 1. ..=200., 1., window, cx));
        }
        let on = self.crop.is_some();
        // The segment above starts it, so this is for more of it.
        if self.can(Cmd::Crop) && (on || mode == Common::One(ImageScaleMode::Crop)) {
            rows.push(row(vec![
                ui::button("crop-picture", if on { "Done" } else { "Crop on the canvas" }, false, cx)
                    .debug_selector(|| "crop-picture".into())
                    .flex_1()
                    .rounded(px(8.))
                    .h(px(ui::LINE))
                    .text_size(px(12.5))
                    .when(!on, |d| d.cmd_tip(Cmd::Crop))
                    .on_click(cx.listener(|this, _, window, cx| this.run(Cmd::Crop, window, cx)))
                    .into_any_element(),
            ]));
        }
        rows.extend(self.cut_out_button(cx));
        rows.extend(self.picture_colors(cx));
        rows.push(
            div()
                .pt(px(2.))
                .h(px(ui::LINE))
                .flex()
                .items_center()
                .child(div().flex_1().text_color(t.faint).text_size(px(12.5)).child("Adjust"))
                .when(!gray, |d| {
                    d.child(
                        ui::word("colors-reset", "Reset", false, cx)
                            .debug_selector(|| "colors-reset".into())
                            .on_click(cx.listener(|this, _, _, cx| this.change_picture(&PictureChange::Adjust(ImageAdjust::default()), cx))),
                    )
                })
                .into_any_element(),
        );
        for (i, name) in ADJUSTMENTS.into_iter().enumerate() {
            rows.push(self.value_row(
                name,
                "From -100 to 100. Double click the slider for 0.",
                Prop::Fx(FxProp::Adjust(i as u8)),
                -100. ..=100.,
                1.,
                window,
                cx,
            ));
        }
        section("Picture", Some(reset.into_any_element()), rows, cx)
    }
}
