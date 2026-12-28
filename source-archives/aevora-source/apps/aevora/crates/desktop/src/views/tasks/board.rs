use super::act::asked_menu;
use super::add::NewHere;
use super::group::{Ask, Lane, Put, Sort, board};
use super::picks::{Picks, Touched};
use crate::kit::drag::{self, Dragged};
use crate::kit::{Btn, Txt, length_text};
use crate::parts::BoardCard;
use crate::shell::Shell;
use crate::theme::theme;
use core_model::Id;
use core_model::tasks::TaskView;
use eframe::egui;
use egui::{CornerRadius, Rect, Role, ScrollArea, Sense, Ui, UiBuilder, WidgetInfo, pos2, vec2};
use std::collections::HashMap;

const WIDTH: f32 = 264.0;
const LEAST: f32 = 240.0;
const GAP: f32 = 12.0;
const PAD: f32 = 8.0;
/// The name of a column with the room under it.
const HEAD: f32 = 40.0;
/// How many cards a column shows at first, and with each "more".
const CARDS: usize = 50;

/// Tasks as cards, in columns side by side.
#[derive(Default)]
pub struct Board {
    made_for: Option<(u64, u64, Ask)>,
    lanes: Vec<Lane>,
    /// How many cards show in the columns where "more" was pressed.
    shown: HashMap<usize, usize>,
    new: NewHere,
}

pub fn card_id(id: &Id) -> egui::Id {
    egui::Id::unique(("card", id.as_str()))
}

impl Board {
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
        if self.made_for.as_ref().is_none_or(|(.., old)| old.view != ask.view || old.sort != ask.sort) {
            self.shown.clear();
        }
        self.lanes = board(&shell.ws, ask, &picks.held);
        self.made_for = Some(key);
        let ids = |lane: &Lane| lane.cards.iter().map(|c| c.id.clone()).collect();
        picks.set(ui, card_id, self.lanes.iter().map(ids).collect());
    }

    /// Draws the columns from `side` on, up to the edge of the page.
    pub fn show(&mut self, ui: &mut Ui, shell: &mut Shell, picks: &mut Picks, ask: &Ask, side: f32) {
        self.refresh(ui, shell, picks, ask);
        let wants = picks.keys(ui, shell, &ask.view);
        if let Some(put) = wants.lane.and_then(|to| self.lanes.get(to)).map(|lane| lane.put.clone()) {
            picks.put(shell, &ask.view, &put);
            picks.reveal = picks.cursor.clone();
        }
        if wants.field {
            let on = picks.cursor.as_ref().and_then(|id| picks.place(id)).map_or(0, |(lane, _)| lane);
            let is_done = self.lanes.get(on).is_some_and(|lane| lane.put == Put::Done);
            self.new.open(if is_done { 0 } else { on });
        }
        self.refresh(ui, shell, picks, ask);
        if let Some((lane, at)) = picks.reveal.as_ref().and_then(|id| picks.place(id)) {
            let shown = self.shown.entry(lane).or_insert(CARDS);
            *shown = (*shown).max(at + 1);
        }
        let page = ui.available_rect_before_wrap();
        let count = self.lanes.len() as f32;
        let width = ((page.width() - 2.0 * side - GAP * (count - 1.0)) / count).clamp(LEAST, WIDTH);
        ScrollArea::horizontal().id_salt("board").auto_shrink(false).show(ui, |ui| {
            let wide = 2.0 * side + count * (width + GAP) - GAP;
            let (area, _) = ui.allocate_exact_size(vec2(wide.max(page.width()), page.height()), Sense::hover());
            let cursor = picks.cursor.as_ref().and_then(|id| picks.place(id)).map(|p| p.0);
            for i in 0..self.lanes.len() {
                let left = area.min.x + side + i as f32 * (width + GAP);
                let room = Rect::from_min_size(pos2(left, area.min.y), vec2(width, area.height() - 16.0));
                let is_seen = ui.clip_rect().intersects(room);
                if is_seen || cursor == Some(i) {
                    self.lane(ui, shell, picks, ask, i, room);
                    picks.follow(ui, &[i], room.expand2(vec2(side, 0.0)));
                }
            }
        });
        asked_menu(ui, shell, picks, &ask.view);
    }

    fn lane(&mut self, ui: &mut Ui, shell: &mut Shell, picks: &mut Picks, ask: &Ask, i: usize, room: Rect) {
        let t = theme();
        let lane = self.lanes[i].clone();
        let is_done = lane.put == Put::Done;
        let mut ui = ui.new_child(UiBuilder::new().id_salt(("lane", i)).max_rect(room.shrink2(vec2(PAD, 0.0))));
        ui.spacing_mut().item_spacing.y = 0.0;
        let most = self.shown.get(&i).copied().unwrap_or(CARDS);
        let width = room.width() - 2.0 * PAD;
        let project = ask.sort != Sort::Project && !matches!(ask.view, TaskView::Project(_));
        let cards = lane.cards.iter().take(most).filter_map(|card| {
            let quick = shell.ws.tasks.items().get(card.at).filter(|t| t.id == card.id);
            let task = quick.or_else(|| shell.ws.tasks.get(&card.id))?.clone();
            let height = card_of(ui.ctx(), shell, picks, &task, project).height(&ui, shell, width);
            Some((task, height))
        });
        let cards: Vec<_> = cards.collect();
        let left = lane.cards.len() - cards.len();
        let mut content: f32 = cards.iter().map(|c| c.1 + GAP - 4.0).sum();
        content += if left > 0 { 32.0 } else { 0.0 };
        let foot = if is_done { 0.0 } else { NewHere::HEIGHT };
        let empty = is_done && cards.is_empty();
        content = if empty { 40.0 } else { content };
        let height = content.min((room.height() - HEAD - foot - PAD).max(80.0));
        let rect = Rect::from_min_size(room.min, vec2(room.width(), HEAD + height + foot + PAD));
        ui.painter().rect_filled(rect, CornerRadius::same(10), t.lane);
        // The whole height of the page takes what is dropped.
        if let Some(Dragged::Tasks(ids)) = drag::hovering(&ui, room)
            && !ids.iter().all(|id| lane.cards.iter().any(|c| c.id == *id))
        {
            drag::paint_place(&ui, rect, 10);
            if drag::take_drop(&ui, room).is_some() {
                picks.put_all(shell, &ask.view, &ids, &lane.put);
            }
        }
        head(&ui, &lane, Rect::from_min_size(room.min, vec2(room.width(), HEAD)));
        let inner = Rect::from_min_size(room.min + vec2(PAD, HEAD), vec2(width, height));
        let mut inner = ui.new_child(UiBuilder::new().id_salt("cards").max_rect(inner.expand2(vec2(3.0, 0.0))));
        let area = ScrollArea::vertical().id_salt("cards").auto_shrink(false).max_height(height);
        area.show(&mut inner, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (task, height) in &cards {
                let (_, place) = ui.allocate_space(vec2(width + 6.0, height + GAP - 4.0));
                let place = Rect::from_min_size(place.min + vec2(3.0, 0.0), vec2(width, *height));
                let mut child = ui.new_child(UiBuilder::new().id_salt(task.id.as_str()).max_rect(place));
                let shown = card_of(ui.ctx(), shell, picks, task, project).show(&mut child, shell);
                if picks.reveal.as_ref() == Some(&task.id) {
                    ui.scroll_to_rect(place.expand(8.0), None);
                    picks.reveal = None;
                }
                let touched = Touched::new(shown.response, shown.toggled);
                picks.touched(&child, shell, &ask.view, &task.id, touched, 8);
            }
            if empty {
                let (_, place) = ui.allocate_space(vec2(width, 32.0));
                Txt::detail("Nothing done this week").faint().paint_in(ui, place.shrink2(vec2(5.0, 0.0)));
            }
            if left > 0 {
                let label = format!("{} more", left.min(CARDS));
                let name = format!("Show {} more in {}", left.min(CARDS), lane.name);
                if Btn::word(&label).name(&name).show(ui).clicked() {
                    self.shown.insert(i, most + CARDS);
                }
            }
        });
        if !is_done {
            let foot = Rect::from_min_size(pos2(room.min.x + PAD, inner.max_rect().min.y + height), vec2(width, foot));
            let mut foot = ui.new_child(UiBuilder::new().id_salt("foot").max_rect(foot));
            if let Some(id) = self.new.show(&mut foot, shell, &ask.view, (i, "New", &lane.name), &lane.put) {
                picks.reveal = Some(id);
            }
        }
    }
}

fn card_of<'a>(
    ctx: &egui::Context,
    shell: &Shell,
    picks: &Picks,
    task: &'a core_model::tasks::Task,
    project: bool,
) -> BoardCard<'a> {
    let dragged = matches!(drag::current(ctx), Some(Dragged::Tasks(ids)) if ids.contains(&task.id));
    BoardCard { task, selected: picks.is_on(shell, &task.id), project, dragged }
}

fn head(ui: &Ui, lane: &Lane, rect: Rect) {
    let t = theme();
    let y = rect.min.y + 20.0;
    let note = match lane.put {
        Put::Done => "this week".into(),
        _ if lane.minutes > 0 => length_text(lane.minutes),
        _ => String::new(),
    };
    let label = ui.interact(rect, ui.scope_id().with("head"), Sense::hover());
    let spoken = format!("{}, {}", lane.name, lane.cards.len());
    label.widget_info(|| WidgetInfo::labeled(Role::Label, true, &spoken));
    let dot = Rect::from_center_size(pos2(rect.min.x + 16.0, y), vec2(8.0, 8.0));
    ui.painter().rect_filled(dot, CornerRadius::same(3), t.tint(lane.tint).solid);
    let note = Txt::detail(note).faint().galley(ui, 90.0);
    let end = rect.max.x - 13.0 - note.size().x;
    ui.painter().galley(pos2(end, y - note.size().y / 2.0), note, t.faint);
    let count = Txt::detail(lane.cards.len().to_string()).faint().galley(ui, 60.0);
    let name = Txt::section(&lane.name).one_line().galley(ui, end - rect.min.x - 50.0 - count.size().x);
    let x = rect.min.x + 28.0;
    let after = x + name.size().x + 8.0;
    ui.painter().galley(pos2(x, y - name.size().y / 2.0), name, t.text);
    ui.painter().galley(pos2(after, y - count.size().y / 2.0 + 0.5), count, t.faint);
}
