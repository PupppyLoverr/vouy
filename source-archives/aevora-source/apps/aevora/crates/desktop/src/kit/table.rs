use super::{Txt, right, row_ring, touch};
use crate::icons;
use crate::theme::theme;
use eframe::egui;
use egui::{Align, CornerRadius, Id, Layout, Rect, Response, Role, Sense, Stroke, Ui, UiBuilder};
use egui::{WidgetInfo, pos2, vec2};

/// A column of a table. The first one takes the room that the others leave.
#[derive(Clone, Copy)]
pub struct Column<'a> {
    pub name: &'a str,
    pub icon: &'a str,
    pub width: f32,
    /// Numbers stand at the right.
    pub right: bool,
    /// Whether the table is sorted by it, and then whether it goes up.
    pub sorted: Option<bool>,
}

impl<'a> Column<'a> {
    pub fn new(name: &'a str, icon: &'a str, width: f32) -> Self {
        Self { name, icon, width, right: false, sorted: None }
    }

    pub fn right(mut self) -> Self {
        self.right = true;
        self
    }

    pub fn sorted(mut self, sorted: Option<bool>) -> Self {
        self.sorted = sorted;
        self
    }
}

/// A place in a row of a table.
pub struct Cell {
    pub column: usize,
    pub rect: Rect,
}

/// A head with a menu for each column, and rows under it. It asks for no more
/// than the rows that are seen: the caller shows these.
pub struct Table<'a> {
    id: Id,
    columns: &'a [Column<'a>],
    row: f32,
}

const PAD: f32 = 10.0;
const HEAD: f32 = 32.0;
/// What the first column keeps at least.
const FIRST: f32 = 160.0;

impl<'a> Table<'a> {
    pub fn new(id: impl std::hash::Hash, columns: &'a [Column<'a>]) -> Self {
        Self { id: Id::unique(("table", egui::util::hash(id))), columns, row: 36.0 }
    }

    pub fn row_height(mut self, height: f32) -> Self {
        self.row = height;
        self
    }

    /// The columns that have room in `width`, with where they begin and how wide
    /// they are. The last ones are left out first.
    pub fn places(&self, width: f32) -> Vec<(usize, f32, f32)> {
        let mut shown = self.columns.len();
        let rest = |shown: usize| self.columns[1..shown.max(1)].iter().map(|c| c.width).sum::<f32>();
        while shown > 1 && width - rest(shown) < FIRST {
            shown -= 1;
        }
        let first = width - rest(shown);
        let mut x = 0.0;
        (0..shown)
            .map(|i| {
                let wide = if i == 0 { first } else { self.columns[i].width };
                x += wide;
                (i, x - wide, wide)
            })
            .collect()
    }

    /// The names of the columns. `open` is the one whose menu is open. Returns
    /// the head of each column that is shown, to hang a menu on.
    pub fn head(&self, ui: &mut Ui, open: Option<usize>) -> Vec<(usize, Response)> {
        let t = theme();
        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), HEAD));
        ui.painter().hline(rect.x_range(), rect.max.y - 0.5, Stroke::new(1.0, t.line));
        let mut heads = Vec::new();
        for (i, x, width) in self.places(rect.width()) {
            let column = &self.columns[i];
            let place = Rect::from_min_size(rect.min + vec2(x, 0.0), vec2(width, HEAD - 1.0));
            let response = ui.interact(place, self.id.with(("head", i)), Sense::click());
            let spoken = match column.sorted {
                Some(true) => format!("{}, sorted up", column.name),
                Some(false) => format!("{}, sorted down", column.name),
                None => column.name.to_string(),
            };
            response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &spoken));
            let fill = if open == Some(i) { t.picked } else { touch(&response) };
            ui.painter().rect_filled(place, CornerRadius::same(5), fill);
            let sign = if column.icon.is_empty() { 0.0 } else { 20.0 };
            let arrow = if column.sorted.is_some() { 16.0 } else { 0.0 };
            let name = Txt::new(column.name).size(12.5).muted().one_line();
            let name = name.galley(ui, (width - 2.0 * PAD - sign - arrow).max(20.0));
            let all = sign + name.size().x + arrow;
            let mut x = if column.right { place.max.x - PAD - all } else { place.min.x + PAD };
            let y = place.center().y;
            if sign > 0.0 {
                icons::paint(ui.painter(), column.icon, pos2(x + 7.0, y), 14.0, t.muted, false);
            }
            x += sign;
            let end = x + name.size().x;
            ui.painter().galley(pos2(x, y - name.size().y / 2.0), name, t.muted);
            if let Some(up) = column.sorted {
                let arrow = if up { "arrow-up" } else { "arrow-down" };
                icons::paint(ui.painter(), arrow, pos2(end + 10.0, y), 12.0, t.text, false);
            }
            row_ring(ui, &response, place, 5);
            heads.push((i, response));
        }
        heads
    }

    /// One row. `label` is what a screen reader says, and `cell` draws a column
    /// into the room it gets, from the left, or from the right for numbers.
    pub fn row(
        &self,
        ui: &mut Ui,
        id: impl std::hash::Hash,
        label: &str,
        selected: bool,
        mut cell: impl FnMut(&mut Ui, usize),
    ) -> Response {
        let t = theme();
        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), self.row));
        let response = ui.interact(rect, self.id.with(egui::util::hash(id)), Sense::click_and_drag());
        response.widget_info(|| WidgetInfo::selected(Role::ListItem, true, selected, label));
        ui.ctx().accesskit_node_builder(response.id, |node| node.set_role(egui::accesskit::Role::Row));
        if !ui.is_rect_visible(rect) && !response.has_focus() {
            return response;
        }
        let fill = if selected { t.picked } else { touch(&response) };
        ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
        ui.painter().hline(rect.x_range(), rect.max.y - 0.5, Stroke::new(1.0, t.line));
        for (i, x, width) in self.places(rect.width()) {
            let place = Rect::from_min_size(rect.min + vec2(x + PAD, 0.0), vec2(width - 2.0 * PAD, self.row));
            let layout = Layout::left_to_right(Align::Center);
            let mut child = ui.new_child(UiBuilder::new().id_salt(response.id.with(i)).max_rect(place).layout(layout));
            child.set_clip_rect(place.expand(3.0).intersect(ui.clip_rect()));
            if self.columns[i].right {
                right(&mut child, |ui| cell(ui, i));
            } else {
                cell(&mut child, i);
            }
        }
        row_ring(ui, &response, rect, 7);
        response
    }

    /// Where the columns of a row lie, for one that draws by itself.
    pub fn cells(&self, row: Rect) -> Vec<Cell> {
        let place = |(column, x, width): (usize, f32, f32)| Cell {
            column,
            rect: Rect::from_min_size(row.min + vec2(x + PAD, 0.0), vec2(width - 2.0 * PAD, row.height())),
        };
        self.places(row.width()).into_iter().map(place).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_leave_when_there_is_no_room() {
        let columns = [
            Column::new("Name", "", 0.0),
            Column::new("Project", "", 160.0),
            Column::new("Tags", "", 190.0),
            Column::new("Changed", "", 120.0),
        ];
        let table = Table::new("t", &columns);
        let shown = |width: f32| table.places(width).len();
        assert_eq!([shown(900.0), shown(620.0), shown(330.0), shown(200.0)], [4, 3, 2, 1]);
        for width in [900.0, 620.0, 200.0] {
            let sum: f32 = table.places(width).iter().map(|place| place.2).sum();
            assert_eq!(sum, width, "the columns fill the row");
        }
    }
}
