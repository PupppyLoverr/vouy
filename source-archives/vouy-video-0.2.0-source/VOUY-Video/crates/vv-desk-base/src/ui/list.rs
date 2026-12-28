//! Lists and grids that only build the rows on screen, for thousands of items.

use gpui::{Action, AnyElement, App, ElementId, IntoElement, KeyBinding, Pixels, UniformListScrollHandle, Window, div, prelude::*, px, uniform_list};

use super::{bind, h, scrollbar};

/// The room at the right of a grid that belongs to the scrollbar.
pub const BAR: Pixels = px(10.);

/// A list of rows with the same height. `row` builds one of them.
pub fn virtual_list<R: IntoElement>(
    id: impl Into<ElementId>,
    count: usize,
    scroll: &UniformListScrollHandle,
    row: impl Fn(usize, &mut Window, &mut App) -> R + 'static,
) -> AnyElement {
    let id = id.into();
    let bar = scroll.0.borrow().base_handle.clone();
    div()
        .relative()
        .size_full()
        .min_h_0()
        .child(
            uniform_list(id.clone(), count, move |range, window, cx| range.map(|i| div().w_full().child(row(i, window, cx))).collect::<Vec<_>>())
                .track_scroll(scroll)
                .size_full(),
        )
        .child(scrollbar((id, "bar"), &bar, false))
        .into_any_element()
}

/// An arrow key in a list or grid: steps to the side and down, and whether the selection grows.
#[derive(Clone, Copy, PartialEq, Debug, Action)]
#[action(namespace = grid, no_json)]
pub struct GridMove(pub isize, pub isize, pub bool);

/// Enter in a list or grid.
#[derive(Clone, Copy, PartialEq, Debug, Action)]
#[action(namespace = grid, no_json)]
pub struct GridOpen;

/// The key context of lists and grids that take arrow keys. They win over the app's shortcuts there.
pub const GRID: &str = "Grid";

pub(super) fn bind_keys(cx: &mut App) {
    let mut keys = vec![KeyBinding::new("enter", GridOpen, Some(GRID))];
    for (key, dx, dy) in [("left", -1, 0), ("right", 1, 0), ("up", 0, -1), ("down", 0, 1)] {
        keys.push(KeyBinding::new(key, GridMove(dx, dy, false), Some(GRID)));
        keys.push(bind(&format!("shift-{key}"), GridMove(dx, dy, true), Some(GRID), cx));
    }
    cx.bind_keys(keys);
}

/// How many cells of at least `min` pixels fit side by side, with `gap` between them.
pub fn columns(width: f32, min: f32, gap: f32) -> usize {
    (((width + gap) / (min + gap)).floor() as usize).max(1)
}

/// A grid of cells with the same height. The cells share the full `width`. `cell` builds one of them.
#[allow(clippy::too_many_arguments)]
pub fn virtual_grid<R: IntoElement>(
    id: impl Into<ElementId>,
    count: usize,
    width: Pixels,
    min_cell: Pixels,
    cell_height: Pixels,
    gap: Pixels,
    scroll: &UniformListScrollHandle,
    cell: impl Fn(usize, &mut Window, &mut App) -> R + 'static,
) -> AnyElement {
    let across = columns((width - BAR).into(), min_cell.into(), gap.into());
    virtual_list(id, count.div_ceil(across), scroll, move |row, window, cx| {
        let cells = (row * across..(row + 1) * across).map(|i| {
            let d = div().flex_1().min_w_0().h(cell_height);
            if i < count { d.child(cell(i, window, cx)) } else { d }
        });
        let cells: Vec<_> = cells.collect();
        h().w_full().items_start().gap(gap).pb(gap).h(cell_height + gap).pr(BAR).children(cells)
    })
}

/// The next index in a grid for an arrow key. `None` when the move leaves the grid.
pub fn grid_step(at: usize, count: usize, across: usize, dx: isize, dy: isize) -> Option<usize> {
    let next = at as isize + dx + dy * across as isize;
    (0..count as isize).contains(&next).then_some(next as usize)
}

/// Room at the end of a list, so that the last row can be read above a floating bar.
pub fn list_foot() -> gpui::Div {
    div().h(px(12.)).flex_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_fill_the_width() {
        assert_eq!(columns(300., 100., 0.), 3);
        assert_eq!(columns(300., 100., 10.), 2);
        assert_eq!(columns(320., 100., 10.), 3);
        assert_eq!(columns(20., 100., 10.), 1);
    }

    #[test]
    fn arrows_stay_in_the_grid() {
        assert_eq!(grid_step(4, 8, 3, 0, -1), Some(1));
        assert_eq!(grid_step(4, 8, 3, 0, 1), Some(7));
        assert_eq!(grid_step(5, 8, 3, 0, 1), None);
        assert_eq!(grid_step(0, 8, 3, -1, 0), None);
    }
}
