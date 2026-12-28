//! The menus of the variables table, and the list to choose a variable from.

use gpui::{AnyElement, ClickEvent, Context, Window, div, prelude::*, px};
use vouy_design_core::doc::{Paint, Variable, VariableKind, VariableValue};
use vouy_design_core::ops::{chosen_scopes, offered_everywhere, scopes_of};

use crate::commands::Cmd;
use crate::extra::ExtraCmd;
use crate::overlays::menus::Menu;
use crate::overlays::picker::swatch;
use crate::panels::left::variables::{Naming, folder_of, kind_icon, leaf, value_text};
use crate::panels::right::Key;
use crate::theme::Theme;
use crate::ui;
use crate::workspace::Workspace;

/// Rows of the list of variables. More are found by typing.
const MOST: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VarMenu {
    Collections,
    Mode,
    Add,
    Row,
    Folder,
    /// Where the chosen variables are offered.
    Scopes,
    /// Another variable for the open value to follow.
    Follow,
}

fn scope_label(scope: &str) -> &'static str {
    match scope {
        "FRAME_FILL" => "Fill of frames",
        "SHAPE_FILL" => "Fill of shapes",
        "TEXT_FILL" => "Color of text",
        "STROKE_COLOR" => "Strokes",
        "WIDTH_HEIGHT" => "Width and height",
        "CORNER_RADIUS" => "Corner radius",
        "GAP" => "Gap and padding",
        "OPACITY" => "Opacity",
        "STROKE_FLOAT" => "Stroke width",
        "FONT_SIZE" => "Text size",
        "FONT_WEIGHT" => "Text weight",
        "LINE_HEIGHT" => "Line height",
        _ => "Letter spacing",
    }
}

impl Workspace {
    pub fn var_menu(&mut self, menu: VarMenu, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match menu {
            VarMenu::Collections => self.collections_menu(cx),
            VarMenu::Mode => self.column_menu(cx),
            VarMenu::Add => self.add_menu(cx),
            VarMenu::Row => self.row_menu(cx),
            VarMenu::Folder => self.folder_menu(cx),
            VarMenu::Scopes => self.scopes_menu(cx),
            VarMenu::Follow => self.follow_menu(window, cx),
        }
    }

    fn act(
        id: &'static str,
        label: impl Into<gpui::SharedString>,
        hint: Option<&str>,
        on: bool,
        cx: &mut Context<Self>,
        act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        ui::menu_row(id, label, hint.map(String::from), false, on, cx)
            .debug_selector(|| id.into())
            .when(on, |d| {
                d.on_click(cx.listener(move |this, _, window, cx| {
                    this.menu = None;
                    act(this, window, cx);
                    cx.notify();
                }))
            })
            .into_any_element()
    }

    fn gap(cx: &gpui::App) -> AnyElement {
        div().h(px(1.)).flex_none().mx(px(9.)).my(px(4.)).bg(Theme::get(cx).hover).into_any_element()
    }

    fn collections_menu(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(open) = self.open_collection().map(|c| c.id.clone()) else { return div().into_any_element() };
        let all: Vec<_> = self.ed.variable_collections().iter().map(|c| (c.id.clone(), c.name.clone(), c.variables.len())).collect();
        let rows = all.into_iter().enumerate().map(|(i, (id, name, count))| {
            ui::menu_row(("collection", i), name, Some(count.to_string()), id == open, true, cx).debug_selector(|| format!("collection-{i}")).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.menu = None;
                    this.show_collection(id.clone(), cx);
                }),
            )
        });
        let rows: Vec<_> = rows.collect();
        let (name, copy, gone) = (open.clone(), open.clone(), open);
        div()
            .flex()
            .flex_col()
            .children(rows)
            .child(Self::gap(cx))
            .child(Self::act("collection-new", "New collection", None, true, cx, |this, window, cx| this.add_collection(window, cx)))
            .child(Self::act("collection-rename", "Rename", None, true, cx, move |this, window, cx| {
                this.name_in_table(Naming::Collection(name.clone()), window, cx)
            }))
            .child(Self::act("collection-copy", "Duplicate", None, true, cx, move |this, _, cx| {
                this.settle(cx);
                let made = this.ed.duplicate_variable_collection(&copy);
                if let Some(id) = this.check(made, cx) {
                    this.show_collection(id, cx);
                }
            }))
            .child(Self::act("tokens-in", "Import tokens", None, true, cx, |this, window, cx| this.run(Cmd::Extra(ExtraCmd::TokensIn), window, cx)))
            .child(Self::act("tokens-out", "Export tokens", None, true, cx, |this, window, cx| this.run(Cmd::Extra(ExtraCmd::TokensOut), window, cx)))
            .child(Self::act("collection-delete", "Delete collection", None, true, cx, move |this, _, cx| {
                this.settle(cx);
                let done = this.ed.delete_variable_collection(&gone);
                this.check(done, cx);
            }))
            .into_any_element()
    }

    fn column_menu(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let found = self.open_collection().zip(self.vars.mode.clone());
        let Some((coll, mode)) = found.and_then(|(c, m)| Some((c.clone(), c.modes.iter().position(|x| x.id == m)?))) else {
            return div().into_any_element();
        };
        let (id, count) = (coll.modes[mode].id.clone(), coll.modes.len());
        let main = coll.default_mode == id;
        type Step = fn(&mut vouy_design_core::Editor, &str, &str, usize) -> vouy_design_core::EditResult;
        let step = |name: &'static str, label: &'static str, on: bool, at: usize, f: Step, cx: &mut Context<Self>| {
            let (coll, id) = (coll.id.clone(), id.clone());
            Self::act(name, label, None, on, cx, move |this, _, cx| {
                this.settle(cx);
                let done = f(&mut this.ed, &coll, &id, at);
                this.check(done, cx);
            })
        };
        let name = id.clone();
        div()
            .flex()
            .flex_col()
            .child(Self::act("mode-rename", "Rename", None, true, cx, move |this, window, cx| this.name_in_table(Naming::Mode(name.clone()), window, cx)))
            .child(step("mode-copy", "Duplicate", true, 0, |ed, c, m, _| ed.duplicate_variable_mode(c, m).map(|_| ()), cx))
            .child(step("mode-default", "Make it the default", !main, 0, |ed, c, m, _| ed.set_default_variable_mode(c, m), cx))
            .child(step("mode-left", "Move left", mode > 0, mode.saturating_sub(1), |ed, c, m, at| ed.move_variable_mode(c, m, at), cx))
            .child(step("mode-right", "Move right", mode + 1 < count, mode + 1, |ed, c, m, at| ed.move_variable_mode(c, m, at), cx))
            .child(step("mode-delete", "Delete", count > 1, 0, |ed, c, m, _| ed.delete_variable_mode(c, m), cx))
            .into_any_element()
    }

    fn add_menu(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let kinds = [
            (VariableKind::Color, "Color", "add-color"),
            (VariableKind::Number, "Number", "add-number"),
            (VariableKind::String, "Text", "add-text"),
            (VariableKind::Boolean, "Switch, on or off", "add-switch"),
        ];
        let t = Theme::get(cx);
        let rows = kinds.map(|(kind, label, id)| {
            ui::reachable(ui::list_row(id, false, cx), cx)
                .debug_selector(|| id.into())
                .text_size(px(12.5))
                .child(ui::icon(kind_icon(kind), 14., t.muted))
                .child(label)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.menu = None;
                    this.add_variable(kind, window, cx);
                }))
        });
        div().flex().flex_col().children(rows).into_any_element()
    }

    fn row_menu(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let picked = self.vars.picked.clone();
        let users: Vec<_> = {
            let mut all: Vec<_> = picked.iter().flat_map(|id| self.ed.variable_users(id)).collect();
            all.sort_unstable();
            all.dedup();
            all.retain(|id| self.ed.doc.page_of(*id) == Some(self.ed.page()) && *id != self.ed.page());
            all
        };
        let label = match users.len() {
            0 => "No layer on this page uses it".to_string(),
            1 => "Select the layer that uses it".to_string(),
            n => format!("Select the {n} layers that use it"),
        };
        let one = picked.len() == 1;
        let alt = if cfg!(target_os = "macos") { "⌥" } else { "Alt+" };
        let copy = if cfg!(target_os = "macos") { "⌘D" } else { "Ctrl+D" };
        let name = picked.first().cloned().unwrap_or_default();
        let scopes = self.scoped_kind().map(|_| {
            ui::menu_row("var-scopes", "Where it is offered", None, false, true, cx)
                .debug_selector(|| "var-scopes".into())
                .child(ui::icon("chevron-right", 12., Theme::get(cx).faint))
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some((menu, _)) = &mut this.menu {
                        *menu = Menu::Vars(VarMenu::Scopes);
                    }
                    cx.notify();
                }))
        });
        div()
            .flex()
            .flex_col()
            .child(Self::act("var-rename", "Rename", Some("F2"), one, cx, move |this, window, cx| {
                this.name_in_table(Naming::Variable(name.clone()), window, cx)
            }))
            .child(Self::act("var-copy", "Duplicate", Some(copy), true, cx, |this, _, cx| this.duplicate_picked(cx)))
            .child(Self::act("var-folder", "Put in a new folder", None, true, cx, |this, window, cx| this.picked_to_folder(window, cx)))
            .child(Self::act("var-up", "Move up", Some(&format!("{alt}↑")), true, cx, |this, _, cx| this.shift_picked(true, cx)))
            .child(Self::act("var-down", "Move down", Some(&format!("{alt}↓")), true, cx, |this, _, cx| this.shift_picked(false, cx)))
            .child(Self::gap(cx))
            .children(scopes)
            .child(Self::act("var-users", label, None, !users.is_empty(), cx, move |this, _, cx| {
                this.settle(cx);
                this.ed.select(users.clone());
            }))
            .child(Self::gap(cx))
            .child(Self::act("var-delete", "Delete", Some("Del"), true, cx, |this, _, cx| this.delete_picked(cx)))
            .into_any_element()
    }

    /// The kind of the chosen variables, when they are of one kind that has scopes.
    fn scoped_kind(&self) -> Option<VariableKind> {
        let mut kinds = self.vars.picked.iter().filter_map(|id| Some(self.ed.doc.variables.get(id)?.kind));
        let kind = kinds.next()?;
        (kinds.all(|k| k == kind) && !scopes_of(kind).is_empty()).then_some(kind)
    }

    /// Stays open, because several places can be chosen.
    fn scopes_menu(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(kind) = self.scoped_kind() else { return div().into_any_element() };
        let sets: Vec<_> = self.vars.picked.iter().filter_map(|id| self.ed.doc.variables.get(id)).map(chosen_scopes).collect();
        // With several variables, a place is on when it is on for all of them.
        let on: Vec<&'static str> = scopes_of(kind).iter().copied().filter(|s| sets.iter().all(|set| set.contains(s))).collect();
        let everywhere = self.vars.picked.iter().filter_map(|id| self.ed.doc.variables.get(id)).all(offered_everywhere);
        let all = ui::menu_row("scope-all", "Everywhere", None, everywhere, true, cx)
            .debug_selector(|| "scope-all".into())
            .on_click(cx.listener(|this, _, _, cx| this.set_scopes(&[], cx)));
        let rows = scopes_of(kind).iter().copied().map(|scope| {
            let mut to = on.clone();
            if on.contains(&scope) {
                to.retain(|s| *s != scope)
            } else {
                to.push(scope)
            }
            ui::menu_row(scope, scope_label(scope), None, on.contains(&scope), true, cx)
                .debug_selector(move || format!("scope-{scope}"))
                .on_click(cx.listener(move |this, _, _, cx| this.set_scopes(&to, cx)))
        });
        let rows: Vec<_> = rows.collect();
        div().flex().flex_col().child(all).child(Self::gap(cx)).children(rows).into_any_element()
    }

    fn set_scopes(&mut self, scopes: &[&str], cx: &mut Context<Self>) {
        self.settle(cx);
        let done = self.ed.scope_variables(&self.vars.picked.clone(), scopes);
        self.check(done, cx);
        cx.notify();
    }

    fn folder_menu(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(folder) = self.vars.folder.clone() else { return div().into_any_element() };
        let gone = folder.clone();
        div()
            .flex()
            .flex_col()
            .child(Self::act("folder-rename", "Rename", None, true, cx, move |this, window, cx| this.name_in_table(Naming::Folder(folder.clone()), window, cx)))
            .child(Self::act("folder-delete", "Delete with its variables", None, true, cx, move |this, _, cx| {
                this.settle(cx);
                let Some(coll) = this.open_collection().map(|c| c.id.clone()) else { return };
                let done = this.ed.delete_variable_folder(&coll, &gone);
                this.check(done, cx);
            }))
            .into_any_element()
    }

    pub fn open_follow(&mut self, cell: (String, String), e: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_field(cx);
        self.vars.forget_field();
        self.vars.cell = Some(cell);
        self.open_menu(Menu::Vars(VarMenu::Follow), e, cx);
        self.start_list(window, cx);
    }

    /// Empties the search field of the list and gives it the keyboard.
    pub fn start_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.vars.at = None;
        self.vars.list_text.clear();
        self.edit_field(Key::BindSearch, "", window, cx);
    }

    fn follow_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some((id, mode)) = self.vars.cell.clone() else { return div().into_any_element() };
        let Some(v) = self.ed.doc.variables.get(&id).cloned() else { return div().into_any_element() };
        let now = match v.values.get(&mode) {
            Some(VariableValue::Alias(to)) => Some(to.clone()),
            _ => None,
        };
        let all: Vec<Variable> = self
            .ed
            .variable_collections()
            .into_iter()
            .flat_map(|c| self.ed.variables_in(&c.id))
            .filter(|o| o.kind == v.kind && o.id != id && !self.leads_to(&o.id, &id))
            .cloned()
            .collect();
        let list = self.variable_list(all, now.clone(), "No other variable of this kind", window, cx);
        let detach = now.map(|_| {
            div().child(Self::gap(cx)).child(Self::act("follow-end", "Stop following it", None, true, cx, move |this, _, cx| {
                let done = this.ed.detach_variable(&id, &mode);
                this.check(done, cx);
            }))
        });
        div().flex().flex_col().child(list).children(detach).into_any_element()
    }

    /// Whether a variable follows another one in any mode, over any number of steps.
    fn leads_to(&self, from: &str, to: &str) -> bool {
        let mut seen = std::collections::HashSet::new();
        let mut open = vec![from.to_string()];
        while let Some(id) = open.pop() {
            if id == to {
                return true;
            }
            if let Some(v) = self.ed.doc.variables.get(&id).filter(|_| seen.insert(id.clone())) {
                open.extend(v.values.values().filter_map(|x| if let VariableValue::Alias(next) = x { Some(next.clone()) } else { None }));
            }
        }
        false
    }

    /// A search field with the variables that match. Enter, the arrows and a click choose.
    pub fn variable_list(&mut self, all: Vec<Variable>, now: Option<String>, none: &'static str, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let search = self.draft(Key::BindSearch, "Search variables", window, cx);
        let wanted = self.draft_text(Key::BindSearch, cx).trim().to_lowercase();
        let blank = all.is_empty();
        let found: Vec<Variable> = all.into_iter().filter(|v| v.name.to_lowercase().contains(&wanted)).take(MOST).collect();
        self.vars.listed = found.iter().map(|v| v.id.clone()).collect();
        let same = self.vars.list_text == wanted;
        let first = || found.iter().position(|v| Some(&v.id) == now.as_ref()).unwrap_or(0);
        self.vars.at = Some(if same { self.vars.at.unwrap_or_else(first).min(found.len().saturating_sub(1)) } else { 0 });
        self.vars.list_text = wanted;
        let node = self.ed.top_selection().first().copied().unwrap_or(self.ed.page());
        let rows = found.iter().enumerate().map(|(i, v)| {
            let value = self.ed.doc.resolve_variable(node, &v.id);
            let mark = match &value {
                Some(VariableValue::Color(c)) => swatch(Some(&Paint::solid(*c)), 15., cx).into_any_element(),
                _ => ui::icon(kind_icon(v.kind), 14., t.muted).into_any_element(),
            };
            let note = match &value {
                Some(VariableValue::Color(_)) | None => String::new(),
                Some(v) => value_text(v),
            };
            let folder = folder_of(&v.name);
            let id = v.id.clone();
            let chosen = now.as_ref() == Some(&v.id);
            ui::reachable(ui::list_row(("listed", i), self.vars.at == Some(i), cx), cx)
                .debug_selector(|| format!("listed-{i}"))
                .pr(px(8.))
                .child(mark)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .gap(px(6.))
                        .child(div().flex_none().max_w(px(150.)).truncate().child(leaf(&v.name).to_string()))
                        .child(div().min_w_0().truncate().text_color(t.faint).child(folder.to_string())),
                )
                .child(div().flex_none().max_w(px(60.)).truncate().text_size(px(11.5)).text_color(t.faint).child(note))
                .when(chosen, |d| d.child(ui::icon("check", 13., t.soft)))
                .on_click(cx.listener(move |this, _, _, cx| this.take_variable(&id, cx)))
        });
        let rows: Vec<_> = rows.collect();
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(ui::search_box("bind-search", search, cx))
            .when(rows.is_empty(), |d| {
                d.child(div().px(px(9.)).py(px(8.)).text_size(px(12.5)).text_color(t.faint).child(if blank { none } else { "Nothing found" }))
            })
            .child(div().id("listed").max_h(px(300.)).overflow_y_scroll().flex().flex_col().children(rows))
            .into_any_element()
    }

    pub fn move_listed(&mut self, by: f32) {
        let count = self.vars.listed.len();
        if count > 0 {
            self.vars.at = Some((self.vars.at.unwrap_or(0) as i32 - by.signum() as i32).rem_euclid(count as i32) as usize);
        }
    }

    pub fn take_listed(&mut self, cx: &mut Context<Self>) {
        match self.vars.listed.get(self.vars.at.unwrap_or(0)).cloned() {
            Some(id) => self.take_variable(&id, cx),
            None => self.make_from_field(cx),
        }
    }

    /// Uses a variable for what the open menu belongs to.
    pub fn take_variable(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some((menu, _)) = self.menu.take() else { return };
        match menu {
            Menu::Bind(slot) => self.bind_slot(slot, id, cx),
            Menu::Vars(VarMenu::Follow) => {
                if let Some((from, mode)) = self.vars.cell.clone() {
                    let done = self.ed.set_variable(&from, &mode, VariableValue::Alias(id.into()));
                    self.check(done, cx);
                }
            }
            _ => {}
        }
        cx.notify();
    }
}
