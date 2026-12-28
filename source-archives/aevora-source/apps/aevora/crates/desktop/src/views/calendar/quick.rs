//! The small form beside an event: it makes a new one where it will be, and
//! changes one that is there.

use super::Calendar;
use super::entry::{event_items, host_of, link_of, open_link};
use crate::icons;
use crate::kit::{
    Btn, IconBtn, Item, Txt, about, clock_text, date_menu, focus, focus_ring, length_text, menu, menu_line, right,
    time_menu, tint_menu, toggle, touch,
};
use crate::parts::{self, InPlace, named, project_items};
use crate::shell::Shell;
use crate::theme::{Level, raised_frame, theme};
use crate::views::event_details::{self, edit, extras, repeat, rows, scope};
use core_model::calendar::{Event, Occurrence, Reminder, When, recur};
use core_model::projects::Tint;
use core_model::tasks::{Part, PartKind, QuickTask, Task, parse_quick, parse_quick_except};
use core_model::{Ref, RefKind, time};
use eframe::egui;
use egui::{
    Align, CornerRadius, Frame, Id, Key, Layout, Margin, Popup, PopupKind, Rect, RectAlign, Response, Role, Sense,
    Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};
use jiff::SignedDuration;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;

const WIDTH: f32 = 340.0;
const TITLE: &str = "quick event title";
const ROW: f32 = 38.0;
const PAD: f32 = 16.0;
/// Where the values of the rows begin.
const VALUES: f32 = 44.0;
/// Below this width of the page the form stands at its foot.
pub const SMALL: f32 = 760.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Event,
    Task,
}

pub struct Quick {
    /// What was typed and chosen so far.
    draft: Event,
    kind: Kind,
    /// No color was chosen yet: it is `usual`, or the one of the project.
    own_color: bool,
    usual: Tint,
    /// The title that was read last, and what is left of it without the words
    /// that say when. Then the time from before them.
    read: String,
    clean: String,
    base: When,
    /// The event that is changed, as it is on the calendar and as it is stored.
    of: Option<(Occurrence, Event)>,
    /// The hours from before it took whole days.
    hours: Option<When>,
    /// Where the event is drawn. The form stands beside it.
    pub beside: Option<Rect>,
    shown: Option<Rect>,
    fresh: bool,
    /// The calendar went elsewhere, so the form closes.
    over: bool,
}

impl Quick {
    pub fn new(when: When) -> Self {
        Self {
            read: String::new(),
            clean: String::new(),
            base: when.clone(),
            draft: Event::new("", when),
            kind: Kind::Event,
            own_color: false,
            usual: Tint::Blue,
            of: None,
            hours: None,
            beside: None,
            shown: None,
            fresh: true,
            over: false,
        }
    }

    pub fn into_task(self) -> Self {
        Self { kind: Kind::Task, ..self }
    }

    /// The form for an event that is on the calendar at `rect`.
    pub fn open(shell: &Shell, event: &Occurrence, rect: Rect) -> Option<Self> {
        let stored = recur::appearance(shell.ws.get::<Event>(&event.event)?, event.key)?;
        let form = Self::new(stored.when.clone());
        let of = Some((event.clone(), stored.clone()));
        Some(Self { draft: stored, own_color: true, of, beside: Some(rect), fresh: false, ..form })
    }

    pub fn title(&self) -> &str {
        let title = if self.of.is_none() && self.read == self.draft.title { &self.clean } else { &self.draft.title };
        title.trim()
    }

    /// Reads a day, an hour and a length in the title of something new. Other
    /// signs stay in the title.
    fn read_title(&mut self, now: DateTime) {
        self.read = self.draft.title.clone();
        let when = |part: &&Part| matches!(part.kind, PartKind::Day | PartKind::Hour | PartKind::Length);
        let all = parse_quick(&self.read, now).parts;
        let others: Vec<String> = all.iter().filter(|p| !when(p)).map(|p| self.read[p.range.clone()].into()).collect();
        let found = parse_quick_except(&self.read, now, &others);
        // A title of nothing but such words is a title.
        let is_named = found.title != self.read.trim();
        self.draft.when = if is_named { found_when(&self.base, &found) } else { self.base.clone() };
        self.clean = found.title;
    }

    /// A time that was chosen in the rows wins over the words in the title.
    fn set_when(&mut self, when: When) {
        if self.of.is_none() {
            self.read = self.title().into();
            (self.draft.title, self.clean) = (self.read.clone(), self.read.clone());
        }
        (self.base, self.draft.when) = (when.clone(), when);
    }

    pub fn new_name(&self) -> &'static str {
        if self.kind == Kind::Task { "New task" } else { "New event" }
    }

    pub fn tint(&self) -> Tint {
        if self.own_color && self.kind == Kind::Event { self.draft.color } else { self.usual }
    }

    pub fn is_for(&self, event: &Occurrence) -> bool {
        self.of.as_ref().is_some_and(|(of, _)| of.event == event.event && of.key == event.key)
    }

    /// It has to be drawn, because it is not there already.
    pub fn is_elsewhere(&self) -> bool {
        self.of.as_ref().is_none_or(|(_, stored)| stored.when != self.draft.when)
    }

    pub fn day(&self) -> Date {
        self.draft.when.first_date()
    }

    /// `event`, which it is for, with what was typed and chosen.
    pub fn over(&self, event: &Occurrence) -> Occurrence {
        let (title, location) = (self.title().into(), self.draft.location.clone());
        Occurrence { title, location, color: self.tint(), ..event.clone() }
    }

    /// What is in the form, as it stands on the calendar.
    pub fn drawn(&self, view: &TimeZone) -> Option<Occurrence> {
        let (start, end) = self.draft.when.span(view)?;
        let title = if self.title().is_empty() && self.of.is_none() { self.new_name() } else { self.title() };
        let (event, key) = match &self.of {
            Some((of, _)) => (of.event.clone(), of.key),
            None => (self.draft.id.clone(), self.draft.when.first_date()),
        };
        Some(Occurrence {
            event,
            key,
            title: title.into(),
            location: self.draft.location.clone(),
            color: self.tint(),
            all_day: self.draft.when.is_all_day(),
            start,
            end,
            repeats: self.draft.repeats.is_some(),
        })
    }

    fn event(&self) -> Event {
        Event { title: self.title().into(), color: self.tint(), ..self.draft.clone() }
    }

    fn new_task(&self) -> Task {
        let mut task = Task::new(self.title());
        match &self.draft.when {
            When::Time { start, end, .. } => {
                task.plan(Some(start.date()), Some(start.time()));
                task.set_minutes(Some(start.duration_until(*end).as_mins().clamp(1, 1440) as u32));
            }
            When::Day { first, .. } => task.plan(Some(*first), None),
        }
        task.description = self.draft.description.clone();
        task.project = self.draft.project.clone();
        task
    }

    /// Stores what is in the form. Returns what was made.
    fn store(&self, shell: &mut Shell) -> Option<Ref> {
        match (&self.of, self.kind) {
            (Some((of, stored)), _) => {
                if self.draft != *stored {
                    let text = format!("Saved \"{}\"", named(self.title()));
                    scope::change(shell, &of.event, of.key, self.draft.clone(), text);
                }
                None
            }
            (None, Kind::Event) => Some(Ref::new(RefKind::Event, shell.ws.put("Add event", self.event()))),
            (None, Kind::Task) => Some(Ref::new(RefKind::Task, shell.ws.put("Add task", self.new_task()))),
        }
    }

    /// Adds what was typed, when the form goes without an answer.
    pub fn keep(self, shell: &mut Shell) {
        let new = self.of.is_none();
        if new && self.title().is_empty() {
            return;
        }
        self.store(shell);
        if new {
            shell.offer_undo(if self.kind == Kind::Task { "Task added" } else { "Event added" });
        }
    }
}

enum Next {
    Stay,
    Drop,
    Delete,
    Keep,
    Save,
    More,
}

impl Calendar {
    /// Closes the form when it is drawn next. What was typed is kept.
    pub fn end_quick(&mut self) {
        if let Some(quick) = &mut self.quick {
            quick.over = true;
        }
    }

    /// Shows the form while there is one.
    pub fn quick(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let Some(quick) = self.quick.take() else { return };
        let (quick, beside) = quick.show(ui, shell, self.width < SMALL);
        self.dismissed |= beside;
        self.quick = quick;
    }
}

impl Quick {
    /// Shows the form. A click next to it keeps what was typed; Escape drops
    /// it. Returns the form while it stays, and whether such a click ended it.
    pub fn show(self, ui: &mut Ui, shell: &mut Shell, low: bool) -> (Option<Self>, bool) {
        let (mut quick, mut beside_it) = (self, false);
        let ctx = ui.ctx().clone();
        let menu_open = Popup::is_any_open(&ctx);
        let mut next = if quick.over { Next::Keep } else { Next::Stay };
        if !menu_open && quick.shown.is_some() {
            let (press, escape) = ctx.input(|i| {
                let at = i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten();
                (at, i.key_pressed(Key::Escape))
            });
            if escape {
                next = Next::Drop;
            } else if press.is_some_and(|at| !quick.shown.is_some_and(|r| r.contains(at))) {
                beside_it = true;
                next = Next::Keep;
            } else if quick.of.is_some() && !ctx.text_edit_focused() {
                next = quick.keys(&ctx);
            }
        }
        if matches!(next, Next::Stay) {
            let area = ui.clip_rect();
            let foot = Rect::from_center_size(pos2(area.center().x, area.max.y - 4.0), vec2(1.0, 1.0));
            let beside = quick.beside.unwrap_or(Rect::from_center_size(area.center(), vec2(1.0, 1.0)));
            next = form(ui, shell, &mut quick, if low { foot } else { beside }, low);
        }
        match next {
            Next::Stay => return (Some(quick), false),
            Next::Drop => {}
            Next::Delete => {
                if let Some((event, _)) = &quick.of {
                    scope::delete(shell, &event.event, Some(event.key));
                }
            }
            Next::Keep => quick.keep(shell),
            Next::Save => {
                quick.store(shell);
            }
            Next::More => match (&quick.of, quick.kind) {
                (Some((event, _)), _) => {
                    let event = event.clone();
                    quick.keep(shell);
                    parts::open_event(shell, &event);
                }
                (None, Kind::Event) => event_details::begin(shell, quick.event()),
                (None, Kind::Task) => {
                    if let Some(task) = quick.store(shell) {
                        shell.open(&task);
                    }
                }
            },
        }
        ctx.request_repaint();
        (None, beside_it)
    }

    /// 1 to 9 color the event, Delete removes it.
    fn keys(&mut self, ctx: &egui::Context) -> Next {
        let pressed = |key| ctx.input(|i| i.modifiers.is_none() && i.key_pressed(key));
        if pressed(Key::Delete) {
            return Next::Delete;
        }
        if let Some(tint) = super::DIGITS.into_iter().zip(Tint::ALL).find(|(key, _)| pressed(*key)) {
            (self.own_color, self.draft.color) = (true, tint.1);
        }
        Next::Stay
    }
}

/// `base` with the day, the hour and the length that were found.
fn found_when(base: &When, found: &QuickTask) -> When {
    let day = found.parts.iter().any(|p| p.kind == PartKind::Day);
    let day = found.start.filter(|_| day).unwrap_or(base.first_date());
    let (at, usual, zone) = match base {
        When::Time { start, end, zone } => (Some(start.time()), start.duration_until(*end), zone.clone()),
        When::Day { .. } => (None, SignedDuration::from_hours(1), time::zone_name(&time::local_zone())),
    };
    let Some(at) = found.at.or(at) else {
        return base.moved(i64::from((day - base.first_date()).get_days())).unwrap_or(base.clone());
    };
    let length = found.minutes.map_or(usual, |minutes| SignedDuration::from_mins(minutes.into()));
    let start = day.to_datetime(at);
    When::Time { start, end: start.saturating_add(length), zone }
}

fn form(ui: &mut Ui, shell: &mut Shell, quick: &mut Quick, anchor: Rect, low: bool) -> Next {
    let mut next = Next::Stay;
    let name = if quick.of.is_some() { "Event" } else { quick.new_name() };
    let popup = Popup::new(Id::unique("quick event"), ui.ctx().clone(), anchor, ui.layer_id())
        .kind(PopupKind::Popup)
        .open(true)
        .align(if low { RectAlign::TOP } else { RectAlign::RIGHT_START })
        .align_alternatives(&[
            RectAlign::LEFT_START,
            RectAlign::RIGHT_END,
            RectAlign::LEFT_END,
            RectAlign::BOTTOM_START,
            RectAlign::TOP_START,
        ])
        .gap(8.0)
        .frame(Frame::NONE)
        .accessible_name(name);
    let shown = popup.show(|ui| {
        raised_frame(ui, Margin::ZERO, 12, Level::Three, |ui| next = inside(ui, shell, quick));
    });
    quick.shown = shown.map(|s| s.response.rect);
    next
}

/// A line of the form from side to side, with a hairline over it.
fn row<R>(ui: &mut Ui, icon: &str, height: f32, add: impl FnOnce(&mut Ui, Rect) -> R) -> R {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    hairline(ui, rect);
    if !icon.is_empty() {
        icons::paint(ui.painter(), icon, pos2(rect.min.x + PAD + 8.0, rect.center().y), 16.0, theme().muted, false);
    }
    let mut line = ui.new_child(UiBuilder::new().id_salt(("row", icon)).max_rect(rect));
    add(&mut line, rect)
}

fn hairline(ui: &Ui, rect: Rect) {
    ui.painter().hline(rect.x_range(), rect.min.y, Stroke::new(1.0, theme().line));
}

/// A row that grows with the text that is written in it.
fn writing(ui: &mut Ui, icon: &str, end: f32, add: impl FnOnce(&mut Ui) -> Response) {
    let room = ui.available_rect_before_wrap();
    let inner = Rect::from_min_max(room.min + vec2(VALUES, 9.0), pos2(room.max.x - PAD - end, room.max.y));
    let mut line = ui.new_child(UiBuilder::new().id_salt(("row", icon)).max_rect(inner));
    line.spacing_mut().item_spacing = vec2(6.0, 0.0);
    add(&mut line);
    let bottom = (line.min_rect().max.y + 9.0).max(room.min.y + ROW);
    let rect = Rect::from_min_max(room.min, pos2(room.max.x, bottom));
    hairline(ui, rect);
    icons::paint(ui.painter(), icon, pos2(rect.min.x + PAD + 8.0, rect.min.y + ROW / 2.0), 16.0, theme().muted, false);
    ui.advance_cursor_after_rect(rect);
}

/// A value in a row, only as wide as its words. Returns where the next begins.
fn value(ui: &mut Ui, id: &str, row: Rect, left: f32, label: &str) -> (Response, f32) {
    let end = left + rows::wide(ui, label).ceil() + 6.0;
    let hit = Rect::from_min_max(pos2(left - 6.0, row.min.y + 5.0), pos2(end, row.max.y - 5.0));
    (rows::value(ui, id, hit, left, label, rows::Look::default()).0, end)
}

fn word(ui: &Ui, row: Rect, left: f32, text: &str) -> f32 {
    let galley = Txt::new(text).size(13.5).line(20.0).faint().galley(ui, 200.0);
    let end = left + galley.size().x;
    ui.painter().galley(pos2(left, row.center().y - galley.size().y / 2.0), galley, theme().faint);
    end
}

fn inside(ui: &mut Ui, shell: &mut Shell, quick: &mut Quick) -> Next {
    let mut next = Next::Stay;
    ui.set_width(WIDTH.min(ui.ctx().content_rect().width() - 24.0));
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let project = shell.ws.project(quick.draft.project.as_ref()).map(|p| p.color);
    quick.usual = project.unwrap_or(if quick.kind == Kind::Task { Tint::Neutral } else { Tint::Blue });
    let hint = quick.new_name();
    let field = Frame::new().inner_margin(Margin { left: 16, right: 16, top: 14, bottom: 13 }).show(ui, |ui| {
        let look = Txt::new("").size(17.0).line(24.0).medium();
        InPlace::new(TITLE, "Title of the event", hint, look).show(ui, &mut quick.draft.title)
    });
    if std::mem::take(&mut quick.fresh) {
        quick.draft.reminders = shell.config.default_reminder.map(Reminder).into_iter().collect();
        focus(ui.ctx(), InPlace::id_of(TITLE), &quick.draft.title);
    }
    if quick.of.is_none() && quick.read != quick.draft.title {
        quick.read_title(shell.today.to_datetime(time::local_now().time()));
    }
    let named = !quick.title().is_empty() || quick.of.is_some();
    if field.inner.entered {
        if named {
            next = Next::Save;
        } else {
            field.inner.response.request_focus();
        }
    }
    if quick.of.is_none() {
        row(ui, "", 46.0, |ui, rect| kinds(ui, rect.shrink2(vec2(PAD, 8.0)), &mut quick.kind));
    }
    when(ui, shell, quick);
    if quick.kind == Kind::Event {
        row(ui, "repeat", ROW, |ui, rect| {
            about(ui, "Repeat");
            let hit = Rect::from_min_max(rect.min + vec2(VALUES - 6.0, 5.0), rect.max - vec2(PAD - 6.0, 5.0));
            repeat::choose(ui, hit, rect.min.x + VALUES, &mut quick.draft.repeats);
        });
        place(ui, shell, &mut quick.draft);
    }
    if let Some(project) = shell.ws.project(quick.draft.project.as_ref()) {
        let (name, dot) = (named_of(&project.name), Some(theme().tint(project.color).solid));
        row(ui, "projects", ROW, |ui, rect| {
            let hit = Rect::from_min_max(rect.min + vec2(VALUES - 6.0, 5.0), rect.max - vec2(PAD - 6.0, 5.0));
            let look = rows::Look { dot, ..Default::default() };
            let (button, _) = rows::value(ui, "project", hit, rect.min.x + VALUES, &name, look);
            choose_project(shell, &button, quick);
        });
    }
    writing(ui, "text", 0.0, |ui| {
        let look = Txt::new("").size(13.5).line(20.0);
        let note = InPlace::new("quick event note", "Note", "Note", look).lines(1);
        note.show(ui, &mut quick.draft.description).response
    });
    foot(ui, shell, quick, named, next)
}

fn named_of(name: &str) -> String {
    named(name).to_string()
}

/// "Event" and "Task", side by side.
fn kinds(ui: &mut Ui, rect: Rect, kind: &mut Kind) {
    let t = theme();
    ui.painter().rect_filled(rect, CornerRadius::same(8), t.track);
    for (this, name, left) in [(Kind::Event, "Event", rect.min.x), (Kind::Task, "Task", rect.center().x)] {
        let part = Rect::from_min_size(pos2(left, rect.min.y), vec2(rect.width() / 2.0, rect.height()));
        let response = ui.interact(part, ui.scope_id().with(name), Sense::click());
        let on = *kind == this;
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, name));
        if on {
            let part = part.shrink(2.0);
            ui.painter().rect(part, 6, t.seg_on, Stroke::new(1.0, t.line), StrokeKind::Inside);
        }
        let ink = if on || response.hovered() { t.text } else { t.muted };
        let words = Txt::control(name).color(ink).galley(ui, 100.0);
        ui.painter().galley(part.center() - words.size() / 2.0, words, ink);
        focus_ring(ui, &response, part, 7);
        if response.clicked() {
            *kind = this;
        }
    }
}

/// The days and the hours.
fn when(ui: &mut Ui, shell: &Shell, quick: &mut Quick) {
    let twelve = shell.config.twelve_hour;
    let task = quick.kind == Kind::Task;
    let shown = quick.draft.when.clone();
    let mut changed = None;
    let mut whole = shown.is_all_day();
    let was = whole;
    let (first, last) = (shown.first_date(), shown.last_date());
    let day = |date| time::friendly_date(date, shell.today);
    let dates = shell.dates(false);
    row(ui, "calendar", ROW, |ui, rect| {
        let mut shown_day = day(first);
        if !whole && first.year() == shell.today.year() && shown_day.starts_with(|c: char| c.is_ascii_digit()) {
            shown_day = first.strftime("%A %-d %B").to_string();
        }
        let (button, mut end) = value(ui, "first day", rect, rect.min.x + VALUES, &shown_day);
        if let Some(date) = date_menu(&button, Some(first), false, dates).flatten() {
            changed = Some(edit::start_on(&shown, date));
        }
        if whole && !task {
            end = word(ui, rect, end + 4.0, "to");
            let (button, _) = value(ui, "last day", rect, end + 10.0, &day(last));
            if let Some(date) = date_menu(&button, Some(last), false, dates).flatten() {
                changed = Some(edit::end_on(&shown, date));
            }
        }
        let side = rect.with_min_x(rect.max.x - 120.0).with_max_x(rect.max.x - PAD);
        let layout = Layout::right_to_left(Align::Center);
        let mut side = ui.new_child(UiBuilder::new().id_salt("whole days").max_rect(side).layout(layout));
        side.spacing_mut().item_spacing.x = 8.0;
        toggle(&mut side, &mut whole, "All day");
        Txt::detail("All day").muted().show(&mut side);
    });
    if let When::Time { start, end, .. } = &shown {
        let (start, end) = (*start, *end);
        row(ui, "clock", ROW, |ui, rect| {
            let mut clock = start.time();
            let label = clock_text(clock, twelve);
            let (button, x) = value(ui, "start", rect, rect.min.x + VALUES, &label);
            if time_menu(&button, "Starts at", &mut clock, twelve, None) {
                changed = Some(edit::start_at(&shown, clock));
            }
            let mut x = word(ui, rect, x + 2.0, "to") + 10.0;
            if last != first {
                let (button, end) = value(ui, "last day", rect, x, &day(last));
                if let Some(date) = date_menu(&button, Some(last), false, dates).flatten() {
                    changed = Some(edit::end_on(&shown, date));
                }
                x = end + 6.0;
            }
            let mut clock = end.time();
            let after = (first == last).then_some(start.time());
            let (button, x) = value(ui, "end", rect, x, &clock_text(clock, twelve));
            if time_menu(&button, "Ends at", &mut clock, twelve, after) {
                changed = Some(edit::end_at(&shown, clock));
            }
            let length = length_text(start.duration_until(end).as_mins().max(0) as u32);
            let words = Txt::detail(length).even().galley(ui, 100.0);
            let at = pos2(rect.max.x - PAD - words.size().x, rect.center().y - words.size().y / 2.0);
            if x < at.x {
                ui.painter().galley(at, words, theme().faint);
            }
        });
    }
    if whole != was {
        changed = Some(if whole {
            quick.hours = Some(shown.clone());
            edit::whole_days(&shown)
        } else {
            let zone = time::zone_name(&time::local_zone());
            edit::timed(&shown, quick.hours.take().as_ref(), shell.config.day_starts as i8 + 1, &zone)
        });
    }
    if let Some(when) = changed {
        quick.set_when(when);
    }
}

fn place(ui: &mut Ui, shell: &Shell, draft: &mut Event) {
    let link = link_of(draft);
    let top = ui.available_rect_before_wrap();
    writing(ui, "location", if link.is_some() { 30.0 } else { 0.0 }, |ui| {
        let look = Txt::new("").size(13.5).line(20.0);
        InPlace::new("quick event place", "Place", "Place or link", look).show(ui, &mut draft.location).response
    });
    if let Some(link) = link {
        let at = Rect::from_center_size(pos2(top.max.x - PAD - 10.0, top.min.y + ROW / 2.0), vec2(26.0, 26.0));
        let mut end = ui.new_child(UiBuilder::new().id_salt("open link").max_rect(at));
        let button = IconBtn::new("external", "Open link").small().show(&mut end);
        if button.on_hover_text(host_of(&link)).clicked() {
            open_link(shell, &link);
        }
    }
}

fn choose_project(shell: &Shell, button: &Response, quick: &mut Quick) {
    let now = quick.draft.project.clone();
    if let Some(Some(chosen)) = menu(button, 210.0, |ui| project_items(ui, shell, Some(now.as_ref()))) {
        quick.draft.project = chosen;
    }
}

/// The quiet buttons at the foot, and the one that saves.
fn foot(ui: &mut Ui, shell: &mut Shell, quick: &mut Quick, named: bool, mut next: Next) -> Next {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
    hairline(ui, rect);
    let inner = Rect::from_min_max(rect.min + vec2(9.0, 1.0), rect.max - vec2(10.0, 0.0));
    let layout = Layout::left_to_right(Align::Center);
    let mut bar = ui.new_child(UiBuilder::new().id_salt("foot").max_rect(inner).layout(layout));
    let ui = &mut bar;
    ui.spacing_mut().item_spacing.x = 2.0;
    let twelve = shell.config.twelve_hour;
    if quick.kind == Kind::Event {
        color(ui, quick);
        let mut set: Vec<u32> = quick.draft.reminders.iter().map(|r| r.0).collect();
        let before = set.clone();
        let whole = quick.draft.when.is_all_day();
        let text = before.iter().map(|m| extras::reminder_text(*m, whole, twelve)).collect::<Vec<_>>().join(", ");
        let label = if text.is_empty() { "Reminder".to_string() } else { format!("Reminder: {text}") };
        let button = IconBtn::new("bell", &label).on(!before.is_empty()).show(ui);
        menu(&button, 190.0, |ui| extras::reminder_menu(ui, &mut set, whole, twelve));
        if set != before {
            set.sort_unstable();
            set.dedup();
            quick.draft.reminders = set.into_iter().map(Reminder).collect();
        }
    }
    if quick.draft.project.is_none() {
        let button = IconBtn::new("projects", "Project").show(ui);
        choose_project(shell, &button, quick);
    }
    let more = IconBtn::new("more", "More").show(ui);
    match quick.of.clone() {
        None if more.clicked() => next = Next::More,
        None => {}
        Some((event, _)) => {
            menu(&more, 200.0, |ui| {
                if Item::new("Open details").icon("inspector").show(ui) {
                    next = Next::More;
                }
                menu_line(ui);
                if event_items(ui, shell, &event) {
                    next = Next::Keep;
                }
            });
        }
    }
    right(ui, |ui| {
        if Btn::primary("Save").enabled(named).show(ui).clicked() {
            next = Next::Save;
        }
    });
    next
}

/// The color as a dot, with all of them in a menu. The usual one comes first.
fn color(ui: &mut Ui, quick: &mut Quick) {
    let t = theme();
    let (rect, button) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    let now = quick.tint();
    button.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Color: {}", now.label())));
    ui.painter().rect_filled(rect, CornerRadius::same(6), touch(&button));
    let dot = Rect::from_center_size(rect.center(), vec2(15.0, 15.0));
    ui.painter().rect_filled(dot, CornerRadius::same(5), t.tint(now).solid);
    focus_ring(ui, &button, rect, 6);
    let mut chosen = None;
    let mut usual = false;
    menu(&button, 200.0, |ui| {
        let own = quick.own_color;
        let name = if quick.draft.project.is_some() { "As the project" } else { "Default" };
        usual = Item::new(name).dot(t.tint(quick.usual).solid).checked(!own).show(ui);
        menu_line(ui);
        chosen = tint_menu(ui, own.then_some(now));
    });
    if usual {
        (quick.own_color, quick.draft.color) = (false, quick.usual);
    } else if let Some(tint) = chosen {
        (quick.own_color, quick.draft.color) = (true, tint);
    }
}
