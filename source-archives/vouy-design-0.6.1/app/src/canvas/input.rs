//! What mouse, wheel and keys do on the canvas.

use super::*;

impl Workspace {
    fn mods(&self, m: Modifiers) -> Mods {
        Mods { keep_ratio: m.shift, from_center: m.alt, snap: self.prefs.snap && !ui::secondary(&m), step: m.shift }
    }

    pub fn hit(&mut self, p: Vec2, deep: bool) -> Option<NodeId> {
        self.seeing(|this| {
            this.index();
            let (_, _, index) = this.hits.as_ref()?;
            index.hit(&this.ed, p, SLACK / this.view.zoom, deep)
        })
    }

    pub fn index(&mut self) {
        let (rev, page) = (self.ed.rev(), self.ed.page());
        if self.hits.as_ref().is_none_or(|(r, p, _)| *r != rev || *p != page) {
            self.hits = Some((rev, page, HitIndex::build(&self.ed)));
        }
    }

    pub fn mouse_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Another button pressed in the middle of a drag does nothing.
        if self.gesture.is_some() || self.keeps_draft(cx) {
            return;
        }
        if self.dropper_down(e, window, cx) {
            return;
        }
        self.held = e.button;
        self.finish_field(cx);
        self.motion_press(cx);
        window.focus(&self.focus, cx);
        self.menu = None;
        self.picker = None;
        cx.notify();
        if self.preview {
            if e.button == MouseButton::Left {
                self.show_down(e.position, cx);
            }
            return;
        }
        if self.space || self.tool == Tool::Hand || e.button == MouseButton::Middle {
            self.flight = None;
            self.ai_let_go();
            self.gesture = Some(Gesture::Pan(e.position));
            return;
        }
        if self.hand_down(e, cx) || self.link_down(e.position, window, cx) {
            return;
        }
        let p = self.to_page(e.position);
        if self.crop_down(e, p) || self.fine_down(e, p, cx) {
            return;
        }
        match self.tool {
            // A double click opens texts and shapes, which changes the document.
            Tool::Select | Tool::Hand | Tool::Scale if e.click_count > 1 => self.select_down(e, p, cx),
            Tool::Select | Tool::Hand | Tool::Scale => self.seeing(|this| this.select_down(e, p, cx)),
            Tool::Comment => self.start_comment(p, cx),
            Tool::Draw(shape) => {
                self.end_text(cx);
                self.gesture = Some(Gesture::Draw(Box::new(Draw::begin(&self.ed, shape, p, self.seen()))));
            }
            Tool::Pen => {
                let slack = 8. / self.view.zoom;
                if self.pen.as_ref().is_some_and(|pen| pen.close_target(p, slack)) {
                    self.end_pen(true, cx);
                } else {
                    let p = self.pen_point(p, e.modifiers);
                    self.pen.get_or_insert_with(Pen::new).down(p);
                    self.gesture = Some(Gesture::Pen);
                }
            }
            Tool::Pencil => {
                let mut line = Freehand::new();
                line.add(p);
                self.freehand = Some(line);
                self.gesture = Some(Gesture::Freehand);
            }
            Tool::Text => {
                self.end_text(cx);
                let under = self.hit(p, true).filter(|id| self.ed.doc.get(*id).is_some_and(|n| matches!(n.kind, NodeKind::Text(_))));
                match under {
                    Some(id) => {
                        self.start_text(id, Some(p), cx);
                        self.tool = Tool::Select;
                    }
                    None => self.gesture = Some(Gesture::Write(Box::new(Draw::begin(&self.ed, Shape::Rectangle, p, self.seen())))),
                }
            }
        }
    }

    pub fn select_down(&mut self, e: &MouseDownEvent, p: Vec2, cx: &mut Context<Self>) {
        if self.text.is_some() {
            if self.text_click(p, e.modifiers.shift, e.click_count) {
                self.gesture = Some(Gesture::Text);
                return;
            }
            self.end_text(cx);
        }
        if self.begin_fx(e.position) {
            return;
        }
        if let Some(drag) = self.begin_extra(e.position) {
            self.gesture = Some(Gesture::Extra(drag));
            return;
        }
        if let Some(grab) = self.grab_at(self.to_local(e.position)) {
            let ids = self.ed.editable_selection();
            if let Some(drag) = Drag::begin(&self.ed, &ids, grab, p, self.seen()) {
                self.turning = matches!(grab, Grab::Rotate(_));
                self.gesture = Some(Gesture::Move { drag: Box::new(drag), start: e.position, moved: false, pick: None, copy: None });
                return;
            }
        }
        let hit = self.label_at(e.position).or_else(|| self.hit(p, ui::secondary(&e.modifiers) || e.click_count == 2));
        if e.click_count == 2
            && let Some(id) = hit
        {
            if self.ed.doc.get(id).is_some_and(|n| matches!(n.kind, NodeKind::Text(_))) {
                self.start_text(id, Some(p), cx);
            } else if self.ed.selection() == [id] && self.can(crate::commands::Cmd::Crop) {
                self.start_crop(cx);
            } else if self.opens_points(id) {
                self.enter_points(id, cx);
            } else {
                self.ed.select([id]);
            }
            return;
        }
        let Some(id) = hit else {
            let keep = if e.modifiers.shift { self.ed.selection().to_vec() } else { Vec::new() };
            self.ed.select(keep.clone());
            self.gesture = Some(Gesture::Marquee { from: p, to: p, keep });
            return;
        };
        if e.modifiers.shift {
            self.ed.toggle_selected(id);
            return;
        }
        let held = self.ed.is_selected(id);
        if !held {
            self.ed.select([id]);
        }
        let ids = self.ed.editable_selection();
        if let Some(drag) = Drag::begin(&self.ed, &ids, DragKind::Move, p, self.seen()) {
            self.gesture = Some(Gesture::Move {
                drag: Box::new(drag),
                start: e.position,
                moved: false,
                pick: held.then_some(id),
                copy: e.modifiers.alt.then_some(Copying::Asked(p)),
            });
        }
    }

    pub fn right_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.gesture.is_some() || self.end_dropper(cx) {
            return;
        }
        window.focus(&self.focus, cx);
        if self.preview {
            return;
        }
        self.settle(cx);
        let p = self.to_page(e.position);
        match self.seeing(|this| this.label_at(e.position).or_else(|| this.hit(p, false))) {
            Some(id) if !self.ed.is_selected(id) => self.ed.select([id]),
            None => self.ed.clear_selection(),
            _ => {}
        }
        let list = ui::secondary(&e.modifiers) && !self.layers_under(p).is_empty();
        self.menu = Some((if list { Menu::Under(p) } else { Menu::Canvas(p) }, e.position));
        cx.notify();
    }

    pub fn mouse_move(&mut self, at: Point<Pixels>, modifiers: Modifiers, cx: &mut Context<Self>) {
        let p = self.to_page(at);
        let mods = self.mods(modifiers);
        let slack = 6. / self.view.zoom;
        let mut gesture = self.gesture.take();
        match &mut gesture {
            Some(Gesture::Pan(last)) => {
                self.view.pan(f32::from(at.x - last.x), f32::from(at.y - last.y));
                *last = at;
            }
            Some(Gesture::Move { drag, start, moved, copy, .. }) => {
                let far = (f32::from(at.x - start.x)).hypot(f32::from(at.y - start.y)) > SLACK;
                if *moved || far {
                    if let Some(Copying::Asked(from)) = *copy {
                        let steps = self.ed.steps();
                        let ids = self.ed.editable_selection();
                        let copies = self.ed.duplicate(&ids, Vec2::ZERO);
                        let ids = self.check(copies, cx).unwrap_or_default();
                        match Drag::begin(&self.ed, &ids, DragKind::Move, from, self.seen()) {
                            Some(started) => (**drag, *copy) = (started, Some(Copying::Made(steps))),
                            None => {
                                let _ = self.ed.take_back(steps);
                                return;
                            }
                        }
                    }
                    *moved = true;
                    self.feedback = drag.update(&mut self.ed, p, mods, slack);
                    // The numbers of the layer follow, the layer list has nothing new to show.
                    self.right.update(cx, |_, cx| cx.notify());
                }
            }
            Some(Gesture::Marquee { from, to, keep }) => {
                *to = p;
                let area = between(*from, *to);
                let mut ids = keep.clone();
                self.seeing(|this| {
                    this.index();
                    if let Some((_, _, index)) = &this.hits {
                        ids.extend(index.marquee(&this.ed, area));
                    }
                });
                if self.ed.selection() != ids {
                    self.ed.select(ids);
                    cx.notify();
                }
            }
            Some(Gesture::Draw(draw) | Gesture::Write(draw)) => self.feedback = draw.update(p, mods, slack),
            Some(Gesture::Pen) => {
                if let Some(pen) = &mut self.pen {
                    pen.drag(p);
                }
            }
            Some(Gesture::Freehand) => {
                if let Some(line) = &mut self.freehand {
                    line.add(p);
                }
            }
            Some(Gesture::Text) => self.text_drag(p),
            Some(Gesture::Fine(fine)) => self.fine_move(fine, at, modifiers, cx),
            Some(Gesture::Link(pulled)) => self.link_move(pulled, at),
            Some(Gesture::Show(last)) => *last = at,
            Some(Gesture::Fx(drag)) => {
                self.drag_fx(drag, at, modifiers, cx);
                self.right.update(cx, |_, cx| cx.notify());
            }
            Some(Gesture::Extra(drag)) => {
                self.drag_extra(drag, at, modifiers, cx);
                self.right.update(cx, |_, cx| cx.notify());
            }
            Some(Gesture::Crop) => {
                self.crop_drag(p, mods, slack);
                self.right.update(cx, |_, cx| cx.notify());
            }
            None => {}
        }
        self.gesture = gesture;
        if self.preview {
            self.show_move(Some(at), cx);
            return;
        }
        self.redraw_canvas(cx);
    }

    pub fn mouse_up(&mut self, cx: &mut Context<Self>) {
        let Some(gesture) = self.gesture.take() else { return };
        self.turning = false;
        self.feedback = Feedback::default();
        cx.notify();
        match gesture {
            Gesture::Move { drag, moved: true, copy, .. } => {
                let done = drag.finish(&mut self.ed);
                self.check(done, cx);
                if let Some(Copying::Made(steps)) = copy {
                    // A copy that went nowhere would hide right on top of its original.
                    if self.ed.steps() > steps + 1 {
                        self.ed.join_since(steps);
                    } else {
                        let undone = self.ed.take_back(steps);
                        self.check(undone, cx);
                    }
                }
            }
            Gesture::Move { drag, pick, .. } => {
                drag.cancel(&mut self.ed);
                if let Some(id) = pick {
                    self.ed.select([id]);
                }
            }
            Gesture::Draw(draw) => {
                let done = draw.finish(&mut self.ed);
                self.check(done, cx);
                self.tool = Tool::Select;
            }
            Gesture::Write(draw) => {
                let made = draw.finish_text(&mut self.ed);
                if let Some(id) = self.check(made, cx) {
                    self.start_text(id, None, cx);
                    self.tool = Tool::Select;
                }
            }
            Gesture::Pen => {
                if let Some(pen) = &mut self.pen {
                    pen.up();
                }
            }
            Gesture::Freehand => {
                if let Some(line) = self.freehand.take() {
                    let done = line.finish(&mut self.ed, self.view.zoom);
                    self.check(done, cx);
                }
            }
            Gesture::Fine(fine) => self.fine_up(fine, cx),
            Gesture::Link(pulled) => self.link_up(*pulled, cx),
            Gesture::Show(at) => self.show_up(at, cx),
            Gesture::Fx(_) | Gesture::Extra(_) => {
                self.ed.commit_live();
            }
            Gesture::Crop => self.crop_drop(true),
            Gesture::Pan(_) | Gesture::Marquee { .. } | Gesture::Text => {}
        }
    }

    pub fn cancel_gesture(&mut self, gesture: Gesture) {
        match gesture {
            Gesture::Move { drag, copy, .. } => {
                drag.cancel(&mut self.ed);
                if let Some(Copying::Made(steps)) = copy {
                    let _ = self.ed.take_back(steps);
                }
            }
            Gesture::Freehand => self.freehand = None,
            Gesture::Fine(fine) => self.fine_cancel(fine),
            Gesture::Fx(_) => self.ed.cancel_live(),
            Gesture::Extra(drag) => self.cancel_extra(drag),
            Gesture::Crop => self.crop_drop(false),
            _ => {}
        }
        self.turning = false;
        self.feedback = Feedback::default();
    }

    /// Where a point of the pen goes: on whole pixels, and with Shift in steps of 45 degrees.
    fn pen_point(&self, p: Vec2, keys: Modifiers) -> Vec2 {
        let mods = self.mods(keys);
        let p = self.pen.as_ref().filter(|_| mods.step).map_or(p, |pen| pen.straight(p));
        if mods.snap { Vec2::new(p.x.round(), p.y.round()) } else { p }
    }

    pub fn end_pen(&mut self, closed: bool, cx: &mut Context<Self>) {
        if let Some(pen) = self.pen.take() {
            let done: EditResult<Option<NodeId>> = pen.finish(&mut self.ed, closed);
            if self.check(done, cx).flatten().is_some() {
                self.tool = Tool::Select;
            }
        }
    }

    pub fn hovered(&mut self, at: Point<Pixels>, modifiers: Modifiers, cx: &mut Context<Self>) {
        if self.gesture.is_some() {
            return;
        }
        if self.extra.dropper.is_some() {
            self.redraw_canvas(cx);
            return;
        }
        if self.preview {
            self.show_move(Some(at), cx);
            return;
        }
        let taken = self.link_over(at);
        if taken != self.proto.over {
            self.proto.over = taken;
            self.redraw_canvas(cx);
        }
        if self.fine_hover(at, modifiers, cx) {
            return;
        }
        let p = self.to_page(at);
        if self.pen.is_some() {
            let p = self.pen_point(p, modifiers);
            if let Some(pen) = &mut self.pen {
                pen.hover(p);
            }
            self.redraw_canvas(cx);
            return;
        }
        let grabs = self.crop.is_some()
            || (self.text.is_none() && (self.grab_at(self.to_local(at)).is_some() || self.fx_handle_at(at).is_some() || self.has_extra_at(at)));
        let over = match self.tool {
            // A press here takes a handle, not the layer behind it.
            Tool::Select if grabs || taken.is_some() => None,
            Tool::Select | Tool::Scale if self.text.is_none() => self.label_at(at).or_else(|| self.hit(p, ui::secondary(&modifiers))),
            _ => None,
        };
        if over != self.hover {
            self.hover = over;
            self.hover_changed(cx);
        } else if self.cursor(at) != self.cursor_now || self.turns_at(at) || std::mem::take(&mut self.turning) {
            self.redraw_canvas(cx);
        }
    }

    pub fn wheel(&mut self, e: &ScrollEvent, cx: &mut Context<Self>) {
        let d = e.delta.pixel_delta(px(WHEEL_LINE));
        let (mut x, mut y) = (f32::from(d.x), f32::from(d.y));
        self.ai_let_go();
        if self.preview {
            // A trackpad sends a pinch as the wheel with Ctrl.
            if e.modifiers.control || e.modifiers.platform {
                if y != 0. {
                    self.show_pinch(e.position, y > 0., cx);
                }
                return;
            }
            if e.modifiers.shift && x == 0. {
                (x, y) = (y, 0.);
            }
            self.show_wheel(e.position, x, y, cx);
            return;
        }
        if ui::secondary(&e.modifiers) || e.modifiers.control {
            let zoom = self.view.zoom * (y * 0.0045).clamp(-0.6, 0.6).exp();
            self.view.zoom_at(self.to_local(e.position), zoom);
        } else {
            if e.modifiers.shift && x == 0. {
                (x, y) = (y, 0.);
            }
            self.view.pan(x, y);
        }
        self.flight = None;
        self.redraw_canvas(cx);
    }

    pub fn pinch(&mut self, e: &PinchEvent, cx: &mut Context<Self>) {
        if self.preview && e.delta.abs() > 0.02 {
            self.show_pinch(e.position, e.delta > 0., cx);
        } else if !self.preview {
            self.view.zoom_at(self.to_local(e.position), self.view.zoom * (1. + e.delta));
            self.flight = None;
            self.redraw_canvas(cx);
        }
    }

    pub fn key_down(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.text.is_some() {
            self.text_key(e, window, cx);
        } else if self.motion_key(e, cx) {
        } else if e.keystroke.key == "space" && !self.preview && !e.keystroke.modifiers.modified() {
            self.space = true;
            cx.stop_propagation();
            cx.notify();
        }
    }

    pub fn cursor(&self, at: Point<Pixels>) -> CursorStyle {
        if let Some(style) = self.fine_cursor(at) {
            return style;
        }
        match &self.gesture {
            Some(Gesture::Pan(_)) => return CursorStyle::ClosedHand,
            Some(Gesture::Text) => return CursorStyle::IBeam,
            Some(Gesture::Fx(_)) => return CursorStyle::ClosedHand,
            _ => {}
        }
        if self.extra.dropper.is_some() && !self.space {
            return CursorStyle::Crosshair;
        }
        if self.preview {
            return self.show_cursor(at);
        }
        if self.link_over(at).is_some() {
            return CursorStyle::PointingHand;
        }
        if self.space || self.tool == Tool::Hand {
            return CursorStyle::OpenHand;
        }
        if let Some(style) = self.crop_cursor(at) {
            return style;
        }
        match self.tool {
            Tool::Draw(_) | Tool::Pen | Tool::Pencil | Tool::Comment => CursorStyle::Crosshair,
            Tool::Text => CursorStyle::IBeam,
            _ if self.text.is_some() => CursorStyle::IBeam,
            _ if self.fx_handle_at(at).is_some() => CursorStyle::OpenHand,
            _ if self.extra_cursor(at).is_some() => self.extra_cursor(at).unwrap_or(CursorStyle::Arrow),
            _ => match self.grab_at(self.to_local(at)) {
                Some(Grab::Resize(handle)) => self.resize_cursor(handle),
                Some(Grab::Rotate(_)) => CursorStyle::Crosshair,
                _ => CursorStyle::Arrow,
            },
        }
    }

    pub fn resize_cursor(&self, handle: Handle) -> CursorStyle {
        let turn = match self.ed.top_selection().as_slice() {
            [id] => self.ed.doc.world_transform(*id).rotation_rad().to_degrees(),
            _ => 0.,
        };
        let base: f32 = match handle {
            Handle::E | Handle::W => 0.,
            Handle::SE | Handle::NW => 45.,
            Handle::N | Handle::S => 90.,
            Handle::NE | Handle::SW => 135.,
        };
        match ((base + turn) / 45.).round().rem_euclid(4.) as u32 {
            0 => CursorStyle::ResizeLeftRight,
            1 => CursorStyle::ResizeUpLeftDownRight,
            2 => CursorStyle::ResizeUpDown,
            _ => CursorStyle::ResizeUpRightDownLeft,
        }
    }

    /// Whether the selection would turn when it is grabbed here, or turns now.
    pub fn turns_at(&self, at: Point<Pixels>) -> bool {
        match &self.gesture {
            None => {
                self.tool == Tool::Select
                    && self.text.is_none()
                    && self.crop.is_none()
                    && self.fx_handle_at(at).is_none()
                    && !self.has_extra_at(at)
                    && !self.space
                    && matches!(self.grab_at(self.to_local(at)), Some(Grab::Rotate(_)))
            }
            Some(_) => self.turning,
        }
    }
}
