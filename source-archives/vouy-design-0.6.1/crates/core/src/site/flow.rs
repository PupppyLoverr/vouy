//! Gives frames without auto layout one, in a copy of the document, so that a page can follow the
//! width of the window. What overlaps too much for that stays placed.

use std::collections::HashMap;

use vds_doc::{
    Affine, AutoLayout, Constraint, Constraints, Document, FrameProps, LayoutAlign, LayoutChild, LayoutDirection, Node, NodeId, NodeKind, Rect, Sizing, Vec2,
};
use vds_export::is_vector_asset;

/// Room around a layer that no gap or padding of auto layout stands for, and where it stands.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Nudge {
    pub top: f32,
    pub left: f32,
    pub center: bool,
}

pub type Nudges = HashMap<NodeId, Nudge>;

const NEAR: f32 = 2.5;
const MAX_LEVELS: usize = 60;

/// Goes through `root` and all in it.
pub fn arrange(doc: &mut Document, root: NodeId) -> Nudges {
    let mut out = Nudges::new();
    let mut open = vec![(root, 0)];
    while let Some((id, level)) = open.pop() {
        if level > MAX_LEVELS || is_vector_asset(doc, id) {
            continue;
        }
        let Some(n) = doc.get(id) else { continue };
        let free = match &n.kind {
            NodeKind::Group => true,
            k => k.frame_props().is_some_and(|f| f.auto_layout.is_none()),
        };
        if free && !n.children.is_empty() {
            frame(doc, id, &mut out);
        }
        open.extend(doc.get(id).into_iter().flat_map(|n| n.children.iter().map(|c| (*c, level + 1))));
    }
    out
}

#[derive(Clone, Copy, Debug)]
struct Item {
    id: NodeId,
    r: Rect,
}

fn right(r: &Rect) -> f32 {
    r.x + r.w
}

fn bottom(r: &Rect) -> f32 {
    r.y + r.h
}

fn around(items: &[Item]) -> Rect {
    items.iter().map(|i| i.r).reduce(|a, b| a.union(&b)).unwrap_or(Rect::new(0., 0., 0., 0.))
}

fn is_turned(n: &Node) -> bool {
    n.transform.b.abs() > 1e-3 || n.transform.c.abs() > 1e-3 || n.transform.a < 0. || n.transform.d < 0.
}

fn is_shape(doc: &Document, n: &Node) -> bool {
    is_vector_asset(doc, n.id) || (n.children.is_empty() && !matches!(n.kind, NodeKind::Text(_)))
}

fn boxed(doc: &Document, id: NodeId) -> Option<Item> {
    let n = doc.get(id)?;
    Some(Item { id, r: Rect::new(n.transform.tx, n.transform.ty, n.size.x, n.size.y) })
}

fn frame(doc: &mut Document, id: NodeId, out: &mut Nudges) {
    let Some(n) = doc.get(id) else { return };
    let size = n.size;
    let shown: Vec<NodeId> = n.children.iter().copied().filter(|c| doc.get(*c).is_some_and(|c| c.visible)).collect();
    if shown.is_empty() {
        return;
    }
    take_in(doc, id, &shown);
    let kids: Vec<Item> =
        doc.nodes[&id].children.clone().into_iter().filter(|c| doc.nodes.get(c).is_some_and(|c| c.visible)).filter_map(|c| boxed(doc, c)).collect();
    let (mut flow, mut loose): (Vec<Item>, Vec<Item>) = kids.into_iter().partition(|i| !doc.get(i.id).is_some_and(is_turned) && reaches_in(&i.r, size));
    if !splits(&flow, 0) {
        // Shapes are often only decoration, so the rest is tried without them.
        let (shapes, rest): (Vec<Item>, Vec<Item>) = flow.iter().partition(|i| doc.get(i.id).is_some_and(|n| is_shape(doc, n)));
        if rest.is_empty() || !splits(&rest, 0) {
            return;
        }
        flow = rest;
        loose.extend(shapes);
    }
    if flow.is_empty() {
        return;
    }
    if let Some(n) = doc.get_mut(id).filter(|n| matches!(n.kind, NodeKind::Group)) {
        n.kind = NodeKind::Frame(FrameProps::default());
    }
    for i in &loose {
        if let Some(n) = doc.get_mut(i.id) {
            n.layout_child.absolute = true;
            if n.constraints == Constraints::default() && i.r.w >= size.x * 0.9 {
                n.constraints.horizontal = Constraint::Stretch;
            } else if n.constraints == Constraints::default() && i.r.x + i.r.w / 2. > size.x * 0.6 {
                n.constraints.horizontal = Constraint::Max;
            }
        }
    }
    let order: Vec<NodeId> = lane(doc, id, flow, Rect::new(0., 0., size.x, size.y), out);
    // Loose layers behind the others stay behind.
    let was = doc.nodes[&id].children.clone();
    let place = |c: &NodeId| was.iter().position(|w| w == c).unwrap_or(0);
    let first = order.iter().map(place).filter(|p| *p > 0).min().unwrap_or(0);
    let (mut behind, front): (Vec<NodeId>, Vec<NodeId>) = loose.iter().map(|i| i.id).partition(|c| place(c) <= first);
    behind.extend(order);
    behind.extend(front);
    behind.iter().for_each(|c| set_parent(doc, *c, id));
    if let Some(n) = doc.get_mut(id) {
        n.children = behind;
    }
}

fn set_parent(doc: &mut Document, id: NodeId, parent: NodeId) {
    if let Some(n) = doc.get_mut(id) {
        n.parent = Some(parent);
    }
}

fn reaches_in(r: &Rect, size: Vec2) -> bool {
    r.x > -NEAR && r.y > -NEAR && right(r) < size.x + NEAR && bottom(r) < size.y + NEAR
}

/// A rectangle that has layers on top of it becomes a frame that holds them.
fn take_in(doc: &mut Document, id: NodeId, kids: &[NodeId]) {
    let boxes: Vec<Item> = kids.iter().filter_map(|c| boxed(doc, *c)).collect();
    let holds =
        |a: &Rect, b: &Rect| b.x > a.x - NEAR && b.y > a.y - NEAR && right(b) < right(a) + NEAR && bottom(b) < bottom(a) + NEAR && a.w * a.h > b.w * b.h;
    for (i, inner) in boxes.iter().enumerate().skip(1) {
        let mut found: Option<&Item> = None;
        for outer in &boxes[..i] {
            let plain = doc
                .get(outer.id)
                .is_some_and(|n| matches!(n.kind, NodeKind::Rectangle | NodeKind::Frame(_)) && !is_turned(n) && n.opacity > 0.99 && !n.is_mask);
            let made = doc.get(outer.id).is_some_and(|n| {
                matches!(n.kind, NodeKind::Rectangle) || n.children.is_empty() || n.kind.frame_props().is_some_and(|f| f.auto_layout.is_none())
            });
            if plain && made && holds(&outer.r, &inner.r) && found.is_none_or(|f| f.r.w * f.r.h >= outer.r.w * outer.r.h) {
                found = Some(outer);
            }
        }
        let Some(outer) = found else { continue };
        let (Some(n), Some(at)) = (doc.get(inner.id).cloned(), doc.get(outer.id).map(|o| o.transform)) else { continue };
        let mut n = n;
        (n.transform.tx, n.transform.ty) = (n.transform.tx - at.tx, n.transform.ty - at.ty);
        n.parent = Some(outer.id);
        doc.nodes.insert(inner.id, n);
        if let Some(p) = doc.get_mut(id) {
            p.children.retain(|c| *c != inner.id);
        }
        if let Some(o) = doc.get_mut(outer.id) {
            if matches!(o.kind, NodeKind::Rectangle) {
                o.kind = NodeKind::Frame(FrameProps::default());
            }
            o.children.push(inner.id);
        }
    }
}

/// Groups of items that do not overlap along one axis.
fn cut(items: &[Item], down: bool) -> Vec<Vec<Item>> {
    let start = |i: &Item| if down { i.r.y } else { i.r.x };
    let end = |i: &Item| if down { bottom(&i.r) } else { right(&i.r) };
    let mut sorted = items.to_vec();
    sorted.sort_by(|a, b| start(a).total_cmp(&start(b)));
    let mut out: Vec<Vec<Item>> = Vec::new();
    let mut reach = f32::MIN;
    for i in sorted {
        match out.last_mut() {
            Some(group) if start(&i) < reach - NEAR => group.push(i),
            _ => out.push(vec![i]),
        }
        reach = reach.max(end(&i));
    }
    out
}

/// Layers on the left and on the right, when one space between them is far larger than the others.
fn two_sides(groups: Vec<Vec<Item>>) -> Vec<Vec<Item>> {
    let gaps: Vec<f32> = groups.windows(2).map(|w| around(&w[1]).x - right(&around(&w[0]))).collect();
    let Some((at, most)) = gaps.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1)) else { return groups };
    let next = gaps.iter().enumerate().filter(|g| g.0 != at).map(|g| *g.1).fold(0., f32::max);
    // Three parts with room on both sides of the middle one stay three.
    if gaps.len() < 2 || most < 64. || most < next * 2. {
        return groups;
    }
    let (left, right) = groups.split_at(at + 1);
    vec![left.concat(), right.concat()]
}

fn hugs(n: &Node) -> bool {
    matches!(&n.kind, NodeKind::Text(t) if t.auto_resize == vds_doc::TextAutoResize::WidthAndHeight)
}

/// Whether cutting down and across again and again leaves single layers.
fn splits(items: &[Item], level: usize) -> bool {
    if items.len() < 2 {
        return true;
    }
    if level > 12 {
        return false;
    }
    let rows = cut(items, true);
    let groups = if rows.len() > 1 { rows } else { cut(items, false) };
    groups.len() > 1 && groups.iter().all(|g| splits(g, level + 1))
}

/// Makes `id` a column or row of `items`, which lie in `area`, and returns its layers in order.
fn lane(doc: &mut Document, id: NodeId, items: Vec<Item>, area: Rect, out: &mut Nudges) -> Vec<NodeId> {
    let rows = cut(&items, true);
    let down = rows.len() > 1 || items.len() == 1;
    let groups = if down { rows } else { two_sides(cut(&items, false)) };
    let all = around(&items);
    let boxed = |g: &Vec<Item>| match (around(g), down && g.len() > 1) {
        (r, true) => Rect::new(all.x, r.y, all.w, r.h),
        (r, false) => r,
    };
    let boxes: Vec<Rect> = groups.iter().map(boxed).collect();
    let mut order = Vec::new();
    // A band with several layers gets a frame of its own, as wide as the others may be.
    for (g, r) in groups.into_iter().zip(&boxes) {
        if let [one] = g.as_slice() {
            order.push(one.id);
            continue;
        }
        let r = *r;
        let new = doc.alloc_id();
        let mut n = Node::frame(new, r);
        (n.name, n.fills, n.parent) = (if cut(&g, true).len() == 1 { "Row".into() } else { "Column".into() }, Vec::new(), Some(id));
        doc.nodes.insert(new, n);
        let kids = lane(doc, new, g, r, out);
        kids.iter().for_each(|c| set_parent(doc, *c, new));
        let hugging: Vec<NodeId> = kids.iter().copied().filter(|c| doc.get(*c).is_some_and(|n| hugs(n) || n.size.x <= 48.)).collect();
        if let Some(n) = doc.get_mut(new) {
            n.children = kids;
            n.layout_child.horizontal = if down { Sizing::Fill } else { Sizing::Fixed };
            let all_hug = n.children.iter().all(|c| hugging.contains(c));
            if let Some(a) = n.kind.frame_props_mut().and_then(|f| f.auto_layout.as_mut()) {
                // Only what is in it gives it a height, and an end that nobody drew has no room.
                a.padding[1] = 0.;
                let across = a.direction == LayoutDirection::Horizontal;
                *(if across { &mut a.counter_sizing } else { &mut a.primary_sizing }) = Sizing::Hug;
                if across && !down && all_hug {
                    a.primary_sizing = Sizing::Hug;
                }
            }
        }
        order.push(new);
    }
    let gaps: Vec<f32> = boxes.windows(2).map(|w| if down { w[1].y - bottom(&w[0]) } else { w[1].x - right(&w[0]) }.max(0.)).collect();
    let gap = gaps.iter().copied().reduce(f32::min).unwrap_or(0.);
    let padding = [all.y - area.y, right(&area) - right(&all), bottom(&area) - bottom(&all), all.x - area.x].map(|v| v.max(0.));
    let even = gaps.iter().all(|g| (g - gap).abs() < NEAR);
    let ends = !down && boxes.len() > 1 && (padding[1] - padding[3]).abs() < NEAR.max(padding[3] * 0.1) && (boxes.len() == 2 || !even);
    let same = |f: &dyn Fn(&Rect) -> f32| boxes.iter().all(|r| (f(r) - f(&boxes[0])).abs() < NEAR);
    let counter = match down {
        true => LayoutAlign::Start,
        false if same(&|r| r.y) => LayoutAlign::Start,
        false if same(&|r| r.y + r.h / 2.) => LayoutAlign::Center,
        false if same(&bottom) => LayoutAlign::End,
        false => LayoutAlign::Start,
    };
    for (i, (c, r)) in order.iter().zip(&boxes).enumerate() {
        let mut nudge = Nudge::default();
        let extra = i.checked_sub(1).map_or(0., |i| gaps[i] - gap);
        if down {
            nudge.top = if extra < NEAR { 0. } else { extra };
            let (l, rr) = (r.x - all.x, right(&all) - right(r));
            let full = l + rr < all.w * 0.03;
            nudge.center = !full && (l - rr).abs() < NEAR + all.w * 0.005 && l > NEAR;
            nudge.left = if full || nudge.center || l < NEAR { 0. } else { l };
            if let Some(n) = doc.get_mut(*c)
                && !hugs(n)
                && full
                && r.w > 160.
            {
                n.layout_child.horizontal = Sizing::Fill;
            }
        } else {
            nudge.left = if ends || extra < NEAR { 0. } else { extra };
            nudge.top = if counter == LayoutAlign::Start && r.y - all.y > NEAR { r.y - all.y } else { 0. };
        }
        if nudge != Nudge::default() {
            out.insert(*c, nudge);
        }
        if let Some(n) = doc.get_mut(*c) {
            n.layout_child = LayoutChild { absolute: false, ..n.layout_child };
            // Counted from the lane from now on.
            n.transform = Affine { tx: r.x - area.x, ty: r.y - area.y, ..n.transform };
        }
    }
    let auto = AutoLayout {
        direction: if down { LayoutDirection::Vertical } else { LayoutDirection::Horizontal },
        item_spacing: gap,
        padding,
        primary_align: if ends { LayoutAlign::SpaceBetween } else { LayoutAlign::Start },
        counter_align: counter,
        primary_sizing: Sizing::Fixed,
        counter_sizing: Sizing::Fixed,
        ..Default::default()
    };
    if let Some(f) = doc.get_mut(id).and_then(|n| n.kind.frame_props_mut()) {
        f.auto_layout = Some(auto);
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;
    use vds_doc::TextStyle;

    #[test]
    fn a_drawn_page_becomes_columns_and_rows() {
        let mut d = Document::new("t");
        let page = d.add_page("P");
        let mut put = |parent, make: &dyn Fn(NodeId) -> Node| {
            let id = d.alloc_id();
            d.insert(parent, make(id)).unwrap()
        };
        let f = put(page, &|id| Node::frame(id, Rect::new(0., 0., 1000., 800.)));
        let card = put(f, &|id| Node::rectangle(id, Rect::new(100., 300., 800., 300.)));
        let word = |x: f32, y: f32| move |id| Node::text(id, Rect::new(x, y, 200., 30.), "Hello", TextStyle::default());
        let title = put(f, &word(400., 100.));
        let a = put(f, &word(150., 350.));
        let b = put(f, &word(600., 350.));
        let nudges = arrange(&mut d, f);
        let auto = |id: NodeId| d.get(id).unwrap().kind.frame_props().unwrap().auto_layout.unwrap();
        assert_eq!(d.get(f).unwrap().children, vec![title, card]);
        assert_eq!((auto(f).direction, auto(f).padding, auto(f).item_spacing), (LayoutDirection::Vertical, [100., 100., 200., 100.], 170.));
        assert!(nudges[&title].center);
        assert_eq!(d.get(card).unwrap().children, vec![a, b]);
        assert_eq!((auto(card).direction, auto(card).padding), (LayoutDirection::Horizontal, [50., 100., 220., 50.]));
        assert_eq!(d.get(a).unwrap().parent, Some(card));
    }

    #[test]
    fn what_overlaps_stays_placed() {
        let mut d = Document::new("t");
        let page = d.add_page("P");
        let id = d.alloc_id();
        let f = d.insert(page, Node::frame(id, Rect::new(0., 0., 300., 300.))).unwrap();
        for (x, y) in [(0., 0.), (50., 20.)] {
            let id = d.alloc_id();
            d.insert(f, Node::text(id, Rect::new(x, y, 200., 100.), "Hello", TextStyle::default())).unwrap();
        }
        arrange(&mut d, f);
        assert!(d.get(f).unwrap().kind.frame_props().unwrap().auto_layout.is_none());
    }
}
