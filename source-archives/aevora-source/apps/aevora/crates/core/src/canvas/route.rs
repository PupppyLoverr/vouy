//! Where the lines of a canvas run. Drawing, export and hit testing all use
//! these, so that a line is always where it looks to be.

use super::model::{Edge, End, Kind, Node, Rect, Route, ShapeKind, Side, TreeDirection};
use crate::Id;

pub type Point = (f64, f64);

const STUB: f64 = 20.0;
const STEPS: usize = 24;

/// A line that is ready to draw. The points of a curve are those of one cubic
/// Bezier curve. The points of any other path are joined by straight lines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Path {
    points: [Point; 6],
    len: u8,
    curved: bool,
}

impl Path {
    pub fn curve(points: [Point; 4]) -> Self {
        Self { curved: true, ..Self::lines(&points) }
    }

    /// Straight lines through two to six points. Points after the sixth are
    /// left out.
    pub fn lines(points: &[Point]) -> Self {
        let last = points.last().copied().unwrap_or_default();
        let mut all = [last; 6];
        for (to, from) in all.iter_mut().zip(points) {
            *to = *from;
        }
        Self { points: all, len: points.len().clamp(2, 6) as u8, curved: false }
    }

    pub fn points(&self) -> &[Point] {
        &self.points[..self.len as usize]
    }

    pub fn is_curved(&self) -> bool {
        self.curved
    }

    pub fn start(&self) -> Point {
        self.points[0]
    }

    pub fn end(&self) -> Point {
        self.points[self.len as usize - 1]
    }

    /// The path as a row of points close enough together to draw as lines.
    pub fn flat(&self) -> impl Iterator<Item = Point> + '_ {
        let count = if self.curved { STEPS + 1 } else { self.len as usize };
        (0..count).map(|i| if self.curved { self.bezier(i as f64 / STEPS as f64) } else { self.points[i] })
    }

    fn bezier(&self, t: f64) -> Point {
        let s = 1.0 - t;
        let weights = [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t];
        let sum = |axis: fn(Point) -> f64| weights.iter().zip(self.points).map(|(w, p)| w * axis(p)).sum();
        (sum(|p| p.0), sum(|p| p.1))
    }

    /// How far a point is from the line.
    pub fn distance(&self, x: f64, y: f64) -> f64 {
        let mut last = self.start();
        let mut best = f64::INFINITY;
        for next in self.flat().skip(1) {
            best = best.min(to_segment((x, y), last, next));
            last = next;
        }
        best
    }

    /// The smallest box around the line.
    pub fn bounds(&self) -> Rect {
        let mut out = Rect::between(self.start(), self.end());
        let mut add = |p: Point| out = out.union(Rect::between(p, p));
        if self.curved {
            let [a, b, c, d, ..] = self.points;
            for t in turns(a.0, b.0, c.0, d.0).into_iter().chain(turns(a.1, b.1, c.1, d.1)).flatten() {
                add(self.bezier(t));
            }
        } else {
            self.points().iter().for_each(|p| add(*p));
        }
        out
    }

    /// The point halfway along the line, where its label goes.
    pub fn midpoint(&self) -> Point {
        if self.curved {
            return self.bezier(0.5);
        }
        let pairs = || self.points().windows(2).map(|w| (w[0], w[1]));
        let mut left = pairs().map(|(a, b)| length(a, b)).sum::<f64>() / 2.0;
        for (a, b) in pairs() {
            let step = length(a, b);
            if step >= left && step > 0.0 {
                return mix(a, b, left / step);
            }
            left -= step;
        }
        self.start()
    }

    /// The direction in which the line arrives at its end, with length 1.
    pub fn end_direction(&self) -> Point {
        let end = self.end();
        let before = self.points().iter().rev().find(|p| length(**p, end) > 1e-6);
        before.map_or((1.0, 0.0), |p| unit(*p, end))
    }

    /// The direction in which the reversed line arrives at the start.
    pub fn start_direction(&self) -> Point {
        let start = self.start();
        let after = self.points().iter().find(|p| length(**p, start) > 1e-6);
        after.map_or((-1.0, 0.0), |p| unit(*p, start))
    }
}

/// The three points of an arrow head: one barb, the tip, the other barb.
pub fn arrow_head(tip: Point, direction: Point, size: f64) -> [Point; 3] {
    let (dx, dy) = (direction.0 * size, direction.1 * size);
    let barb = |side: f64| (tip.0 - dx * 0.866 - dy * 0.5 * side, tip.1 - dy * 0.866 + dx * 0.5 * side);
    [barb(1.0), tip, barb(-1.0)]
}

/// The line around an object that connectors stop at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outline {
    /// A box with corners of this radius.
    Box(f64),
    Ellipse,
    Diamond,
    /// Flat above and below, with a point on the left and the right.
    Hexagon,
}

impl Outline {
    pub fn of(node: &Node) -> Self {
        match &node.kind {
            Kind::Shape { shape: ShapeKind::Ellipse, .. } => Outline::Ellipse,
            Kind::Shape { shape: ShapeKind::Diamond, .. } => Outline::Diamond,
            Kind::Shape { shape: ShapeKind::Hexagon, .. } => Outline::Hexagon,
            _ => Outline::Box(corner(node)),
        }
    }
}

/// The corner radius of an object that is a box.
pub fn corner(node: &Node) -> f64 {
    let wanted: f64 = match &node.kind {
        Kind::Card { .. } | Kind::Link { .. } | Kind::Item { .. } | Kind::Image { .. } => 8.0,
        Kind::Shape { shape: ShapeKind::Rounded, .. } => 16.0,
        Kind::Topic { .. } | Kind::Group { .. } => 10.0,
        Kind::Sticky { .. } => 4.0,
        Kind::Text { .. } | Kind::Shape { .. } | Kind::Ink { .. } => 0.0,
    };
    wanted.min(node.w.min(node.h) / 2.0)
}

/// How far the slanted sides of a hexagon reach in.
pub fn hexagon_inset(w: f64, h: f64) -> f64 {
    (w / 4.0).min(h / 2.0)
}

/// How wide a block of text of the height `tall` can be in the middle of a
/// shape.
pub fn room(shape: ShapeKind, w: f64, h: f64, tall: f64) -> f64 {
    let part = (tall / h).clamp(0.0, 1.0);
    match shape {
        ShapeKind::Rectangle | ShapeKind::Rounded => w,
        ShapeKind::Ellipse => w * (1.0 - part * part).sqrt(),
        ShapeKind::Diamond => w * (1.0 - part),
        ShapeKind::Hexagon => w - 2.0 * hexagon_inset(w, h) * part,
    }
}

/// One end of a connector: what it touches and on which side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Port {
    pub rect: Rect,
    pub side: Side,
    pub outline: Outline,
}

impl Port {
    /// An end that is held by nothing, such as the pointer.
    pub fn free(x: f64, y: f64) -> Self {
        Self { rect: Rect::new(x, y, x, y), side: Side::Auto, outline: Outline::Box(0.0) }
    }

    pub fn on(node: &Node, side: Side) -> Self {
        Self { rect: node.rect(), side, outline: Outline::of(node) }
    }

    /// The middle of one side, which every outline touches.
    pub fn anchor(&self, side: Side) -> Point {
        let (cx, cy) = self.rect.center();
        match side {
            Side::Top => (cx, self.rect.y0),
            Side::Right => (self.rect.x1, cy),
            Side::Bottom => (cx, self.rect.y1),
            Side::Left => (self.rect.x0, cy),
            Side::Auto => (cx, cy),
        }
    }

    /// Where a line from the centre towards a point leaves the outline.
    pub fn border(&self, towards: Point) -> Point {
        let (cx, cy) = self.rect.center();
        let (dx, dy) = (towards.0 - cx, towards.1 - cy);
        let (w, h) = (self.rect.width() / 2.0, self.rect.height() / 2.0);
        if w <= 0.0 || h <= 0.0 || (dx == 0.0 && dy == 0.0) {
            return (cx, cy);
        }
        let scale = match self.outline {
            Outline::Box(radius) => box_scale(dx, dy, w, h, radius),
            Outline::Ellipse => 1.0 / (dx / w).hypot(dy / h),
            Outline::Diamond => 1.0 / (dx.abs() / w + dy.abs() / h),
            Outline::Hexagon => {
                let inset = hexagon_inset(w * 2.0, h * 2.0);
                (h / dy.abs()).min(w / (dx.abs() + inset * dy.abs() / h))
            }
        };
        (cx + dx * scale, cy + dy * scale)
    }
}

fn box_scale(dx: f64, dy: f64, w: f64, h: f64, radius: f64) -> f64 {
    let flat = (w / dx.abs()).min(h / dy.abs());
    let radius = radius.min(w).min(h);
    let (kx, ky) = (w - radius, h - radius);
    if dx.abs() * flat <= kx || dy.abs() * flat <= ky {
        return flat;
    }
    // The line leaves through a corner: meet the circle around (kx, ky).
    let (x, y) = (dx.abs(), dy.abs());
    let (a, b, c) = (x * x + y * y, x * kx + y * ky, kx * kx + ky * ky - radius * radius);
    (b + (b * b - a * c).max(0.0).sqrt()) / a
}

/// The sides that face each other best. A connector prefers to run sideways
/// when there is enough room between the boxes for that.
pub fn facing_sides(from: Rect, to: Rect) -> (Side, Side) {
    let (a, b) = (from.center(), to.center());
    let across = (to.x0 - from.x1).max(from.x0 - to.x1);
    let down = (to.y0 - from.y1).max(from.y0 - to.y1);
    if across >= down || across >= STUB * 2.0 {
        if b.0 >= a.0 { (Side::Right, Side::Left) } else { (Side::Left, Side::Right) }
    } else if b.1 >= a.1 {
        (Side::Bottom, Side::Top)
    } else {
        (Side::Top, Side::Bottom)
    }
}

/// The line between two ends.
pub fn between(from: &Port, to: &Port, route: Route) -> Path {
    let auto = facing_sides(from.rect, to.rect);
    let pick = |side: Side, auto: Side| if side == Side::Auto { auto } else { side };
    let (one, two) = (pick(from.side, auto.0), pick(to.side, auto.1));
    match route {
        Route::Straight => {
            let (a, b) = (from.anchor(from.side), to.anchor(to.side));
            let start = if from.side == Side::Auto { from.border(b) } else { a };
            let end = if to.side == Side::Auto { to.border(a) } else { b };
            Path::lines(&[start, end])
        }
        Route::Curve => curve(from.anchor(one), one, to.anchor(two), two),
        Route::Elbow => elbow(from.anchor(one), one, to.anchor(two), two),
    }
}

/// The line of a connector, or `None` when an object it needs is not there.
pub fn connector<'a>(edge: &Edge, find: impl Fn(&Id) -> Option<&'a Node>) -> Option<Path> {
    let port = |end: &End| match end {
        End::Node { node, side } => find(node).map(|n| Port::on(n, *side)),
        End::Point { x, y } => Some(Port::free(*x, *y)),
    };
    Some(between(&port(&edge.from)?, &port(&edge.to)?, edge.route))
}

/// The line from a topic to one below it.
pub fn branch(parent: Rect, child: Rect, direction: TreeDirection) -> Path {
    let (a, b) = (parent.center(), child.center());
    let (one, two) = match direction {
        TreeDirection::Down if b.1 >= a.1 => (Side::Bottom, Side::Top),
        TreeDirection::Down => (Side::Top, Side::Bottom),
        _ if b.0 >= a.0 => (Side::Right, Side::Left),
        _ => (Side::Left, Side::Right),
    };
    let port = |rect| Port { rect, side: Side::Auto, outline: Outline::Box(0.0) };
    curve(port(parent).anchor(one), one, port(child).anchor(two), two)
}

fn outward(side: Side) -> Point {
    match side {
        Side::Top => (0.0, -1.0),
        Side::Right | Side::Auto => (1.0, 0.0),
        Side::Bottom => (0.0, 1.0),
        Side::Left => (-1.0, 0.0),
    }
}

fn curve(a: Point, from: Side, b: Point, to: Side) -> Path {
    let reach = |start: Point, side: Side, end: Point| {
        let out = outward(side);
        let ahead = (end.0 - start.0) * out.0 + (end.1 - start.1) * out.1;
        let pull = (ahead / 2.0).max((length(start, end) / 4.0).min(240.0));
        (start.0 + out.0 * pull, start.1 + out.1 * pull)
    };
    Path::curve([a, reach(a, from, b), reach(b, to, a), b])
}

fn elbow(a: Point, from: Side, b: Point, to: Side) -> Path {
    let sideways = |side: Side| matches!(side, Side::Left | Side::Right | Side::Auto);
    let turn = |p: Point| (p.1, p.0);
    match (sideways(from), sideways(to)) {
        (true, true) => tidy_lines(&parallel(a, outward(from).0, b, outward(to).0)),
        (false, false) => {
            let mut path = parallel(turn(a), outward(from).1, turn(b), outward(to).1);
            path.iter_mut().for_each(|p| *p = turn(*p));
            tidy_lines(&path)
        }
        (true, false) => tidy_lines(&corner_lines(a, outward(from).0, b, outward(to).1)),
        (false, true) => {
            let mut path = corner_lines(b, outward(to).0, a, outward(from).1);
            path.reverse();
            tidy_lines(&path)
        }
    }
}

/// Both ends leave sideways, `out` and `back` say in which direction.
fn parallel(a: Point, out: f64, b: Point, back: f64) -> Vec<Point> {
    if out == back {
        let x = if out > 0.0 { a.0.max(b.0) } else { a.0.min(b.0) } + STUB * out;
        return vec![a, (x, a.1), (x, b.1), b];
    }
    if (b.0 - a.0) * out >= 0.0 {
        let x = (a.0 + b.0) / 2.0;
        return vec![a, (x, a.1), (x, b.1), b];
    }
    let (one, two, y) = (a.0 + STUB * out, b.0 + STUB * back, (a.1 + b.1) / 2.0);
    vec![a, (one, a.1), (one, y), (two, y), (two, b.1), b]
}

/// `a` leaves sideways and `b` up or down.
fn corner_lines(a: Point, out: f64, b: Point, back: f64) -> Vec<Point> {
    if (b.0 - a.0) * out >= 0.0 && (a.1 - b.1) * back >= 0.0 {
        return vec![a, (b.0, a.1), b];
    }
    let (x, y) = (a.0 + STUB * out, b.1 + STUB * back);
    vec![a, (x, a.1), (x, y), (b.0, y), b]
}

/// Leaves out points that repeat or that lie on the way to the next one.
fn tidy_lines(points: &[Point]) -> Path {
    let mut kept: Vec<Point> = Vec::with_capacity(points.len());
    for point in points {
        if kept.last().is_some_and(|last| length(*last, *point) < 1e-9) {
            continue;
        }
        if let [.., a, b] = kept[..]
            && ((a.0 == b.0 && b.0 == point.0 && (b.1 - a.1) * (point.1 - b.1) > 0.0)
                || (a.1 == b.1 && b.1 == point.1 && (b.0 - a.0) * (point.0 - b.0) > 0.0))
        {
            kept.pop();
        }
        kept.push(*point);
    }
    Path::lines(&kept)
}

fn length(a: Point, b: Point) -> f64 {
    (b.0 - a.0).hypot(b.1 - a.1)
}

fn unit(from: Point, to: Point) -> Point {
    let size = length(from, to);
    if size > 0.0 { ((to.0 - from.0) / size, (to.1 - from.1) / size) } else { (1.0, 0.0) }
}

fn mix(a: Point, b: Point, t: f64) -> Point {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

/// The distance from `p` to the straight line between `a` and `b`.
pub fn to_segment(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let size = dx * dx + dy * dy;
    let t = if size > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / size).clamp(0.0, 1.0) } else { 0.0 };
    length(p, mix(a, b, t))
}

/// Where one coordinate of a cubic curve turns around.
fn turns(a: f64, b: f64, c: f64, d: f64) -> [Option<f64>; 2] {
    let (qa, qb, qc) = (d - 3.0 * c + 3.0 * b - a, 2.0 * (c - 2.0 * b + a), b - a);
    let inside = |t: f64| (t > 0.0 && t < 1.0).then_some(t);
    if qa.abs() < 1e-9 {
        return [if qb.abs() < 1e-9 { None } else { inside(-qc / qb) }, None];
    }
    let root = qb * qb - 4.0 * qa * qc;
    if root < 0.0 {
        return [None, None];
    }
    [inside((-qb + root.sqrt()) / (2.0 * qa)), inside((-qb - root.sqrt()) / (2.0 * qa))]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn port(x: f64, y: f64, w: f64, h: f64, outline: Outline) -> Port {
        Port { rect: Rect::new(x, y, x + w, y + h), side: Side::Auto, outline }
    }

    fn near(a: Point, b: Point) {
        assert!(length(a, b) < 1e-6, "{a:?} is not {b:?}");
    }

    #[test]
    fn text_in_the_middle_of_a_shape_touches_its_border_with_the_corners() {
        for (shape, outline) in [
            (ShapeKind::Ellipse, Outline::Ellipse),
            (ShapeKind::Diamond, Outline::Diamond),
            (ShapeKind::Hexagon, Outline::Hexagon),
            (ShapeKind::Rectangle, Outline::Box(0.0)),
        ] {
            let port = port(-80.0, -50.0, 160.0, 100.0, outline);
            for tall in [10.0, 40.0, 90.0] {
                let corner = (room(shape, 160.0, 100.0, tall) / 2.0, tall / 2.0);
                near(port.border((corner.0 * 100.0, corner.1 * 100.0)), corner);
            }
            assert!(room(shape, 160.0, 100.0, 500.0) >= 0.0);
        }
    }

    #[test]
    fn a_line_stops_at_the_border_of_every_outline() {
        let on_edge = |outline: Outline, (x, y): Point| match outline {
            Outline::Box(r) => {
                let (dx, dy) = ((x.abs() - (80.0 - r)).max(0.0), (y.abs() - (50.0 - r)).max(0.0));
                if dx > 0.0 && dy > 0.0 { dx.hypot(dy) - r } else { (x.abs() - 80.0).max(y.abs() - 50.0) }
            }
            Outline::Ellipse => (x / 80.0).hypot(y / 50.0) - 1.0,
            Outline::Diamond => x.abs() / 80.0 + y.abs() / 50.0 - 1.0,
            Outline::Hexagon => {
                let inset = hexagon_inset(160.0, 100.0);
                (y.abs() - 50.0).max(x.abs() + inset * y.abs() / 50.0 - 80.0)
            }
        };
        for outline in [
            Outline::Box(0.0),
            Outline::Box(16.0),
            Outline::Box(50.0),
            Outline::Ellipse,
            Outline::Diamond,
            Outline::Hexagon,
        ] {
            let port = port(-80.0, -50.0, 160.0, 100.0, outline);
            for step in 0..72 {
                let angle = f64::from(step) * 5.0_f64.to_radians();
                let hit = port.border((angle.cos() * 900.0, angle.sin() * 900.0));
                assert!(on_edge(outline, hit).abs() < 1e-6, "{outline:?} at {step}: {hit:?}");
                assert!(hit.0 * angle.cos() + hit.1 * angle.sin() > 0.0, "it leaves on the right side");
            }
            for side in [Side::Top, Side::Right, Side::Bottom, Side::Left] {
                assert!(on_edge(outline, port.anchor(side)).abs() < 1e-6, "{outline:?} {side:?}");
            }
        }
    }

    #[test]
    fn connectors_pick_the_sides_that_face_each_other() {
        let a = Rect::new(0.0, 0.0, 100.0, 60.0);
        for (dx, dy, sides) in [
            (200.0, 0.0, (Side::Right, Side::Left)),
            (-200.0, 10.0, (Side::Left, Side::Right)),
            (0.0, 150.0, (Side::Bottom, Side::Top)),
            (20.0, -150.0, (Side::Top, Side::Bottom)),
            (180.0, 400.0, (Side::Right, Side::Left)),
        ] {
            assert_eq!(facing_sides(a, a.moved(dx, dy)), sides, "{dx} {dy}");
        }
    }

    #[test]
    fn a_curve_leaves_and_arrives_at_a_right_angle() {
        let (a, b) =
            (port(0.0, 0.0, 100.0, 60.0, Outline::Box(0.0)), port(300.0, 200.0, 100.0, 60.0, Outline::Ellipse));
        let path = between(&a, &b, Route::Curve);
        assert!(path.is_curved());
        near(path.start(), (100.0, 30.0));
        near(path.end(), (300.0, 230.0));
        near(path.end_direction(), (1.0, 0.0));
        near(path.start_direction(), (-1.0, 0.0));
        near(path.midpoint(), (200.0, 130.0));
        assert_eq!(path.bounds(), Rect::new(100.0, 30.0, 300.0, 230.0));
    }

    #[test]
    fn a_curve_that_swings_out_has_bounds_that_hold_all_of_it() {
        let mut a = port(0.0, 0.0, 100.0, 60.0, Outline::Box(0.0));
        let mut b = port(-300.0, 90.0, 100.0, 60.0, Outline::Box(0.0));
        (a.side, b.side) = (Side::Right, Side::Top);
        let path = between(&a, &b, Route::Curve);
        let bounds = path.bounds();
        assert!(bounds.x1 > 110.0 && bounds.y0 < 30.0);
        assert!(path.flat().all(|(x, y)| bounds.grow(1e-9).has_point(x, y)));
        let hull = path.flat().map(|p| Rect::between(p, p)).reduce(Rect::union).unwrap();
        assert!(hull.grow(1.0).contains(bounds), "{hull:?} {bounds:?}");
    }

    #[test]
    fn elbows_only_turn_at_right_angles() {
        let sides = [Side::Auto, Side::Top, Side::Right, Side::Bottom, Side::Left];
        for from in sides {
            for to in sides {
                for (x, y) in
                    [(300.0, 200.0), (-300.0, 200.0), (300.0, -200.0), (-250.0, 0.0), (20.0, 90.0), (0.0, 0.0)]
                {
                    let mut a = port(0.0, 0.0, 100.0, 60.0, Outline::Box(0.0));
                    let mut b = port(x, y, 100.0, 60.0, Outline::Box(0.0));
                    (a.side, b.side) = (from, to);
                    let path = between(&a, &b, Route::Elbow);
                    let points = path.points();
                    assert!(points.windows(2).all(|w| w[0].0 == w[1].0 || w[0].1 == w[1].1), "{points:?}");
                    if from != Side::Auto && points.len() > 2 {
                        let out = unit(points[0], points[1]);
                        near(out, outward(from));
                    }
                    if to != Side::Auto && points.len() > 2 {
                        let (dx, dy) = path.end_direction();
                        near((-dx, -dy), outward(to));
                    }
                }
            }
        }
    }

    #[test]
    fn boxes_in_line_get_a_plain_line_and_the_middle_is_by_length() {
        let (a, b) = (port(0.0, 0.0, 100.0, 60.0, Outline::Box(0.0)), port(300.0, 0.0, 100.0, 60.0, Outline::Box(0.0)));
        assert_eq!(between(&a, &b, Route::Elbow).points(), [(100.0, 30.0), (300.0, 30.0)]);
        assert_eq!(between(&a, &b, Route::Straight).points(), [(100.0, 30.0), (300.0, 30.0)]);
        let path = Path::lines(&[(0.0, 0.0), (10.0, 0.0), (10.0, 90.0)]);
        near(path.midpoint(), (10.0, 40.0));
        near(Path::lines(&[(5.0, 5.0), (5.0, 5.0)]).midpoint(), (5.0, 5.0));
    }

    #[test]
    fn distance_is_measured_to_the_line_and_not_to_its_box() {
        let path = Path::lines(&[(0.0, 0.0), (100.0, 0.0), (100.0, 100.0)]);
        assert_eq!(path.distance(50.0, 7.0), 7.0);
        assert_eq!(path.distance(50.0, 50.0), 50.0);
        assert_eq!(path.distance(100.0, 130.0), 30.0);
        let curve = Path::curve([(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (200.0, 100.0)]);
        assert!(curve.distance(100.0, 50.0) < 0.1);
        assert!(curve.distance(0.0, 100.0) > 60.0);
    }

    #[test]
    fn overlapping_and_equal_boxes_give_finite_lines() {
        let a = port(0.0, 0.0, 100.0, 60.0, Outline::Hexagon);
        for route in [Route::Curve, Route::Straight, Route::Elbow] {
            for b in [a, port(10.0, 5.0, 40.0, 20.0, Outline::Diamond), Port::free(50.0, 30.0)] {
                let path = between(&a, &b, route);
                assert!(path.flat().all(|(x, y)| x.is_finite() && y.is_finite()), "{route:?}");
                let (x, y) = path.end_direction();
                assert!((x.hypot(y) - 1.0).abs() < 1e-9);
                assert!(path.distance(500.0, 500.0).is_finite());
            }
        }
    }

    #[test]
    fn a_connector_follows_its_objects_and_needs_both() {
        let a = Node::new(Kind::Sticky { text: String::new() }, 0.0, 0.0).sized(100.0, 100.0);
        let b = Node::new(Kind::Sticky { text: String::new() }, 300.0, 0.0).sized(100.0, 100.0);
        let edge = Edge::new(End::on(a.id.clone()), End::on(b.id.clone()));
        let path = connector(&edge, |id| [&a, &b].into_iter().find(|n| n.id == *id)).unwrap();
        near(path.end(), (300.0, 50.0));
        assert!(connector(&edge, |id| (*id == a.id).then_some(&a)).is_none());
        let loose = Edge::new(End::on(a.id.clone()), End::Point { x: 50.0, y: 400.0 });
        near(connector(&loose, |_| Some(&a)).unwrap().end(), (50.0, 400.0));
    }

    #[test]
    fn branches_run_towards_the_child() {
        let parent = Rect::new(0.0, 0.0, 100.0, 40.0);
        let left = branch(parent, parent.moved(-200.0, 60.0), TreeDirection::Both);
        assert_eq!((left.start(), left.end()), ((0.0, 20.0), (-100.0, 80.0)));
        let down = branch(parent, parent.moved(-200.0, 100.0), TreeDirection::Down);
        assert_eq!((down.start(), down.end()), ((50.0, 40.0), (-150.0, 100.0)));
    }
}
