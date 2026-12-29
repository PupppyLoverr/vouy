//! Blocks: ready parts and whole designs. A click adds one to the chosen screen or the page, a drag puts it where it is dropped.
//! Their pictures are drawn once, on another thread, when they are first shown.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui::{AnyElement, Context, RenderImage, Role, Window, div, img, prelude::*, px};
use vouy_design_core::blocks::{self, Block, Group};
use vouy_design_core::doc::NodeKind;

use super::assets::{Carried, Piece};
use crate::theme::Theme;
use crate::thumbs;
use crate::ui::{self, Tips};
use crate::workspace::Workspace;

/// The most pixels of a picture on a screen without scaling, a little more than it is shown at.
const PICTURE: (f32, f32) = (285., 185.);
const GAP: f32 = 6.;

#[derive(Default)]
pub struct Pictures {
    asked: HashSet<&'static str>,
    images: HashMap<&'static str, Arc<RenderImage>>,
    scale: f32,
}

impl Pictures {
    /// Forgets the pictures when the window comes to a screen with another scale.
    pub fn set_scale(&mut self, window: &mut Window) {
        let scale = window.scale_factor().clamp(1., 2.);
        if self.scale != scale {
            for image in std::mem::take(self).images.into_values() {
                // It only fails for a picture that was never shown.
                let _ = window.drop_image(image);
            }
            self.scale = scale;
        }
    }

    pub fn get(&self, block: &Block) -> Option<Arc<RenderImage>> {
        self.images.get(block.id).cloned()
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.images.len()
    }
}

/// The blocks with a name, a line or a group that has `wanted` in it.
pub fn found(wanted: &str) -> Vec<&'static Block> {
    let has = |b: &&Block| [b.name, b.about, b.group.label()].iter().any(|s| s.to_lowercase().contains(wanted));
    blocks::all().iter().filter(has).collect()
}

/// The top of a tall block says more than all of it in small.
fn draw(block: &'static Block, scale: f32) -> Option<image::RgbaImage> {
    thumbs::with_room(move || {
        let mut ed = block.document().ok()?;
        // Between the screens is the tile, not a page.
        if let Some(NodeKind::Page { background, .. }) = ed.doc.get_mut(ed.page()).map(|n| &mut n.kind) {
            background.a = 0.;
        }
        let mut picture = thumbs::area(&ed, ((PICTURE.0 * scale) as u32, (PICTURE.1 * scale) as u32))?;
        // Black in what is clear would show as a thin line where the picture is made smaller.
        picture.pixels_mut().filter(|p| p.0[3] == 0).for_each(|p| p.0 = [255, 255, 255, 0]);
        Some(picture)
    })?
}

impl Workspace {
    /// Draws the pictures of these blocks, once for each window.
    pub fn draw_blocks(&mut self, wanted: impl Iterator<Item = &'static Block>, cx: &mut Context<Self>) {
        let new: Vec<&'static Block> = wanted.filter(|b| self.shelf.blocks.asked.insert(b.id)).collect();
        if new.is_empty() {
            return;
        }
        let scale = self.shelf.blocks.scale.max(1.);
        cx.spawn(async move |this, cx| {
            for block in new {
                let image = cx.background_executor().spawn(async move { draw(block, scale).and_then(thumbs::upload) }).await;
                let Some(image) = image else { continue };
                let shown = this.update(cx, |this, cx| {
                    if this.shelf.blocks.scale.max(1.) != scale {
                        return;
                    }
                    this.shelf.blocks.images.insert(block.id, image);
                    cx.notify();
                });
                if shown.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// The list of blocks in the assets tab.
    pub fn blocks_part(&mut self, wanted: &str, cx: &mut Context<Self>) -> AnyElement {
        self.draw_blocks(blocks::all().iter(), cx);
        let width = self.panel_width(true) - 16.;
        let mut parts = Vec::new();
        for group in Group::ALL {
            let list: Vec<&'static Block> = found(wanted).into_iter().filter(|b| b.group == group).collect();
            if list.is_empty() {
                continue;
            }
            let columns = if group == Group::App { ((width / 108.) as usize).clamp(2, 4) } else { ((width / 190.) as usize).clamp(1, 3) };
            let wide = ((width - GAP * (columns - 1) as f32) / columns as f32).floor();
            let high = if group == Group::App { 96. } else { (wide * 0.6).min(150.).round() };
            let tiles: Vec<AnyElement> = list.into_iter().map(|b| self.block_tile(b, (wide, high), cx)).collect();
            parts.push(ui::section_head(group.label(), cx).pl(px(8.)).into_any_element());
            parts.push(div().flex().flex_wrap().gap(px(GAP)).pb(px(8.)).children(tiles).into_any_element());
        }
        if parts.is_empty() {
            return ui::empty_state("search", "Nothing found", "No block has this name.", cx);
        }
        div().id("blocks").debug_selector(|| "blocks".into()).flex_1().min_h_0().overflow_y_scroll().flex().flex_col().children(parts).into_any_element()
    }

    fn block_tile(&self, block: &'static Block, (width, height): (f32, f32), cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let image = self.shelf.blocks.get(block);
        let carried = Carried::new(Piece::Block(block.id), block.name, image.clone());
        ui::stop(div().id(block.id))
            .role(Role::Button)
            .aria_label(format!("{}. {}", block.name, block.about))
            .debug_selector(|| format!("block-{}", block.id))
            .w(px(width))
            .flex_none()
            .flex()
            .flex_col()
            .cursor_pointer()
            .group("block")
            .tip(format!("{}. Click to add, or drag it into a screen.", block.about))
            .child(block_picture(image, height, &t).group_hover("block", |s| s.border_color(t.faint)))
            .child(div().px(px(3.)).pt(px(4.)).pb(px(6.)).truncate().text_size(px(12.5)).text_color(t.text).child(block.name))
            .on_drag(carried, |carried, _, _, cx| cx.new(|_| carried.clone()))
            .on_click(cx.listener(move |this, _, _, cx| this.place_piece(&Piece::Block(block.id), cx)))
            .into_any_element()
    }

    pub fn add_block(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(block) = blocks::find(id) else { return };
        self.settle(cx);
        let made = self.ed.add_block(block);
        self.show_block(made, cx);
        let area = self.ed.selection_bounds();
        self.fly_to(area, cx);
    }

    pub fn drop_block(&mut self, id: &str, at: vouy_design_core::doc::Vec2, cx: &mut Context<Self>) {
        let Some(block) = blocks::find(id) else { return };
        let made = self.ed.drop_block(block, at);
        self.show_block(made, cx);
    }

    fn show_block(&mut self, made: vouy_design_core::EditResult<vouy_design_core::ops::Written>, cx: &mut Context<Self>) {
        if let Some(done) = self.check(made, cx) {
            self.ed.select(done.roots);
        }
    }
}

/// A picture that fills a box, as it is on the page.
pub fn block_picture(image: Option<Arc<RenderImage>>, height: f32, t: &Theme) -> gpui::Div {
    div()
        .h(px(height))
        .w_full()
        .p(px(6.))
        .rounded(px(10.))
        .overflow_hidden()
        .bg(t.field)
        .border_1()
        .border_color(t.ring)
        .flex()
        .items_center()
        .justify_center()
        .map(|d| match image {
            Some(image) => d.child(img(image).size_full().object_fit(gpui::ObjectFit::Contain)),
            None => d.child(ui::icon("page", 18., t.faint)),
        })
}
