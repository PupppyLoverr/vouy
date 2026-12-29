//! Gives the frames of a draft auto layouts where that moves nothing: a whole frame that already is
//! a row or a column, and runs of like layers with even gaps inside one.

use vds_doc::{AutoLayout, NodeId, NodeKind, Rect};

use crate::editor::{EditResult, Editor};

/// The frame and all frames in it, the innermost first.
fn frames(e: &Editor, id: NodeId, out: &mut Vec<NodeId>) {
    let Some(n) = e.doc.get(id) else { return };
    n.children.iter().for_each(|c| frames(e, *c, out));
    if matches!(n.kind, NodeKind::Frame(_)) {
        out.push(id);
    }
}

fn boxes(e: &Editor, ids: &[NodeId]) -> Vec<Rect> {
    ids.iter().filter_map(|id| e.bounds(*id)).collect()
}

fn still(a: &[Rect], b: &[Rect]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a.x - b.x).abs() < 0.5 && (a.y - b.y).abs() < 0.5 && (a.w - b.w).abs() < 0.5 && (a.h - b.h).abs() < 0.5)
}

fn apart(a: &Rect, b: &Rect) -> bool {
    a.x + a.w <= b.x + 0.5 || b.x + b.w <= a.x + 0.5 || a.y + a.h <= b.y + 0.5 || b.y + b.h <= a.y + 0.5
}

/// Three or more layers side by side or below each other, with the same size across and even gaps.
fn runs(all: &[(NodeId, Rect)], row: bool) -> Vec<Vec<NodeId>> {
    let along = |r: &Rect| if row { (r.x, r.w) } else { (r.y, r.h) };
    let across = |r: &Rect| if row { (r.y, r.h) } else { (r.x, r.w) };
    let mut sorted = all.to_vec();
    sorted.sort_by(|a, b| (across(&a.1).0, along(&a.1).0).partial_cmp(&(across(&b.1).0, along(&b.1).0)).unwrap_or(std::cmp::Ordering::Equal));
    let mut out: Vec<Vec<(NodeId, Rect)>> = Vec::new();
    for (id, r) in sorted {
        let fits = out.iter_mut().find(|run| {
            let (first, last) = (run[0].1, run[run.len() - 1].1);
            let same = (across(&r).0 - across(&first).0).abs() <= 1. && (across(&r).1 - across(&first).1).abs() <= 1.;
            let gap = along(&r).0 - along(&last).0 - along(&last).1;
            let even = run.len() < 2 || (gap - (along(&run[1].1).0 - along(&first).0 - along(&first).1)).abs() <= 1.;
            same && even && gap >= -0.5 && gap <= 3. * along(&last).1.max(24.)
        });
        match fits {
            Some(run) => run.push((id, r)),
            None => out.push(vec![(id, r)]),
        }
    }
    out.into_iter().filter(|r| r.len() >= 3).map(|r| r.into_iter().map(|x| x.0).collect()).collect()
}

/// Returns the number of auto layouts.
pub fn arrange(e: &mut Editor, root: NodeId) -> EditResult<usize> {
    let mut list = Vec::new();
    frames(e, root, &mut list);
    let mut made = 0;
    let mut trial = Editor::open(e.doc.clone());
    for frame in list {
        let children = trial.doc.get(frame).map(|n| n.children.clone()).unwrap_or_default();
        let shown: Vec<NodeId> = children.iter().copied().filter(|c| trial.doc.get(*c).is_some_and(|n| n.visible)).collect();
        if shown.len() < 2 {
            continue;
        }
        let before = boxes(&trial, &shown);
        let free = before.iter().enumerate().all(|(i, a)| before.iter().skip(i + 1).all(|b| apart(a, b)));
        if free && shown.len() == children.len() && trial.set_auto_layout(frame, Some(AutoLayout::default())).is_ok() {
            if still(&before, &boxes(&trial, &shown)) {
                e.set_auto_layout(frame, Some(AutoLayout::default()))?;
                made += 1;
                continue;
            }
            let _ = trial.undo();
        }
        let list: Vec<(NodeId, Rect)> = shown.iter().copied().zip(before.iter().copied()).collect();
        let mut taken: Vec<NodeId> = Vec::new();
        for row in [true, false] {
            for run in runs(&list, row) {
                if run.iter().any(|id| taken.contains(id)) {
                    continue;
                }
                let inside = boxes(&trial, &run);
                let around = inside.iter().skip(1).fold(inside[0], |a, b| {
                    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
                    Rect::new(x, y, (a.x + a.w).max(b.x + b.w) - x, (a.y + a.h).max(b.y + b.h) - y)
                });
                // Nothing else may lie in the new frame, or the stacking could change.
                if list.iter().any(|(id, r)| !run.contains(id) && !apart(r, &around)) {
                    continue;
                }
                let Ok(_) = trial.wrap_in_auto_layout(&run) else { continue };
                if still(&inside, &boxes(&trial, &run)) {
                    let group = e.wrap_in_auto_layout(&run)?;
                    e.rename(group, if row { "Row" } else { "Column" })?;
                    taken.extend(&run);
                    made += 1;
                } else {
                    let _ = trial.undo();
                }
            }
        }
    }
    Ok(made)
}
