//! Everything that is drawn over the artwork: outlines, handles, guides and badges.

use super::*;

impl Workspace {
    /// Top level frames carry their name above them, and the name can be grabbed.
    pub fn label_at(&self, p: Point<Pixels>) -> Option<NodeId> {
        self.labelled().into_iter().rev().find(|(_, at, width)| Bounds::new(*at, size(px(*width), px(16.))).contains(&p)).map(|(id, ..)| id)
    }

    pub fn labelled(&self) -> Vec<(NodeId, Point<Pixels>, f32)> {
        // The names of sections, and of the frames on the page and in sections.
        let (mut ids, mut i) = (self.ed.page_node().children.clone(), 0);
        while i < ids.len() {
            if let Some(n) = self.ed.doc.get(ids[i]).filter(|n| n.visible && matches!(n.kind, NodeKind::Section)) {
                ids.extend(&n.children);
            }
            i += 1;
        }
        ids.iter()
            .filter_map(|id| {
                let node = self.ed.doc.get(*id).filter(|n| n.visible && (n.kind.frame_props().is_some() || matches!(n.kind, NodeKind::Section)))?;
                let b = self.ed.bounds(*id)?;
                let at = self.at(Vec2::new(b.x, b.y));
                let width = (b.w * self.view.zoom).min(node.name.chars().count() as f32 * 7. + 8.);
                (width > 18.).then_some((*id, point(at.x, at.y - px(18.)), width))
            })
            .collect()
    }

    pub fn screen_corners(&self, id: NodeId) -> [Vec2; 4] {
        handles::corners(&self.ed.doc, id).map(|p| self.view.to_screen(p))
    }

    /// The box with the resize handles, in canvas pixels: rotated for one layer, upright for several.
    pub fn selection_box(&self) -> Option<[Vec2; 4]> {
        let ids = self.ed.top_selection();
        if let [id] = ids.as_slice() {
            return Some(self.screen_corners(*id));
        }
        let b = self.ed.bounds_of(&ids)?;
        let (r, d) = (b.x + b.w, b.y + b.h);
        Some([Vec2::new(b.x, b.y), Vec2::new(r, b.y), Vec2::new(r, d), Vec2::new(b.x, d)].map(|p| self.view.to_screen(p)))
    }

    pub fn grab_at(&self, p: Vec2) -> Option<Grab> {
        if self.precise.points.is_some() || self.ed.editable_selection().is_empty() || self.arrow_now().is_some() {
            return None;
        }
        handles::hit_handle(&self.selection_box()?, p, HANDLE, 16.)
    }

    pub fn paint_marks(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.paint_grid(window);
        let light = luminance(self.page_color()) > 0.5;
        let quiet = if light { gpui::hsla(0., 0., 0., 0.5) } else { gpui::hsla(0., 0., 1., 0.6) };
        for (id, at, width) in self.labelled() {
            let Some(node) = self.ed.doc.get(id) else { continue };
            let on = self.ed.is_selected(id) || self.hover == Some(id);
            let color = if is_component(node) {
                COMPONENT
            } else if on {
                MARK
            } else {
                quiet
            };
            label(&node.name, at, color, Some(width), window, cx);
        }

        self.paint_proposal(window);
        let moving = matches!(self.gesture, Some(Gesture::Move { moved: true, .. }));
        if let Some(id) =
            self.hover.filter(|id| self.shelf.landing.is_none() && !self.ed.is_selected(*id) && self.gesture.is_none() && self.ed.doc.get(*id).is_some())
        {
            self.outline(&self.screen_corners(id), 2., self.mark(id), window);
        }
        if let Some(id) = self.feedback.target.filter(|id| *id != self.ed.page()) {
            self.outline(&self.screen_corners(id), 2., self.mark(id), window);
        }

        let selected = self.ed.top_selection();
        if self.text.is_some() {
            self.paint_text(window);
        } else if !moving && self.precise.points.is_none() && self.crop.is_none() {
            for id in selected.iter().filter(|id| self.ed.arrow_of(**id).is_none()) {
                self.outline(&self.screen_corners(*id), 1., self.mark(*id), window);
            }
            if let Some(frame) = self.selection_box().filter(|_| !selected.is_empty()) {
                self.paint_box(&frame, &selected, window, cx);
                self.paint_fx(window, cx);
                match &self.gesture {
                    Some(Gesture::Extra(drag)) => self.paint_extra(Some(drag), window, cx),
                    None => self.paint_extra(None, window, cx),
                    _ => {}
                }
            }
        }

        for guide in &self.feedback.guides {
            let (a, b) = match guide.axis {
                Axis::Vertical => (Vec2::new(guide.at, guide.from), Vec2::new(guide.at, guide.to)),
                Axis::Horizontal => (Vec2::new(guide.from, guide.at), Vec2::new(guide.to, guide.at)),
            };
            line(self.at(a), self.at(b), 1., GUIDE, window);
        }
        for bar in &self.feedback.spacing {
            let (a, b) = match bar.axis {
                Axis::Horizontal => (Vec2::new(bar.from, bar.at), Vec2::new(bar.to, bar.at)),
                Axis::Vertical => (Vec2::new(bar.at, bar.from), Vec2::new(bar.at, bar.to)),
            };
            let (a, b) = (self.at(a), self.at(b));
            line(a, b, 1., GUIDE, window);
            badge(&number(bar.gap), point((a.x + b.x) / 2., (a.y + b.y) / 2. + px(12.)), GUIDE, window, cx);
        }

        match &self.gesture {
            Some(Gesture::Marquee { from, to, .. }) => {
                let r = between(*from, *to);
                let area = Bounds::from_corners(self.at(Vec2::new(r.x, r.y)), self.at(Vec2::new(r.x + r.w, r.y + r.h)));
                window.paint_quad(fill(area, MARK.opacity(0.1)));
                window.paint_quad(outline(area, MARK, gpui::BorderStyle::Solid));
            }
            Some(Gesture::Draw(draw) | Gesture::Write(draw)) => {
                let shape = draw.outline().map(|p| self.view.to_screen(p));
                self.outline(&shape, 1.5, MARK, window);
                self.size_badge(&shape, self.feedback.bounds.w, self.feedback.bounds.h, MARK, window, cx);
            }
            _ => {}
        }
        if let Some(pen) = &self.pen {
            self.polyline(&pen.path_points(), 1.5, window);
            for [anchor, handle] in pen.handles() {
                line(self.at(anchor), self.at(handle), 1., MARK, window);
                window.paint_quad(fill(square(self.at(handle), 5.), MARK).corner_radii(px(2.5)));
            }
            for anchor in pen.anchors() {
                knob(self.at(anchor.pos), 6., MARK, window);
            }
        }
        if let Some(freehand) = &self.freehand {
            self.polyline(freehand.points(), 1.5, window);
        }
    }

    pub fn mark(&self, id: NodeId) -> Hsla {
        if self.ed.doc.get(id).is_some_and(is_component) { COMPONENT } else { MARK }
    }

    pub fn outline(&self, corners: &[Vec2; 4], width: f32, color: Hsla, window: &mut Window) {
        let o = self.area.origin;
        let at = |p: Vec2| point(o.x + px(p.x), o.y + px(p.y));
        let [a, b, c, d] = *corners;
        if (a.y - b.y).abs() < 0.01 && (b.x - c.x).abs() < 0.01 && c.x > a.x && c.y > a.y {
            let quad = outline(Bounds::from_corners(at(a), at(c)), color, gpui::BorderStyle::Solid).border_widths(px(width));
            window.paint_quad(quad);
            return;
        }
        let mut path = PathBuilder::stroke(px(width));
        path.move_to(at(a));
        for p in [b, c, d] {
            path.line_to(at(p));
        }
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    }

    pub fn polyline(&self, points: &[Vec2], width: f32, window: &mut Window) {
        let Some((first, rest)) = points.split_first().filter(|(_, rest)| !rest.is_empty()) else { return };
        let mut path = PathBuilder::stroke(px(width));
        path.move_to(self.at(*first));
        for p in rest {
            path.line_to(self.at(*p));
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, MARK);
        }
    }

    pub fn paint_box(&self, frame: &[Vec2; 4], ids: &[NodeId], window: &mut Window, cx: &mut Context<Self>) {
        let color = ids.first().map(|id| self.mark(*id)).unwrap_or(MARK);
        if ids.len() > 1 {
            self.outline(frame, 1., color, window);
        }
        if ids.iter().any(|id| self.ed.is_locked(*id)) || matches!(ids, [id] if self.ed.arrow_of(*id).is_some()) {
            return;
        }
        let o = self.area.origin;
        for p in frame {
            knob(point(o.x + px(p.x), o.y + px(p.y)), HANDLE, color, window);
        }
        let size = match ids {
            [id] => self.ed.doc.get(*id).map(|n| (n.size.x, n.size.y)),
            _ => self.ed.bounds_of(ids).map(|b| (b.w, b.h)),
        };
        if let Some((w, h)) = size.filter(|_| !matches!(ids, [id] if self.light_below(*id))) {
            let low = self.below_handles();
            self.size_badge(&frame.map(|p| Vec2::new(p.x, p.y + low)), w, h, color, window, cx);
        }
    }

    pub fn size_badge(&self, frame: &[Vec2; 4], w: f32, h: f32, color: gpui::Hsla, window: &mut Window, cx: &mut Context<Self>) {
        let x = frame.iter().map(|p| p.x).sum::<f32>() / 4.;
        let y = frame.iter().map(|p| p.y).fold(f32::MIN, f32::max);
        let o = self.area.origin;
        badge(&format!("{} × {}", number(w), number(h)), point(o.x + px(x), o.y + px(y + 16.)), color, window, cx);
    }

    /// One line per document pixel, once a pixel is large enough to aim at.
    pub fn paint_grid(&self, window: &mut Window) {
        let zoom = self.view.zoom;
        if !self.prefs.grid || zoom < 8. {
            return;
        }
        let ink = if luminance(self.page_color()) > 0.5 { gpui::hsla(0., 0., 0., 0.07) } else { gpui::hsla(0., 0., 1., 0.08) };
        let view = self.view.area(self.area_size());
        let (o, s) = (self.area.origin, self.area.size);
        for x in view.x.ceil() as i32..=(view.x + view.w) as i32 {
            let at = o.x + px((x as f32 - self.view.offset.x) * zoom);
            window.paint_quad(fill(Bounds::new(point(at, o.y), size(px(1.), s.height)), ink));
        }
        for y in view.y.ceil() as i32..=(view.y + view.h) as i32 {
            let at = o.y + px((y as f32 - self.view.offset.y) * zoom);
            window.paint_quad(fill(Bounds::new(point(o.x, at), size(s.width, px(1.))), ink));
        }
    }

    /// Dots on a page without layers, so that moving and zooming can be seen.
    pub fn paint_dots(&self, window: &mut Window) {
        let ink = if luminance(self.page_color()) > 0.5 { gpui::hsla(0., 0., 0., 0.13) } else { gpui::hsla(0., 0., 1., 0.12) };
        // The distance doubles while zooming out, which keeps the number of dots within bounds.
        let mut step = 24. * self.view.zoom;
        while step < 18. {
            step *= 2.;
        }
        while step > 48. {
            step /= 2.;
        }
        let size = self.area_size();
        let start = |offset: f32| (-offset * self.view.zoom).rem_euclid(step);
        let (x0, y0) = (start(self.view.offset.x), start(self.view.offset.y));
        for row in 0..=(size.y / step) as usize {
            for column in 0..=(size.x / step) as usize {
                let at = point(self.area.origin.x + px(x0 + column as f32 * step), self.area.origin.y + px(y0 + row as f32 * step));
                window.paint_quad(fill(square(at, 1.5), ink).corner_radii(px(0.75)));
            }
        }
    }

    /// A turning arrow next to the pointer. The system has no pointer for this.
    pub fn paint_turn(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.turns_at(at) {
            return;
        }
        self.turning = true;
        let place = square(point(at.x + px(14.), at.y + px(14.)), 16.);
        window.paint_quad(fill(square(place.center(), 20.), MARK).corner_radii(px(10.)));
        let _ = window.paint_svg(square(place.center(), 13.), "icons/turn.svg".into(), None, gpui::TransformationMatrix::unit(), gpui::white(), cx);
    }

    /// Caret and selected text, turned with the layer.
    pub fn paint_text(&self, window: &mut Window) {
        let Some(text) = &self.text else { return };
        let world = self.ed.doc.world_transform(text.id());
        let place = |x: f32, y: f32| self.at(world.apply(Vec2::new(x, y)));
        self.outline(&self.screen_corners(text.id()), 1., MARK.opacity(0.7), window);
        let mut path = PathBuilder::fill();
        let mut any = false;
        for r in text.selection_rects(&self.ed) {
            any = true;
            path.add_polygon(&[place(r.x, r.y), place(r.x + r.w, r.y), place(r.x + r.w, r.y + r.h), place(r.x, r.y + r.h)], true);
        }
        if any && let Ok(path) = path.build() {
            window.paint_path(path, MARK.opacity(0.28));
        }
        if !any {
            let (top, height) = text.caret(&self.ed);
            line(place(top.x, top.y), place(top.x, top.y + height), 1.5, MARK, window);
        }
    }
}

pub fn is_component(node: &Node) -> bool {
    matches!(node.kind, NodeKind::Component(_) | NodeKind::ComponentSet(_) | NodeKind::Instance { .. })
}

pub fn between(a: Vec2, b: Vec2) -> Rect {
    Rect::new(a.x.min(b.x), a.y.min(b.y), (a.x - b.x).abs(), (a.y - b.y).abs())
}

/// A length for display: at most two decimals and no trailing zeros.
pub fn number(v: f32) -> String {
    let text = format!("{:.2}", v);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0".into() } else { text.into() }
}

pub fn square(center: Point<Pixels>, side: f32) -> Bounds<Pixels> {
    Bounds::new(point(center.x - px(side / 2.), center.y - px(side / 2.)), size(px(side), px(side)))
}

pub fn knob(center: Point<Pixels>, side: f32, color: Hsla, window: &mut Window) {
    window.paint_quad(fill(square(center, side), gpui::white()).corner_radii(px(2.)).border_widths(px(1.)).border_color(color));
}

pub fn line(a: Point<Pixels>, b: Point<Pixels>, width: f32, color: Hsla, window: &mut Window) {
    if a.x == b.x {
        window.paint_quad(fill(Bounds::from_corners(point(a.x - px(width / 2.), a.y.min(b.y)), point(a.x + px(width / 2.), a.y.max(b.y))), color));
        return;
    }
    if a.y == b.y {
        window.paint_quad(fill(Bounds::from_corners(point(a.x.min(b.x), a.y - px(width / 2.)), point(a.x.max(b.x), a.y + px(width / 2.))), color));
        return;
    }
    let mut path = PathBuilder::stroke(px(width));
    path.move_to(a);
    path.line_to(b);
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

pub fn shape(text: &str, color: Hsla, window: &Window) -> gpui::ShapedLine {
    let text: Arc<str> = text.replace('\n', " ").into();
    let run = TextRun { len: text.len(), font: font("Geist"), color, background_color: None, underline: None, strikethrough: None };
    window.text_system().shape_line(text.into(), px(LABEL), &[run], None)
}

pub fn label(text: &str, at: Point<Pixels>, color: Hsla, width: Option<f32>, window: &mut Window, cx: &mut Context<Workspace>) {
    let mut line = shape(text, color, window);
    if let Some(width) = width.map(px).filter(|w| *w < line.width) {
        let room = width - shape("…", color, window).width;
        let kept = line.index_for_x(room).unwrap_or(0);
        line = shape(&format!("{}…", text[..kept].trim_end()), color, window);
    }
    let area = Bounds::new(at, size(width.map(px).unwrap_or(line.width), px(16.)));
    window.with_content_mask(Some(ContentMask { bounds: area }), |window| {
        let _ = line.paint(at, px(16.), TextAlign::Left, None, window, cx);
    });
}

pub fn badge(text: &str, center: Point<Pixels>, color: Hsla, window: &mut Window, cx: &mut Context<Workspace>) {
    let line = shape(text, gpui::white(), window);
    let (w, h) = (line.width + px(10.), px(17.));
    let at = point(center.x - w / 2., center.y - h / 2.);
    window.paint_quad(fill(Bounds::new(at, size(w, h)), color).corner_radii(px(5.)));
    let _ = line.paint(point(at.x + px(5.), at.y), h, TextAlign::Left, None, window, cx);
}
