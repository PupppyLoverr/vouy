use super::act::asked_menu;
use super::add::NewHere;
use super::group::{Ask, Lane, Put, is_soon, sorted_into};
use super::picks::{Picks, Touched, row_id};
use crate::kit::drag::{self, Dragged};
use crate::kit::{Btn, Row, Txt, checkbox};
use crate::parts::{flag, named, paint_when, task_facts, task_when};
use crate::shell::Shell;
use crate::theme::theme;
use core_model::projects::Tint;
use core_model::tasks::{Priority, Task, TaskView};
use eframe::egui;
use egui::{CornerRadius, Rect, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, pos2, vec2};

const GAP: f32 = 12.0;
const LEAST: f32 = 240.0;
const PAD: f32 = 16.0;
/// The name of a square with the room under it.
const HEAD: f32 = 41.0;
const ROW: f32 = 32.0;
const ROWS: usize = 8;
/// Under this width the squares stand one below the other.
const NARROW: f32 = 760.0;

pub const SQUARES: [(&str, &str, Tint, bool, bool); 4] = [
    ("Do now", "Important, soon", Tint::Red, true, true),
    ("Plan a day for it", "Important, not soon", Tint::Blue, true, false),
    ("Quick ones", "Soon, not important", Tint::Yellow, false, true),
    ("Later or never", "Neither", Tint::Neutral, false, false),
];

/// Tasks in four squares, by whether they are important and whether they are
/// soon.
#[derive(Default)]
pub struct Matrix {
    made_for: Option<(u64, u64, Ask)>,
    lanes: Vec<Lane>,
    /// The squares that show everything.
    all: [bool; 4],
    new: NewHere,
}

impl Matrix {
    /// Another layout had the tasks since.
    pub fn forget(&mut self) {
        self.made_for = None;
    }

    fn refresh(&mut self, ui: &Ui, shell: &Shell, picks: &mut Picks, ask: &Ask) {
        picks.let_go(ui);
        let key = (shell.ws.generation(), picks.turn, ask.clone());
        if self.made_for.as_ref() == Some(&key) {
            return;
        }
        if self.made_for.as_ref().is_none_or(|(.., old)| old.view != ask.view) {
            self.all = [false; 4];
        }
        let lane = |(name, _, tint, important, soon)| Lane::new(name, tint, Put::Square { important, soon });
        self.lanes = SQUARES.map(lane).into();
        sorted_into(&shell.ws, ask, &picks.held, &mut self.lanes, |task, done| {
            let important = task.priority == Priority::High;
            done.is_none().then(|| 2 * usize::from(!important) + usize::from(!is_soon(task, ask.today)))
        });
        self.made_for = Some(key);
        let ids = |lane: &Lane| lane.cards.iter().map(|c| c.id.clone()).collect();
        picks.set(ui, row_id, self.lanes.iter().map(ids).collect());
    }

    pub fn show(&mut self, ui: &mut Ui, shell: &mut Shell, picks: &mut Picks, ask: &Ask, side: f32) {
        self.refresh(ui, shell, picks, ask);
        let wants = picks.keys(ui, shell, &ask.view);
        if let Some(lane) = wants.lane.and_then(|to| self.lanes.get(to)) {
            picks.put(shell, &ask.view, &lane.put.clone());
            picks.reveal = picks.cursor.clone();
        }
        if wants.field {
            self.new.open(picks.cursor.as_ref().and_then(|id| picks.place(id)).map_or(0, |(lane, _)| lane));
        }
        self.refresh(ui, shell, picks, ask);
        if let Some((lane, at)) = picks.reveal.as_ref().and_then(|id| picks.place(id)) {
            self.all[lane] |= at >= ROWS;
        }
        let page = ui.available_rect_before_wrap();
        let one = page.width() < NARROW;
        ScrollArea::vertical().id_salt("matrix").auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let width = page.width() - 2.0 * side;
            let heights: Vec<f32> = (0..4).map(|i| self.height(i)).collect();
            for row in 0..if one { 4 } else { 2 } {
                let least = if one { 0.0 } else { LEAST };
                let height = if one { heights[row] } else { heights[2 * row].max(heights[2 * row + 1]) }.max(least);
                let (_, line) = ui.allocate_space(vec2(page.width(), height + GAP));
                let start = pos2(line.min.x + side, line.min.y);
                if one {
                    let square = Rect::from_min_size(start, vec2(width, height));
                    self.square(ui, shell, picks, ask, row, square);
                    continue;
                }
                let half = ((width - GAP) / 2.0).round();
                for column in 0..2 {
                    let at = start + vec2(column as f32 * (half + GAP), 0.0);
                    let square = Rect::from_min_size(at, vec2(half, height));
                    self.square(ui, shell, picks, ask, 2 * row + column, square);
                }
            }
            ui.add_space(super::BAR);
        });
        asked_menu(ui, shell, picks, &ask.view);
    }

    fn rows(&self, i: usize) -> usize {
        let count = self.lanes[i].cards.len();
        if self.all[i] { count } else { count.min(ROWS) }
    }

    fn height(&self, i: usize) -> f32 {
        let rows = self.rows(i);
        let more = if rows < self.lanes[i].cards.len() { 30.0 } else { 0.0 };
        HEAD + rows as f32 * ROW + more + NewHere::HEIGHT + 10.0
    }

    fn square(&mut self, ui: &mut Ui, shell: &mut Shell, picks: &mut Picks, ask: &Ask, i: usize, rect: Rect) {
        let t = theme();
        let lane = self.lanes[i].clone();
        ui.painter().rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0, t.line), StrokeKind::Inside);
        if let Some(Dragged::Tasks(ids)) = drag::hovering(ui, rect)
            && !ids.iter().all(|id| lane.cards.iter().any(|c| c.id == *id))
        {
            drag::paint_place(ui, rect, 10);
            if drag::take_drop(ui, rect).is_some() {
                picks.put_all(shell, &ask.view, &ids, &lane.put);
            }
        }
        let mut ui = ui.new_child(UiBuilder::new().id_salt(("square", i)).max_rect(rect));
        ui.spacing_mut().item_spacing.y = 0.0;
        head(&ui, &lane, SQUARES[i].1, rect);
        ui.add_space(HEAD);
        let rows = self.rows(i);
        let (top, clip) = (ui.cursor().min.y, ui.clip_rect());
        for (n, card) in lane.cards.iter().take(rows).enumerate() {
            let y = top + n as f32 * ROW;
            let place =
                Rect::from_min_size(pos2(rect.min.x + PAD - 10.0, y), vec2(rect.width() - 2.0 * PAD + 20.0, ROW));
            let is_cursor = picks.cursor.as_ref() == Some(&card.id);
            if !clip.intersects(place) && !is_cursor {
                continue;
            }
            let Some(task) = shell.ws.tasks.get(&card.id).cloned() else { continue };
            let mut child = ui.new_child(UiBuilder::new().id_salt(card.id.as_str()).max_rect(place));
            let touched = row(&mut child, shell, picks, ask, &task, i < 2);
            if picks.reveal.as_ref() == Some(&card.id) {
                child.scroll_to_rect(place.expand(8.0), None);
                picks.reveal = None;
            }
            picks.touched(&child, shell, &ask.view, &card.id, touched, 7);
        }
        ui.add_space(rows as f32 * ROW);
        let inner =
            Rect::from_min_max(pos2(rect.min.x + PAD - 4.0, ui.cursor().min.y), rect.max - vec2(PAD - 4.0, 0.0));
        let mut inner = ui.new_child(UiBuilder::new().id_salt("foot").max_rect(inner));
        let left = lane.cards.len() - rows;
        if left > 0 {
            let label = format!("{left} more");
            let name = format!("Show {left} more in {}", lane.name);
            inner.horizontal(|ui| {
                ui.add_space(21.0);
                self.all[i] |= Btn::word(&label).name(&name).show(ui).clicked();
            });
            inner.add_space(2.0);
        }
        if let Some(id) = self.new.show(&mut inner, shell, &ask.view, (i, "Add", &lane.name), &lane.put) {
            picks.reveal = Some(id);
        }
    }
}

fn head(ui: &Ui, lane: &Lane, about: &str, rect: Rect) {
    let t = theme();
    let (y, tint) = (rect.min.y + 24.0, t.tint(lane.tint));
    let place = Rect::from_min_size(rect.min, vec2(rect.width(), HEAD));
    let label = ui.interact(place, ui.scope_id().with("head"), Sense::hover());
    let spoken = format!("{}, {}", lane.name, lane.cards.len());
    label.widget_info(|| WidgetInfo::labeled(Role::Label, true, &spoken));
    let dot = Rect::from_center_size(pos2(rect.min.x + PAD + 5.0, y), vec2(8.0, 8.0));
    ui.painter().rect_filled(dot, CornerRadius::same(3), tint.solid);
    let count = Txt::detail(lane.cards.len().to_string()).faint().galley(ui, 60.0);
    let end = rect.max.x - PAD - count.size().x;
    ui.painter().galley(pos2(end, y - count.size().y / 2.0), count, t.faint);
    let ink = if lane.tint == Tint::Neutral { t.text } else { tint.text };
    let name = Txt::section(&lane.name).color(ink).one_line().galley(ui, end - rect.min.x - 44.0);
    let x = rect.min.x + PAD + 17.0;
    let after = x + name.size().x + 8.0;
    ui.painter().galley(pos2(x, y - name.size().y / 2.0), name, ink);
    let room = Rect::from_min_max(pos2(after, y - 10.0), pos2(end - 8.0, y + 10.0));
    if room.width() > 60.0 {
        Txt::detail(about).faint().one_line().paint_in(ui, room);
    }
}

fn row(ui: &mut Ui, shell: &Shell, picks: &Picks, ask: &Ask, task: &Task, important: bool) -> Touched {
    let t = theme();
    let name = named(&task.title);
    let mut toggled = false;
    let row = Row::new(("task", task.id.as_str()), name).height(ROW).selected(picks.is_on(shell, &task.id)).drag();
    let dragged = picks.is_dragged(ui, &task.id);
    let response = row.show(ui, |ui, _| {
        if dragged {
            ui.multiply_opacity(drag::LEFT);
        }
        ui.add_space(-2.0);
        toggled = checkbox(ui, task.is_done(), &format!("Done: {name}"), t.muted).clicked();
        let rect = ui.max_rect();
        let y = rect.center().y;
        let (when, late) = task_when(task, shell.today, None, shell.config.twelve_hour, false);
        paint_when(ui, rect.with_min_x(rect.max.x - 60.0), &when, late, true);
        let mut end = rect.max.x - 58.0;
        let in_project = matches!(ask.view, TaskView::Project(_));
        if let Some(project) = shell.ws.project(task.project.as_ref()).filter(|_| !in_project) {
            let dot = Rect::from_center_size(pos2(end - 4.0, y), vec2(8.0, 8.0));
            ui.painter().rect_filled(dot, CornerRadius::same(3), t.tint(project.color).solid);
        }
        end -= 18.0;
        // The square says that it is important.
        if task.priority != Priority::None && !(important && task.priority == Priority::High) {
            flag(ui.painter(), pos2(end - 7.0, y), task.priority, 14.0);
            end -= 22.0;
        }
        let words = Txt::new(name);
        let words = if task.is_done() { words.faint().strike(true) } else { words };
        words.one_line().paint_in(ui, Rect::from_min_max(pos2(rect.min.x + 27.0, rect.min.y), pos2(end, rect.max.y)));
    });
    let facts = task_facts(shell, task);
    ui.ctx().accesskit_node_builder(response.id, |node| node.set_description(facts));
    Touched::new(response, toggled)
}
