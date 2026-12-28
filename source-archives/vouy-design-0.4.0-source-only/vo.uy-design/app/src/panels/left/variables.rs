//! The Variables tab: a collection as a table, with a row for each variable and a column for each mode.

use std::collections::{BTreeMap, HashSet};

use gpui::{
    AnyElement, ClickEvent, Context, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Point, ScrollHandle, ScrollStrategy, SharedString,
    UniformListScrollHandle, Window, div, prelude::*, px, uniform_list,
};
use vouy_design_core::doc::{Color, Paint, PaintKind, Variable, VariableCollection, VariableKind, VariableValue};

use crate::canvas::number;
use crate::commands::Cmd;
use crate::extra::ExtraCmd;
use crate::overlays::menus::Menu;
use crate::overlays::picker::{Target, swatch};
use crate::overlays::var_menus::VarMenu;
use crate::panels::left::LeftTab;
use crate::panels::right::{Key, parse};
use crate::theme::{MARK, Theme};
use crate::ui::{self, Step, Tips};
use crate::workspace::Workspace;

const ROW: f32 = 28.;
/// The least room for a name and for a value.
const NAME: f32 = 118.;
const VALUE: f32 = 96.;
const WIDTHS: std::ops::RangeInclusive<f32> = 200. ..=900.;

/// What is being named in the table.
#[derive(Clone, Debug, PartialEq)]
pub enum Naming {
    Collection(String),
    Mode(String),
    Variable(String),
    Folder(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    Folder { path: String, depth: usize },
    Variable { id: String, depth: usize },
}

/// A place between the rows, or in a folder.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Landing {
    row: usize,
    below: bool,
}

type Seen = (u64, String, String, usize);

#[derive(Default)]
pub struct Vars {
    pub focus: Option<FocusHandle>,
    collection: Option<String>,
    /// The selected variables.
    pub picked: Vec<String>,
    pub folder: Option<String>,
    pub mode: Option<String>,
    closed: HashSet<String>,
    /// The width of the table once it was dragged.
    pub width: Option<f32>,
    pub naming: Option<Naming>,
    /// The variable and mode whose value is open in a field, the color picker or a menu.
    pub cell: Option<(String, String)>,
    pub typing: bool,
    pub rows: Vec<Row>,
    seen: Option<Seen>,
    landing: Option<Landing>,
    scroll: UniformListScrollHandle,
    across: ScrollHandle,
    /// The variables in the open menu, and the marked one.
    pub listed: Vec<String>,
    /// Before the list was drawn once it is unknown.
    pub at: Option<usize>,
    pub list_text: String,
}

impl Vars {
    pub fn forget_field(&mut self) {
        self.naming = None;
        self.typing = false;
    }
}

/// The part behind the last slash.
pub fn leaf(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}

pub fn folder_of(name: &str) -> &str {
    name.rsplit_once('/').map_or("", |(folder, _)| folder)
}

pub fn kind_icon(kind: VariableKind) -> &'static str {
    match kind {
        VariableKind::Color => "kind-color",
        VariableKind::Number => "kind-number",
        VariableKind::String => "st-text",
        VariableKind::Boolean => "kind-boolean",
    }
}

pub fn value_text(value: &VariableValue) -> String {
    match value {
        VariableValue::Color(c) if c.a < 1. => format!("{} {}%", c.to_hex(), (c.a * 100.).round()),
        VariableValue::Color(c) => c.to_hex(),
        VariableValue::Number(n) => number(*n),
        VariableValue::String(s) => s.replace('\n', " "),
        VariableValue::Boolean(b) => if *b { "On" } else { "Off" }.into(),
        VariableValue::Alias(_) => String::new(),
    }
}

/// The rows of a collection: first what is in no folder, then the folders as a tree.
fn table_rows(list: &[&Variable], closed: &HashSet<String>) -> Vec<Row> {
    let mut inside: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut folders: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut known: HashSet<&str> = HashSet::new();
    for v in list {
        let home = folder_of(&v.name);
        inside.entry(home).or_default().push(&v.id);
        let mut path = home;
        while !path.is_empty() && known.insert(path) {
            folders.entry(folder_of(path)).or_default().push(path);
            path = folder_of(path);
        }
    }
    let mut out: Vec<Row> = inside.get("").into_iter().flatten().map(|id| Row::Variable { id: id.to_string(), depth: 0 }).collect();
    let mut stack: Vec<(&str, usize)> = folders.get("").into_iter().flatten().rev().map(|f| (*f, 0)).collect();
    while let Some((path, depth)) = stack.pop() {
        out.push(Row::Folder { path: path.into(), depth });
        if !closed.contains(path) {
            out.extend(inside.get(path).into_iter().flatten().map(|id| Row::Variable { id: id.to_string(), depth: depth + 1 }));
            stack.extend(folders.get(path).into_iter().flatten().rev().map(|f| (*f, depth + 1)));
        }
    }
    out
}

impl Workspace {
    /// The collection the table shows.
    pub fn open_collection(&self) -> Option<&VariableCollection> {
        let all = self.ed.variable_collections();
        let wanted = self.vars.collection.as_ref();
        all.iter().find(|c| Some(&c.id) == wanted).or(all.first()).copied()
    }

    pub fn show_collection(&mut self, id: String, cx: &mut Context<Self>) {
        self.vars.collection = Some(id);
        self.vars.picked.clear();
        cx.notify();
    }

    /// The table takes the width its columns need, as far as the window has room, until it is dragged.
    pub fn table_width(&self, window: f32) -> Option<f32> {
        if self.left_tab != LeftTab::Variables {
            return None;
        }
        let modes = self.open_collection().map_or(1, |c| c.modes.len()) as f32;
        let wanted = self.vars.width.unwrap_or_else(|| (NAME + VALUE * modes + 26.).clamp(self.prefs.left_width.clamp(200., 420.), 560.));
        let most = if window < super::super::NARROW { window * 0.6 } else { window - 240. - 260. };
        Some(wanted.clamp(*WIDTHS.start(), WIDTHS.end().min(most).max(*WIDTHS.start())))
    }

    pub fn focus_table(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.vars.focus.get_or_insert_with(|| cx.focus_handle()).clone();
        window.focus(&focus, cx);
    }

    fn search_text(&self, key: Key, cx: &gpui::App) -> String {
        self.fields.get(&key).map(|(f, _)| f.read(cx).text().to_string()).unwrap_or_default()
    }

    /// A field that keeps what is typed until it goes away.
    pub fn draft(&mut self, key: Key, placeholder: &'static str, window: &mut Window, cx: &mut Context<Self>) -> gpui::Entity<ui::field::Field> {
        let typed = self.search_text(key, cx);
        let field = self.field(key, &typed, window, cx);
        field.update(cx, |f, _| f.set_placeholder(placeholder));
        field
    }

    pub fn draft_text(&self, key: Key, cx: &gpui::App) -> String {
        self.search_text(key, cx)
    }

    fn update_rows(&mut self, collection: &str, wanted: &str) {
        let seen = (self.ed.rev(), collection.to_string(), wanted.to_string(), self.vars.closed.len());
        if self.vars.seen.as_ref() == Some(&seen) {
            return;
        }
        let list = self.ed.variables_in(collection);
        self.vars.rows = if wanted.is_empty() {
            table_rows(&list, &self.vars.closed)
        } else {
            list.iter().filter(|v| v.name.to_lowercase().contains(wanted)).map(|v| Row::Variable { id: v.id.clone(), depth: 0 }).collect()
        };
        self.vars.seen = Some(seen);
        let known = &self.ed.doc.variables;
        self.vars.picked.retain(|id| known.contains_key(id));
    }

    pub fn variables_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let focus = self.vars.focus.get_or_insert_with(|| cx.focus_handle()).clone();
        let root = div().track_focus(&focus).key_context("Table").flex_1().min_h_0().flex().flex_col().on_key_down(cx.listener(Self::table_key));
        let Some(collection) = self.open_collection().cloned() else {
            let text = "Colors, numbers and texts that many layers share. Change one here and every layer that uses it follows.";
            return root
                .child(ui::empty_state("variable", "No variables yet", text, cx))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_center()
                        .gap(px(8.))
                        .px(px(12.))
                        .child(
                            ui::button("first-collection", "Create variables", true, cx)
                                .debug_selector(|| "vars-first".into())
                                .on_click(cx.listener(|this, _, window, cx| this.add_collection(window, cx))),
                        )
                        .child(
                            ui::button("first-tokens", "Import tokens", false, cx)
                                .debug_selector(|| "vars-tokens".into())
                                .on_click(cx.listener(|this, _, window, cx| this.run(Cmd::Extra(ExtraCmd::TokensIn), window, cx))),
                        ),
                )
                .into_any_element();
        };
        let naming = self.vars.naming.clone();
        let title = match &naming {
            Some(Naming::Collection(id)) if *id == collection.id => {
                let field = self.field(Key::VarName, &collection.name, window, cx);
                ui::field_box("collection-name", cx).child(div().flex_1().min_w_0().child(field)).into_any_element()
            }
            _ => ui::select("collection", collection.name.clone(), "Collections", cx)
                .debug_selector(|| "vars-collection".into())
                .on_click(cx.listener(|this, e, _, cx| this.open_menu(Menu::Vars(VarMenu::Collections), e, cx)))
                .into_any_element(),
        };
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .child(title)
            .child(
                ui::tool("add-mode", "column-add", false, true, cx)
                    .ml(px(4.))
                    .debug_selector(|| "vars-add-mode".into())
                    .tip("Add a mode")
                    .on_click(cx.listener(|this, _, window, cx| this.add_mode(window, cx))),
            )
            .child(
                ui::tool("add-variable", "plus", false, true, cx)
                    .debug_selector(|| "vars-add".into())
                    .tip("Add a variable")
                    .on_click(cx.listener(|this, e, _, cx| this.open_menu(Menu::Vars(VarMenu::Add), e, cx))),
            );

        let empty = collection.variables.is_empty();
        let search = (!empty).then(|| self.draft(Key::VarSearch, "Search variables", window, cx));
        let wanted = self.search_text(Key::VarSearch, cx).trim().to_lowercase();
        self.update_rows(&collection.id, if empty { "" } else { &wanted });
        let count = self.vars.rows.len();

        let room = self.panel_width(true) - 2. * ui::GAP - 2.;
        let modes = collection.modes.len() as f32;
        let name = NAME.max((room * 0.42).min(room - VALUE * modes)).min(room * 0.6);
        let value = VALUE.max((room - name) / modes);

        let columns = collection.modes.iter().enumerate().map(|(i, mode)| {
            let field = (naming == Some(Naming::Mode(mode.id.clone()))).then(|| self.field(Key::VarName, &mode.name, window, cx));
            self.mode_head(i, mode.id.clone(), mode.name.clone(), collection.default_mode == mode.id, field, value, cx)
        });
        let columns: Vec<_> = columns.collect();
        let across = self.vars.across.clone();
        let columns = div()
            .flex()
            .flex_none()
            .h(px(ROW))
            .mt(px(4.))
            .child(div().w(px(name)).flex_none().pl(px(8.)).flex().items_center().text_size(px(12.5)).text_color(Theme::get(cx).faint).child("Name"))
            .child(div().id("mode-heads").flex_1().min_w_0().flex().overflow_x_scroll().restrict_scroll_to_axis().track_scroll(&across).children(columns));

        let body = if count > 0 {
            let modes: Vec<String> = collection.modes.iter().map(|m| m.id.clone()).collect();
            let mut list = uniform_list(
                "variables",
                count,
                cx.processor(move |this, range: std::ops::Range<usize>, window, cx| {
                    range.filter_map(|i| this.table_row(i, &modes, (name, value), window, cx)).collect::<Vec<_>>()
                }),
            );
            // A sideways scroll of the columns must not move the rows.
            list.style().restrict_scroll_to_axis = Some(true);
            list.track_scroll(&self.vars.scroll).flex_1().min_h_0().into_any_element()
        } else if empty {
            div()
                .flex()
                .flex_col()
                .child(ui::empty_state("variable", "Nothing in this collection", "Add a color, a number, a text or a switch.", cx))
                .child(
                    div().flex().justify_center().child(
                        ui::button("first-variable", "Add a variable", false, cx)
                            .on_click(cx.listener(|this, e, _, cx| this.open_menu(Menu::Vars(VarMenu::Add), e, cx))),
                    ),
                )
                .into_any_element()
        } else {
            ui::empty_state("search", "Nothing found", "No variable has this name.", cx)
        };
        root.child(head)
            .children(search.map(|field| div().pt(px(6.)).flex_none().child(ui::search_box("variable-search", field, cx))))
            .child(columns)
            .child(div().flex_1().min_h_0().pb(px(6.)).flex().flex_col().child(body))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn mode_head(
        &self,
        i: usize,
        id: String,
        name: String,
        main: bool,
        field: Option<gpui::Entity<ui::field::Field>>,
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = Theme::get(cx);
        let base = div().w(px(width)).flex_none().pr(px(4.));
        if let Some(field) = field {
            return base.child(ui::field_box(("mode-name", i), cx).px(px(6.)).child(div().flex_1().min_w_0().child(field))).into_any_element();
        }
        let (menu, twice) = (id.clone(), id);
        let open = self.menu.is_some_and(|(m, _)| m == Menu::Vars(VarMenu::Mode)) && self.vars.mode.as_ref() == Some(&menu);
        let head = ui::stop(div().id(("mode", i)))
            .debug_selector(|| format!("mode-{i}"))
            .h(px(24.))
            .px(px(6.))
            .flex()
            .items_center()
            .gap(px(4.))
            .rounded(px(7.))
            .cursor_pointer()
            .text_size(px(12.5))
            .text_color(if main { t.soft } else { t.muted })
            .when(open, |d| d.bg(t.selected))
            .hover(|s| s.bg(t.hover).text_color(t.text))
            .tip(if main { "The mode that is used unless a page or layer has another one" } else { "Mode" })
            .child(div().min_w_0().truncate().child(name))
            .child(ui::icon("chevron-down", 8., t.faint))
            .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                if e.click_count() == 2 {
                    this.menu = None;
                    this.name_in_table(Naming::Mode(twice.clone()), window, cx);
                } else {
                    this.vars.mode = Some(menu.clone());
                    this.open_menu(Menu::Vars(VarMenu::Mode), e, cx);
                }
            }));
        base.flex().items_center().child(head).into_any_element()
    }

    fn table_row(&mut self, i: usize, modes: &[String], (name, value): (f32, f32), window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let row = self.vars.rows.get(i)?.clone();
        let t = Theme::get(cx);
        let landing = self.vars.landing.filter(|l| l.row == i);
        let (depth, folder) = match &row {
            Row::Folder { depth, .. } => (*depth, true),
            Row::Variable { depth, .. } => (*depth, false),
        };
        let line = landing.filter(|_| !folder).map(|l| {
            div()
                .absolute()
                .when(l.below, |d| d.bottom(px(-1.)))
                .when(!l.below, |d| d.top(px(-1.)))
                .left(px(8.))
                .right(px(4.))
                .h(px(2.))
                .rounded_full()
                .bg(MARK)
        });
        let indent = 4. + depth.min(6) as f32 * 12.;
        let small = |id: &'static str, icon: &'static str| {
            div()
                .id((id, i))
                .size(px(20.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(t.hover))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(ui::icon(icon, 12., t.muted))
        };
        if let Row::Folder { path, .. } = row {
            let open = !self.vars.closed.contains(&path);
            let label = if self.vars.naming == Some(Naming::Folder(path.clone())) {
                div().flex_1().min_w_0().child(self.field(Key::VarName, &path, window, cx)).into_any_element()
            } else {
                div().flex_1().min_w_0().truncate().child(leaf(&path).to_string()).into_any_element()
            };
            let (fold, menu, more) = (path.clone(), path.clone(), path);
            let row = ui::list_row(("var-folder", i), false, cx)
                .debug_selector(|| format!("var-row-{i}"))
                .group("var-row")
                .pl(px(indent))
                .gap(px(5.))
                .text_color(t.muted)
                .when(landing.is_some(), |d| d.border_1().border_color(MARK))
                .child(ui::icon(if open { "chevron-down" } else { "chevron-right" }, 9., t.faint))
                .child(ui::icon(if open { "folder-open" } else { "folder" }, 13., t.muted))
                .child(label)
                .child(small("folder-more", "more").opacity(0.).group_hover("var-row", |s| s.opacity(1.)).tip("More").on_click(cx.listener(
                    move |this, e, _, cx| {
                        cx.stop_propagation();
                        this.vars.folder = Some(more.clone());
                        this.open_menu(Menu::Vars(VarMenu::Folder), e, cx);
                    },
                )))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.vars.closed.remove(&fold) {
                        this.vars.closed.insert(fold.clone());
                    }
                    cx.notify();
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                        this.vars.folder = Some(menu.clone());
                        this.menu = Some((Menu::Vars(VarMenu::Folder), e.position));
                        cx.notify();
                    }),
                );
            return Some(row.into_any_element());
        }
        let Row::Variable { id, .. } = row else { return None };
        let v = self.ed.doc.variables.get(&id)?.clone();
        let on = self.vars.picked.contains(&id);
        let flat = !self.search_text(Key::VarSearch, cx).trim().is_empty();
        let label = if self.vars.naming == Some(Naming::Variable(id.clone())) {
            div().flex_1().min_w_0().child(self.field(Key::VarName, &v.name, window, cx)).into_any_element()
        } else {
            div().flex_1().min_w_0().truncate().child(if flat { v.name.clone() } else { leaf(&v.name).to_string() }).into_any_element()
        };
        let cells: Vec<_> = modes.iter().enumerate().map(|(m, mode)| self.value_cell(&v, mode, (i, m), value, window, cx)).collect();
        let (press, menu, more) = (id.clone(), id.clone(), id);
        let left = div()
            .id(("var-name", i))
            .debug_selector(|| format!("var-row-{i}"))
            .relative()
            .w(px(name))
            .h_full()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .pr(px(6.))
            .pl(px(indent + if depth > 0 { 10. } else { 4. }))
            .cursor_pointer()
            .tip(if v.description.is_empty() { v.name.clone() } else { format!("{}\n{}", v.name, v.description) })
            .child(ui::icon(kind_icon(v.kind), 13., if on { t.text } else { t.muted }))
            .child(label)
            .child(
                small("var-more", "more")
                    .absolute()
                    .right(px(4.))
                    .top(px(4.))
                    .bg(t.panel)
                    .opacity(0.)
                    .group_hover("var-row", |s| s.opacity(1.))
                    .tip("More")
                    .on_click(cx.listener(move |this, e, _, cx| {
                        if !this.vars.picked.contains(&more) {
                            this.vars.picked = vec![more.clone()];
                        }
                        this.open_menu(Menu::Vars(VarMenu::Row), e, cx);
                    })),
            )
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, window, cx| this.row_down(i, &press, e, window, cx)));
        let across = self.vars.across.clone();
        let row = div()
            .id(("var-line", i))
            .group("var-row")
            .relative()
            .w_full()
            .h(px(ROW))
            .flex()
            .rounded(px(8.))
            .text_size(px(12.5))
            .text_color(if on { t.text } else { t.soft })
            .when(on, |d| d.bg(t.selected))
            .when(!on, |d| d.hover(|s| s.bg(t.hover)))
            .child(left)
            .child(
                div()
                    .id(("values", i))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .overflow_x_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&across)
                    .children(cells),
            )
            .children(line)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    if !this.vars.picked.contains(&menu) {
                        this.vars.picked = vec![menu.clone()];
                    }
                    this.menu = Some((Menu::Vars(VarMenu::Row), e.position));
                    cx.notify();
                }),
            );
        Some(row.into_any_element())
    }

    fn value_cell(&mut self, v: &Variable, mode: &str, (i, m): (usize, usize), width: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let here = (v.id.clone(), mode.to_string());
        let name = SharedString::from(format!("value-{i}-{m}"));
        let select = name.to_string();
        let base = div()
            .id(name)
            .debug_selector(move || select)
            .relative()
            .group("value")
            .w(px(width - 4.))
            .mr(px(4.))
            .h(px(24.))
            .px(px(6.))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .rounded(px(7.))
            .overflow_hidden();
        let stored = v.values.get(mode).cloned().or_else(|| self.ed.variable_value(&v.id, mode));
        if self.vars.typing && self.vars.cell.as_ref() == Some(&here) {
            let now = stored.as_ref().map(value_text).unwrap_or_default();
            let field = self.field(Key::VarValue, &now, window, cx);
            return base.bg(t.field).border_1().border_color(t.line_strong).child(div().flex_1().min_w_0().child(field)).into_any_element();
        }
        let (link, open) = (here.clone(), here.clone());
        let follow = ui::stop(div().id(("follow", i * 64 + m)))
            .role(gpui::Role::Button)
            .focus_visible(|s| s.opacity(1.))
            .debug_selector(|| format!("follow-{i}-{m}"))
            .absolute()
            .right(px(2.))
            .top(px(2.))
            .size(px(20.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .cursor_pointer()
            .bg(t.panel)
            .opacity(0.)
            .group_hover("value", |s| s.opacity(1.))
            .tip("Follow another variable")
            .child(ui::icon("link", 12., t.soft))
            .on_click(cx.listener(move |this, e, window, cx| {
                cx.stop_propagation();
                this.open_follow(link.clone(), e, window, cx);
            }));
        let base = base.cursor_pointer().hover(|s| s.bg(t.hover));
        match stored {
            Some(VariableValue::Alias(target)) => {
                let other = self.ed.doc.variables.get(&target).map(|o| o.name.clone()).unwrap_or_else(|| "Missing".into());
                let shown = self.ed.variable_value(&v.id, mode);
                let color = match &shown {
                    Some(VariableValue::Color(c)) => Some(swatch(Some(&Paint::solid(*c)), 13., cx).into_any_element()),
                    _ => None,
                };
                let tip = format!("Follows {other}{}", shown.filter(|_| color.is_none()).map(|s| format!(": {}", value_text(&s))).unwrap_or_default());
                base.child(
                    div()
                        .min_w_0()
                        .h(px(20.))
                        .px(px(5.))
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .rounded(px(6.))
                        .bg(t.field)
                        .border_1()
                        .border_color(t.ring)
                        .children(color)
                        .child(div().min_w_0().truncate().text_size(px(12.5)).child(leaf(&other).to_string())),
                )
                .tip(tip)
                .on_click(cx.listener(move |this, e, window, cx| this.open_follow(open.clone(), e, window, cx)))
                .into_any_element()
            }
            Some(VariableValue::Boolean(on)) => base
                .child(ui::toggle(("switch", i * 64 + m), on, cx).aria_label("Value").on_click(cx.listener(move |this, _, _, cx| {
                    let done = this.ed.set_variable(&open.0, &open.1, VariableValue::Boolean(!on));
                    this.check(done, cx);
                })))
                .child(follow)
                .into_any_element(),
            value => {
                let color = match &value {
                    Some(VariableValue::Color(c)) => Some(swatch(Some(&Paint::solid(*c)), 15., cx)),
                    _ => None,
                };
                let text = value.as_ref().map(value_text).unwrap_or_default();
                let blank = text.is_empty();
                base.children(color)
                    .child(div().flex_1().min_w_0().truncate().when(blank, |d| d.text_color(t.faint)).child(if blank { "Empty".into() } else { text }))
                    .child(follow)
                    .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| this.open_value(open.clone(), e.position(), window, cx)))
                    .into_any_element()
            }
        }
    }

    /// Opens a value for editing: a color in the picker, the others in a field. A switch turns over.
    fn open_value(&mut self, cell: (String, String), at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_field(cx);
        let Some(value) = self.ed.variable_value(&cell.0, &cell.1) else { return };
        if !self.vars.picked.contains(&cell.0) {
            self.vars.picked = vec![cell.0.clone()];
        }
        self.vars.forget_field();
        self.vars.cell = Some(cell.clone());
        match value {
            VariableValue::Color(_) => {
                self.picker = None;
                self.open_picker(Target::Variable, at, cx);
            }
            VariableValue::Boolean(on) => {
                let done = self.ed.set_variable(&cell.0, &cell.1, VariableValue::Boolean(!on));
                self.check(done, cx);
            }
            value => {
                self.vars.typing = true;
                let now = value_text(&value);
                self.edit_field(Key::VarValue, &now, window, cx);
            }
        }
        cx.notify();
    }

    pub fn edit_field(&mut self, key: Key, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.fields.remove(&key);
        let field = self.field(key, text, window, cx);
        field.update(cx, |f, cx| {
            f.sync(text, cx);
            f.edit(window, cx);
        });
        cx.notify();
    }

    pub fn open_color(&self) -> Option<Color> {
        let (id, mode) = self.vars.cell.as_ref()?;
        match self.ed.variable_value(id, mode)? {
            VariableValue::Color(c) => Some(c),
            _ => None,
        }
    }

    pub fn edit_open_color(&mut self, live: bool, cx: &mut Context<Self>, f: impl Fn(&mut Paint)) {
        let (Some(color), Some((id, mode))) = (self.open_color(), self.vars.cell.clone()) else { return };
        let mut paint = Paint::solid(color);
        f(&mut paint);
        if let PaintKind::Solid(c) = paint.kind {
            let done = self.ed.preview_variable(&id, &mode, VariableValue::Color(c));
            self.check(done, cx);
        }
        if !live {
            self.ed.commit_live();
        }
        cx.notify();
    }

    pub fn value_typed(&mut self, text: &str, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.vars.typing) {
            return;
        }
        let Some((id, mode)) = self.vars.cell.clone() else { return };
        let Some(old) = self.ed.variable_value(&id, &mode) else { return };
        let new = match old {
            VariableValue::Number(_) => match parse(text) {
                Some(n) => VariableValue::Number(n),
                None => {
                    self.say("Type a number.", true, cx);
                    return;
                }
            },
            VariableValue::String(_) => VariableValue::String(text.into()),
            _ => return,
        };
        // Numbers are shown rounded, so an untouched field must not round the value.
        if value_text(&new) != value_text(&old) {
            let done = self.ed.set_variable(&id, &mode, new);
            self.check(done, cx);
        }
    }

    pub fn step_value(&mut self, by: f32, cx: &mut Context<Self>) {
        let Some((field, _)) = self.fields.get(&Key::VarValue) else { return };
        let number_here = self.vars.cell.as_ref().and_then(|(id, _)| self.ed.doc.variables.get(id)).is_some_and(|v| v.kind == VariableKind::Number);
        if let Some(n) = parse(field.read(cx).text()).filter(|_| number_here) {
            field.clone().update(cx, |f, cx| f.sync(&number(n + by), cx));
        }
    }

    /// Ends a field of the table that was not changed.
    pub fn leave_table_field(&mut self, key: Key, cx: &mut Context<Self>) {
        let text = self.search_text(key, cx).trim().to_string();
        if key == Key::VarName { self.name_typed(&text, cx) } else { self.value_typed(&text, cx) }
    }

    pub fn name_in_table(&mut self, what: Naming, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_field(cx);
        let Some(coll) = self.open_collection() else { return };
        let name = match &what {
            Naming::Collection(_) => Some(coll.name.clone()),
            Naming::Mode(id) => coll.modes.iter().find(|m| m.id == *id).map(|m| m.name.clone()),
            Naming::Variable(id) => self.ed.doc.variables.get(id).map(|v| v.name.clone()),
            Naming::Folder(path) => Some(path.clone()),
        };
        let Some(name) = name else { return };
        self.vars.forget_field();
        self.vars.naming = Some(what);
        self.edit_field(Key::VarName, &name, window, cx);
    }

    pub fn name_typed(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(what) = self.vars.naming.take() else { return };
        let Some(coll) = self.open_collection().cloned() else { return };
        cx.notify();
        if text.is_empty() {
            return;
        }
        let done = match &what {
            Naming::Collection(id) => self.ed.rename_variable_collection(id, text),
            Naming::Mode(id) => self.ed.rename_variable_mode(&coll.id, id, text),
            Naming::Variable(id) if self.ed.doc.variables.get(id).is_some_and(|v| v.name == text) => Ok(()),
            Naming::Variable(id) => self.ed.rename_variable(id, text),
            Naming::Folder(path) if path == text => Ok(()),
            Naming::Folder(path) => self.ed.rename_variable_folder(&coll.id, path, text),
        };
        self.check(done, cx);
    }

    // Changes

    pub fn add_collection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settle(cx);
        let first = self.ed.variable_collections().is_empty();
        let made = self.ed.add_variable_collection(if first { "Variables" } else { "Collection" });
        if let Some(id) = self.check(made, cx) {
            self.show_collection(id.clone(), cx);
            self.name_in_table(Naming::Collection(id), window, cx);
        }
    }

    pub fn add_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settle(cx);
        let Some(coll) = self.open_collection() else { return };
        let (id, name) = (coll.id.clone(), format!("Mode {}", coll.modes.len() + 1));
        let made = self.ed.add_variable_mode(&id, &name);
        if let Some(mode) = self.check(made, cx) {
            // The new column is the last one.
            self.vars.across.set_offset(gpui::point(px(-1e6), px(0.)));
            self.name_in_table(Naming::Mode(mode), window, cx);
        }
    }

    /// Adds a variable to the folder of the selected one and starts to name it.
    pub fn add_variable(&mut self, kind: VariableKind, window: &mut Window, cx: &mut Context<Self>) {
        self.settle(cx);
        let Some(coll) = self.open_collection().map(|c| c.id.clone()) else { return };
        let near = self.vars.picked.first().and_then(|id| self.ed.doc.variables.get(id)).filter(|v| v.collection == coll);
        let folder = near.map(|v| folder_of(&v.name).to_string()).filter(|f| !f.is_empty());
        let (name, value) = match kind {
            VariableKind::Color => ("Color", VariableValue::Color(Color::rgb(0x3B, 0x82, 0xF6))),
            VariableKind::Number => ("Number", VariableValue::Number(8.)),
            VariableKind::String => ("Text", VariableValue::String("Text".into())),
            VariableKind::Boolean => ("Switch", VariableValue::Boolean(true)),
        };
        let name = folder.map_or(name.to_string(), |f| format!("{f}/{name}"));
        let made = self.ed.add_variable(&coll, &name, kind, Some(value));
        if let Some(id) = self.check(made, cx) {
            self.fields.remove(&Key::VarSearch);
            self.vars.picked = vec![id.clone()];
            self.update_rows(&coll, "");
            self.scroll_to(&id);
            self.name_in_table(Naming::Variable(id), window, cx);
        }
    }

    fn row_of(&self, id: &str) -> Option<usize> {
        self.vars.rows.iter().position(|r| matches!(r, Row::Variable { id: have, .. } if have == id))
    }

    fn scroll_to(&self, id: &str) {
        if let Some(row) = self.row_of(id) {
            self.vars.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        }
    }

    pub fn delete_picked(&mut self, cx: &mut Context<Self>) {
        let ids = std::mem::take(&mut self.vars.picked);
        if !ids.is_empty() {
            self.settle(cx);
            let done = self.ed.delete_variables(&ids);
            self.check(done, cx);
        }
    }

    pub fn duplicate_picked(&mut self, cx: &mut Context<Self>) {
        self.settle(cx);
        let ids = self.vars.picked.clone();
        let made = self.ed.one_step(|ed| ids.iter().map(|id| ed.duplicate_variable(id)).collect::<Result<Vec<_>, _>>());
        if let Some(ids) = self.check(made, cx) {
            self.vars.picked = ids;
        }
    }

    /// Moves the selected variables one place up or down in their folder.
    pub fn shift_picked(&mut self, up: bool, cx: &mut Context<Self>) {
        let Some(coll) = self.open_collection().map(|c| c.id.clone()) else { return };
        let Some(first) = self.vars.picked.first().and_then(|id| self.ed.doc.variables.get(id)) else { return };
        let folder = folder_of(&first.name).to_string();
        let family: Vec<String> = self.ed.variables_in(&coll).iter().filter(|v| folder_of(&v.name) == folder).map(|v| v.id.clone()).collect();
        let picked: Vec<String> = family.iter().filter(|id| self.vars.picked.contains(id)).cloned().collect();
        let place = |id: Option<&String>| id.and_then(|id| family.iter().position(|f| f == id));
        let (Some(top), Some(end)) = (place(picked.first()), place(picked.last())) else { return };
        let to = if up { top.checked_sub(1).map(|i| (i, false)) } else { (end + 1 < family.len()).then_some((end + 1, true)) };
        if let Some((at, below)) = to {
            self.put_variables(&picked, &family[at].clone(), below, cx);
        }
    }

    /// Moves variables next to another one, into its folder, as one step.
    fn put_variables(&mut self, ids: &[String], next_to: &str, below: bool, cx: &mut Context<Self>) {
        if ids.iter().any(|id| id == next_to) {
            return;
        }
        self.settle(cx);
        let done = self.ed.one_step(|ed| {
            for id in ids {
                ed.move_variable(id, Some(next_to))?;
            }
            // The core only knows "before", so the other one goes in front of the first.
            if below { ed.move_variable(next_to, ids.first().map(String::as_str)) } else { Ok(()) }
        });
        self.check(done, cx);
    }

    /// Puts the selected variables in a new folder, whose name can be typed at once.
    pub fn picked_to_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settle(cx);
        let Some(coll) = self.open_collection().map(|c| c.id.clone()) else { return };
        let have = self.ed.variable_folders(&coll);
        let folder = (1..).map(|i| if i == 1 { "Folder".to_string() } else { format!("Folder {i}") }).find(|f| !have.contains(f)).unwrap_or_default();
        let named: Vec<(String, String)> =
            self.vars.picked.iter().filter_map(|id| Some((id.clone(), format!("{folder}/{}", leaf(&self.ed.doc.variables.get(id)?.name))))).collect();
        let done = self.ed.one_step(|ed| named.iter().try_for_each(|(id, name)| ed.rename_variable(id, name)));
        if self.check(done, cx).is_some() {
            self.update_rows(&coll, "");
            self.name_in_table(Naming::Folder(folder), window, cx);
        }
    }

    // Mouse and keys

    fn row_down(&mut self, i: usize, id: &str, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.vars.naming == Some(Naming::Variable(id.into())) {
            return;
        }
        self.finish_field(cx);
        self.vars.forget_field();
        self.focus_table(window, cx);
        cx.notify();
        if e.click_count == 2 {
            // The press would give the keyboard back to the table.
            window.prevent_default();
            self.name_in_table(Naming::Variable(id.into()), window, cx);
            return;
        }
        let picked = &mut self.vars.picked;
        if e.modifiers.shift {
            let anchor = picked.first().cloned().and_then(|a| self.row_of(&a)).unwrap_or(i);
            let range = &self.vars.rows[anchor.min(i)..=anchor.max(i)];
            let mut ids: Vec<String> = range.iter().filter_map(|r| if let Row::Variable { id, .. } = r { Some(id.clone()) } else { None }).collect();
            if anchor > i {
                ids.reverse();
            }
            self.vars.picked = ids;
            return;
        }
        if ui::secondary(&e.modifiers) {
            match picked.iter().position(|p| p == id) {
                Some(at) => drop(picked.remove(at)),
                None => picked.push(id.into()),
            }
            return;
        }
        if !picked.iter().any(|p| p == id) {
            *picked = vec![id.into()];
        }
        let id = id.to_string();
        self.pull(e.position, move |this, pull, step, cx| {
            // Found variables do not show where they are, so nothing can be put between them.
            let still = !this.search_text(Key::VarSearch, cx).trim().is_empty();
            match step {
                Step::Move if !still => {
                    let to = this.landing_at(pull.at);
                    if to != this.vars.landing {
                        this.vars.landing = to;
                        cx.notify();
                    }
                }
                Step::Move => {}
                Step::Drop if !pull.moved => this.vars.picked = vec![id.clone()],
                Step::Drop => {
                    if let Some(to) = this.vars.landing.take() {
                        this.land(to, cx);
                    }
                }
                Step::Cancel => this.vars.landing = None,
            }
        });
    }

    fn landing_at(&self, at: Point<Pixels>) -> Option<Landing> {
        let state = self.vars.scroll.0.borrow();
        let bounds = state.base_handle.bounds();
        if !bounds.contains(&at) {
            return None;
        }
        let y = f32::from(at.y - bounds.top() - state.base_handle.offset().y) / ROW;
        let row = (y.max(0.) as usize).min(self.vars.rows.len().checked_sub(1)?);
        let below = y - row as f32 > 0.5;
        match &self.vars.rows[row] {
            Row::Variable { id, .. } if self.vars.picked.contains(id) => None,
            _ => Some(Landing { row, below }),
        }
    }

    fn land(&mut self, to: Landing, cx: &mut Context<Self>) {
        let Some(coll) = self.open_collection().map(|c| c.id.clone()) else { return };
        let ids: Vec<String> = self.ed.variables_in(&coll).iter().map(|v| v.id.clone()).filter(|id| self.vars.picked.contains(id)).collect();
        match self.vars.rows.get(to.row).cloned() {
            Some(Row::Variable { id, .. }) => self.put_variables(&ids, &id, to.below, cx),
            Some(Row::Folder { path, .. }) => {
                self.settle(cx);
                let named: Vec<(String, String)> =
                    ids.iter().filter_map(|id| Some((id.clone(), format!("{path}/{}", leaf(&self.ed.doc.variables.get(id)?.name))))).collect();
                let done = self.ed.one_step(|ed| {
                    named.iter().try_for_each(|(id, name)| {
                        let stays = ed.doc.variables.get(id).is_some_and(|v| v.name == *name);
                        if stays { Ok(()) } else { ed.rename_variable(id, name) }
                    })
                });
                self.check(done, cx);
            }
            None => {}
        }
    }

    fn table_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Keys that a field of the table lets through are not meant for the rows.
        if !self.vars.focus.as_ref().is_some_and(|f| f.is_focused(window)) {
            return;
        }
        let keys = &e.keystroke.modifiers;
        let list: Vec<String> = self.vars.rows.iter().filter_map(|r| if let Row::Variable { id, .. } = r { Some(id.clone()) } else { None }).collect();
        let now = self.vars.picked.last().and_then(|id| list.iter().position(|l| l == id));
        match e.keystroke.key.as_str() {
            "up" | "down" if keys.alt => self.shift_picked(e.keystroke.key == "up", cx),
            step @ ("up" | "down") if !list.is_empty() => {
                let at = match (now, step) {
                    (None, "down") => 0,
                    (None, _) => list.len() - 1,
                    (Some(at), "down") => (at + 1).min(list.len() - 1),
                    (Some(at), _) => at.saturating_sub(1),
                };
                if keys.shift {
                    self.vars.picked.retain(|p| *p != list[at]);
                } else {
                    self.vars.picked.clear();
                }
                self.vars.picked.push(list[at].clone());
                self.scroll_to(&list[at]);
            }
            "enter" => {
                let mode = self.open_collection().map(|c| c.default_mode.clone());
                if let (Some(at), Some(mode)) = (now, mode) {
                    let row = self.row_of(&list[at]).unwrap_or(0);
                    let state = self.vars.scroll.0.borrow();
                    let top = state.base_handle.bounds().top() + state.base_handle.offset().y + px(row as f32 * ROW + 24.);
                    drop(state);
                    self.open_value((list[at].clone(), mode), gpui::point(px(NAME), top), window, cx);
                }
            }
            "f2" => {
                if let Some(at) = now {
                    self.name_in_table(Naming::Variable(list[at].clone()), window, cx);
                }
            }
            "delete" | "backspace" => self.delete_picked(cx),
            "d" if ui::secondary(keys) => self.duplicate_picked(cx),
            "escape" => {
                if self.picker.take().is_none() && std::mem::take(&mut self.vars.picked).is_empty() {
                    window.focus(&self.focus, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_make_a_tree_and_fold() {
        let mut ed = vouy_design_core::Editor::blank("T");
        let c = ed.add_variable_collection("C").unwrap();
        for name in ["Brand/Main", "Base", "Text/Deep/One", "Brand/Second", "Text/Two"] {
            ed.add_variable(&c, name, VariableKind::Number, None).unwrap();
        }
        let shown = |closed: &[&str]| {
            let closed: HashSet<String> = closed.iter().map(|s| s.to_string()).collect();
            let rows = table_rows(&ed.variables_in(&c), &closed);
            let name = |r: &Row| match r {
                Row::Folder { path, depth } => format!("{depth}[{path}]"),
                Row::Variable { id, depth } => format!("{depth}{}", ed.doc.variables[id].name),
            };
            rows.iter().map(name).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(shown(&[]), "0Base 0[Brand] 1Brand/Main 1Brand/Second 0[Text] 1Text/Two 1[Text/Deep] 2Text/Deep/One");
        assert_eq!(shown(&["Brand", "Text"]), "0Base 0[Brand] 0[Text]");
    }
}
