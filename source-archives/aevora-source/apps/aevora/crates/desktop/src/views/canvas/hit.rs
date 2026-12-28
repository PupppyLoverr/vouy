use super::camera::Lens;
use super::index::Index;
use super::scene::{CHIP, CHIP_UP, Overlay, check_spot, fold_spot, in_view};
use super::words::Words;
use core_model::Id;
use core_model::canvas::{Board, Kind, Node, ShapeKind, Side, TreeDirection, route};
use eframe::egui::{Pos2, vec2};
use geometry::Rect;

/// How close a click has to be to a line, in points.
const NEAR: f32 = 6.0;
/// How far the dots for new connectors are from the object, in points.
pub const DOT_GAP: f32 = 15.0;

/// What is under the pointer.
#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    Node(Id),
    /// The empty inside of a group.
    Inside(Id),
    Edge(Id),
    /// The button that folds or unfolds a branch.
    Fold(Id),
    /// The checkbox of a task.
    Check(Id),
}

impl Hit {
    pub fn node(&self) -> Option<&Id> {
        match self {
            Hit::Node(id) | Hit::Inside(id) | Hit::Fold(id) | Hit::Check(id) => Some(id),
            Hit::Edge(_) => None,
        }
    }
}

/// Everything that is needed to say what is under a point.
pub struct Ground<'a> {
    pub board: &'a Board,
    pub index: &'a Index,
    pub overlay: &'a Overlay,
    pub lens: &'a Lens,
    pub words: &'a Words,
}

impl Ground<'_> {
    pub fn at(&self, pos: Pos2) -> Option<Hit> {
        let (x, y) = self.lens.world(pos);
        let slack = f64::from(NEAR) / self.lens.zoom;
        // The fold button is outside the box of its topic.
        let around = Rect::new(x, y, x, y).grow(slack.max(26.0));
        let near = in_view(self.board, self.index, self.overlay, around);
        let close = |(sx, sy): (f64, f64), radius: f64| (sx - x).hypot(sy - y) <= radius;
        for node in near.iter().rev().filter(|n| !n.is_group()) {
            if self.has_fold(node)
                && close(
                    fold_spot(node, self.index.direction(&node.id), self.index.level(&node.id)),
                    13.0_f64.max(slack),
                )
            {
                return Some(Hit::Fold(node.id.clone()));
            }
            if !is_inside(node, x, y, slack) {
                continue;
            }
            let is_task = matches!(&node.kind, Kind::Item { target, .. } if target.kind == core_model::RefKind::Task);
            if is_task && self.lens.zoom > 0.35 && close(check_spot(node), 12.0) {
                return Some(Hit::Check(node.id.clone()));
            }
            return Some(Hit::Node(node.id.clone()));
        }
        if let Some(edge) = self.edge_at(x, y, slack) {
            return Some(Hit::Edge(edge));
        }
        let groups = self.index.groups.iter().rev().filter_map(|id| self.overlay.node(self.board, id));
        let group = groups.into_iter().find(|n| n.rect().grow(slack * 0.7).has_point(x, y) || self.on_name(n, x, y))?;
        let rect = group.rect();
        let on_name = self.on_name(group, x, y);
        let on_line = !rect.grow(-slack).has_point(x, y);
        Some(if on_name || on_line { Hit::Node(group.id.clone()) } else { Hit::Inside(group.id.clone()) })
    }

    /// Whether this is on the chip with the name of a frame.
    fn on_name(&self, frame: &Node, x: f64, y: f64) -> bool {
        let over = frame.y - y;
        if !is_frame(frame) || !(CHIP_UP..=CHIP_UP + CHIP).contains(&over) || x < frame.x {
            return false;
        }
        self.words.known(&frame.id).is_some_and(|slot| x <= frame.x + slot.width + 2.0 * slot.x)
    }

    fn has_fold(&self, node: &Node) -> bool {
        node.is_topic() && self.lens.zoom > 0.2 && self.index.children.get(&node.id).is_some_and(|c| !c.is_empty())
    }

    pub fn edge_at(&self, x: f64, y: f64, slack: f64) -> Option<Id> {
        let area = Rect::new(x, y, x, y).grow(slack);
        let found = self.index.wires_in(area).filter_map(|wire| {
            let edge = self.board.edge(&wire.edge)?;
            let (mx, my) = wire.path.midpoint();
            let half = (edge.label.chars().count() as f64 * 4.0).min(90.0);
            let on_label = !edge.label.is_empty() && (x - mx).abs() <= half && (y - my).abs() <= 11.0;
            let away = if on_label { 0.0 } else { wire.path.distance(x, y) };
            (away <= slack).then_some((away, wire.edge.clone()))
        });
        found.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, id)| id)
    }

    /// The uppermost object that a connector could end at.
    pub fn target_at(&self, pos: Pos2, not: Option<&Id>) -> Option<Id> {
        let (x, y) = self.lens.world(pos);
        let slack = 10.0 / self.lens.zoom;
        let near = in_view(self.board, self.index, self.overlay, Rect::new(x, y, x, y).grow(slack));
        let fits = |n: &&&Node| !n.is_group() && Some(&n.id) != not && !matches!(n.kind, Kind::Ink { .. });
        let node = near.iter().rev().filter(fits).find(|n| n.rect().grow(slack).has_point(x, y));
        if let Some(node) = node {
            return Some(node.id.clone());
        }
        let groups = self.index.groups.iter().rev().filter_map(|id| self.board.node(id));
        let edge = 14.0 / self.lens.zoom;
        let on_line = |n: &&Node| n.rect().has_point(x, y) && !n.rect().grow(-edge).has_point(x, y);
        groups.into_iter().filter(|n| Some(&n.id) != not).find(on_line).map(|n| n.id.clone())
    }
}

/// A group with a name is a frame: what is in it can be chosen directly.
pub fn is_frame(node: &Node) -> bool {
    matches!(&node.kind, Kind::Group { title } if !title.trim().is_empty())
}

fn is_inside(node: &Node, x: f64, y: f64, slack: f64) -> bool {
    let rect = node.rect();
    if !rect.grow(slack).has_point(x, y) {
        return false;
    }
    let (cx, cy) = rect.center();
    let (across, down) = ((x - cx).abs() / (node.w / 2.0).max(1.0), (y - cy).abs() / (node.h / 2.0).max(1.0));
    match &node.kind {
        Kind::Shape { shape: ShapeKind::Ellipse, .. } => across.hypot(down) <= 1.0 + slack / node.w.min(node.h),
        Kind::Shape { shape: ShapeKind::Diamond, .. } => across + down <= 1.0 + 2.0 * slack / node.w.min(node.h),
        Kind::Ink { points, width } => {
            let at = |p: &[f32; 2]| (node.x + f64::from(p[0]) * node.w, node.y + f64::from(p[1]) * node.h);
            let reach = slack + f64::from(*width) / 2.0;
            match points.as_slice() {
                [only] => (at(only).0 - x).hypot(at(only).1 - y) <= reach,
                many => many.windows(2).any(|p| route::to_segment((x, y), at(&p[0]), at(&p[1])) <= reach),
            }
        }
        _ => rect.has_point(x, y),
    }
}

/// What a click on `id` chooses: the outermost group around it that has no
/// name and was not entered, or the object itself.
pub fn owner(board: &Board, id: &Id, entered: Option<&Id>) -> Id {
    let up = |n: &&Node| n.group.as_ref().and_then(|g| board.node(g));
    let path = std::iter::successors(board.node(id), |n| up(n)).take(64);
    let below = path.take_while(|n| Some(&n.id) != entered);
    let group = below.skip(1).filter(|n| !is_frame(n)).last();
    group.map_or_else(|| id.clone(), |n| n.id.clone())
}

/// The dots that a person can use. The button that folds a branch has its own place.
pub fn free_dots(lens: &Lens, node: &Node, fold: Option<(TreeDirection, usize)>) -> Vec<(Side, Pos2)> {
    let taken = fold.map(|(direction, level)| fold_spot(node, direction, level)).map(|(x, y)| lens.at(x, y));
    dots(lens, node).into_iter().filter(|(_, at)| taken.is_none_or(|t| t.distance(*at) > 24.0)).collect()
}

/// The four sides of an object, where new connectors start.
fn dots(lens: &Lens, node: &Node) -> [(Side, Pos2); 4] {
    let rect = lens.rect(node.rect());
    let c = rect.center();
    [
        (Side::Top, Pos2::new(c.x, rect.min.y) + vec2(0.0, -DOT_GAP)),
        (Side::Right, Pos2::new(rect.max.x, c.y) + vec2(DOT_GAP, 0.0)),
        (Side::Bottom, Pos2::new(c.x, rect.max.y) + vec2(0.0, DOT_GAP)),
        (Side::Left, Pos2::new(rect.min.x, c.y) + vec2(-DOT_GAP, 0.0)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::Actor;
    use core_model::canvas::{Edge, End, Info, layout};
    use eframe::egui::{self, pos2};

    fn card(x: f64) -> Node {
        Node::new(Kind::Card { title: "A".into(), text: String::new() }, x, 0.0).sized(100.0, 100.0)
    }

    #[test]
    fn a_click_finds_the_uppermost_thing_and_then_lines_and_groups() {
        let mut board = Board::new(Info::new(""));
        let mut d = board.edit(Actor::Human, "Fill");
        let (a, b, c) = (d.put(card(0.0)), d.put(card(50.0)), d.put(card(500.0)));
        let line = d.put_edge(Edge::new(End::on(b.clone()), End::on(c.clone())));
        let group = layout::group(&mut d, &[a.clone(), b.clone()], "Area").unwrap();
        d.commit().unwrap();
        let mut index = Index::default();
        index.refresh(&board);
        let overlay = Overlay::default();
        let area = egui::Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0));
        let lens = Lens::new(super::super::camera::Camera::default(), area, 1.0);
        let ground = Ground { board: &board, index: &index, overlay: &overlay, lens: &lens, words: &Words::default() };
        let at = |x: f64, y: f64| ground.at(lens.at(x, y));
        assert_eq!(at(75.0, 50.0), Some(Hit::Node(b.clone())));
        assert_eq!(at(20.0, 50.0), Some(Hit::Node(a.clone())));
        assert_eq!(at(350.0, 50.0), Some(Hit::Edge(line)));
        assert_eq!(at(-12.0, 60.0), Some(Hit::Inside(group.clone())));
        let frame = board.node(&group).unwrap();
        assert_eq!(at(frame.x + 200.0, frame.y - 19.0), None, "the line of the name is not the frame");
        assert_eq!(at(350.0, 400.0), None);
        assert_eq!(ground.target_at(pos2(0.0, 0.0), None), None);
        assert_eq!(ground.target_at(lens.at(505.0, 50.0), Some(&c)), None);
    }

    #[test]
    fn a_group_without_a_name_is_chosen_as_a_whole_until_it_is_entered() {
        let mut board = Board::new(Info::new(""));
        let mut d = board.edit(Actor::Human, "Fill");
        let (a, b) = (d.put(card(0.0)), d.put(card(200.0)));
        let inner = layout::group(&mut d, &[a.clone(), b], "").unwrap();
        let far = d.put(card(900.0));
        let outer = layout::group(&mut d, &[inner.clone(), far.clone()], "").unwrap();
        d.commit().unwrap();
        assert_eq!(owner(&board, &a, None), outer);
        assert_eq!(owner(&board, &a, Some(&outer)), inner);
        assert_eq!(owner(&board, &a, Some(&inner)), a);
        let mut d = board.edit(Actor::Human, "Name");
        d.update(&outer, |n| n.kind = Kind::Group { title: "Frame".into() });
        d.commit().unwrap();
        assert_eq!(owner(&board, &far, None), far);
        assert_eq!(owner(&board, &a, None), inner);
    }
}
