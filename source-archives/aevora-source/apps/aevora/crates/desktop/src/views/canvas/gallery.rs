use super::actions::export_board;
use super::clip;
use super::index::Index;
use super::menu::favorite_item;
use super::view::{MOST_IN_TITLE, title_of};
use crate::fonts::{MEDIUM, REGULAR};
use crate::kit::{
    Column, Field, IconBtn, Item, Table, Txt, above_empty, context, digits, empty, list_bar, menu, menu_line, scroll,
    segments, space, submitted, warmth,
};
use crate::parts::{ago, named, project_name};
use crate::route::Route;
use crate::shell::{Cmd, Shell};
use crate::theme::{Theme, mix, theme};
use crate::views::{View, main_action};
use core_model::canvas::{Board, Info, Kind, Node, Summary};
use core_model::projects::Tint;
use core_model::{Actor, Id, Ref, RefKind};
use eframe::egui;
use egui::{
    Color32, CornerRadius, Role, Sense, Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, epaint::CubicBezierShape, pos2,
    vec2,
};
use geometry::Rect;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

const PICTURE: f32 = 130.0;
const CARD: f32 = 190.0;
const RADIUS: CornerRadius = CornerRadius::same(8);
const GAP: f32 = 14.0;
/// The least width of a card.
const LEAST: f32 = 240.0;
/// Whether the canvases are pictures or a table.
const LAYOUT: &str = "canvases.layout";
/// A board with more objects is not read only to draw a small picture of it.
const MOST_READ: usize = 1_500;
/// How many seconds a very large canvas has to be left alone before its picture
/// is made.
const STILL: f32 = 1.0;
/// A sketch has a box in each of so many places across and down before any
/// place gets a second one.
const PLACES: (f64, f64) = (18.0, 10.0);
const BOXES: usize = 180;
const LINES: usize = 60;
/// Places in a sketch go from 0 to this.
const UNIT: f64 = 1_000.0;

#[derive(Clone, Copy, PartialEq)]
enum By {
    Name,
    Project,
    Changed,
    Objects,
}

/// All canvases, the one changed last first.
pub struct Gallery {
    sketches: HashMap<Id, Sketch>,
    renaming: Option<(Id, String)>,
    /// What is looked for, while the field for it is open.
    filter: Option<String>,
    /// Whether it goes up comes second.
    sort: (By, bool),
}

impl Default for Gallery {
    fn default() -> Self {
        Self { sketches: HashMap::new(), renaming: None, filter: None, sort: (By::Changed, false) }
    }
}

/// A rough picture of a canvas that is quick to draw and small to keep.
#[derive(Clone, Debug, Default, PartialEq)]
struct Sketch {
    /// The state of the canvas it was made from.
    of: String,
    /// Width and height of the canvas.
    size: [f64; 2],
    boxes: Vec<Shape>,
    lines: Vec<Line>,
}

/// A line from one place to another. The branches of a map have the color of
/// what they lead to.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Line {
    ends: [i64; 4],
    branch: Option<Tint>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Shape {
    place: [i64; 4],
    tint: Tint,
    look: Look,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Look {
    Box,
    Paper,
    Words,
    Group,
    Dark,
    Topic,
    Leaf,
}

const LOOKS: [Look; 7] = [Look::Box, Look::Paper, Look::Words, Look::Group, Look::Dark, Look::Topic, Look::Leaf];

impl Sketch {
    fn of(board: &Board) -> Self {
        let of = board.info().updated.to_string();
        let Some(all) = board.content_bounds() else { return Self { of, ..Self::default() } };
        let (w, h) = (all.width().max(1.0), all.height().max(1.0));
        let part = |v: f64, low: f64, size: f64| ((v - low) / size * UNIT).round() as i64;
        let hidden = board.hidden();
        let nodes = board.nodes().filter(|n| !hidden.contains(&n.id)).enumerate().collect();
        let mut nodes = most_telling(nodes, all);
        nodes.sort_by_key(|(n, node)| (!node.is_group(), *n));
        let mut index = Index::default();
        index.refresh(board);
        let boxes = nodes.into_iter().map(|(_, node)| Shape {
            place: [
                part(node.x, all.x0, w),
                part(node.y, all.y0, h),
                part(node.w, 0.0, w).max(1),
                part(node.h, 0.0, h).max(1),
            ],
            tint: node.tint,
            look: match &node.kind {
                Kind::Sticky { .. } => Look::Paper,
                Kind::Text { .. } | Kind::Ink { .. } => Look::Words,
                Kind::Group { .. } => Look::Group,
                Kind::Topic { parent: None, .. } => Look::Dark,
                Kind::Topic { .. } if index.level(&node.id) == 1 => Look::Topic,
                Kind::Topic { .. } => Look::Leaf,
                _ => Look::Box,
            },
        });
        let tint = |id: &Id| board.node(id).map(|n| n.tint);
        let branches = index.branches.iter().map(|b| (&b.path, tint(&b.child)));
        let ends = index.wires.iter().map(|w| (&w.path, None)).chain(branches);
        let every = (index.wires.len() + index.branches.len()).div_ceil(LINES).max(1);
        let lines = ends.step_by(every).map(|(path, branch)| {
            let ((ax, ay), (bx, by)) = (path.start(), path.end());
            let ends = [part(ax, all.x0, w), part(ay, all.y0, h), part(bx, all.x0, w), part(by, all.y0, h)];
            Line { ends, branch }
        });
        Self { of, size: [w, h], boxes: boxes.collect(), lines: lines.collect() }
    }

    fn save(&self) -> Value {
        let boxes = self.boxes.iter().map(|b| {
            let look = LOOKS.iter().position(|l| *l == b.look).unwrap_or(0);
            let tint = number_of(b.tint);
            let [x, y, w, h] = b.place;
            json!([x, y, w, h, tint, look])
        });
        let lines = self.lines.iter().map(|l| {
            let mut line = l.ends.to_vec();
            line.extend(l.branch.map(|tint| number_of(tint) as i64));
            line
        });
        json!({
            "of": self.of,
            "size": self.size,
            "boxes": boxes.collect::<Vec<_>>(),
            "lines": lines.collect::<Vec<_>>(),
        })
    }

    fn load(value: &Value) -> Option<Self> {
        let number = |v: Option<&Value>| v.and_then(Value::as_i64);
        let boxes = value.get("boxes")?.as_array()?.iter().take(BOXES).filter_map(|b| {
            let at = |n: usize| number(b.get(n));
            Some(Shape {
                place: [at(0)?, at(1)?, at(2)?, at(3)?],
                tint: usize::try_from(at(4)?).ok().and_then(|n| Tint::ALL.get(n).copied()).unwrap_or(Tint::Neutral),
                look: usize::try_from(at(5)?).ok().and_then(|n| LOOKS.get(n).copied()).unwrap_or(Look::Box),
            })
        });
        let size = |n: usize| value.get("size")?.get(n)?.as_f64().filter(|v| v.is_finite() && *v > 0.0);
        let lines = value.get("lines")?.as_array()?.iter().take(LINES).filter_map(|l| {
            let at = |n: usize| number(l.get(n));
            let branch = at(4).and_then(|n| Tint::ALL.get(usize::try_from(n).ok()?).copied());
            Some(Line { ends: [at(0)?, at(1)?, at(2)?, at(3)?], branch })
        });
        Some(Self {
            of: value.get("of")?.as_str()?.to_string(),
            size: [size(0).unwrap_or(1.0), size(1).unwrap_or(1.0)],
            boxes: boxes.collect(),
            lines: lines.collect(),
        })
    }

    fn draw(&self, ui: &Ui, rect: egui::Rect) {
        let t = theme();
        let inner = rect.shrink2(vec2(18.0, 16.0));
        let scale = (inner.width() / self.size[0] as f32).min(inner.height() / self.size[1] as f32).min(0.4);
        let size = vec2(self.size[0] as f32, self.size[1] as f32) * scale;
        let corner = inner.center() - size / 2.0;
        let at = |x: i64, y: i64| corner + vec2(x as f32 * size.x, y as f32 * size.y) / UNIT as f32;
        let line = Stroke::new(1.0, t.faint.gamma_multiply(0.7));
        let painter = ui.painter().with_clip_rect(rect.shrink(1.0).intersect(ui.clip_rect()));
        ground(&painter, rect, t.dots);
        for shape in self.boxes.iter().filter(|b| b.look == Look::Group) {
            shape.draw(&painter, &t, at);
        }
        for Line { ends: [ax, ay, bx, by], branch } in &self.lines {
            let (from, to) = (at(*ax, *ay), at(*bx, *by));
            let Some(tint) = branch else {
                painter.line_segment([from, to], line);
                continue;
            };
            let bend = vec2((to.x - from.x) / 2.0, 0.0);
            let color = t.tint(*tint).solid;
            let points = [from, from + bend, to - bend, to];
            painter.add(CubicBezierShape::from_points_stroke(
                points,
                false,
                Color32::TRANSPARENT,
                Stroke::new(1.3, color),
            ));
        }
        for shape in self.boxes.iter().filter(|b| b.look != Look::Group) {
            shape.draw(&painter, &t, at);
        }
    }
}

/// The dots of a canvas, small.
fn ground(painter: &egui::Painter, rect: egui::Rect, color: Color32) {
    const STEP: f32 = 14.0;
    let pixels = painter.ctx().pixels_per_point();
    let snap = |v: f32| (v * pixels).round() / pixels;
    let size = snap(1.2).max(1.0 / pixels);
    let mut dots = egui::Mesh::default();
    let mut y = rect.min.y + STEP / 2.0;
    while y < rect.max.y - 2.0 {
        let mut x = rect.min.x + STEP / 2.0;
        while x < rect.max.x - 2.0 {
            let at = pos2(snap(x), snap(y));
            dots.add_colored_rect(egui::Rect::from_min_size(at, vec2(size, size)), color);
            x += STEP;
        }
        y += STEP;
    }
    painter.add(dots);
}

impl Shape {
    fn draw(&self, painter: &egui::Painter, t: &Theme, at: impl Fn(i64, i64) -> egui::Pos2) {
        let [x, y, w, h] = self.place;
        let corner = at(x, y);
        let end = at(x + w, y + h).max(corner + vec2(2.0, 2.0));
        let rect = egui::Rect::from_min_max(corner, end);
        let tint = t.tint(self.tint);
        let neutral = self.tint == Tint::Neutral;
        let short = rect.width().min(rect.height());
        if self.look == Look::Leaf {
            let line = Stroke::new(1.0, tint.solid);
            painter.line_segment([rect.left_bottom(), rect.right_bottom()], line);
            let bar = egui::Rect::from_center_size(rect.center(), vec2(rect.width() * 0.7, 1.5));
            painter.rect_filled(bar, 1, t.muted.gamma_multiply(0.45));
            return;
        }
        let round = matches!(self.look, Look::Dark | Look::Topic);
        let radius = CornerRadius::same(if round { short / 2.0 } else { (short * 0.12).min(5.0) } as u8);
        let (fill, line) = match self.look {
            Look::Box if neutral => (t.menu, t.line_strong),
            Look::Box => (tint.wash, tint.solid.gamma_multiply(0.6)),
            Look::Paper => (t.sticky(self.tint).0, Color32::TRANSPARENT),
            Look::Words => (t.faint.gamma_multiply(0.45), Color32::TRANSPARENT),
            Look::Group if neutral => (t.hover, t.line_strong),
            Look::Group => (tint.wash, tint.solid.gamma_multiply(0.45)),
            Look::Topic => (tint.paper, Color32::TRANSPARENT),
            Look::Leaf => (Color32::TRANSPARENT, Color32::TRANSPARENT),
            Look::Dark => (if neutral { t.text } else { tint.solid }, Color32::TRANSPARENT),
        };
        painter.rect(rect, radius, fill, Stroke::new(1.0, line), StrokeKind::Inside);
        let has_words = matches!(self.look, Look::Box | Look::Paper) && rect.width() > 22.0 && rect.height() > 14.0;
        if has_words {
            let ink = t.muted.gamma_multiply(0.45);
            for (row, part) in [0.55, 0.75].into_iter().enumerate() {
                let top = rect.min + vec2(5.0, 5.0 + row as f32 * 4.5);
                if top.y + 2.0 < rect.max.y - 3.0 {
                    let bar = egui::Rect::from_min_size(top, vec2((rect.width() - 10.0) * part, 2.0));
                    painter.rect_filled(bar, 1, ink);
                }
            }
        }
    }
}

/// Makes the small picture of a canvas that was changed or never looked at. A
/// canvas is read for it, one in each frame. A very large one has to be open.
fn learn_picture(shell: &mut Shell, id: &Id) {
    let Some((updated, objects)) = state_of(shell, id) else { return };
    let known = shell.ws.state(&sketch_key(id)).and_then(|v| v.get("of")).and_then(Value::as_str);
    let is_open = shell.ws.boards.get(id).is_some();
    if known == Some(updated.as_str()) || (!is_open && objects > MOST_READ) {
        return;
    }
    if objects > MOST_READ {
        // It takes a while, so not after each of many changes.
        let changed = shell.ws.boards.get(id).map_or(shell.now, |board| board.info().updated);
        if shell.now.duration_since(changed).as_secs_f32().abs() < STILL {
            return shell.ctx.request_repaint_after(std::time::Duration::from_secs_f32(STILL));
        }
    }
    let (ctx, turn) = (shell.ctx.clone(), egui::Id::unique("a canvas was read"));
    let frame = ctx.cumulative_frame_nr();
    if !is_open {
        if ctx.data(|d| d.get_temp(turn)) == Some(frame) {
            return ctx.request_repaint();
        }
        ctx.data_mut(|d| d.insert_temp(turn, frame));
    }
    let made = shell.ws.boards.peek(id, Sketch::of);
    let sketch = Sketch { of: updated, ..made.unwrap_or_default() };
    shell.ws.set_state(&sketch_key(id), sketch.save());
}

/// When a canvas was last changed, as it is now, and how much is on it.
fn state_of(shell: &Shell, id: &Id) -> Option<(String, usize)> {
    if let Some(board) = shell.ws.boards.get(id) {
        return Some((board.info().updated.to_string(), board.len()));
    }
    shell.ws.boards.summary(id).map(|s| (s.info.updated.to_string(), s.objects))
}

/// The largest objects say most about a canvas, but not all from one corner.
fn most_telling(mut nodes: Vec<(usize, &Node)>, all: Rect) -> Vec<(usize, &Node)> {
    if nodes.len() <= BOXES {
        return nodes;
    }
    nodes.sort_by(|a, b| (b.1.w * b.1.h).total_cmp(&(a.1.w * a.1.h)));
    let mut taken = HashSet::new();
    let (first, rest): (Vec<_>, Vec<_>) = nodes.into_iter().partition(|(_, node)| {
        let (x, y) = node.center();
        let across = (x - all.x0) / all.width().max(1.0) * PLACES.0;
        let down = (y - all.y0) / all.height().max(1.0) * PLACES.1;
        taken.insert((across as i64, down as i64))
    });
    first.into_iter().chain(rest).take(BOXES).collect()
}

fn number_of(tint: Tint) -> usize {
    Tint::ALL.iter().position(|t| *t == tint).unwrap_or(0)
}

fn sketch_key(id: &Id) -> String {
    format!("canvas.sketch.{id}")
}

/// Remembers how a canvas looks for the gallery, without the gallery having to read it.
pub fn keep_sketch(shell: &mut Shell, id: &Id) {
    let Some(board) = shell.ws.boards.get(id) else { return };
    let updated = board.info().updated.to_string();
    let known = shell.ws.state(&sketch_key(id)).and_then(|v| v.get("of")).and_then(Value::as_str);
    if known != Some(updated.as_str()) {
        let sketch = Sketch::of(board).save();
        shell.ws.set_state(&sketch_key(id), sketch);
    }
}

impl View for Gallery {
    fn draws_bar(&self) -> bool {
        true
    }

    fn show(&mut self, ui: &mut Ui, shell: &mut Shell) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let all = current(shell);
        self.head(ui, shell, all.len());
        if all.is_empty() {
            above_empty(ui);
            let text = "A surface without edges for notes, tasks and pictures.";
            if empty(ui, "canvas", "No canvases yet", text, Some(("plus", "New canvas"))) {
                shell.run(Cmd::NewCanvas);
            }
            return;
        }
        let side = crate::kit::side(ui.available_width());
        let mut table = shell.ws.state(LAYOUT).and_then(Value::as_str) == Some("table");
        space(ui, 8.0);
        ui.horizontal(|ui| {
            ui.add_space(side);
            if segments(ui, &mut table, &[(false, "matrix", "Gallery"), (true, "table", "Table")]) {
                shell.ws.set_state(LAYOUT, json!(if table { "table" } else { "gallery" }));
            }
        });
        space(ui, if table { 8.0 } else { 16.0 });
        let words = self.filter.as_deref().unwrap_or_default().trim().to_lowercase();
        let has_words = |s: &&Summary| words.is_empty() || title_of(&s.info).to_lowercase().contains(&words);
        let mut shown: Vec<&Summary> = all.iter().filter(has_words).collect();
        if shown.is_empty() {
            above_empty(ui);
            let text = "Try a part of the title.";
            if empty(ui, "search", "Nothing fits these filters", text, Some(("close", "Clear the filters"))) {
                self.filter = None;
            }
            return;
        }
        self.sort(shell, &mut shown);
        if !table {
            self.learn(shell, &all);
        }
        let margin = egui::Margin { left: side as i8, right: side as i8, top: 0, bottom: 40 };
        scroll(ui, "canvases", |ui| {
            egui::Frame::new().inner_margin(margin).show(ui, |ui| {
                if table {
                    self.table(ui, shell, &shown);
                } else {
                    self.grid(ui, shell, &shown);
                }
            });
        });
    }

    fn leave(&mut self, shell: &mut Shell) {
        if let Some((id, title)) = self.renaming.take() {
            rename(shell, &id, title.trim());
        }
        self.filter = None;
    }
}

impl Gallery {
    fn head(&mut self, ui: &mut Ui, shell: &mut Shell, count: usize) {
        let narrow = ui.available_width() < 560.0;
        let words = if count > 0 { count.to_string() } else { String::new() };
        list_bar(ui, "Canvases", &words, |ui| {
            if main_action(ui, "New canvas", if narrow { f32::INFINITY } else { 260.0 }).clicked() {
                shell.run(Cmd::NewCanvas);
            }
            let more = IconBtn::new("more", "More about canvases").show(ui);
            menu(&more, 200.0, |ui| {
                if Item::new("Import a canvas").icon("import").show(ui) {
                    shell.run(Cmd::ImportCanvas);
                }
            });
            if count == 0 {
                return;
            }
            let field = Field::new("canvas filter", "Filter by title").width(if narrow { 120.0 } else { 200.0 });
            let field = field.height(28.0);
            let id = field.id();
            let look = IconBtn::new("search", "Search the canvases").on(self.filter.is_some()).show(ui).clicked();
            if let Some(text) = &mut self.filter {
                let response = field.show(ui, text);
                if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.filter = None;
                }
            }
            if look {
                // The field comes in the next frame, or this click would take the keyboard from it.
                self.filter = if self.filter.is_some() { None } else { Some(String::new()) };
                crate::kit::focus(ui.ctx(), id, "");
            }
        });
    }

    fn sort(&self, shell: &Shell, all: &mut [&Summary]) {
        let (by, up) = self.sort;
        let project = |s: &Summary| shell.ws.project(s.info.project.as_ref()).map(|p| p.name.to_lowercase());
        all.sort_by(|a, b| {
            let order = match by {
                By::Name => title_of(&a.info).to_lowercase().cmp(&title_of(&b.info).to_lowercase()),
                // Those without a project stay at the end.
                By::Project => match (project(a), project(b)) {
                    (Some(a), Some(b)) => a.cmp(&b),
                    (a, b) if up => b.is_some().cmp(&a.is_some()),
                    (a, b) => a.is_some().cmp(&b.is_some()),
                },
                By::Changed => a.info.updated.cmp(&b.info.updated),
                By::Objects => a.objects.cmp(&b.objects),
            };
            if up { order } else { order.reverse() }
        });
    }

    fn table(&mut self, ui: &mut Ui, shell: &mut Shell, all: &[&Summary]) {
        let room = ui.available_width();
        let mut columns = vec![(By::Name, Column::new("Name", "text", 0.0))];
        if room >= 712.0 {
            columns.push((By::Project, Column::new("Project", "folder", 180.0)));
        }
        if room >= 450.0 {
            columns.push((By::Changed, Column::new("Changed", "clock", 150.0)));
        }
        if room >= 712.0 {
            columns.push((By::Objects, Column::new("Objects", "", 100.0).right()));
        }
        let shown: Vec<Column> =
            columns.iter().map(|(by, c)| c.sorted((self.sort.0 == *by).then_some(self.sort.1))).collect();
        let table = Table::new("canvases", &shown);
        for (i, head) in table.head(ui, None) {
            if head.clicked() {
                let by = columns[i].0;
                let first = matches!(by, By::Name | By::Project);
                self.sort = (by, if self.sort.0 == by { !self.sort.1 } else { first });
            }
        }
        for summary in all {
            self.row(ui, shell, &table, &columns, summary);
        }
    }

    fn row(&mut self, ui: &mut Ui, shell: &mut Shell, table: &Table, columns: &[(By, Column)], summary: &Summary) {
        let id = &summary.info.id;
        let title = title_of(&summary.info);
        let response = table.row(ui, id.as_str(), &format!("Open {title}"), false, |ui, i| match columns[i].0 {
            By::Name => {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (sign, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                crate::icons::paint(ui.painter(), "canvas", sign.center(), 16.0, theme().muted, false);
                if self.renaming.as_ref().is_some_and(|(of, _)| of == id) {
                    let place = ui.available_rect_before_wrap();
                    return self.rename_field(ui, shell, id, place);
                }
                Txt::new(&title).medium().one_line().show(ui);
                if summary.marked > 0 && ui.available_width() > 60.0 {
                    let new = Txt::detail(format!("{} new", summary.marked));
                    new.color(theme().agent).show(ui);
                }
            }
            By::Project => {
                if let Some(project) = shell.ws.project(summary.info.project.as_ref()) {
                    let color = theme().tint(project.color).solid;
                    project_name(ui, ui.available_rect_before_wrap(), named(&project.name), color);
                }
            }
            By::Changed => _ = Txt::new(changed(shell, summary)).size(13.0).muted().one_line().show(ui),
            By::Objects => _ = digits(summary.objects.to_string(), 13.0, REGULAR).muted().show(ui),
        });
        context(&response, 210.0, |ui| self.items(ui, shell, summary));
        if response.clicked() {
            shell.run(Cmd::Go(Route::Canvas(id.clone())));
        }
    }

    /// Fetches the pictures.
    fn learn(&mut self, shell: &mut Shell, all: &[Summary]) {
        for summary in all {
            let (id, updated) = (&summary.info.id, summary.info.updated.to_string());
            if self.sketches.get(id).is_some_and(|s| s.of == updated) {
                continue;
            }
            learn_picture(shell, id);
            let made = shell.ws.state(&sketch_key(id)).and_then(Sketch::load);
            if let Some(sketch) = made.filter(|s| s.of == updated) {
                self.sketches.insert(id.clone(), sketch);
            }
        }
    }

    fn grid(&mut self, ui: &mut Ui, shell: &mut Shell, all: &[&Summary]) {
        let room = ui.available_width();
        let columns = ((room + GAP) / (LEAST + GAP)).floor().max(1.0) as usize;
        let width = ((room - GAP * (columns - 1) as f32) / columns as f32).floor();
        for row in all.chunks(columns) {
            let (area, _) = ui.allocate_exact_size(vec2(room, CARD), Sense::hover());
            if ui.is_rect_visible(area) {
                for (n, summary) in row.iter().enumerate() {
                    let left = area.min.x + n as f32 * (width + GAP);
                    let rect = egui::Rect::from_min_size(pos2(left, area.min.y), vec2(width, CARD));
                    self.card(ui, shell, summary, rect);
                }
            }
            space(ui, GAP);
        }
    }

    fn card(&mut self, ui: &mut Ui, shell: &mut Shell, summary: &Summary, rect: egui::Rect) {
        let t = theme();
        let id = &summary.info.id;
        let title = title_of(&summary.info);
        let response = ui.interact(rect, egui::Id::unique(("canvas card", id.as_str())), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Open {title}")));
        let over = ui.rect_contains_pointer(rect);
        let edge = mix(t.line_strong, t.box_line, warmth(ui.ctx(), response.id, over));
        let picture = rect.with_max_y(rect.min.y + PICTURE);
        ui.painter().rect_filled(rect, RADIUS, t.canvas);
        ui.painter().rect_filled(picture, CornerRadius { sw: 0, se: 0, ..RADIUS }, t.board);
        match self.sketches.get(id) {
            Some(sketch) if !sketch.boxes.is_empty() => sketch.draw(ui, picture),
            _ => crate::icons::paint(ui.painter(), "canvas", picture.center(), 24.0, t.faint, false),
        }
        ui.painter().hline(rect.x_range(), picture.max.y - 0.5, Stroke::new(1.0, t.line));
        ui.painter().rect_stroke(rect, RADIUS, Stroke::new(1.0, edge), StrokeKind::Inside);
        crate::kit::focus_ring(ui, &response, rect, RADIUS.nw);
        if summary.marked > 0 {
            badge(ui, picture, summary.marked);
        }

        let more_id = egui::Id::unique(("more about a canvas", id.as_str()));
        let lit = over || response.has_focus() || ui.data(|d| d.get_temp::<bool>(more_id)).unwrap_or_default();
        let text = egui::Rect::from_min_max(pos2(rect.min.x + 14.0, picture.max.y + 9.0), rect.max - vec2(14.0, 9.0));
        let head = egui::Rect::from_min_size(text.min, vec2(text.width() - if lit { 24.0 } else { 0.0 }, 20.0));
        if self.renaming.as_ref().is_some_and(|(of, _)| of == id) {
            self.rename_field(ui, shell, id, head);
        } else {
            Txt::new(&title).medium().one_line().paint_in(ui, head);
        }
        let below = egui::Rect::from_min_size(head.min + vec2(0.0, 22.0), vec2(text.width(), 16.0));
        let day = changed(shell, summary);
        let about = Txt::detail(format!("{day}, {}", super::live::count(summary.objects, "object"))).muted();
        let used = about.paint_in(ui, below);
        if let Some(project) = shell.ws.project(summary.info.project.as_ref()) {
            // A project stands at the right as long as its name has room.
            let room = below.width() - used - 12.0 - 14.0;
            let name = Txt::detail(named(&project.name)).galley(ui, f32::INFINITY).size().x;
            if room > 48.0 {
                let place = below.with_min_x(below.max.x - 14.0 - name.min(room).ceil());
                project_name(ui, place, named(&project.name), t.tint(project.color).solid);
            }
        }

        let corner = egui::Rect::from_min_size(pos2(rect.max.x - 36.0, head.center().y - 14.0), vec2(28.0, 28.0));
        let mut tools = ui.new_child(UiBuilder::new().id_salt(("tools", id.as_str())).max_rect(corner));
        tools.set_opacity(if lit { 1.0 } else { 0.0 });
        let short: String = title.chars().take(60).collect();
        let more = IconBtn::new("more", &format!("More about {short}")).show(&mut tools);
        let open = menu(&more, 210.0, |ui| self.items(ui, shell, summary)).is_some();
        let lit = open || more.has_focus();
        ui.data_mut(|d| d.insert_temp(more_id, lit));
        context(&response, 210.0, |ui| self.items(ui, shell, summary));
        if response.clicked() {
            shell.run(Cmd::Go(Route::Canvas(id.clone())));
        }
    }

    fn rename_field(&mut self, ui: &mut Ui, shell: &mut Shell, id: &Id, rect: egui::Rect) {
        let Some((_, mut text)) = self.renaming.take() else { return };
        let mut child = ui.new_child(UiBuilder::new().id_salt("rename").max_rect(rect));
        let field = Field::new("canvas rename", "Untitled canvas").name("Title of the canvas").bare();
        let font = MEDIUM.at(14.0);
        let response = field.font(font).width(rect.width()).show(&mut child, &mut text);
        if submitted(ui, &response) || (response.lost_focus() && !ui.input(|i| i.key_pressed(egui::Key::Escape))) {
            rename(shell, id, text.trim());
        } else if !response.lost_focus() {
            self.renaming = Some((id.clone(), text));
        }
    }

    fn items(&mut self, ui: &mut Ui, shell: &mut Shell, summary: &Summary) {
        let id = &summary.info.id;
        if Item::new("Open").icon("canvas").show(ui) {
            shell.run(Cmd::Go(Route::Canvas(id.clone())));
        }
        if shell.config.show_tabs && Item::new("Open in a new tab").icon("plus").show(ui) {
            shell.run(Cmd::OpenTab(Route::Canvas(id.clone())));
        }
        menu_line(ui);
        favorite_item(ui, shell, id);
        if Item::new("Rename").icon("edit").show(ui) {
            self.renaming = Some((id.clone(), summary.info.title.clone()));
            crate::kit::focus(&shell.ctx, Field::new("canvas rename", "").id(), &summary.info.title);
        }
        if Item::new("Duplicate").icon("duplicate").show(ui) {
            duplicate(shell, id);
        }
        if Item::new("Export").icon("export").show(ui) {
            export_board(shell, id);
        }
        menu_line(ui);
        if Item::new("Delete").icon("trash").danger().show(ui) {
            shell.run(Cmd::Delete(vec![Ref::new(RefKind::Canvas, id.clone())]));
        }
    }
}

/// "Just now" or "Yesterday".
fn changed(shell: &Shell, summary: &Summary) -> String {
    let mut words = ago(summary.info.updated, shell.now);
    if let Some(first) = words.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    words
}

/// What the canvases are like now. The lists of the workspace only know what is saved.
fn current(shell: &Shell) -> Vec<Summary> {
    let boards = &shell.ws.boards;
    let now = |saved: &Summary| {
        let mut s = saved.clone();
        if let Some(board) = boards.get(&s.info.id) {
            (s.info, s.objects, s.marked) = (board.info().clone(), board.len(), board.marked().count());
        }
        s
    };
    let mut all: Vec<Summary> = boards.list().into_iter().map(now).collect();
    all.sort_by_key(|s| std::cmp::Reverse(s.info.updated));
    all
}

/// Says that an agent changed something nobody looked at.
fn badge(ui: &Ui, picture: egui::Rect, marked: usize) {
    let t = theme();
    let label = format!("{marked} new");
    let galley = Txt::new(label).size(11.5).medium().color(t.agent).one_line().galley(ui, 80.0);
    let size = galley.size() + vec2(27.0, 7.0);
    let rect = egui::Rect::from_min_size(picture.right_top() + vec2(-size.x - 8.0, 8.0), size);
    ui.painter().rect(rect, 11, t.menu, Stroke::new(1.0, t.agent.gamma_multiply(0.5)), StrokeKind::Inside);
    crate::icons::paint(ui.painter(), "agent", pos2(rect.min.x + 12.0, rect.center().y), 12.0, t.agent, false);
    ui.painter().galley(rect.min + vec2(20.0, 3.5), galley, t.agent);
}

fn rename(shell: &mut Shell, id: &Id, title: &str) {
    let title = &title[..title.floor_char_boundary(MOST_IN_TITLE)];
    let done = match shell.ws.boards.open(id, &mut shell.ws.notices) {
        Ok(board) => {
            let mut draft = board.edit(Actor::Human, "Rename canvas");
            draft.info(|i| i.title = title.to_string());
            draft.commit().map(|_| ()).map_err(|problem| problem.to_string())
        }
        Err(problem) => Err(problem),
    };
    if let Err(problem) = done {
        shell.toasts.error(problem);
    }
}

/// A second canvas with the same things. Tasks stay with the first one.
fn duplicate(shell: &mut Shell, id: &Id) {
    let copied = shell.ws.boards.peek(id, |board| {
        let mut index = Index::default();
        index.refresh(board);
        let all: Vec<Id> = board.nodes().map(|n| n.id.clone()).collect();
        let wires: Vec<Id> = board.edges().map(|e| e.id.clone()).collect();
        let clip = clip::take(board, &index, &all, &wires);
        let (mut nodes, edges) = clip.fresh(0.0, 0.0, None);
        for (new, old) in nodes.iter_mut().zip(&clip.nodes) {
            new.locked = old.locked;
        }
        (board.info().clone(), nodes, edges)
    });
    let (info, nodes, edges) = match copied {
        Ok(copied) => copied,
        Err(problem) => return shell.toasts.error(problem),
    };
    let title = format!("{} copy", title_of(&info));
    let new = Info { description: info.description, tags: info.tags, project: info.project, ..Info::new(&title) };
    let new = shell.ws.boards.create(new);
    let Some(board) = shell.ws.boards.get_mut(&new) else { return };
    let mut draft = board.edit(Actor::Human, "Duplicate canvas");
    clip::insert(&mut draft, nodes, edges);
    match draft.commit() {
        Ok(_) => shell.toasts.offer(format!("Made \"{title}\""), "Open", Cmd::Go(Route::Canvas(new))),
        Err(problem) => shell.toasts.error(problem.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sketch_is_small_and_survives_being_saved() {
        let mut board = Board::new(Info::new("Many"));
        let mut d = board.edit(Actor::Human, "Fill");
        for n in 0..400 {
            let kind = Kind::Sticky { text: "word".into() };
            d.put(Node::new(kind, f64::from(n % 20) * 200.0, f64::from(n / 20) * 200.0).tinted(Tint::Pink));
        }
        d.commit().unwrap();
        let sketch = Sketch::of(&board);
        assert_eq!(sketch.boxes.len(), BOXES);
        assert_eq!(Sketch::load(&sketch.save()), Some(sketch.clone()));
        assert!(sketch.save().to_string().len() < 8_000);
        assert!(sketch.boxes.iter().any(|b| b.place[1] > 900), "the whole canvas is shown, not only its top");
        assert_eq!(Sketch::load(&json!({ "of": 1 })), None);
    }

    #[test]
    fn a_place_without_canvases_keeps_its_title_and_shows_how_to_begin() {
        use egui_kittest::kittest::Queryable;
        let mut harness = crate::testing::app("gallery-none");
        harness.state_mut().shell.run(Cmd::Go(Route::Canvases));
        harness.run_steps(4);
        crate::testing::shot(&mut harness, "gallery-none");
        let window = harness.ctx.content_rect();
        let words = harness.get_by_label("No canvases yet").rect();
        assert!(window.contains_rect(words), "{words:?}");
        let title = |r: egui::Rect| r.height() >= 28.0 && r.max.y < words.min.y;
        assert!(harness.query_all_by_label("Canvases").any(|n| title(n.rect())), "the page has a title");
    }
}
