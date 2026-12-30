//! Menus: the application menu, the page and canvas menus, and the small choice lists of the inspector.

use gpui::{Anchor, AnyElement, App, ClickEvent, Context, FocusHandle, Focusable, KeyDownEvent, SharedString, Window, div, point, prelude::*, px, size};
use vouy_design_core::doc::{BooleanOp, NodeId, NodeKind, Vec2};
use vouy_design_core::ops::{Axis, ZMove};
use vouy_design_core::prefs::ThemeChoice;

use crate::canvas::fine::FineCmd;
use crate::commands::Cmd;
use crate::extra::ExtraCmd;
use crate::extra::compare::CompareCmd;
use crate::extra::recreate::Source;
use crate::extra::vision::Vision;
use crate::overlays::var_menus::VarMenu;
use crate::panels::left::LeftTab;
use crate::panels::right::bind::Slot;
use crate::panels::right::{Choice, Key};
use crate::shell::BAR;
use crate::shell::dock::GROUPS;
use crate::theme::Theme;
use crate::ui::{self, Place, Tips};
use crate::workspace::Workspace;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Menu {
    App,
    /// What counts for every design, on the start screen.
    Settings,
    /// The rarer ways to export.
    Others,
    Zoom,
    /// The tools of one group of the dock.
    Tools(usize),
    Page(NodeId),
    /// Right click on the canvas, with the page point under the pointer.
    Canvas(Vec2),
    /// The rarer commands of the menu above.
    More,
    /// How people with other eyes see the canvas.
    See,
    /// The layers under a page point.
    Under(Vec2),
    /// A file on the start screen, by its place in the list.
    Recent(usize),
    Choose(Choice),
    /// A component in the assets panel.
    Asset(NodeId),
    /// The library named in `Shelf::menu_of`.
    Library,
    /// The variables a field can follow.
    Bind(Slot),
    /// The modes of a collection, by its place in the list.
    Mode(u16),
    Vars(VarMenu),
    Same,
    /// Where to go while presenting.
    Show,
    /// One effect of the selection, by its place in the list.
    Effect(usize),
    /// The AI bar: designs, models, chats, and an agent at work.
    Designs,
    Models,
    Chats,
    Hand(u64, u8),
}

pub enum Row {
    Do(Cmd, bool),
    Line,
}

/// Moves the keyboard to the next control inside `around`. Past the last or the first one it goes on at the other end.
fn go_round(around: &FocusHandle, forward: bool, window: &mut Window, cx: &mut App) {
    if forward {
        window.focus_next(cx);
    } else {
        window.focus_prev(cx);
    }
    if around.contains_focused(window, cx) && !around.is_focused(window) {
        return;
    }
    window.focus(around, cx);
    window.focus_next(cx);
    while !forward && around.contains_focused(window, cx) {
        let row = window.focused(cx);
        window.focus_next(cx);
        if window.focused(cx) == row {
            break;
        }
        if !around.contains_focused(window, cx)
            && let Some(row) = row
        {
            window.focus(&row, cx);
            break;
        }
    }
}

impl Workspace {
    pub fn open_menu(&mut self, menu: Menu, e: &ClickEvent, cx: &mut Context<Self>) {
        let shut = self.shut_menu.take() == Some(menu) || self.menu.is_some_and(|(open, _)| open == menu);
        self.naming_style = None;
        let control = ui::clicked(e);
        let at = match (menu, control) {
            (Menu::Zoom, Some(button)) => button.center(),
            _ => e.position(),
        };
        self.menu = (!shut).then_some((menu, at));
        self.menu_under = self.menu.zip(control);
        cx.notify();
    }

    pub fn menu_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (menu, at) = self.menu?;
        let (body, width) = match menu {
            Menu::App => (self.app_menu(cx), 260.),
            Menu::Settings => (self.settings_menu(cx), 224.),
            Menu::Others => (
                self.rows(
                    [Cmd::ExportAll, Cmd::ExportWeb, Cmd::ExportSite, Cmd::ExportGif, Cmd::Motion(crate::motion::MotionCmd::Video)]
                        .map(|cmd| Row::Do(cmd, self.can(cmd)))
                        .into(),
                    cx,
                ),
                260.,
            ),
            Menu::Zoom => (self.zoom_menu(cx), 270.),
            Menu::Tools(group) => (self.tool_menu(group, cx), 190.),
            Menu::Page(page) => (self.page_menu(page, cx), 180.),
            Menu::Canvas(p) => (self.canvas_menu(p, cx), 240.),
            Menu::More => (self.more_menu(cx), 240.),
            Menu::See => (
                self.rows(
                    [Vision::Full, Vision::NoRed, Vision::NoGreen, Vision::NoBlue, Vision::Gray].map(|v| Row::Do(Cmd::Extra(ExtraCmd::See(v)), true)).into(),
                    cx,
                ),
                220.,
            ),
            Menu::Recent(i) => (self.recent_menu(i, cx), 200.),
            Menu::Under(p) => (self.under_menu(p, cx), 220.),
            Menu::Asset(id) => (self.asset_menu(id, cx), 250.),
            Menu::Library => (self.library_menu(cx), 210.),
            Menu::Bind(_) => (self.bind_menu(window, cx), 250.),
            Menu::Mode(at) => (self.mode_menu(at, cx), 200.),
            Menu::Vars(menu) => (self.var_menu(menu, window, cx), 230.),
            Menu::Same => (self.same_menu(cx), 280.),
            Menu::Effect(i) => (self.effect_menu(i, cx), 160.),
            Menu::Choose(choice) => (self.choice_menu(choice, window, cx), choice.width()),
            Menu::Show => (self.show_menu(cx), 240.),
            Menu::Designs => (self.designs_menu(cx), 268.),
            Menu::Models => (self.models_menu(window, cx), 300.),
            Menu::Chats => (self.chats_menu(cx), 300.),
            Menu::Hand(run, member) => (self.hand_menu(run, member.into(), cx), 180.),
        };
        // The menus of the header hang under it, wherever their button was hit.
        let at = match menu {
            Menu::App | Menu::Others => point(self.header_start(), px(BAR)),
            Menu::Zoom | Menu::See => point(at.x - px(100.), px(BAR)),
            Menu::Show => point(at.x - px(60.), self.area.size.height - px(crate::shell::DOCK + 2. * ui::GAP)),
            _ => at,
        };
        let anchor = match menu {
            Menu::Tools(_) if self.ai.open => Anchor::TopLeft,
            Menu::Designs if self.home => Anchor::TopLeft,
            Menu::Models if self.home => Anchor::TopRight,
            Menu::Tools(_) | Menu::Show | Menu::Designs => Anchor::BottomLeft,
            Menu::Models => Anchor::BottomRight,
            _ => Anchor::TopLeft,
        };
        // Every other list hangs under its button, and one of values is as wide as its field.
        let hangs =
            !matches!(menu, Menu::App | Menu::Others | Menu::Zoom | Menu::See | Menu::Tools(_) | Menu::Show | Menu::Designs | Menu::Models | Menu::Hand(..));
        let control = self.menu_under.filter(|(of, _)| hangs && Some(*of) == self.menu).map(|(_, control)| control);
        let high = self.area.size.height;
        let (place, width, room) = match control {
            Some(b) => (
                Place::Under(b.dilate(px(1.))),
                if let Menu::Choose(_) = menu { width.max(b.size.width.into()) } else { width },
                b.top().max(high - b.bottom()),
            ),
            None => (
                Place::At(at, anchor),
                width,
                match menu {
                    Menu::App | Menu::Others => high - at.y,
                    Menu::Designs | Menu::Models if self.home => high - at.y,
                    Menu::Designs | Menu::Models => at.y,
                    _ => high,
                },
            ),
        };
        let close = |this: &mut Self, _: &mut Context<Self>| this.shut_menu = this.menu.take().map(|(menu, _)| menu);
        if self.scrolls.menu.0 != Some(menu) {
            self.scrolls.menu = (Some(menu), Default::default());
        }
        let scroll = self.scrolls.menu.1.clone();
        Some(ui::popover("menu", place, size(px(width), room), body, Some(&self.over.clone()), &scroll, close, Self::menu_key, cx))
    }

    /// Keeps the keyboard in the dialog, the search or the menu that is open. A field keeps what it has.
    pub fn focus_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.is_none() {
            self.scrolls.menu.0 = None;
        }
        if self.menu.is_none() && self.picker.is_none() {
            ui::popover_gone(window);
            if !self.over.contains_focused(window, cx) {
                self.back = None;
            }
        }
        let on_field = |key: &Key| self.fields.get(key).is_some_and(|(field, _)| field.focus_handle(cx).is_focused(window));
        if self.dialog.is_some() {
            if !self.sheet.contains_focused(window, cx)
                && ![Key::Path, Key::VersionName, Key::LiveCode, Key::RenameFind, Key::RenameTo, Key::RenameStart].iter().any(on_field)
            {
                window.focus(&self.sheet, cx);
            }
            return;
        }
        if self.finder.is_some() {
            if let Some((field, _)) = self.fields.get(&Key::Palette).filter(|_| !on_field(&Key::Palette)) {
                window.focus(&field.focus_handle(cx), cx);
            }
            return;
        }
        let open = (self.menu.map(|(menu, _)| menu), self.picker.is_some());
        // A list of variables belongs to the field that asked for it, where typing goes on.
        let fresh = std::mem::replace(&mut self.opened, open) != open && !matches!(open.0, Some(Menu::Bind(_) | Menu::Vars(super::var_menus::VarMenu::Follow)));
        if open == (None, false) || self.over.contains_focused(window, cx) || (!fresh && self.fields.keys().any(on_field)) {
            return;
        }
        // Back in a field, the next key would change it. The canvas is the better place then.
        self.back = if on_field(&Key::AiText) {
            window.focused(cx)
        } else if self.fields.keys().any(on_field) {
            None
        } else {
            window.focused(cx).filter(|f| *f != self.focus)
        };
        window.focus(&self.over, cx);
    }

    /// Escape and Enter answer a dialog. Tab stays inside it.
    pub fn sheet_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match e.keystroke.key.as_str() {
            "escape" => self.run(Cmd::Escape, window, cx),
            "enter" if self.sheet.is_focused(window) => self.run(Cmd::Enter, window, cx),
            "tab" => go_round(&self.sheet.clone(), !e.keystroke.modifiers.shift, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Tab goes through the controls of the window. Escape gives the keyboard back to the canvas.
    pub fn root_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &e.keystroke.modifiers;
        if self.preview || self.dialog.is_some() || self.proto.listening.is_some() || keys.control || keys.alt || keys.platform {
            return;
        }
        match e.keystroke.key.as_str() {
            "tab" if keys.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            "escape" if self.menu.is_some() || self.picker.is_some() => self.run(Cmd::Escape, window, cx),
            "escape" => window.focus(&self.focus, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Arrows and Tab go through the rows. Enter and Space press the row that has the focus.
    pub fn menu_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let tab = e.keystroke.key == "tab";
        let forward = match e.keystroke.key.as_str() {
            "down" => true,
            "up" => false,
            "tab" => !e.keystroke.modifiers.shift,
            "escape" => {
                cx.stop_propagation();
                return self.run(Cmd::Escape, window, cx);
            }
            _ => return,
        };
        // A field in the menu has its own use for the arrows.
        if !tab && self.fields.values().any(|(field, _)| field.focus_handle(cx).is_focused(window)) {
            return;
        }
        cx.stop_propagation();
        go_round(&self.over.clone(), forward, window, cx);
    }

    pub fn rows(&self, rows: Vec<Row>, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let rows = rows.into_iter().map(|row| match row {
            Row::Line => div().h(px(1.)).mx(px(9.)).my(px(4.)).bg(t.hover).into_any_element(),
            Row::Do(cmd, enabled) => {
                let on = self.is_on(cmd);
                let label = match cmd {
                    Cmd::LeftPanel => "Left panel",
                    Cmd::RightPanel => "Right panel",
                    _ => cmd.label(),
                };
                ui::menu_row(SharedString::from(format!("row-{cmd:?}")), label, cmd.hint(), on, enabled, cx)
                    .debug_selector(move || format!("row-{cmd:?}"))
                    .when(enabled, |d| d.on_click(cx.listener(move |this, _, window, cx| this.run(cmd, window, cx))))
                    .into_any_element()
            }
        });
        div().flex().flex_col().children(rows.collect::<Vec<_>>()).into_any_element()
    }

    pub fn theme_choice(&self, cx: &mut Context<Self>) -> AnyElement {
        let themes = [(ThemeChoice::System, "System"), (ThemeChoice::Light, "Light"), (ThemeChoice::Dark, "Dark")].map(|(choice, name)| {
            let on = self.prefs.theme == choice;
            ui::segment(name, on, cx)
                .text_size(px(12.5))
                .aria_label(name)
                .child(name)
                .on_click(cx.listener(move |this, _, window, cx| this.run(Cmd::Theme(choice), window, cx)))
        });
        div().p(px(5.)).flex().child(ui::segments(cx).children(themes)).into_any_element()
    }

    fn app_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let recent = self.prefs.recent_existing();
        let recents = recent.into_iter().take(3).enumerate().map(|(i, path)| {
            let name = path.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let full = path.display().to_string();
            ui::menu_row(("recent", i), name, None, false, true, cx).help(full).on_click(cx.listener(move |this, _, window, cx| {
                this.menu = None;
                this.open_path(path.clone(), window, cx);
            }))
        });
        let recents: Vec<_> = recents.collect();
        let others = ui::menu_row("other-exports", "Other exports", None, false, true, cx)
            .debug_selector(|| "other-exports".into())
            .child(ui::icon("chevron-right", 9., Theme::get(cx).faint))
            .on_click(cx.listener(|this, _, _, cx| {
                this.menu = this.menu.map(|(_, at)| (Menu::Others, at));
                cx.notify();
            }));
        use Row::*;
        div()
            .flex()
            .flex_col()
            .child(self.rows(
                vec![
                    Do(Cmd::New, true),
                    Do(Cmd::Open, true),
                    Do(Cmd::Save, self.can(Cmd::Save)),
                    Do(Cmd::SaveAs, self.can(Cmd::SaveAs)),
                    Do(Cmd::Recover, true),
                    Do(Cmd::Extra(ExtraCmd::Versions), true),
                    Do(Cmd::Extra(ExtraCmd::Live), true),
                    Do(Cmd::Extra(ExtraCmd::Plugins), true),
                    Do(Cmd::Extra(ExtraCmd::Compare(CompareCmd::File)), true),
                    Do(Cmd::Extra(ExtraCmd::Compare(CompareCmd::Merge)), true),
                    Line,
                    Do(Cmd::Import, self.can(Cmd::Import)),
                    Do(Cmd::Extra(ExtraCmd::Recreate(Source::File)), true),
                    Do(Cmd::ImportFolder, true),
                    Do(Cmd::Export, self.can(Cmd::Export)),
                ],
                cx,
            ))
            .child(others)
            .child(self.rows(vec![Line, Do(Cmd::Palette, true), Do(Cmd::Tab(LeftTab::Review), true), Line], cx))
            .child(ui::menu_title("Theme", cx))
            .child(self.theme_choice(cx))
            .when(!recents.is_empty(), |d| d.child(ui::menu_title("Recent", cx)).children(recents))
            .child(self.rows(vec![Line, Do(Cmd::Shortcuts, true), Do(Cmd::About, true), Do(Cmd::Quit, true)], cx))
            .into_any_element()
    }

    fn zoom_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let some = !self.ed.selection().is_empty();
        use Row::*;
        let see = ui::menu_row("see-colors", "Colors as others see them", None, self.extra.vision != Vision::Full, true, cx)
            .debug_selector(|| "see-colors".into())
            .child(ui::icon("chevron-right", 9., Theme::get(cx).faint))
            .on_click(cx.listener(|this, _, _, cx| {
                this.menu = this.menu.map(|(_, at)| (Menu::See, at));
                cx.notify();
            }));
        let top = vec![
            Do(Cmd::ZoomIn, true),
            Do(Cmd::ZoomOut, true),
            Do(Cmd::ZoomActual, true),
            Do(Cmd::ZoomFit, true),
            Do(Cmd::ZoomSelection, some),
            Line,
            Do(Cmd::Fine(FineCmd::Rulers), true),
            Do(Cmd::Fine(FineCmd::Guides), true),
            Do(Cmd::Fine(FineCmd::Grids), true),
            Do(Cmd::PixelGrid, true),
            Do(Cmd::Snap, true),
        ];
        let end = vec![Line, Do(Cmd::SelectionBar, true), Do(Cmd::LeftPanel, true), Do(Cmd::RightPanel, true)];
        div().flex().flex_col().child(self.rows(top, cx)).child(see).child(self.rows(end, cx)).into_any_element()
    }

    fn page_menu(&self, page: NodeId, cx: &mut Context<Self>) -> AnyElement {
        let at = self.ed.doc.pages.iter().position(|p| *p == page).unwrap_or(0);
        let count = self.ed.doc.pages.len();
        let item = |id: &'static str, label: &'static str, enabled: bool| ui::menu_row(id, label, None, false, enabled, cx);
        div()
            .flex()
            .flex_col()
            .child(item("page-rename", "Rename", true).on_click(cx.listener(move |this, _, window, cx| {
                this.menu = None;
                this.start_rename(page, window, cx);
            })))
            .child(item("page-copy", "Duplicate", true).on_click(cx.listener(move |this, _, _, cx| {
                this.menu = None;
                this.settle(cx);
                this.views.insert(this.ed.page(), this.view);
                let made = this.ed.duplicate_page(page);
                this.check(made, cx);
                this.page_changed();
            })))
            .child(item("page-up", "Move up", at > 0).when(at > 0, |d| d.on_click(cx.listener(move |this, _, _, cx| this.move_page(page, at - 1, cx)))))
            .child(
                item("page-down", "Move down", at + 1 < count)
                    .when(at + 1 < count, |d| d.on_click(cx.listener(move |this, _, _, cx| this.move_page(page, at + 1, cx)))),
            )
            .child(item("page-delete", "Delete", count > 1).when(count > 1, |d| {
                d.on_click(cx.listener(move |this, _, _, cx| {
                    this.menu = None;
                    this.settle(cx);
                    let done = this.ed.remove_page(page);
                    this.check(done, cx);
                    this.page_changed();
                }))
            }))
            .into_any_element()
    }

    fn move_page(&mut self, page: NodeId, index: usize, cx: &mut Context<Self>) {
        self.menu = None;
        self.settle(cx);
        let done = self.ed.move_page(page, index);
        self.check(done, cx);
    }

    fn tool_menu(&self, group: usize, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let rows = GROUPS.get(group).into_iter().flat_map(|g| g.iter()).map(|(tool, icon)| {
            let cmd = Cmd::Pick(*tool);
            ui::reachable(ui::list_row(*icon, self.is_on(cmd), cx), cx)
                .pr(px(9.))
                .text_size(px(12.5))
                .child(ui::icon(icon, 15., t.soft))
                .child(div().flex_1().child(cmd.label()))
                .children(cmd.hint().map(|key| div().text_size(px(11.5)).text_color(t.faint).child(key)))
                .on_click(cx.listener(move |this, _, window, cx| this.run(cmd, window, cx)))
        });
        div().flex().flex_col().children(rows.collect::<Vec<_>>()).into_any_element()
    }

    fn canvas_menu(&mut self, p: Vec2, cx: &mut Context<Self>) -> AnyElement {
        use Row::*;
        let stacked = self.layers_under(p).len() > 1;
        let ids = self.ed.editable_selection();
        let any = !self.ed.selection().is_empty();
        let node = |id: &NodeId| self.ed.doc.get(*id);
        let mut rows = Vec::new();
        if any {
            rows.extend([Do(Cmd::Cut, !ids.is_empty()), Do(Cmd::Copy, true)]);
        }
        let paste = ui::menu_row("paste-here", "Paste here", None, false, true, cx).on_click(cx.listener(move |this, _, _, cx| {
            this.menu = None;
            this.paste(Some(p), cx);
        }));
        let under = stacked.then(|| {
            ui::menu_row("select-layer", "Select layer", None, false, true, cx)
                .debug_selector(|| "select-layer".into())
                .child(ui::icon("chevron-right", 9., Theme::get(cx).faint))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some((menu, _)) = &mut this.menu {
                        *menu = Menu::Under(p);
                    }
                    cx.notify();
                }))
        });
        let note = ui::menu_row("comment-here", "Comment here", None, false, true, cx).debug_selector(|| "comment-here".into()).on_click(cx.listener(
            move |this, _, _, cx| {
                this.menu = None;
                this.start_comment(p, cx);
            },
        ));
        let same = any.then(|| {
            ui::menu_row("select-same", "Select same", None, false, true, cx)
                .debug_selector(|| "select-same".into())
                .child(ui::icon("chevron-right", 9., Theme::get(cx).faint))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.menu = this.menu.map(|(_, at)| (Menu::Same, at));
                    cx.notify();
                }))
        });
        let mut rest = Vec::new();
        let on = !ids.is_empty();
        if any {
            let holds = ids.iter().filter_map(node).any(|n| matches!(n.kind, NodeKind::Group | NodeKind::Frame(_) | NodeKind::BooleanOp(_)));
            let instance = ids.iter().filter_map(node).any(|n| matches!(n.kind, NodeKind::Instance { .. }));
            let component = matches!(ids.as_slice(), [id] if node(id).is_some_and(|n| matches!(n.kind, NodeKind::Component(_) | NodeKind::ComponentSet(_))));
            rest.extend([Do(Cmd::Duplicate, on), Do(Cmd::Delete, on), Do(Cmd::Rename, true), Line]);
            rest.extend([ZMove::Front, ZMove::Back].map(|to| Do(Cmd::Order(to), on)));
            rest.extend([Do(Cmd::Show, true), Do(Cmd::Lock, true), Line, Do(Cmd::Group, on), Do(Cmd::Frame, on)]);
            if holds {
                rest.push(Do(Cmd::Ungroup, true));
            }
            rest.push(Do(Cmd::AutoLayout, on));
            rest.extend(
                [ExtraCmd::Repeat, ExtraCmd::FillData, ExtraCmd::Join, ExtraCmd::Section, ExtraCmd::Recreate(Source::Layer)]
                    .into_iter()
                    .filter(|c| self.can_extra(*c, &ids))
                    .map(|c| Do(Cmd::Extra(c), true)),
            );
            if component {
                rest.extend([Line, Do(Cmd::Instance, true), Do(Cmd::AddVariant, on)]);
            } else if self.can(Cmd::CombineVariants) {
                rest.push(Do(Cmd::CombineVariants, true));
            } else if instance {
                rest.extend([Line, Do(Cmd::MainComponent, self.can(Cmd::MainComponent)), Do(Cmd::PushChanges, self.can(Cmd::PushChanges))]);
                rest.extend([Do(Cmd::ResetInstance, true), Do(Cmd::Detach, true)]);
            } else {
                rest.push(Do(Cmd::Component, on));
            }
            if ids.len() > 1 {
                rest.push(Line);
                rest.extend([BooleanOp::Union, BooleanOp::Subtract, BooleanOp::Intersect, BooleanOp::Exclude].map(|op| Do(Cmd::Boolean(op), true)));
            }
            rest.extend([Line, Do(Cmd::Export, true)]);
        } else {
            rest.extend([Do(Cmd::SelectAll, true), Do(Cmd::ZoomFit, true), Do(Cmd::Import, true)]);
            rest.push(Do(Cmd::Extra(ExtraCmd::Recreate(Source::Clipboard)), true));
        }
        let more = any.then(|| {
            ui::menu_row("more-commands", "More", None, false, true, cx)
                .debug_selector(|| "more-commands".into())
                .child(ui::icon("chevron-right", 9., Theme::get(cx).faint))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.menu = this.menu.map(|(_, at)| (Menu::More, at));
                    cx.notify();
                }))
        });
        div()
            .flex()
            .flex_col()
            .children(under)
            .children(same)
            .child(self.rows(rows, cx))
            .child(paste)
            .child(note)
            .child(self.rows(rest, cx))
            .children(more)
            .into_any_element()
    }

    /// What is needed less often. What the selection cannot do is left out.
    fn more_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        use Row::*;
        let ids = self.ed.editable_selection();
        let on = !ids.is_empty();
        let fine = |list: &[FineCmd]| list.iter().filter(|cmd| self.can_fine(**cmd, &ids)).map(|cmd| Do(Cmd::Fine(*cmd), true)).collect::<Vec<_>>();
        let mut rows = fine(&[FineCmd::PasteOver, FineCmd::PasteReplace, FineCmd::CopyLook, FineCmd::PasteLook]);
        rows.push(Line);
        rows.extend([Cmd::MakeGlass, Cmd::MergeGlass, Cmd::Crop, Cmd::Mask, Cmd::Unmask].into_iter().filter(|cmd| self.can(*cmd)).map(|cmd| Do(cmd, true)));
        rows.push(Line);
        rows.extend(fine(&[FineCmd::EditPoints, FineCmd::OutlineText]));
        rows.extend([Do(Cmd::Flatten, on), Do(Cmd::Outline, on), Line]);
        rows.extend(fine(&[FineCmd::Tidy, FineCmd::Swap, FineCmd::Round]));
        rows.extend([ZMove::Forward, ZMove::Backward].map(|to| Do(Cmd::Order(to), on)));
        rows.extend([Do(Cmd::Flip(Axis::Horizontal), on), Do(Cmd::Flip(Axis::Vertical), on)]);
        self.rows(rows, cx)
    }
}
