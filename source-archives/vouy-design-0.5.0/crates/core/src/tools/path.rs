//! SVG path data as a vector layer.

use vds_doc::{Color, Node, NodeId, NodeKind, Paint, StrokeAlign, Vec2, VectorNetwork, vector::paths_bounds};

use super::ToolError;

/// A layer for the path `d`, placed where the path draws. Closed paths are filled, open ones get a stroke.
pub fn layer(d: &str) -> Result<Node, ToolError> {
    check(d)?;
    let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1\" height=\"1\"><path fill=\"none\" stroke=\"#000\" d=\"{d}\"/></svg>");
    let mut next = 0;
    let mut alloc = || {
        next += 1;
        NodeId(next)
    };
    let nothing = || ToolError("\"d\" draws nothing. It needs a line or a curve, not only a point.".into());
    let read = vds_svg::svg_to_nodes(&svg, "Path", &mut alloc).map_err(|_| nothing())?;
    let drawn = read.nodes.into_iter().find(|n| matches!(n.kind, NodeKind::Vector { .. })).ok_or_else(nothing)?;
    let NodeKind::Vector { paths, .. } = drawn.kind else { return Err(nothing()) };
    let area = paths_bounds(&paths);
    let mut network = VectorNetwork::from_paths(&paths);
    network.translate(Vec2::new(-area.x, -area.y));
    let mut n = Node::new(NodeId(0), NodeKind::Vector { paths: network.to_paths(), network: Some(network) });
    n.transform.tx = drawn.transform.tx + area.x;
    n.transform.ty = drawn.transform.ty + area.y;
    n.size = Vec2::new(area.w.max(1.), area.h.max(1.));
    if ![n.transform.tx, n.transform.ty, n.size.x, n.size.y].iter().all(|v| v.abs() < 1e6) {
        return Err(ToolError("\"d\" reaches too far out.".into()));
    }
    if d.contains(['z', 'Z']) {
        n.fills = vec![Paint::solid(Color::rgb(0xD9, 0xD9, 0xD9))];
    } else {
        draw_stroke(&mut n);
    }
    Ok(n)
}

pub fn draw_stroke(n: &mut Node) {
    n.stroke.paints = vec![Paint::solid(Color::BLACK)];
    n.stroke.weight = 1.;
    n.stroke.align = StrokeAlign::Center;
}

/// SVG readers draw a broken path up to the mistake. This refuses it and says where the mistake is.
fn check(d: &str) -> Result<(), ToolError> {
    let mut at = Scanner { text: d.as_bytes(), pos: 0 };
    at.skip(false);
    let mut first = true;
    while let Some(command) = at.peek() {
        let numbers = match command.to_ascii_uppercase() {
            b'M' | b'L' | b'T' => 2,
            b'H' | b'V' => 1,
            b'C' => 6,
            b'S' | b'Q' => 4,
            b'A' => 7,
            b'Z' => 0,
            _ => return Err(at.wrong("a command such as M, L, C or Z")),
        };
        if first && !command.eq_ignore_ascii_case(&b'm') {
            return Err(at.wrong("M, which every path starts with"));
        }
        first = false;
        at.pos += 1;
        at.skip(false);
        let mut any = false;
        while numbers > 0 && (!any || at.starts_number()) {
            for i in 0..numbers {
                let fine = if numbers == 7 && matches!(i, 3 | 4) { at.flag() } else { at.number() };
                if !fine {
                    return Err(at.wrong(if numbers == 7 && matches!(i, 3 | 4) { "0 or 1" } else { "a number" }));
                }
                at.skip(true);
            }
            any = true;
        }
    }
    if first { Err(ToolError("\"d\" is empty.".into())) } else { Ok(()) }
}

struct Scanner<'a> {
    text: &'a [u8],
    pos: usize,
}

impl Scanner<'_> {
    fn peek(&self) -> Option<u8> {
        self.text.get(self.pos).copied()
    }

    fn skip(&mut self, comma: bool) {
        let mut comma = comma;
        while let Some(c) = self.peek() {
            if c == b',' && comma {
                comma = false;
            } else if !c.is_ascii_whitespace() {
                break;
            }
            self.pos += 1;
        }
    }

    fn digits(&mut self) -> bool {
        let from = self.pos;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.pos += 1;
        }
        self.pos > from
    }

    fn eat(&mut self, any: &[u8]) -> bool {
        let found = self.peek().is_some_and(|c| any.contains(&c));
        self.pos += usize::from(found);
        found
    }

    fn starts_number(&self) -> bool {
        self.peek().is_some_and(|c| c.is_ascii_digit() || matches!(c, b'+' | b'-' | b'.'))
    }

    fn number(&mut self) -> bool {
        self.eat(b"+-");
        let whole = self.digits();
        let part = self.eat(b".") && self.digits();
        if !(whole || part) {
            return false;
        }
        if self.eat(b"eE") {
            self.eat(b"+-");
            return self.digits();
        }
        true
    }

    fn flag(&mut self) -> bool {
        self.eat(b"01")
    }

    fn wrong(&self, wanted: &str) -> ToolError {
        let found = match std::str::from_utf8(&self.text[self.pos..]).ok().and_then(|t| t.chars().next()) {
            Some(c) => format!("found \"{c}\""),
            None => "the path ends".into(),
        };
        ToolError(format!("\"d\" has a mistake at character {}: expected {wanted}, but {found}.", self.pos + 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_land_where_they_draw() {
        let n = layer("M10 20 l100 0 L60 100 z").unwrap();
        assert_eq!((n.transform.tx, n.transform.ty, n.size), (10., 20., Vec2::new(100., 80.)));
        assert!(!n.fills.is_empty() && n.stroke.paints.is_empty());
        let open = layer("M0,50 C 20,0 40,0 60,50").unwrap();
        assert!(open.fills.is_empty() && !open.stroke.paints.is_empty());
        assert_eq!(open.size, Vec2::new(60., 37.5));
        let flat = layer("M0 5H40").unwrap();
        assert_eq!((flat.transform.ty, flat.size), (5., Vec2::new(40., 1.)));
        let arc = layer("M0 50a50 50 0 01100 0Z").unwrap();
        assert!((arc.size.x - 100.).abs() < 0.1 && (arc.size.y - 50.).abs() < 0.1, "{:?}", arc.size);
    }

    #[test]
    fn mistakes_are_named() {
        let error = |d: &str| layer(d).unwrap_err().to_string();
        assert!(error("L0 0").contains("M, which every path starts with"));
        assert!(error("M0 0 L10").contains("expected a number, but the path ends"));
        assert!(error("M0 0 X10").contains("character 6"));
        assert!(error("M0 0 L1 1\"/><script").contains("character 10"));
        assert!(error("M0 0 A5 5 0 2 0 9 9").contains("0 or 1"));
        assert!(error("M0 0é").contains('é'));
        assert!(error("  ").contains("empty"));
        assert!(error("M5 5").contains("draws nothing"));
        assert!(error("M0 0 L1e30 1e30").contains("too far") || error("M0 0 L1e30 1e30").contains("nothing"));
    }
}
