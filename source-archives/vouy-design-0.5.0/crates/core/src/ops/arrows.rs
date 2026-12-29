//! Arrows that stay attached to the layers they join.

use vds_doc::{Color, ConnectorEnd, ConnectorProps, Magnet, Paint, TextProps, sync_connector};
pub use vds_doc::{ConnectorCap as ArrowEnd, ConnectorLine as ArrowLine};

use super::media::clean_text;
use super::*;

/// Layers that one call joins.
pub const MAX_JOINED: usize = 200;
const MAX_LABEL: usize = 200;
const LABEL_SIZE: f32 = 14.;
/// The free end of an arrow that starts at a single layer.
const LOOSE: f32 = 160.;

/// What an arrow looks like. `None` keeps what is there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArrowLook {
    pub line: Option<ArrowLine>,
    pub start: Option<ArrowEnd>,
    pub end: Option<ArrowEnd>,
    pub label: Option<String>,
}

/// Where one end of an arrow goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ArrowTo {
    Layer(NodeId),
    /// A point of the page.
    Point(Vec2),
}

impl ArrowLook {
    fn apply(&self, c: &mut ConnectorProps) {
        c.line = self.line.unwrap_or(c.line);
        c.start_cap = self.start.unwrap_or(c.start_cap);
        c.end_cap = self.end.unwrap_or(c.end_cap);
        if let Some(words) = &self.label {
            let words: String = clean_text(words).trim().chars().take(MAX_LABEL).collect();
            c.label = (!words.is_empty()).then(|| {
                let mut text = c.label.take().map(|t| *t).unwrap_or_default();
                text.style.font_size = LABEL_SIZE;
                Box::new(TextProps { content: words, ..text })
            });
        }
    }
}

fn joinable(doc: &Document, id: NodeId) -> EditResult<NodeId> {
    let n = layer(doc, id)?;
    if matches!(n.kind, NodeKind::Connector(_)) {
        return Err(EditError::invalid("An arrow cannot start or end at another arrow."));
    }
    doc.page_of(id).ok_or(EditError::NoLayer(id.0))
}

fn props_mut(n: &mut Node) -> Option<&mut ConnectorProps> {
    match &mut n.kind {
        NodeKind::Connector(c) => Some(c),
        _ => None,
    }
}

impl Editor {
    /// What an arrow is made of, or `None` for other layers.
    pub fn arrow_of(&self, id: NodeId) -> Option<&ConnectorProps> {
        match &self.doc.get(id)?.kind {
            NodeKind::Connector(c) => Some(c),
            _ => None,
        }
    }

    /// Draws an arrow from each layer to the next. A single layer gets one with a loose end.
    pub fn join_layers(&mut self, ids: &[NodeId], look: &ArrowLook) -> EditResult<Vec<NodeId>> {
        if ids.is_empty() || ids.len() > MAX_JOINED {
            return Err(EditError::invalid(format!("Pick from 1 to {MAX_JOINED} layers to join.")));
        }
        let page = joinable(&self.doc, ids[0])?;
        for id in ids {
            if joinable(&self.doc, *id)? != page {
                return Err(EditError::invalid("The layers have to be on one page."));
            }
        }
        if ids.windows(2).any(|w| w[0] == w[1]) {
            return Err(EditError::invalid("An arrow needs two different layers."));
        }
        let loose = || {
            let b = self.bounds_of(ids)?;
            Some(ConnectorEnd::free(Vec2::new(b.x + b.w + LOOSE, b.y + b.h / 2.)))
        };
        let to = |id: NodeId| ConnectorEnd::attached(id, Magnet::Auto);
        let pairs: Vec<(ConnectorEnd, ConnectorEnd)> = match ids {
            [one] => vec![(to(*one), loose().ok_or(EditError::NoLayer(one.0))?)],
            _ => ids.windows(2).map(|w| (to(w[0]), to(w[1]))).collect(),
        };
        let ink = if self.doc.get(page).is_some_and(is_dark) { Color::rgb(0xE6, 0xE6, 0xE6) } else { Color::rgb(0x1E, 0x1E, 0x1E) };
        let (made, _) = self.transact(|doc, tx| {
            let mut made = Vec::new();
            for (start, end) in pairs {
                let mut props = ConnectorProps { start, end, ..Default::default() };
                look.apply(&mut props);
                let mut n = Node::connector(doc.alloc_id(), props);
                n.name = "Arrow".into();
                n.stroke.paints = vec![Paint::solid(ink)];
                let at = doc.get(page).map_or(0, |p| p.children.len());
                let id = insert_subtree(doc, tx, page, at, vec![n])?;
                place(doc, tx, id);
                made.push(id);
            }
            Ok(made)
        })?;
        self.select(made.iter().copied());
        Ok(made)
    }

    /// Changes the arrows among `ids`.
    pub fn restyle_arrows(&mut self, ids: &[NodeId], look: &ArrowLook) -> EditResult {
        self.edit_arrows(ids, |c| look.apply(c))
    }

    /// Lets arrows point the other way.
    pub fn turn_arrows(&mut self, ids: &[NodeId]) -> EditResult {
        self.edit_arrows(ids, |c| std::mem::swap(&mut c.start, &mut c.end))
    }

    /// Moves one end of an arrow to a layer or to a point of its page.
    pub fn move_arrow_end(&mut self, id: NodeId, start: bool, to: ArrowTo) -> EditResult {
        let to = self.arrow_end(id, start, to)?;
        self.edit_arrows(&[id], |c| *(if start { &mut c.start } else { &mut c.end }) = to)
    }

    /// Like [`Editor::move_arrow_end`], as a preview.
    pub fn preview_arrow_end(&mut self, id: NodeId, start: bool, to: ArrowTo) -> EditResult {
        let to = self.arrow_end(id, start, to)?;
        self.preview(|doc, ed| {
            if let Some(c) = ed.node(doc, id).and_then(props_mut) {
                *(if start { &mut c.start } else { &mut c.end }) = to;
            }
        });
        Ok(())
    }

    fn arrow_end(&self, id: NodeId, start: bool, to: ArrowTo) -> EditResult<ConnectorEnd> {
        let to = match to {
            ArrowTo::Point(p) if !(p.x.is_finite() && p.y.is_finite()) => return Err(EditError::invalid("The point is not finite.")),
            ArrowTo::Point(p) => {
                let parent = layer(&self.doc, id)?.parent.unwrap_or(id);
                let inverse = self.doc.world_transform(parent).invert().unwrap_or(Affine::IDENTITY);
                ConnectorEnd::free(inverse.apply(p))
            }
            ArrowTo::Layer(layer) if joinable(&self.doc, layer)? != joinable_page(&self.doc, id)? => {
                return Err(EditError::invalid("The layers have to be on one page."));
            }
            ArrowTo::Layer(layer) => ConnectorEnd::attached(layer, Magnet::Auto),
        };
        let other = self.arrow_of(id).map(|c| if start { c.end } else { c.start });
        if to.node.is_some() && other.is_some_and(|o| o.node == to.node) {
            return Err(EditError::invalid("An arrow needs two different layers."));
        }
        Ok(to)
    }

    fn edit_arrows(&mut self, ids: &[NodeId], f: impl Fn(&mut ConnectorProps)) -> EditResult {
        check_layers(&self.doc, ids)?;
        let arrows: Vec<NodeId> = ids.iter().copied().filter(|id| self.arrow_of(*id).is_some()).collect();
        if arrows.is_empty() {
            return Err(EditError::invalid("None of these layers is an arrow that joins layers."));
        }
        self.transact(|doc, tx| {
            for id in &arrows {
                if let Some(c) = tx.ed.node(doc, *id).and_then(props_mut) {
                    f(c);
                }
                place(doc, tx, *id);
            }
            Ok(())
        })
        .map(|_| ())
    }
}

fn joinable_page(doc: &Document, id: NodeId) -> EditResult<NodeId> {
    doc.page_of(id).ok_or(EditError::NoLayer(id.0))
}

fn is_dark(page: &Node) -> bool {
    matches!(page.kind, NodeKind::Page { background: c } if super::colors::contrast(c, Color::BLACK) < super::colors::contrast(c, Color::WHITE))
}

/// Puts the box of an arrow around its line.
fn place(doc: &mut Document, tx: &mut Tx, id: NodeId) {
    if tx.ed.node(doc, id).is_some() {
        sync_connector(doc, id);
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;

    fn boxes(e: &mut Editor) -> [NodeId; 3] {
        [0., 200., 400.].map(|x| {
            let page = e.page();
            rect(e, page, x, x / 4., 100., 60.)
        })
    }

    fn ends(e: &Editor, id: NodeId) -> (Vec2, Vec2) {
        let c = e.arrow_of(id).unwrap();
        (c.start.point, c.end.point)
    }

    #[test]
    fn arrows_join_and_follow() {
        let mut e = editor();
        let [a, b, c] = boxes(&mut e);
        let made = one_step(&mut e, |e| e.join_layers(&[a, b, c], &ArrowLook::default()).unwrap());
        assert_eq!(made.len(), 2);
        assert_eq!(e.selection(), made);
        assert_eq!(ends(&e, made[0]), (Vec2::new(100., 30.), Vec2::new(200., 80.)));
        one_step(&mut e, |e| e.edit_nodes(&[b], |n| n.transform.ty += 300.).unwrap());
        assert_eq!(ends(&e, made[0]).1.y, 350., "the arrow goes to the side that faces the start");
        let n = e.node(made[0]).unwrap();
        assert!(n.transform.ty + n.size.y >= 350.);
        e.undo().unwrap();
        assert_eq!(ends(&e, made[0]).1, Vec2::new(200., 80.));
    }

    #[test]
    fn looks_labels_and_ends_change() {
        let mut e = editor();
        let [a, b, c] = boxes(&mut e);
        let id = e.join_layers(&[a, b], &ArrowLook::default()).unwrap()[0];
        let look = ArrowLook { line: Some(ArrowLine::Curved), start: Some(ArrowEnd::Circle), end: None, label: Some(" Sign in\u{0} ".into()) };
        one_step(&mut e, |e| e.restyle_arrows(&[id], &look).unwrap());
        let now = e.arrow_of(id).unwrap();
        assert_eq!((now.line, now.start_cap, now.end_cap), (ArrowLine::Curved, ArrowEnd::Circle, ArrowEnd::Arrow));
        assert_eq!(now.label.as_ref().unwrap().content, "Sign in");
        one_step(&mut e, |e| e.turn_arrows(&[id]).unwrap());
        assert_eq!(e.arrow_of(id).unwrap().start.node, Some(b));
        one_step(&mut e, |e| e.move_arrow_end(id, false, ArrowTo::Layer(c)).unwrap());
        one_step(&mut e, |e| e.move_arrow_end(id, true, ArrowTo::Point(Vec2::new(-50., 9.))).unwrap());
        assert_eq!(ends(&e, id).0, Vec2::new(-50., 9.));
        refused(&mut e, |e| e.move_arrow_end(id, true, ArrowTo::Layer(c)));
        refused(&mut e, |e| e.move_arrow_end(id, true, ArrowTo::Layer(id)));
        refused(&mut e, |e| e.move_arrow_end(id, true, ArrowTo::Point(Vec2::new(f32::NAN, 0.))));
        refused(&mut e, |e| e.turn_arrows(&[a]));
        refused(&mut e, |e| e.join_layers(&[a, a], &ArrowLook::default()));
        refused(&mut e, |e| e.join_layers(&[a, id], &ArrowLook::default()));
    }

    #[test]
    fn copies_of_joined_layers_are_joined_to_each_other() {
        let mut e = editor();
        let [a, b, _] = boxes(&mut e);
        let id = e.join_layers(&[a, b], &ArrowLook::default()).unwrap()[0];
        let page = e.duplicate_page(e.page()).unwrap();
        let arrow = e.doc.get(page).unwrap().children.iter().copied().find(|c| e.arrow_of(*c).is_some()).unwrap();
        let ends = e.arrow_of(arrow).unwrap();
        assert!(arrow != id && ends.start.node != Some(a) && e.doc.page_of(ends.start.node.unwrap()) == Some(page));
        let bytes = crate::file::encode(&e.doc).unwrap();
        assert_eq!(crate::file::decode(&bytes).unwrap().get(arrow), e.doc.get(arrow));
    }

    #[test]
    fn an_arrow_outlives_its_layer() {
        let mut e = editor();
        let [a, b, _] = boxes(&mut e);
        let id = e.join_layers(&[a, b], &ArrowLook::default()).unwrap()[0];
        let before = ends(&e, id);
        e.delete(&[b]).unwrap();
        assert_eq!(ends(&e, id), before);
        assert!(crate::file::encode(&e.doc).is_ok());
    }
}
