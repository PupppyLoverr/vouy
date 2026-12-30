//! Which frames are pages, with their addresses, and what would go wrong on them.

use std::collections::{HashMap, HashSet};

use vds_doc::{Document, Node, NodeId, NodeKind, Paint, PaintKind, SitePage};

use super::MAX_PAGES;
use super::edit::{SiteLink, link_of, props_of};
use crate::editor::{EditError, EditResult};
use crate::ops::prototype::{screen_of, shown_screens};

/// A page of the site with the frames it is made from.
#[derive(Clone, Debug, PartialEq)]
pub struct PagePlan {
    pub frame: NodeId,
    pub page: SitePage,
}

impl PagePlan {
    /// The file of the page, such as `about.html`.
    pub fn file(&self) -> String {
        if self.page.slug.is_empty() { "index.html".into() } else { format!("{}.html", self.page.slug) }
    }
}

/// Something to put right before the site goes out.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub layer: Option<NodeId>,
    pub text: String,
}

/// An address as it is stored: lower case words with dashes, in at most four parts.
pub fn clean_slug(slug: &str) -> EditResult<String> {
    let slug = slug.trim().trim_matches('/').trim_end_matches(".html").to_lowercase();
    if slug.is_empty() || slug == "index" {
        return Ok(String::new());
    }
    let fine = |p: &str| !p.is_empty() && p.len() <= 80 && !p.starts_with('-') && p.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if slug.split('/').count() > 4 || !slug.split('/').all(fine) {
        return Err(EditError::invalid("An address has letters, digits and dashes, such as about-us or blog/first."));
    }
    if slug.split('/').next() == Some("assets") || slug.split('/').any(reserved) {
        return Err(EditError::invalid("This address is used for other files. Choose another one."));
    }
    Ok(slug)
}

/// Names that Windows keeps for devices.
fn reserved(p: &str) -> bool {
    let numbered = |s: &str| p.strip_prefix(s).is_some_and(|n| n.len() == 1 && n.chars().all(|c| c.is_ascii_digit()));
    matches!(p, "con" | "prn" | "aux" | "nul") || numbered("com") || numbered("lpt")
}

pub(super) fn kebab(name: &str) -> String {
    let mut out = String::new();
    let mut last = ' ';
    for c in name.chars() {
        let up = c.is_uppercase() && last.is_lowercase();
        if (up || !c.is_ascii_alphanumeric()) && !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
        if c.is_ascii_alphanumeric() && out.len() < 60 {
            out.push(c.to_ascii_lowercase());
        }
        last = c;
    }
    out.trim_matches('-').to_string()
}

/// The pages of the site. The first one is the start page when no page has the empty address.
/// Frames that entries of a collection have their pages from are left out.
pub fn pages(doc: &Document) -> Vec<PagePlan> {
    let mut out = all_pages(doc);
    out.retain(|p| !doc.site.collections.iter().any(|c| c.template == Some(p.frame)));
    out
}

/// The pages of the site and the frames that entries have their pages from, also when these are not pages themselves.
pub(crate) fn all_pages(doc: &Document) -> Vec<PagePlan> {
    let mut out = if doc.site.chosen { chosen(doc) } else { found(doc) };
    for t in doc.site.collections.iter().filter_map(|c| c.template) {
        let Some(n) = doc.get(t).filter(|n| n.visible && page_with(&out, t).is_none()) else { continue };
        let slug = clean_slug(&kebab(&n.name)).ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "page".into());
        out.push(PagePlan { frame: t, page: SitePage { slug, ..Default::default() } });
    }
    out
}

fn chosen(doc: &Document) -> Vec<PagePlan> {
    let mut out = Vec::new();
    for page in &doc.pages {
        for id in screens(doc, *page) {
            if let Some(p) = doc.get(id).and_then(|n| n.site.as_ref()).and_then(|s| s.page.clone()) {
                out.push(PagePlan { frame: id, page: p });
            }
        }
    }
    out.sort_by_key(|p| !p.page.slug.is_empty());
    out.truncate(MAX_PAGES);
    out
}

/// The visible frames of a page that are not main components, in reading order.
fn screens(doc: &Document, page: NodeId) -> Vec<NodeId> {
    let mut out: Vec<NodeId> = shown_screens(doc, page).into_iter().filter(|id| doc.get(*id).is_some_and(|n| matches!(n.kind, NodeKind::Frame(_)))).collect();
    let place = |id: &NodeId| {
        let at = doc.world_transform(*id);
        ((at.ty / 400.).round() as i64, at.tx as i64)
    };
    out.sort_by_key(place);
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Device {
    Any,
    Tablet,
    Phone,
}

/// "Home / Phone" is the phone version of "Home".
fn version(name: &str) -> (String, Device) {
    let name = name.trim().trim_end_matches(')');
    let words = [("desktop", Device::Any), ("tablet", Device::Tablet), ("phone", Device::Phone), ("mobile", Device::Phone)];
    for (word, device) in words {
        let Some(at) = name.len().checked_sub(word.len()).filter(|at| name.is_char_boundary(*at) && name[*at..].eq_ignore_ascii_case(word)) else { continue };
        let base = name[..at].trim_end_matches([' ', '/', '-', '_', '(', ',', ':', '\u{2013}']);
        if base.len() < at || base.is_empty() {
            return (base.to_lowercase(), device);
        }
    }
    (name.to_lowercase(), Device::Any)
}

/// What the site is made of as long as nobody chose: every frame on the first page that has some.
fn found(doc: &Document) -> Vec<PagePlan> {
    let Some(frames) = doc.pages.iter().map(|p| screens(doc, *p)).find(|f| !f.is_empty()) else { return Vec::new() };
    let mut groups: Vec<(String, [Option<NodeId>; 3])> = Vec::new();
    for id in frames.into_iter().take(MAX_PAGES * 3) {
        let (base, device) = version(&doc.nodes[&id].name);
        let slot = match device {
            Device::Any => 0,
            Device::Tablet => 1,
            Device::Phone => 2,
        };
        match groups.iter_mut().find(|g| g.0 == base && g.1[slot].is_none()) {
            Some(g) => g.1[slot] = Some(id),
            None => {
                let mut versions = [None; 3];
                versions[slot] = Some(id);
                groups.push((base, versions));
            }
        }
    }
    let home = ["home", "index", "landing", "landing page", "start", "homepage"];
    let first = groups.iter().position(|g| home.contains(&g.0.as_str())).unwrap_or(0);
    let mut used = HashSet::new();
    let mut out: Vec<PagePlan> = Vec::new();
    for (i, (base, [any, tablet, phone])) in groups.into_iter().enumerate().take(MAX_PAGES) {
        let Some(frame) = any.or(tablet).or(phone) else { continue };
        let mut slug = if i == first { String::new() } else { clean_slug(&kebab(&base)).ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "page".into()) };
        if !used.insert(slug.clone()) {
            let base = if slug.is_empty() { "page".to_string() } else { slug };
            slug = (2..).map(|n| format!("{base}-{n}")).find(|s| !used.contains(s)).unwrap_or_default();
            used.insert(slug.clone());
        }
        let other = |id: Option<NodeId>| id.filter(|id| *id != frame);
        let page = SitePage { slug, tablet: other(tablet), phone: other(phone), ..Default::default() };
        if i == first { out.insert(0, PagePlan { frame, page }) } else { out.push(PagePlan { frame, page }) }
    }
    out
}

/// The title of a page: its own, or the name of its frame.
pub(super) fn title(doc: &Document, p: &PagePlan) -> String {
    match p.page.title.is_empty() {
        false => p.page.title.clone(),
        true if p.page.slug.is_empty() && !doc.site.name.is_empty() => doc.site.name.clone(),
        true => doc.get(p.frame).map(|n| n.name.split(" / ").next().unwrap_or_default().trim().to_string()).unwrap_or_default(),
    }
}

/// The paint of a layer that is nothing but a picture.
pub(super) fn picture(n: &Node) -> Option<&Paint> {
    if !n.children.is_empty() || !matches!(n.kind, NodeKind::Rectangle | NodeKind::Frame(_) | NodeKind::Ellipse(_)) {
        return None;
    }
    let mut shown = n.fills.iter().filter(|p| p.visible && p.opacity > 0.);
    let only = shown.next()?;
    (shown.next().is_none() && matches!(only.kind, PaintKind::Image { .. })).then_some(only)
}

/// The text of a button, which says more than its name.
fn label(doc: &Document, n: &Node) -> String {
    let text = n.children.iter().filter_map(|c| doc.get(*c)).find_map(|c| c.kind.any_text());
    text.map_or(n.name.as_str(), |t| t.content.as_str()).chars().take(60).collect()
}

/// The page that shows a frame, which can be one of its versions.
pub(super) fn page_with(pages: &[PagePlan], frame: NodeId) -> Option<&PagePlan> {
    pages.iter().find(|p| p.frame == frame || p.page.tablet == Some(frame) || p.page.phone == Some(frame))
}

/// What is missing or wrong, worst first.
pub fn problems(doc: &Document) -> Vec<Problem> {
    let pages = pages(doc);
    let name = |id: NodeId| doc.get(id).map(|n| n.name.chars().take(60).collect::<String>()).unwrap_or_default();
    let mut out = Vec::new();
    if pages.is_empty() {
        out.push(Problem { layer: None, text: "The site has no page yet. Draw a frame, or add one to the site.".into() });
        return out;
    }
    let mut slugs: HashMap<&str, NodeId> = HashMap::new();
    for p in &pages {
        if let Some(other) = slugs.insert(&p.page.slug, p.frame) {
            out.push(Problem { layer: Some(p.frame), text: format!("\"{}\" and \"{}\" have the same address.", name(other), name(p.frame)) });
        }
    }
    if !slugs.contains_key("") {
        out.push(Problem { layer: Some(pages[0].frame), text: format!("No page is the start page. \"{}\" takes its place.", name(pages[0].frame)) });
    }
    super::collections::problems(doc, &mut out);
    let mut late = Vec::new();
    for p in &all_pages(doc) {
        super::forms::problems(doc, p.frame, &mut out);
    }
    for p in &pages {
        doc.walk(p.frame, |n, _| {
            if !n.visible {
                return;
            }
            match link_of(doc, n.id) {
                Some(SiteLink::Page(to))
                    if page_with(&pages, to).is_none() && super::collections::collection_for(doc, n.id).is_none_or(|c| c.template != Some(to)) =>
                {
                    out.push(Problem { layer: Some(n.id), text: format!("\"{}\" leads to \"{}\", which is not a page of the site.", name(n.id), name(to)) });
                }
                Some(SiteLink::Layer(to)) if screen_of(doc, to) != Some(p.frame) => {
                    out.push(Problem { layer: Some(n.id), text: format!("\"{}\" leads to a layer that is not on its page.", name(n.id)) });
                }
                _ => {}
            }
            let button = n.kind.frame_props().is_some() && super::build::looks_like_button(doc, n, &n.children);
            let used = |id: NodeId| !crate::ops::prototype::prototype_of(doc, id).reactions.is_empty() || link_of(doc, id).is_some();
            if button && super::forms::form_of(doc, n.id).is_none() && !used(n.id) && !n.children.iter().any(|c| used(*c)) {
                late.push(Problem { layer: Some(n.id), text: format!("The button \"{}\" leads nowhere.", label(doc, n)) });
            }
            if picture(n).is_some() && props_of(doc, n.id).alt.is_none() && props_of(doc, n.id).bind.picture.is_empty() {
                late.push(Problem { layer: Some(n.id), text: format!("The picture \"{}\" has no description.", name(n.id)) });
            }
        });
        if p.page.description.is_empty() {
            late.push(Problem { layer: Some(p.frame), text: format!("\"{}\" has no description.", name(p.frame)) });
        }
    }
    out.append(&mut late);
    out
}
