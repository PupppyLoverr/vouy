//! Changes to what makes the website. Each one is a single undo step.

use std::borrow::Cow;

use vds_doc::{
    Action, Command, Document, Node, NodeId, NodeKind, Reaction, SiteHover, SiteNarrow, SitePage, SiteProps, SiteReveal, SiteSettings, SiteTag, Trigger, Vec2,
    instance_component,
};
use vds_engine::edit::Tx;

use super::plan::{all_pages, clean_slug};
use super::{MARQUEE, MAX_ALT, MAX_DESCRIPTION, MAX_PAGES, MAX_TITLE, NARROW_RANGE, TABLET_RANGE};
use crate::editor::{EditError, EditResult, Editor};
use crate::ops::prototype::{DEFAULT_TRANSITION, MAX_URL, prototype_of, screen_of, web_address};

/// Where a click on a layer leads.
#[derive(Clone, Debug, PartialEq)]
pub enum SiteLink {
    /// A page of the site, by its frame.
    Page(NodeId),
    /// A layer on the same page.
    Layer(NodeId),
    Web(String),
    /// `mailto:` or `tel:`.
    Contact(String),
}

/// What to change about layers. Nothing changes where there is no value.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SiteChange {
    pub tag: Option<SiteTag>,
    /// `Some(None)` takes the text away.
    pub alt: Option<Option<String>>,
    pub reveal: Option<SiteReveal>,
    pub hover: Option<SiteHover>,
    pub press: Option<bool>,
    pub marquee: Option<f32>,
    pub parallax: Option<f32>,
    pub narrow: Option<SiteNarrow>,
    pub tags: Option<String>,
    pub search: Option<bool>,
    pub filters: Option<bool>,
    pub per_page: Option<u16>,
    pub zoom: Option<bool>,
}

impl Editor {
    pub fn site(&self) -> &SiteSettings {
        &self.doc.site
    }

    /// Changes the settings of the site.
    pub fn set_site(&mut self, mut site: SiteSettings) -> EditResult {
        site.name = short(&site.name, MAX_TITLE);
        site.language = language(&site.language)?;
        site.address = address(&site.address)?;
        if site.narrow != 0 && !NARROW_RANGE.contains(&site.narrow) {
            return Err(EditError::invalid(format!("Rows can stack from {} to {} wide.", NARROW_RANGE.start(), NARROW_RANGE.end())));
        }
        if site.tablet != 0 && !TABLET_RANGE.contains(&site.tablet) {
            return Err(EditError::invalid(format!("Tablets can start from {} to {} wide.", TABLET_RANGE.start(), TABLET_RANGE.end())));
        }
        site.icon.iter().try_for_each(|id| drawable(&self.doc, *id))?;
        if site != self.doc.site {
            self.exec(Command::SetSite { site: Box::new(site) })?;
        }
        Ok(())
    }

    /// Makes a frame a page of the site, changes the page it is, or takes it out.
    pub fn set_site_page(&mut self, frame: NodeId, page: Option<SitePage>) -> EditResult {
        self.transact(|doc, tx| {
            let screen = |doc: &Document, id: NodeId| screen_of(doc, id) == Some(id) && doc.get(id).is_some_and(|n| matches!(n.kind, NodeKind::Frame(_)));
            if doc.get(frame).is_none() {
                return Err(EditError::NoLayer(frame.0));
            }
            if !screen(doc, frame) {
                return Err(EditError::invalid("Only a frame that is not inside another one can be a page."));
            }
            choose_pages(doc, tx)?;
            let page = page
                .map(|p| {
                    for id in [p.tablet, p.phone, p.translation_of].into_iter().flatten() {
                        if id == frame || !screen(doc, id) {
                            return Err(EditError::invalid("Choose another frame for this version of the page, one that is not inside a frame."));
                        }
                    }
                    p.share.iter().try_for_each(|id| drawable(doc, *id))?;
                    Ok(SitePage {
                        slug: clean_slug(&p.slug)?,
                        title: short(&p.title, MAX_TITLE),
                        description: short(&p.description, MAX_DESCRIPTION),
                        language: language(&p.language)?,
                        ..p
                    })
                })
                .transpose()?;
            if page.is_some() && doc.nodes.values().filter(|n| n.site.as_ref().is_some_and(|s| s.page.is_some())).count() > MAX_PAGES {
                return Err(EditError::invalid(format!("A site can have at most {MAX_PAGES} pages.")));
            }
            let versions: Vec<NodeId> = page.iter().flat_map(|p| [p.tablet, p.phone]).flatten().collect();
            for id in versions {
                put(doc, tx, id, |s| s.page = None);
            }
            put(doc, tx, frame, |s| s.page = page);
            Ok(())
        })?;
        Ok(())
    }

    /// Changes what layers are on the site.
    pub fn change_site(&mut self, ids: &[NodeId], change: &SiteChange) -> EditResult {
        if change.marquee.is_some_and(|v| v != 0. && !MARQUEE.contains(&v)) {
            return Err(EditError::invalid(format!("A round can take {} to {} seconds.", MARQUEE.start(), MARQUEE.end())));
        }
        if change.parallax.is_some_and(|v| !(-1. ..=1.).contains(&v)) {
            return Err(EditError::invalid("The movement must be from -1 to 1."));
        }
        self.transact(|doc, tx| {
            for id in ids {
                layer(doc, *id)?;
                let mut now = props_of(doc, *id).into_owned();
                now.page = doc.get(*id).and_then(|n| n.site.as_ref()).and_then(|s| s.page.clone());
                put(doc, tx, *id, |s| {
                    let c = change.clone();
                    *s = SiteProps {
                        tag: c.tag.unwrap_or(now.tag),
                        alt: c.alt.map_or(now.alt, |a| a.map(|a| short(&a, MAX_ALT))),
                        reveal: c.reveal.unwrap_or(now.reveal),
                        hover: c.hover.unwrap_or(now.hover),
                        press: c.press.unwrap_or(now.press),
                        marquee: c.marquee.unwrap_or(now.marquee),
                        parallax: c.parallax.unwrap_or(now.parallax),
                        narrow: c.narrow.unwrap_or(now.narrow),
                        tags: c.tags.map_or(now.tags, |t| tag_list(&t)),
                        search: c.search.unwrap_or(now.search),
                        filters: c.filters.unwrap_or(now.filters),
                        per_page: c.per_page.map_or(now.per_page, |n| n.min(MAX_PER_PAGE)),
                        zoom: c.zoom.unwrap_or(now.zoom),
                        ..now
                    };
                });
            }
            Ok(())
        })?;
        Ok(())
    }

    /// Says where a click on a layer leads, or that it leads nowhere. Pages, layers and web
    /// addresses are interactions of the prototype, so both show the same.
    pub fn set_site_link(&mut self, id: NodeId, link: Option<SiteLink>) -> EditResult {
        layer(&self.doc, id)?;
        let contact = match &link {
            Some(SiteLink::Contact(to)) => contact(to).ok_or_else(|| EditError::invalid("Write a mail address after mailto: or a number after tel:."))?,
            _ => String::new(),
        };
        let action = match link {
            // A page leads to itself by going back to its top.
            Some(SiteLink::Page(dest)) if screen_of(&self.doc, id) == Some(dest) => Some(Action::ScrollTo {
                dest: top_of(&self.doc, dest, id).ok_or_else(|| EditError::invalid("This is the only layer of the page."))?,
                offset: Vec2::ZERO,
            }),
            Some(SiteLink::Page(dest)) => Some(Action::Navigate { dest, preserve_scroll: false }),
            Some(SiteLink::Layer(dest)) => Some(Action::ScrollTo { dest, offset: Vec2::ZERO }),
            Some(SiteLink::Web(url)) => Some(Action::OpenUrl { url, new_tab: true }),
            _ => None,
        };
        self.one_step(|e| {
            let old = prototype_of(&e.doc, id).reactions.iter().position(leads);
            match (action, old) {
                (Some(action), old) => {
                    let transition = matches!(action, Action::Navigate { .. }).then_some(DEFAULT_TRANSITION);
                    let r = Reaction { trigger: Trigger::OnClick, actions: vec![action], transition };
                    match old {
                        Some(at) => e.set_reaction(id, at, r)?,
                        None => drop(e.add_reaction(id, r)?),
                    }
                }
                (None, Some(at)) => e.remove_reaction(id, at)?,
                (None, None) => {}
            }
            e.transact(|doc, tx| {
                put(doc, tx, id, |s| s.contact = contact);
                Ok(())
            })?;
            Ok(())
        })
    }
}

/// The highest layer in a frame, apart from one.
fn top_of(doc: &Document, frame: NodeId, but: NodeId) -> Option<NodeId> {
    let kids = doc.get(frame)?.children.iter().filter_map(|c| doc.get(*c)).filter(|n| n.id != but && n.visible);
    kids.min_by(|a, b| a.transform.ty.total_cmp(&b.transform.ty)).map(|n| n.id)
}

/// Whether a click with this interaction leads somewhere on the web.
pub(crate) fn leads(r: &Reaction) -> bool {
    r.trigger == Trigger::OnClick && matches!(r.actions.first(), Some(Action::Navigate { .. } | Action::ScrollTo { .. } | Action::OpenUrl { .. }))
}

/// Where a click on this layer leads, as far as a website knows it.
pub fn link_of(doc: &Document, id: NodeId) -> Option<SiteLink> {
    if let Some(to) = contact(&props_of(doc, id).contact) {
        return Some(SiteLink::Contact(to));
    }
    let p = prototype_of(doc, id);
    match p.reactions.iter().find(|r| leads(r))?.actions.first()? {
        Action::Navigate { dest, .. } => Some(SiteLink::Page(*dest)),
        Action::ScrollTo { dest, .. } => Some(SiteLink::Layer(*dest)),
        Action::OpenUrl { url, .. } => web_address(url).map(|u| SiteLink::Web(u.into())),
        _ => None,
    }
}

/// What a layer is on the site. A layer in an instance without its own follows the main component.
pub fn props_of(doc: &Document, id: NodeId) -> Cow<'_, SiteProps> {
    let mut at = doc.get(id);
    for _ in 0..32 {
        let Some(n) = at else { break };
        if let Some(s) = &n.site {
            return if n.id == id { Cow::Borrowed(s) } else { Cow::Owned(SiteProps { page: None, ..(**s).clone() }) };
        }
        at = n.component.source.or_else(|| instance_component(n)).and_then(|s| doc.get(s));
    }
    Cow::Owned(SiteProps::default())
}

pub(super) fn layer(doc: &Document, id: NodeId) -> EditResult<&Node> {
    match doc.get(id) {
        None => Err(EditError::NoLayer(id.0)),
        Some(n) if matches!(n.kind, NodeKind::Page { .. }) => Err(EditError::invalid("This works on layers, not on a page.")),
        Some(n) => Ok(n),
    }
}

fn drawable(doc: &Document, id: NodeId) -> EditResult {
    let n = layer(doc, id)?;
    match n.size.x >= 1. && n.size.y >= 1. {
        true => Ok(()),
        false => Err(EditError::invalid("This layer is too small for a picture.")),
    }
}

/// Changes the site properties of one layer and keeps them only when they say something.
pub(super) fn put(doc: &mut Document, tx: &mut Tx, id: NodeId, f: impl FnOnce(&mut SiteProps)) {
    let Some(before) = doc.get(id).map(|n| n.site.clone()) else { return };
    let mut now = before.as_deref().cloned().unwrap_or_default();
    f(&mut now);
    let now = (!now.is_empty()).then(|| Box::new(now));
    if now != before
        && let Some(n) = tx.ed.node(doc, id)
    {
        n.site = now;
    }
}

/// Stores the pages that were found, so that they can be changed one by one.
fn choose_pages(doc: &mut Document, tx: &mut Tx) -> EditResult {
    if doc.site.chosen {
        return Ok(());
    }
    for p in all_pages(doc) {
        put(doc, tx, p.frame, |s| s.page = Some(p.page));
    }
    tx.cmd(doc, Command::SetSite { site: Box::new(SiteSettings { chosen: true, ..doc.site.clone() }) })?;
    Ok(())
}

/// One line without control characters, cut to `max`.
pub(super) fn short(s: &str, max: usize) -> String {
    let line: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    line.trim().chars().take(max).collect()
}

fn language(s: &str) -> EditResult<String> {
    let s = s.trim();
    let part = |p: &str| (1..=8).contains(&p.len()) && p.chars().all(|c| c.is_ascii_alphanumeric());
    match s.is_empty() || (s.len() <= 35 && s.split('-').all(part)) {
        true => Ok(s.into()),
        false => Err(EditError::invalid("Write the language as a code such as en or pt-BR.")),
    }
}

/// The address of the site with a slash at the end.
fn address(s: &str) -> EditResult<String> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(String::new());
    }
    let full = if s.contains("://") { s.to_string() } else { format!("https://{s}") };
    let host = |a: &str| {
        let host = a.split_once("://").map_or(a, |(_, rest)| rest).split('/').next().unwrap_or_default();
        let (name, port) = host.split_once(':').unwrap_or((host, "80"));
        !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || "-.".contains(c)) && port.parse::<u16>().is_ok()
    };
    let fine = web_address(&full).filter(|a| !a.contains(['?', '#', '&', '\'']) && a.len() < MAX_URL && host(a));
    let fine = fine.ok_or_else(|| EditError::invalid("Write the address of the site, such as https://example.com."))?;
    Ok(format!("{}/", fine.trim_end_matches('/')))
}

/// A mail address or phone number that is safe to put in a link.
pub(crate) fn contact(s: &str) -> Option<String> {
    let s = s.trim();
    let (kind, rest) = s.split_once(':')?;
    let rest = if kind.eq_ignore_ascii_case("tel") { rest.replace(' ', "") } else { rest.to_string() };
    let fine = s.len() <= MAX_URL && !rest.is_empty() && !rest.chars().any(|c| c.is_control() || c.is_whitespace() || "\"<>\\`".contains(c));
    match kind.to_ascii_lowercase().as_str() {
        "mailto" if fine && rest.contains('@') => Some(format!("mailto:{rest}")),
        "tel" if fine && rest.chars().all(|c| c.is_ascii_digit() || "+-.()".contains(c)) => Some(format!("tel:{rest}")),
        _ => None,
    }
}

/// What a file says about the site, without what cannot be used.
pub(crate) fn repair(doc: &mut Document) {
    let known: std::collections::HashSet<NodeId> = doc.nodes.keys().copied().collect();
    let keep = |id: NodeId| known.contains(&id).then_some(id);
    let s = &mut doc.site;
    s.name = short(&s.name, MAX_TITLE);
    s.language = language(&s.language).unwrap_or_default();
    s.address = address(&s.address).unwrap_or_default();
    s.icon = s.icon.and_then(keep);
    super::collections::repair(s, keep);
    if s.narrow != 0 {
        s.narrow = s.narrow.clamp(*NARROW_RANGE.start(), *NARROW_RANGE.end());
    }
    if s.tablet != 0 {
        s.tablet = s.tablet.clamp(*TABLET_RANGE.start(), *TABLET_RANGE.end());
    }
    for n in doc.nodes.values_mut() {
        let Some(p) = &mut n.site else { continue };
        p.map_layers(|id| keep(id).filter(|other| *other != n.id));
        keep_limits(p);
        if p.is_empty() {
            n.site = None;
        }
    }
}

const MAX_PER_PAGE: u16 = 200;

/// Words with commas between them, without repeats.
pub(crate) fn tag_list(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for tag in text.split(',').map(|t| short(&t.replace('|', " "), 40)) {
        if !tag.is_empty() && out.len() < 20 && !out.iter().any(|o| o.eq_ignore_ascii_case(&tag)) {
            out.push(tag);
        }
    }
    out.join(", ")
}

/// Brings what a file or the clipboard says about one layer into its limits.
pub(crate) fn keep_limits(p: &mut SiteProps) {
    if let Some(page) = &mut p.page {
        page.slug = clean_slug(&page.slug).unwrap_or_else(|_| "page".into());
        page.title = short(&page.title, MAX_TITLE);
        page.description = short(&page.description, MAX_DESCRIPTION);
        page.language = language(&page.language).unwrap_or_default();
    }
    p.alt = p.alt.take().map(|a| short(&a, MAX_ALT));
    super::collections::keep_limits(&mut p.list, &mut p.bind);
    super::forms::keep_limits(&mut p.form, &mut p.field);
    p.contact = contact(&p.contact).unwrap_or_default();
    p.tags = tag_list(&p.tags);
    p.per_page = p.per_page.min(MAX_PER_PAGE);
    p.marquee = if p.marquee > 0. { p.marquee.clamp(*MARQUEE.start(), *MARQUEE.end()) } else { 0. };
    p.parallax = if p.parallax.is_finite() { p.parallax.clamp(-1., 1.) } else { 0. };
}
