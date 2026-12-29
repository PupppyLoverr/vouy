//! Auto-layout, constraints and group fitting.
//!
//! `compute` is a pure function (easy to test); the `layout_*`/`relayout_*`
//! functions apply it to a [`Document`] through an [`Edit`] session so every
//! touched node is recorded for undo.

use crate::edit::Edit;
use crate::util::{aabb_of, rect_corners, v2};
use vds_doc::{
    resolve_node, Affine, AutoLayout, Constraint, Constraints, Document, LayoutAlign, LayoutChild, LayoutDirection, Node, NodeId, NodeKind, Rect, Sizing,
    TextAutoResize, TextProps, Vec2,
};

/// One participating child, as seen by the solver.
#[derive(Clone, Copy, Debug)]
pub struct ChildIn {
    pub size: Vec2,
    /// Stretches along the primary axis (Fill or grow > 0).
    pub main_fill: bool,
    /// Stretches along the counter axis.
    pub cross_fill: bool,
    pub grow: f32,
    pub min: Vec2,
    pub max: Vec2,
    /// Distance from the top to the first line of text, for baseline alignment.
    pub baseline: Option<f32>,
}

impl Default for ChildIn {
    fn default() -> Self {
        Self { size: Vec2::ZERO, main_fill: false, cross_fill: false, grow: 0.0, min: Vec2::ZERO, max: v2(f32::INFINITY, f32::INFINITY), baseline: None }
    }
}

impl ChildIn {
    fn clamp(&self, size: Vec2) -> Vec2 {
        v2(clamp(size.x, self.min.x, self.max.x), clamp(size.y, self.min.y, self.max.y))
    }

    /// Distances from the baseline to the top and to the bottom.
    fn around_baseline(&self, height: f32) -> (f32, f32) {
        let above = self.baseline.unwrap_or(height);
        (above, height - above)
    }
}

/// Limits `v`; the minimum wins when both contradict each other.
fn clamp(v: f32, min: f32, max: f32) -> f32 {
    v.min(max).max(min)
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayoutOut {
    pub frame: Vec2,
    /// Child rectangles in frame-local coordinates, same order as the input.
    pub rects: Vec<Rect>,
}

struct Axes {
    horiz: bool,
}

impl Axes {
    fn main(&self, v: Vec2) -> f32 {
        if self.horiz {
            v.x
        } else {
            v.y
        }
    }
    fn cross(&self, v: Vec2) -> f32 {
        if self.horiz {
            v.y
        } else {
            v.x
        }
    }
    fn vec(&self, main: f32, cross: f32) -> Vec2 {
        if self.horiz {
            v2(main, cross)
        } else {
            v2(cross, main)
        }
    }
}

/// Solves an auto-layout frame. `frame` is the current frame size (used for
/// fixed axes). Padding order is top, right, bottom, left.
pub fn compute(al: &AutoLayout, frame: Vec2, kids: &[ChildIn]) -> LayoutOut {
    if al.columns > 0 {
        return grid(al, frame, kids);
    }
    let ax = Axes { horiz: al.direction == LayoutDirection::Horizontal };
    let [pt, pr, pb, pl] = al.padding;
    let (pm_start, pm_end, pc_start, pc_end) = if ax.horiz { (pl, pr, pt, pb) } else { (pt, pb, pl, pr) };
    let pm = pm_start + pm_end;
    let pc = pc_start + pc_end;
    let hug_main = al.primary_sizing == Sizing::Hug && !al.wrap;
    let hug_cross = al.counter_sizing == Sizing::Hug;
    let mut frame_main = ax.main(frame);
    let mut frame_cross = ax.cross(frame);
    let sizes: Vec<Vec2> = kids.iter().map(|k| k.clamp(k.size)).collect();
    let baseline = ax.horiz && al.counter_align == LayoutAlign::Baseline;

    if kids.is_empty() {
        if hug_main {
            frame_main = pm;
        }
        if hug_cross {
            frame_cross = pc;
        }
        return LayoutOut { frame: ax.vec(frame_main, frame_cross), rects: vec![] };
    }

    // Split into lines.
    let mut lines: Vec<Vec<usize>> = Vec::new();
    if al.wrap {
        let avail = (frame_main - pm).max(0.0);
        let mut cur: Vec<usize> = Vec::new();
        let mut used = 0.0;
        for (i, size) in sizes.iter().enumerate() {
            let m = ax.main(*size);
            let add = if cur.is_empty() { m } else { al.item_spacing + m };
            if !cur.is_empty() && used + add > avail + 1e-3 {
                lines.push(std::mem::take(&mut cur));
                used = 0.0;
                cur.push(i);
                used += m;
            } else {
                cur.push(i);
                used += add;
            }
        }
        lines.push(cur);
    } else {
        lines.push((0..kids.len()).collect());
    }

    // Hug along the primary axis (single line only).
    if hug_main {
        let total: f32 = sizes.iter().map(|s| ax.main(*s)).sum::<f32>() + al.item_spacing * (kids.len() as f32 - 1.0);
        frame_main = total + pm;
    }
    let main_avail = (frame_main - pm).max(0.0);

    // Cross extent of each line.
    let stretches = |i: usize| kids[i].cross_fill && !al.wrap;
    let mut line_cross: Vec<f32> = lines
        .iter()
        .map(|l| {
            let all_stretch = l.iter().all(|i| stretches(*i));
            let counted = l.iter().map(|i| if stretches(*i) && !all_stretch { ax.cross(kids[*i].min) } else { ax.cross(sizes[*i]) });
            let tallest = counted.fold(0.0, f32::max);
            if baseline {
                let (above, below) = line_baseline(l, kids, &sizes);
                tallest.max(above + below)
            } else {
                tallest
            }
        })
        .collect();
    if !al.wrap {
        if hug_cross {
            frame_cross = line_cross[0] + pc;
        } else {
            line_cross[0] = (frame_cross - pc).max(0.0);
        }
    } else {
        let total: f32 = line_cross.iter().sum::<f32>() + al.counter_spacing * (lines.len() as f32 - 1.0);
        if hug_cross {
            frame_cross = total + pc;
        }
    }

    let mut rects = vec![Rect::default(); kids.len()];
    let mut cross_cursor = pc_start;
    for (li, line) in lines.iter().enumerate() {
        let k = line.len() as f32;
        // Main sizes (distribute fill children).
        let fills = |i: &usize| kids[*i].main_fill && !al.wrap && !hug_main;
        let fixed: f32 = line.iter().filter(|i| !fills(i)).map(|i| ax.main(sizes[*i])).sum();
        let free_for_fill = (main_avail - al.item_spacing * (k - 1.0) - fixed).max(0.0);
        let filling: Vec<Filling> = line
            .iter()
            .filter(|i| fills(i))
            .map(|i| Filling { weight: fill_weight(&kids[*i]), min: ax.main(kids[*i].min), max: ax.main(kids[*i].max) })
            .collect();
        let mut shares = share_space(free_for_fill, &filling).into_iter();
        let mains: Vec<f32> = line.iter().map(|i| if fills(i) { shares.next().unwrap_or(0.0) } else { ax.main(sizes[*i]) }).collect();
        let sum_main: f32 = mains.iter().sum();
        let (start, gap) = match al.primary_align {
            LayoutAlign::SpaceBetween if k > 1.0 => (0.0, ((main_avail - sum_main) / (k - 1.0)).max(al.item_spacing.min(0.0))),
            LayoutAlign::Center => (((main_avail - sum_main - al.item_spacing * (k - 1.0)) / 2.0).max(0.0), al.item_spacing),
            LayoutAlign::End => ((main_avail - sum_main - al.item_spacing * (k - 1.0)).max(0.0), al.item_spacing),
            _ => (0.0, al.item_spacing),
        };
        let mut cursor = pm_start + start;
        let line_above = if baseline { line_baseline(line, kids, &sizes).0 } else { 0.0 };
        for (j, i) in line.iter().enumerate() {
            let kid = &kids[*i];
            let m = mains[j];
            let c = if kid.cross_fill { clamp(line_cross[li], ax.cross(kid.min), ax.cross(kid.max)) } else { ax.cross(sizes[*i]) };
            let off = match al.counter_align {
                LayoutAlign::Center => (line_cross[li] - c) / 2.0,
                LayoutAlign::End => line_cross[li] - c,
                LayoutAlign::Baseline if baseline && !kid.cross_fill => line_above - kid.around_baseline(c).0,
                _ => 0.0,
            };
            let pos = ax.vec(cursor, cross_cursor + off);
            let size = ax.vec(m, c);
            rects[*i] = Rect::new(pos.x, pos.y, size.x, size.y);
            cursor += m + gap;
        }
        cross_cursor += line_cross[li] + al.counter_spacing;
    }
    LayoutOut { frame: ax.vec(frame_main, frame_cross), rects }
}

/// A grid: columns of one width, filled row by row. A frame that hugs takes its width from the widest child.
fn grid(al: &AutoLayout, frame: Vec2, kids: &[ChildIn]) -> LayoutOut {
    let across = al.direction == LayoutDirection::Horizontal;
    let [pt, pr, pb, pl] = al.padding;
    let (main, cross) = (al.primary_sizing == Sizing::Hug, al.counter_sizing == Sizing::Hug);
    let (hug_w, hug_h) = if across { (main, cross) } else { (cross, main) };
    // What fills across and down, whatever the direction of the frame says.
    let fills = |k: &ChildIn| if across { (k.main_fill, k.cross_fill) } else { (k.cross_fill, k.main_fill) };
    let n = usize::from(al.columns).min(MAX_COLUMNS);
    let gaps = al.item_spacing * (n as f32 - 1.0);
    let sizes: Vec<Vec2> = kids.iter().map(|k| k.clamp(k.size)).collect();
    let width = if hug_w { sizes.iter().map(|s| s.x).fold(0.0, f32::max) * n as f32 + gaps + pl + pr } else { frame.x };
    let column = ((width - pl - pr - gaps) / n as f32).max(0.0);
    let shift = |align: LayoutAlign, free: f32| match align {
        LayoutAlign::Center => free / 2.0,
        LayoutAlign::End => free,
        _ => 0.0,
    };
    let (h_align, v_align) = if across { (al.primary_align, al.counter_align) } else { (al.counter_align, al.primary_align) };
    let mut rects = vec![Rect::default(); kids.len()];
    let mut y = pt;
    for (row, line) in kids.chunks(n).enumerate() {
        let first = row * n;
        let tall = sizes[first..first + line.len()].iter().map(|s| s.y).fold(0.0, f32::max);
        for (i, kid) in line.iter().enumerate() {
            let (fill_w, fill_h) = fills(kid);
            let w = if fill_w { clamp(column, kid.min.x, kid.max.x) } else { sizes[first + i].x };
            let h = if fill_h { clamp(tall, kid.min.y, kid.max.y) } else { sizes[first + i].y };
            let x = pl + i as f32 * (column + al.item_spacing) + shift(h_align, column - w);
            rects[first + i] = Rect::new(x, y + shift(v_align, tall - h), w, h);
        }
        y += tall + al.counter_spacing;
    }
    let height = if !hug_h {
        frame.y
    } else if kids.is_empty() {
        pt + pb
    } else {
        y - al.counter_spacing + pb
    };
    LayoutOut { frame: v2(width, height), rects }
}

const MAX_COLUMNS: usize = 100;

/// The furthest reach above and below the shared baseline of a row.
fn line_baseline(line: &[usize], kids: &[ChildIn], sizes: &[Vec2]) -> (f32, f32) {
    line.iter().filter(|i| !kids[**i].cross_fill).map(|i| kids[*i].around_baseline(sizes[*i].y)).fold((0.0, 0.0), |a, b| (a.0.max(b.0), a.1.max(b.1)))
}

struct Filling {
    weight: f32,
    min: f32,
    max: f32,
}

/// Splits `free` by weight. What a minimum or maximum takes or leaves is shared by the others.
fn share_space(free: f32, items: &[Filling]) -> Vec<f32> {
    // Sums and products of any finite f32 values stay finite in f64.
    let mut out: Vec<Option<f64>> = vec![None; items.len()];
    loop {
        let open: Vec<usize> = (0..items.len()).filter(|i| out[*i].is_none()).collect();
        if open.is_empty() {
            return out.into_iter().flatten().map(|v| v as f32).collect();
        }
        let left = (f64::from(free) - out.iter().flatten().sum::<f64>()).max(0.0);
        let weight: f64 = open.iter().map(|i| f64::from(items[*i].weight)).sum();
        let tried: Vec<(usize, f64, f64)> = open
            .iter()
            .map(|i| {
                let share = left * f64::from(items[*i].weight) / weight;
                (*i, share, share.min(f64::from(items[*i].max)).max(f64::from(items[*i].min)))
            })
            .collect();
        let over: f64 = tried.iter().map(|(_, share, limited)| limited - share).sum();
        let settles = |share: f64, limited: f64| (over > 0.0 && limited > share) || (over < 0.0 && limited < share);
        let last = !over.is_finite() || over.abs() < 1e-3 || !tried.iter().any(|(_, share, limited)| settles(*share, *limited));
        for (i, share, limited) in tried {
            if last || settles(share, limited) {
                out[i] = Some(limited);
            }
        }
    }
}

fn fill_weight(k: &ChildIn) -> f32 {
    if k.grow > 0.0 {
        k.grow
    } else {
        1.0
    }
}

/// Measured text extent when the text hugs its content (no wrapping).
pub fn estimate_text_size(t: &TextProps) -> Vec2 {
    crate::textmeasure::measure(t, None)
}

/// New node size after a text edit, following the node's auto-resize mode.
pub fn fit_text(t: &TextProps, size: Vec2) -> Vec2 {
    match t.auto_resize {
        TextAutoResize::WidthAndHeight => estimate_text_size(t),
        TextAutoResize::Height => v2(size.x, crate::textmeasure::measure(t, Some(size.x.max(1.0))).y),
        _ => size,
    }
}

fn child_in(doc: &Document, id: NodeId, horiz: bool) -> ChildIn {
    // sizes bound to variables count with the value of the mode in effect
    let n = &*resolve_node(doc, doc.get(id).unwrap());
    if !is_upright(&n.transform) {
        let r = turned_box(&n.transform, n.size);
        return ChildIn { size: v2(r.w, r.h), ..Default::default() };
    }
    let lc = n.layout_child;
    let (main_s, cross_s) = if horiz { (lc.horizontal, lc.vertical) } else { (lc.vertical, lc.horizontal) };
    let (min, max) = limits(&lc);
    ChildIn {
        size: n.size,
        main_fill: main_s == Sizing::Fill || lc.grow > 0.0,
        cross_fill: cross_s == Sizing::Fill,
        grow: lc.grow,
        min,
        max,
        baseline: baseline_of(doc, id),
    }
}

fn limits(lc: &LayoutChild) -> (Vec2, Vec2) {
    let min = v2(lc.min_w.unwrap_or(0.0).max(0.0), lc.min_h.unwrap_or(0.0).max(0.0));
    (min, v2(lc.max_w.unwrap_or(f32::INFINITY), lc.max_h.unwrap_or(f32::INFINITY)))
}

pub(crate) fn is_upright(t: &Affine) -> bool {
    (t.a - 1.0).abs() < 1e-4 && (t.d - 1.0).abs() < 1e-4 && t.b.abs() < 1e-4 && t.c.abs() < 1e-4
}

/// The box a turned or mirrored layer covers, relative to its origin.
fn turned_box(t: &Affine, size: Vec2) -> Rect {
    let turn = Affine { tx: 0.0, ty: 0.0, ..*t };
    aabb_of(&rect_corners(&Rect::new(0.0, 0.0, size.x, size.y)).map(|p| turn.apply(p)))
}

/// Where the first line of text sits in a text layer, or in the first shown child of a container.
fn baseline_of(doc: &Document, id: NodeId) -> Option<f32> {
    let n = doc.get(id)?;
    match &n.kind {
        NodeKind::Text(t) => crate::textmeasure::geometry(t, n.size).lines.first().map(|l| l.baseline),
        k if k.is_container() => {
            let first = n.children.iter().filter_map(|c| doc.get(*c)).find(|c| c.visible && !c.layout_child.absolute)?;
            Some(first.transform.ty + baseline_of(doc, first.id)?)
        }
        _ => None,
    }
}

/// [`compute`] with the frame's own minimum and maximum size applied.
fn solve(al: &AutoLayout, own: &LayoutChild, frame: Vec2, kids: &[ChildIn]) -> LayoutOut {
    let out = compute(al, frame, kids);
    let (min, max) = limits(own);
    let size = v2(clamp(out.frame.x, min.x, max.x), clamp(out.frame.y, min.y, max.y));
    if size == out.frame {
        return out;
    }
    let mut al = *al;
    let (main, cross) = (&mut al.primary_sizing, &mut al.counter_sizing);
    let (w, h) = if al.direction == LayoutDirection::Horizontal { (main, cross) } else { (cross, main) };
    if size.x != out.frame.x {
        *w = Sizing::Fixed;
    }
    if size.y != out.frame.y {
        *h = Sizing::Fixed;
    }
    compute(&al, size, kids)
}

/// Text whose width comes from the layout wraps to it and takes the height of its lines.
/// Returns the texts that no longer size themselves in both directions, or `None` when nothing changed.
fn wrap_texts(doc: &Document, ids: &[NodeId], kids: &mut [ChildIn], rects: &[Rect]) -> Option<Vec<NodeId>> {
    let mut wrapped = Vec::new();
    let mut changed = false;
    for ((id, kid), r) in ids.iter().zip(kids).zip(rects) {
        let Some(n) = doc.get(*id) else { continue };
        let NodeKind::Text(t) = &n.kind else { continue };
        if (r.w - n.size.x).abs() < 1e-3 || n.layout_child.vertical == Sizing::Fill || !is_upright(&n.transform) {
            continue;
        }
        match t.auto_resize {
            TextAutoResize::Height => {}
            TextAutoResize::WidthAndHeight if n.layout_child.horizontal == Sizing::Fill || r.w < n.size.x => wrapped.push(*id),
            _ => continue,
        }
        let height = crate::textmeasure::measure(t, Some(r.w.max(1.0))).y;
        changed |= (height - kid.size.y).abs() > 1e-3;
        kid.size.y = height;
    }
    (changed || !wrapped.is_empty()).then_some(wrapped)
}

/// Lays out `id` and every container below it (children first so hugging
/// sizes bubble up), writing through `ed`.
pub fn layout_node(doc: &mut Document, ed: &mut Edit, id: NodeId) {
    let Some(n) = doc.get(id) else { return };
    let children = n.children.clone();
    for c in &children {
        if doc.get(*c).map(|k| k.kind.is_container()).unwrap_or(false) {
            layout_node(doc, ed, *c);
        }
    }
    if doc.get(id).is_some_and(|n| fits_children(&n.kind)) {
        fit_group(doc, ed, id);
        return;
    }
    if matches!(doc.get(id).map(|n| &n.kind), Some(NodeKind::Table(_))) {
        crate::table::sync_table(doc, ed, id);
        return;
    }
    // gap / padding bound to variables count with the value of the mode in effect
    let Some(al) = doc.get(id).map(|n| resolve_node(doc, n)).and_then(|n| n.kind.frame_props().and_then(|f| f.auto_layout)) else { return };
    let horiz = al.direction == LayoutDirection::Horizontal;
    let ids: Vec<NodeId> =
        children.iter().copied().filter(|c| doc.get(*c).map(|k| resolve_node(doc, k).visible && !k.layout_child.absolute).unwrap_or(false)).collect();
    // Text that wraps in a child container changes its height, and with it the room for the others.
    for _ in 0..3 {
        if !place_children(doc, ed, id, &al, &ids, horiz) {
            break;
        }
    }
}

/// Solves one auto layout and writes the result. Returns whether a child took
/// another size than it was given, so that the others have to move.
fn place_children(doc: &mut Document, ed: &mut Edit, id: NodeId, al: &AutoLayout, ids: &[NodeId], horiz: bool) -> bool {
    let mut kids: Vec<ChildIn> = ids.iter().map(|c| child_in(doc, *c, horiz)).collect();
    let Some((frame_size, own)) = doc.get(id).map(|n| (n.size, n.layout_child)) else { return false };
    let mut out = solve(al, &own, frame_size, &kids);
    let wrapped = wrap_texts(doc, ids, &mut kids, &out.rects);
    if wrapped.is_some() {
        out = solve(al, &own, frame_size, &kids);
    }
    for id in wrapped.into_iter().flatten() {
        ed.derive_size(id);
        if let Some(NodeKind::Text(t)) = ed.node(doc, id).map(|n| &mut n.kind) {
            t.auto_resize = TextAutoResize::Height;
        }
    }
    if out.frame != frame_size {
        if ed.keeps_size(id, frame_size) {
            ed.derive_size(id);
        }
        if let Some(n) = ed.node(doc, id) {
            n.size = out.frame;
        }
    }
    let mut again = false;
    for ((cid, r), kid) in ids.iter().zip(out.rects.iter()).zip(&kids) {
        let n = doc.get(*cid).unwrap();
        let old_size = n.size;
        let (new_size, r) = if is_upright(&n.transform) {
            (v2(r.w, r.h), *r)
        } else {
            let turned = turned_box(&n.transform, n.size);
            (n.size, Rect::new(r.x - turned.x, r.y - turned.y, r.w, r.h))
        };
        let size_changed = !same_size(old_size, new_size);
        let pos_changed = (n.transform.tx - r.x).abs() > 1e-3 || (n.transform.ty - r.y).abs() > 1e-3;
        if size_changed || pos_changed {
            if let Some(n) = ed.node(doc, *cid) {
                n.transform.tx = r.x;
                n.transform.ty = r.y;
                n.size = new_size;
                crate::resize::scale_vector_geometry(&mut n.kind, old_size, new_size);
            }
        }
        if !size_changed {
            continue;
        }
        ed.derive_sides(*cid, [(old_size.x - new_size.x).abs() > 1e-3, (old_size.y - new_size.y).abs() > 1e-3]);
        if doc.get(*cid).map(|n| n.kind.is_container()).unwrap_or(false) {
            apply_constraints(doc, ed, *cid, old_size, new_size);
            layout_node(doc, ed, *cid);
            again |= doc.get(*cid).is_some_and(|n| !same_size(n.size, new_size) && !same_size(n.size, kid.size));
        }
    }
    again
}

fn same_size(a: Vec2, b: Vec2) -> bool {
    (a.x - b.x).abs() <= 1e-3 && (a.y - b.y).abs() <= 1e-3
}

/// Whether the box of the layer always follows its children.
pub fn fits_children(kind: &NodeKind) -> bool {
    matches!(kind, NodeKind::Group | NodeKind::BooleanOp(_))
}

/// Re-fits a group's box to its children (group transform follows the content).
pub fn fit_group(doc: &mut Document, ed: &mut Edit, id: NodeId) {
    let Some(g) = doc.get(id) else { return };
    let mut pts = Vec::new();
    for c in &g.children {
        if let Some(k) = doc.get(*c) {
            let r = Rect::new(0.0, 0.0, k.size.x, k.size.y);
            pts.extend(rect_corners(&r).map(|p| k.transform.apply(p)));
        }
    }
    if pts.is_empty() {
        return;
    }
    let bb = aabb_of(&pts);
    let size = v2(bb.w, bb.h);
    if bb.x.abs() < 1e-3 && bb.y.abs() < 1e-3 && (g.size.x - size.x).abs() < 1e-3 && (g.size.y - size.y).abs() < 1e-3 {
        return;
    }
    let children = g.children.clone();
    if children.iter().any(|c| ed.is_placed(*c)) {
        children.iter().for_each(|c| ed.derive(*c));
    }
    let shift = Affine::translate(bb.x, bb.y);
    if let Some(g) = ed.node(doc, id) {
        g.transform = g.transform * shift;
        g.size = size;
    }
    for c in children {
        if let Some(k) = ed.node(doc, c) {
            k.transform.tx -= bb.x;
            k.transform.ty -= bb.y;
        }
    }
}

/// After any edit on `start`, re-run layout/fit on its ancestors.
pub fn relayout_up(doc: &mut Document, ed: &mut Edit, start: NodeId) {
    relayout_to(doc, ed, start, None);
}

/// Lays out `id` and what is around it, up to `top` and no further.
pub fn relayout_inside(doc: &mut Document, ed: &mut Edit, id: NodeId, top: NodeId) {
    layout_node(doc, ed, id);
    if id != top {
        relayout_to(doc, ed, id, Some(top));
    }
}

fn relayout_to(doc: &mut Document, ed: &mut Edit, start: NodeId, top: Option<NodeId>) {
    // on a board, connectors follow the moved node live (every move, resize and rotate comes through here)
    if doc.kind == vds_doc::DocumentKind::Board {
        crate::connect::reroute_touched(doc, ed);
    }
    let mut cur = doc.get(start).and_then(|n| n.parent);
    while let Some(p) = cur {
        if matches!(doc.get(p).map(|n| &n.kind), Some(NodeKind::Table(_))) {
            crate::table::sync_table(doc, ed, p);
        }
        let is_group = doc.get(p).is_some_and(|n| fits_children(&n.kind));
        let is_al = doc.get(p).and_then(|n| n.kind.frame_props()).map(|f| f.auto_layout.is_some()).unwrap_or(false);
        if is_group {
            fit_group(doc, ed, p);
        } else if is_al {
            layout_node(doc, ed, p);
        }
        cur = doc.get(p).and_then(|n| n.parent).filter(|_| top != Some(p));
    }
}

/// Convenience: lay out `id`'s subtree then fix its ancestors.
pub fn relayout_around(doc: &mut Document, ed: &mut Edit, id: NodeId) {
    layout_node(doc, ed, id);
    relayout_up(doc, ed, id);
}

/// The size of a layer and where it sits in its parent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub transform: Affine,
    pub size: Vec2,
}

impl Shape {
    pub fn of(n: &Node) -> Self {
        Self { transform: n.transform, size: n.size }
    }
}

/// `k` after its parent went from `old` to `new`.
pub(crate) fn constrain(k: &Shape, pins: Constraints, old: Vec2, new: Vec2) -> Shape {
    let (dw, dh) = (new.x - old.x, new.y - old.y);
    if dw.abs() < 1e-4 && dh.abs() < 1e-4 {
        return *k;
    }
    let rx = if old.x > 0.0 { new.x / old.x } else { 1.0 };
    let ry = if old.y > 0.0 { new.y / old.y } else { 1.0 };
    let mut t = k.transform;
    let (mut w, mut h) = (k.size.x, k.size.y);
    let turned = t.b.abs() > 1e-4 || t.c.abs() > 1e-4;
    let limit = |w: f32, h: f32| v2(w.max(k.size.x.min(1.0)), h.max(k.size.y.min(1.0)));
    if turned {
        if pins.horizontal != Constraint::Scale || pins.vertical != Constraint::Scale {
            return *k;
        }
        // Each side grows as the parent does along it, about the scaled centre.
        let growth = |x: f32, y: f32| if x == 0.0 && y == 0.0 { 1.0 } else { (x * rx).hypot(y * ry) / x.hypot(y) };
        let size = limit(w * growth(t.a, t.b), h * growth(t.c, t.d));
        let centre = t.apply(v2(w / 2.0, h / 2.0));
        t.tx = centre.x * rx - (t.a * size.x + t.c * size.y) / 2.0;
        t.ty = centre.y * ry - (t.b * size.x + t.d * size.y) / 2.0;
        return Shape { transform: t, size };
    }
    match pins.horizontal {
        Constraint::Min => {}
        Constraint::Max => t.tx += dw,
        Constraint::Center => t.tx += dw / 2.0,
        Constraint::Stretch => w += dw,
        Constraint::Scale => {
            t.tx *= rx;
            w *= rx;
        }
    }
    match pins.vertical {
        Constraint::Min => {}
        Constraint::Max => t.ty += dh,
        Constraint::Center => t.ty += dh / 2.0,
        Constraint::Stretch => h += dh,
        Constraint::Scale => {
            t.ty *= ry;
            h *= ry;
        }
    }
    let size = limit(w, h);
    // The origin of a mirrored layer is at its far side.
    if pins.horizontal == Constraint::Stretch && t.a < 0.0 {
        t.tx += size.x - k.size.x;
    }
    if pins.vertical == Constraint::Stretch && t.d < 0.0 {
        t.ty += size.y - k.size.y;
    }
    Shape { transform: t, size }
}

/// Text that is given a size stops choosing that size itself.
pub(crate) fn free_text_size(kind: &mut NodeKind, old: Vec2, new: Vec2) {
    let NodeKind::Text(t) = kind else { return };
    let fits = matches!(t.auto_resize, TextAutoResize::WidthAndHeight | TextAutoResize::Height);
    if fits && (new.y - old.y).abs() > 1e-4 {
        t.auto_resize = TextAutoResize::None;
    } else if t.auto_resize == TextAutoResize::WidthAndHeight && (new.x - old.x).abs() > 1e-4 {
        t.auto_resize = TextAutoResize::Height;
    }
}

/// Applies children constraints when a (non auto-layout) frame is resized.
pub fn apply_constraints(doc: &mut Document, ed: &mut Edit, frame: NodeId, old: Vec2, new: Vec2) {
    let Some(f) = doc.get(frame) else { return };
    let is_group = fits_children(&f.kind);
    if f.kind.frame_props().map(|p| p.auto_layout.is_some()).unwrap_or(false) || matches!(f.kind, NodeKind::BoardSection(_) | NodeKind::Table(_)) {
        return;
    }
    for c in f.children.clone() {
        let Some(k) = doc.get(c) else { continue };
        let pins = if is_group { Constraints { horizontal: Constraint::Scale, vertical: Constraint::Scale } } else { k.constraints };
        let from = Shape::of(k);
        let to = constrain(&from, pins, old, new);
        if to == from {
            continue;
        }
        ed.derive(c);
        if let Some(k) = ed.node(doc, c) {
            k.transform = to.transform;
            k.size = to.size;
            crate::resize::scale_vector_geometry(&mut k.kind, from.size, to.size);
            free_text_size(&mut k.kind, from.size, to.size);
            if let NodeKind::Text(t) = &k.kind {
                if to.size != from.size {
                    k.size = fit_text(t, k.size);
                }
            }
        }
        if (to.size.x - from.size.x).abs() > 1e-4 || (to.size.y - from.size.y).abs() > 1e-4 {
            apply_constraints(doc, ed, c, from.size, to.size);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vds_doc::FrameProps;

    fn kid(w: f32, h: f32) -> ChildIn {
        ChildIn { size: v2(w, h), ..Default::default() }
    }
    fn al() -> AutoLayout {
        AutoLayout { item_spacing: 10.0, padding: [5.0, 5.0, 5.0, 5.0], ..Default::default() }
    }

    #[test]
    fn a_grid_has_columns_of_one_width() {
        let kid = |h: f32| ChildIn { size: v2(10.0, h), main_fill: true, ..Default::default() };
        let a = AutoLayout { columns: 2, item_spacing: 10.0, counter_spacing: 4.0, counter_sizing: Sizing::Hug, ..Default::default() };
        let out = compute(&a, v2(210.0, 0.0), &[kid(20.0), kid(30.0), kid(10.0)]);
        assert_eq!(out.frame, v2(210.0, 44.0));
        assert_eq!(out.rects, vec![Rect::new(0.0, 0.0, 100.0, 20.0), Rect::new(110.0, 0.0, 100.0, 30.0), Rect::new(0.0, 34.0, 100.0, 10.0)]);
    }

    #[test]
    fn horizontal_start_fixed() {
        let out = compute(&al(), v2(300.0, 100.0), &[kid(50.0, 20.0), kid(30.0, 40.0)]);
        assert_eq!(out.rects[0], Rect::new(5.0, 5.0, 50.0, 20.0));
        assert_eq!(out.rects[1], Rect::new(65.0, 5.0, 30.0, 40.0));
        assert_eq!(out.frame, v2(300.0, 100.0));
    }

    #[test]
    fn hug_both_axes() {
        let mut a = al();
        a.primary_sizing = Sizing::Hug;
        a.counter_sizing = Sizing::Hug;
        let out = compute(&a, v2(0.0, 0.0), &[kid(50.0, 20.0), kid(30.0, 40.0)]);
        assert_eq!(out.frame, v2(50.0 + 30.0 + 10.0 + 10.0, 40.0 + 10.0));
    }

    #[test]
    fn vertical_center_alignment() {
        let mut a = al();
        a.direction = LayoutDirection::Vertical;
        a.counter_align = LayoutAlign::Center;
        a.primary_align = LayoutAlign::Center;
        let out = compute(&a, v2(100.0, 100.0), &[kid(40.0, 20.0)]);
        assert_eq!(out.rects[0].x, 30.0); // (100-10 - 40)/2 + 5
        assert_eq!(out.rects[0].y, 40.0); // (90 - 20)/2 + 5
    }

    #[test]
    fn fill_children_share_space() {
        let mut k1 = kid(10.0, 10.0);
        k1.main_fill = true;
        let mut k2 = kid(10.0, 10.0);
        k2.main_fill = true;
        let k3 = kid(40.0, 10.0);
        let out = compute(&al(), v2(200.0, 50.0), &[k1, k2, k3]);
        // avail = 190 - 20 (spacing) - 40 = 130 -> 65 each
        assert_eq!(out.rects[0].w, 65.0);
        assert_eq!(out.rects[1].w, 65.0);
        assert_eq!(out.rects[2].x, 5.0 + 65.0 + 10.0 + 65.0 + 10.0);
    }

    fn filling(min: f32, max: f32) -> ChildIn {
        ChildIn { size: v2(10.0, 10.0), main_fill: true, min: v2(min, 0.0), max: v2(max, f32::INFINITY), ..Default::default() }
    }

    fn widths(frame: f32, kids: &[ChildIn]) -> Vec<f32> {
        let a = AutoLayout { item_spacing: 10.0, ..Default::default() };
        compute(&a, v2(frame, 50.0), kids).rects.iter().map(|r| r.w).collect()
    }

    #[test]
    fn a_limit_on_one_fill_child_is_shared_by_the_others() {
        let free = f32::INFINITY;
        assert_eq!(widths(320.0, &[filling(0.0, 40.0), filling(0.0, free), filling(0.0, free)]), [40.0, 130.0, 130.0]);
        assert_eq!(widths(320.0, &[filling(200.0, free), filling(0.0, free), filling(0.0, free)]), [200.0, 50.0, 50.0]);
        assert_eq!(widths(320.0, &[filling(200.0, free), filling(0.0, 20.0), filling(0.0, free)]), [200.0, 20.0, 80.0]);
        assert_eq!(widths(100.0, &[filling(80.0, free), filling(60.0, free)]), [80.0, 60.0]);
        assert_eq!(widths(100.0, &[filling(50.0, 20.0)]), [50.0]);
    }

    #[test]
    fn grow_weights_survive_limits() {
        let mut a = filling(0.0, f32::INFINITY);
        a.grow = 3.0;
        let b = filling(0.0, f32::INFINITY);
        assert_eq!(widths(120.0, &[a, b, filling(0.0, 20.0)]), [60.0, 20.0, 20.0]);
    }

    #[test]
    fn limits_apply_to_fixed_children_and_to_hugging() {
        let mut a = al();
        a.primary_sizing = Sizing::Hug;
        a.counter_sizing = Sizing::Hug;
        let wide = ChildIn { size: v2(10.0, 90.0), min: v2(30.0, 0.0), max: v2(f32::INFINITY, 40.0), ..Default::default() };
        let out = compute(&a, v2(0.0, 0.0), &[wide]);
        assert_eq!(out.rects[0], Rect::new(5.0, 5.0, 30.0, 40.0));
        assert_eq!(out.frame, v2(40.0, 50.0));
    }

    #[test]
    fn limits_apply_across() {
        let k = ChildIn { size: v2(10.0, 10.0), cross_fill: true, max: v2(f32::INFINITY, 30.0), ..Default::default() };
        let mut a = al();
        a.counter_align = LayoutAlign::Center;
        let out = compute(&a, v2(100.0, 80.0), &[k]);
        assert_eq!((out.rects[0].y, out.rects[0].h), (25.0, 30.0));
    }

    #[test]
    fn wrapping_counts_the_limited_width() {
        let a = AutoLayout { wrap: true, ..Default::default() };
        let k = ChildIn { size: v2(10.0, 10.0), min: v2(40.0, 0.0), ..Default::default() };
        let out = compute(&a, v2(100.0, 100.0), &[k, k, k]);
        assert_eq!((out.rects[1].x, out.rects[2].x), (40.0, 0.0));
    }

    #[test]
    fn a_hugging_row_of_stretched_children_keeps_its_height() {
        let a = AutoLayout { counter_sizing: Sizing::Hug, ..Default::default() };
        let k = ChildIn { size: v2(10.0, 24.0), cross_fill: true, ..Default::default() };
        assert_eq!(compute(&a, v2(100.0, 24.0), &[k]).frame.y, 24.0);
    }

    #[test]
    fn baselines_line_up() {
        let a = AutoLayout { counter_align: LayoutAlign::Baseline, counter_sizing: Sizing::Hug, ..Default::default() };
        let text = |h: f32, baseline: f32| ChildIn { size: v2(10.0, h), baseline: Some(baseline), ..Default::default() };
        let out = compute(&a, v2(100.0, 0.0), &[text(40.0, 30.0), text(20.0, 14.0), kid(10.0, 12.0)]);
        assert_eq!(out.rects.iter().map(|r| r.y).collect::<Vec<_>>(), [0.0, 16.0, 18.0]);
        assert_eq!(out.frame.y, 40.0);
        let mut column = a;
        column.direction = LayoutDirection::Vertical;
        assert_eq!(compute(&column, v2(100.0, 100.0), &[text(40.0, 30.0)]).rects[0].x, 0.0);
    }

    #[test]
    fn cross_fill_stretches() {
        let mut k = kid(10.0, 10.0);
        k.cross_fill = true;
        let out = compute(&al(), v2(100.0, 80.0), &[k]);
        assert_eq!(out.rects[0].h, 70.0);
    }

    #[test]
    fn space_between() {
        let mut a = al();
        a.primary_align = LayoutAlign::SpaceBetween;
        a.padding = [0.0; 4];
        let out = compute(&a, v2(100.0, 20.0), &[kid(10.0, 10.0), kid(10.0, 10.0), kid(10.0, 10.0)]);
        assert_eq!(out.rects[0].x, 0.0);
        assert_eq!(out.rects[1].x, 45.0);
        assert_eq!(out.rects[2].x, 90.0);
    }

    #[test]
    fn wrap_breaks_lines() {
        let mut a = al();
        a.wrap = true;
        a.counter_spacing = 4.0;
        a.padding = [0.0; 4];
        let out = compute(&a, v2(75.0, 100.0), &[kid(30.0, 10.0), kid(30.0, 20.0), kid(30.0, 10.0)]);
        assert_eq!(out.rects[1].x, 40.0);
        assert_eq!(out.rects[2].x, 0.0);
        assert_eq!(out.rects[2].y, 24.0); // line 1 cross = 20, + counter spacing 4
    }

    #[test]
    fn empty_hug_collapses_to_padding() {
        let mut a = al();
        a.primary_sizing = Sizing::Hug;
        a.counter_sizing = Sizing::Hug;
        assert_eq!(compute(&a, v2(99.0, 99.0), &[]).frame, v2(10.0, 10.0));
    }

    fn doc_with_frame() -> (Document, NodeId, NodeId, NodeId) {
        let mut d = Document::new("t");
        let page = d.add_page("p");
        let fid = d.alloc_id();
        let mut f = Node::frame(fid, Rect::new(0.0, 0.0, 10.0, 10.0));
        f.kind = NodeKind::Frame(FrameProps {
            auto_layout: Some(AutoLayout { primary_sizing: Sizing::Hug, counter_sizing: Sizing::Hug, item_spacing: 8.0, ..Default::default() }),
            ..Default::default()
        });
        let f = d.insert(page, f).unwrap();
        let a = d.alloc_id();
        let a = d.insert(f, Node::rectangle(a, Rect::new(100.0, 100.0, 20.0, 20.0))).unwrap();
        let b = d.alloc_id();
        let b = d.insert(f, Node::rectangle(b, Rect::new(0.0, 0.0, 30.0, 10.0))).unwrap();
        (d, f, a, b)
    }

    #[test]
    fn applies_to_document_and_hugs() {
        let (mut d, f, a, b) = doc_with_frame();
        let mut ed = Edit::new();
        layout_node(&mut d, &mut ed, f);
        assert_eq!(d.get(f).unwrap().size, v2(58.0, 20.0));
        assert_eq!(d.get(a).unwrap().transform.tx, 0.0);
        assert_eq!(d.get(b).unwrap().transform.tx, 28.0);
        // resizing a child re-hugs the parent through relayout_up
        ed.node(&mut d, a).unwrap().size = v2(40.0, 20.0);
        relayout_up(&mut d, &mut ed, a);
        assert_eq!(d.get(f).unwrap().size.x, 78.0);
    }

    #[test]
    fn gap_bound_to_a_variable_follows_the_mode() {
        use vds_doc::{VariableKind, VariableStore, VariableValue};
        let (mut d, f, _, b) = doc_with_frame();
        let mut s = VariableStore::default();
        let c = s.add_collection("Space");
        let light = s.collections[&c].default_mode.clone();
        let dark = s.add_mode(&c, "Wide").unwrap();
        let gap = s.add_variable(&c, "Gap", VariableKind::Number).unwrap();
        s.set_value(&gap, &light, VariableValue::Number(8.0));
        s.set_value(&gap, &dark, VariableValue::Number(20.0));
        d.variables = s.variables;
        d.variable_collections = s.collections;
        d.get_mut(f).unwrap().variables.bindings.insert("itemSpacing".into(), gap);
        let mut ed = Edit::new();
        layout_node(&mut d, &mut ed, f);
        assert_eq!(d.get(b).unwrap().transform.tx, 28.0);
        d.get_mut(f).unwrap().variables.modes.insert(c, dark);
        layout_node(&mut d, &mut ed, f);
        assert_eq!(d.get(b).unwrap().transform.tx, 40.0);
    }

    #[test]
    fn a_hugging_frame_respects_its_own_limits() {
        let (mut d, f, a, _) = doc_with_frame();
        d.get_mut(f).unwrap().layout_child.min_w = Some(100.0);
        d.get_mut(f).unwrap().layout_child.max_h = Some(15.0);
        d.get_mut(a).unwrap().layout_child.horizontal = Sizing::Fill;
        let mut ed = Edit::new();
        layout_node(&mut d, &mut ed, f);
        assert_eq!(d.get(f).unwrap().size, v2(100.0, 15.0));
        assert_eq!(d.get(a).unwrap().size.x, 62.0);
        layout_node(&mut d, &mut ed, f);
        assert_eq!(d.get(f).unwrap().size, v2(100.0, 15.0));
    }

    #[test]
    fn turned_children_take_the_room_they_cover() {
        let (mut d, f, a, b) = doc_with_frame();
        d.get_mut(b).unwrap().transform = Affine::rotate(std::f32::consts::FRAC_PI_2);
        d.get_mut(a).unwrap().transform = Affine::scale(-1.0, 1.0);
        let mut ed = Edit::new();
        layout_node(&mut d, &mut ed, f);
        assert_eq!(d.get(a).unwrap().transform.tx, 20.0);
        assert_eq!(d.get(a).unwrap().size, v2(20.0, 20.0));
        let turned = d.get(b).unwrap();
        assert!((turned.transform.tx - 38.0).abs() < 1e-3 && turned.transform.ty.abs() < 1e-3);
        assert_eq!(turned.size, v2(30.0, 10.0));
        let frame = d.get(f).unwrap().size;
        assert!((frame.x - 38.0).abs() < 1e-3 && (frame.y - 30.0).abs() < 1e-3);
    }

    #[test]
    fn text_wraps_to_the_width_the_layout_gives_it() {
        let (mut d, f, _, _) = doc_with_frame();
        let NodeKind::Frame(p) = &mut d.get_mut(f).unwrap().kind else { panic!() };
        p.auto_layout = Some(AutoLayout { direction: LayoutDirection::Vertical, primary_sizing: Sizing::Hug, ..Default::default() });
        d.get_mut(f).unwrap().size = v2(60.0, 10.0);
        let id = d.alloc_id();
        let mut t = Node::text(id, Rect::default(), "one two three four five six", Default::default());
        let NodeKind::Text(p) = &t.kind else { panic!() };
        t.size = estimate_text_size(p);
        let one_line = t.size.y;
        t.layout_child.horizontal = Sizing::Fill;
        let t = d.insert(f, t).unwrap();
        let mut ed = Edit::new();
        layout_node(&mut d, &mut ed, f);
        let n = d.get(t).unwrap();
        assert_eq!(n.size.x, 60.0);
        assert!(n.size.y >= one_line * 2.0);
        assert!(matches!(&n.kind, NodeKind::Text(t) if t.auto_resize == TextAutoResize::Height));
        assert_eq!(d.get(f).unwrap().size.y, 30.0 + n.size.y);
    }

    #[test]
    fn a_boolean_group_fits_and_scales_like_a_group() {
        let mut d = Document::new("t");
        let page = d.add_page("p");
        let id = d.alloc_id();
        let mut g = Node::new(id, NodeKind::BooleanOp(vds_doc::BooleanOp::Union));
        g.size = v2(20.0, 20.0);
        let g = d.insert(page, g).unwrap();
        let id = d.alloc_id();
        let r = d.insert(g, Node::rectangle(id, Rect::new(0.0, 0.0, 20.0, 20.0))).unwrap();
        let mut ed = Edit::new();
        crate::apply_resize(&mut d, &mut ed, g, v2(40.0, 10.0), Affine::IDENTITY, true);
        assert_eq!(d.get(r).unwrap().size, v2(40.0, 10.0));
        ed.node(&mut d, r).unwrap().transform.tx = 5.0;
        relayout_up(&mut d, &mut ed, r);
        assert_eq!(d.get(g).unwrap().transform.tx, 5.0);
    }

    #[test]
    fn group_fit_follows_children() {
        let mut d = Document::new("t");
        let page = d.add_page("p");
        let gid = d.alloc_id();
        let mut g = Node::new(gid, NodeKind::Group);
        g.size = v2(1.0, 1.0);
        let g = d.insert(page, g).unwrap();
        let rid = d.alloc_id();
        let r = d.insert(g, Node::rectangle(rid, Rect::new(10.0, 20.0, 30.0, 40.0))).unwrap();
        let mut ed = Edit::new();
        fit_group(&mut d, &mut ed, g);
        assert_eq!(d.get(g).unwrap().size, v2(30.0, 40.0));
        assert_eq!(d.get(g).unwrap().transform.tx, 10.0);
        assert_eq!(d.get(r).unwrap().transform.tx, 0.0);
    }

    #[test]
    fn constraints_on_resize() {
        let mut d = Document::new("t");
        let page = d.add_page("p");
        let fid = d.alloc_id();
        let f = d.insert(page, Node::frame(fid, Rect::new(0.0, 0.0, 100.0, 100.0))).unwrap();
        let rid = d.alloc_id();
        let r = d.insert(f, Node::rectangle(rid, Rect::new(80.0, 10.0, 10.0, 10.0))).unwrap();
        {
            let n = d.get_mut(r).unwrap();
            n.constraints.horizontal = Constraint::Max;
            n.constraints.vertical = Constraint::Stretch;
        }
        let mut ed = Edit::new();
        apply_constraints(&mut d, &mut ed, f, v2(100.0, 100.0), v2(150.0, 120.0));
        let n = d.get(r).unwrap();
        assert_eq!(n.transform.tx, 130.0);
        assert_eq!(n.size.y, 30.0);
    }

    #[test]
    fn text_estimate_scales_with_content() {
        let t = |s: &str| TextProps {
            content: s.into(),
            style: Default::default(),
            runs: vec![],
            auto_resize: Default::default(),
            max_lines: None,
            ..Default::default()
        };
        assert!(estimate_text_size(&t("hello world")).x > estimate_text_size(&t("hi")).x);
        assert!(estimate_text_size(&t("a\nb")).y > estimate_text_size(&t("a")).y);
    }

    #[test]
    fn huge_grow_weights_end() {
        let k = |grow: f32| ChildIn { size: v2(10.0, 10.0), main_fill: true, grow, ..Default::default() };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let of = |kids: &[ChildIn]| compute(&AutoLayout::default(), v2(100.0, 50.0), kids).rects.iter().map(|r| r.w).collect::<Vec<_>>();
            tx.send([of(&[k(3e38)]), of(&[k(3e38), k(3e38)]), of(&[k(1e37), k(1e37)]), of(&[k(f32::INFINITY), k(1.0)])]).unwrap();
        });
        let [one, two, less, endless] = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        assert_eq!((one, two, less, endless.len()), (vec![100.0], vec![50.0, 50.0], vec![50.0, 50.0], 2));
    }
}
