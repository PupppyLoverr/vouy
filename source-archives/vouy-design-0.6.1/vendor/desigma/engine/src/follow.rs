//! Keyframes of a layer go along when the layer itself is moved or turned.

use crate::edit::Edit;
use vds_doc::motion::{AnimProperty, AnimValue, base_position, base_rotation_deg};
use vds_doc::{Document, Vec2};

/// Keyframes hold places and angles of their own. When a layer itself is moved or turned they go with it.
pub fn follow(doc: &mut Document, ed: &mut Edit) {
    for id in ed.touched() {
        let (Some(was), Some(n)) = (ed.originals().get(&id), doc.get_mut(id)) else { continue };
        if n.motion.tracks.is_empty() || n.motion != was.motion || (n.transform == was.transform && n.size == was.size) {
            continue;
        }
        let (a, b) = (base_position(was), base_position(n));
        n.motion.move_path(Vec2::new(b.x - a.x, b.y - a.y));
        let turn = base_rotation_deg(n) - base_rotation_deg(was);
        if let Some(t) = n.motion.track_mut(AnimProperty::Rotation).filter(|_| turn.abs() > 1e-3) {
            for k in &mut t.keys {
                if let AnimValue::Scalar(v) = &mut k.value {
                    *v += turn;
                }
            }
        }
    }
}
