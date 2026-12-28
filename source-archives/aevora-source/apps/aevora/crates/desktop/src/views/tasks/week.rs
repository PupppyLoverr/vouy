use super::act::asked_menu;
use super::add::NewHere;
use super::group::{Ask, Lane, Put, sorted_into};
use super::picks::{Picks, Touched};
use crate::kit::drag::{self, Dragged};
use crate::kit::{Btn, Stepped, Txt, checkbox_sized, clock_text, digits, focus_ring, length_text, list_head, stepper};
use crate::parts::{agenda, free_gaps, hours_in_words, last_day, named, open_event, paint_when, task_facts, task_when};
use crate::shell::Shell;
use crate::theme::{mix, theme};
use core_model::calendar::Occurrence;
use core_model::projects::Tint;
use core_model::tasks::{Task, TaskView};
use core_model::{Id, time};
use eframe::egui;
use egui::{CornerRadius, Rect, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, pos2, vec2};
use jiff::Timestamp;
use jiff::civil::{Date, Weekday};
use std::collections::HashMap;

/// The column of tasks without a day.
const SIDE: f32 = 176.0;
const DAY: f32 = 136.0;
const PAD: f32 = 7.0;
const HEAD: f32 = 42.0;
const EVENT: f32 = 20.0;
/// How many events the cards of all days start under. A day with more of them
/// has its cards further down.
const EVENTS: usize = 4;
const BOX: f32 = 15.0;
/// Where the words of a card begin.
const TEXT: f32 = 31.0;
const GAP: f32 = 6.0;
const CARDS: usize = 50;
/// Under this width the tasks without a day fold away over the days.
const NARROW: f32 = 700.0;

#[derive(Default)]
struct Day {
    events: Vec<Occurrence>,
    /// Minutes that no event takes.
    free: i64,
}

/// Tasks on the days of a week, and beside them those without a day.
#[derive(Default)]
pub struct Week {
    made_for: Option<(u64, u64, Ask, Date)>,
    /// How many weeks from this one.
    pub away: i64,
    start: Date,
    /// Tasks without a day, and then those of the seven days.
    lanes: Vec<Lane>,
    days: Vec<Day>,
    done: u32,
    /// How many cards show in the columns where "more" was pressed.
    shown: HashMap<usize, usize>,
    new: NewHere,
    folded: bool,
    /// The day that the narrow week was last scrolled to.
    at: Option<Date>,
    /// Where the second day of the weekend begins.
    split: f32,
}

fn card_id(id: &Id) -> egui::Id {
    egui::Id::unique(("week card", id.as_str()))
}

/// Everything can be planned here, not only what the place lists.
fn seen(view: &TaskView) -> TaskView {
    match view {
        TaskView::Inbox | TaskView::Today | TaskView::Upcoming => TaskView::All,
        view => view.clone(),
    }
}

impl Week {
    /// Another layout had the tasks since.
    pub fn forget(&mut self) {
        self.made_for = None;
    }

    pub fn begin(&self, shell: &Shell) -> Date {
        time::add_days(time::week_start(shell.today, shell.config.first_weekday()), 7 * self.away)
    }

    /// "16 to 22 November"
    pub fn title(&self, shell: &Shell) -> String {
        let (from, to) = (self.begin(shell), time::add_days(self.begin(shell), 6));
        let first = if from.month() == to.month() { "%-d" } else { "%-d %B" };
        let last = if to.year() == shell.today.year() { "%-d %B" } else { "%-d %B %Y" };
        format!("{} to {}", from.strftime(first), to.strftime(last))
    }

    /// The arrows to other weeks.
    pub fn steps(&mut self, ui: &mut Ui, shell: &Shell) {
        let label = match self.away {
            0 => "This week".into(),
            1 => "Next week".into(),
            -1 => "Last week".into(),
            _ => self.begin(shell).strftime("Week of %-d %b").to_string(),
        };
        match stepper(ui, &label, ["Previous week", "Following week"]) {
            Some(Stepped::Back) => self.away -= 1,
            Some(Stepped::On) => self.away += 1,
            Some(Stepped::Middle) => self.away = 0,
            None => {}
        }
    }

    /// "13 h planned, 6 h 20 done"
    pub fn sum(&self) -> String {
        let planned: u32 = self.lanes.iter().skip(1).map(|lane| lane.minutes).sum();
        match (planned, self.done) {
            (0, _) => String::new(),
            (planned, 0) => format!("{} planned", length_text(planned)),
            (planned, done) => format!("{} planned, {} done", length_text(planned), length_text(done)),
        }
    }

    pub fn refresh(&mut self, ui: &Ui, shell: &Shell, picks: &mut Picks, ask: &Ask) {
        picks.let_go(ui);
        let start = self.begin(shell);
        let key = (shell.ws.generation(), picks.turn, ask.clone(), start);
        if self.made_for.as_ref() == Some(&key) {
            return;
        }
        self.start = start;
        let day = |i: i64| time::add_days(start, i);
        let mut lanes = vec![Lane::new("No day", Tint::Neutral, Put::Day(None))];
        lanes.extend(
            (0..7).map(|i| Lane::new(&day(i).strftime("%A %-d %B").to_string(), Tint::Neutral, Put::Day(Some(day(i))))),
        );
        let inbox = ask.view == TaskView::Inbox;
        let of = Ask { view: seen(&ask.view), ..ask.clone() };
        let place = |task: &Task, done: Option<Timestamp>| {
            let on = match done {
                Some(done) => task.start.unwrap_or_else(|| time::local(done).date()),
                None => match task.day() {
                    Some(day) => day,
                    None => return (!task.is_someday() && !(inbox && task.project.is_some())).then_some(0),
                },
            };
            let at = start.until(on).ok()?.get_days();
            (0..7).contains(&at).then(|| at as usize + 1)
        };
        // What is ticked stays on its day, so nothing has to be held.
        sorted_into(&shell.ws, &of, &HashMap::new(), &mut lanes, place);
        let tasks = lanes.iter().skip(1).flat_map(|lane| &lane.cards).filter_map(|c| shell.ws.tasks.get(&c.id));
        self.done = tasks.filter(|t| t.is_done()).filter_map(Task::minutes).sum();
        self.lanes = lanes;
        let events = agenda(shell, start, day(6));
        self.days = (0..7).map(|i| of_day(shell, &events, day(i))).collect();
        self.made_for = Some(key);
        let ids = |lane: &Lane| lane.cards.iter().map(|c| c.id.clone()).collect();
        picks.set(ui, card_id, self.lanes.iter().map(ids).collect());
    }

    pub fn show(&mut self, ui: &mut Ui, shell: &mut Shell, picks: &mut Picks, ask: &Ask, side: f32) {
        let view = seen(&ask.view);
        self.refresh(ui, shell, picks, ask);
        let wants = picks.keys(ui, shell, &view);
        if let Some(lane) = wants.lane.and_then(|to| self.lanes.get(to)) {
            picks.put(shell, &view, &lane.put.clone());
            picks.reveal = picks.cursor.clone();
        }
        if wants.field {
            self.folded = false;
            self.new.open(0);
        }
        self.refresh(ui, shell, picks, ask);
        if let Some((lane, at)) = picks.reveal.as_ref().and_then(|id| picks.place(id)) {
            let shown = self.shown.entry(lane).or_insert(CARDS);
            *shown = (*shown).max(at + 1);
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        let page = ui.available_rect_before_wrap();
        let mut left = page.min.x + side;
        if page.width() < NARROW {
            self.fold(ui, shell, picks, ask, side);
        } else {
            let column = Rect::from_min_max(page.min + vec2(side, 0.0), pos2(left + SIDE, page.max.y));
            self.no_day(ui, shell, picks, ask, column);
            left += SIDE;
        }
        let room = Rect::from_min_max(pos2(left, ui.cursor().min.y.max(page.min.y)), page.max);
        let room = if page.width() < NARROW { room } else { room.with_min_y(page.min.y) };
        self.columns(ui, shell, picks, &view, room, side);
        asked_menu(ui, shell, picks, &view);
    }

    fn columns(&mut self, ui: &mut Ui, shell: &mut Shell, picks: &mut Picks, view: &TaskView, room: Rect, side: f32) {
        let is_free = |i: usize| {
            let day = time::add_days(self.start, i as i64).weekday();
            matches!(day, Weekday::Saturday | Weekday::Sunday)
        };
        let weekend: Vec<usize> = (0..7).filter(|i| is_free(*i)).collect();
        let mut columns: Vec<Vec<usize>> = (0..7).filter(|i| !is_free(*i)).map(|i| vec![i]).collect();
        let at = if weekend[0] == 0 { 0 } else { columns.len() };
        columns.insert(at, weekend);
        let across = columns.len() as f32;
        let fits = room.width() - side >= across * DAY;
        // A narrow window shows whole days, and the others when it is scrolled.
        let width = if fits {
            (room.width() - side * 2.0 / 3.0) / across
        } else {
            room.width() / (room.width() / DAY).floor().max(1.0)
        };
        let mut area = ScrollArea::horizontal().id_salt("days").auto_shrink(false);
        if fits {
            // Today is looked for again when the window gets narrow.
            self.at = None;
        } else if self.at != Some(self.start) {
            let today = columns.iter().position(|days| days.iter().any(|i| self.date(*i) == shell.today));
            area = area.horizontal_scroll_offset(today.unwrap_or(0) as f32 * width);
            self.at = Some(self.start);
        }
        let mut child = ui.new_child(UiBuilder::new().id_salt("week").max_rect(room));
        area.show(&mut child, |ui| {
            let (all, _) = ui.allocate_exact_size(vec2(across * width, room.height()), Sense::hover());
            let cursor = picks.cursor.as_ref().and_then(|id| picks.place(id)).map(|p| p.0);
            for (n, days) in columns.iter().enumerate() {
                let start = all.min + vec2(n as f32 * width, 0.0);
                let column = Rect::from_min_size(start, vec2(width, room.height()));
                if ui.clip_rect().intersects(column) || days.iter().any(|i| cursor == Some(i + 1)) {
                    self.column(ui, shell, picks, view, days, column);
                    let lanes: Vec<usize> = days.iter().map(|i| i + 1).collect();
                    picks.follow(ui, &lanes, column);
                }
            }
        });
    }

    fn date(&self, i: usize) -> Date {
        time::add_days(self.start, i as i64)
    }

    /// Tasks that are held over a column, and the day of it they would get.
    fn over(&self, ui: &Ui, days: &[usize], rect: Rect) -> Option<(usize, Vec<Id>)> {
        let Some(Dragged::Tasks(ids)) = drag::hovering(ui, rect) else { return None };
        let y = ui.input(|i| i.pointer.latest_pos())?.y;
        let i = *days.get(usize::from(days.len() > 1 && y >= self.split)).or(days.first())?;
        let is_here = |id: &Id| self.lanes[i + 1].cards.iter().any(|c| c.id == *id);
        (!ids.iter().all(is_here)).then_some((i, ids))
    }

    fn column(
        &mut self,
        ui: &mut Ui,
        shell: &mut Shell,
        picks: &mut Picks,
        view: &TaskView,
        days: &[usize],
        rect: Rect,
    ) {
        let t = theme();
        if days.len() > 1 {
            ui.painter().rect_filled(rect, CornerRadius::ZERO, t.night);
        }
        ui.painter().vline(rect.min.x + 0.5, rect.y_range(), Stroke::new(1.0, t.line));
        let over = self.over(ui, days, rect);
        if let Some((i, ids)) = &over
            && drag::take_drop(ui, rect).is_some()
        {
            picks.put_all(shell, view, ids, &self.lanes[i + 1].put.clone());
        }
        let over = over.map(|(i, _)| i);
        let mut ui = ui.new_child(UiBuilder::new().id_salt(("day", days[0])).max_rect(rect));
        ui.spacing_mut().item_spacing.y = 0.0;
        self.head(&mut ui, shell, days[0], rect.width());
        ScrollArea::vertical().id_salt("day").auto_shrink(false).show(&mut ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (n, i) in days.iter().enumerate() {
                if n > 0 {
                    ui.add_space(14.0);
                    let y = ui.cursor().min.y;
                    self.split = y;
                    ui.painter().hline(rect.shrink2(vec2(PAD, 0.0)).x_range(), y, Stroke::new(1.0, t.line));
                    ui.add_space(8.0);
                    self.head(ui, shell, *i, rect.width());
                }
                self.events(ui, shell, *i, rect, n == 0);
                self.cards(ui, shell, picks, view, i + 1, rect.shrink2(vec2(PAD, 0.0)), over == Some(*i));
            }
            ui.add_space(super::BAR);
        });
    }

    fn head(&self, ui: &mut Ui, shell: &Shell, i: usize, width: f32) {
        let t = theme();
        let (day, today) = (self.date(i), shell.today);
        let (_, rect) = ui.allocate_space(vec2(width, HEAD));
        let rect = rect.shrink2(vec2(PAD, 0.0));
        let y = rect.min.y + 13.0;
        let (planned, free) = (self.lanes[i + 1].minutes, self.days[i].free);
        let over = i64::from(planned) > free.max(0) && planned > 0;
        let label = ui.interact(rect, ui.scope_id().with(("head", i)), Sense::hover());
        let mut spoken = day.strftime("%A %-d %B").to_string();
        if planned > 0 {
            spoken += &format!(", {} planned", length_text(planned));
        }
        if over && day >= today {
            spoken += ", more than fits";
        }
        label.widget_info(|| WidgetInfo::labeled(Role::Label, true, &spoken));
        let name = day.strftime("%a").to_string();
        let name =
            if day == today { Txt::section(name) } else { Txt::control(name).weight(crate::fonts::REGULAR).soft() };
        let name = name.galley(ui, 60.0);
        let mut x = rect.min.x + name.size().x + 6.0;
        ui.painter().galley(pos2(rect.min.x, y - name.size().y / 2.0), name, t.text);
        let number = digits(day.day().to_string(), 14.0, crate::fonts::MEDIUM);
        let ink = if day == today { t.on_accent } else { t.text };
        let number = number.color(ink).galley(ui, 40.0);
        if day == today {
            let mark = Rect::from_min_size(pos2(x - 1.0, y - 10.0), vec2(number.size().x + 8.0, 20.0));
            ui.painter().rect_filled(mark, CornerRadius::same(5), t.accent);
            x += 3.0;
        }
        ui.painter().galley(pos2(x, y - number.size().y / 2.0), number, ink);
        if planned == 0 {
            return;
        }
        let red = over && day >= today;
        let ink = if red { t.danger } else { t.muted };
        let cut = if red { crate::fonts::MEDIUM } else { crate::fonts::REGULAR };
        let sum = digits(length_text(planned), 12.0, cut).color(ink).galley(ui, 80.0);
        ui.painter().galley(pos2(rect.max.x - sum.size().x, y - sum.size().y / 2.0), sum, ink);
        let track = Rect::from_min_size(pos2(rect.min.x, rect.min.y + 29.0), vec2(rect.width(), 4.0));
        ui.painter().rect_filled(track, CornerRadius::same(2), t.track);
        let share = if free > 0 { (planned as f32 / free as f32).min(1.0) } else { 1.0 };
        let color = match () {
            _ if red => t.tint(Tint::Red).solid,
            _ if day < today => t.box_line,
            _ => t.text,
        };
        let load = track.with_max_x(track.min.x + (track.width() * share).max(4.0));
        ui.painter().rect_filled(load, CornerRadius::same(2), color);
    }

    fn events(&self, ui: &mut Ui, shell: &mut Shell, i: usize, rect: Rect, level: bool) {
        let t = theme();
        let day = self.date(i);
        let wide = rect.width() >= 150.0;
        for (n, event) in self.days[i].events.iter().enumerate() {
            let (_, line) = ui.allocate_space(vec2(rect.width(), EVENT));
            let line = line.shrink2(vec2(PAD, 0.0));
            let response = ui.interact(line, ui.scope_id().with(("event", i, n)), Sense::click());
            let hours = hours_in_words(event, day, shell.config.twelve_hour);
            let name = named(&event.title);
            response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{name}, {hours}")));
            let warm = t.hover.gamma_multiply(crate::kit::warmth(ui.ctx(), response.id, response.hovered()));
            ui.painter().rect_filled(line.expand2(vec2(3.0, 0.0)), CornerRadius::same(4), warm);
            let bar = Rect::from_center_size(pos2(line.min.x + 2.5, line.center().y), vec2(3.0, 12.0));
            ui.painter().rect_filled(bar, CornerRadius::same(2), t.tint(event.color).solid);
            let mut end = line.max.x;
            if wide {
                let when = match event.all_day || event.start.date() < day {
                    true => "All day".into(),
                    false => clock_text(event.start.time(), shell.config.twelve_hour),
                };
                let when = digits(when, 12.0, crate::fonts::REGULAR).muted().galley(ui, 60.0);
                end -= when.size().x;
                ui.painter().galley(pos2(end, line.center().y - when.size().y / 2.0), when, t.muted);
                end -= 6.0;
            }
            let words = Rect::from_min_max(pos2(line.min.x + 9.0, line.min.y), pos2(end, line.max.y));
            Txt::detail(name).soft().one_line().paint_in(ui, words);
            focus_ring(ui, &response, line, 4);
            if crate::kit::tooltip(response, name, &hours).clicked() {
                open_event(shell, event);
            }
        }
        let most = self.days.iter().map(|d| d.events.len()).max().unwrap_or(0).min(EVENTS);
        let own = self.days[i].events.len();
        let under = if level { most.saturating_sub(own) } else { 0 };
        ui.add_space(under as f32 * EVENT + if own > 0 || level && most > 0 { 8.0 } else { 0.0 });
    }

    /// The cards of a lane, and a place at their end when something is held
    /// over it.
    #[expect(clippy::too_many_arguments)]
    fn cards(
        &mut self,
        ui: &mut Ui,
        shell: &mut Shell,
        picks: &mut Picks,
        view: &TaskView,
        lane: usize,
        column: Rect,
        over: bool,
    ) {
        let most = self.shown.get(&lane).copied().unwrap_or(CARDS);
        let cards = self.lanes[lane].cards.clone();
        for card in cards.iter().take(most) {
            let quick = shell.ws.tasks.items().get(card.at).filter(|t| t.id == card.id);
            let Some(task) = quick.or_else(|| shell.ws.tasks.get(&card.id)).cloned() else { continue };
            let title = title(&task).galley(ui, column.width() - TEXT - 8.0);
            let height = card_height(&title);
            let (_, place) = ui.allocate_space(vec2(column.width(), height + GAP));
            let place = Rect::from_min_size(pos2(column.min.x, place.min.y), vec2(column.width(), height));
            let mut child = ui.new_child(UiBuilder::new().id_salt(card.id.as_str()).max_rect(place));
            let touched = self.card(&mut child, shell, picks, &task, title, place, lane);
            if picks.reveal.as_ref() == Some(&card.id) {
                ui.scroll_to_rect(place.expand(8.0), None);
                picks.reveal = None;
            }
            picks.touched(&child, shell, view, &card.id, touched, 8);
        }
        let left = cards.len().saturating_sub(most);
        if left > 0 {
            let label = format!("{} more", left.min(CARDS));
            let name = format!("Show {label} on {}", self.lanes[lane].name);
            if Btn::word(&label).name(&name).show(ui).clicked() {
                self.shown.insert(lane, most + CARDS);
            }
        }
        if over {
            let (_, place) = ui.allocate_space(vec2(column.width(), 62.0 + GAP));
            let place = Rect::from_min_size(pos2(column.min.x, place.min.y), vec2(column.width(), 62.0));
            drag::paint_place(ui, place, 8);
        }
    }

    #[expect(clippy::too_many_arguments)]
    fn card(
        &self,
        ui: &mut Ui,
        shell: &Shell,
        picks: &Picks,
        task: &Task,
        title: std::sync::Arc<egui::Galley>,
        rect: Rect,
        lane: usize,
    ) -> Touched {
        let t = theme();
        let name = named(&task.title);
        let selected = picks.is_on(shell, &task.id);
        let response = ui.interact(rect, card_id(&task.id), Sense::click_and_drag());
        response.widget_info(|| WidgetInfo::selected(Role::ListItem, true, selected, name));
        let facts = task_facts(shell, task);
        ui.ctx().accesskit_node_builder(response.id, |node| node.set_description(facts));
        if !ui.is_rect_visible(rect) && !response.has_focus() {
            return Touched::new(response, false);
        }
        if picks.is_dragged(ui, &task.id) {
            ui.multiply_opacity(drag::LEFT);
        }
        let warm = crate::kit::warmth(ui.ctx(), response.id, response.hovered());
        let fill = if selected { t.chosen } else { mix(t.lane_card, t.chosen, warm) };
        let edge = Stroke::new(1.0, if selected { t.box_line } else { t.lane_edge });
        ui.painter().rect(rect, CornerRadius::same(8), fill, edge, StrokeKind::Inside);
        focus_ring(ui, &response, rect.shrink(1.0), 7);
        let mark = Rect::from_min_size(rect.min + vec2(6.0, 7.0), egui::Vec2::splat(BOX + 4.0));
        let mut child = ui.new_child(UiBuilder::new().id_salt("box").max_rect(mark));
        let toggled = checkbox_sized(&mut child, task.is_done(), &format!("Done: {name}"), t.muted, BOX).clicked();
        let words = rect.min + vec2(TEXT, 8.0);
        let under = words.y + title.size().y + 4.0;
        ui.painter().galley(words, title, t.text);
        let line = Rect::from_min_max(pos2(words.x, under), pos2(rect.max.x - 8.0, under + 16.0));
        let day = lane.checked_sub(1).map(|i| self.date(i));
        let (mut when, late) = task_when(task, shell.today, day, shell.config.twelve_hour, false);
        if task.is_done() || day.is_none() {
            when.clear();
        }
        let end = paint_when(ui, line, &when, late, false) - 6.0;
        let mut x = line.min.x;
        let project = shell.ws.project(task.project.as_ref());
        if let Some(project) = project {
            let dot = Rect::from_center_size(pos2(x + 4.0, line.center().y), vec2(8.0, 8.0));
            ui.painter().rect_filled(dot, CornerRadius::same(3), t.tint(project.color).solid);
            x += 14.0;
        }
        let length = match task.minutes() {
            Some(minutes) => digits(length_text(minutes), 12.0, crate::fonts::REGULAR).muted(),
            None => Txt::detail(project.map_or("", |p| named(&p.name))).muted(),
        };
        length.one_line().paint_in(ui, Rect::from_min_max(pos2(x, line.min.y), pos2(end, line.max.y)));
        Touched::new(response, toggled)
    }

    fn no_day(&mut self, ui: &mut Ui, shell: &mut Shell, picks: &mut Picks, ask: &Ask, column: Rect) {
        let t = theme();
        let mut ui = ui.new_child(UiBuilder::new().id_salt("no day").max_rect(column));
        ui.spacing_mut().item_spacing.y = 0.0;
        let (_, head) = ui.allocate_space(vec2(column.width(), 52.0));
        let y = head.min.y + 13.0;
        let count = self.lanes[0].cards.len();
        let label = ui.interact(head, ui.scope_id().with("head"), Sense::hover());
        label.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("No day, {count}")));
        let name = Txt::section("No day").galley(&ui, 120.0);
        let x = head.min.x + name.size().x + 8.0;
        ui.painter().galley(pos2(head.min.x, y - name.size().y / 2.0), name, t.text);
        let count = Txt::detail(count.to_string()).faint().galley(&ui, 60.0);
        ui.painter().galley(pos2(x, y - count.size().y / 2.0 + 0.5), count, t.faint);
        let hint = Rect::from_min_size(pos2(head.min.x, head.min.y + 27.0), vec2(head.width(), 16.0));
        Txt::detail("Drag to a day").muted().paint_in(&ui, hint);
        self.loose(&mut ui, shell, picks, ask, column, column);
    }

    /// The tasks without a day. `takes` is where a task can be let go that
    /// loses its day.
    fn loose(&mut self, ui: &mut Ui, shell: &mut Shell, picks: &mut Picks, ask: &Ask, takes: Rect, column: Rect) {
        let view = seen(&ask.view);
        let held = drag::hovering(ui, takes);
        let held = held.and_then(|held| if let Dragged::Tasks(ids) = held { Some(ids) } else { None });
        let is_here = |id: &Id| self.lanes[0].cards.iter().any(|c| c.id == *id);
        let over = held.filter(|ids| !ids.iter().all(is_here));
        if let Some(ids) = &over
            && drag::take_drop(ui, takes).is_some()
        {
            picks.put_all(shell, &view, ids, &Put::Day(None));
        }
        let foot = NewHere::HEIGHT + if picks.picked.is_empty() { 8.0 } else { super::BAR };
        let cards = Rect::from_min_max(column.min, pos2(column.max.x - 9.0, column.max.y));
        let most = self.whole_cards(ui, shell, cards.width(), (column.max.y - ui.cursor().min.y - foot).max(0.0));
        let list = ScrollArea::vertical().id_salt("loose").auto_shrink([false, true]).max_height(most);
        list.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            self.cards(ui, shell, picks, &view, 0, cards, over.is_some());
        });
        let (_, foot) = ui.allocate_space(vec2(column.width(), NewHere::HEIGHT + 8.0));
        let mut foot = ui.new_child(UiBuilder::new().id_salt("foot").max_rect(foot.with_max_x(cards.max.x)));
        if let Some(id) = self.new.show(&mut foot, shell, &ask.view, (0, "Add", "No day"), &Put::Day(None)) {
            picks.reveal = Some(id);
        }
    }

    /// The part of `room` that ends with a whole card, when not all have place.
    fn whole_cards(&self, ui: &Ui, shell: &Shell, width: f32, room: f32) -> f32 {
        let mut end = 0.0;
        for card in &self.lanes[0].cards {
            let Some(task) = shell.ws.tasks.get(&card.id) else { continue };
            let next = end + card_height(&title(task).galley(ui, width - TEXT - 8.0)) + GAP;
            if next - GAP > room {
                return if end > 0.0 { end } else { room };
            }
            end = next;
        }
        room
    }

    /// The tasks without a day over those of a narrow window.
    fn fold(&mut self, ui: &mut Ui, shell: &mut Shell, picks: &mut Picks, ask: &Ask, side: f32) {
        let page = ui.available_rect_before_wrap();
        let place = page.shrink2(vec2(side - 10.0, 0.0));
        let mut child = ui.new_child(UiBuilder::new().id_salt("fold").max_rect(place));
        child.spacing_mut().item_spacing.y = 0.0;
        let count = self.lanes[0].cards.len().to_string();
        child.add_space(-14.0);
        if list_head(&mut child, "No day", &count, Some(self.folded), |_| {}) {
            self.folded = !self.folded;
        }
        if !self.folded {
            let top = child.cursor().min.y;
            let most = (page.height() * 0.3).min(172.0);
            let column = Rect::from_min_max(pos2(place.min.x + 10.0, top), pos2(place.max.x - 1.0, top + most));
            let mut inner = child.new_child(UiBuilder::new().id_salt("loose").max_rect(column));
            self.loose(&mut inner, shell, picks, ask, column, column);
            let used = inner.min_rect().max.y.min(column.max.y);
            child.advance_cursor_after_rect(Rect::from_min_max(column.min, pos2(column.max.x, used)));
        }
        let used = Rect::from_min_max(page.min, pos2(page.max.x, child.cursor().min.y + 6.0));
        ui.advance_cursor_after_rect(used);
        ui.painter().hline(page.x_range(), used.max.y - 0.5, Stroke::new(1.0, theme().line));
    }
}

fn card_height(title: &egui::Galley) -> f32 {
    title.size().y + 36.0
}

fn title(task: &Task) -> Txt {
    let title = Txt::new(named(&task.title)).size(13.0).line(17.0).lines(2);
    match (task.is_done(), task.title.trim().is_empty()) {
        (true, _) => title.faint().strike(true),
        (_, true) => title.faint(),
        _ => title,
    }
}

fn of_day(shell: &Shell, events: &[Occurrence], day: Date) -> Day {
    let on = events.iter().filter(|e| e.start.date() <= day && last_day(e) >= day);
    let mut events: Vec<Occurrence> = on.cloned().collect();
    events.sort_by_key(|e| (!e.all_day, e.start.timestamp()));
    let hour = |hour: u8| {
        let (day, hour) = if hour >= 24 { (time::add_days(day, 1), 0) } else { (day, hour) };
        let at = day.at(hour as i8, 0, 0, 0);
        time::local_zone().to_zoned_datetime(at).map(|at| at.timestamp()).unwrap_or(Timestamp::MIN)
    };
    let gaps = free_gaps(&events, hour(shell.config.day_starts), hour(shell.config.day_ends));
    let free = gaps.iter().map(|(from, to)| (to.as_second() - from.as_second()) / 60).sum();
    Day { events, free }
}
