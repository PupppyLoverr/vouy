//! Where new objects go, and how large they are, when an agent does not say.

use core_model::Id;
use core_model::canvas::layout::free_place;
use core_model::canvas::{Draft, Kind, Limits, Node, Rect};

const GAP: f64 = 24.0;
const ASIDE: f64 = 80.0;
const PADDING: f64 = 24.0;
const HEADER: f64 = 44.0;
/// A group with more members than this grows at the bottom without a search.
const SEARCHED_MEMBERS: usize = 60;

fn lines(text: &str, per_line: f64) -> f64 {
    text.lines().map(|l| (l.chars().count() as f64 / per_line.max(1.0)).ceil().max(1.0)).sum()
}

/// A size that shows the text, from a rough width of the letters.
pub fn size_for(kind: &Kind) -> (f64, f64) {
    let (w, h) = kind.default_size();
    match kind {
        Kind::Card { title, text } => {
            (w, (28.0 + lines(title, 24.0) * 22.0 + lines(text, 30.0) * 20.0).clamp(h, 600.0))
        }
        Kind::Sticky { text } => (w, (32.0 + lines(text, 19.0) * 22.0).clamp(h, 600.0)),
        Kind::Shape { text, .. } => (w, (40.0 + lines(text, 14.0) * 20.0).clamp(h, 600.0)),
        Kind::Text { text, size } => {
            let letter = size.points() * 0.55;
            let widest = text.lines().map(|l| l.chars().count()).max().unwrap_or(0) as f64;
            let w = (widest * letter + 8.0).clamp(80.0, 640.0);
            (w, lines(text, w / letter).max(1.0) * size.points() * 1.4)
        }
        _ => (w, h),
    }
}

fn is_free(draft: &Draft<'_>, spot: Rect) -> bool {
    let spot = spot.grow(GAP / 2.0);
    !draft.nodes().any(|n| n.rect().touches(spot))
}

/// The box around everything on the canvas after this draft.
pub fn bounds(draft: &Draft<'_>) -> Option<Rect> {
    draft.nodes().map(Node::rect).reduce(Rect::union)
}

/// Rows of new objects to the right of what is there.
pub struct Block {
    left: f64,
    x: f64,
    y: f64,
    row: f64,
    column: usize,
    columns: usize,
}

impl Block {
    /// `taken` holds everything that is there or will be.
    pub fn beside(taken: Option<Rect>, count: usize) -> Self {
        let near_the_edge = |r: &Rect| r.x1 > Limits::COORDINATE / 2.0 || r.y0.abs() > Limits::COORDINATE / 2.0;
        let (x, y) = taken.filter(|r| !near_the_edge(r)).map_or((0.0, 0.0), |r| (r.x1 + ASIDE, r.y0));
        let columns = (count as f64).sqrt().ceil().max(1.0) as usize;
        Self { left: x, x, y, row: 0.0, column: 0, columns }
    }

    pub fn next(&mut self, draft: &Draft<'_>, w: f64, h: f64) -> Rect {
        if self.column == self.columns {
            (self.x, self.column) = (self.left, 0);
            self.y += self.row + GAP;
            self.row = 0.0;
        }
        let spot = beside(draft, Rect::new(self.x, self.y, self.x + w, self.y + h));
        self.column += 1;
        self.x = spot.x1 + GAP;
        self.row = self.row.max(spot.y1 - self.y);
        spot
    }
}

/// `wanted`, or a free place near it.
fn beside(draft: &Draft<'_>, wanted: Rect) -> Rect {
    if is_free(draft, wanted) {
        return wanted;
    }
    let spot = free_place(draft, wanted, GAP);
    if is_free(draft, spot) {
        return spot;
    }
    let right = bounds(draft).map_or(0.0, |b| b.x1);
    wanted.moved(right + ASIDE - wanted.x0, 0.0)
}

pub fn next_to(draft: &Draft<'_>, node: Rect, w: f64, h: f64) -> Rect {
    beside(draft, Rect::new(node.x1 + GAP, node.y0, node.x1 + GAP + w, node.y0 + h))
}

/// A free place inside a group, and the box the group needs to hold it.
pub fn in_group(draft: &Draft<'_>, group: &Id, w: f64, h: f64) -> Option<(Rect, Rect)> {
    let frame = draft.node(group)?.rect();
    let inner = Rect::new(frame.x0 + PADDING, frame.y0 + HEADER, frame.x1 - PADDING, frame.y1 - PADDING);
    let members: Vec<Rect> = draft.nodes().filter(|n| n.group.as_ref() == Some(group)).map(Node::rect).collect();
    let at = |x: f64, y: f64| Rect::new(x, y, x + w, y + h);
    if members.len() <= SEARCHED_MEMBERS {
        let mut xs: Vec<f64> = members.iter().map(|m| m.x1 + GAP).chain([inner.x0]).collect();
        let mut ys: Vec<f64> = members.iter().map(|m| m.y1 + GAP).chain([inner.y0]).collect();
        xs.sort_by(f64::total_cmp);
        ys.sort_by(f64::total_cmp);
        for spot in ys.iter().flat_map(|y| xs.iter().map(move |x| at(*x, *y))) {
            if inner.contains(spot) && !members.iter().any(|m| m.touches(spot.grow(GAP / 2.0))) {
                return Some((spot, frame));
            }
        }
    }
    let below = members.iter().map(|m| m.y1 + GAP).fold(inner.y0, f64::max);
    let spot = at(inner.x0, below);
    Some((spot, frame.union(spot.grow(PADDING))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::Actor;
    use core_model::canvas::{Board, Info, TextSize};

    fn sticky(x: f64, y: f64) -> Node {
        Node::new(Kind::Sticky { text: "a".into() }, x, y)
    }

    #[test]
    fn a_block_stays_clear_of_everything() {
        let mut board = Board::new(Info::new("Test"));
        let mut draft = board.edit(Actor::Human, "Add");
        draft.put(sticky(0.0, 0.0));
        draft.put(sticky(400.0, 100.0));
        let mut block = Block::beside(bounds(&draft), 7);
        // An object in the way that came after the block was planned.
        draft.put(sticky(700.0, 40.0));
        for _ in 0..7 {
            let spot = block.next(&draft, 176.0, 176.0);
            assert!(is_free(&draft, spot), "{spot:?}");
            draft.put(sticky(spot.x0, spot.y0));
        }
        let all = bounds(&draft).unwrap();
        assert!(all.height() > 400.0 && all.width() < 2400.0, "{all:?}");
    }

    #[test]
    fn content_at_the_edge_of_the_canvas_does_not_push_new_objects_off_it() {
        let mut board = Board::new(Info::new("Test"));
        let mut draft = board.edit(Actor::Human, "Add");
        draft.put(sticky(0.0, 0.0));
        draft.put(sticky(Limits::COORDINATE - 400.0, 0.0));
        let spot = Block::beside(bounds(&draft), 1).next(&draft, 176.0, 176.0);
        assert!(spot.x1.abs() < 5000.0 && is_free(&draft, spot), "{spot:?}");
    }

    #[test]
    fn a_group_fills_up_and_then_grows() {
        let mut board = Board::new(Info::new("Test"));
        let mut draft = board.edit(Actor::Human, "Add");
        let group = draft.put(Node::new(Kind::Group { title: "g".into() }, 100.0, 100.0));
        for _ in 0..6 {
            let (spot, frame) = in_group(&draft, &group, 176.0, 100.0).unwrap();
            assert!(frame.contains(spot));
            let clear = draft.nodes().filter(|n| !n.is_group()).all(|n| !n.rect().touches(spot));
            assert!(clear, "{spot:?}");
            let mut node = sticky(spot.x0, spot.y0).sized(176.0, 100.0);
            node.group = Some(group.clone());
            draft.put(node);
            draft.update(&group, |n| (n.w, n.h) = (frame.width(), frame.height()));
        }
        assert!(draft.node(&group).unwrap().h > 320.0);
        assert_eq!((draft.node(&group).unwrap().x, draft.node(&group).unwrap().w), (100.0, 480.0));
    }

    #[test]
    fn longer_text_gets_more_room() {
        let card = |text: &str| Kind::Card { title: "Plan".into(), text: text.into() };
        assert_eq!(size_for(&card("short")), (240.0, 132.0));
        assert!(size_for(&card(&"word ".repeat(80))).1 > 250.0);
        assert_eq!(size_for(&card(&"word ".repeat(9_000))).1, 600.0);
        let line = Kind::Text { text: "Heading of the page".into(), size: TextSize::Large };
        let (w, h) = size_for(&line);
        assert!(w > 250.0 && h < 45.0, "{w} {h}");
    }
}
