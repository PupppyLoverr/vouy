//! The tabs in the strip over the page. The shell holds the place, the way back
//! and the way forward of the tab that is open; the others wait here.

use crate::commands::keys_for;
use crate::icons;
use crate::kit::{ICONS, IconBtn, Item, Txt, context, dotted_ring, focus_ring, menu, menu_line, progress_ring, touch};
use crate::parts::{named, project_share};
use crate::route::{AgentPlace, Part, Place, Route, Section, icon_of};
use crate::shell::{Cmd, Shell};
use crate::theme::theme;
use core_model::projects::Tint;
use core_model::tasks::TaskView;
use core_model::{Ref, RefKind, Workspace};
use eframe::egui;
use egui::{
    Color32, CornerRadius, DragAndDrop, EventFilter, Id, Key, Modifiers, Painter, Popup, Pos2, Rect, Role, Sense,
    Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};
use jiff::civil::Date;
use serde_json::{Value, json};

/// How many tabs that were closed can be opened again.
const CLOSED: usize = 20;
const WIDEST: f32 = 200.0;
const LEAST: f32 = 96.0;
const HEIGHT: f32 = 28.0;
const GAP: f32 = 2.0;
/// The room for "New tab".
const PLUS: f32 = 30.0;
/// The room for the button with the tabs that do not fit.
const MORE: f32 = 72.0;
/// The least room for one tab and the buttons after it.
pub const NEED: f32 = LEAST + GAP + MORE + PLUS;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trail {
    pub back: Vec<Route>,
    pub forward: Vec<Route>,
}

#[derive(Clone, Debug)]
struct Tab {
    /// Stays the same while the tab is open, also when it is moved.
    key: u64,
    route: Route,
    trail: Trail,
}

pub struct Tabs {
    list: Vec<Tab>,
    active: usize,
    closed: Vec<Tab>,
    next: u64,
    /// How they were written last.
    saved: Value,
}

impl Tabs {
    /// The tabs of the last time, and where the app begins.
    pub fn read(ws: &Workspace, exists: impl Fn(&Route) -> bool) -> (Self, Route) {
        let resume = ws.state("resume").and_then(Value::as_bool).unwrap_or(false);
        let mut routes = Vec::new();
        let mut active = 0;
        if let Some(saved) = ws.state("tabs") {
            let list = saved.get("tabs").and_then(Value::as_array);
            let read = |tab: &Value| tab.get("route").and_then(Route::read).map(one_today).filter(&exists);
            routes.extend(list.into_iter().flatten().map(|tab| read(tab).unwrap_or(Route::Home(None))));
            active = saved.get("active").and_then(Value::as_u64).unwrap_or(0) as usize;
        } else if resume {
            routes.extend(before_tabs(ws).filter(&exists));
        }
        if !resume {
            active = routes.iter().position(|route| *route == Route::Home(None)).unwrap_or_else(|| {
                routes.insert(0, Route::Home(None));
                0
            });
        }
        if routes.is_empty() {
            routes.push(Route::Home(None));
        }
        let active = active.min(routes.len() - 1);
        let route = routes[active].clone();
        let next = routes.len() as u64;
        let list = (0..).zip(routes).map(|(key, route)| Tab { key, route, trail: Trail::default() }).collect();
        (Self { list, active, closed: Vec::new(), next, saved: Value::Null }, route)
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    /// A number for the tab that is open, which no other tab gets.
    pub fn key(&self) -> u64 {
        self.list[self.active].key
    }
}

/// The page of today was in two places once.
fn one_today(route: Route) -> Route {
    if route == Route::Tasks(TaskView::Today) { Route::Home(None) } else { route }
}

/// What was open when the app had no tabs yet.
fn before_tabs(ws: &Workspace) -> Option<Route> {
    let open = ws.state("open").and_then(|open| serde_json::from_value::<Ref>(open.clone()).ok());
    open.as_ref().and_then(Route::of).or_else(|| {
        core_model::pages::Shelf::ALL.into_iter().find_map(|shelf| {
            let folder = ws.state(&format!("{} folder", shelf.folder()))?.as_str().filter(|f| !f.is_empty())?;
            Some(Route::Shelf(shelf, Place::folder(folder)))
        })
    })
}

impl Shell {
    fn put_tab_away(&mut self) {
        let trail = std::mem::take(&mut self.trail);
        let tab = &mut self.tabs.list[self.tabs.active];
        (tab.route, tab.trail) = (self.route.clone(), trail);
    }

    fn take_tab(&mut self, at: usize) {
        self.tabs.active = at.min(self.tabs.list.len() - 1);
        let tab = &mut self.tabs.list[self.tabs.active];
        self.trail = std::mem::take(&mut tab.trail);
        self.route = tab.route.clone();
        if !self.exists(&self.route) {
            self.route = Route::Home(None);
        }
        self.arrived();
    }

    pub fn show_tab(&mut self, at: usize) {
        if at != self.tabs.active && at < self.tabs.list.len() {
            self.put_tab_away();
            self.take_tab(at);
        }
    }

    /// Opens a tab after the one that is shown.
    pub fn open_tab(&mut self, route: Route) {
        self.put_tab_away();
        self.tabs.next += 1;
        let tab = Tab { key: self.tabs.next, route, trail: Trail::default() };
        let at = self.tabs.active + 1;
        self.tabs.list.insert(at, tab);
        self.take_tab(at);
    }

    /// The tab `by` places further, around the ends.
    pub fn step_tab(&mut self, by: isize) {
        let count = self.tabs.list.len() as isize;
        self.show_tab((self.tabs.active as isize + by).rem_euclid(count) as usize);
    }

    pub fn close_tab(&mut self, at: usize) {
        if at >= self.tabs.list.len() {
            return;
        }
        self.put_tab_away();
        let tab = self.tabs.list.remove(at);
        self.tabs.closed.push(tab);
        if self.tabs.closed.len() > CLOSED {
            self.tabs.closed.remove(0);
        }
        if self.tabs.list.is_empty() {
            self.tabs.next += 1;
            self.tabs.list.push(Tab { key: self.tabs.next, route: Route::Home(None), trail: Trail::default() });
        }
        let active = self.tabs.active;
        self.take_tab(if at < active { active - 1 } else { active });
    }

    pub fn close_this_tab(&mut self) {
        self.close_tab(self.tabs.active);
    }

    pub fn close_other_tabs(&mut self, at: usize) {
        let Some(key) = self.tabs.list.get(at).map(|tab| tab.key) else { return };
        while let Some(other) = self.tabs.list.iter().rposition(|tab| tab.key != key) {
            self.close_tab(other);
        }
    }

    pub fn can_reopen_tab(&self) -> bool {
        !self.tabs.closed.is_empty()
    }

    /// Brings back the tab that was closed last, with its way back.
    pub fn reopen_tab(&mut self) {
        while let Some(tab) = self.tabs.closed.pop() {
            if self.exists(&tab.route) {
                self.open_tab(tab.route);
                self.trail = tab.trail;
                return;
            }
        }
    }

    /// The tab that shows a place, unless it is the one that is open.
    pub fn tab_of(&self, route: &Route) -> Option<usize> {
        let others = self.tabs.list.iter().enumerate().filter(|(at, _)| *at != self.tabs.active);
        others.map(|(at, tab)| (at, &tab.route)).find(|(_, shown)| *shown == route).map(|(at, _)| at)
    }

    /// Sends the tabs whose thing is gone to the list it was in.
    pub fn leave_gone(&mut self, gone: &[Ref]) {
        for at in 0..self.tabs.list.len() {
            let route = &self.tabs.list[at].route;
            if at != self.tabs.active && !self.exists(route) {
                self.tabs.list[at].route = list_of(route, gone);
            }
        }
    }

    fn move_tab(&mut self, from: usize, to: usize) {
        let active = self.tabs.key();
        let tab = self.tabs.list.remove(from);
        self.tabs.list.insert(to, tab);
        self.tabs.active = self.tabs.list.iter().position(|tab| tab.key == active).unwrap_or(0);
    }

    fn written_tabs(&self) -> Value {
        let active = self.tabs.active;
        let routes = (0..).zip(&self.tabs.list).map(|(at, tab)| if at == active { &self.route } else { &tab.route });
        let tabs: Vec<Value> =
            routes.map(|route| json!({"route": route.write(), "title": self.title_of_route(route)})).collect();
        json!({"tabs": tabs, "active": active})
    }

    /// Writes the tabs down when they changed since the start. A window where
    /// nobody went anywhere writes nothing.
    pub fn save_tabs(&mut self) {
        let now = self.written_tabs();
        if self.tabs.saved.is_null() {
            self.tabs.saved = now;
        } else if self.tabs.saved != now {
            self.ws.set_state("tabs", now.clone());
            self.tabs.saved = now;
        }
    }

    // What a place is called and how it looks

    pub fn title_of_route(&self, route: &Route) -> String {
        let of = |kind, id: &core_model::Id| {
            self.name_of(&Ref::new(kind, id.clone())).map_or(String::new(), |title| named(&title).to_string())
        };
        match route {
            Route::Home(None) => "Today".into(),
            Route::Home(Some(day)) => self.day_title(*day),
            Route::Journal(None) => "Journal".into(),
            Route::Journal(Some(day)) => format!("Journal, {}", self.day_title(*day)),
            Route::Tasks(view) => match view {
                TaskView::Today => "Tasks for today".into(),
                TaskView::Inbox => "Inbox".into(),
                TaskView::Upcoming => "Upcoming".into(),
                TaskView::Someday => "Someday".into(),
                TaskView::All => "All tasks".into(),
                TaskView::Completed => "Completed".into(),
                TaskView::Project(id) => of(RefKind::Project, id),
                TaskView::Tag(tag) => format!("#{tag}"),
            },
            Route::Shelf(_, Place::Folder(folder)) => folder.rsplit('/').next().unwrap_or_default().into(),
            Route::Shelf(_, Place::View(view)) => view.clone(),
            Route::Shelf(shelf, Place::Pinned) => format!("Pinned {}", shelf.folder()),
            Route::Page(id) => of(RefKind::Note, id),
            Route::Canvas(id) => of(RefKind::Canvas, id),
            Route::Project(id, _) => of(RefKind::Project, id),
            Route::Agents(AgentPlace::One(name)) => name.clone(),
            Route::Settings(part) if *part != Part::General => part.label().into(),
            _ => self.section_of(route).label().into(),
        }
    }

    fn day_title(&self, day: Date) -> String {
        if day == self.today { "Today".into() } else { day.strftime("%-d %B").to_string() }
    }

    /// The icon of a thing, which may have one of its own.
    pub fn sign(&self, target: &Ref) -> Sign {
        let mut sign = Sign::icon(icon_of(target.kind));
        match target.kind {
            RefKind::Note | RefKind::Document => {
                if let Some((icon, tint)) = self.ws.pages.get(&target.id).and_then(|page| page.icon()) {
                    sign.icon = ICONS.into_iter().find(|name| *name == icon).unwrap_or(sign.icon);
                    sign.tint = tint;
                }
            }
            RefKind::Project => {
                if let Some(project) = self.ws.projects.get(&target.id) {
                    sign.tint = Some(project.color);
                    let share = project_share(self, &target.id).unwrap_or(0.0);
                    sign.ring = Some(if project.is_later() { Ring::Dotted } else { Ring::Share(share) });
                    if let Some(icon) = project.icon().and_then(|icon| ICONS.into_iter().find(|name| *name == icon)) {
                        (sign.icon, sign.ring) = (icon, None);
                    }
                }
            }
            RefKind::Event => sign.tint = self.ws.events.get(&target.id).map(|event| event.color),
            RefKind::Task | RefKind::Canvas => {}
        }
        sign
    }

    pub fn sign_of_route(&self, route: &Route) -> Sign {
        let icon = match route {
            Route::Page(id) => {
                let kind = self.ws.pages.get(id).map_or(RefKind::Note, |page| page.shelf.kind());
                return self.sign(&Ref::new(kind, id.clone()));
            }
            Route::Project(id, _) | Route::Tasks(TaskView::Project(id)) => {
                return self.sign(&Ref::new(RefKind::Project, id.clone()));
            }
            Route::Home(_) => "today",
            Route::Journal(_) => "journal",
            Route::Tasks(TaskView::Inbox) => "inbox",
            Route::Tasks(TaskView::Upcoming) => "upcoming",
            Route::Tasks(TaskView::Someday) => "someday",
            Route::Tasks(TaskView::Completed) => "done",
            Route::Tasks(TaskView::Tag(_)) => "tag",
            Route::Shelf(_, Place::Pinned) => "pin",
            Route::Shelf(_, Place::Folder(_)) => "folder",
            Route::Settings(part) => part.icon(),
            _ => self.section_of(route).icon(),
        };
        Sign::icon(icon)
    }
}

/// The list that a thing was in.
pub fn list_of(route: &Route, gone: &[Ref]) -> Route {
    let was = |id: &core_model::Id| gone.iter().find(|thing| thing.id == *id).map(|thing| thing.kind);
    match route {
        Route::Page(id) if was(id) == Some(RefKind::Document) => Section::Documents.route(),
        Route::Page(_) => Section::Notes.route(),
        Route::Canvas(_) => Section::Canvas.route(),
        Route::Project(..) => Section::Projects.route(),
        _ => Section::Tasks.route(),
    }
}

/// How a thing looks in front of its name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sign {
    pub icon: &'static str,
    pub tint: Option<Tint>,
    pub ring: Option<Ring>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ring {
    /// What of a project is done.
    Share(f32),
    /// The project is for later.
    Dotted,
}

impl Sign {
    pub fn icon(icon: &'static str) -> Self {
        Self { icon, tint: None, ring: None }
    }

    /// Its own color, if it has one.
    pub fn color(self) -> Option<Color32> {
        self.tint.map(|tint| theme().tint(tint).solid)
    }

    pub fn paint(self, painter: &Painter, center: Pos2, size: f32, ink: Color32) {
        let color = self.color().unwrap_or(ink);
        match self.ring {
            Some(Ring::Share(share)) => progress_ring(painter, center, size - 1.0, color, share),
            Some(Ring::Dotted) => dotted_ring(painter, center, size - 1.0, color),
            None => icons::paint(painter, self.icon, center, size, color, false),
        }
    }
}

// The strip

/// A tab that is pulled along the strip.
struct Pulled(u64);

/// Draws the tabs into the room of `rect` and returns where they end. `few`
/// shows only the open one, and the others in a menu.
pub fn show(ui: &mut Ui, shell: &mut Shell, rect: Rect, few: bool) -> f32 {
    let active = shell.tabs.active;
    let titles: Vec<String> = (0..shell.tabs.len())
        .map(|at| shell.title_of_route(if at == active { &shell.route } else { &shell.tabs.list[at].route }))
        .collect();
    let widths: Vec<f32> = titles.iter().enumerate().map(|(at, title)| natural(ui, title, at == active)).collect();
    let (shown, most) = fit(&widths, active, rect.width(), few);
    let hidden = titles.len() - shown.len();
    let menu_id = Id::unique("more tabs");
    let mut x = rect.min.x;
    let mut places = Vec::new();
    for at in shown {
        let least = if few { rect.width() - MORE } else { rect.width() };
        let place = Rect::from_min_size(
            pos2(x, rect.center().y - HEIGHT / 2.0),
            vec2(widths[at].min(most).min(least.max(LEAST)).round(), HEIGHT),
        );
        x = place.max.x + GAP;
        places.push((at, place));
    }
    let hub = few && hidden > 0;
    for (at, place) in &places {
        tab(ui, shell, *at, *place, &titles[*at], hub.then_some(menu_id));
    }
    pull(ui, shell, &places);
    if hidden > 0 {
        let label = if ui.ctx().content_rect().width() < crate::app::TINY {
            format!("+{hidden}")
        } else {
            format!("{hidden} more")
        };
        let words = Txt::detail(label).galley(ui, MORE);
        let place = Rect::from_min_size(pos2(x + 2.0, rect.center().y - 14.0), vec2(words.size().x + 12.0, HEIGHT));
        let response = ui.interact(place, menu_id, Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{hidden} more tabs")));
        ui.painter().rect_filled(place, CornerRadius::same(7), touch(&response));
        ui.painter().galley(place.center() - words.size() / 2.0, words, theme().faint);
        focus_ring(ui, &response, place, 7);
        menu(&response, 260.0, |ui| tabs_menu(ui, shell, &titles));
        x = place.max.x + GAP;
    }
    if few {
        return x;
    }
    let plus = Rect::from_min_size(pos2(x, rect.center().y - 14.0), vec2(28.0, 28.0));
    let mut child = ui.new_child(UiBuilder::new().id_salt("new tab").max_rect(plus));
    if IconBtn::new("plus", "New tab").sized(28.0, 15.0).show(&mut child).clicked() {
        new_tab(shell);
    }
    plus.max.x
}

fn new_tab(shell: &mut Shell) {
    shell.run(Cmd::OpenTab(Route::Home(None)));
}

fn natural(ui: &Ui, title: &str, on: bool) -> f32 {
    let words = Txt::new(title).size(13.0).one_line();
    let words = if on { words.medium() } else { words };
    let cross = if on { 19.0 } else { 0.0 };
    (words.galley(ui, WIDEST).size().x + 41.0 + cross).ceil().min(WIDEST)
}

/// Which tabs are drawn, and how wide they get at most.
fn fit(widths: &[f32], active: usize, room: f32, few: bool) -> (Vec<usize>, f32) {
    if few {
        return (vec![active], WIDEST);
    }
    let all: Vec<usize> = (0..widths.len()).collect();
    let room = room - PLUS;
    let gaps = |count: usize| GAP * count as f32;
    let total = |most: f32| widths.iter().map(|w| w.min(most)).sum::<f32>() + gaps(widths.len());
    if total(WIDEST) <= room {
        return (all, WIDEST);
    }
    if total(LEAST) <= room {
        let (mut low, mut high) = (LEAST, WIDEST);
        for _ in 0..12 {
            let middle = (low + high) / 2.0;
            if total(middle) <= room { low = middle } else { high = middle }
        }
        return (all, low);
    }
    let count = (((room - MORE) / (LEAST + GAP)) as usize).clamp(1, widths.len());
    let first = (active + 1).saturating_sub(count);
    ((first..first + count).collect(), LEAST)
}

/// `hub` is the menu that a click opens when only this tab is drawn.
fn tab(ui: &mut Ui, shell: &mut Shell, at: usize, rect: Rect, title: &str, hub: Option<Id>) {
    let t = theme();
    let on = at == shell.tabs.active;
    let (key, route) = (shell.tabs.list[at].key, shell.tabs.list[at].route.clone());
    let sign = shell.sign_of_route(if on { &shell.route } else { &route });
    // The tabs are one stop for the keyboard, and the arrows go through them.
    let sense = if on { Sense::click_and_drag() } else { Sense::CLICK | Sense::DRAG };
    let id = Id::unique(("tab", key));
    let response = ui.interact(rect, id, sense);
    response.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, title));
    let round = CornerRadius::same(7);
    if on {
        ui.painter().rect_filled(rect, round, t.canvas);
        ui.painter().rect_stroke(rect, round, Stroke::new(1.0, t.line), StrokeKind::Outside);
    } else {
        ui.painter().rect_filled(rect, round, touch(&response));
    }
    let y = rect.center().y;
    let over = ui.rect_contains_pointer(rect);
    let ink = if on || over { t.text } else { t.muted };
    let cross = if on {
        Rect::from_center_size(pos2(rect.max.x - 15.0, y), vec2(20.0, 20.0))
    } else {
        Rect::from_center_size(pos2(rect.min.x + 17.0, y), vec2(20.0, 20.0))
    };
    let mut end = rect.max.x - 10.0;
    if on {
        end = cross.min.x - 1.0;
    }
    if hub.is_some() {
        icons::paint(ui.painter(), "chevron-down", cross.center(), 12.0, t.faint, false);
    }
    if on || !over {
        sign.paint(ui.painter(), pos2(rect.min.x + 17.0, y), 14.0, ink);
    }
    if hub.is_none() && (on || over) {
        let close = ui.interact(cross, id.with("close"), if on { Sense::click() } else { Sense::CLICK });
        close.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Close {title}")));
        ui.painter().rect_filled(cross, CornerRadius::same(5), touch(&close));
        let ink = if close.hovered() { t.text } else { t.faint };
        icons::paint(ui.painter(), "close", cross.center(), 12.0, ink, false);
        focus_ring(ui, &close, cross, 5);
        if close.clicked() {
            shell.run(Cmd::CloseTabAt(at));
        }
    }
    let words = Txt::new(title).size(13.0).line(18.0).color(ink).one_line();
    let words = if on { words.medium() } else { words };
    words.paint_in(ui, Rect::from_min_max(pos2(rect.min.x + 31.0, rect.min.y), pos2(end, rect.max.y)));
    focus_ring(ui, &response, rect, 7);
    if response.has_focus() {
        keys(ui, shell, id, at);
    }
    if response.drag_started() {
        DragAndDrop::set_payload(ui.ctx(), Pulled(key));
    }
    if response.clicked() {
        match hub {
            Some(menu) => Popup::toggle_id(ui.ctx(), menu.with("popup")),
            None if !on => shell.run(Cmd::ShowTab(at)),
            None => {}
        }
    }
    if response.middle_clicked() {
        shell.run(Cmd::CloseTabAt(at));
    }
    context(&response, 290.0, |ui| tab_menu(ui, shell, at));
}

fn keys(ui: &Ui, shell: &mut Shell, id: Id, at: usize) {
    let filter = EventFilter { horizontal_arrows: true, ..Default::default() };
    ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
    let pressed = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
    let count = shell.tabs.len();
    let to = if pressed(Key::ArrowRight) {
        (at + 1).min(count - 1)
    } else if pressed(Key::ArrowLeft) {
        at.saturating_sub(1)
    } else {
        at
    };
    if to != at {
        ui.memory_mut(|m| m.request_focus(Id::unique(("tab", shell.tabs.list[to].key))));
        shell.run(Cmd::ShowTab(to));
    } else if pressed(Key::Delete) {
        shell.run(Cmd::CloseTabAt(at));
    }
}

fn tab_menu(ui: &mut Ui, shell: &mut Shell, at: usize) {
    if Item::new("Close").icon("close").keys(keys_for(&Cmd::CloseTab)).show(ui) {
        shell.run(Cmd::CloseTabAt(at));
    }
    if Item::new("Close others").enabled(shell.tabs.len() > 1).show(ui) {
        shell.run(Cmd::CloseOtherTabs(at));
    }
    menu_line(ui);
    let again = Item::new("Open the closed tab again").keys(keys_for(&Cmd::ReopenTab));
    if again.enabled(shell.can_reopen_tab()).show(ui) {
        shell.run(Cmd::ReopenTab);
    }
}

fn tabs_menu(ui: &mut Ui, shell: &mut Shell, titles: &[String]) {
    for (at, title) in titles.iter().enumerate() {
        let on = at == shell.tabs.active;
        let sign = shell.sign_of_route(if on { &shell.route } else { &shell.tabs.list[at].route });
        if Item::new(title).icon(sign.icon).checked(on).show(ui) {
            shell.run(Cmd::ShowTab(at));
        }
    }
    menu_line(ui);
    if Item::new("New tab").icon("plus").show(ui) {
        new_tab(shell);
    }
    if Item::new("Close this tab").icon("close").keys(keys_for(&Cmd::CloseTab)).show(ui) {
        shell.run(Cmd::CloseTab);
    }
}

/// Lets a pulled tab change places with the one it is over.
fn pull(ui: &Ui, shell: &mut Shell, places: &[(usize, Rect)]) {
    let Some(pulled) = DragAndDrop::payload::<Pulled>(ui.ctx()) else { return };
    let Some(at) = ui.input(|i| i.pointer.latest_pos()) else { return };
    let Some(from) = shell.tabs.list.iter().position(|tab| tab.key == pulled.0) else { return };
    let Some((_, own)) = places.iter().find(|(tab, _)| *tab == from) else { return };
    let past = |(tab, place): &&(usize, Rect)| {
        // The middle of the place it would then have, so that two tabs of
        // different widths do not go back and forth.
        *tab > from && at.x > place.max.x - own.width() / 2.0 || *tab < from && at.x < place.min.x + own.width() / 2.0
    };
    let to = if at.x > own.center().x { places.iter().rev().find(past) } else { places.iter().find(past) };
    if let Some((to, _)) = to {
        shell.move_tab(from, *to);
        ui.ctx().request_repaint();
    }
}

/// Where the page is, for a window without tabs.
pub fn breadcrumb(ui: &mut Ui, shell: &mut Shell, rect: Rect) {
    let mut ways = vec![shell.section().route()];
    if let Route::Page(id) = &shell.route
        && let Some(page) = shell.ws.pages.get(id)
    {
        let mut folder = String::new();
        for name in page.folder.split('/').filter(|name| !name.is_empty()) {
            folder = if folder.is_empty() { name.into() } else { format!("{folder}/{name}") };
            ways.push(Route::Shelf(page.shelf, Place::folder(folder.clone())));
        }
    }
    ways.retain(|way| *way != shell.route);
    let mut names: Vec<String> = ways.iter().map(|way| shell.title_of_route(way)).collect();
    if let Some(first) = names.first_mut() {
        *first = shell.section().label().into();
    }
    names.push(shell.title_of_route(&shell.route));
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    let mut child = ui.new_child(UiBuilder::new().id_salt("breadcrumb").max_rect(rect).layout(layout));
    if let Some(up) = crate::views::path(&mut child, &names) {
        shell.run(Cmd::Go(ways[up].clone()));
    }
}
