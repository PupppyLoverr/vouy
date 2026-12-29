//! Crop mode: the picture of a layer moves and scales under the layer. The part the layer hides shows dimmed.

use vouy_design_core::canvas::{Crop, CropMarks, CropPart};
use vouy_design_core::doc::{ImageProps, ImageScaleMode};
use vouy_design_core::kernel;
use vouy_design_core::ops::PictureChange;
use vouy_design_core::render::{adjusted_image, tiny_skia as sk};

use super::*;
use crate::commands::Cmd;
use crate::panels::right::picture_of;
use crate::ui::Tips;

pub struct Cropping {
    pub crop: Crop,
    /// The picture, small enough to be drawn again for every move, and what it was made from.
    source: Option<(String, vouy_design_core::doc::ImageAdjust, sk::Pixmap)>,
}

/// The dimmed part as it is on screen, for one state of the document and the view.
pub type Shade = (ShadeKey, Bounds<Pixels>, Arc<gpui::RenderImage>);
type ShadeKey = (u64, [u32; 3], [u32; 3]);

/// The longest side of the picture that is used for the dimmed part.
const SOURCE: f32 = 1400.;
const DIM: f32 = 0.38;

impl Workspace {
    pub fn start_crop(&mut self, cx: &mut Context<Self>) {
        self.settle(cx);
        self.leave_points();
        let [id] = self.ed.top_selection()[..] else { return };
        let made = Crop::enter(&mut self.ed, id);
        if let Some(crop) = self.check(made, cx) {
            self.crop = Some(Box::new(Cropping { crop, source: None }));
            self.tool = Tool::Select;
        }
    }

    /// Leaves the mode and says whether it was on.
    pub fn end_crop(&mut self) -> bool {
        self.crop.take().is_some()
    }

    /// Ends the mode when the layer, its picture or the selection went away.
    pub fn check_crop(&mut self) {
        let alive = self.crop.as_ref().is_none_or(|c| {
            c.crop.is_dragging() || (c.crop.is_valid(&self.ed) && self.ed.selection() == [c.crop.id()] && self.tool == Tool::Select && !self.preview)
        });
        if !alive {
            self.crop = None;
        }
    }

    /// A press in crop mode. One beside the picture leaves the mode.
    pub fn crop_down(&mut self, e: &MouseDownEvent, p: Vec2) -> bool {
        let Some(state) = &mut self.crop else { return false };
        match state.crop.hit(&self.ed, p, HANDLE / self.view.zoom) {
            Some(part) if e.click_count < 2 => {
                if state.crop.begin_drag(&mut self.ed, part, p) {
                    self.gesture = Some(Gesture::Crop);
                }
                true
            }
            Some(_) => {
                self.crop = None;
                true
            }
            None => {
                self.crop = None;
                false
            }
        }
    }

    pub fn crop_drag(&mut self, p: Vec2, mods: Mods, slack: f32) {
        if let Some(state) = &mut self.crop {
            state.crop.update_drag(&mut self.ed, p, mods, slack);
        }
    }

    pub fn crop_drop(&mut self, keep: bool) {
        if let Some(state) = &mut self.crop {
            if keep {
                state.crop.finish_drag(&mut self.ed);
            } else {
                state.crop.cancel_drag(&mut self.ed);
            }
        }
    }

    /// Arrow keys move the picture under its layer.
    pub fn crop_nudge(&mut self, x: f32, y: f32) -> bool {
        let Some(state) = &mut self.crop else { return false };
        if state.crop.begin_drag(&mut self.ed, CropPart::Picture, Vec2::ZERO) {
            state.crop.update_drag(&mut self.ed, Vec2::new(x, y), Mods { keep_ratio: false, from_center: false, snap: false, step: false }, 0.);
            state.crop.finish_drag(&mut self.ed);
        }
        true
    }

    pub fn crop_cursor(&self, at: Point<Pixels>) -> Option<CursorStyle> {
        let state = self.crop.as_ref()?;
        if matches!(self.gesture, Some(Gesture::Crop)) {
            return Some(self.cursor_now);
        }
        Some(match state.crop.hit(&self.ed, self.to_page(at), HANDLE / self.view.zoom) {
            Some(CropPart::Picture) => CursorStyle::OpenHand,
            Some(CropPart::PictureHandle(h) | CropPart::LayerHandle(h)) => self.resize_cursor(h),
            None => CursorStyle::Arrow,
        })
    }

    pub fn crop_marks(&self) -> Option<CropMarks> {
        self.crop.as_ref()?.crop.marks(&self.ed)
    }

    pub fn paint_crop(&mut self, window: &mut Window) {
        let Some(marks) = self.crop_marks() else {
            if let Some((.., old)) = self.shade.take() {
                let _ = window.drop_image(old);
            }
            return;
        };
        self.paint_shade(&marks, window);
        let picture = marks.picture.map(|p| self.view.to_screen(p));
        let layer = marks.layer.map(|p| self.view.to_screen(p));
        self.outline(&picture, 1., MARK, window);
        let o = self.area.origin;
        let at = |p: Vec2| point(o.x + px(p.x), o.y + px(p.y));
        if matches!(self.gesture, Some(Gesture::Crop)) {
            for part in [1. / 3., 2. / 3.] {
                for [a, b, c, d] in [[0, 1, 3, 2], [0, 3, 1, 2]] {
                    let mix = |i: usize, j: usize| Vec2::new(layer[i].x + (layer[j].x - layer[i].x) * part, layer[i].y + (layer[j].y - layer[i].y) * part);
                    line(at(mix(a, b)), at(mix(c, d)), 1., gpui::hsla(0., 0., 1., 0.55), window);
                }
            }
        }
        for p in picture {
            dot(at(p), 9., gpui::white(), MARK, window);
        }
        self.outline(&layer, 1., gpui::white(), window);
        // Corners and bars, so that the edge of the layer does not look like the edge of the picture.
        let long = |a: Vec2, b: Vec2| (b.x - a.x).hypot(b.y - a.y).max(0.01);
        let along = |a: Vec2, b: Vec2, d: f32| Vec2::new(a.x + (b.x - a.x) / long(a, b) * d, a.y + (b.y - a.y) / long(a, b) * d);
        for (width, color) in [(5., gpui::hsla(0., 0., 0., 0.35)), (3., gpui::white())] {
            for i in 0..4 {
                let (p, next, last) = (layer[i], layer[(i + 1) % 4], layer[(i + 3) % 4]);
                let arm = |q: Vec2| 14f32.min(long(p, q) / 3.);
                let mut path = PathBuilder::stroke(px(width));
                path.move_to(at(along(p, last, arm(last))));
                path.line_to(at(p));
                path.line_to(at(along(p, next, arm(next))));
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
                if long(p, next) > 70. {
                    let half = long(p, next) / 2.;
                    let mut path = PathBuilder::stroke(px(width));
                    path.move_to(at(along(p, next, half - 8.)));
                    path.line_to(at(along(p, next, half + 8.)));
                    if let Ok(path) = path.build() {
                        window.paint_path(path, color);
                    }
                }
            }
        }
    }

    fn paint_shade(&mut self, marks: &CropMarks, window: &mut Window) {
        // Fewer pixels while the picture moves keep the drag quick on dense screens.
        let scale = if self.gesture.is_some() { window.scale_factor().min(1.) } else { window.scale_factor() };
        let view = [self.view.offset.x, self.view.offset.y, self.view.zoom].map(f32::to_bits);
        let key = (self.ed.rev(), view, [f32::from(self.area.size.width), f32::from(self.area.size.height), scale].map(f32::to_bits));
        if self.shade.as_ref().is_none_or(|s| s.0 != key) {
            let new = self.draw_shade(marks, scale);
            if let Some((.., old)) = self.shade.take() {
                let _ = window.drop_image(old);
            }
            self.shade = new.map(|(bounds, image)| (key, bounds, image));
        }
        if let Some((_, bounds, image)) = &self.shade {
            let place = Bounds::new(self.area.origin + bounds.origin, bounds.size);
            // The outermost pixels are empty and would show what lies beside the picture in the atlas.
            window.with_content_mask(Some(gpui::ContentMask { bounds: place.inset(px(1.)) }), |window| {
                let _ = window.paint_image(place, place, gpui::Corners::default(), image.clone(), 0, false);
            });
        }
    }

    /// Draws the dimmed picture for the canvas without the part inside the layer. The bounds are in canvas pixels.
    fn draw_shade(&mut self, marks: &CropMarks, scale: f32) -> Option<(Bounds<Pixels>, Arc<gpui::RenderImage>)> {
        let id = self.crop.as_ref()?.crop.id();
        let node = self.ed.doc.get(id)?;
        let (key, _, props) = picture_of(node)?;
        let (key, adjust, turns) = (key.to_string(), props.adjust, props.turns as usize);
        let room = self.area_size();
        let state = self.crop.as_mut()?;
        if state.source.as_ref().is_none_or(|(k, a, _)| *k != key || *a != adjust) {
            state.source = small(&*adjusted_image(&self.ed.doc, &key, &adjust)?).map(|p| (key, adjust, p));
        }
        let source = &state.source.as_ref()?.2;
        let node = self.ed.doc.get(id)?;
        let quad = marks.picture.map(|p| self.view.to_screen(p));
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for p in quad {
            (x0, y0, x1, y1) = (x0.min(p.x), y0.min(p.y), x1.max(p.x), y1.max(p.y));
        }
        let (x0, y0, x1, y1) = (x0.max(0.).floor() - 2., y0.max(0.).floor() - 2., x1.min(room.x).ceil() + 2., y1.min(room.y).ceil() + 2.);
        if !(x1 - x0 > 4. && y1 - y0 > 4.) {
            return None;
        }
        let mut target = sk::Pixmap::new(((x1 - x0) * scale).ceil() as u32, ((y1 - y0) * scale).ceil() as u32)?;
        // A turned picture starts at another corner of its box.
        let corner = |i: usize| quad[(i + turns) % 4];
        let (a, b, d) = (corner(0), corner(1), corner(3));
        let (w, h) = (source.width() as f32, source.height() as f32);
        let place = sk::Transform::from_row((b.x - a.x) / w, (b.y - a.y) / w, (d.x - a.x) / h, (d.y - a.y) / h, a.x - x0, a.y - y0).post_scale(scale, scale);
        let shader = sk::Pattern::new(source.as_ref(), sk::SpreadMode::Pad, sk::FilterQuality::Bilinear, DIM, sk::Transform::identity());
        let paint = sk::Paint { shader, anti_alias: true, ..Default::default() };
        target.fill_path(&sk::PathBuilder::from_rect(sk::Rect::from_xywh(0., 0., w, h)?), &paint, sk::FillRule::Winding, place, None);
        let m = self.ed.doc.world_transform(id);
        let o = self.view.to_screen(Vec2::new(m.tx, m.ty));
        let z = self.view.zoom;
        let layer = sk::Transform::from_row(m.a * z, m.b * z, m.c * z, m.d * z, o.x - x0, o.y - y0).post_scale(scale, scale);
        let hole = sk::Paint { blend_mode: sk::BlendMode::Clear, anti_alias: true, ..Default::default() };
        target.fill_path(&shape_of(node)?, &hole, sk::FillRule::Winding, layer, None);
        let (tw, th) = (target.width(), target.height());
        let mut pixels = target.take();
        kernel::swap_red_blue(&mut pixels);
        let image = Arc::new(gpui::RenderImage::new([image::Frame::new(image::RgbaImage::from_raw(tw, th, pixels)?)]));
        Some((Bounds::new(point(px(x0), px(y0)), size(px(tw as f32 / scale), px(th as f32 / scale))), image))
    }

    fn crop_change(&mut self, id: NodeId, change: &PictureChange, cx: &mut Context<Self>) {
        self.settle(cx);
        let done = self.ed.set_picture(&[id], change);
        self.check(done, cx);
    }

    /// The bar under or over the layer while its picture is cropped.
    pub fn crop_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.crop.as_ref()?;
        if self.gesture.is_some() || self.finder.is_some() || self.dialog.is_some() || self.preview {
            return None;
        }
        const WIDTH: f32 = 176.;
        let (x, y) = self.bar_place(WIDTH)?;
        let t = Theme::get(cx);
        let id = self.crop.as_ref()?.crop.id();
        let fills =
            self.ed.picture(id).is_some_and(|(_, m, p)| m == ImageScaleMode::Fill && ImageProps { turns: 0, adjust: Default::default(), ..p }.is_default());
        let bar = ui::card(&t)
            .id("crop-bar")
            .debug_selector(|| "crop-bar".into())
            .w(px(WIDTH))
            .h(px(38.))
            .px(px(6.))
            .rounded(px(12.))
            .flex()
            .items_center()
            .gap(px(2.))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                ui::tool("crop-turn", "turn-right", false, true, cx)
                    .tip("Turn the picture by 90 degrees")
                    .on_click(cx.listener(move |this, _, _, cx| this.crop_change(id, &PictureChange::Turn, cx))),
            )
            .child(
                ui::word("crop-fill", "Fill", fills, cx)
                    .debug_selector(|| "crop-fill".into())
                    .tip("Fill the layer again")
                    .on_click(cx.listener(move |this, _, _, cx| this.crop_change(id, &PictureChange::Mode(ImageScaleMode::Fill), cx))),
            )
            .child(div().flex_1())
            .child(
                ui::word("crop-done", "Done  Enter", false, cx)
                    .debug_selector(|| "crop-done".into())
                    .on_click(cx.listener(|this, _, window, cx| this.run(Cmd::Crop, window, cx))),
            );
        Some(div().absolute().left(px(x)).top(px(y)).child(bar).into_any_element())
    }
}

/// Large pictures are made smaller once, so that every move of the pointer is quick.
fn small(picture: &sk::Pixmap) -> Option<sk::Pixmap> {
    let (w, h) = (picture.width() as f32, picture.height() as f32);
    let scale = (SOURCE / w.max(h)).min(1.);
    let mut out = sk::Pixmap::new(((w * scale).round() as u32).max(1), ((h * scale).round() as u32).max(1))?;
    let fit = sk::Transform::from_scale(out.width() as f32 / w, out.height() as f32 / h);
    let how = sk::PixmapPaint { quality: sk::FilterQuality::Bilinear, ..Default::default() };
    out.draw_pixmap(0, 0, picture.as_ref(), &how, fit, None);
    Some(out)
}

/// The outline of a layer in its own units: with round corners, an ellipse, or its box.
fn shape_of(n: &Node) -> Option<sk::Path> {
    let (w, h) = (n.size.x, n.size.y);
    let whole = sk::Rect::from_xywh(0., 0., w, h)?;
    if matches!(n.kind, NodeKind::Ellipse(_)) {
        return sk::PathBuilder::from_oval(whole);
    }
    if n.corner_radii.iter().all(|r| *r <= 0.) {
        return Some(sk::PathBuilder::from_rect(whole));
    }
    let most = w.min(h) / 2.;
    let [a, b, c, d] = n.corner_radii.map(|r| r.clamp(0., most));
    // The share of the radius at which a cubic follows a circle best.
    const K: f32 = 0.447_715;
    let mut p = sk::PathBuilder::new();
    p.move_to(a, 0.);
    p.line_to(w - b, 0.);
    p.cubic_to(w - b * K, 0., w, b * K, w, b);
    p.line_to(w, h - c);
    p.cubic_to(w, h - c * K, w - c * K, h, w - c, h);
    p.line_to(d, h);
    p.cubic_to(d * K, h, 0., h - d * K, 0., h - d);
    p.line_to(0., a);
    p.cubic_to(0., a * K, a * K, 0., a, 0.);
    p.close();
    p.finish()
}
