//! The lists behind the buttons of the Website mode.

use std::rc::Rc;

use gpui::{AnyElement, Context, div, prelude::*};
use vouy_design_core::doc::*;
use vouy_design_core::ops::prototype::screen_of;
use vouy_design_core::site::{SiteChange, SiteLink, link_of, pages};

use super::SitePick;
use crate::ui;
use crate::workspace::Workspace;

pub const TAGS: [(SiteTag, &str); 14] = [
    (SiteTag::Auto, "Automatic"),
    (SiteTag::Header, "Header"),
    (SiteTag::Nav, "Navigation"),
    (SiteTag::Section, "Section"),
    (SiteTag::Article, "Article"),
    (SiteTag::Aside, "Aside"),
    (SiteTag::Footer, "Footer"),
    (SiteTag::List, "List"),
    (SiteTag::Button, "Button"),
    (SiteTag::H1, "Heading 1"),
    (SiteTag::H2, "Heading 2"),
    (SiteTag::H3, "Heading 3"),
    (SiteTag::P, "Paragraph"),
    (SiteTag::Div, "Plain box"),
];

pub const NARROWS: [(SiteNarrow, &str); 9] = [
    (SiteNarrow::Auto, "Automatic"),
    (SiteNarrow::Stack, "Stack"),
    (SiteNarrow::Reverse, "Stack, last first"),
    (SiteNarrow::Wrap, "Wrap"),
    (SiteNarrow::Pairs, "Two beside each other"),
    (SiteNarrow::Scroll, "Scroll sideways"),
    (SiteNarrow::Menu, "Behind a menu button"),
    (SiteNarrow::Keep, "Stay as it is"),
    (SiteNarrow::Hide, "Hide"),
];

pub const REVEALS: [(SiteReveal, &str); 11] = [
    (SiteReveal::None, "None"),
    (SiteReveal::Fade, "Fade in"),
    (SiteReveal::Rise, "Rise"),
    (SiteReveal::Scale, "Grow"),
    (SiteReveal::Slide, "Slide in"),
    (SiteReveal::Blur, "Come into focus"),
    (SiteReveal::Drop, "Drop in"),
    (SiteReveal::SlideLeft, "Slide from the right"),
    (SiteReveal::Shrink, "Settle"),
    (SiteReveal::Wipe, "Wipe"),
    (SiteReveal::Flip, "Flip up"),
];

pub const HOVERS: [(SiteHover, &str); 7] = [
    (SiteHover::None, "None"),
    (SiteHover::Lift, "Lift"),
    (SiteHover::Grow, "Grow"),
    (SiteHover::Dim, "Dim"),
    (SiteHover::Shadow, "Shadow"),
    (SiteHover::Brighten, "Brighten"),
    (SiteHover::Tilt, "Tilt"),
];

/// Seconds for one round.
pub const BANDS: [(f32, &str); 4] = [(0., "Stands still"), (48., "Slow"), (28., "Medium"), (14., "Fast")];

pub const DRIFTS: [(f32, &str); 4] = [(0., "None"), (0.15, "A little"), (0.3, "Medium"), (0.6, "A lot")];

/// Layers a list shows at most.
const MOST: usize = 200;

type Act = Rc<dyn Fn(&mut Workspace, &mut Context<Workspace>)>;

pub(super) struct Row {
    label: String,
    on: bool,
    act: Act,
}

pub(super) fn item(label: impl Into<String>, on: bool, act: impl Fn(&mut Workspace, &mut Context<Workspace>) + 'static) -> Row {
    Row { label: label.into(), on, act: Rc::new(act) }
}

impl Workspace {
    pub fn site_menu(&mut self, pick: SitePick, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.site_rows(pick).into_iter().enumerate().map(|(i, row)| {
            let act = row.act;
            ui::menu_row(("site", i), row.label, None, row.on, true, cx).debug_selector(|| format!("choice-{i}")).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.menu = None;
                    this.settle(cx);
                    act(this, cx);
                    cx.notify();
                },
            ))
        });
        let rows: Vec<_> = rows.collect();
        div().flex().flex_col().children(rows).into_any_element()
    }

    /// Changes what the selected layers are on the site.
    pub fn change_site(&mut self, change: SiteChange, cx: &mut Context<Self>) {
        self.settle(cx);
        let ids = self.ed.top_selection();
        let done = self.ed.change_site(&ids, &change);
        self.check(done, cx);
    }

    pub fn change_page(&mut self, frame: NodeId, cx: &mut Context<Self>, f: impl FnOnce(&mut SitePage)) {
        let Some(plan) = pages(&self.ed.doc).into_iter().find(|p| p.frame == frame) else { return };
        let mut page = plan.page;
        f(&mut page);
        let done = self.ed.set_site_page(frame, Some(page));
        self.check(done, cx);
    }

    fn site_rows(&self, pick: SitePick) -> Vec<Row> {
        fn list<T: Copy + PartialEq + 'static>(items: &[(T, &'static str)], now: Option<T>, change: fn(T) -> SiteChange) -> Vec<Row> {
            items.iter().map(|(v, name)| (*v, *name)).map(|(v, name)| item(name, now == Some(v), move |this, cx| this.change_site(change(v), cx))).collect()
        }
        match pick {
            SitePick::Tag => list(&TAGS, self.site_common(|p| p.tag).one(), |v| SiteChange { tag: Some(v), ..Default::default() }),
            SitePick::Narrow => list(&NARROWS, self.site_common(|p| p.narrow).one(), |v| SiteChange { narrow: Some(v), ..Default::default() }),
            SitePick::Reveal => list(&REVEALS, self.site_common(|p| p.reveal).one(), |v| SiteChange { reveal: Some(v), ..Default::default() }),
            SitePick::Hover => list(&HOVERS, self.site_common(|p| p.hover).one(), |v| SiteChange { hover: Some(v), ..Default::default() }),
            SitePick::Band => list(&BANDS, self.site_common(|p| p.marquee).one(), |v| SiteChange { marquee: Some(v), ..Default::default() }),
            SitePick::Drift => list(&DRIFTS, self.site_common(|p| p.parallax).one(), |v| SiteChange { parallax: Some(v), ..Default::default() }),
            SitePick::Icon => self.icon_rows(),
            SitePick::Phone(frame) => self.frame_rows(frame, |p| p.phone, |p, id| p.phone = id),
            SitePick::Tablet(frame) => self.frame_rows(frame, |p| p.tablet, |p, id| p.tablet = id),
            SitePick::Share(frame) => self.frame_rows(frame, |p| p.share, |p, id| p.share = id),
            SitePick::Link(id) => self.link_rows(id),
            SitePick::Part(id) => self.part_rows(id),
            pick => self.entry_rows(pick),
        }
    }

    /// Small square layers, which is what icons are.
    fn icon_rows(&self) -> Vec<Row> {
        let now = self.ed.doc.site.icon;
        let set = |icon: Option<NodeId>| {
            move |this: &mut Workspace, cx: &mut Context<Workspace>| {
                let done = this.ed.set_site(SiteSettings { icon, ..this.ed.site().clone() });
                this.check(done, cx);
            }
        };
        let square = |n: &&Node| {
            n.visible && !matches!(n.kind, NodeKind::Page { .. } | NodeKind::Text(_)) && (n.size.x - n.size.y).abs() < 1. && (16. ..=1024.).contains(&n.size.x)
        };
        let mut rows = vec![item("The first letter", now.is_none(), set(None))];
        let mut found: Vec<&Node> = self.ed.doc.nodes.values().filter(square).take(MOST).collect();
        if let Some(n) = now.and_then(|id| self.ed.doc.get(id)).filter(|n| !found.iter().any(|f| f.id == n.id)) {
            found.insert(0, n);
        }
        rows.extend(found.into_iter().map(|n| item(n.name.clone(), now == Some(n.id), set(Some(n.id)))));
        rows
    }

    fn frame_rows(&self, frame: NodeId, get: fn(&SitePage) -> Option<NodeId>, set: fn(&mut SitePage, Option<NodeId>)) -> Vec<Row> {
        let plan = pages(&self.ed.doc).into_iter().find(|p| p.frame == frame);
        let now = plan.and_then(|p| get(&p.page));
        let put = move |to: Option<NodeId>| move |this: &mut Workspace, cx: &mut Context<Workspace>| this.change_page(frame, cx, |p| set(p, to));
        let mut rows = vec![item("None", now.is_none(), put(None))];
        rows.extend(self.site_frames().into_iter().filter(|id| *id != frame).map(|id| item(self.name_of_layer(id), now == Some(id), put(Some(id)))));
        rows
    }

    fn set_link(&mut self, id: NodeId, link: Option<SiteLink>, cx: &mut Context<Self>) {
        self.settle(cx);
        let done = self.ed.set_site_link(id, link);
        self.check(done, cx);
    }

    fn link_rows(&self, id: NodeId) -> Vec<Row> {
        let now = link_of(&self.ed.doc, id);
        let set = move |link: Option<SiteLink>| move |this: &mut Workspace, cx: &mut Context<Workspace>| this.set_link(id, link.clone(), cx);
        let mut rows = vec![item("No link", now.is_none(), set(None))];
        for p in pages(&self.ed.doc) {
            let link = SiteLink::Page(p.frame);
            rows.push(item(self.name_of_layer(p.frame), now.as_ref() == Some(&link), set(Some(link))));
        }
        if let Some(first) = self.parts_of(id).first() {
            let on = matches!(now, Some(SiteLink::Layer(_)));
            let link = if on { now.clone() } else { Some(SiteLink::Layer(*first)) };
            rows.push(item("A part of this page", on, set(link)));
        }
        let on = matches!(now, Some(SiteLink::Web(_)));
        rows.push(item("A web address", on, set(if on { now.clone() } else { Some(SiteLink::Web("https://example.com".into())) })));
        let on = matches!(now, Some(SiteLink::Contact(_)));
        rows.push(item("Mail or phone", on, set(if on { now } else { Some(SiteLink::Contact("mailto:hello@example.com".into())) })));
        rows
    }

    /// The parts of the page of a layer: what stands directly in its frame, from top to bottom.
    fn parts_of(&self, id: NodeId) -> Vec<NodeId> {
        let doc = &self.ed.doc;
        let inside = |part: NodeId| {
            let mut at = Some(id);
            while let Some(n) = at.and_then(|i| doc.get(i)) {
                if n.id == part {
                    return true;
                }
                at = n.parent;
            }
            false
        };
        let Some(frame) = screen_of(doc, id).filter(|f| *f != id).and_then(|f| doc.get(f)) else { return Vec::new() };
        let mut out: Vec<&Node> = frame.children.iter().filter_map(|c| doc.get(*c)).filter(|n| n.visible && !inside(n.id)).take(MOST).collect();
        out.sort_by(|a, b| a.transform.ty.total_cmp(&b.transform.ty));
        out.into_iter().map(|n| n.id).collect()
    }

    fn part_rows(&self, id: NodeId) -> Vec<Row> {
        let now = link_of(&self.ed.doc, id);
        let row = |to: NodeId| {
            let link = SiteLink::Layer(to);
            item(self.name_of_layer(to), now.as_ref() == Some(&link), move |this, cx| this.set_link(id, Some(SiteLink::Layer(to)), cx))
        };
        let mut parts = self.parts_of(id);
        if let Some(SiteLink::Layer(to)) = now.as_ref().filter(|l| !matches!(l, SiteLink::Layer(to) if parts.contains(to))) {
            parts.insert(0, *to);
        }
        parts.into_iter().map(row).collect()
    }

    /// Every frame that can be a page, on all pages of the document.
    pub fn site_frames(&self) -> Vec<NodeId> {
        let doc = &self.ed.doc;
        let all = doc.pages.iter().flat_map(|p| vouy_design_core::ops::prototype::shown_screens(doc, *p));
        all.filter(|id| doc.get(*id).is_some_and(|n| matches!(n.kind, NodeKind::Frame(_)))).take(MOST).collect()
    }
}
