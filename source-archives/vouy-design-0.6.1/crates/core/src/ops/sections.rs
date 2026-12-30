//! Sections: named areas of a page that keep frames together.

use vds_doc::{Color, Paint, Stroke};

use super::layers::wrap;
use super::*;

/// The room around the layers in a new section.
const ROOM: f32 = 80.;

impl Editor {
    /// Puts layers that lie on the page or in a section into a new section with room around them.
    pub fn section_around(&mut self, ids: &[NodeId]) -> EditResult<NodeId> {
        for id in ids {
            let parent = layer(&self.doc, *id)?.parent.and_then(|p| self.doc.get(p));
            if !parent.is_some_and(|p| matches!(p.kind, NodeKind::Page { .. } | NodeKind::Section)) {
                return Err(EditError::invalid("A section holds layers that lie on the page, not inside a frame."));
            }
        }
        self.create_one(|doc, tx| {
            let id = wrap(doc, tx, ids, NodeKind::Section)?;
            let kids = get(doc, id)?.children.clone();
            if let Some(n) = tx.ed.node(doc, id) {
                n.transform = n.transform * Affine::translate(-ROOM, -ROOM);
                n.size = Vec2::new(n.size.x + 2. * ROOM, n.size.y + 2. * ROOM);
                n.fills = vec![Paint::solid(Color::rgb(0x80, 0x80, 0x80).with_alpha(0.08))];
                n.stroke = Stroke { paints: vec![Paint::solid(Color::rgb(0x80, 0x80, 0x80).with_alpha(0.3))], weight: 1., ..Default::default() };
            }
            for kid in kids {
                if let Some(n) = tx.ed.node(doc, kid) {
                    n.transform = Affine::translate(ROOM, ROOM) * n.transform;
                }
            }
            Ok(id)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;

    #[test]
    fn a_section_keeps_what_it_holds_in_place() {
        let mut e = editor();
        let page = e.page();
        let (a, b) = (frame(&mut e, page, 0., 0., 100., 100.), frame(&mut e, page, 300., 50., 100., 100.));
        let inner = rect(&mut e, a, 10., 10., 20., 20.);
        let id = one_step(&mut e, |e| e.section_around(&[a, b]).unwrap());
        assert_eq!(e.selection(), [id]);
        assert_eq!(world(&e, id), [-80., -80., 560., 310.]);
        assert_eq!((world(&e, b), world(&e, inner)), ([300., 50., 100., 100.], [10., 10., 20., 20.]));
        assert_eq!(e.node(id).unwrap().name, "Section 1");
        one_step(&mut e, |e| e.place(&[id], crate::ops::Placement { w: Some(900.), ..Default::default() }).unwrap());
        assert_eq!(world(&e, b), [300., 50., 100., 100.], "a larger section does not stretch frames");
        refused(&mut e, |e| e.section_around(&[inner]));
        refused(&mut e, |e| e.section_around(&[]));
        one_step(&mut e, |e| e.ungroup(&[id]).unwrap());
        assert_eq!((children(&e, page), world(&e, b)), (vec![a, b], [300., 50., 100., 100.]));
    }

    #[test]
    fn arrows_inside_a_section_follow() {
        let mut e = editor();
        let page = e.page();
        let (a, b) = (frame(&mut e, page, 0., 0., 100., 100.), frame(&mut e, page, 300., 0., 100., 100.));
        let arrow = e.join_layers(&[a, b], &Default::default()).unwrap()[0];
        let before = world(&e, arrow);
        let id = e.section_around(&[a, b, arrow]).unwrap();
        assert_eq!(world(&e, arrow), before);
        e.nudge(&[id], 50., 0.).unwrap();
        assert_eq!(world(&e, arrow)[0], before[0] + 50.);
        e.nudge(&[b], 0., 100.).unwrap();
        assert!(world(&e, arrow)[3] > before[3] + 90.);
    }
}
