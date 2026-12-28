//! Whether an edit can be seen at a frame.

use std::sync::Arc;
use vv_core::{Clip, Content, MaskShape, NodeKind, Project, Sequence, Track};
use vv_render::effects::needs_time;

/// Clips this close to a frame can show in its picture: a moving camera is asked for the frame before.
const NEAR: i64 = 2;

/// True when both states of a film surely give the same picture of the active sequence at `frame`. False when they do not,
/// or when only drawing them would tell. It compares what the edits share, so it costs next to nothing.
pub fn same_at(a: &Project, b: &Project, frame: i64) -> bool {
    if std::ptr::eq(a, b) {
        return true;
    }
    let (s, t) = (a.active(), b.active());
    if s.id != t.id || s.settings != t.settings || !all(&a.media, &b.media, Arc::ptr_eq) || !all(&a.multicams, &b.multicams, Arc::ptr_eq) {
        return false;
    }
    // The film shows other sequences as well.
    let others = |p: &'_ Project| p.sequences.iter().filter(|x| x.id != s.id).cloned().collect::<Vec<_>>();
    if !all(&others(a), &others(b), |x, y| Arc::ptr_eq(x, y) || alike(x, y)) {
        return false;
    }
    let (x, y): (Vec<_>, Vec<_>) = (s.visible_tracks().collect(), t.visible_tracks().collect());
    if x.iter().any(|t| shown(t, frame).into_iter().any(looks_away)) {
        return alike(s, t);
    }
    all(&x, &y, |x, y| Arc::ptr_eq(x, y) || shows_same(x, y, frame))
}

fn all<T>(a: &[T], b: &[T], same: impl Fn(&T, &T) -> bool) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
}

/// Everything that is drawn and heard of a sequence is the same.
fn alike(a: &Sequence, b: &Sequence) -> bool {
    let track = |x: &Arc<Track>, y: &Arc<Track>| {
        let flags = |t: &Track| (t.id, t.kind, t.hidden, t.solo, t.muted);
        Arc::ptr_eq(x, y) || flags(x) == flags(y) && x.style == y.style && x.channel == y.channel && x.transitions == y.transitions && all(&x.clips, &y.clips, Arc::ptr_eq)
    };
    a.id == b.id && a.settings == b.settings && a.master == b.master && all(&a.tracks, &b.tracks, track)
}

/// The clips of a track that the picture at a frame may be drawn from. The two sides of a transition can lie further away.
fn shown(t: &Track, frame: i64) -> Vec<&Arc<Clip>> {
    let from = t.clips.partition_point(|c| c.end() <= frame - NEAR);
    let mut out: Vec<_> = t.clips[from..].iter().take_while(|c| c.start < frame + NEAR).collect();
    if let Some((x, _)) = t.transition_at(frame) {
        out.extend(t.clips.iter().filter(|c| [x.left, x.right].contains(&Some(c.id))));
    }
    out
}

fn shows_same(a: &Track, b: &Track, frame: i64) -> bool {
    let mix = |t: &Track| t.transition_at(frame).map(|(x, _)| (x.clone(), t.transition_span(x)));
    (a.id, a.kind) == (b.id, b.kind) && a.style == b.style && all(&shown(a, frame), &shown(b, frame), |x, y| Arc::ptr_eq(x, y)) && mix(a) == mix(b)
}

/// The picture of this clip follows from more than what lies at the frame: other clips, other moments, or the sound.
fn looks_away(c: &Arc<Clip>) -> bool {
    let below = matches!(c.content, Content::Adjustment);
    let hears = |kind: &str| kind == "waveform";
    c.parent.is_some()
        || matches!(&c.content, Content::Generator { kind } if hears(kind))
        || below && (c.speed != Default::default() || c.effects.iter().any(|e| needs_time(&e.kind)))
        || c.masks.iter().any(|m| matches!(m.shape, MaskShape::Matte { .. }))
        || c.graph.as_ref().is_some_and(|g| {
            g.nodes.iter().any(|n| match &n.kind {
                NodeKind::Effect(k) => below && needs_time(k),
                NodeKind::Generator(k) => hears(k),
                _ => false,
            })
        })
}
