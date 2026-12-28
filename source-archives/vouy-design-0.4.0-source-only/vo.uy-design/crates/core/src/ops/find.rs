//! Finding and replacing text and names, selecting layers that are alike, and renaming many at once.

use vds_doc::find::{self, MatchCriteria, Matcher, Scope};
use vds_doc::{Document, Node, NodeId};
use vds_engine::layout;

pub use vds_doc::find::{FindOptions, Match, MatchField};

use super::layers::rename_layer;
use super::*;
use crate::editor::{EditError, EditResult, Editor, refit_text};

/// Longer texts are slow to lay out.
const MAX_RESULT: usize = 4_000_000;
const MAX_NAME: usize = 1_000;

/// What to look for, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FindQuery {
    pub text: String,
    pub options: FindOptions,
    pub scope: Scope,
    pub in_texts: bool,
    pub in_names: bool,
}

impl FindQuery {
    /// Looks in the texts and names of one page.
    pub fn on_page(text: &str, page: NodeId) -> Self {
        Self { text: text.into(), options: FindOptions::default(), scope: Scope::Page(page), in_texts: true, in_names: true }
    }
}

/// What makes layers count as alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Same {
    Fill,
    Stroke,
    Effect,
    /// Font family, weight and size.
    Font,
    /// A shared style.
    Style,
    /// Instances of the same main component.
    Component,
    Kind,
    Name,
    /// Kind, fill, stroke, effects, corners, opacity and styles.
    Look,
}

/// New names for many layers.
///
/// `to` is the new name, or with a `find` what replaces the part that was found. In it, `{name}` is
/// the old name and `{n}` a number that counts up, `{N}` one that counts down; `{nnn}` has at least
/// three digits. With a regular expression `$1` is its first group.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rename {
    pub find: String,
    pub options: FindOptions,
    pub to: String,
    /// The lowest number.
    pub start: u32,
}

impl Editor {
    /// Every place the query matches, topmost layer first. Nothing for an empty query, an error for
    /// a regular expression that is not valid.
    pub fn find(&self, q: &FindQuery) -> EditResult<Vec<Match>> {
        find_in(&self.doc, q)
    }

    /// Replaces one match, or all of them, and returns how many. In regular expressions `$1` is the
    /// first group. The document is searched again, so a match that is out of date is refused.
    pub fn replace(&mut self, q: &FindQuery, only: Option<&Match>, with: &str) -> EditResult<usize> {
        let (count, _) = self.transact(|doc, tx| {
            let mut found = find_in(doc, q)?;
            if let Some(only) = only {
                found.retain(|m| m == only);
                if found.is_empty() {
                    return Err(EditError::invalid("That text has changed. Search again."));
                }
            }
            let Command::Batch(updates) = find::replace(doc, &found, with) else { return Ok(0) };
            let mut size = 0;
            for update in updates {
                let Command::Update { node } = update else { continue };
                size += node.name.len() + node.kind.any_text().map_or(0, |t| t.content.len());
                if size > MAX_RESULT {
                    return Err(EditError::invalid("The text would become too long."));
                }
                let id = node.id;
                if get(doc, id)?.name != node.name {
                    rename_layer(doc, tx, id, &node.name)?;
                }
                if let Some(n) = tx.ed.node(doc, id)
                    && n.kind != node.kind
                {
                    n.kind = node.kind;
                    refit_text(doc, &mut tx.ed, id);
                    layout::relayout_around(doc, &mut tx.ed, id);
                }
            }
            Ok(found.len())
        })?;
        Ok(count)
    }

    /// Selects the layers of this page that are like one of the selected ones, which stay selected.
    /// Hidden and locked layers are left out. Returns how many are selected.
    pub fn select_same(&mut self, same: Same) -> usize {
        let page = self.page();
        let mut out = Vec::new();
        let mut seen: HashSet<NodeId> = HashSet::new();
        for id in self.selection() {
            let criteria = match same {
                Same::Fill => MatchCriteria::Fill,
                Same::Stroke => MatchCriteria::Stroke,
                Same::Effect => MatchCriteria::Effect,
                Same::Font => MatchCriteria::Font,
                Same::Component => MatchCriteria::Instance,
                Same::Kind => MatchCriteria::Type,
                Same::Name => MatchCriteria::Name,
                Same::Look => MatchCriteria::Properties,
                Same::Style => {
                    let refs = self.doc.get(*id).map(|n| &n.style_refs);
                    let shares = |n: &Node| refs.is_some_and(|r| r.iter().any(|(slot, key)| n.style_refs.get(slot) == Some(key)));
                    out.push(*id);
                    self.doc.walk(page, |n, _| out.extend(shares(n).then_some(n.id)));
                    continue;
                }
            };
            // A layer that is already in was compared with one just like it.
            if seen.contains(id) {
                continue;
            }
            let found = find::select_matching(&self.doc, *id, criteria);
            seen.extend(&found);
            out.extend(found);
        }
        let chosen: HashSet<NodeId> = self.selection().iter().copied().collect();
        out.retain(|id| chosen.contains(id) || (self.is_shown(*id) && !self.is_locked(*id)));
        self.pick(out)
    }

    /// Selects every layer next to the selected ones, or all on the page when nothing is selected.
    pub fn select_siblings(&mut self) -> usize {
        self.pick(find::select_all(&self.doc, self.page(), self.selection()))
    }

    /// Selects the layers next to the selected ones in place of them.
    pub fn select_inverse(&mut self) -> usize {
        self.pick(find::select_inverse(&self.doc, self.page(), self.selection()))
    }

    /// Selects the layers in the selected ones. Keeps the selection when there are none.
    pub fn select_children(&mut self) -> usize {
        self.pick_some(find::select_children(&self.doc, self.selection()))
    }

    /// Selects what holds the selected layers. Keeps the selection when that is only the page.
    pub fn select_parent(&mut self) -> usize {
        self.pick_some(find::select_parent(&self.doc, self.selection()))
    }

    fn pick(&mut self, ids: Vec<NodeId>) -> usize {
        self.select(ids);
        self.selection().len()
    }

    fn pick_some(&mut self, ids: Vec<NodeId>) -> usize {
        if ids.is_empty() { self.selection().len() } else { self.pick(ids) }
    }

    /// The names that [`Editor::rename_layers`] would give, topmost layer first.
    pub fn renamed(&self, ids: &[NodeId], r: &Rename) -> EditResult<Vec<(NodeId, String)>> {
        new_names(&self.doc, ids, r)
    }

    /// Renames layers after a pattern. Numbers go from the topmost layer down.
    pub fn rename_layers(&mut self, ids: &[NodeId], r: &Rename) -> EditResult {
        self.transact(|doc, tx| {
            for (id, name) in new_names(doc, ids, r)? {
                if get(doc, id)?.name != name {
                    rename_layer(doc, tx, id, &name)?;
                }
            }
            Ok(())
        })?;
        Ok(())
    }
}

fn matcher(text: &str, options: FindOptions) -> EditResult<Matcher> {
    Matcher::new(text, options).map_err(|e| EditError::invalid(format!("This is not a valid regular expression: {}.", e.trim_end_matches('.'))))
}

fn find_in(doc: &Document, q: &FindQuery) -> EditResult<Vec<Match>> {
    if q.text.is_empty() {
        return Ok(Vec::new());
    }
    let mut found = find::find_with(doc, &q.scope, &matcher(&q.text, q.options)?);
    found.retain(|m| if m.field == MatchField::Text { q.in_texts } else { q.in_names });
    // A text named after its content is only reported for its content.
    if q.in_names && !q.in_texts {
        let texts = FindQuery { in_texts: true, in_names: false, ..q.clone() };
        let named_so = |m: &Match| doc.get(m.node).is_some_and(|n| n.kind.any_text().is_some_and(|t| t.content == n.name));
        found.extend(find_in(doc, &texts)?.into_iter().filter(named_so).map(|m| Match { field: MatchField::Name, ..m }));
    }
    Ok(found)
}

enum Part {
    Text(String),
    Name,
    Number { digits: usize, down: bool },
}

fn parts(pattern: &str) -> Vec<Part> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut rest = pattern;
    while let Some(c) = rest.chars().next() {
        let token = rest.strip_prefix('{').and_then(|r| r.split_once('}')).and_then(|(token, after)| {
            let all = |x: u8| !token.is_empty() && token.len() <= 9 && token.bytes().all(|b| b == x);
            let part = match token {
                "name" => Part::Name,
                _ if all(b'n') => Part::Number { digits: token.len(), down: false },
                _ if all(b'N') => Part::Number { digits: token.len(), down: true },
                _ => return None,
            };
            Some((part, after))
        });
        match token {
            Some((part, after)) => {
                out.push(Part::Text(std::mem::take(&mut text)));
                out.push(part);
                rest = after;
            }
            None => {
                text.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    out.push(Part::Text(text));
    out
}

fn new_names(doc: &Document, ids: &[NodeId], r: &Rename) -> EditResult<Vec<(NodeId, String)>> {
    check_layers(doc, ids)?;
    let wanted: HashSet<NodeId> = ids.iter().copied().collect();
    let mut order = Vec::new();
    let mut open: Vec<NodeId> = doc.pages.iter().rev().chain(&doc.library_page).copied().collect();
    while let Some(id) = open.pop() {
        order.extend(wanted.contains(&id).then_some(id));
        open.extend(doc.get(id).into_iter().flat_map(|n| &n.children));
    }
    let find = if r.find.is_empty() { None } else { Some(matcher(&r.find, r.options)?) };
    let parts = parts(&r.to);
    let count = order.len();
    let mut out = Vec::new();
    for (i, id) in order.into_iter().enumerate() {
        let old = &get(doc, id)?.name;
        let fill = |groups: Option<&[Option<String>]>| {
            let piece = |p: &Part| match p {
                Part::Text(t) => groups.map_or_else(|| t.clone(), |g| find::expand(t, g)),
                Part::Name => old.clone(),
                Part::Number { digits, down } => {
                    let k = if *down { count - 1 - i } else { i };
                    format!("{:0digits$}", u64::from(r.start) + k as u64)
                }
            };
            parts.iter().map(piece).collect::<String>()
        };
        let name = match &find {
            None => fill(None),
            Some(find) => {
                let mut name = String::new();
                let mut from = 0;
                for (range, groups) in find.find_all(old) {
                    name.push_str(&old[from..range.start]);
                    name.push_str(&fill(groups.as_deref()));
                    from = range.end;
                }
                name + &old[from..]
            }
        };
        let name = name.trim();
        if name.chars().count() > MAX_NAME {
            return Err(EditError::invalid("That name is too long."));
        }
        out.push((id, if name.is_empty() { kind_name(&get(doc, id)?.kind).into() } else { name.into() }));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use vds_doc::{Color, Paint, StyleProperty, TextRun, TextStyle};

    use super::super::testing::*;
    use super::*;

    fn content(e: &Editor, id: NodeId) -> String {
        e.node(id).unwrap().kind.any_text().unwrap().content.clone()
    }

    #[test]
    fn finds_texts_and_names_with_options() {
        let mut e = editor();
        let page = e.page();
        let t = text(&mut e, page, "One card, two Cards");
        e.rename(t, "Title").unwrap();
        let r = rect(&mut e, page, 0., 0., 1., 1.);
        e.rename(r, "card").unwrap();
        let other = e.add_page(None).unwrap();
        let far = text(&mut e, other, "card");
        let q = FindQuery::on_page("card", page);
        let hits = |e: &Editor, q: &FindQuery| e.find(q).unwrap().iter().map(|m| (m.node, m.range.start)).collect::<Vec<_>>();
        assert_eq!(hits(&e, &q), [(r, 0), (t, 4), (t, 14)]);
        assert_eq!(hits(&e, &FindQuery { options: FindOptions { match_case: true, ..Default::default() }, ..q.clone() }).len(), 2);
        assert_eq!(hits(&e, &FindQuery { options: FindOptions { whole_word: true, ..Default::default() }, ..q.clone() }).len(), 2);
        assert_eq!(hits(&e, &FindQuery { scope: Scope::Document, in_names: false, ..q.clone() }), [(t, 4), (t, 14), (far, 0)]);
        assert_eq!(hits(&e, &FindQuery { scope: Scope::Document, in_texts: false, ..q.clone() }), [(r, 0)]);
        assert!(hits(&e, &FindQuery::on_page("", page)).is_empty());
        let regex = FindOptions { regex: true, ..Default::default() };
        assert_eq!(hits(&e, &FindQuery { text: r"\bcards?\b".into(), options: regex, ..q.clone() }).len(), 3);
        assert!(e.find(&FindQuery { text: "(".into(), options: regex, ..q }).unwrap_err().to_string().contains("regular expression"));
    }

    #[test]
    fn replaces_one_or_all_in_one_step() {
        let mut e = editor();
        let page = e.page();
        let t = text(&mut e, page, "red and red");
        let bold = TextStyle { font_weight: 700, ..Default::default() };
        e.edit_nodes(&[t], |n| {
            if let NodeKind::Text(t) = &mut n.kind {
                t.runs = vec![TextRun { start: 8, end: 11, style: bold.clone() }];
            }
        })
        .unwrap();
        let u = text(&mut e, page, "red");
        let q = FindQuery::on_page("red", page);
        let found = e.find(&q).unwrap();
        let wide = e.node(u).unwrap().size.x;
        one_step(&mut e, |e| assert_eq!(e.replace(&q, Some(&found[0]), "crimson").unwrap(), 1));
        assert!(e.node(u).unwrap().size.x > wide);
        assert_eq!(content(&e, u), "crimson");
        refused(&mut e, |e| e.replace(&q, Some(&found[0]), "x"));
        one_step(&mut e, |e| assert_eq!(e.replace(&q, None, "blue").unwrap(), 2));
        assert_eq!(content(&e, t), "blue and blue");
        assert!(matches!(&e.node(t).unwrap().kind, NodeKind::Text(t) if (t.runs[0].start, t.runs[0].end) == (9, 13)));
        let options = FindOptions { regex: true, ..Default::default() };
        let swap = FindQuery { text: "(blue) and (blue)".into(), options, ..q.clone() };
        e.replace(&swap, None, "$2, $1").unwrap();
        assert_eq!(content(&e, t), "blue, blue");
        assert_eq!(e.replace(&FindQuery::on_page("nothing", page), None, "x").unwrap(), 0);
        refused(&mut e, |e| e.replace(&FindQuery::on_page("b", page), None, &"x".repeat(MAX_RESULT)));
    }

    #[test]
    fn like_layers_can_be_selected() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 0., 0., 50., 50.);
        let ids: Vec<NodeId> = (0..4).map(|_| rect(&mut e, f, 0., 0., 5., 5.)).collect();
        e.edit_nodes(&ids[..3], |n| n.fills = vec![Paint::solid(Color::rgb(1, 2, 3))]).unwrap();
        e.set_locked(&ids[2..3], true).unwrap();
        e.select([ids[0]]);
        assert_eq!(e.select_same(Same::Fill), 2);
        assert_eq!(e.select_same(Same::Kind), 3);
        e.select([ids[0]]);
        assert_eq!(e.select_inverse(), 2);
        assert_eq!(e.selection(), [ids[1], ids[3]]);
        assert_eq!((e.select_parent(), e.selection()), (1, [f].as_slice()));
        assert_eq!(e.select_parent(), 1);
        assert_eq!(e.select_children(), 3);
        assert_eq!(e.select_siblings(), 3);
        let key = e.create_style("S", StyleProperty::Fill, ids[0]).unwrap();
        e.apply_style(&[ids[3]], &key).unwrap();
        e.select([ids[0]]);
        assert_eq!((e.select_same(Same::Style), e.selection()), (2, [ids[0], ids[3]].as_slice()));
        e.select([ids[1]]);
        assert_eq!(e.select_same(Same::Style), 1);
        let main = e.create_component(f).unwrap();
        let a = e.create_instance(main, page, Vec2::new(100., 0.)).unwrap();
        e.create_instance(main, page, Vec2::new(200., 0.)).unwrap();
        e.select([a]);
        assert_eq!(e.select_same(Same::Component), 2);
        e.clear_selection();
        assert_eq!(e.select_same(Same::Fill), 0);
    }

    #[test]
    fn many_layers_get_names_from_a_pattern() {
        let mut e = editor();
        let page = e.page();
        let ids: Vec<NodeId> = ["Card a", "Card b", "Old {n}"]
            .iter()
            .map(|name| {
                let id = rect(&mut e, page, 0., 0., 1., 1.);
                e.rename(id, name).unwrap();
                id
            })
            .collect();
        let names = |e: &Editor| ids.iter().map(|id| e.node(*id).unwrap().name.clone()).collect::<Vec<_>>();
        let r = Rename { to: "{nn} {name} {N}/{x}".into(), start: 9, ..Default::default() };
        assert_eq!(e.renamed(&ids, &r).unwrap()[0], (ids[2], "09 Old {n} 11/{x}".into()));
        one_step(&mut e, |e| e.rename_layers(&ids, &r).unwrap());
        assert_eq!(names(&e), ["11 Card a 9/{x}", "10 Card b 10/{x}", "09 Old {n} 11/{x}"]);
        e.undo().unwrap();
        let options = FindOptions { regex: true, ..Default::default() };
        let r = Rename { find: r"^Card (\w)$".into(), options, to: "$1-{n}".into(), start: 1 };
        one_step(&mut e, |e| e.rename_layers(&ids, &r).unwrap());
        assert_eq!(names(&e), ["a-3", "b-2", "Old {n}"]);
        e.rename_layers(&ids[..1], &Rename::default()).unwrap();
        assert_eq!(names(&e)[0], "Rectangle");
        refused(&mut e, |e| e.rename_layers(&ids, &Rename { find: "[".into(), options, ..Default::default() }));
        refused(&mut e, |e| e.rename_layers(&ids, &Rename { to: "x".repeat(MAX_NAME + 1), ..Default::default() }));
        refused(&mut e, |e| e.rename_layers(&[page], &Rename { to: "x".into(), ..Default::default() }));
    }
}
