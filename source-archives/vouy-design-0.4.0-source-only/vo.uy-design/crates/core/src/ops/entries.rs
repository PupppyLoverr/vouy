//! Puts the entries of collections into a copy of the document, right before a website is written.

use std::collections::HashMap;

use vds_doc::{Document, LayoutDirection, NodeId, NodeKind, Reaction, SiteCollection, SitePage, SiteProps, Sizing, Trigger};
use vds_engine::edit::Tx;
use vds_engine::layout;

use super::clipboard::copy_layers;
use super::layers::remove_layers;
use super::media::{image_paint, replace_all};
use super::prototype::{map_targets, web_address};
use super::repeat::flow;
use super::{add_subtree, in_instance, subtree};
use crate::editor::{EditError, EditResult, Editor, refit_text};
use crate::site::collections::{BODY, PAGE, address_of, shown, summary, title_of, value};
use crate::site::{PagePlan, clean_slug, prose};

/// Together with what is there. More would be no website any more.
const MAX_ALL: usize = 150_000;
/// Longer texts are only laid out up to here. The page gets all of it.
const LAID_OUT: usize = 2000;

/// The texts that become elements: the layer, its collection and its place in it.
pub(crate) type Bodies = HashMap<NodeId, (usize, usize)>;

/// Repeats the cards of lists, makes the pages of entries and fills both.
pub(crate) fn expand(e: &mut Editor, plans: &mut Vec<PagePlan>) -> EditResult<Bodies> {
    if e.doc.site.collections.is_empty() {
        return Ok(Bodies::new());
    }
    let own = crate::site::all_pages(&e.doc);
    let all = std::mem::take(&mut e.doc.site.collections);
    let (out, _) = e.transact(|doc, tx| {
        let mut bodies = Bodies::new();
        let mut made: HashMap<(usize, usize), NodeId> = HashMap::new();
        let mut new = Vec::new();
        for (ci, c) in all.iter().enumerate() {
            let Some(plan) = c.template.and_then(|t| own.iter().find(|p| p.frame == t)) else { continue };
            let page = doc.page_of(plan.frame).ok_or(EditError::NoLayer(plan.frame.0))?;
            let tops: Vec<NodeId> = [Some(plan.frame), plan.page.tablet, plan.page.phone].into_iter().flatten().collect();
            room(doc, tops.iter().map(|t| subtree(doc, *t).len()).sum(), c.entries.len())?;
            for (i, entry) in c.entries.iter().enumerate() {
                let mut ids = Vec::new();
                for nodes in copy_layers(doc, &tops) {
                    let end = doc.get(page).map_or(0, |n| n.children.len());
                    ids.push(add_subtree(doc, tx, page, end, nodes)?);
                }
                made.insert((ci, i), ids[0]);
                let copy = |old: Option<NodeId>| old.and_then(|old| tops.iter().position(|t| *t == old)).and_then(|at| ids.get(at).copied());
                let page = SitePage {
                    slug: address_of(c, entry),
                    title: title_of(c, entry).chars().take(200).collect(),
                    description: summary(c, entry),
                    language: plan.page.language.clone(),
                    share: None,
                    tablet: copy(plan.page.tablet),
                    phone: copy(plan.page.phone),
                    noindex: plan.page.noindex,
                    translation_of: None,
                };
                new.push((PagePlan { frame: ids[0], page }, ids, ci, i));
            }
        }
        for (_, ids, ci, i) in &new {
            for id in ids {
                fill(doc, tx, *id, &all, (*ci, *i), &made, plans, &mut bodies)?;
            }
        }
        let mut frames: Vec<NodeId> = plans.iter().flat_map(|p| [Some(p.frame), p.page.tablet, p.page.phone]).flatten().collect();
        frames.extend(new.iter().flat_map(|n| n.1.iter().copied()));
        for frame in frames {
            let mut lists = Vec::new();
            doc.walk(frame, |n, _| lists.extend(n.site.as_ref().and_then(|s| s.list.clone()).map(|l| (n.id, l))));
            for (id, l) in lists {
                let kids = flow(doc, id);
                let Some((ci, c)) = all.iter().enumerate().find(|(_, c)| c.name == l.collection) else { continue };
                let Some(card) = kids.first().copied().filter(|_| !in_instance(doc, id)) else { continue };
                let entries = shown(c, &l);
                room(doc, subtree(doc, card).len(), entries.len())?;
                let is_row =
                    doc.get(id).and_then(|n| n.kind.frame_props()).and_then(|f| f.auto_layout).is_some_and(|a| a.direction == LayoutDirection::Horizontal);
                // More cards than were drawn go on in the next line, as wide as the drawn ones.
                let breaks = is_row && entries.len() > kids.len();
                if breaks && let Some(a) = tx.ed.node(doc, id).and_then(|n| n.kind.frame_props_mut()).and_then(|f| f.auto_layout.as_mut()).filter(|a| !a.wrap) {
                    (a.wrap, a.counter_spacing, a.counter_sizing) = (true, a.item_spacing, Sizing::Hug);
                }
                let mut copies = Vec::new();
                for i in entries {
                    let mut nodes = copy_layers(doc, &[card]).remove(0);
                    if let Some(to) = made.get(&(ci, i)) {
                        nodes.iter_mut().for_each(|n| map_targets(&mut n.prototype, &|id| if Some(id) == c.template { *to } else { id }));
                    }
                    if breaks && let Some(root) = nodes.first_mut() {
                        (root.layout_child.horizontal, root.layout_child.grow) = (Sizing::Fixed, 0.);
                    }
                    let end = doc.get(id).map_or(0, |n| n.children.len());
                    copies.push((add_subtree(doc, tx, id, end, nodes)?, i));
                }
                remove_layers(doc, tx, &kids)?;
                for (copy, i) in copies {
                    fill(doc, tx, copy, &all, (ci, i), &made, plans, &mut bodies)?;
                }
                layout::relayout_around(doc, &mut tx.ed, id);
            }
        }
        plans.extend(new.into_iter().map(|n| n.0));
        Ok(bodies)
    })?;
    e.doc.site.collections = all;
    Ok(out)
}

fn room(doc: &Document, size: usize, times: usize) -> EditResult {
    match doc.nodes.len() + size.saturating_mul(times) > MAX_ALL {
        true => Err(EditError::invalid("The cards and pages of the entries have too many layers for one website. Show fewer entries or simpler cards.")),
        false => Ok(()),
    }
}

/// Fills the layers below `root` with one entry.
#[allow(clippy::too_many_arguments)]
fn fill(
    doc: &mut Document,
    tx: &mut Tx,
    root: NodeId,
    all: &[SiteCollection],
    (ci, i): (usize, usize),
    made: &HashMap<(usize, usize), NodeId>,
    plans: &[PagePlan],
    bodies: &mut Bodies,
) -> EditResult {
    let c = &all[ci];
    let entry = &c.entries[i];
    // The field "tags" of an entry is what filters show its card by.
    if let Some(field) = c.fields.iter().find(|f| f.eq_ignore_ascii_case("tags")) {
        let tags = crate::site::tag_list(value(c, entry, field));
        let mut props = crate::site::props_of(doc, root).into_owned();
        if !tags.is_empty()
            && let Some(n) = tx.ed.node(doc, root)
        {
            (props.tags, props.page) = (tags, n.site.as_ref().and_then(|s| s.page.clone()));
            n.site = Some(Box::new(props));
        }
    }
    let mut open = vec![root];
    let mut found: Vec<(NodeId, SiteProps)> = Vec::new();
    while let Some(id) = open.pop() {
        let props = crate::site::props_of(doc, id).into_owned();
        // A list has entries of its own.
        if props.list.is_none() {
            open.extend(doc.get(id).map(|n| n.children.clone()).unwrap_or_default());
        }
        if !props.bind.is_empty() {
            found.push((id, props));
        }
    }
    for (id, mut props) in found {
        let bind = props.bind.clone();
        if !bind.text.is_empty() {
            let words = value(c, entry, &bind.text);
            let is_body = bind.text.eq_ignore_ascii_case(BODY);
            let shown: String = if is_body { prose::plain(&words.chars().take(LAID_OUT).collect::<String>()) } else { words.into() };
            if let Some(n) = tx.ed.node(doc, id) {
                n.visible &= !words.trim().is_empty();
                if let NodeKind::Text(t) = &mut n.kind {
                    replace_all(t, &shown);
                }
            }
            if is_body {
                bodies.insert(id, (ci, i));
            }
            refit_text(doc, &mut tx.ed, id);
            layout::relayout_inside(doc, &mut tx.ed, id, root);
        }
        if !bind.picture.is_empty() {
            let key = c.pictures.get(value(c, entry, &bind.picture)).filter(|k| doc.images.contains_key(*k)).cloned();
            if let Some(n) = tx.ed.node(doc, id) {
                match key {
                    Some(key) => n.fills = vec![image_paint(key)],
                    // The drawn picture is only an example.
                    None => n.visible = false,
                }
            }
            if props.alt.is_none() {
                props.alt = Some(title_of(c, entry).to_string());
            }
        }
        if !bind.link.is_empty() {
            let to = if bind.link == PAGE { "" } else { value(c, entry, &bind.link).trim() };
            let near = || clean_slug(to).ok().and_then(|s| plans.iter().find(|p| p.page.slug == s)).map(|p| p.frame);
            let frame = if bind.link == PAGE { made.get(&(ci, i)).copied() } else { near().filter(|_| !to.is_empty()) };
            let action = match (frame, web_address(to)) {
                (Some(dest), _) => Some(vds_doc::Action::Navigate { dest, preserve_scroll: false }),
                (None, Some(url)) => Some(vds_doc::Action::OpenUrl { url: url.into(), new_tab: true }),
                _ => None,
            };
            props.contact = crate::site::contact(to).unwrap_or_default();
            let mut p = super::prototype::prototype_of(doc, id).into_owned();
            p.reactions.retain(|r| !crate::site::leads(r));
            p.reactions.extend(action.map(|a| Reaction { trigger: Trigger::OnClick, actions: vec![a], transition: None }));
            if let Some(n) = tx.ed.node(doc, id) {
                n.prototype = p.into();
            }
        }
        if let Some(n) = tx.ed.node(doc, id) {
            props.page = None;
            n.site = Some(Box::new(props));
        }
    }
    Ok(())
}
