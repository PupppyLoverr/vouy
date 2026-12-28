use super::{Btn, Txt, focus_ring, row_ring, touch};
use crate::icons;
use crate::theme::{Level, lift, theme};
use core_model::projects::Tint;
use eframe::egui;
use egui::{
    Align, Color32, CornerRadius, EventFilter, Id, Key, Layout, Modifiers, PanelState, Rect, Response, Role,
    ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};

/// A line of a list: a rounded area that lights up, with the parts laid out
/// from left to right on top of it. Parts can be clicked on their own.
pub struct Row<'a> {
    id: Id,
    label: &'a str,
    height: f32,
    pad: f32,
    radius: u8,
    selected: bool,
    joined: [bool; 2],
    drag: bool,
    ruled: Option<f32>,
}

impl<'a> Row<'a> {
    /// `id` must come from the thing the row shows. `label` is what a screen
    /// reader says.
    pub fn new(id: impl std::hash::Hash, label: &'a str) -> Self {
        Self {
            id: Id::unique(("row", egui::util::hash(id))),
            label,
            height: 32.0,
            pad: 10.0,
            radius: 7,
            selected: false,
            joined: [false; 2],
            drag: false,
            ruled: None,
        }
    }

    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    pub fn pad(mut self, pad: f32) -> Self {
        self.pad = pad;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Whether the rows above and below are selected too, so that the fills of
    /// neighbors make one shape.
    pub fn joined(mut self, joined: [bool; 2]) -> Self {
        self.joined = joined;
        self
    }

    /// Can also be dragged.
    pub fn drag(mut self) -> Self {
        self.drag = true;
        self
    }

    /// A hairline under the row, which begins `inset` points after its edge,
    /// where the text does. It makes room for the fill of a row that lights up.
    pub fn ruled(mut self, inset: f32) -> Self {
        self.ruled = Some(inset);
        self
    }

    pub fn id(&self) -> Id {
        self.id
    }

    /// `add` gets whether the pointer is on the row, to show its tools.
    pub fn show(self, ui: &mut Ui, add: impl FnOnce(&mut Ui, bool)) -> Response {
        let t = theme();
        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), self.height));
        let sense = super::walk_sense(ui.ctx(), self.id, self.selected);
        let sense = if self.drag { sense | Sense::DRAG } else { sense };
        let response = ui.interact(rect, self.id, sense);
        response.widget_info(|| WidgetInfo::selected(Role::ListItem, true, self.selected, self.label));
        if !ui.is_rect_visible(rect) && !response.has_focus() {
            return response;
        }
        let over = ui.rect_contains_pointer(rect) && ui.is_enabled();
        let [top, bottom] = self.joined.map(|joined| if joined && self.selected { 0 } else { self.radius });
        let round = CornerRadius { nw: top, ne: top, sw: bottom, se: bottom };
        if self.selected {
            ui.painter().rect_filled(rect, round, t.picked);
        } else {
            ui.painter().rect_filled(rect, round, row_fill(ui, &response));
        }
        if let Some(inset) = self.ruled
            && !self.selected
            && !over
            && !ui.rect_contains_pointer(rect.translate(vec2(0.0, self.height + ui.spacing().item_spacing.y)))
        {
            let x = rect.min.x + inset..=rect.max.x - self.pad;
            ui.painter().hline(x, rect.max.y - 0.5, Stroke::new(1.0, t.line));
        }
        row_ring(ui, &response, rect, self.radius);
        let inner = rect.shrink2(vec2(self.pad, 0.0));
        let layout = Layout::left_to_right(Align::Center);
        let mut child = ui.new_child(UiBuilder::new().id_salt(self.id).max_rect(inner).layout(layout));
        child.set_clip_rect(rect.intersect(ui.clip_rect()));
        add(&mut child, over || response.has_focus());
        response
    }
}

/// The fill of a row that is not chosen.
pub fn row_fill(ui: &Ui, row: &Response) -> Color32 {
    let over = ui.rect_contains_pointer(row.rect) && ui.is_enabled();
    let warm = super::warmth(ui.ctx(), row.id, over);
    if row.is_pointer_button_down_on() { theme().press } else { theme().hover.gamma_multiply(warm) }
}

/// Puts things at the right end of a line, the last one first.
pub fn right<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.with_layout(Layout::right_to_left(Align::Center), add).inner
}

/// The space left of a centered column of at most `most` points, and its width.
pub fn centered(room: f32, most: f32) -> (f32, f32) {
    let pad = match room {
        room if room < NARROW => side(room),
        room if room < 760.0 => 24.0,
        _ => 40.0,
    };
    let width = (room - pad * 2.0).min(most).floor();
    (((room - width) / 2.0).round(), width)
}

/// Content in a centered column.
pub fn lane<R>(ui: &mut Ui, most: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let (side, width) = centered(ui.available_width(), most);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(side);
        ui.vertical(|ui| {
            ui.set_width(width);
            add(ui)
        })
        .inner
    })
    .inner
}

/// A page that scrolls, with its content in a centered column.
pub fn column<R>(ui: &mut Ui, id: impl std::hash::Hash, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    scroll(ui, id, |ui| lane(ui, width, add))
}

pub fn scroll<R>(ui: &mut Ui, id: impl std::hash::Hash, add: impl FnOnce(&mut Ui) -> R) -> R {
    let shown = ScrollArea::vertical().id_salt(egui::util::hash(id)).auto_shrink(false).show(ui, add);
    let (rect, gone) = (shown.inner_rect, shown.state.clamped_offset().y);
    if gone > 0.0 && (rect.min.y - BAR_END).abs() < 1.0 {
        under_bar(ui, rect, gone);
    }
    shown.inner
}

/// The space over the large title of a page.
pub const TITLE_TOP: f32 = 10.0;

/// Where the bar over the page ends.
const BAR_END: f32 = 40.0 + BAR;
const UNDER_BAR: f32 = 24.0;

/// What scrolls fades out under the bar, in place of a line.
pub fn under_bar(ui: &Ui, page: Rect, gone: f32) {
    let color = theme().canvas.gamma_multiply((gone / UNDER_BAR).min(1.0));
    // The scroll bar stays in front.
    let rect = Rect::from_min_size(page.min, vec2(page.width() - 10.0, UNDER_BAR.min(page.height())));
    super::paint_bands(ui.painter(), rect, &[(0.0, color), (1.0, Color32::TRANSPARENT)]);
}

/// How far an arrow key moves the edge of a side panel.
const EDGE_STEP: f32 = 16.0;

/// The corners of a sheet.
pub const SHEET: u8 = 10;

/// `sheet` with corners of its own, for one that ends at the window.
pub fn sheet_with<R>(ui: &mut Ui, rect: Rect, radius: CornerRadius, id: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let t = theme();
    ui.painter().rect_filled(rect, radius, t.canvas);
    let mut child = ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    let inner = add(&mut child);
    crate::chrome::round_corners(ui.painter(), rect, radius, t.sidebar);
    ui.painter().rect_stroke(rect, radius, lift(&t, Level::One).edge, StrokeKind::Outside);
    inner
}

/// Shows when the keyboard is on the edge of a side panel, and lets the arrows
/// move it. `id` is what the panel was made with.
pub fn edge(ui: &Ui, id: &str, panel: Rect, on_right: bool) {
    let panel_id = ui.scope_id().with(Id::unique(id));
    let handle = panel_id.with("__resize");
    if !ui.memory(|m| m.has_focus(handle)) {
        return;
    }
    let filter = EventFilter { horizontal_arrows: true, ..EventFilter::default() };
    ui.memory_mut(|m| m.set_focus_lock_filter(handle, filter));
    let x = if on_right { panel.min.x } else { panel.max.x };
    ui.painter().vline(x, panel.y_range(), Stroke::new(3.0, theme().accent));
    let pressed = |key| ui.input_mut(|i| i.count_and_consume_key(Modifiers::NONE, key)) as f32;
    let step = (pressed(Key::ArrowRight) - pressed(Key::ArrowLeft)) * EDGE_STEP;
    if step != 0.0
        && let Some(mut state) = PanelState::load(ui.ctx(), panel_id)
    {
        let side = if on_right { &mut state.outer_rect.min.x } else { &mut state.outer_rect.max.x };
        *side += step;
        ui.data_mut(|d| d.insert_persisted(panel_id, state));
        ui.ctx().request_repaint();
    }
}

pub fn space(ui: &mut Ui, points: f32) {
    ui.add_space(points);
}

/// A hairline across the space there is.
pub fn line(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0, theme().line));
}

/// The name of a part of a page, with optional tools at the right.
pub fn section(ui: &mut Ui, label: &str, tools: impl FnOnce(&mut Ui)) {
    section_with(ui, label, "", tools);
}

/// `section` with a note after the name, such as how much is in the part.
pub fn section_with(ui: &mut Ui, label: &str, note: &str, tools: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 32.0), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_height(32.0);
        noted(ui, Txt::section(label), note);
        right(ui, tools);
    });
}

/// A title with a small note after it on the same baseline. The note is left
/// out when there is no room.
fn noted(ui: &mut Ui, title: Txt, note: &str) -> Response {
    let line = title.baseline(ui);
    let shown = title.show(ui);
    if note.is_empty() {
        return shown;
    }
    let note = Txt::detail(note).line(18.0);
    let galley = note.galley(ui, f32::INFINITY);
    let gap = (10.0 - ui.spacing().item_spacing.x).max(0.0);
    if galley.size().x + gap + 6.0 <= ui.available_width() {
        let base = shown.rect.min.y + line;
        let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + gap, 18.0), Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(Role::Label, true, note.text()));
        let at = pos2(rect.min.x + gap, base - super::baseline(&galley));
        ui.painter().galley(at, galley, theme().faint);
    }
    shown
}

/// A block of settings or facts, over the whole width.
pub fn group<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        add(ui)
    })
    .inner
}

/// A line of a group: a title, an explanation, and controls at the right. The
/// text gets the room that the controls leave. A hairline ends it.
pub fn group_row(ui: &mut Ui, title: &str, detail: &str, controls: impl FnOnce(&mut Ui)) {
    let width = ui.available_width();
    let id = ui.next_auto_id().with("controls");
    let before = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(80.0);
    let room_beside = |controls: f32| {
        let most = if controls > 0.0 { width * 0.72 } else { width };
        most.min(width - controls - 24.0).max(90.0)
    };
    let text = room_beside(before);
    let title = Txt::new(title).medium();
    let detail = Txt::new(detail).size(13.0).muted().line(19.0);
    let galleys = (title.galley(ui, text), detail.galley(ui, text));
    let has_detail = !galleys.1.text().is_empty();
    let content = galleys.0.size().y + if has_detail { galleys.1.size().y + 1.0 } else { 0.0 };
    let height = (content + 20.0).max(58.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.max.y - 0.5, Stroke::new(1.0, theme().line));
    response.widget_info(|| {
        let text =
            if has_detail { format!("{}. {}", galleys.0.text(), galleys.1.text()) } else { galleys.0.text().into() };
        WidgetInfo::labeled(Role::Label, true, text)
    });
    let top = rect.center().y - content / 2.0;
    let under = top + galleys.0.size().y + 1.0;
    ui.painter().galley(pos2(rect.min.x, top), galleys.0, theme().text);
    if has_detail {
        ui.painter().galley(pos2(rect.min.x, under), galleys.1, theme().muted);
    }
    let room = Rect::from_min_max(pos2(rect.min.x + text + 10.0, rect.min.y), rect.max);
    let layout = Layout::right_to_left(Align::Center);
    let mut child = ui.new_child(UiBuilder::new().max_rect(room).layout(layout));
    controls(&mut child);
    let taken = rect.max.x - child.min_rect().min.x;
    ui.data_mut(|d| d.insert_temp(id, taken));
    if (room_beside(taken) - text).abs() > 0.5 {
        ui.ctx().request_discard("the controls of a line changed their width");
    }
}

/// How high `empty` is with one line of words.
const EMPTY: f32 = 130.0;

/// The space over `empty`, which is the same in every view.
pub fn above_empty(ui: &mut Ui) {
    let whole = ui.ctx().content_rect().height();
    let room = ui.available_height();
    let room = if room.is_finite() { room.min(whole) } else { whole };
    ui.add_space((room * 0.42 - EMPTY / 2.0).clamp(8.0, 320.0));
}

fn sign(ui: &mut Ui, icon: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
    icons::paint(ui.painter(), icon, rect.center(), 24.0, theme().faint, false);
}

/// Words in the middle of the space there is.
pub fn in_the_middle(ui: &mut Ui, text: Txt, most: f32) {
    let width = ui.available_width().min(most);
    let mut job = text.job(width);
    job.halign = Align::Center;
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let (rect, response) = ui.allocate_exact_size(vec2(width, galley.size().y), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, text.text()));
    ui.painter().galley(rect.center_top(), galley, theme().text);
}

/// What a place shows when there is nothing in it yet. It always offers
/// something to do.
pub fn empty(ui: &mut Ui, icon: &str, title: &str, text: &str, action: Option<(&str, &str)>) -> bool {
    let mut clicked = false;
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        sign(ui, if icon.is_empty() { "inbox" } else { icon });
        ui.add_space(10.0);
        in_the_middle(ui, Txt::empty(title), 520.0);
        ui.add_space(3.0);
        in_the_middle(ui, Txt::new(text).muted(), 400.0);
        if let Some((icon, label)) = action {
            ui.add_space(14.0);
            clicked = Btn::secondary(label).icon(icon).show(ui).clicked();
        }
    });
    clicked
}

/// The height of the bar of a view.
pub const BAR: f32 = 44.0;
/// The height of the bar of a list, which has the title in it.
pub const LIST_BAR: f32 = 56.0;

fn bar(ui: &mut Ui, height: f32, pad: [f32; 2], left: impl FnOnce(&mut Ui), tools: impl FnOnce(&mut Ui)) {
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), height));
    let inner = Rect::from_min_max(rect.min + vec2(pad[0], 0.0), rect.max - vec2(pad[1], 0.0));
    let layout = Layout::left_to_right(Align::Center);
    let mut child = ui.new_child(UiBuilder::new().max_rect(inner).layout(layout));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    child.spacing_mut().item_spacing.x = 6.0;
    right(&mut child, |ui| {
        tools(ui);
        ui.with_layout(layout, left);
    });
}

/// The bar of a view: what `left` draws, and `tools` at the right, the last one
/// first.
pub fn view_bar(ui: &mut Ui, left: impl FnOnce(&mut Ui), tools: impl FnOnce(&mut Ui)) {
    bar(ui, BAR, [14.0, 10.0], left, tools);
}

/// Below this a sheet is one of a phone.
pub const NARROW: f32 = 560.0;

/// The space left and right of what a sheet of this width shows.
pub fn side(room: f32) -> f32 {
    if room < NARROW { 18.0 } else { 24.0 }
}

/// The bar of a list: its title and how much is in it, and `tools` at the right,
/// the last one first.
pub fn list_bar(ui: &mut Ui, title: &str, count: &str, tools: impl FnOnce(&mut Ui)) {
    let narrow = ui.available_width() < NARROW;
    let side = side(ui.available_width());
    let words = |ui: &mut Ui| {
        let (title, count) = (Txt::view(title).narrow(narrow), Txt::view_side(count));
        let line = title.baseline(ui);
        let shown = title.show(ui).rect;
        let count_line = count.baseline(ui);
        let galley = count.galley(ui, f32::INFINITY);
        if galley.size().x + 10.0 <= ui.max_rect().max.x - shown.max.x {
            let at = pos2(shown.max.x + 10.0, shown.min.y + line - count_line);
            let place = Rect::from_min_size(at, galley.size());
            let response = ui.interact(place, ui.next_auto_id(), Sense::hover());
            response.widget_info(|| WidgetInfo::labeled(Role::Label, true, count.text()));
            ui.painter().galley(at, galley, theme().faint);
        }
    };
    bar(ui, LIST_BAR, [side, 14.0], words, tools);
}

/// The head of a group in a list. `folded` is there when a click folds the
/// group: then the second result says that it was clicked. `tools` stand at the
/// right, the last one first.
pub fn list_head(ui: &mut Ui, title: &str, note: &str, folded: Option<bool>, tools: impl FnOnce(&mut Ui)) -> bool {
    ui.add_space(14.0);
    let t = theme();
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 32.0));
    let name = if folded == Some(true) { Txt::new(title).muted() } else { Txt::section(title) };
    let name = name.one_line().galley(ui, rect.width() * 0.7);
    let note = Txt::detail(note).galley(ui, 200.0);
    let words = Rect::from_min_size(rect.min, vec2(name.size().x + note.size().x + 48.0, rect.height()));
    let sense = if folded.is_some() { Sense::click() } else { Sense::hover() };
    let response = ui.interact(words, ui.scope_id().with(("head", title)), sense);
    let spoken = if note.text().is_empty() { title.to_string() } else { format!("{title}, {}", note.text()) };
    response.widget_info(|| {
        let role = if folded.is_some() { Role::Button } else { Role::Label };
        let mut info = WidgetInfo::labeled(role, true, &spoken);
        info.selected = folded.map(|folded| !folded);
        info
    });
    let y = rect.center().y;
    let mut x = rect.min.x + 10.0;
    ui.painter().galley(pos2(x, y - name.size().y / 2.0), name.clone(), t.text);
    x += name.size().x + 8.0;
    ui.painter().galley(pos2(x, y - note.size().y / 2.0 + 0.5), note.clone(), t.faint);
    x += note.size().x + if note.size().x > 0.0 { 8.0 } else { 0.0 };
    if let Some(folded) = folded
        && (folded || ui.rect_contains_pointer(rect) || response.has_focus())
    {
        let icon = if folded { "chevron-right" } else { "chevron-down" };
        icons::paint(ui.painter(), icon, pos2(x + 6.0, y), 12.0, t.faint, false);
    }
    focus_ring(ui, &response, words.shrink2(vec2(2.0, 4.0)), 6);
    let room = Rect::from_min_max(pos2(words.max.x, rect.min.y), rect.max - vec2(2.0, 0.0));
    let layout = Layout::right_to_left(Align::Center);
    tools(&mut ui.new_child(UiBuilder::new().max_rect(room).layout(layout)));
    folded.is_some() && response.clicked()
}

/// The row that makes a new thing, on the grid of a task.
pub fn add_row(ui: &mut Ui, label: &str, key: &str) -> Response {
    let t = theme();
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    ui.painter().rect_filled(rect, CornerRadius::same(7), touch(&response));
    let y = rect.center().y;
    icons::paint(ui.painter(), "plus", pos2(rect.min.x + 18.5, y), 17.0, t.faint, false);
    let words = Rect::from_min_max(pos2(rect.min.x + 37.0, rect.min.y), rect.max - vec2(40.0, 0.0));
    Txt::new(label).faint().one_line().paint_in(ui, words);
    if !key.is_empty() && rect.width() >= 480.0 {
        super::paint_keycaps(ui, pos2(rect.max.x - 10.0, y), key);
    }
    row_ring(ui, &response, rect, 7);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The name of a group in the sidebar. A click folds it.
pub fn side_label(ui: &mut Ui, label: &str, folded: bool, tools: impl FnOnce(&mut Ui)) -> Response {
    ui.add_space(14.0);
    let t = theme();
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 28.0));
    let galley = Txt::detail(label).galley(ui, rect.width() - 60.0);
    let words = Rect::from_min_size(rect.min, vec2(galley.size().x + 34.0, 28.0));
    let id = ui.scope_id().with(("group", label));
    let response = ui.interact(words, id, super::walk_sense(ui.ctx(), id, false));
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::Button, true, label);
        info.selected = Some(!folded);
        info
    });
    let (x, y) = (rect.min.x + 8.0, rect.center().y);
    let end = x + galley.size().x;
    ui.painter().galley(pos2(x, y - galley.size().y / 2.0), galley, t.faint);
    let icon = if folded { "chevron-right" } else { "chevron-down" };
    icons::paint(ui.painter(), icon, pos2(end + 10.0, y), 11.0, t.faint, false);
    focus_ring(ui, &response, words.shrink2(vec2(2.0, 3.0)), 6);
    let room = Rect::from_min_max(pos2(words.max.x, rect.min.y), rect.max - vec2(4.0, 0.0));
    tools(&mut ui.new_child(UiBuilder::new().max_rect(room).layout(Layout::right_to_left(Align::Center))));
    response
}

/// What stands before the words of a row in the sidebar.
#[derive(Clone, Copy)]
enum Sign<'a> {
    Icon(&'a str, Option<Color32>),
    Ring(Color32, f32),
    Dotted(Color32),
    /// The first letter of a name, on its tint.
    Letter(&'a str, Tint),
}

/// A row of the sidebar: a sign, words and how much is behind them.
pub struct SideRow<'a> {
    id: Id,
    label: &'a str,
    sign: Sign<'a>,
    count: String,
    selected: bool,
    indent: f32,
    drag: bool,
}

impl<'a> SideRow<'a> {
    pub fn new(id: impl std::hash::Hash, icon: &'a str, label: &'a str) -> Self {
        let id = Id::unique(("side", egui::util::hash(id)));
        Self {
            id,
            label,
            sign: Sign::Icon(icon, None),
            count: String::new(),
            selected: false,
            indent: 0.0,
            drag: false,
        }
    }

    /// The color of the icon, when the thing has one.
    pub fn tinted(mut self, color: Color32) -> Self {
        if let Sign::Icon(_, tint) = &mut self.sign {
            *tint = Some(color);
        }
        self
    }

    /// The ring of a project in place of the icon.
    pub fn ring(mut self, color: Color32, share: f32) -> Self {
        self.sign = Sign::Ring(color, share);
        self
    }

    /// The ring of a project for later.
    pub fn dotted(mut self, color: Color32) -> Self {
        self.sign = Sign::Dotted(color);
        self
    }

    /// A tile with the first letter in place of the icon.
    pub fn letter(mut self, tint: Tint) -> Self {
        self.sign = Sign::Letter(self.label, tint);
        self
    }

    /// Nothing is shown for none.
    pub fn count(mut self, count: usize) -> Self {
        self.count = if count > 0 { count.to_string() } else { String::new() };
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Leaves room before the sign.
    pub fn inset(mut self, points: f32) -> Self {
        self.indent = points;
        self
    }

    pub fn drag(mut self) -> Self {
        self.drag = true;
        self
    }

    /// `tools` take the place of the count while the pointer is on the row, the
    /// last one first.
    pub fn show(self, ui: &mut Ui, tools: impl FnOnce(&mut Ui)) -> Response {
        let t = theme();
        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 30.0));
        let sense = super::walk_sense(ui.ctx(), self.id, self.selected);
        let sense = if self.drag { sense | Sense::DRAG } else { sense };
        let response = ui.interact(rect, self.id, sense);
        response.widget_info(|| WidgetInfo::selected(Role::ListItem, true, self.selected, self.label));
        if !ui.is_rect_visible(rect) && !response.has_focus() {
            return response;
        }
        let fill = if self.selected { t.selected } else { touch(&response) };
        ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
        let y = rect.center().y;
        let x = rect.min.x + 8.0 + self.indent;
        let center = pos2(x + 8.0, y);
        let ink = if self.selected { t.text } else { t.soft };
        match self.sign {
            Sign::Icon(icon, tint) => {
                let color = tint.unwrap_or(if self.selected { t.text } else { t.muted });
                icons::paint(ui.painter(), icon, center, 16.0, color, false);
            }
            Sign::Ring(color, share) => super::progress_ring(ui.painter(), center, 14.0, color, share),
            Sign::Dotted(color) => super::dotted_ring(ui.painter(), center, 14.0, color),
            Sign::Letter(name, tint) => super::letter(ui, center, 16.0, name, tint),
        }
        let mut end = rect.max.x - 8.0;
        let over = ui.rect_contains_pointer(rect) || response.has_focus();
        let room = Rect::from_min_max(pos2(x + 40.0, rect.min.y), rect.max - vec2(4.0, 0.0));
        if over {
            let layout = Layout::right_to_left(Align::Center);
            let mut child = ui.new_child(UiBuilder::new().id_salt(self.id).max_rect(room).layout(layout));
            child.spacing_mut().item_spacing.x = 0.0;
            tools(&mut child);
            let used = child.min_rect();
            if used.width() > 4.0 {
                end = used.min.x - 4.0;
            }
        }
        if end > rect.max.x - 9.0 && !self.count.is_empty() {
            let count = Txt::detail(self.count).even().galley(ui, 120.0);
            end -= count.size().x;
            ui.painter().galley(pos2(end, y - count.size().y / 2.0), count, t.faint);
            end -= 8.0;
        }
        let words = Txt::new(self.label).color(ink).one_line();
        let words = if self.selected { words.medium() } else { words };
        words.paint_in(ui, Rect::from_min_max(pos2(x + 24.0, rect.min.y), pos2(end, rect.max.y)));
        row_ring(ui, &response, rect, 6);
        if response.gained_focus() {
            response.scroll_to_me(None);
        }
        response
    }
}

/// A tile with the first letter of a name, for who has no picture.
pub fn letter(ui: &Ui, center: egui::Pos2, size: f32, name: &str, tint: Tint) {
    let colors = theme().tint(tint);
    let tile = Rect::from_center_size(center, Vec2::splat(size));
    ui.painter().rect_filled(tile, CornerRadius::same((size * 0.3).round() as u8), colors.paper);
    let first = name.trim().chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
    let words = Txt::new(first).size(size * 0.6).line(size).weight(crate::fonts::SEMIBOLD).color(colors.text);
    let galley = words.galley(ui, size * 2.0);
    ui.painter().galley(center - galley.size() / 2.0, galley, colors.text);
}
