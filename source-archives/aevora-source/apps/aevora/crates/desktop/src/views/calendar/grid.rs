//! A day or some days with their hours.

use super::drag::{Load, STEP, Slot};
use super::entry::{self, Look};
use super::layout::{DAY, Piece, fit, is_bar, lanes, last_day, minute_of, pieces, seen};
use super::period::{LEAST, Line, Period};
use super::{Calendar, Goal, Mode, Quick, Shape, Spot, day_id, days_between, hour_at};
use crate::kit::{IconBtn, Item, Txt, clock_text, focus_ring, follow_the_minute, menu, menu_line, touch};
use crate::parts;
use crate::shell::Shell;
use crate::theme::{mix, theme};
use crate::views::event_details::zone;
use core_model::calendar::Occurrence;
use core_model::time::{self, add_days};
use eframe::egui;
use egui::{
    Color32, CornerRadius, EventFilter, PointerButton, Pos2, Rect, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};
use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;

/// How high an hour is, and how far that can be changed.
pub const HOUR: f32 = 48.0;
const LOWEST: f32 = 24.0;
const HIGHEST: f32 = 96.0;
/// So that the last column does not touch the edge.
const EDGE: f32 = 4.0;
const HEAD: f32 = 38.0;
const LINE: f32 = 22.0;
const ROW: f32 = LINE + 3.0;
/// Over and under what takes whole days.
const PAD: f32 = 6.0;
/// Space over midnight, for its label.
const LEAD: f32 = 10.0;
/// Lines over the hours before the rest is folded away.
const FOLDED: usize = 3;
/// The column with the hours, and the same with a second zone.
const GUTTER: f32 = 60.0;
const ZONE: f32 = 58.0;
/// From this width on "All day" and its arrow fit beside each other.
const BESIDE: f32 = 68.0;

/// Where days and hours are on the screen.
#[derive(Clone, Copy, Debug)]
struct Grid {
    first: Date,
    days: usize,
    /// The width of the column with the names of the hours.
    gutter: f32,
    left: f32,
    column: f32,
    /// The part of the hours that can be seen.
    view: Rect,
    /// Where midnight is.
    top: f32,
    /// How high an hour is.
    hour: f32,
}

impl Grid {
    fn x(&self, day: usize) -> f32 {
        (self.left + self.column * day as f32).round()
    }

    fn y(&self, minute: i32) -> f32 {
        self.top + minute as f32 * self.hour / 60.0
    }

    fn day_at(&self, x: f32) -> Date {
        let day = ((x - self.left) / self.column).floor().clamp(0.0, self.days as f32 - 1.0);
        add_days(self.first, day as i64)
    }

    fn minute_at(&self, y: f32) -> i32 {
        (((y - self.top) * 60.0 / self.hour).round() as i32).clamp(0, DAY)
    }

    /// A place over the hours means the whole day, unless it `stays` in them.
    fn slot(&self, at: Pos2, stays: bool) -> Slot {
        let date = self.day_at(at.x);
        if at.y < self.view.min.y && !stays {
            return Slot::day(date);
        }
        Slot::at(date, self.minute_at(at.y.clamp(self.view.min.y, self.view.max.y)))
    }

    fn column(&self, day: usize) -> Rect {
        Rect::from_min_max(pos2(self.x(day), self.top), pos2(self.x(day + 1), self.y(DAY)))
    }

    fn area(&self, day: usize, from: i32, to: i32) -> Rect {
        let (from, to) = seen(from, to, LEAST);
        Rect::from_min_max(pos2(self.x(day) + 2.0, self.y(from) + 0.5), pos2(self.x(day + 1) - 7.0, self.y(to) - 1.0))
    }

    fn place(&self, day: usize, piece: &Piece) -> Rect {
        let whole = self.area(day, piece.from, piece.to);
        let (from, to) = piece.across();
        let gap = if to < 1.0 { 2.0 } else { 0.0 };
        let x = |part: f32| whole.min.x + whole.width() * part;
        Rect::from_x_y_ranges(x(from)..=x(to) - gap, whole.y_range())
    }
}

impl Calendar {
    pub fn hours(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let (first, days) = self.span(shell);
        let asked = self.asked(shell);
        let period = Period::get(&mut self.period, shell, &asked);
        let ghost = self.ghost();
        let area = ui.max_rect();
        let second = self.second_zone(shell);
        let own = if shell.config.twelve_hour { GUTTER + 8.0 } else { GUTTER };
        let own = if area.width() < 560.0 { own - 10.0 } else { own };
        let gutter = own + if second.is_some() { ZONE } else { 0.0 };
        let left = area.min.x + gutter;
        let column = (area.max.x - EDGE - left) / days as f32;
        let hour = self.hour;
        let mut grid = Grid { first, days, gutter, left, column, view: area, top: area.min.y, hour };
        let mut y = area.min.y;
        weekend(ui, &grid, area);
        self.day_names(ui, shell, &grid, y);
        self.zones(ui, shell, &grid, y, own, second.as_ref().map(|(name, _)| name.as_str()));
        y += HEAD;
        // They go under what takes whole days.
        let lines: Vec<_> = (0..days).map(|_| ui.painter().add(egui::Shape::Noop)).collect();
        y += self.strip(ui, shell, &period, &grid, ghost.as_ref(), y);
        let line = Stroke::new(1.0, theme().line);
        ui.painter().hline(area.min.x..=area.max.x, y, line);
        for (day, slot) in lines.into_iter().enumerate() {
            let x = grid.x(day);
            ui.painter().set(slot, egui::Shape::line_segment([pos2(x, area.min.y + HEAD), pos2(x, y)], line));
        }
        grid.view = Rect::from_min_max(pos2(area.min.x, y + 1.0), area.max);
        let goal = self.goal.take();
        let mut scroll = ScrollArea::vertical().id_salt("calendar hours").auto_shrink(false);
        if goal == Some(Goal::Start) {
            scroll = scroll.vertical_scroll_offset(start_offset(shell, &grid, grid.view.height()));
        }
        let wanted = self.stretch_hours(ui, &mut grid);
        if let Some(offset) = wanted.or(self.again.take()) {
            scroll = scroll.vertical_scroll_offset(offset);
        }
        let mut inside = ui.new_child(UiBuilder::new().id_salt("hours").max_rect(grid.view));
        // Hours that just got higher do not swing back to where they ended before.
        inside.spacing_mut().scroll.kinetic.rubber_band &= wanted.is_none();
        inside.set_clip_rect(grid.view.intersect(ui.clip_rect()));
        let shown = scroll.show(&mut inside, |ui| {
            let size = vec2(ui.available_width(), LEAD * 2.0 + grid.hour * 24.0);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            grid.top = rect.min.y + LEAD;
            self.bring_into_view(ui, shell, &grid, goal);
            let now = present(shell, &grid);
            hour_lines(ui, shell, &grid, now, second.as_ref().map(|(_, zone)| zone));
            if let Some((_, minute)) = now {
                now_over_all(ui, shell, &grid, minute);
            }
            for day in 0..days {
                self.empty_time(ui, shell, &grid, &period, day);
            }
            self.crossed.clear();
            for day in 0..days {
                self.column(ui, shell, &grid, &period, day);
            }
            if let Some((day, minute)) = now {
                let x = egui::Rangef::new(grid.x(day), grid.x(day + 1));
                parts::now_line(ui.painter(), x, grid.y(minute), &self.crossed);
            }
            self.chosen(ui, &grid);
            if let Some(ghost) = &ghost {
                self.hours_ghost(ui, shell, &grid, &period, ghost);
            }
            self.push_edges(ui, &grid);
        });
        self.offset = shown.state.clamped_offset().y;
        // How far the hours scroll is limited by how high they were before.
        if let Some(offset) = wanted.filter(|offset| *offset > self.offset + 1.0) {
            self.again = Some(offset);
            ui.ctx().request_discard("the hours got higher");
        }
        self.place = Some(Box::new(move |at, stays| grid.slot(at, stays)));
    }

    /// Ctrl with the wheel, plus and minus make the hours higher or lower. What
    /// is under the pointer stays there. Returns how far the hours are scrolled
    /// then.
    fn stretch_hours(&mut self, ui: &Ui, grid: &mut Grid) -> Option<f32> {
        let at = ui.input(|i| i.pointer.hover_pos()).filter(|at| grid.view.contains(*at));
        let pinch = if at.is_some() { ui.input(|i| i.zoom_delta()) } else { 1.0 };
        let by = pinch * std::mem::replace(&mut self.closer, 1.0);
        let hour = (grid.hour * by).clamp(LOWEST, HIGHEST);
        if by == 1.0 || (hour - grid.hour).abs() < 0.01 {
            return None;
        }
        let place = at.map_or(grid.view.height() / 2.0, |at| at.y - grid.view.min.y);
        let offset = (self.offset + place - LEAD) * hour / grid.hour + LEAD - place;
        (grid.hour, self.hour) = (hour, hour);
        Some(offset.max(0.0))
    }

    /// The other zone whose hours stand beside those of this computer.
    fn second_zone(&self, shell: &Shell) -> Option<(String, TimeZone)> {
        let name = shell.config.second_zone.clone().filter(|_| self.width >= super::NARROW)?;
        let zone = TimeZone::get(&name).ok()?;
        Some((name, zone))
    }

    /// Over the hours: the cities of both zones, or the way to a second one.
    fn zones(&mut self, ui: &mut Ui, shell: &mut Shell, grid: &Grid, y: f32, own: f32, second: Option<&str>) {
        if self.width < super::NARROW {
            return;
        }
        let here = time::zone_name(&time::local_zone());
        let line = |left: f32, right: f32| Rect::from_min_max(pos2(left, y + 7.0), pos2(right, y + HEAD - 7.0));
        let start = grid.left - grid.gutter;
        let Some(second) = second else {
            let place = Rect::from_center_size(pos2(grid.left - 22.0, y + HEAD / 2.0), Vec2::splat(24.0));
            let mut child = ui.new_child(UiBuilder::new().id_salt("zone").max_rect(place));
            let button = IconBtn::new("plus", "Add a time zone").sized(24.0, 14.0).show(&mut child);
            if let Some(zone) = zone::choose(&button, "", &here).filter(|zone| *zone != here) {
                shell.config.second_zone = Some(zone);
                shell.save_config();
            }
            return;
        };
        let t = theme();
        let own_name = Txt::tick(zone::city(&here)).galley(ui, own - 14.0);
        let own_line = line(grid.left - own, grid.left - 8.0);
        let at = pos2(own_line.max.x - own_name.size().x, own_line.center().y - own_name.size().y / 2.0);
        ui.painter().galley(at, own_name, t.muted);
        let place = line(start + 4.0, start + ZONE + 2.0);
        let button = ui.interact(place, egui::Id::unique("second zone"), Sense::click());
        let city = zone::city(second);
        button.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Time zone: {city}")));
        ui.painter().rect_filled(place, CornerRadius::same(5), touch(&button));
        let words = Txt::tick(&city).galley(ui, place.width() - 8.0);
        let at = pos2(place.max.x - 4.0 - words.size().x, place.center().y - words.size().y / 2.0);
        ui.painter().galley(at, words, t.muted);
        focus_ring(ui, &button, place, 5);
        let mut gone = false;
        let chosen = menu(&button, 252.0, |ui| {
            gone = Item::new("Remove this time zone").icon("close").show(ui);
            menu_line(ui);
            zone::list(ui, button.id, second, &here)
        });
        if gone {
            shell.config.second_zone = None;
            shell.save_config();
        } else if let Some(zone) = chosen.flatten() {
            shell.config.second_zone = Some(zone).filter(|zone| *zone != here);
            shell.save_config();
        }
    }

    /// The days over their columns. Clicking one opens it.
    fn day_names(&mut self, ui: &mut Ui, shell: &Shell, grid: &Grid, y: f32) {
        let t = theme();
        let alone = self.mode == Mode::Day;
        for day in 0..grid.days {
            let date = add_days(grid.first, day as i64);
            let rect = Rect::from_min_max(pos2(grid.x(day), y), pos2(grid.x(day + 1), y + HEAD));
            let today = date == shell.today;
            let tight = grid.column < 62.0;
            let name = date.strftime(if alone { "%A" } else { "%a" }).to_string();
            let name = if tight { name.chars().take(1).collect() } else { name };
            let ink = if today { t.text } else { t.muted };
            let name = Txt::new(name).size(13.0).line(20.0).color(ink).one_line();
            let name = if today { name.medium() } else { name }.galley(ui, 200.0);
            let ink = if today { t.on_accent } else { t.muted };
            let number = Txt::new(date.day().to_string()).size(13.0).line(20.0).color(ink).even();
            let number = if today { number.semibold() } else { number }.galley(ui, 40.0);
            let round = if today { (number.size().x + 8.0).max(22.0) } else { number.size().x };
            let gap = if tight { 3.0 } else { 5.0 };
            let whole = name.size().x + gap + round;
            let from = rect.center().x - whole / 2.0;
            let middle = rect.center().y;
            let words = Rect::from_center_size(rect.center(), vec2(whole + 14.0, 26.0));
            if !alone {
                let id = egui::Id::unique(("calendar day name", date));
                let response = ui.interact(rect, id, Sense::click());
                let label = date.strftime("Open %A %-d %B").to_string();
                response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
                ui.painter().rect_filled(words, CornerRadius::same(6), touch(&response));
                focus_ring(ui, &response, words, 6);
                if response.clicked() {
                    self.open_day(date);
                }
            }
            let end = from + name.size().x + gap;
            ui.painter().galley(pos2(from, middle - name.size().y / 2.0), name, t.muted);
            if today {
                let box_ = Rect::from_min_size(pos2(end, middle - 11.0), vec2(round, 22.0));
                ui.painter().rect_filled(box_, CornerRadius::same(6), t.accent);
            }
            let at = pos2(end + (round - number.size().x) / 2.0, middle - number.size().y / 2.0);
            ui.painter().galley(at, number, ink);
        }
    }

    /// What takes whole days, over the hours. Returns its height.
    fn strip(
        &mut self,
        ui: &mut Ui,
        shell: &mut Shell,
        period: &Period,
        grid: &Grid,
        ghost: Option<&Occurrence>,
        y: f32,
    ) -> f32 {
        let strips = &period.rows[0];
        let lines = strips.iter().map(|s| s.lane + 1).max().unwrap_or(0);
        let (shown, left) = fit(strips, grid.days, if self.unfolded { usize::MAX } else { FOLDED });
        let used = lines.min(if self.unfolded { lines } else { FOLDED }).max(1);
        let room = (ui.max_rect().height() * 0.4).max(ROW);
        let height = (used as f32 * ROW).min(room) + PAD;
        let rect = Rect::from_min_size(pos2(grid.left, y), vec2(grid.column * grid.days as f32, height));
        self.strip_label(ui, grid, y, lines > FOLDED);
        for day in 0..grid.days {
            let area = Rect::from_min_max(pos2(grid.x(day), y), pos2(grid.x(day + 1), y + height));
            self.empty_day(ui, add_days(grid.first, day as i64), area);
        }
        let mut child = ui.new_child(UiBuilder::new().id_salt("whole days").max_rect(rect));
        child.set_clip_rect(rect.intersect(ui.clip_rect()));
        ScrollArea::vertical().id_salt("calendar strip").auto_shrink(false).show(&mut child, |ui| {
            let size = vec2(rect.width(), used as f32 * ROW);
            let (inner, _) = ui.allocate_exact_size(size, Sense::hover());
            for (strip, _) in strips.iter().zip(&shown).filter(|(_, shown)| **shown) {
                let area = line_area(grid, inner.min.y, strip.from, strip.to, strip.lane, (strip.starts, strip.ends));
                let day = add_days(grid.first, strip.from as i64);
                match period.lines[strip.item] {
                    Line::Event(i) => {
                        let edges = (strip.starts, strip.ends);
                        let spot = Spot { rect: area, shape: Shape::Bar, day, edges, away: false, now: 0.0, over: &[] };
                        self.event(ui, shell, &period.events[i], spot);
                    }
                    Line::Task(i) => self.task(ui, shell, &period.tasks[i], area, false),
                }
            }
            for (day, count) in left.iter().enumerate().filter(|(_, count)| **count > 0) {
                let area = line_area(grid, inner.min.y, day, day, FOLDED - 1, (true, true));
                if more(ui, area, add_days(grid.first, day as i64), *count) {
                    self.unfolded = true;
                }
            }
            if let Some(ghost) = ghost.filter(|g| is_bar(g)) {
                let days = [(ghost.start.date(), last_day(ghost))];
                for part in lanes(&days, grid.first, grid.days) {
                    let free = |lane: &usize| {
                        !strips.iter().any(|s| s.lane == *lane && s.from <= part.to && s.to >= part.from)
                    };
                    let lane = (0..used).find(free).unwrap_or(0);
                    let edges = (part.starts, part.ends);
                    let area = line_area(grid, inner.min.y, part.from, part.to, lane, edges);
                    entry::bar(ui, ui.painter(), area, ghost, edges, Look::LANDS, shell.config.twelve_hour);
                    self.beside(area, part.starts);
                }
            }
            self.task_ghost(ui, |date| {
                let day = (date - grid.first).get_days();
                let day = usize::try_from(day).ok().filter(|d| *d < grid.days)?;
                let free = |lane: &usize| !strips.iter().any(|s| s.lane == *lane && (s.from..=s.to).contains(&day));
                let lane = (0..used).find(free).unwrap_or(0);
                Some(line_area(grid, inner.min.y, day, day, lane, (true, true)))
            });
        });
        height
    }

    fn strip_label(&mut self, ui: &mut Ui, grid: &Grid, y: f32, can_fold: bool) {
        let corner = Rect::from_min_size(pos2(grid.left - grid.gutter, y), vec2(grid.gutter, ROW + PAD));
        let mut right = corner.max.x - 10.0;
        if can_fold {
            // In a narrow column the arrow stands under the words.
            let under = if grid.gutter < BESIDE { ROW } else { 0.0 };
            let at = pos2(corner.max.x - 13.0, corner.center().y + under);
            let button = Rect::from_center_size(at, Vec2::splat(20.0));
            let mut child = ui.new_child(UiBuilder::new().id_salt("fold").max_rect(button));
            let (icon, label) =
                if self.unfolded { ("chevron-up", "Show fewer lines") } else { ("chevron-down", "Show all lines") };
            if IconBtn::new(icon, label).sized(20.0, 12.0).show(&mut child).clicked() {
                self.unfolded = !self.unfolded;
            }
            if under == 0.0 {
                right = button.min.x;
            }
        } else {
            self.unfolded = false;
        }
        let galley = Txt::tick("All day").galley(ui, grid.gutter);
        let left = (right - galley.size().x).max(corner.min.x + 3.0);
        ui.painter().galley(pos2(left, corner.center().y - galley.size().y / 2.0), galley, theme().faint);
    }

    /// Empty room of a whole day. A click or a drag makes an event there.
    pub fn empty_day(&mut self, ui: &mut Ui, date: Date, area: Rect) {
        let id = egui::Id::unique(("calendar whole day", date));
        let response = ui.interact(area, id, Sense::DRAG | Sense::CLICK);
        if response.drag_started_by(PointerButton::Primary) {
            self.grab(ui, Load::Empty, None, None);
        } else if response.clicked() && !self.dismissed && self.quick.is_none() {
            self.quick = Some(Quick::new(days_between(date, date)));
        }
    }

    fn empty_time(&mut self, ui: &mut Ui, shell: &Shell, grid: &Grid, period: &Period, day: usize) {
        let date = add_days(grid.first, day as i64);
        let area = grid.column(day);
        let response = ui.interact(area, day_id(date), Sense::click_and_drag());
        let count = period.columns[day].len();
        response.widget_info(|| WidgetInfo::labeled(Role::Group, true, day_label(date, count)));
        if response.gained_focus() && response.focused_via().is_some() {
            let minute = self.slot.and_then(|s| s.minute).unwrap_or(i32::from(shell.config.day_starts) * 60);
            self.choose(shell, Slot::at(date, minute));
        }
        if response.has_focus() {
            let keep = EventFilter { horizontal_arrows: true, vertical_arrows: true, ..EventFilter::default() };
            ui.memory_mut(|m| m.set_focus_lock_filter(response.id, keep));
        }
        if response.drag_started_by(PointerButton::Primary) {
            self.slot = None;
            self.grab(ui, Load::Empty, None, None);
        } else if response.clicked() {
            self.chosen = None;
            let by_pointer = ui.input(|i| i.pointer.any_released());
            match response.interact_pointer_pos().filter(|_| by_pointer) {
                None => self.new_here(shell),
                Some(at) if !self.dismissed && self.quick.is_none() => {
                    let minute = grid.minute_at(at.y).div_euclid(STEP * 2) * STEP * 2;
                    self.slot = None;
                    self.quick = Some(Quick::new(hour_at(date, minute.min(DAY - STEP * 2))));
                }
                Some(_) => {}
            }
        }
    }

    fn column(&mut self, ui: &mut Ui, shell: &mut Shell, grid: &Grid, period: &Period, day: usize) {
        let date = add_days(grid.first, day as i64);
        let minute = minute_of(time::local(shell.now).datetime());
        let now = if date == shell.today { grid.y(minute) } else { f32::MIN };
        let pieces = &period.columns[day];
        let areas: Vec<Rect> = pieces.iter().map(|piece| grid.place(day, piece)).collect();
        for (at, piece) in pieces.iter().enumerate() {
            let area = areas[at];
            let meets = |other: &&Rect| other.intersects(area);
            let over: Vec<Rect> = areas[at + 1..].iter().filter(meets).copied().collect();
            // A thin edge parts it from what it lies over.
            for under in areas[..at].iter().filter(meets) {
                let painter = ui.painter().with_clip_rect(under.intersect(ui.clip_rect()));
                let edge = Stroke::new(1.5, theme().canvas);
                painter.rect_stroke(area, CornerRadius::same(entry::RADIUS), edge, StrokeKind::Outside);
            }
            let edges = (piece.starts, piece.ends);
            let spot = Spot { rect: area, shape: Shape::Block, day: date, edges, away: false, now, over: &over };
            match period.events.get(piece.event) {
                Some(event) => self.event(ui, shell, event, spot),
                None => self.block_of_task(ui, shell, &period.planned[piece.event - period.events.len()], spot),
            }
        }
    }

    /// The half hour the keyboard is on.
    fn chosen(&self, ui: &Ui, grid: &Grid) {
        let seen = |slot: &Slot| self.quick.is_none() || ui.memory(|m| m.has_focus(day_id(slot.date)));
        let Some(Slot { date, minute: Some(minute) }) = self.slot.filter(seen) else { return };
        let Some(day) = day_of(grid, date) else { return };
        let area = grid.area(day, minute, minute + 30);
        let stroke = Stroke::new(1.5, theme().accent);
        ui.painter().rect_stroke(area, CornerRadius::same(6), stroke, StrokeKind::Inside);
    }

    /// The place where what is held would land, or the event that is made.
    fn hours_ghost(&mut self, ui: &Ui, shell: &Shell, grid: &Grid, period: &Period, ghost: &Occurrence) {
        let pulled = self.held.as_ref().is_some_and(super::drag::Held::is_pulled);
        let made = self.held.is_none() || pulled;
        for day in 0..grid.days {
            let date = add_days(grid.first, day as i64);
            for piece in pieces(std::slice::from_ref(ghost), date, LEAST) {
                let mut area = grid.area(day, piece.from, piece.to);
                if pulled && let Some(old) = self.pulled_piece(period, day) {
                    let old = grid.place(day, old);
                    (area.min.x, area.max.x) = (old.min.x, old.max.x);
                }
                let edges = (piece.starts, piece.ends);
                let twelve = shell.config.twelve_hour;
                let look = Look { selected: made, lands: !made, ..Look::default() };
                if !made && piece.starts {
                    let length = ghost.start.duration_until(&ghost.end).as_mins().max(0) as u32;
                    let length = crate::kit::length_text(length);
                    ui.painter().rect_filled(area, 6, theme().canvas);
                    parts::drop_block(ui, area, &entry::hours_to(ghost, twelve), &length);
                } else {
                    entry::block(ui, ui.painter(), area, ghost, edges, look, twelve);
                }
                self.beside(area.intersect(grid.view.shrink(8.0)), piece.starts);
            }
        }
    }

    /// Where the event or task whose edge is pulled is on a day now.
    fn pulled_piece<'a>(&self, period: &'a Period, day: usize) -> Option<&'a Piece> {
        period.columns[day].iter().find(|piece| match period.events.get(piece.event) {
            Some(event) => self.holds(event),
            None => self.holds_task(&period.planned[piece.event - period.events.len()].due.task),
        })
    }

    /// Tells the small form where its event is.
    pub fn beside(&mut self, area: Rect, first: bool) {
        if let Some(quick) = self.quick.as_mut().filter(|q| first || q.beside.is_none()) {
            quick.beside = Some(area);
        }
    }

    /// Draws the task that is held on the day it would land on.
    pub fn task_ghost(&self, ui: &Ui, area: impl Fn(Date) -> Option<Rect>) {
        let Some(held) = self.held.as_ref().filter(|h| !h.out && h.to.minute.is_none()) else { return };
        let Some((shown, _)) = held.task() else { return };
        let date = held.to.date;
        let Some(area) = area(date) else { return };
        let shown = super::Due { date, ..shown.clone() };
        entry::task(ui, ui.painter(), area, &shown, Look::LANDS, false);
    }

    fn bring_into_view(&self, ui: &Ui, shell: &Shell, grid: &Grid, goal: Option<Goal>) {
        let hour = |minute: i32| {
            Rect::from_min_max(pos2(grid.left, grid.y(minute) - 24.0), pos2(grid.left, grid.y(minute + 60) + 24.0))
        };
        match goal {
            Some(Goal::Now) => {
                let now = minute_of(time::local(shell.now).datetime());
                ui.scroll_to_rect(hour(now), Some(egui::Align::Center));
            }
            Some(Goal::Minute(minute)) => ui.scroll_to_rect(hour(minute), None),
            _ => {}
        }
    }

    /// Scrolls while something is held at the upper or lower edge.
    fn push_edges(&self, ui: &Ui, grid: &Grid) {
        let (Some(at), Some(held)) = (ui.input(|i| i.pointer.latest_pos()), &self.held) else { return };
        if held.out {
            return;
        }
        let zone = 26.0;
        let above = grid.view.min.y + zone - at.y;
        let below = at.y - (grid.view.max.y - zone);
        let push = match () {
            _ if above > 0.0 && (above <= zone || held.stays_in_hours()) => above.min(zone),
            _ if below > 0.0 => -below.min(zone),
            _ => return,
        };
        let step = push * 24.0 * ui.input(|i| i.stable_dt).min(0.05);
        ui.scroll_with_delta_animation(vec2(0.0, step), egui::style::ScrollAnimation::none());
        ui.ctx().request_repaint();
    }
}

fn day_of(grid: &Grid, date: Date) -> Option<usize> {
    usize::try_from((date - grid.first).get_days()).ok().filter(|d| *d < grid.days)
}

/// A line over the days from `from` to `to`. It touches the next week where it
/// goes on there.
fn line_area(grid: &Grid, top: f32, from: usize, to: usize, lane: usize, ends: (bool, bool)) -> Rect {
    let y = top + PAD / 2.0 + lane as f32 * ROW;
    let left = grid.x(from) + if ends.0 { 2.0 } else { 0.0 };
    let right = grid.x(to + 1) - if ends.1 { 4.0 } else { 0.0 };
    Rect::from_min_max(pos2(left, y), pos2(right, y + LINE))
}

/// "3 more" on a day that has no room for all of its things.
pub fn more(ui: &mut Ui, area: Rect, date: Date, count: usize) -> bool {
    let t = theme();
    let response = ui.interact(area, egui::Id::unique(("calendar more", date)), Sense::click());
    let label = format!("{count} more on {}", date.strftime("%A %-d %B"));
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
    if response.hovered() {
        ui.painter().rect_filled(area, CornerRadius::same(7), t.hover);
    }
    let text = if area.width() < 56.0 { format!("+{count}") } else { format!("{count} more") };
    let color = if response.hovered() { t.text } else { t.muted };
    let room = Rect::from_min_max(pos2(area.min.x + 8.0, area.min.y), area.max);
    Txt::new(text).size(12.0).line(16.0).color(color).paint_in(ui, room);
    focus_ring(ui, &response, area, 7);
    response.clicked()
}

fn day_label(date: Date, count: usize) -> String {
    let day = date.strftime("%A %-d %B");
    match count {
        0 => format!("{day}, nothing planned"),
        1 => format!("{day}, 1 event"),
        n => format!("{day}, {n} events"),
    }
}

/// How far down the hours start: at the working day, or lower when it is late.
fn start_offset(shell: &Shell, grid: &Grid, height: f32) -> f32 {
    let at = |minute: i32| minute as f32 * grid.hour / 60.0 + LEAD;
    let morning = at(i32::from(shell.config.day_starts) * 60 - 30);
    let today = day_of(grid, shell.today).is_some();
    let now = at(minute_of(time::local(shell.now).datetime()));
    let offset = match today {
        true if now < morning => now,
        true if now > morning + height * 0.7 => now - height * 0.5,
        _ => return morning,
    };
    // Between two labels, so that none is cut.
    (((offset - LEAD) / grid.hour).floor() * grid.hour + LEAD - grid.hour / 2.0).max(0.0)
}

/// The column of today and the minute it is, when today can be seen.
fn present(shell: &Shell, grid: &Grid) -> Option<(usize, i32)> {
    let day = day_of(grid, shell.today)?;
    Some((day, minute_of(time::local(shell.now).datetime())))
}

/// The ground of a Saturday and a Sunday, a little darker.
pub fn weekend_fill() -> Color32 {
    let t = theme();
    if t.dark { mix(t.canvas, Color32::BLACK, 0.32) } else { mix(t.canvas, t.text, 0.045) }
}

fn weekend(ui: &Ui, grid: &Grid, area: Rect) {
    for day in 0..grid.days {
        if grid.days > 1 && matches!(add_days(grid.first, day as i64).weekday(), Weekday::Saturday | Weekday::Sunday) {
            let right = if day + 1 == grid.days { area.max.x } else { grid.x(day + 1) };
            let column = Rect::from_min_max(pos2(grid.x(day), area.min.y), pos2(right, area.max.y));
            ui.painter().rect_filled(column, 0, weekend_fill());
        }
    }
}

fn hour_lines(ui: &Ui, shell: &Shell, grid: &Grid, now: Option<(usize, i32)>, second: Option<&TimeZone>) {
    let t = theme();
    let twelve = shell.config.twelve_hour;
    let line = Stroke::new(1.0, t.line);
    let ends = grid.view.y_range();
    for day in 0..grid.days {
        ui.painter().vline(grid.x(day), ends, line);
    }
    let here = time::local_zone();
    let day = if now.is_some() { shell.today } else { grid.first };
    let label = |text: String, right: f32, y: f32| {
        let words = Txt::tick(text).even().galley(ui, 80.0);
        ui.painter().galley(pos2(right - words.size().x, y - words.size().y / 2.0), words, t.faint);
    };
    for hour in 0..=24 {
        let y = grid.y(hour * 60).round();
        ui.painter().hline(grid.left..=grid.view.max.x, y, line);
        // The label of the present minute would touch this one.
        if now.is_some_and(|(_, now)| (grid.y(now) - y).abs() < 14.0) {
            continue;
        }
        let clock = jiff::civil::Time::constant((hour % 24) as i8, 0, 0, 0);
        label(clock_text(clock, twelve), grid.left - 10.0, y);
        let there = second.and_then(|zone| {
            let at = here.to_zoned_datetime(day.to_datetime(clock)).ok()?;
            Some(at.with_time_zone(zone.clone()).time())
        });
        if let Some(there) = there {
            label(clock_text(there, twelve), grid.left - grid.gutter + ZONE - 2.0, y);
        }
    }
}

/// The present time: a quiet line over all days, and its hour beside them.
fn now_over_all(ui: &Ui, shell: &Shell, grid: &Grid, minute: i32) {
    let t = theme();
    let y = grid.y(minute);
    let pale = mix(t.canvas, t.accent, 0.30);
    ui.painter().hline(grid.left..=grid.view.max.x, y, Stroke::new(1.0, pale));
    let clock = clock_text(time::local(shell.now).time(), shell.config.twelve_hour);
    let label = Txt::tick(clock.clone()).semibold().even().color(t.accent_text).galley(ui, grid.gutter);
    let place = Rect::from_min_size(pos2(grid.left - 10.0 - label.size().x, y - label.size().y / 2.0), label.size());
    ui.painter().galley(place.min, label, t.accent_text);
    let said = ui.interact(place, egui::Id::unique("calendar now"), Sense::hover());
    said.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("Now, {clock}")));
    follow_the_minute(ui.ctx(), shell.now);
}
