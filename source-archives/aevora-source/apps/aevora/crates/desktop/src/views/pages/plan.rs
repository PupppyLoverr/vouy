//! Where everything in a list of pages stands. Heads and rows have known
//! heights, so only what is in sight has to be drawn.

use eframe::egui;
use egui::{Rangef, Rect, pos2, vec2};
use std::ops::Range;

pub const ROW: f32 = 36.0;
/// A line that says what the pages under it have in common.
pub const HEAD: f32 = 44.0;
pub const CARD: f32 = 196.0;
/// A folder over the cards.
pub const FOLDER: f32 = 40.0;
pub const GAP: f32 = 16.0;
/// The least and the most that a card is wide.
const NARROWEST: f32 = 220.0;
const WIDEST: f32 = 280.0;

/// Pages that belong together, with their name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    pub name: String,
    /// How many pages it has, also when it is folded.
    pub count: usize,
    pub folded: bool,
    /// Which of the pages that are shown are in it.
    pub range: Range<usize>,
}

/// One group, or the folders, in rows of the same height.
pub struct Block {
    /// Which group stands over it.
    pub group: Option<usize>,
    /// Where the first row starts.
    pub top: f32,
    range: Range<usize>,
    columns: usize,
    /// From one row to the next.
    pitch: f32,
}

impl Block {
    fn rows(&self) -> usize {
        self.range.len().div_ceil(self.columns)
    }

    /// What can be seen of it.
    pub fn within(&self, view: Rect) -> Range<usize> {
        let row = |y: f32| ((y - self.top) / self.pitch).max(0.0);
        let first = (row(view.min.y).floor() as usize).min(self.rows());
        let last = (row(view.max.y).ceil() as usize).min(self.rows());
        let place = |row: usize| (self.range.start + row * self.columns).min(self.range.end);
        place(first)..place(last)
    }
}

/// The folders come first, then the pages. Both are counted in one row.
pub struct Plan {
    pub blocks: Vec<Block>,
    pub folders: usize,
    pub columns: usize,
    across: Rangef,
    gap: f32,
    pub total: f32,
}

impl Plan {
    pub fn new(folders: usize, pages: usize, groups: &[Group], across: Rangef, cards: bool) -> Self {
        let gap = if cards { GAP } else { 0.0 };
        let columns = if cards { ((across.span() + gap) / (NARROWEST + gap)).floor().max(1.0) as usize } else { 1 };
        let mut plan = Self { blocks: Vec::new(), folders, columns, across, gap, total: 0.0 };
        if folders > 0 {
            plan.add(None, 0..folders, if cards { FOLDER + 12.0 } else { ROW });
            plan.total += if cards { 6.0 } else { 0.0 };
        }
        let row = if cards { CARD } else { ROW } + gap;
        if groups.is_empty() && pages > 0 {
            plan.add(None, folders..folders + pages, row);
        }
        for (i, group) in groups.iter().enumerate() {
            plan.total += HEAD;
            plan.add(Some(i), group.range.start + folders..group.range.end + folders, row);
        }
        plan
    }

    fn add(&mut self, group: Option<usize>, range: Range<usize>, pitch: f32) {
        let block = Block { group, top: self.total, range, columns: self.columns, pitch };
        self.total += block.rows() as f32 * pitch;
        self.blocks.push(block);
    }

    pub fn count(&self) -> usize {
        self.blocks.last().map_or(0, |block| block.range.end)
    }

    fn block_of(&self, i: usize) -> usize {
        self.blocks.partition_point(|block| block.range.end <= i).min(self.blocks.len() - 1)
    }

    pub fn place(&self, i: usize) -> Rect {
        let block = &self.blocks[self.block_of(i)];
        let columns = self.columns as f32;
        let mut width = (self.across.span() - self.gap * (columns - 1.0)) / columns;
        if self.columns > 1 {
            width = width.min(WIDEST).floor();
        }
        let (row, column) = ((i - block.range.start) / self.columns, (i - block.range.start) % self.columns);
        let left = self.across.min + column as f32 * (width + self.gap);
        let height = if self.gap > 0.0 && i < self.folders { FOLDER } else { block.pitch - self.gap };
        Rect::from_min_size(pos2(left, block.top + row as f32 * block.pitch), vec2(width, height))
    }

    /// The item over or under another one, also when a head stands between them.
    pub fn beside(&self, i: usize, up: bool) -> usize {
        let at = self.block_of(i);
        let block = &self.blocks[at];
        let (row, column) = ((i - block.range.start) / self.columns, (i - block.range.start) % self.columns);
        let in_row =
            |block: &Block, row: usize| (block.range.start + row * self.columns + column).min(block.range.end - 1);
        let full = |block: &&Block| !block.range.is_empty();
        if up {
            match row.checked_sub(1) {
                Some(row) => in_row(block, row),
                None => self.blocks[..at].iter().rfind(full).map_or(usize::MAX, |b| in_row(b, b.rows() - 1)),
            }
        } else if row + 1 < block.rows() {
            in_row(block, row + 1)
        } else {
            self.blocks[at + 1..].iter().find(full).map_or(usize::MAX, |next| in_row(next, 0))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn groups(ranges: &[Range<usize>]) -> Vec<Group> {
        let group = |range: &Range<usize>| Group { count: range.len(), range: range.clone(), ..Group::default() };
        ranges.iter().map(group).collect()
    }

    #[test]
    fn the_arrows_cross_the_heads_of_the_groups() {
        // The third group is folded.
        let plan = Plan::new(0, 9, &groups(&[0..5, 5..6, 6..6, 6..9]), Rangef::new(0.0, 720.0), true);
        assert_eq!((plan.columns, plan.count()), (3, 9));
        assert_eq!([plan.beside(1, false), plan.beside(4, false), plan.beside(5, false)], [4, 5, 6]);
        assert_eq!([plan.beside(8, true), plan.beside(5, true), plan.beside(4, true)], [5, 3, 1]);
        assert_eq!((plan.beside(0, true), plan.beside(7, false)), (usize::MAX, usize::MAX));
        for i in 1..9 {
            let (one, next) = (plan.place(i - 1), plan.place(i));
            assert!(next.min.x >= one.max.x || next.min.y >= one.max.y, "{one:?} {next:?}");
        }
        let all: usize = plan.blocks.iter().map(|b| b.within(Rect::EVERYTHING).len()).sum();
        assert_eq!(all, 9);
        assert!(plan.blocks[0].within(Rect::from_x_y_ranges(0.0..=1.0, 900.0..=950.0)).is_empty());
    }

    #[test]
    fn cards_are_not_wider_than_they_should_be() {
        for width in [300.0, 480.0, 700.0, 1092.0, 1700.0] {
            let plan = Plan::new(2, 30, &[], Rangef::new(24.0, 24.0 + width), true);
            let card = plan.place(2);
            assert!(card.width() >= 220.0 && (card.width() <= 280.0 || plan.columns == 1), "{width}: {card:?}");
            assert!(plan.place(plan.columns + 1).max.x <= 24.0 + width);
        }
    }
}
