//! How an event or a task looks between the hours and on a day, and what can
//! be done with it there.

use super::drag::{Grip, Load, is_deadline};
use super::layout::is_bar;
use super::period::{Due, Planned};
use super::side::{is_pointed, point_at};
use super::{Calendar, Quick};
use crate::icons;
use crate::kit::drag::LEFT;
use crate::kit::{
    Item, Txt, checkbox_sized, clock_text, context, focus_ring, length_text, menu_line, submenu, tint_menu,
};
use crate::parts::{self, hours, last_day, named};
use crate::shell::{Cmd, Shell};
use crate::theme::{mix, theme};
use crate::views::details::act::task_menu;
use crate::views::event_details::{self, scope};
use core_model::calendar::{Event, Occurrence, recur};
use core_model::projects::Tint;
use core_model::tasks::Task;
use core_model::{Id, Ref, RefKind};
use eframe::egui;
use egui::epaint::{RectShape, TextShape};
use egui::{
    Color32, CornerRadius, Key, Painter, Pos2, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
    WidgetInfo, pos2, vec2,
};
use jiff::civil::Date;

const LINE: f32 = 16.0;
/// An event that is lower than this has its name and nothing under it.
const LOW: f32 = 36.0;
pub const RADIUS: u8 = 5;
const BOX: f32 = 13.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct Look {
    pub past: bool,
    /// Open, or chosen with the keyboard.
    pub selected: bool,
    pub over: bool,
    /// The place where something would be put down.
    pub lands: bool,
    /// The place something that is dragged comes from.
    pub left: bool,
    /// Outside the month that is shown.
    pub away: bool,
}

impl Look {
    pub const LANDS: Self = Self { lands: true, ..Self::NONE };
    const NONE: Self = Self { past: false, selected: false, over: false, lands: false, left: false, away: false };

    pub fn of(shell: &Shell, event: &Occurrence) -> Self {
        let peeked = shell.peek.as_ref().is_some_and(|p| p.id == event.event);
        Self {
            past: event.end.timestamp() <= shell.now,
            selected: peeked && (!event.repeats || shell.peek_day == Some(event.key)),
            ..Self::default()
        }
    }

    pub fn painter(self, ui: &Ui) -> Painter {
        let mut painter = ui.painter().clone();
        if self.left || self.away {
            painter.multiply_opacity(if self.left { LEFT } else { 0.55 });
        }
        painter
    }

    /// The fill of an event and the bar at its left.
    fn body(self, painter: &Painter, rect: Rect, round: CornerRadius, tint: Tint, starts: bool) {
        let t = theme();
        let look = t.tint(tint);
        let strong = if t.dark { 0.0 } else { 0.07 };
        let fill = if self.past { look.wash } else { mix(look.paper, look.solid, strong) };
        if self.lands || self.left {
            let ink = if self.lands { t.accent } else { look.solid };
            let wash = if self.lands { t.accent_wash } else { look.wash };
            painter.rect_filled(rect, round, wash);
            return crate::kit::dashed(painter, rect.shrink(0.75), f32::from(RADIUS), Stroke::new(1.25, ink), 3.5);
        }
        painter.rect_filled(rect, round, fill);
        if self.over || self.selected {
            painter.rect_filled(rect, round, look.solid.gamma_multiply(if t.dark { 0.14 } else { 0.10 }));
        }
        if self.selected {
            painter.rect_stroke(rect, round, Stroke::new(1.5, look.solid), StrokeKind::Inside);
        }
        if starts {
            let solid = if self.past { look.solid.gamma_multiply(0.55) } else { look.solid };
            painter.rect_filled(bar_of(rect), 2, solid);
        }
    }

    /// The outline of a task. It has the color of its project at its left.
    fn paper(self, painter: &Painter, rect: Rect, tint: Option<Tint>, done: bool) {
        let t = theme();
        let look = t.tint(tint.unwrap_or(Tint::Neutral));
        let round = CornerRadius::same(RADIUS);
        if self.lands || self.left {
            return self.body(painter, rect, round, tint.unwrap_or(Tint::Neutral), true);
        }
        painter.rect_filled(rect, round, if done { look.wash } else { t.canvas });
        if !done {
            painter.rect_stroke(rect, round, Stroke::new(1.0, t.line_strong), StrokeKind::Inside);
        }
        if self.over || self.selected {
            painter.rect_filled(rect, round, look.solid.gamma_multiply(if t.dark { 0.16 } else { 0.09 }));
        }
        if self.selected {
            painter.rect_stroke(rect, round, Stroke::new(1.5, look.solid), StrokeKind::Inside);
        }
        if tint.is_some() {
            painter.rect_filled(bar_of(rect), 2, look.solid.gamma_multiply(if done { 0.55 } else { 1.0 }));
        }
    }
}

fn bar_of(rect: Rect) -> Rect {
    let inset = if rect.height() < 14.0 { 2.0 } else { 3.0 };
    Rect::from_min_max(rect.min + vec2(3.0, inset), pos2(rect.min.x + 6.0, rect.max.y - inset))
}

/// "10:30 to 11:30".
pub fn hours_to(event: &Occurrence, twelve: bool) -> String {
    let start = clock_text(event.start.time(), twelve);
    if event.end.timestamp() <= event.start.timestamp() {
        return start;
    }
    format!("{start} to {}", clock_text(event.end.time(), twelve))
}

fn minutes_of(event: &Occurrence) -> u32 {
    event.start.duration_until(&event.end).as_mins().clamp(0, 1440) as u32
}

/// The words of a block: a title, a line under it, and its length.
struct Words<'a> {
    title: &'a str,
    /// The first of these that fits stands under the title.
    under: &'a [String],
    /// Goes on a line of its own when there is room below.
    place: &'a str,
    /// Stands at the right of a low block that has no line under its title.
    brief: &'a str,
    length: &'a str,
    ink: Color32,
    side: Color32,
    strike: bool,
}

/// Puts the words into `rect` from `left` on, beside what lies over it. `spot` has
/// that and where the line of now is. Returns where the words end for that line,
/// and whether all of them are there.
fn write(ui: &Ui, painter: &Painter, rect: Rect, left: f32, words: &Words, spot: (&[Rect], f32)) -> (f32, bool) {
    let (over, now) = spot;
    let end_at = |top: f32| {
        let beside = over.iter().filter(|o| o.min.y < top + LINE && o.max.y > top).map(|o| o.min.x);
        beside.fold(rect.max.x, f32::min)
    };
    let low = rect.height() < LOW;
    // The words stay in view while a long event scrolls away under the top.
    let top = match () {
        _ if rect.height() < 26.0 => rect.center().y - LINE / 2.0,
        _ if low => rect.min.y + 4.0,
        _ => ui.clip_rect().min.y.min(rect.max.y - 46.0).max(rect.min.y) + 4.0,
    };
    let right = end_at(top);
    let room = right - 6.0 - left;
    if room < 8.0 {
        return (left, false);
    }
    let line = |text: &str, ink: Color32| Txt::new(text).size(12.0).line(LINE).color(ink);
    let title = |lines: usize, room: f32| {
        line(words.title, words.ink).medium().strike(words.strike).lines(lines).galley(ui, room)
    };
    let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    let whole = title(1, f32::INFINITY).size().x;
    if low {
        let y = top;
        let mut end = left + whole.min(room);
        painter.galley(pos2(left, y), title(1, room), words.ink);
        let brief = line(words.brief, words.side).even().one_line().galley(ui, f32::INFINITY);
        if !words.brief.is_empty() && whole + 10.0 + brief.size().x <= room {
            end += 8.0;
            painter.galley(pos2(end, y), brief.clone(), words.side);
            end += brief.size().x;
        }
        return (end, whole <= room && end > left + whole + 1.0);
    }
    let longest = |word: &str| title_width(ui, word);
    let breaks = words.title.split_whitespace().map(longest).fold(0.0, f32::max) <= room;
    let free = end_at(top + LINE) >= right;
    let lines = if whole > room && breaks && free && rect.height() >= 54.0 { 2 } else { 1 };
    let shown = title(lines, room);
    let mut end = left + shown.size().x;
    let below = top + shown.size().y;
    let cut = shown.elided;
    let length = line(words.length, theme().faint).size(11.5).even().one_line().galley(ui, f32::INFINITY);
    if !words.length.is_empty() && whole + 12.0 + length.size().x <= room {
        painter.galley(pos2(right - 7.0 - length.size().x, top), length, words.side.gamma_multiply(0.8));
        if (top..top + LINE).contains(&now) {
            end = right - 7.0;
        }
    }
    painter.galley(pos2(left, top), shown, words.ink);
    let room = end_at(below) - 6.0 - left;
    let lines = words.under.iter().map(|text| line(text, words.side).even().one_line().galley(ui, room.max(0.0)));
    let mut said = 0;
    for (at, under) in lines.enumerate() {
        said = at;
        if !under.elided {
            end = end.max(left + under.size().x);
            painter.galley(pos2(left, below), under, words.side);
            break;
        }
    }
    let mut fits = words.under.is_empty() || said == 0 || (said == 1 && words.place.is_empty());
    if said == 1 && !words.place.is_empty() && below + LINE * 2.0 + 2.0 <= rect.max.y {
        let room = end_at(below + LINE) - 6.0 - left;
        let place = line(words.place, words.side).one_line().galley(ui, room.max(0.0));
        fits = !place.elided;
        end = end.max(left + place.size().x);
        painter.galley(pos2(left, below + LINE), place, words.side);
    }
    (end, !cut && fits)
}

fn title_width(ui: &Ui, text: &str) -> f32 {
    Txt::new(text).size(12.0).medium().one_line().galley(ui, f32::INFINITY).size().x
}

fn corners(top_left: bool, top_right: bool, low_left: bool, low_right: bool) -> CornerRadius {
    let round = |on: bool| if on { RADIUS } else { 0 };
    CornerRadius { nw: round(top_left), ne: round(top_right), sw: round(low_left), se: round(low_right) }
}

fn put(ui: &Ui, painter: &Painter, text: Txt, at: Rect) -> f32 {
    let galley = text.one_line().galley(ui, at.width());
    let size = galley.size();
    painter.galley(pos2(at.min.x, at.center().y - size.y / 2.0), galley, Color32::PLACEHOLDER);
    size.x
}

/// An event between the hours. `edges` says whether it starts and ends on this
/// day. Returns where its words end.
pub fn block(
    ui: &Ui,
    painter: &Painter,
    rect: Rect,
    event: &Occurrence,
    edges: (bool, bool),
    look: Look,
    twelve: bool,
) -> f32 {
    paint_block(ui, painter, rect, event, edges, look, twelve, (&[], 0.0)).0
}

#[expect(clippy::too_many_arguments)]
fn paint_block(
    ui: &Ui,
    painter: &Painter,
    rect: Rect,
    event: &Occurrence,
    edges: (bool, bool),
    look: Look,
    twelve: bool,
    spot: (&[Rect], f32),
) -> (f32, bool) {
    let t = theme();
    look.body(painter, rect, corners(edges.0, edges.0, edges.1, edges.1), event.color, true);
    let tint = t.tint(event.color);
    let hours = hours_to(event, twelve);
    let place = event.location.lines().next().unwrap_or_default().trim();
    let place = place.trim_start_matches("https://");
    let brief = clock_text(event.start.time(), twelve);
    let under = [format!("{hours}, {place}"), hours, brief.clone()];
    let under = if place.is_empty() { &under[1..] } else { &under[..] };
    let (ink, side) = match () {
        _ if look.lands => (t.accent_text, t.accent_text),
        _ if look.past => (tint.text.gamma_multiply(0.86), tint.text.gamma_multiply(0.78)),
        _ => (tint.text, tint.text.gamma_multiply(0.88)),
    };
    let length = if edges.0 && edges.1 { length_text(minutes_of(event)) } else { String::new() };
    let title = named(&event.title);
    let words = Words { title, under, place, brief: &brief, length: &length, ink, side, strike: false };
    let mut right = rect;
    if event.repeats && !look.lands && rect.width() > 90.0 && rect.height() >= LOW + LINE {
        let at = pos2(rect.max.x - 11.0, rect.max.y - 11.0);
        icons::paint(painter, "repeat", at, 11.0, side, false);
    }
    if rect.width() < 40.0 {
        right.max.x += 3.0;
    }
    write(ui, painter, right, rect.min.x + if rect.width() < 40.0 { 8.0 } else { 11.0 }, &words, spot)
}

/// A task between the hours. Its box is drawn by who takes the click.
fn paint_planned(
    ui: &Ui,
    painter: &Painter,
    rect: Rect,
    task: &Planned,
    look: Look,
    spot: (&[Rect], f32),
) -> (f32, bool) {
    let t = theme();
    look.paper(painter, rect, Some(task.takes.color), task.due.done);
    let length: Vec<String> = task.minutes.map(length_text).into_iter().collect();
    let (ink, side) = match () {
        _ if task.due.done => (t.faint, t.faint),
        _ => (t.text, t.muted),
    };
    let words = Words {
        title: named(&task.due.title),
        under: &length,
        place: "",
        brief: "",
        length: "",
        ink,
        side,
        strike: task.due.done,
    };
    write(ui, painter, rect, rect.min.x + if rect.width() < 60.0 { 26.0 } else { 29.0 }, &words, spot)
}

/// Where the box of a task is between the hours.
fn box_in(rect: Rect) -> Rect {
    let top = if rect.height() < 26.0 { (rect.height() - 17.0) / 2.0 } else { 3.5 };
    Rect::from_min_size(rect.min + vec2(9.0, top), Vec2::splat(17.0))
}

/// What is held by the pointer, a little askew.
#[expect(clippy::too_many_arguments)]
pub fn tile(ui: &Ui, painter: &Painter, rect: Rect, lean: f32, tint: Tint, title: &str, under: &[String], task: bool) {
    let t = theme();
    let look = t.tint(tint);
    let turn = |at: Pos2| rect.center() + egui::emath::Rot2::from_angle(lean) * (at - rect.center());
    let part = |part: Rect, round: u8, fill: Color32| {
        let own = part.translate(turn(part.center()) - part.center());
        RectShape::filled(own, CornerRadius::same(round), fill).with_angle(lean)
    };
    for (down, blur, strength) in [(3.0, 8.0, 0.10), (10.0, 28.0, if t.dark { 0.5 } else { 0.18 })] {
        let mut shadow = part(rect.translate(vec2(0.0, down)), RADIUS + 2, t.shadow.gamma_multiply(strength));
        shadow.blur_width = blur;
        painter.add(shadow);
    }
    painter.add(part(rect, RADIUS, t.canvas));
    let mut body = part(rect, RADIUS, look.paper);
    body.stroke = Stroke::new(1.0, look.solid.gamma_multiply(0.55));
    painter.add(body);
    painter.add(part(bar_of(rect), 2, look.solid));
    let mut left = rect.min.x + 12.0;
    let low = rect.height() < LOW;
    let top = if low { rect.center().y - LINE / 2.0 } else { rect.min.y + 5.0 };
    if task {
        let mark = Rect::from_min_size(pos2(left, top + 1.5), Vec2::splat(BOX));
        let mut mark = part(mark, 4, t.canvas);
        mark.stroke = Stroke::new(1.25, look.solid);
        painter.add(mark);
        left += 20.0;
    }
    let line = |text: &str, y: f32, ink: Color32, strong: bool| {
        let text = Txt::new(text).size(12.0).line(LINE).color(ink).one_line().even();
        let galley = if strong { text.medium() } else { text }.galley(ui, rect.max.x - 8.0 - left);
        painter.add(TextShape::new(turn(pos2(left, y)), galley, ink).with_angle(lean));
    };
    line(title, top, look.text, true);
    if !low {
        let room = rect.max.x - 8.0 - left;
        let fits = |text: &&String| Txt::new(*text).size(12.0).even().galley(ui, f32::INFINITY).size().x <= room;
        if let Some(under) = under.iter().find(fits) {
            line(under, top + LINE, look.text.gamma_multiply(0.86), false);
        }
    }
}

/// A long event as a bar over its days.
pub fn bar(ui: &Ui, painter: &Painter, rect: Rect, event: &Occurrence, edges: (bool, bool), look: Look, twelve: bool) {
    look.body(painter, rect, corners(edges.0, edges.1, edges.0, edges.1), event.color, edges.0);
    let t = theme();
    let tint = t.tint(event.color);
    let left = if rect.width() < 40.0 { 8.0 } else { 11.0 };
    let room = Rect::from_min_max(rect.min + vec2(left, 0.0), rect.max - vec2(5.0, 0.0));
    if room.width() < 10.0 || rect.height() < LINE {
        return;
    }
    let ink = match () {
        _ if look.lands => t.accent_text,
        _ if look.past => tint.text.gamma_multiply(0.78),
        _ => tint.text,
    };
    let used = put(ui, painter, Txt::new(named(&event.title)).size(12.0).line(LINE).medium().color(ink), room);
    if !event.all_day && edges.0 && room.width() - used > 66.0 {
        let time = Txt::new(clock_text(event.start.time(), twelve)).size(12.0).line(LINE).color(ink);
        put(ui, painter, time, room.with_min_x(room.min.x + used + 8.0));
    }
}

/// A short event on its day in a month.
pub fn dot(ui: &Ui, painter: &Painter, rect: Rect, event: &Occurrence, look: Look, twelve: bool) {
    let t = theme();
    let solid = t.tint(event.color).solid;
    let solid = if look.past { solid.gamma_multiply(0.6) } else { solid };
    if rect.width() < 20.0 {
        painter.circle_filled(rect.center(), 3.0, solid);
        return;
    }
    let bar = Occurrence { all_day: true, ..event.clone() };
    let time = clock_text(event.start.time(), twelve);
    let time = Txt::new(time).size(12.0).line(LINE).even().one_line().galley(ui, 80.0);
    let whole = title_width(ui, named(&event.title));
    let room = rect.width() - 16.0;
    self::bar(ui, painter, rect, &bar, (true, true), look, twelve);
    if whole.min(room) + 8.0 + time.size().x <= room {
        let ink = t.tint(event.color).text.gamma_multiply(if look.past { 0.6 } else { 0.78 });
        let at = pos2(rect.max.x - 7.0 - time.size().x, rect.center().y - time.size().y / 2.0);
        painter.galley_with_override_text_color(at, time, if look.lands { t.accent_text } else { ink });
    }
}

/// A task on its day.
pub fn task(ui: &Ui, painter: &Painter, rect: Rect, task: &Due, look: Look, _tick_over: bool) {
    let t = theme();
    if rect.width() < 20.0 {
        painter.circle_stroke(rect.center(), 3.5, Stroke::new(1.5, t.muted));
        return;
    }
    let round = CornerRadius::same(RADIUS);
    if look.lands || look.left {
        look.body(painter, rect, round, Tint::Neutral, false);
    } else if look.over || look.selected {
        painter.rect_filled(rect, round, if look.selected { t.picked } else { t.hover });
    }
    let room = Rect::from_min_max(pos2(rect.min.x + 26.0, rect.min.y), pos2(rect.max.x - 5.0, rect.max.y));
    let ink = match () {
        _ if look.lands => t.accent_text,
        _ if task.done => t.faint,
        _ => t.text,
    };
    put(ui, painter, Txt::new(named(&task.title)).size(12.0).line(LINE).strike(task.done).color(ink), room);
}

/// The hours of an event, with its days when it has several.
fn span(event: &Occurrence, twelve: bool) -> String {
    let (first, last) = (event.start.date(), last_day(event));
    if first == last {
        return hours(event, twelve);
    }
    let day = |date: Date| date.strftime("%-d %b").to_string();
    if event.all_day {
        return format!("{} to {}", day(first), day(last));
    }
    let at = |at: &jiff::ZonedDateTime| format!("{} {}", day(at.date()), clock_text(at.time(), twelve));
    format!("{} to {}", at(&event.start), at(&event.end))
}

/// What a screen reader says about an event.
pub fn say(event: &Occurrence, twelve: bool) -> String {
    format!("{}, {}", named(&event.title), span(event, twelve))
}

/// All of an event on a line, or `None` when its title fits.
fn line_tip(ui: &Ui, rect: Rect, event: &Occurrence, twelve: bool) -> Option<String> {
    let fits = title_width(ui, named(&event.title)) + 20.0 <= rect.width() && rect.width() >= 110.0;
    (!fits).then(|| all_of(event, twelve))
}

fn all_of(event: &Occurrence, twelve: bool) -> String {
    let place = if event.location.is_empty() { String::new() } else { format!("\n{}", event.location) };
    format!("{}\n{}{place}", named(&event.title), span(event, twelve))
}

/// The first web address of an event: in its place, then in its description.
pub fn link_of(event: &Event) -> Option<String> {
    let words = event.location.split_whitespace().chain(event.description.split_whitespace());
    let addresses = words.filter_map(|word| word.find("https://").map(|at| &word[at..]));
    let trimmed = addresses.map(|a| a.trim_end_matches(|c: char| ".,;:!?)]}>'\"".contains(c)));
    trimmed.into_iter().find(|a| core_model::canvas::board::is_web_link(a)).map(String::from)
}

pub fn host_of(link: &str) -> &str {
    let rest = link.split_once("://").map_or(link, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

pub fn open_link(shell: &Shell, link: &str) {
    shell.ctx.open_url(egui::OpenUrl::new_tab(link));
}

// On the calendar

/// How an event is drawn.
#[derive(Clone, Copy, PartialEq)]
pub enum Shape {
    /// Between the hours.
    Block,
    /// Over its days.
    Bar,
    /// On a line of its day.
    Dot,
}

/// Where an event is drawn.
pub struct Spot<'a> {
    pub rect: Rect,
    pub shape: Shape,
    pub day: Date,
    /// Whether its start and its end are here.
    pub edges: (bool, bool),
    /// Outside the month that is shown.
    pub away: bool,
    /// Where the present minute is, on the screen.
    pub now: f32,
    /// What lies over it, further right.
    pub over: &'a [Rect],
}

impl Spot<'_> {
    /// The part that the line of now crosses.
    fn crossed(&self) -> Option<Rect> {
        let over = self.over.iter().filter(|o| o.y_range().contains(self.now)).map(|o| o.min.x);
        let end = over.fold(self.rect.max.x, f32::min);
        self.rect.y_range().contains(self.now).then(|| self.rect.with_max_x(end))
    }
}

/// What the keyboard is on.
#[derive(Clone, PartialEq)]
pub enum On {
    Event(Id, Date),
    Task(Id),
}

impl Calendar {
    /// An event that can be opened, moved, made longer and deleted.
    pub fn event(&mut self, ui: &mut Ui, shell: &mut Shell, event: &Occurrence, spot: Spot) {
        let Spot { rect, shape, day, edges, away, over, now } = spot;
        // While its form is open it looks as the form says.
        let form = self.quick.as_ref().filter(|quick| quick.is_for(event));
        if form.is_some_and(Quick::is_elsewhere) {
            return;
        }
        let typed = form.map(|quick| quick.over(event));
        let event = typed.as_ref().unwrap_or(event);
        let id = egui::Id::unique(("calendar event", event.event.as_str(), event.key, day));
        let response = ui.interact(rect, id, Sense::click_and_drag());
        let twelve = shell.config.twelve_hour;
        let mut look = Look::of(shell, event);
        let own = On::Event(event.event.clone(), event.key);
        look.selected |= form.is_some() || self.chosen.as_ref() == Some(&own);
        let quiet = self.held.is_none() && self.quick.is_none();
        (look.over, look.left, look.away) = (response.hovered() && quiet, self.holds(event), away);
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, look.selected, say(event, twelve)));
        let mut whole = true;
        if ui.is_rect_visible(rect) {
            let painter = look.painter(ui);
            match shape {
                Shape::Block => {
                    let (words, all) = paint_block(ui, &painter, rect, event, edges, look, twelve, (over, now));
                    whole = all && (event.location.is_empty() || rect.height() >= LOW);
                    self.crossed.extend(spot.crossed().map(|part| (part, words)));
                }
                Shape::Bar => bar(ui, &painter, rect, event, edges, look, twelve),
                Shape::Dot => dot(ui, &painter, rect, event, look, twelve),
            }
        }
        focus_ring(ui, &response, rect, RADIUS);
        if response.has_focus() {
            self.on = Some(own.clone());
        }
        let grip_at = |at: Pos2| grip(shape, event, rect, edges, at);
        self.show_grip(ui, &response, shape, grip_at);
        if Self::pulled(&response) {
            let grip = ui.input(|i| i.pointer.press_origin()).map_or(Grip::Move, grip_at);
            let shown = shell.ws.get(&event.event).and_then(|e| recur::appearance(e, event.key));
            if let Some(shown) = shown {
                let spot = (grip == Grip::Move).then_some((rect, shape));
                let load = Load::Event { shown: Box::new(shown), key: event.key, grip };
                self.grab(ui, load, Some(event.clone()), spot);
            }
        } else if response.double_clicked() {
            self.quick = None;
            parts::open_event(shell, event);
        } else if response.clicked() && !self.dismissed && self.quick.is_none() {
            self.quick = Quick::open(shell, event, rect);
            self.chosen = Some(own);
        }
        if pressed_delete(ui, &response) {
            scope::delete(shell, &event.event, Some(event.key));
        }
        event_menu(shell, &response, event);
        if quiet
            && response.hovered()
            && let Some(tip) = match shape {
                Shape::Block => (!whole).then(|| all_of(event, twelve)),
                _ => line_tip(ui, rect, event, twelve),
            }
        {
            response.on_hover_text(tip);
        }
    }

    fn show_grip(&self, ui: &Ui, response: &Response, shape: Shape, grip_at: impl Fn(Pos2) -> Grip) {
        if self.held.is_some() || response.hover_pos().is_none_or(|at| grip_at(at) == Grip::Move) {
            return;
        }
        let vertical = shape == Shape::Block;
        let cursor = if vertical { egui::CursorIcon::ResizeVertical } else { egui::CursorIcon::ResizeHorizontal };
        ui.ctx().set_cursor_icon(cursor);
    }

    /// A task between the hours: it can be opened, ticked, moved and made
    /// longer.
    pub fn block_of_task(&mut self, ui: &mut Ui, shell: &mut Shell, task: &Planned, spot: Spot) {
        let Spot { rect, day, edges, over, now, .. } = spot;
        let due = &task.due;
        let id = egui::Id::unique(("calendar block", due.task.as_str(), day));
        let response = ui.interact(rect, id, Sense::click_and_drag());
        let target = Ref::new(RefKind::Task, due.task.clone());
        let look = self.look_at(ui, shell, &response, &due.task);
        let twelve = shell.config.twelve_hour;
        let name = format!("{}, {}, planned task", named(&due.title), hours_to(&task.takes, twelve));
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, look.selected, &name));
        let mut whole = true;
        if ui.is_rect_visible(rect) {
            let (words, all) = paint_planned(ui, &look.painter(ui), rect, task, look, (over, now));
            whole = all || title_width(ui, named(&due.title)) + 36.0 <= rect.width();
            self.crossed.extend(spot.crossed().map(|part| (part, words)));
            if rect.width() >= 26.0 {
                self.tick(ui, shell, due, id, box_in(rect).intersect(rect), look);
            }
        }
        focus_ring(ui, &response, rect, RADIUS);
        let grip_at = |at: Pos2| grip(Shape::Block, &task.takes, rect, edges, at);
        self.show_grip(ui, &response, Shape::Block, grip_at);
        if Self::pulled(&response) {
            let grip = ui.input(|i| i.pointer.press_origin()).map_or(Grip::Move, grip_at);
            self.grab_block(ui, task, grip, rect);
        } else if response.clicked() && !self.dismissed && self.quick.is_none() {
            shell.open(&target);
        }
        if pressed_delete(ui, &response) {
            shell.run(Cmd::Delete(vec![target]));
        }
        context(&response, 210.0, |ui| task_menu(ui, shell, &due.task));
        if !whole && self.held.is_none() && self.quick.is_none() && response.hovered() {
            response.on_hover_text(format!("{}\n{}", named(&due.title), hours_to(&task.takes, twelve)));
        }
    }

    fn look_at(&mut self, ui: &Ui, shell: &Shell, response: &Response, task: &Id) -> Look {
        let quiet = self.held.is_none() && self.quick.is_none();
        if response.hovered() && quiet {
            point_at(ui.ctx(), task);
        }
        if response.has_focus() {
            self.on = Some(On::Task(task.clone()));
        }
        Look {
            selected: shell.peek.as_ref().is_some_and(|p| p.id == *task),
            over: quiet && (response.contains_pointer() || is_pointed(ui.ctx(), task)),
            left: self.holds_task(task),
            ..Look::default()
        }
    }

    fn tick(&mut self, ui: &mut Ui, shell: &mut Shell, due: &Due, id: egui::Id, at: Rect, look: Look) {
        let mut mark = ui.new_child(UiBuilder::new().id_salt((id, "mark")).max_rect(at));
        if look.left || look.away {
            mark.multiply_opacity(LEFT);
        }
        mark.set_clip_rect(at.expand(1.0).intersect(ui.clip_rect()));
        let label = format!("Done: {}", named(&due.title));
        if checkbox_sized(&mut mark, due.done, &label, theme().muted, BOX).clicked() {
            parts::toggle_done(shell, &due.task);
        }
    }

    /// A task on a day, with a box to tick. On its last day, when it is
    /// planned for another one, it has a flag.
    pub fn task(&mut self, ui: &mut Ui, shell: &mut Shell, due: &Due, rect: Rect, away: bool) {
        let id = egui::Id::unique(("calendar task", due.task.as_str(), due.date));
        let response = ui.interact(rect, id, Sense::click_and_drag());
        let target = Ref::new(RefKind::Task, due.task.clone());
        let look = Look { away, ..self.look_at(ui, shell, &response, &due.task) };
        let deadline = shell.ws.tasks.get(&due.task).is_some_and(|t| is_deadline(t, due.date));
        let name = named(&due.title);
        let said = if deadline { format!("{name}, due") } else { name.to_string() };
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, look.selected, &said));
        if ui.is_rect_visible(rect) {
            let painter = look.painter(ui);
            task(ui, &painter, rect, due, look, false);
            if rect.width() < 20.0 {
            } else if deadline {
                icons::paint(&painter, "flag", pos2(rect.min.x + 14.0, rect.center().y), 13.0, theme().danger, false);
            } else {
                let at = Rect::from_center_size(pos2(rect.min.x + 14.0, rect.center().y), Vec2::splat(17.0));
                self.tick(ui, shell, due, id, at, look);
            }
        }
        focus_ring(ui, &response, rect, RADIUS);
        if Self::pulled(&response) {
            self.grab_due(ui, shell, due, rect);
        } else if response.clicked() && !self.dismissed && self.quick.is_none() {
            shell.open(&target);
        }
        if pressed_delete(ui, &response) {
            shell.run(Cmd::Delete(vec![target]));
        }
        context(&response, 210.0, |ui| task_menu(ui, shell, &due.task));
        if title_width(ui, name) + 32.0 > rect.width() && self.held.is_none() && response.hovered() {
            response.on_hover_text(name);
        }
    }
}

pub fn pressed_delete(ui: &Ui, response: &Response) -> bool {
    response.has_focus() && ui.input(|i| i.modifiers.is_none() && i.key_pressed(Key::Delete))
}

/// Which part of an event the pointer took hold of.
pub fn grip(shape: Shape, event: &Occurrence, rect: Rect, edges: (bool, bool), at: Pos2) -> Grip {
    let whole_days = is_bar(event) && event.all_day;
    let edge = |length: f32| (length / 4.0).min(6.0);
    match shape {
        Shape::Block if edges.1 && at.y > rect.max.y - edge(rect.height()) => Grip::End,
        Shape::Block if edges.0 && rect.height() > 36.0 && at.y < rect.min.y + 4.0 => Grip::Start,
        Shape::Bar if whole_days && edges.1 && at.x > rect.max.x - edge(rect.width()) => Grip::End,
        Shape::Bar if whole_days && edges.0 && at.x < rect.min.x + edge(rect.width()) => Grip::Start,
        _ => Grip::Move,
    }
}

/// Gives all of an event another color.
pub fn recolor(shell: &mut Shell, id: &Id, tint: Tint) {
    shell.ws.change::<Event>("Change color", id, |event| event.color = tint);
}

/// The event as a task of its day, linked to it. The event stays.
pub fn make_task(shell: &mut Shell, id: &Id, key: Date) {
    let Some(event) = shell.ws.get::<Event>(id).and_then(|e| recur::appearance(e, key)) else { return };
    let mut task = Task::new(event.title.clone());
    task.description = event.description.clone();
    task.project = event.project.clone();
    task.links = vec![Ref::new(RefKind::Event, id.clone())];
    task.plan(Some(event.when.first_date()), None);
    shell.ws.put("Add task", task);
    shell.offer_undo("Task added");
}

pub fn event_menu(shell: &mut Shell, response: &Response, event: &Occurrence) {
    context(response, 200.0, |ui| {
        if Item::new("Open").icon("inspector").show(ui) {
            parts::open_event(shell, event);
        }
        event_items(ui, shell, event);
    });
}

/// What can be done with an event, besides opening it. Returns whether
/// something was chosen.
pub fn event_items(ui: &mut Ui, shell: &mut Shell, event: &Occurrence) -> bool {
    let link = shell.ws.get::<Event>(&event.event).and_then(link_of);
    if let Some(link) = link
        && Item::new("Open link").icon("external").show(ui)
    {
        open_link(shell, &link);
        return true;
    }
    let picked = submenu(ui, Item::new("Color").icon("palette"), 190.0, |ui| tint_menu(ui, Some(event.color)));
    if let Some(tint) = picked.flatten() {
        recolor(shell, &event.event, tint);
        return true;
    }
    if Item::new("Duplicate").icon("duplicate").keys("Ctrl+D").show(ui) {
        event_details::duplicate(shell, &event.event, event.key);
        return true;
    }
    if Item::new("Make a task").icon("tasks").show(ui) {
        make_task(shell, &event.event, event.key);
        return true;
    }
    if Item::new("Export as .ics").icon("export").show(ui) {
        event_details::export(shell, &event.event);
        return true;
    }
    menu_line(ui);
    let gone = Item::new("Delete").icon("trash").keys("Del").danger().show(ui);
    if gone {
        scope::delete(shell, &event.event, Some(event.key));
    }
    gone
}
