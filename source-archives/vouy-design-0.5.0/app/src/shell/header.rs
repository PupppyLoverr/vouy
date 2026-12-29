//! The header: menu and file at the left, the modes in the exact middle, zoom, presenting and export at the right. The space between moves the window.

use gpui::{AnyElement, Context, MouseButton, Role, SharedString, Window, WindowControlArea, div, prelude::*, px};
use vouy_design_core::bridge::{self, Vouy};

use crate::commands::Cmd;
use crate::extra::ExtraCmd;
use crate::extra::live::Line;
use crate::extra::vision::Vision;
use crate::modes::Mode;
use crate::overlays::menus::Menu;
use crate::panels::right::Key;
use crate::shell::BAR;
use crate::theme::Theme;
use crate::ui::{self, GAP, Tips};
use crate::workspace::Workspace;

/// Windows at least this wide show the state of the file and the project in words.
const WORDY: f32 = 1160.;
/// The room that the name of the file needs at least.
const NAME: f32 = 120.;

impl Workspace {
    /// Where the header begins. macOS puts its window buttons before it.
    pub fn header_start(&self) -> gpui::Pixels {
        px(if cfg!(target_os = "macos") && !self.fullscreen { 88. } else { GAP })
    }

    pub fn header(&mut self, framed: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);

        let name = if self.naming {
            let field = self.field(Key::DocName, &self.ed.doc.name.clone(), window, cx);
            div().w(px(180.)).h(px(28.)).px(px(7.)).flex().flex_none().items_center().rounded(px(8.)).bg(t.field).child(field).into_any_element()
        } else {
            ui::stop(div().id("doc-name"))
                .debug_selector(|| "doc-name".into())
                .max_w(px(220.))
                .min_w(px(40.))
                .h(px(28.))
                .px(px(7.))
                .flex()
                .items_center()
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|s| s.bg(t.hover))
                .font_weight(gpui::FontWeight::MEDIUM)
                .tip(match &self.file.path {
                    Some(path) => path.display().to_string(),
                    None => "Click to rename".to_string(),
                })
                .child(div().truncate().child(self.ed.doc.name.clone()))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.naming = true;
                    let name = this.ed.doc.name.clone();
                    let field = this.field(Key::DocName, &name, window, cx);
                    field.update(cx, |f, cx| {
                        f.sync(&name, cx);
                        f.edit(window, cx);
                    });
                    cx.notify();
                }))
                .into_any_element()
        };
        let (status, problem) = self.save_status();
        let width = f32::from(window.viewport_size().width);
        let narrow = width < crate::panels::NARROW;
        // The words need room beside the switch in the middle.
        let words = width >= WORDY || self.home;
        let side = (width - Self::switch_width(narrow)) / 2. - ui::GAP;
        let part = |id: &'static str| {
            div().id(id).h_full().flex().items_center().gap(px(2.)).occlude().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        let menu = ui::stop(div().id("app-menu"))
            .h(px(30.))
            .px(px(6.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(5.))
            .rounded(px(9.))
            .cursor_pointer()
            .hover(|s| s.bg(t.hover))
            .debug_selector(|| "app-menu".into())
            .tip("Menu")
            .child(ui::mark(20., t.text))
            .child(ui::icon("chevron-down", 9., t.muted))
            .on_click(cx.listener(|this, e, _, cx| this.open_menu(Menu::App, e, cx)));
        // The first part is as wide as the panel under it, so that the name stands over the canvas.
        // In a narrow window that would take the room of the name.
        let start = self.header_start();
        let first = self.shows(true).then(|| px(self.panel_width(true)) - start).filter(|w| self.home || f32::from(*w + start) + NAME <= side);
        let first = div()
            .flex()
            .flex_none()
            .items_center()
            .when_some(first, |d, width| d.w(width).justify_between().pr(px(8.)))
            .child(menu)
            .when(!self.home, |d| d.child(act(Cmd::LeftPanel, "sidebar-left", true, cx)));
        let left = part("header-left")
            .min_w_0()
            .overflow_hidden()
            .when(!self.home, |d| d.max_w(px(side) - self.header_start()))
            .child(first)
            .when(!self.home, |d| {
                d.child(name)
                    .child(
                        div()
                            .id("save-status")
                            .ml(px(2.))
                            .mr(px(8.))
                            .min_w_0()
                            .flex()
                            .items_center()
                            .text_size(px(11.5))
                            .text_color(if problem { t.danger } else { t.faint })
                            .map(|d| {
                                if words || problem {
                                    d.child(div().truncate().child(status))
                                } else {
                                    d.flex_none().tip(status.clone()).children(self.unsaved().then(|| div().size(px(6.)).rounded_full().bg(t.faint)))
                                }
                            }),
                    )
                    .children(self.project_chip(words, cx))
            })
            .when(self.home, |d| d.child(div().pr(px(8.)).text_size(px(12.5)).font_weight(gpui::FontWeight::MEDIUM).child("vo.uy Design")));
        let site = self.mode == Mode::Site;
        let (look, export) = if site { (Cmd::PreviewSite, Cmd::ExportSite) } else { (Cmd::Preview, Cmd::Export) };
        let ready = !site || (!self.site.busy && self.can(export));
        let changed = self.extra.vision != Vision::Full;
        let right = (!self.home).then(|| {
            part("header-right")
                .flex_none()
                .when(self.extra.live.session.is_some(), |d| {
                    let label = if matches!(self.extra.live.session.as_ref().map(|s| &s.line), Some(Line::Host(_))) { "Sharing" } else { "Joined" };
                    d.child(
                        ui::word("live", label, true, cx)
                            .debug_selector(|| "live".into())
                            .on_click(cx.listener(|this, _, window, cx| this.run(Cmd::Extra(ExtraCmd::Live), window, cx))),
                    )
                })
                .when(changed, |d| {
                    d.child(
                        ui::tool("vision", "eye", true, true, cx)
                            .debug_selector(|| "vision".into())
                            .tip("The colors are changed. Click to see them as they are.")
                            .on_click(cx.listener(|this, _, window, cx| this.run(Cmd::Extra(ExtraCmd::See(Vision::Full)), window, cx))),
                    )
                })
                .child(
                    ui::word("zoom", format!("{}%", (self.view.zoom * 100.).round()), false, cx)
                        .px(px(0.))
                        .w(px(50.))
                        .justify_center()
                        .help("Zoom")
                        .on_click(cx.listener(|this, e, _, cx| this.open_menu(Menu::Zoom, e, cx))),
                )
                .child(act(Cmd::RightPanel, "sidebar-right", true, cx))
                .child(act(look, "play", ready, cx).when(site, |d| d.debug_selector(|| "site-preview".into())))
                .child(
                    ui::button("export", if site && self.site.busy { "Working" } else { "Export" }, true, cx)
                        .debug_selector(|| "export".into())
                        .h(px(28.))
                        .mx(px(4.))
                        .cmd_tip(export)
                        .when(!ready, |d| d.opacity(0.45))
                        .when(ready, |d| d.on_click(cx.listener(move |this, _, window, cx| this.run(export, window, cx)))),
                )
        });
        let search = self.home.then(|| self.home_search(window, cx));
        let controls = (framed || cfg!(windows)).then(|| part("header-window").flex_none().child(self.window_controls(cx)));
        let strip = div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(BAR))
            .pr(px(GAP))
            .pl(self.header_start())
            .flex()
            .items_center()
            .gap(px(GAP))
            .occlude()
            .child(left)
            .child(div().flex_1())
            .children((!self.home).then(|| {
                let middle = div().occlude().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(self.mode_switch(narrow, cx));
                div().absolute().inset_0().flex().items_center().justify_center().child(middle)
            }))
            .children(right)
            .children(controls)
            .children(search.map(|search| div().absolute().inset_0().flex().items_center().justify_center().child(div().occlude().child(search))));
        ui::window_drag(strip).into_any_element()
    }

    /// Says which vo.uy project exports go back to. Without one there is nothing to show.
    fn project_chip(&self, named: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = Theme::get(cx);
        let project = self.project.as_ref()?;
        let from = match &self.task {
            Some(task) => format!("Opened from vo.uy for {task}. Exports go to {}", project.asset_dir().display()),
            None => format!("Exports go to {}", project.asset_dir().display()),
        };
        let from = if named { from } else { format!("{}. {from}", project.name()) };
        Some(
            div()
                .id("project")
                .mr(px(4.))
                .h(px(24.))
                .px(px(8.))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(5.))
                .rounded(px(8.))
                .bg(t.hover)
                .text_size(px(11.5))
                .text_color(t.muted)
                .tip(from)
                .child(ui::icon("folder", 11., t.muted))
                .when(named, |d| d.child(div().max_w(px(140.)).truncate().child(project.name())))
                .into_any_element(),
        )
    }

    pub fn vouy_line(&self) -> String {
        match bridge::vouy_status(self.project.as_ref()) {
            Vouy::Connected { project } => format!("Working with vo.uy on {}.", project.display()),
            Vouy::Installed(_) => "vo.uy is installed. Its design panel can open files here.".into(),
            Vouy::Missing => "vo.uy is not installed. Design works on its own.".into(),
        }
    }

    /// The same buttons above a dialog, at the place they have in the header.
    pub fn controls_above(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let framed = matches!(window.window_decorations(), gpui::Decorations::Client { .. });
        (framed || cfg!(windows))
            .then(|| div().absolute().top_0().right(px(GAP)).h(px(BAR)).flex().items_center().child(self.window_controls(cx)).into_any_element())
    }

    fn window_controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let win = cfg!(windows);
        let button = |icon: &'static str, area: WindowControlArea| {
            let name = match area {
                WindowControlArea::Min => "Minimize",
                WindowControlArea::Max => "Maximize or restore",
                _ => "Close the window",
            };
            let base = div()
                .id(icon)
                .role(Role::Button)
                .aria_label(name)
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .occlude()
                .window_control_area(area)
                .rounded(px(6.));
            let base = if win { base.w(px(38.)).h(px(26.)) } else { base.size(px(24.)) };
            base.hover(move |s| s.bg(if win && icon == "win-close" { gpui::rgb(0xc42b1c).into() } else { t.hover })).child(ui::icon(icon, 10., t.soft))
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(if win { 0. } else { 6. }))
            .child(button("win-min", WindowControlArea::Min).on_click(|_, window, _| window.minimize_window()))
            .child(button("win-max", WindowControlArea::Max).on_click(|_, window, _| window.zoom_window()))
            .child(button("win-close", WindowControlArea::Close).on_click(cx.listener(|this, _, window, cx| this.run(Cmd::Close, window, cx))))
            .into_any_element()
    }
}

fn act(cmd: Cmd, icon: &'static str, on: bool, cx: &mut Context<Workspace>) -> gpui::Stateful<gpui::Div> {
    ui::tool(SharedString::from(format!("head-{icon}")), icon, false, on, cx)
        .cmd_tip(cmd)
        .when(on, |d| d.on_click(cx.listener(move |this, _, window, cx| this.run(cmd, window, cx))))
}
