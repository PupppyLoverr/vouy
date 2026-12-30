//! Presenting: the prototype fills the window and plays the way it would on the device.

use std::time::{Duration, Instant};

use gpui::{ClipboardItem, Keystroke, SharedString, Subscription, Task};
use vouy_design_core::doc::{Paint, PaintKind};
use vouy_design_core::ops::prototype::*;
use vouy_design_core::play::{Player, export_html, local_address, share};

use super::tiles::Tiles;
use super::*;
use crate::overlays::dialogs::Dialog;
use crate::overlays::picker::paint_color;
use crate::shell::DOCK;
use crate::ui::Tips;

/// Milliseconds the hint on what can be clicked shows.
const HINT: f32 = 900.;
const MARGIN: f32 = 16.;
/// A fitted screen is not drawn larger than this.
const LARGEST: f32 = 4.;

/// A prototype that is playing.
pub struct Show {
    pub player: Player,
    tiles: Tiles,
    began: Instant,
    /// When a click did nothing, to point out what can be clicked.
    hint: Option<Instant>,
    /// One pixel for each unit instead of the size that fits.
    actual: bool,
    /// The page a phone on the same network can open, while that is turned on.
    pub phone: Option<vouy_design_core::play::Share>,
    pan: Vec2,
    moving: bool,
    /// Wakes the player when something is about to happen by itself.
    wake: Option<Task<()>>,
    /// What the bar shows, to draw it again only for a change.
    shown: (NodeId, bool),
    _keys: Subscription,
}

impl Show {
    /// What is left to free when the document is replaced.
    pub fn into_tiles(self) -> Tiles {
        self.tiles
    }
}

/// A key press the way prototypes store it.
pub fn key_of(k: &Keystroke) -> Option<String> {
    let m = &k.modifiers;
    if matches!(k.key.as_str(), "" | "shift" | "control" | "ctrl" | "alt" | "platform" | "cmd" | "super" | "function" | "fn") {
        return None;
    }
    let mods = [(m.control || m.platform, "ctrl+"), (m.alt, "alt+"), (m.shift, "shift+")];
    key_name(&(mods.iter().filter(|m| m.0).map(|m| m.1).collect::<String>() + &k.key))
}

impl Workspace {
    /// Starts at `start`, else at the frame of the selection, the first flow or the first frame.
    pub fn present(&mut self, start: Option<NodeId>, window: &mut Window, cx: &mut Context<Self>) {
        self.settle(cx);
        let page = self.ed.page();
        let chosen = self.ed.selection().first().and_then(|id| screen_of(&self.ed.doc, *id));
        let start = start.or(chosen).or_else(|| Player::start_on(&self.ed.doc, page));
        let player = match start.map(|id| Player::new(&self.ed.doc, id)).transpose() {
            Ok(player) => player,
            Err(e) => {
                self.say(e.to_string(), true, cx);
                return;
            }
        };
        (self.menu, self.picker, self.hover, self.flight) = (None, None, None, None);
        (self.proto.over, self.proto.listening) = (None, None);
        self.views.insert(page, self.view);
        self.preview = true;
        if let Some(old) = self.proto.show.take() {
            self.tiles.discard(old.tiles);
        }
        self.proto.show = player.map(|player| {
            let (weak, here) = (cx.weak_entity(), window.window_handle());
            let keys = cx.intercept_keystrokes(move |e, window, cx| {
                if window.window_handle() == here && weak.update(cx, |this, cx| this.show_key(&e.keystroke, window, cx)).unwrap_or(false) {
                    cx.stop_propagation();
                }
            });
            let shown = (player.frame(), false);
            let (tiles, began) = (Tiles::whole(), cx.background_executor().now());
            Box::new(Show { player, tiles, began, hint: None, actual: false, phone: None, pan: Vec2::ZERO, moving: false, wake: None, shown, _keys: keys })
        });
        window.focus(&self.focus, cx);
        self.play_on(cx);
        cx.notify();
    }

    pub fn stop_presenting(&mut self, cx: &mut Context<Self>) {
        self.preview = false;
        self.menu = None;
        self.gesture = None;
        if let Some(show) = self.proto.show.take() {
            self.tiles.discard(show.tiles);
            // The interceptor may be running right now.
            let keys = show._keys;
            cx.defer(move |_| drop(keys));
        }
        self.page_changed();
        cx.notify();
    }

    pub fn toggle_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.preview { self.stop_presenting(cx) } else { self.present(None, window, cx) }
    }

    /// The frames that can be shown, in the order of the layers.
    pub fn frames(&self) -> Vec<NodeId> {
        shown_screens(&self.ed.doc, self.ed.page())
    }

    /// Lets time pass for the player and acts on what happened.
    fn play_on(&mut self, cx: &mut Context<Self>) {
        match self.advance(cx) {
            Some(true) => cx.notify(),
            Some(false) => self.redraw_canvas(cx),
            None => {}
        }
    }

    /// Whether the whole window has something new, or only the screen.
    fn advance(&mut self, cx: &mut Context<Self>) -> Option<bool> {
        let now = cx.background_executor().now();
        let show = self.proto.show.as_mut()?;
        let tick = show.player.tick(now.saturating_duration_since(show.began).as_secs_f64() * 1000.);
        show.moving = tick.moving;
        show.wake = tick.wake.filter(|_| !tick.moving).map(|ms| {
            // A timer that ends a hair early would leave the player waiting, so there is a little more.
            let wait = Duration::from_secs_f64((ms.clamp(0., 3_600_000.) + 1.) / 1000.);
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |this, cx| this.play_on(cx));
            })
        });
        let links = show.player.take_links();
        let bar = (show.player.frame(), show.player.can_go_back());
        let turned = std::mem::replace(&mut show.shown, bar) != bar;
        let asks = !links.is_empty();
        if asks {
            match &mut self.dialog {
                Some(Dialog::Link(open)) => open.extend(links),
                None => self.dialog = Some(Dialog::Link(links)),
                _ => {}
            }
        }
        if asks || turned { Some(true) } else { tick.changed.then_some(false) }
    }

    /// Changes the show from outside, such as from the bar.
    pub fn direct(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Player)) {
        if let Some(show) = &mut self.proto.show {
            f(&mut show.player);
        }
        self.play_on(cx);
        cx.notify();
    }

    /// Goes to the next or the previous frame of the page, whatever the links say.
    pub fn show_step(&mut self, by: i32, cx: &mut Context<Self>) {
        let frames = self.frames();
        let Some(now) = self.proto.show.as_ref().map(|s| s.player.frame()) else { return };
        let at = frames.iter().position(|f| *f == now).unwrap_or(0) as i32 + by;
        if let Some(to) = usize::try_from(at).ok().and_then(|at| frames.get(at)).copied() {
            self.direct(cx, |p| {
                p.go_to(to, None);
            });
        }
    }

    /// Serves the prototype to phones on the local network, or stops that.
    pub fn toggle_phone(&mut self, cx: &mut Context<Self>) {
        let Some(show) = &mut self.proto.show else { return };
        if show.phone.take().is_some() {
            self.say("Phone preview is off.", false, cx);
            cx.notify();
            return;
        }
        let (doc, start) = (self.ed.doc.clone(), show.player.frame());
        self.say("Making the page for the phone.", false, cx);
        cx.spawn(async move |this, cx| {
            let made = cx
                .background_executor()
                .spawn(async move {
                    let page = export_html(&doc, start, 2.).map_err(|e| e.to_string())?;
                    let ip = local_address().map_err(|_| "Connect to a network first.".to_string())?;
                    share(page.html, ip).map_err(|e| format!("The phone preview could not start: {e}"))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match made {
                    // Presenting may have ended meanwhile, and then the server stops at once.
                    Ok(made) => {
                        if let Some(show) = &mut this.proto.show {
                            cx.write_to_clipboard(ClipboardItem::new_string(made.url.clone()));
                            show.phone = Some(made);
                            this.say("Address copied. Open it on a phone in the same network.", false, cx);
                        }
                    }
                    Err(e) => this.say(e, true, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A pinch at a point of the window, for prototypes that react to it.
    pub fn show_pinch(&mut self, at: Point<Pixels>, apart: bool, cx: &mut Context<Self>) {
        let Some((p, true)) = self.on_screen(at) else { return };
        if let Some(show) = &mut self.proto.show {
            show.player.pinch(p, apart);
        }
        self.play_on(cx);
        self.redraw_canvas(cx);
    }

    pub fn toggle_actual(&mut self, cx: &mut Context<Self>) {
        if let Some(show) = &mut self.proto.show {
            show.actual = !show.actual;
            show.pan = Vec2::ZERO;
        }
        cx.notify();
    }

    /// Returns whether the key was used. The prototype comes first, so that its own keys work.
    fn show_key(&mut self, k: &Keystroke, _: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.dialog.is_some() || self.proto.show.is_none() {
            return false;
        }
        if self.menu.is_some() {
            if k.key == "escape" {
                self.menu = None;
                cx.notify();
                return true;
            }
            return false;
        }
        let m = &k.modifiers;
        // What is typed into a form field is no shortcut.
        if let Some(show) = &mut self.proto.show
            && show.player.typing()
            && !m.control
            && !m.platform
            && !matches!(k.key.as_str(), "escape" | "enter" | "tab" | "backspace")
        {
            if let Some(text) = &k.key_char {
                show.player.type_text(text);
            }
            self.play_on(cx);
            self.redraw_canvas(cx);
            return true;
        }
        let own = ui::secondary(m) && !m.shift && !m.alt && matches!(k.key.as_str(), "p" | "w" | "q");
        if own {
            return false;
        }
        if let (Some(keys), Some(show)) = (key_of(k), &mut self.proto.show)
            && show.player.key(&keys)
        {
            self.play_on(cx);
            self.redraw_canvas(cx);
            return true;
        }
        if m.modified() {
            return false;
        }
        match k.key.as_str() {
            "escape" => self.stop_presenting(cx),
            "right" | "down" | "pagedown" => self.show_step(1, cx),
            "left" | "up" | "pageup" => self.show_step(-1, cx),
            "r" => self.direct(cx, Player::restart),
            "backspace" => self.direct(cx, |p| {
                p.back();
            }),
            "z" => self.toggle_actual(cx),
            _ => return false,
        }
        true
    }

    /// Where the screen is in the window, and how many pixels one of its units has.
    pub fn screen_area(&self) -> Option<(Bounds<Pixels>, f32)> {
        let show = self.proto.show.as_ref()?;
        let (size, all) = (show.player.size(), self.area_size());
        let (scale, center) = self.show_scale(size, all, show.actual);
        let pan = show_pan(show.pan, size, all, scale);
        let corner = |mid: f32, side: f32| (mid - side * scale / 2.).round();
        let at = point(px(corner(center.x, size.x) - pan.x), px(corner(center.y, size.y) - pan.y));
        Some((Bounds::new(self.area.origin + at, gpui::size(px(size.x * scale), px(size.y * scale))), scale))
    }

    fn show_scale(&self, size: Vec2, all: Vec2, actual: bool) -> (f32, Vec2) {
        // The bar at the bottom keeps its place, except when the screen is larger than the window anyway.
        let room = Vec2::new((all.x - 2. * MARGIN).max(1.), (all.y - MARGIN - DOCK - 2. * ui::GAP).max(1.));
        let fit = (room.x / size.x).min(room.y / size.y).clamp(0.01, LARGEST);
        let scale = if actual { 1. } else { fit };
        let fits = size.y * scale <= room.y + 0.5;
        (scale, Vec2::new(all.x / 2., if fits { MARGIN + room.y / 2. } else { all.y / 2. }))
    }

    fn on_screen(&self, at: Point<Pixels>) -> Option<(Vec2, bool)> {
        let (area, scale) = self.screen_area()?;
        Some((Vec2::new(f32::from(at.x - area.left()) / scale, f32::from(at.y - area.top()) / scale), area.contains(&at)))
    }

    pub fn show_down(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some((p, _)) = self.on_screen(at).filter(|p| p.1) else { return };
        if let Some(show) = &mut self.proto.show {
            show.player.pointer_down(p);
            self.gesture = Some(Gesture::Show(at));
        }
        self.play_on(cx);
        self.redraw_canvas(cx);
    }

    /// `None` when the pointer went to the bar.
    pub fn show_move(&mut self, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let p = at.and_then(|at| self.on_screen(at)).filter(|(_, inside)| *inside || self.gesture.is_some()).map(|p| p.0);
        if let Some(show) = &mut self.proto.show {
            show.player.pointer_move(p);
        }
        self.play_on(cx);
        if at.is_some_and(|at| self.cursor(at) != self.cursor_now) {
            self.redraw_canvas(cx);
        }
    }

    pub fn show_up(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some((p, _)) = self.on_screen(at) else { return };
        let now = cx.background_executor().now();
        if let Some(show) = &mut self.proto.show
            && !show.player.pointer_up(p)
        {
            show.hint = Some(now);
        }
        self.play_on(cx);
        self.redraw_canvas(cx);
    }

    /// Scrolls what is under the pointer, or a screen that is larger than the window.
    pub fn show_wheel(&mut self, at: Point<Pixels>, x: f32, y: f32, cx: &mut Context<Self>) {
        let (Some((p, inside)), Some((_, scale))) = (self.on_screen(at), self.screen_area()) else { return };
        let all = self.area_size();
        let Some(show) = &mut self.proto.show else { return };
        if !(inside && show.player.wheel(p, Vec2::new(-x / scale, -y / scale))) {
            let size = show.player.size();
            let pan = show_pan(show.pan, size, all, scale);
            show.pan = show_pan(Vec2::new(pan.x - x, pan.y - y), size, all, scale);
        }
        self.play_on(cx);
        self.redraw_canvas(cx);
    }

    pub fn show_cursor(&self, at: Point<Pixels>) -> CursorStyle {
        let hot = self.on_screen(at).is_some_and(|(p, inside)| inside && self.proto.show.as_ref().is_some_and(|s| s.player.is_hotspot(p)));
        if hot { CursorStyle::PointingHand } else { CursorStyle::Arrow }
    }

    pub fn paint_show(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if self.advance(cx) == Some(true) {
            // What changes while drawing is only seen by the next frame.
            let view = cx.entity();
            window.on_next_frame(move |_, cx| view.update(cx, |_, cx| cx.notify()));
        }
        let device = &self.ed.doc.prototype_device;
        let around: Hsla = paint_color(device.background.unwrap_or(vouy_design_core::doc::Color::BLACK)).into();
        window.paint_quad(fill(bounds, around).corner_radii(px(if self.rounded { crate::shell::ROUND } else { 0. })));
        let Some((area, scale)) = self.screen_area() else { return };
        let corner = DEVICES.iter().find(|d| device.preset.as_deref() == Some(d.0)).map_or(0., |d| d.2 * scale);
        let now = cx.background_executor().now();
        let Some(show) = &mut self.proto.show else { return };
        let part = area.intersect(&bounds);
        let offset = Vec2::new(f32::from(part.left() - area.left()) / scale, f32::from(part.top() - area.top()) / scale);
        let hint = show.hint.map(|t| 1. - now.saturating_duration_since(t).as_secs_f32() * 1000. / HINT).filter(|v| *v > 0.);
        if hint.is_none() {
            show.hint = None;
        }
        let frame = self.ed.doc.get(show.player.frame());
        window.with_content_mask(Some(ContentMask { bounds: part }), |window| {
            // A frame that is a little smaller than the screen does not leave a gap around it.
            if let Some(Paint { kind: PaintKind::Solid(c), .. }) = frame.and_then(|f| f.fills.iter().find(|p| p.visible)) {
                window.paint_quad(fill(area, paint_color(*c)));
            }
            let scene = show.player.scene();
            let more = show.tiles.paint(&scene.doc, scene.page, &vouy_design_core::canvas::View { offset, zoom: scale }, scene.rev, part, window);
            if let Some(strong) = hint {
                for r in show.player.hotspots() {
                    let at = point(area.left() + px(r.x * scale), area.top() + px(r.y * scale));
                    let spot = Bounds::new(at, size(px(r.w * scale), px(r.h * scale)));
                    let quad = fill(spot, MARK.opacity(0.22 * strong)).corner_radii(px(4.)).border_widths(px(1.5)).border_color(MARK.opacity(0.9 * strong));
                    window.paint_quad(quad);
                }
            }
            if more || show.moving || hint.is_some() {
                window.request_animation_frame();
            }
        });
        // Frames of a phone have square corners, so what is behind covers them. Outside of the mask, which would
        // leave a thin line where the edge of the screen is between two pixels.
        if corner > 0. {
            corners(area, corner, around, window);
        }
        let ring = if luminance_of(around) > 0.5 { gpui::hsla(0., 0., 0., 0.12) } else { gpui::hsla(0., 0., 1., 0.14) };
        window.paint_quad(outline(area.dilate(px(1.)), ring, gpui::BorderStyle::Solid).corner_radii(px(corner)));
    }

    pub fn preview_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let mut bar = ui::card(&t)
            .id("show-bar")
            .debug_selector(|| "show-bar".into())
            .h(px(DOCK))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(2.))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_move(cx.listener(|this, _, _, cx| {
                if this.gesture.is_none() {
                    this.show_move(None, cx);
                }
            }));
        if let Some(show) = &self.proto.show {
            let frames = self.frames();
            let now = show.player.frame();
            let at = frames.iter().position(|f| *f == now);
            let name = self.name_of_layer(now);
            let place = at.filter(|_| frames.len() > 1).map(|i| format!("{} of {}", i + 1, frames.len()));
            let step = |id: &'static str, icon: &'static str, tip: &'static str, by: i32, on: bool, cx: &mut Context<Self>| {
                ui::tool(id, icon, false, on, cx)
                    .debug_selector(move || id.into())
                    .tip(tip)
                    .when(on, |d| d.on_click(cx.listener(move |this, _, _, cx| this.show_step(by, cx))))
            };
            let act = |id: &'static str, icon: &'static str, tip: &'static str, on: bool, f: fn(&mut Player), cx: &mut Context<Self>| {
                ui::tool(id, icon, false, on, cx)
                    .debug_selector(move || id.into())
                    .tip(tip)
                    .when(on, |d| d.on_click(cx.listener(move |this, _, _, cx| this.direct(cx, f))))
            };
            let gap = || div().w(px(12.));
            let back: fn(&mut Player) = |p| {
                p.back();
            };
            bar = bar
                .when(frames.len() > 1, |d| d.child(step("show-previous", "chevron-left", "Previous frame  Left", -1, at.is_some_and(|i| i > 0), cx)))
                .child(
                    ui::word("show-name", name, false, cx)
                        .debug_selector(|| "show-name".into())
                        .max_w(px(if self.area_size().x < 640. { 110. } else { 220. }))
                        .truncate()
                        .help("Choose a flow or a frame")
                        .on_click(cx.listener(|this, e, _, cx| this.open_menu(Menu::Show, e, cx))),
                )
                .children(place.map(|p| div().pr(px(6.)).flex_none().text_color(t.faint).child(p)))
                .when(frames.len() > 1, |d| d.child(step("show-next", "chevron-right", "Next frame  Right", 1, at.is_some_and(|i| i + 1 < frames.len()), cx)))
                .child(gap())
                .child(act("show-back", "arrow-left", "Go back  Backspace", show.player.can_go_back(), back, cx))
                .child(act("show-restart", "retry", "Restart  R", true, Player::restart, cx))
                .child(
                    ui::word("show-size", if show.actual { "100%" } else { "Fit" }, false, cx)
                        .debug_selector(|| "show-size".into())
                        .help(if show.actual { "Fit the window  Z" } else { "Show at 100%  Z" })
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_actual(cx))),
                )
                .child(
                    ui::word("show-phone", if show.phone.is_some() { "Phone on" } else { "Phone" }, show.phone.is_some(), cx)
                        .debug_selector(|| "show-phone".into())
                        .help(match &show.phone {
                            Some(p) => SharedString::from(format!("{}  Click to turn off", p.url)),
                            None => "Open this prototype on a phone in the same network".into(),
                        })
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_phone(cx))),
                )
                .child(gap());
        }
        let bar = bar.child(
            ui::word("preview-done", "Done  Esc", false, cx)
                .debug_selector(|| "show-done".into())
                .on_click(cx.listener(|this, _, _, cx| this.stop_presenting(cx))),
        );
        let bar = div().absolute().bottom(px(ui::GAP)).left_0().right_0().flex().justify_center().child(bar);
        if self.proto.show.is_some() {
            return bar.into_any_element();
        }
        let light = self.ed.doc.prototype_device.background.is_some_and(|c| luminance(c) > 0.5);
        let ink = |a: f32| gpui::hsla(0., 0., if light { 0. } else { 1. }, a);
        div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .child(div().text_size(px(15.)).text_color(ink(0.8)).child("This page has no frames"))
            .child(div().text_size(px(12.5)).text_color(ink(0.5)).child("Every frame of a page is one screen. Draw one with F first."))
            .child(bar)
            .into_any_element()
    }

    /// The flows and the frames to go to while presenting.
    pub fn show_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let now = self.proto.show.as_ref().map(|s| s.player.frame());
        let flows: Vec<(NodeId, String)> = self.ed.flows(self.ed.page()).into_iter().map(|f| (f.start, f.name.clone())).collect();
        let frames: Vec<(NodeId, String)> = self.frames().into_iter().map(|id| (id, self.name_of_layer(id))).collect();
        let row = |kind: &'static str, i: usize, to: NodeId, name: String, on: bool, cx: &mut Context<Self>| {
            ui::menu_row((kind, i), name, None, on, true, cx).debug_selector(move || format!("{kind}-{i}")).on_click(cx.listener(move |this, _, window, cx| {
                if kind == "show-flow" {
                    this.present(Some(to), window, cx)
                } else {
                    this.menu = None;
                    this.direct(cx, |p| {
                        p.go_to(to, None);
                    });
                }
            }))
        };
        let flow_rows: Vec<_> = flows.into_iter().enumerate().map(|(i, (id, name))| row("show-flow", i, id, name, false, cx)).collect();
        let frame_rows: Vec<_> = frames.into_iter().enumerate().map(|(i, (id, name))| row("show-frame", i, id, name, now == Some(id), cx)).collect();
        div()
            .flex()
            .flex_col()
            .when(!flow_rows.is_empty(), |d| d.child(ui::menu_title("Start a flow", cx)).children(flow_rows))
            .child(ui::menu_title("Go to a frame", cx))
            .children(frame_rows)
            .into_any_element()
    }

    /// Whether the screen is drawn again and again now. For tests.
    #[cfg(test)]
    pub fn show_moves(&self) -> bool {
        self.proto.show.as_ref().is_some_and(|s| s.moving || s.hint.is_some())
    }
}

/// How far a screen can be moved so that no more than its edge comes into view.
fn show_pan(pan: Vec2, size: Vec2, all: Vec2, scale: f32) -> Vec2 {
    let most = |side: f32, room: f32| if side * scale > room { (side * scale - room) / 2. + MARGIN + DOCK } else { 0. };
    let (x, y) = (most(size.x, all.x), most(size.y, all.y));
    Vec2::new(pan.x.clamp(-x, x), pan.y.clamp(-y, y))
}

fn luminance_of(c: Hsla) -> f32 {
    let c = gpui::Rgba::from(c);
    c.r * 0.299 + c.g * 0.587 + c.b * 0.114
}

/// Covers what is outside of round corners.
fn corners(area: Bounds<Pixels>, radius: f32, color: Hsla, window: &mut Window) {
    let r = px(radius);
    let (l, t, right, b) = (area.left(), area.top(), area.right(), area.bottom());
    let out = px(1.);
    for (corner, a, z) in [
        (point(l - out, t - out), point(l - out, t + r), point(l + r, t - out)),
        (point(right + out, t - out), point(right - r, t - out), point(right + out, t + r)),
        (point(right + out, b + out), point(right + out, b - r), point(right - r, b + out)),
        (point(l - out, b + out), point(l + r, b + out), point(l - out, b - r)),
    ] {
        let mut path = PathBuilder::fill();
        path.move_to(corner);
        path.line_to(a);
        path.arc_to(point(r, r), px(0.), false, true, z);
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_get_the_names_of_the_player() {
        let of = |s: &'static str| key_of(&Keystroke::parse(s).unwrap());
        assert_eq!(of("ctrl-shift-k").as_deref(), Some("Ctrl+Shift+k"));
        assert_eq!(of("left").as_deref(), Some("arrowleft"));
        assert_eq!(of("space").as_deref(), Some("space"));
        assert_eq!(of("escape").as_deref(), Some("escape"));
    }

    #[test]
    fn a_large_screen_can_be_moved_and_a_small_one_stays() {
        let all = Vec2::new(1000., 800.);
        assert_eq!(show_pan(Vec2::new(500., 500.), Vec2::new(400., 400.), all, 1.), Vec2::ZERO);
        let far = show_pan(Vec2::new(5000., -5000.), Vec2::new(1200., 1800.), all, 1.);
        assert_eq!(far, Vec2::new(100. + MARGIN + DOCK, -(500. + MARGIN + DOCK)));
    }
}
