//! Settings of whole text layers: lists, trim, truncation, case and OpenType features.

use vds_doc::{LeadingTrim, ListItem, ListKind, TextAutoResize, TextCase, TextDirection, TextProps, TextStyle};
use vds_render::font_features;

use super::*;
use crate::editor::{EditError, EditResult, Editor, edit_each};

const MAX_LINES: u32 = 10_000;

/// One change of text layers, for [`Editor::set_type`].
#[derive(Clone, Debug, PartialEq)]
pub enum TypeChange {
    /// Makes every paragraph an item of a list, or none. Items keep their level.
    List(Option<ListKind>),
    /// Cuts the box at the height of the capitals and at the baseline.
    Trim(LeadingTrim),
    /// The way the paragraphs run, or for each what its first letter says.
    Direction(TextDirection),
    /// Ends the text with an ellipsis after this many lines. The box gets the
    /// height of the lines. `None` shows all of it.
    MaxLines(Option<u32>),
    Case(TextCase),
    /// Switches an OpenType feature by its tag, as `("tnum", Some(1))`. `None` leaves it to the font.
    Feature(String, Option<u32>),
}

/// An OpenType feature of the font of a text layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Feature {
    pub tag: String,
    pub name: String,
    /// What the text sets, `None` when it is left to the font.
    pub value: Option<u32>,
}

impl Editor {
    /// Makes the change on every text among the layers as one undo step.
    pub fn set_type(&mut self, ids: &[NodeId], change: &TypeChange) -> EditResult<bool> {
        let ids = self.texts(ids, change)?;
        self.edit_nodes(&ids, |n| apply(n, change))
    }

    /// Shows the change while a value is dragged. End with [`Editor::commit_live`] or [`Editor::cancel_live`].
    pub fn preview_type(&mut self, ids: &[NodeId], change: &TypeChange) -> EditResult {
        let ids = self.texts(ids, change)?;
        self.preview(|doc, ed| edit_each(doc, ed, &ids, &mut |n| apply(n, change)));
        Ok(())
    }

    /// The features that the font of a text layer has and a person may choose.
    /// Those that shaping needs are left out.
    pub fn text_features(&self, id: NodeId) -> Vec<Feature> {
        let Some(NodeKind::Text(t)) = self.doc.get(id).map(|n| &n.kind) else { return Vec::new() };
        let s = &t.style;
        let value = |tag: &str| s.features.iter().find(|(t, _)| t == tag).map(|(_, v)| *v);
        font_features(&s.font_family, s.font_weight, s.italic)
            .into_iter()
            .filter_map(|tag| feature_name(&tag).map(|name| Feature { value: value(&tag), name, tag }))
            .collect()
    }

    fn texts(&self, ids: &[NodeId], change: &TypeChange) -> EditResult<Vec<NodeId>> {
        let sound = match change {
            TypeChange::MaxLines(Some(n)) => (1..=MAX_LINES).contains(n),
            TypeChange::Feature(tag, value) => tag.len() == 4 && tag.bytes().all(|b| b.is_ascii_alphanumeric()) && value.is_none_or(|v| v <= 99),
            _ => true,
        };
        if !sound {
            return Err(EditError::invalid("That value is out of range."));
        }
        check_layers(&self.doc, ids)?;
        let texts: Vec<NodeId> = ids.iter().copied().filter(|id| self.doc.get(*id).is_some_and(|n| matches!(n.kind, NodeKind::Text(_)))).collect();
        if texts.is_empty() { Err(EditError::invalid("Select one or more texts.")) } else { Ok(texts) }
    }
}

fn apply(n: &mut Node, change: &TypeChange) {
    let width = n.size.x;
    let NodeKind::Text(t) = &mut n.kind else { return };
    match change {
        TypeChange::List(kind) => {
            let lists: Vec<Option<ListItem>> =
                t.paragraph_lists().iter().map(|old| kind.map(|kind| ListItem { kind, level: old.map_or(0, |o| o.level) })).collect();
            t.set_paragraph_lists(&lists);
        }
        TypeChange::Trim(trim) => t.paragraph.leading_trim = *trim,
        TypeChange::Direction(way) => t.direction = *way,
        TypeChange::MaxLines(None) => {
            t.max_lines = None;
            if t.auto_resize == TextAutoResize::Truncate {
                t.auto_resize = TextAutoResize::Height;
            }
        }
        TypeChange::MaxLines(Some(lines)) => {
            (t.max_lines, t.auto_resize) = (Some(*lines), TextAutoResize::Truncate);
            if let Some(height) = height_of_lines(t, width, *lines) {
                n.size.y = height;
            }
        }
        TypeChange::Case(case) => each_style(t, |s| s.case = *case),
        TypeChange::Feature(tag, value) => each_style(t, |s| {
            s.features.retain(|(t, _)| t != tag);
            s.features.extend(value.map(|v| (tag.clone(), v)));
        }),
    }
}

fn each_style(t: &mut TextProps, f: impl Fn(&mut TextStyle)) {
    f(&mut t.style);
    t.runs.iter_mut().for_each(|r| f(&mut r.style));
}

/// The height the box needs for the first `lines` lines.
fn height_of_lines(t: &TextProps, width: f32, lines: u32) -> Option<f32> {
    let g = vds_engine::textmeasure::geometry(t, Vec2::new(width, 0.));
    let last = g.lines.get((lines as usize).min(g.lines.len()).checked_sub(1)?)?;
    let bottom = last.top + last.height;
    (bottom.is_finite() && bottom > 0.).then_some(bottom)
}

/// What to call a feature, or `None` when it is not a matter of taste.
fn feature_name(tag: &str) -> Option<String> {
    let number = |prefix: &str| tag.strip_prefix(prefix).and_then(|n| n.parse::<u32>().ok());
    if let Some(n) = number("ss") {
        return Some(format!("Stylistic set {n}"));
    }
    if let Some(n) = number("cv") {
        return Some(format!("Character variant {n}"));
    }
    let name = match tag {
        "liga" => "Ligatures",
        "dlig" => "Rare ligatures",
        "hlig" => "Old ligatures",
        "calt" => "Contextual forms",
        "kern" => "Kerning",
        "smcp" => "Small capitals",
        "c2sc" => "Small capitals from capitals",
        "case" => "Forms for capitals",
        "tnum" => "Figures of equal width",
        "pnum" => "Figures of natural width",
        "lnum" => "Lining figures",
        "onum" => "Old style figures",
        "zero" => "Slashed zero",
        "frac" => "Fractions",
        "ordn" => "Ordinals",
        "sups" => "Superscript",
        "subs" => "Subscript",
        "sinf" => "Scientific inferiors",
        "swsh" => "Swashes",
        "salt" => "Other forms",
        "titl" => "Titling",
        _ => return None,
    };
    Some(name.into())
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;

    fn props(e: &Editor, id: NodeId) -> TextProps {
        match &e.node(id).unwrap().kind {
            NodeKind::Text(t) => t.clone(),
            _ => panic!(),
        }
    }

    #[test]
    fn lists_come_and_go() {
        let mut e = editor();
        let page = e.page();
        let id = text(&mut e, page, "One\nTwo\n\nThree");
        let was = e.node(id).unwrap().size;
        one_step(&mut e, |e| e.set_type(&[id], &TypeChange::List(Some(ListKind::Numbered))).unwrap());
        let lists = props(&e, id).paragraph_lists();
        assert!(lists.len() == 4 && lists.iter().all(|l| l.is_some_and(|l| l.kind == ListKind::Numbered && l.level == 0)));
        assert!(e.node(id).unwrap().size.x > was.x);
        e.set_type(&[id], &TypeChange::List(None)).unwrap();
        assert!(!props(&e, id).has_lists());
        assert_eq!(e.node(id).unwrap().size, was);
    }

    #[test]
    fn a_text_gets_a_direction() {
        let mut e = editor();
        let page = e.page();
        let id = text(&mut e, page, "One");
        one_step(&mut e, |e| e.set_type(&[id], &TypeChange::Direction(TextDirection::Rtl)).unwrap());
        assert_eq!(props(&e, id).direction, TextDirection::Rtl);
    }

    #[test]
    fn trim_case_and_lines() {
        let mut e = editor();
        let page = e.page();
        let id = text(&mut e, page, "one two three four five six seven eight nine ten eleven twelve");
        e.edit_nodes(&[id], |n| {
            n.size.x = 80.;
            if let NodeKind::Text(t) = &mut n.kind {
                t.auto_resize = TextAutoResize::Height;
            }
        })
        .unwrap();
        let tall = e.node(id).unwrap().size.y;
        one_step(&mut e, |e| e.set_type(&[id], &TypeChange::Trim(LeadingTrim::CapHeight)).unwrap());
        assert!(e.node(id).unwrap().size.y < tall);
        e.set_type(&[id], &TypeChange::Trim(LeadingTrim::None)).unwrap();
        one_step(&mut e, |e| e.set_type(&[id], &TypeChange::MaxLines(Some(2))).unwrap());
        let short = e.node(id).unwrap().size.y;
        assert!(short < tall / 2. && short > 20., "{short} {tall}");
        assert_eq!((props(&e, id).max_lines, props(&e, id).auto_resize), (Some(2), TextAutoResize::Truncate));
        e.set_type(&[id], &TypeChange::MaxLines(None)).unwrap();
        assert_eq!(e.node(id).unwrap().size.y, tall);
        one_step(&mut e, |e| {
            for case in [TextCase::Upper, TextCase::Title, TextCase::SmallCaps] {
                e.preview_type(&[id], &TypeChange::Case(case)).unwrap();
            }
            e.commit_live()
        });
        assert_eq!(props(&e, id).style.case, TextCase::SmallCaps);
    }

    #[test]
    fn features_of_the_font() {
        let mut e = editor();
        let page = e.page();
        let id = text(&mut e, page, "1111");
        let all = e.text_features(id);
        assert!(all.iter().any(|f| f.tag == "tnum" && f.value.is_none()), "{all:?}");
        assert!(all.iter().all(|f| f.tag != "mark"));
        let was = e.node(id).unwrap().size.x;
        one_step(&mut e, |e| e.set_type(&[id], &TypeChange::Feature("tnum".into(), Some(1))).unwrap());
        assert!(e.node(id).unwrap().size.x > was + 1.);
        assert!(e.text_features(id).iter().any(|f| f.tag == "tnum" && f.value == Some(1)));
        e.set_type(&[id], &TypeChange::Feature("tnum".into(), None)).unwrap();
        assert!(props(&e, id).style.features.is_empty());
        let r = rect(&mut e, page, 0., 0., 5., 5.);
        refused(&mut e, |e| e.set_type(&[r], &TypeChange::Case(TextCase::Upper)));
        for bad in [TypeChange::Feature("toolong".into(), None), TypeChange::Feature("t\0um".into(), Some(1)), TypeChange::MaxLines(Some(0))] {
            refused(&mut e, |e| e.set_type(&[id], &bad));
        }
        assert!(e.text_features(r).is_empty());
    }
}
