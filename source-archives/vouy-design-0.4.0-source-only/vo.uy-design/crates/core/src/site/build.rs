//! Turns the layers of a page into elements that follow the width of the window.

use std::collections::{HashMap, HashSet};

use vds_doc::{
    Action, AutoLayout, Constraint, Document, LayoutAlign, LayoutDirection, LineHeight, ListKind, Node, NodeId, NodeKind, Overflow, Paint, PaintKind,
    SiteHover, SiteNarrow, SiteReveal, SiteTag, Sizing, TextAlignV, TextAutoResize, TextProps, TextStyle, Trigger, Vec2, paragraph_ranges,
};
use vds_export::{css_color, css_for, css_variable_reference, font_family_css, is_vector_asset, picture_name, render_bounds, text_style_css};

use super::edit::{SiteLink, link_of, props_of};
use super::files::Assets;
use super::flow::Nudges;
use super::html::{El, Kid, lines};
use super::plan::{PagePlan, page_with, picture};
use super::style::{Decls, Look, Play, Sheet, px, short};
use crate::ops::prototype::{each_action, prototype_of};

/// The widths that decide what fits: a small tablet and a small phone.
const WIDTHS: [f32; 2] = [768., 360.];
/// Pages at least this wide grow and shrink with the window.
const WIDE: f32 = 800.;
const MAX_LEVELS: usize = 100;
/// The width of `.menu-button`.
const MENU_BUTTON: f32 = 44.;

/// How a frame lays out what is in it on a narrow screen.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    Same,
    Stack,
    Reverse,
    Wrap,
    Columns(u32),
    Scroll,
    /// The links are behind a button, and the rest fits.
    Menu,
    /// The links are behind a button, and the rest needs more than one line.
    MenuWrap,
}

/// What a layer has to know about the frame around it.
#[derive(Clone, Debug)]
struct Around {
    auto: Option<AutoLayout>,
    size: Vec2,
    /// The width for children as it was drawn.
    inner: f32,
    /// The same on the widths that decide.
    rooms: [f32; 2],
    ways: [Way; 2],
    /// The width of the frame of the page.
    width: f32,
    /// The frame of the page itself is around.
    page: bool,
    hugs: bool,
    /// Children are placed in a box of this width that grows and shrinks as a whole.
    scaled: Option<f32>,
    /// Some children are placed, and the others have to keep their place in front of or behind them.
    loose: bool,
    kids: usize,
    /// Which children stay in place while the page scrolls.
    fixed: Vec<NodeId>,
    sticky: Vec<NodeId>,
}

/// The frames a layer has on each width, and in the variants shown on hover and press.
#[derive(Clone, Copy, Debug, Default)]
struct Same {
    ids: [Option<NodeId>; 3],
    over: [Option<NodeId>; 2],
}

pub struct Builder<'a> {
    pub doc: &'a Document,
    /// The same document in its dark mode.
    pub dark: Option<&'a Document>,
    pub nudges: &'a Nudges,
    pub pages: &'a [PagePlan],
    pub sheet: Sheet,
    pub assets: Assets<'a>,
    /// Names of the attributes for the modes of each collection.
    pub modes: Vec<crate::ops::ModeAttribute>,
    pub font: String,
    tags: HashMap<NodeId, &'static str>,
    anchors: HashMap<NodeId, String>,
    /// Frames that open over the page, by the name of their element.
    overlays: Vec<(NodeId, String)>,
    page: usize,
    menus: usize,
    /// A menu that leads to a part of its own page has to close.
    pub closes: bool,
    /// The height of what stays at the top while the page scrolls.
    pub above: std::cell::Cell<f32>,
    seen: usize,
    /// What is made now is in a band that moves.
    in_band: bool,
    /// Texts of entries that become elements, in Markdown.
    pub bodies: HashMap<NodeId, String>,
    /// The pictures these texts name, by the path in them.
    pub named: HashMap<NodeId, std::collections::BTreeMap<String, String>>,
    /// Where the forms of the page send to.
    pub sends: std::collections::BTreeSet<String>,
    /// The id and name of each field in the forms of the page, and of the fields that texts are the label of.
    fields: HashMap<NodeId, (String, String)>,
    labels: HashMap<NodeId, String>,
    submits: HashSet<NodeId>,
    in_form: bool,
}

fn is_menu(way: &Way) -> bool {
    matches!(way, Way::Menu | Way::MenuWrap)
}

fn row(a: &AutoLayout) -> bool {
    a.direction == LayoutDirection::Horizontal
}

/// The smallest a length gets on a phone.
fn least_pad(v: f32) -> f32 {
    if v > 24. { (v * 0.25).max(20.) } else { v }
}

fn least_tall(v: f32) -> f32 {
    if v > 40. { (v * 0.5).max(28.) } else { v }
}

fn least_gap(v: f32) -> f32 {
    if v > 32. { (v * 0.4).max(20.) } else { v }
}

/// A length that is `v` on a window as wide as the design and `least` on a phone.
fn fluid(v: f32, least: f32, width: f32) -> String {
    if width < WIDE || v - least < 1. {
        return px(v);
    }
    let slope = (v - least) / (width - 390.) * 100.;
    let slope = (slope * 1000.).ceil() / 1000.;
    let start = (v - slope * width / 100.).max(-9999.);
    let start = (start * 100.).ceil() / 100.;
    let sign = if start < 0. { "-" } else { "+" };
    format!("clamp({}, {}vw {sign} {}, {})", px(least), short(slope, 3), px(start.abs()), px(v))
}

fn fluid_at(v: f32, least: f32, width: f32, at: f32) -> f32 {
    if width < WIDE || v <= least { v } else { (least + (v - least) * (at - 390.) / (width - 390.)).clamp(least, v) }
}

fn words(name: &str) -> Vec<String> {
    super::plan::kebab(name).split('-').map(String::from).collect()
}

fn named(n: &Node, any: &[&str]) -> bool {
    words(&n.name).iter().any(|w| any.contains(&w.as_str()))
}

fn text(n: &Node) -> Option<&TextProps> {
    if let NodeKind::Text(t) = &n.kind { Some(t) } else { None }
}

fn hugs_width(n: &Node) -> bool {
    match &n.kind {
        NodeKind::Text(t) => t.auto_resize == TextAutoResize::WidthAndHeight,
        k => k.frame_props().and_then(|f| f.auto_layout).is_some_and(|a| if row(&a) { a.primary_sizing } else { a.counter_sizing } == Sizing::Hug),
    }
}

fn hugs_height(n: &Node) -> bool {
    match &n.kind {
        NodeKind::Text(t) => matches!(t.auto_resize, TextAutoResize::WidthAndHeight | TextAutoResize::Height),
        k => k.frame_props().and_then(|f| f.auto_layout).is_some_and(|a| if row(&a) { a.counter_sizing } else { a.primary_sizing } == Sizing::Hug),
    }
}

/// Left and top of the box before it is turned.
fn unturned(n: &Node) -> Vec2 {
    let half = Vec2::new(n.size.x / 2., n.size.y / 2.);
    let middle = n.transform.apply(half);
    Vec2::new(middle.x - half.x, middle.y - half.y)
}

impl<'a> Builder<'a> {
    pub fn new(doc: &'a Document, dark: Option<&'a Document>, nudges: &'a Nudges, pages: &'a [PagePlan], assets: Assets<'a>) -> Self {
        let mut sheet = Sheet::default();
        ["main", "menu", "menu-button", "menu-tablet", "overlay", "fill", "list", "inner", "still", "missing", "reveal", "prose"]
            .iter()
            .for_each(|n| sheet.reserve(n));
        ["only-desktop", "only-tablet", "only-phone", "not-desktop", "not-tablet", "not-phone"].iter().for_each(|n| sheet.reserve(n));
        Self {
            doc,
            dark,
            nudges,
            pages,
            sheet,
            assets,
            modes: crate::ops::mode_attributes(doc),
            font: String::new(),
            tags: HashMap::new(),
            anchors: HashMap::new(),
            overlays: Vec::new(),
            page: 0,
            menus: 0,
            closes: false,
            above: Default::default(),
            seen: 0,
            in_band: false,
            bodies: HashMap::new(),
            named: HashMap::new(),
            sends: Default::default(),
            fields: HashMap::new(),
            labels: HashMap::new(),
            submits: HashSet::new(),
            in_form: false,
        }
    }

    fn kids(&self, id: NodeId) -> Vec<NodeId> {
        self.doc.get(id).map(|n| n.children.iter().copied().filter(|c| self.doc.get(*c).is_some_and(|n| n.visible)).collect()).unwrap_or_default()
    }

    /// The body of one page.
    pub fn body(&mut self, index: usize) -> El {
        let plan = &self.pages[index];
        self.page = index;
        self.overlays.clear();
        self.anchors.clear();
        self.menus = 0;
        self.sends.clear();
        self.fields.clear();
        self.labels.clear();
        self.submits.clear();
        self.in_form = false;
        self.closes = false;
        self.seen = 0;
        self.name_anchors(plan.frame);
        self.name_tags(plan.frame);
        let ids = [Some(plan.frame), plan.page.tablet, plan.page.phone].map(|id| id.filter(|id| self.doc.get(*id).is_some()));
        let width = |id: Option<NodeId>| id.and_then(|id| self.doc.get(id)).map_or(1440., |n| n.size.x);
        let around = ids.map(|id| {
            let w = width(id.or(ids[0]));
            let rooms = WIDTHS.map(|r| r.min(w));
            Around {
                auto: None,
                size: Vec2::new(w, 0.),
                inner: w,
                rooms,
                ways: [Way::Same; 2],
                width: w,
                page: false,
                hugs: false,
                scaled: None,
                loose: false,
                kids: 1,
                fixed: Vec::new(),
                sticky: Vec::new(),
            }
        });
        let mut body = self.layer(Same { ids, over: [None; 2] }, &around, false, 0).unwrap_or_else(|| El::new("body"));
        body.tag = "body";
        let mut at = 0;
        while let Some((id, name)) = self.overlays.get(at).cloned() {
            at += 1;
            let n = &self.doc.nodes[&id];
            let mut a = around[0].clone();
            (a.width, a.inner, a.size) = (n.size.x, n.size.x, n.size);
            self.name_tags(id);
            if let Some(mut el) = self.layer(Same { ids: [Some(id), None, None], over: [None; 2] }, &[a.clone(), a.clone(), a], false, 1) {
                el.tag = "div";
                el.class = format!("{} overlay", el.class);
                el.attr("id", name);
                el.attr("popover", "");
                body.kids.push(Kid::El(el));
            }
        }
        body
    }

    fn name_anchors(&mut self, frame: NodeId) {
        let mut used = HashSet::new();
        let mut found = Vec::new();
        self.doc.walk(frame, |n, _| {
            if let Some(SiteLink::Layer(to)) = link_of(self.doc, n.id) {
                found.push(to);
            }
        });
        for to in found {
            let Some(n) = self.doc.get(to).filter(|_| !self.anchors.contains_key(&to)) else { continue };
            let base = match super::plan::kebab(&n.name) {
                s if s.is_empty() => "part".to_string(),
                s => s,
            };
            let name = std::iter::once(base.clone()).chain((2..).map(|i| format!("{base}-{i}"))).find(|s| used.insert(s.clone())).unwrap_or_default();
            self.anchors.insert(to, name);
        }
    }

    /// Finds what each layer means from its name, its place and its size.
    fn name_tags(&mut self, frame: NodeId) {
        let doc = self.doc;
        // A page is often one frame in another. Its sections are where it branches.
        let mut outer = frame;
        while let [one] = self.kids(outer).as_slice() {
            if self.kids(*one).is_empty() || is_vector_asset(doc, *one) {
                break;
            }
            outer = *one;
        }
        let parts = self.kids(outer);
        for (i, id) in parts.iter().enumerate() {
            let n = &doc.nodes[id];
            if n.kind.frame_props().is_none() || is_vector_asset(doc, *id) || self.kids(*id).is_empty() {
                continue;
            }
            let last = i > 0 && i + 1 == parts.len();
            let tag = if i <= 1
                && (named(n, &["header", "nav", "navbar", "navigation", "topbar", "menu"])
                    || (i == 0 && parts.len() > 2 && n.size.y <= 120.)
                    || (i == 0 && parts.len() > 1 && n.size.y <= 120. && self.has_link(*id)))
            {
                "header"
            } else if named(n, &["footer"]) || (last && parts.len() > 2 && n.size.y <= 160.) {
                "footer"
            } else {
                "section"
            };
            self.tags.insert(*id, tag);
        }
        let mut sizes: Vec<(f32, u16, usize, NodeId)> = Vec::new();
        let mut open = vec![(outer, false, false)];
        while let Some((id, head, link)) = open.pop() {
            let Some(n) = doc.get(id).filter(|n| n.visible || id == outer) else { continue };
            let own = self.tags.get(&id).copied();
            let head = head || own == Some("header") || props_of(doc, id).marquee > 0.;
            let kids = self.kids(id);
            let link = link || link_of(doc, id).is_some();
            if let Some(t) = text(n) {
                if !link && !head {
                    sizes.push((t.style.font_size, t.style.font_weight, t.content.chars().count(), id));
                }
                continue;
            }
            let short = kids.iter().filter(|k| text(&doc.nodes[*k]).is_some_and(|t| t.content.chars().count() < 24)).count();
            let is_row = n.kind.frame_props().and_then(|f| f.auto_layout).is_some_and(|a| row(&a));
            if own.is_none() && kids.len() >= 2 && short == kids.len() && (named(n, &["nav", "navigation", "menu", "links"]) || (head && is_row)) {
                self.tags.insert(id, "nav");
            } else if own.is_none() && !link && looks_like_button(doc, n, &kids) {
                self.tags.insert(id, "button");
                continue;
            } else if own.is_none() && kids.len() >= 3 && !is_vector_asset(doc, id) && alike(doc, &kids) {
                self.tags.insert(id, "ul");
                kids.iter().for_each(|k| {
                    self.tags.insert(*k, "li");
                });
            }
            open.extend(kids.into_iter().rev().map(|k| (k, head, link)));
        }
        let count: usize = sizes.iter().map(|s| s.2).sum();
        let mut by_size = sizes.clone();
        by_size.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut sum = 0;
        let usual = by_size.iter().find(|s| {
            sum += s.2;
            sum * 2 >= count
        });
        let usual = usual.map_or(16., |s| s.0).min(22.);
        let top = sizes.iter().fold(None, |best: Option<&(f32, u16, usize, NodeId)>, s| if best.is_none_or(|b| s.0 > b.0) { Some(s) } else { best }).copied();
        for (size, weight, long, id) in &sizes {
            let tag = match top {
                Some(t) if t.3 == *id => "h1",
                Some(t) if *long <= 160 && *size >= usual * 1.6 && *size >= t.0 * 0.45 => "h2",
                _ if *long <= 80 && *weight >= 500 && *size >= usual && starts_with_a_letter(doc, *id) && (*size >= usual * 1.2 || *weight >= 600) => "h3",
                _ => "p",
            };
            self.tags.insert(*id, tag);
        }
    }

    fn has_link(&self, id: NodeId) -> bool {
        let mut found = false;
        self.doc.walk(id, |n, _| found |= link_of(self.doc, n.id).is_some());
        found
    }

    fn tag(&self, n: &Node) -> &'static str {
        match props_of(self.doc, n.id).tag {
            SiteTag::Auto => self.tags.get(&n.id).copied().unwrap_or(if text(n).is_some() { "p" } else { "div" }),
            SiteTag::Div => "div",
            SiteTag::Header => "header",
            SiteTag::Nav => "nav",
            SiteTag::Section => "section",
            SiteTag::Article => "article",
            SiteTag::Aside => "aside",
            SiteTag::Footer => "footer",
            SiteTag::List => "ul",
            SiteTag::Button => "button",
            SiteTag::H1 => "h1",
            SiteTag::H2 => "h2",
            SiteTag::H3 => "h3",
            SiteTag::P => "p",
        }
    }

    // How much room a layer needs

    /// The width below which a layer gets hard to use, on the window `at`.
    fn need(&self, id: NodeId, width: f32, at: usize, level: usize) -> f32 {
        let Some(n) = self.doc.get(id).filter(|_| level < MAX_LEVELS) else { return 0. };
        let w = n.size.x;
        if is_vector_asset(self.doc, id) {
            return w;
        }
        if let Some(t) = text(n) {
            let size = t.style.font_size;
            let now = fluid_at(size, least_font(t), width, WIDTHS[at]) / size.max(1.);
            return if hugs_width(n) && stays_whole(t) { w * now } else { (w * now).min(9. * size * now) };
        }
        let kids = self.kids(id).into_iter().filter(|k| !self.doc.nodes[k].layout_child.absolute && !(at == 1 && self.hides(*k)));
        let kids: Vec<NodeId> = kids.collect();
        let Some(a) = n.kind.frame_props().and_then(|f| f.auto_layout) else { return if w > 200. { 200. } else { w } };
        let needs: Vec<f32> = kids.iter().map(|k| self.need(*k, width, at, level + 1)).collect();
        let pad = fluid_at(a.padding[1], least_pad(a.padding[1]), width, WIDTHS[at]) + fluid_at(a.padding[3], least_pad(a.padding[3]), width, WIDTHS[at]);
        let inside = match row(&a) && !a.wrap {
            true => needs.iter().sum::<f32>() + a.item_spacing.clamp(0., 24.) * needs.len().saturating_sub(1) as f32,
            false => needs.iter().copied().fold(0., f32::max),
        };
        (inside + pad).min(w.max(inside + pad))
    }

    /// The width that a child of a row should have at least.
    fn good(&self, id: NodeId, width: f32, at: usize) -> f32 {
        let n = &self.doc.nodes[&id];
        let need = self.need(id, width, at, 0);
        let is_small = n.size.x <= 160. || is_vector_asset(self.doc, id) || (hugs_width(n) && text(n).is_none_or(stays_whole));
        if is_small { need } else { need.max(n.size.x.min(240.)) }
    }

    fn ways(&self, n: &Node, rooms: [f32; 2], width: f32) -> [Way; 2] {
        let Some(a) = n.kind.frame_props().and_then(|f| f.auto_layout) else { return [Way::Same; 2] };
        let kids: Vec<NodeId> = self.kids(n.id).into_iter().filter(|k| !self.doc.nodes[k].layout_child.absolute).collect();
        let chosen = match props_of(self.doc, n.id).narrow {
            SiteNarrow::Stack => Some(Way::Stack),
            SiteNarrow::Reverse => Some(Way::Reverse),
            SiteNarrow::Wrap => Some(Way::Wrap),
            SiteNarrow::Pairs => Some(Way::Columns(2)),
            SiteNarrow::Scroll => Some(Way::Scroll),
            SiteNarrow::Keep | SiteNarrow::Menu => Some(Way::Same),
            SiteNarrow::Auto | SiteNarrow::Hide => None,
        };
        if let Some(way) = chosen {
            return [self.way(n, &a, &kids, rooms[0], width, 0), way];
        }
        [0, 1].map(|i| match self.way(n, &a, &kids, rooms[i], width, i) {
            Way::Same => Way::Same,
            _ if kids.iter().any(|k| self.can_be_menu(*k)) => {
                let rest: Vec<f32> = kids.iter().filter(|k| !self.can_be_menu(**k) && !(i == 1 && self.hides(**k))).map(|k| self.good(*k, width, i)).collect();
                let all = rest.iter().sum::<f32>() + MENU_BUTTON + a.item_spacing.clamp(8., 16.) * rest.len() as f32;
                // The smallest phones are 40 narrower than the one that decides.
                if all > rooms[i] - 40. { Way::MenuWrap } else { Way::Menu }
            }
            way => way,
        })
    }

    fn hides(&self, id: NodeId) -> bool {
        props_of(self.doc, id).narrow == SiteNarrow::Hide
    }

    /// Whether these are the links of a header.
    fn can_be_menu(&self, id: NodeId) -> bool {
        let Some(n) = self.doc.get(id) else { return false };
        match props_of(self.doc, id).narrow {
            SiteNarrow::Menu => true,
            SiteNarrow::Auto => {
                self.tag(n) == "nav"
                    && std::iter::successors(n.parent, |p| self.doc.get(*p)?.parent).any(|p| self.doc.get(p).is_some_and(|p| self.tag(p) == "header"))
            }
            _ => false,
        }
    }

    fn way(&self, n: &Node, a: &AutoLayout, kids: &[NodeId], room: f32, width: f32, at: usize) -> Way {
        if !row(a) || kids.len() < 2 || a.wrap || width < 480. {
            return Way::Same;
        }
        let gap = fluid_at(a.item_spacing.max(0.), least_gap(a.item_spacing), width, WIDTHS[at]).min(if a.primary_align == LayoutAlign::SpaceBetween {
            16.
        } else {
            1e6
        });
        let good: Vec<f32> = kids.iter().map(|k| self.good(*k, width, at)).collect();
        let sum: f32 = good.iter().sum::<f32>() + gap * (kids.len() - 1) as f32;
        let fills = kids.iter().filter(|k| self.doc.nodes[k].layout_child.horizontal == Sizing::Fill || self.doc.nodes[k].layout_child.grow > 0.).count();
        let most = good.iter().copied().fold(0., f32::max);
        let first = self.doc.nodes[&kids[0]].size.x;
        let equal = kids.iter().all(|k| (self.doc.nodes[k].size.x - first).abs() < first * 0.05 + 1.);
        // Children that share the room get the same part of it each.
        let inner = n.size.x - a.padding[1] - a.padding[3];
        let shares =
            |k: &NodeId| self.doc.nodes[k].layout_child.horizontal != Sizing::Fill && !hugs_width(&self.doc.nodes[k]) && self.doc.nodes[k].size.x > 160.;
        let given = |k: &NodeId| self.doc.nodes[k].size.x.min(room * self.doc.nodes[k].size.x / inner.max(1.));
        let tight = kids.iter().zip(&good).any(|(k, g)| shares(k) && given(k) < *g);
        let sum: f32 = if tight { f32::MAX } else { sum + kids.iter().zip(&good).filter(|(k, _)| shares(k)).map(|(k, g)| given(k) - g).sum::<f32>() };
        let sum = if fills == kids.len() { most * kids.len() as f32 + gap * (kids.len() - 1) as f32 } else { sum };
        if sum <= room {
            return Way::Same;
        }
        let small = kids.iter().all(|k| self.doc.nodes[k].size.x <= 360. && hugs_width(&self.doc.nodes[k]) || self.doc.nodes[k].size.x <= 120.);
        if small && most <= room {
            return Way::Wrap;
        }
        let fit = ((room + gap) / (most + gap)).floor() as u32;
        if equal && kids.len() > 2 && fit >= 2 { Way::Columns(fit.min(kids.len() as u32 - 1)) } else { Way::Stack }
    }

    // Style

    fn var(&self, n: &Node, key: &str) -> Option<String> {
        self.doc.variables.get(n.variables.bindings.get(key)?).map(css_variable_reference)
    }

    fn is_full(&self, n: &Node, a: &Around) -> bool {
        let down = a.auto.is_some_and(|al| !row(&al));
        !n.layout_child.absolute && a.scaled.is_none() && !hugs_width(n) && down && !a.hugs && n.size.x >= a.inner * 0.97
    }

    fn fills(&self, n: &Node, a: &Around) -> bool {
        let Some(al) = a.auto.filter(|_| !n.layout_child.absolute) else { return false };
        n.layout_child.horizontal == Sizing::Fill || (row(&al) && n.layout_child.grow > 0.) || self.is_full(n, a)
    }

    /// The width a layer gets when there is `room`.
    fn width_in(&self, n: &Node, a: &Around, at: usize) -> f32 {
        let room = a.rooms[at];
        let Some(al) = a.auto else { return if a.scaled.is_some() { n.size.x } else { n.size.x.min(room) } };
        if !self.fills(n, a) {
            return n.size.x.min(room);
        }
        let gap = al.item_spacing.max(0.);
        match a.ways[at] {
            Way::Columns(k) => (room - gap * (k - 1) as f32) / k as f32,
            Way::Same if row(&al) => ((room - gap * a.kids.saturating_sub(1) as f32) * n.size.x / a.inner.max(1.)).clamp(1., room.max(1.)),
            _ => room,
        }
    }

    fn inside(&self, n: &Node, a: &Around) -> Around {
        let auto = n.kind.frame_props().and_then(|f| f.auto_layout);
        let p = auto.map(|a| a.padding).unwrap_or_default();
        let is_page = a.auto.is_none() && !a.page && a.size.y == 0.;
        let rooms = [0, 1].map(|i| {
            let w = if is_page { a.rooms[i] } else { self.width_in(n, a, i) };
            (w - fluid_at(p[1], least_pad(p[1]), a.width, WIDTHS[i]) - fluid_at(p[3], least_pad(p[3]), a.width, WIDTHS[i])).max(40.)
        });
        let proto = prototype_of(self.doc, n.id);
        let scaled = if a.scaled.is_some() {
            a.scaled
        } else if auto.is_none() && !self.kids(n.id).is_empty() {
            Some(n.size.x)
        } else {
            None
        };
        Around {
            auto,
            size: n.size,
            inner: n.size.x - p[1] - p[3],
            rooms,
            ways: self.ways(n, rooms, a.width),
            width: a.width,
            page: is_page,
            hugs: hugs_width(n) && !is_page,
            scaled,
            loose: self.kids(n.id).iter().any(|k| self.doc.nodes[k].layout_child.absolute),
            kids: self.kids(n.id).iter().filter(|k| !self.doc.nodes[k].layout_child.absolute).count(),
            fixed: proto.fixed_children.clone(),
            sticky: proto.sticky_children.clone(),
        }
    }

    /// The whole style of a layer at the drawn width, on tablets and on phones.
    fn looks(&mut self, n: &Node, a: &Around, inner: &Around) -> [Decls; 3] {
        let doc = self.doc;
        let is_page = inner.page;
        let asset = is_vector_asset(doc, n.id) && !self.fields.contains_key(&n.id);
        let photo = picture(n).is_some() && !is_page;
        let mut d = Decls::default();
        let (mut tablet, mut phone) = (Decls::default(), Decls::default());
        let children = self.kids(n.id);
        let flow = children.iter().any(|k| !doc.nodes[k].layout_child.absolute);
        let whole = is_page || self.is_full(n, a);

        if let Some(al) = inner.auto.filter(|_| !asset && !photo && text(n).is_none()) {
            self.lay_out(n, &al, a, inner, whole, &mut d, [&mut tablet, &mut phone]);
        } else if inner.scaled.is_some() && a.scaled.is_none() && !asset && !children.is_empty() {
            d.set("container-type", "inline-size");
        }
        let holds = children.iter().any(|k| doc.nodes[k].layout_child.absolute) || (inner.auto.is_none() && !children.is_empty());
        if holds && !asset {
            d.set("position", "relative");
        }
        if !is_page {
            self.place(n, a, inner, flow && !asset, asset || photo, whole, &mut d, [&mut tablet, &mut phone]);
        } else {
            d.set("min-height", "100vh");
        }
        if let Some(place) = doc.turned_place(n.id).filter(|_| !is_page && d.get("z-index").is_none()) {
            d.set("z-index", place.to_string());
        }
        if inner.auto.is_some_and(|l| l.reverse_z) && !asset {
            d.set("isolation", "isolate");
        }
        if let Some(t) = text(n) {
            self.write_text(n, t, a, &mut d);
        }
        self.paint(n, asset, photo, &mut d);
        if is_page && d.get("overflow").is_some() {
            d.drop("overflow");
            d.drop("min-width");
            d.set("overflow-x", "clip");
        }
        match prototype_of(doc, n.id).overflow {
            Overflow::None => {}
            _ if is_page => {}
            Overflow::Horizontal => d.set("overflow-x", "auto"),
            Overflow::Vertical => d.set("overflow-y", "auto"),
            Overflow::Both => d.set("overflow", "auto"),
        }
        if !is_page && prototype_of(doc, n.id).overflow != Overflow::None && !hugs_height(n) {
            d.drop("min-height");
            d.set("height", px(n.size.y));
        }
        if props_of(doc, n.id).narrow == SiteNarrow::Hide {
            phone.set("display", "none");
        }
        if let Some(w) = a.scaled {
            d.scaled(w);
            (tablet, phone) = Default::default();
        }
        let tablet = d.clone().with(&tablet);
        let phone = d.clone().with(&phone);
        [d, tablet, phone]
    }

    #[allow(clippy::too_many_arguments)]
    fn lay_out(&self, n: &Node, al: &AutoLayout, a: &Around, inner: &Around, whole: bool, d: &mut Decls, small: [&mut Decls; 2]) {
        d.set("display", "flex");
        d.set("flex-direction", if row(al) { "row" } else { "column" });
        let [t, r, b, l] = al.padding;
        let side = |v: f32, key: &str, least: fn(f32) -> f32| self.var(n, key).unwrap_or_else(|| fluid(v, least(v), a.width));
        if t + r + b + l > 0. {
            let vertical = [side(t, "paddingTop", least_tall), side(b, "paddingBottom", least_tall)];
            let mut across = [side(r, "paddingRight", least_pad), side(l, "paddingLeft", least_pad)];
            // Backgrounds reach the edges of a wide window, and what is in them stays as wide as it was drawn.
            if whole && (a.page || inner.page) && a.width >= WIDE && (l - r).abs() < 1. && l >= 24. {
                across = across.map(|v| format!("max({v}, calc((100% - {}) / 2))", px(inner.inner)));
            }
            let same = vertical[0] == vertical[1] && across[0] == across[1];
            let v = if same && vertical[0] == across[0] {
                vertical[0].clone()
            } else if same {
                format!("{} {}", vertical[0], across[0])
            } else if across[0] == across[1] {
                format!("{} {} {}", vertical[0], across[0], vertical[1])
            } else {
                format!("{} {} {} {}", vertical[0], across[0], vertical[1], across[1])
            };
            d.set("padding", v);
        }
        let between = al.primary_align == LayoutAlign::SpaceBetween;
        let gap = |v: f32| fluid(v, least_gap(v), a.width);
        if between {
            d.set("justify-content", "space-between");
            if !al.wrap && row(al) && inner.kids > 1 {
                d.set("gap", px(al.item_spacing.clamp(0., 16.).max(8.)));
            }
        } else {
            match al.primary_align {
                LayoutAlign::Center => d.set("justify-content", "center"),
                LayoutAlign::End => d.set("justify-content", "flex-end"),
                _ => {}
            }
            if al.item_spacing > 0. && inner.kids > 1 {
                d.set("gap", self.var(n, "itemSpacing").unwrap_or_else(|| gap(al.item_spacing)));
            }
        }
        d.set(
            "align-items",
            match al.counter_align {
                LayoutAlign::Start | LayoutAlign::SpaceBetween => "flex-start",
                LayoutAlign::Center => "center",
                LayoutAlign::End => "flex-end",
                LayoutAlign::Baseline => "baseline",
            },
        );
        if al.columns > 0 {
            d.set("display", "grid");
            d.set("grid-template-columns", format!("repeat({}, minmax(0, 1fr))", al.columns));
            d.set("gap", format!("{} {}", gap(al.counter_spacing), gap(al.item_spacing)));
            // A phone has no room for more than one.
            if al.columns > 1 {
                small[1].set("grid-template-columns", "1fr");
            }
        }
        if al.wrap {
            d.set("flex-wrap", "wrap");
            d.set("align-content", "flex-start");
            let (r, c) = if row(al) { (al.counter_spacing, al.item_spacing) } else { (al.item_spacing, al.counter_spacing) };
            if r != c && !between {
                d.set("gap", format!("{} {}", gap(r), gap(c)));
            }
        }
        for (way, s) in inner.ways.iter().zip(small) {
            match way {
                Way::Same => {}
                Way::Menu => s.set("justify-content", "flex-start"),
                Way::MenuWrap => {
                    s.set("justify-content", "flex-start");
                    s.set("flex-wrap", "wrap");
                    for (side, v) in [("padding-top", t), ("padding-bottom", b)] {
                        if v < 12. {
                            s.set(side, "12px");
                        }
                    }
                }
                Way::Wrap => {
                    s.set("flex-wrap", "wrap");
                    s.set("row-gap", px(al.item_spacing.clamp(12., 24.)));
                }
                Way::Columns(_) => {
                    s.set("flex-wrap", "wrap");
                    s.set("align-items", "stretch");
                }
                Way::Scroll => {
                    s.set("overflow-x", "auto");
                    s.set("scrollbar-width", "none");
                }
                Way::Stack | Way::Reverse => {
                    s.set("flex-direction", if *way == Way::Stack { "column" } else { "column-reverse" });
                    s.set("justify-content", "flex-start");
                    // Across a column, the middle is the middle of the page. Only a page drawn that way has that.
                    let centered = al.primary_align == LayoutAlign::Center;
                    s.set("align-items", if centered { "center" } else { "flex-start" });
                    if between || al.item_spacing < 16. {
                        s.set("gap", px(24.));
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn place(&self, n: &Node, a: &Around, inner: &Around, flow: bool, picture: bool, whole: bool, d: &mut Decls, small: [&mut Decls; 2]) {
        let doc = self.doc;
        let asset = is_vector_asset(doc, n.id) && !self.fields.contains_key(&n.id);
        let bounds = render_bounds(doc, n.id);
        let line = matches!(n.kind, NodeKind::Line);
        let (mut w, mut h) = (n.size.x, if line { 0. } else { n.size.y });
        let at = unturned(n);
        let [tablet, phone] = small;
        let share = |v: f32, of: f32| format!("{}%", short(v / of.max(1.) * 100., 3));
        if asset {
            (w, h) = (bounds.w, bounds.h);
            let sides = [bounds.y, n.size.x - bounds.x - bounds.w, n.size.y - bounds.y - bounds.h, bounds.x];
            if sides.iter().any(|v| v.abs() > 0.01) {
                d.set("margin", sides.map(px).join(" "));
                d.set("transform-origin", format!("{} {}", px(n.size.x / 2. - bounds.x), px(n.size.y / 2. - bounds.y)));
            }
        }
        if a.auto.is_none() || n.layout_child.absolute {
            d.set("position", if a.fixed.contains(&n.id) { "fixed" } else { "absolute" });
            if a.auto.is_none() && a.scaled.is_some() {
                let whole = Vec2::new(a.size.x, a.size.y);
                d.set("left", share(at.x, whole.x));
                d.set("top", share(at.y, whole.y));
                d.set("width", share(w, whole.x));
                if !hugs_height(n) || picture {
                    d.set("height", share(h, whole.y));
                } else if hugs_width(n) {
                    d.set("width", "max-content");
                }
                return;
            }
            let (r, b) = (a.size.x - at.x - n.size.x, a.size.y - at.y - n.size.y);
            let middle = |v: f32, size: f32, of: f32| format!("calc(50% + {})", px(v + size / 2. - of / 2. - size / 2.));
            match n.constraints.horizontal {
                Constraint::Min => d.set("left", px(at.x)),
                Constraint::Max => d.set("right", px(r)),
                Constraint::Center => d.set("left", middle(at.x, n.size.x, a.size.x)),
                Constraint::Stretch => {
                    d.set("left", px(at.x));
                    if picture || asset {
                        d.set("width", if at.x.abs() + r.abs() < 1. { "100%".into() } else { format!("calc(100% - {})", px(at.x + r)) })
                    } else {
                        d.set("right", px(r))
                    }
                }
                Constraint::Scale => {
                    d.set("left", share(at.x, a.size.x));
                    d.set("width", share(w, a.size.x));
                }
            }
            match n.constraints.vertical {
                Constraint::Min => d.set("top", px(at.y)),
                Constraint::Max => d.set("bottom", px(b)),
                Constraint::Center => d.set("top", middle(at.y, n.size.y, a.size.y)),
                Constraint::Stretch => {
                    d.set("top", px(at.y));
                    if picture { d.set("height", format!("calc(100% - {})", px(at.y + b))) } else { d.set("bottom", px(b)) }
                }
                Constraint::Scale => {
                    d.set("top", share(at.y, a.size.y));
                    d.set("height", share(h, a.size.y));
                }
            }
            let stretch = |c: Constraint| matches!(c, Constraint::Stretch | Constraint::Scale);
            if !stretch(n.constraints.horizontal) && (!hugs_width(n) || asset) {
                d.set("width", px(w));
            }
            if !stretch(n.constraints.vertical) && (!hugs_height(n) || asset) {
                d.set("height", px(h));
            }
            if a.fixed.contains(&n.id) {
                d.set("z-index", "10");
            }
            return;
        }
        let Some(al) = a.auto else { return };
        let across = row(&al);
        let fills = self.fills(n, a);
        let mut soft = true;
        if fills && across {
            d.set("flex", "1 1 0");
            d.set("min-width", "0");
        } else if fills {
            d.set("width", "100%");
        } else if asset {
            d.set("width", px(w));
            d.set("flex-shrink", "0");
            soft = false;
        } else if !hugs_width(n) {
            // Next to a layer that takes the rest, a wide one keeps its share of the row.
            let share = across && !al.wrap && w > 160. && a.width >= WIDE && a.inner > w;
            d.set("width", self.var(n, "width").unwrap_or_else(|| if share { format!("min({}, {}%)", px(w), short(w / a.inner * 100., 2)) } else { px(w) }));
            d.set("max-width", "100%");
            if w <= 160. {
                d.set("flex-shrink", "0");
                soft = false;
            } else if across {
                d.set("min-width", "0");
            }
        } else {
            d.set("max-width", "100%");
            // A line that was not broken in the design keeps its length next to others.
            if across && text(n).is_none() && a.ways == [Way::Same; 2] && n.size.x < 320. {
                d.set("flex-shrink", "0");
            }
        }
        for (way, s) in a.ways.iter().zip([tablet, phone]) {
            match way {
                Way::Columns(k) => {
                    let gap = fluid(al.item_spacing.max(0.), least_gap(al.item_spacing), a.width);
                    s.set(
                        "flex",
                        if *k == 1 {
                            "1 1 100%".into()
                        } else {
                            format!("1 1 calc((100% - {}) / {k})", if *k == 2 { gap } else { format!("{} * {gap}", k - 1) })
                        },
                    );
                    s.set("max-width", "100%");
                }
                Way::Stack | Way::Reverse if fills => {
                    s.set("flex", "none");
                    s.set("width", "100%");
                }
                Way::Stack | Way::Reverse if soft && n.size.x > 240. && !hugs_width(n) => s.set("width", "100%"),
                Way::Stack | Way::Reverse | Way::Wrap | Way::Menu | Way::MenuWrap if soft && !hugs_width(n) => s.set("width", px(w)),
                Way::Menu | Way::MenuWrap => {
                    if n.parent.and_then(|p| self.kids(p).first().copied()) == Some(n.id) {
                        s.set("margin-right", "auto");
                    } else if *way == Way::MenuWrap {
                        // The button stays next to the logo, and the rest goes below.
                        s.set("order", "100");
                    }
                }
                Way::Scroll => {
                    s.set("flex", "none");
                    s.set("width", if fills { "min(78vw, 320px)".into() } else { px(w.min(320.)) });
                }
                _ => {}
            }
        }
        let c = n.layout_child;
        for (property, v) in [("min-width", c.min_w), ("max-width", c.max_w), ("min-height", c.min_h), ("max-height", c.max_h)] {
            match v {
                Some(v) if property.ends_with("width") => d.set(property, format!("min({}, 100%)", px(v))),
                Some(v) => d.set(property, px(v)),
                None => {}
            }
        }
        let fill_h = c.vertical == Sizing::Fill || (!across && c.grow > 0.);
        if picture {
            if asset || !soft || (h < 40. && !fills) {
                d.set("height", px(h));
            } else {
                d.set("height", "auto");
                d.set("aspect-ratio", format!("{} / {}", short(w, 2), short(h, 2)));
            }
        } else if fill_h && across {
            d.set("align-self", "stretch");
        } else if fill_h {
            d.set("flex", "1 1 auto");
        } else if inner.scaled.is_some() && a.scaled.is_none() && !flow {
            d.set("height", px(h));
        } else if inner.scaled.is_some() && a.scaled.is_none() {
            d.set("aspect-ratio", format!("{} / {}", short(w, 2), short(h, 2)));
            if fills && w >= 160. && whole {
                d.set("height", "auto");
            }
        } else if line {
            d.set("height", "0");
        } else if !hugs_height(n) {
            let h = self.var(n, "height").unwrap_or_else(|| if h > 320. && flow { fluid(h, h * 0.6, a.width) } else { px(h) });
            if text(n).is_none() || matches!(&n.kind, NodeKind::Text(t) if t.style.align_v != TextAlignV::Top) {
                d.set(if flow || text(n).is_some() { "min-height" } else { "height" }, h);
            }
        }
        if let Some(nudge) = self.nudges.get(&n.id) {
            if nudge.center {
                d.set("align-self", "center");
            }
            if nudge.top > 0. {
                d.set("margin-top", fluid(nudge.top, least_gap(nudge.top), a.width));
            }
            if nudge.left > 0. {
                d.set(
                    "margin-left",
                    if a.width >= WIDE && nudge.left > 40. {
                        format!("clamp(0px, {}vw, {})", short(nudge.left / a.width * 100., 3), px(nudge.left))
                    } else {
                        px(nudge.left)
                    },
                );
            }
        }
        if a.sticky.contains(&n.id) || a.fixed.contains(&n.id) {
            d.set("position", "sticky");
            d.set("top", "0");
            self.above.set(self.above.get().max(if n.size.y < 200. { n.size.y } else { 0. }));
            d.set("z-index", "10");
        } else if a.loose {
            d.set("position", "relative");
        }
    }

    fn write_text(&self, n: &Node, t: &TextProps, a: &Around, d: &mut Decls) {
        for (p, v) in declarations(css_for(self.doc, n.id)) {
            if !is_place(&p) && p != "background" {
                d.set(&p, v);
            }
        }
        if let Some(b) = declarations(css_for(self.doc, n.id)).into_iter().find(|x| x.0 == "background") {
            // Before `background-clip`, which it would undo.
            d.0.insert(0, b);
        }
        plain_text(d, &self.font);
        if d.get("font-family").is_some() {
            d.set("font-family", font_stack(&t.style.font_family));
        }
        let size = t.style.font_size;
        let least = least_font(t);
        if a.scaled.is_none() && a.width >= WIDE && size - least >= 1. && !n.variables.bindings.contains_key("fontSize") {
            d.set("font-size", fluid(size, least, a.width));
            if let LineHeight::Pixels(h) = t.style.line_height
                && !n.variables.bindings.contains_key("lineHeight")
            {
                d.set("line-height", short(h / size, 4));
            }
            if t.style.letter_spacing != 0. && !n.variables.bindings.contains_key("letterSpacing") {
                d.set("letter-spacing", format!("{}em", short(t.style.letter_spacing / size, 4)));
            }
        }
        if hugs_width(n) && (stays_whole(t) || a.scaled.is_some()) {
            d.set("white-space", "nowrap");
        }
        if t.auto_resize == TextAutoResize::Truncate {
            let lines = t.max_lines.unwrap_or(1).max(1);
            [
                ("display", "-webkit-box".to_string()),
                ("-webkit-box-orient", "vertical".into()),
                ("-webkit-line-clamp", lines.to_string()),
                ("overflow", "hidden".into()),
            ]
            .into_iter()
            .for_each(|(p, v)| d.set(p, v));
        } else if !hugs_height(n) && t.style.align_v != TextAlignV::Top {
            d.set("align-content", if t.style.align_v == TextAlignV::Center { "center" } else { "end" });
        }
    }

    /// Fills, strokes, corners and effects.
    fn paint(&mut self, n: &Node, asset: bool, photo: bool, d: &mut Decls) {
        if text(n).is_some() {
            let css: Vec<_> = d.0.clone();
            for (p, v) in css {
                if v.contains("/assets/") {
                    let v = self.with_pictures(n, &n_text_fills(n), v);
                    d.set(&p, v);
                }
            }
            return;
        }
        for (p, v) in declarations(css_for(self.doc, n.id)) {
            let keep = if asset { matches!(p.as_str(), "transform" | "mix-blend-mode") } else { !is_place(&p) && !(photo && p == "background") };
            if !keep || (p == "margin" && !matches!(n.kind, NodeKind::Line)) {
                continue;
            }
            let v = if v.contains("/assets/") { self.with_pictures(n, &n.fills, v) } else { v };
            if p == "overflow" && v == "hidden" {
                // A box that can scroll would hold back what follows the scrolling of the page.
                d.set("overflow", "clip");
                if d.get("min-width").is_none() {
                    d.set("min-width", "0");
                }
                continue;
            }
            if p == "backdrop-filter" {
                d.set("-webkit-backdrop-filter", v.clone());
            }
            d.set(&p, v);
        }
        if photo {
            d.set(
                "object-fit",
                if matches!(picture(n).map(|p| &p.kind), Some(PaintKind::Image { scale_mode: vds_doc::ImageScaleMode::Fit, .. })) {
                    "contain"
                } else {
                    "cover"
                },
            );
        }
    }

    /// Points the pictures of a value at the files of the site.
    fn with_pictures(&mut self, n: &Node, fills: &[Paint], mut v: String) -> String {
        for p in fills.iter().chain(&n.stroke.paints) {
            if let PaintKind::Image { image_ref, .. } = &p.kind {
                let old = format!("url(/assets/{})", picture_name(self.doc, n, image_ref));
                if v.contains(&old) {
                    let new = self.assets.picture(self.doc, n, p).map(|f| format!("url(\"{f}\")"));
                    match new {
                        Some(new) => v = v.replace(&old, &new),
                        None => v = without_layer(&v, &old),
                    }
                }
            }
        }
        // A picture that is only partly there shows the page through, as in the app.
        v.replace(") lightgray ", ") ")
    }

    // Elements

    fn layer(&mut self, same: Same, around: &[Around; 3], linked: bool, level: usize) -> Option<El> {
        let doc = self.doc;
        let id = same.ids[0]?;
        let n = doc.get(id).filter(|n| n.visible || level == 0)?;
        self.seen += 1;
        if level > MAX_LEVELS || self.seen > 50_000 {
            return None;
        }
        let props = props_of(doc, id).into_owned();
        let own = |v: usize| same.ids[v].and_then(|i| doc.get(i)).filter(|_| v == 0 || same.ids[v] != same.ids[0]);
        let form = props.form.as_ref().filter(|_| !linked && !self.in_form && level > 0);
        if form.is_some() {
            self.name_fields(id);
        }
        let inner = [0, 1, 2].map(|v| match own(v) {
            Some(n) => self.inside(n, &around[v]),
            None => self.inside(n, &around[0]),
        });
        let [base, mut tablet, mut phone] = self.looks(n, &around[0], &inner[0]);
        for (v, slot) in [(1, &mut tablet), (2, &mut phone)] {
            if let Some(m) = own(v) {
                *slot = self.looks(m, &around[v], &inner[v])[0].clone();
            }
        }
        if same.ids[2].is_none() && own(1).is_some() && doc.get(id).is_some() {
            // A phone without a frame of its own follows the drawing for the desktop.
            phone = self.looks(n, &around[0], &inner[0])[2].clone();
        }
        let mut look = Look { tablet: tablet.over(&base), phone: phone.over(&tablet), base: base.clone(), ..Default::default() };

        let mut el = El::new(self.tag(n));
        let href = self.target(id);
        let leads = !linked && !matches!(href, To::Nowhere);
        let is_button = !linked && (el.tag == "button" || matches!(href, To::Open(_) | To::Close(_)));
        let inline = linked || leads || is_button;
        let mut sibling = Vec::new();
        if let (Some(f), Some((id, name))) = (&props.field, self.fields.get(&id).cloned()) {
            let label = super::forms::label_of(doc, n.id);
            el = super::forms::element(f, &id, &name, &label, self.labels.values().any(|l| *l == id));
            self.field_look(n, f.kind, &inner[0], &mut look);
        } else if is_vector_asset(doc, id) {
            el = self.drawing(n, &props);
        } else if let Some(p) = picture(n).filter(|_| !inner[0].page) {
            el = El::new("img");
            let src = self.assets.picture(doc, n, p)?;
            el.attr("src", self.up() + &src);
            el.attr("alt", props.alt.clone().unwrap_or_default());
            el.attr("width", short(n.size.x, 0));
            el.attr("height", short(n.size.y, 0));
            let smaller = self.assets.smaller(doc, p);
            if !smaller.is_empty() {
                let up = self.up();
                let set: Vec<String> = smaller.iter().map(|(path, w)| format!("{up}{path} {w}w")).collect();
                el.attr("srcset", set.join(", "));
                el.attr("sizes", format!("(max-width: {}px) 100vw, {}px", crate::site::NARROW, short(n.size.x, 0)));
            }
            if doc.world_transform(id).ty - doc.world_transform(self.pages[self.page].frame).ty > 900. {
                el.attr("loading", "lazy");
            }
        } else if let Some(to) = self.labels.get(&id).cloned().filter(|_| text(n).is_some()) {
            el = El::new("label");
            el.attr("for", to);
            el.kids = text(n).map(|t| vec![Kid::Text(self.runs(n, t, 0..t.content.len()))]).unwrap_or_default();
        } else if let Some(body) = self.bodies.get(&id).cloned().filter(|_| !inline) {
            el.tag = "div";
            look.kind = "prose";
            for l in [&mut look.base, &mut look.tablet, &mut look.phone] {
                l.drop("white-space");
            }
            el.kids = self.prose(n, &body);
        } else if let Some(t) = text(n) {
            el.kids = self.words(n, t, &mut el.tag, linked || is_button);
        } else {
            // Bands in bands would double the page again and again.
            let moves = props.marquee > 0. && !self.in_band && inner[0].auto.is_some_and(|a| row(&a));
            self.in_band |= moves;
            let outer = self.in_form;
            self.in_form |= form.is_some();
            let kids = self.children(same, &inner, &mut look, inline, level);
            self.in_form = outer;
            el.kids = kids;
            if let Some(f) = form {
                super::forms::open(&mut el, f);
                self.sends.extend(super::forms::origin(&f.action));
            }
            if moves {
                self.in_band = false;
                self.marquee(&mut el, &mut look, props.marquee, &inner[0]);
            }
            if inline && el.tag == "div" {
                el.tag = "span";
                if look.base.get("display").is_none() {
                    look.base.set("display", "block");
                }
            }
            if linked && !matches!(el.tag, "span" | "div") {
                el.tag = if is_heading(el.tag) { el.tag } else { "span" };
            }
        }
        if linked && !matches!(el.tag, "img" | "picture") {
            el.tag = "span";
            if look.base.get("display").is_none() {
                look.base.set("display", "block");
            }
        }
        if !props.tags.is_empty() {
            el.attr("data-tags", props.tags.clone());
        }
        for (name, on) in
            [("data-search", props.search), ("data-filters", props.filters), ("data-zoom", props.zoom && !linked && !leads && picture(n).is_some())]
        {
            if on {
                el.attr(name, "");
                self.closes = true;
            }
        }
        if props.per_page > 0 {
            el.attr("data-per", props.per_page.to_string());
            self.closes = true;
        }
        // The page itself, menus and effects.
        if !inner[0].page {
            self.effects(&props, n, &mut look);
            if !linked && around[0].ways.iter().any(is_menu) && self.can_be_menu(id) {
                sibling.push(self.menu(id, &mut el, &mut look, around[0].ways));
            }
        }
        let play = |n: &Node, v: usize| (!n.motion.is_empty()).then_some(Play { id: n.id, scaled: around[v].scaled });
        let plays = play(n, 0);
        look.plays = [plays, own(1).map_or(plays, |n| play(n, 1)), own(2).map_or(plays, |n| play(n, 2))];
        if plays.is_some() {
            // One animation of an element would switch the other off.
            look.scroll = Decls::default();
        }
        self.states(same, around, &mut look);
        if let Some(name) = self.anchors.get(&id) {
            el.attr("id", name.clone());
        }
        for (collection, attribute, values) in &self.modes {
            if let Some(v) = n.variables.modes.get(collection) {
                let value = values.iter().find(|m| m.0 == *v).map_or("default", |m| m.1.as_str());
                el.attr(format!("data-{attribute}"), value);
            }
        }
        if leads && !inner[0].page {
            self.link(&mut el, href, &mut look);
        } else if is_button {
            if el.tag != "button" {
                el.tag = "button";
            }
            el.attr("type", if self.submits.contains(&id) { "submit" } else { "button" });
        }
        let kind = look.kind;
        el.class = self.sheet.class(&n.name, look);
        if !kind.is_empty() {
            el.class = format!("{} {kind}", el.class);
        }
        if let Some(button) = sibling.pop() {
            // The button goes where the menu was.
            let mut both = El::new("");
            both.kids = vec![Kid::El(button), Kid::El(el)];
            return Some(both);
        }
        Some(el)
    }

    fn children(&mut self, same: Same, inner: &[Around; 3], look: &mut Look, linked: bool, level: usize) -> Vec<Kid> {
        let doc = self.doc;
        let lists: [Vec<NodeId>; 3] = [0, 1, 2].map(|v| same.ids[v].map(|id| self.kids(id)).unwrap_or_default());
        let given = |v: usize| same.ids[v].is_some() && same.ids[v] != same.ids[0];
        let over = same.over.map(|o| o.map(|id| self.kids(id)));
        let mut taken: [HashSet<NodeId>; 5] = Default::default();
        let find = |list: &[NodeId], taken: &mut HashSet<NodeId>, like: NodeId, texts: bool| {
            let a = &doc.nodes[&like];
            let mirror = |c: &NodeId| doc.nodes[c].component.source == Some(like) || a.component.source == Some(*c);
            let fits = |c: &NodeId| {
                let b = &doc.nodes[c];
                let same_text = !texts || text(a).map(|t| &t.content) == text(b).map(|t| &t.content);
                same_text && (mirror(c) || (a.name == b.name && std::mem::discriminant(&a.kind) == std::mem::discriminant(&b.kind)))
            };
            let hit = list.iter().find(|c| !taken.contains(c) && fits(c)).copied();
            taken.extend(hit);
            hit
        };
        // Which layer stands for which on the other widths.
        let mut plan: Vec<(Same, usize)> = Vec::new();
        for id in &lists[0] {
            let mut s = Same { ids: [Some(*id), None, None], over: [None; 2] };
            for v in [1, 2] {
                if given(v) {
                    s.ids[v] = find(&lists[v], &mut taken[v], *id, true);
                }
            }
            for i in [0, 1] {
                s.over[i] = over[i].as_ref().and_then(|l| find(l, &mut taken[3 + i], *id, false));
            }
            plan.push((s, 0));
        }
        for v in [1, 2] {
            let mut after = 0;
            for id in lists[v].iter().filter(|_| given(v)) {
                match plan.iter().position(|p| p.0.ids[v] == Some(*id)) {
                    Some(at) => after = at + 1,
                    None => {
                        plan.insert(after.min(plan.len()), (Same { ids: [Some(*id), None, None], over: [None; 2] }, v));
                        after += 1;
                    }
                }
            }
        }
        let main = self.main_of(&lists[0]);
        let mut kids: Vec<Kid> = Vec::new();
        // From the first to the last part of the page itself.
        let mut middle: Option<(usize, usize)> = None;
        for (s, only) in plan {
            let id = s.ids[0].unwrap_or(NodeId(0));
            let contexts = if only == 0 { inner.clone() } else { [inner[only].clone(), inner[only].clone(), inner[only].clone()] };
            let hidden = if only == 0 {
                [false, given(1) && s.ids[1].is_none(), given(2) && s.ids[2].is_none()]
            } else {
                [true, only != 1, only != 2 && !(only == 1 && !given(2))]
            };
            let Some(el) = self.layer(s, &contexts, linked, level + 1) else { continue };
            let mut els = vec![Kid::El(el)];
            if let Some(Kid::El(e)) = els.first()
                && e.tag.is_empty()
            {
                els = e.kids.clone();
            }
            if hidden != [false; 3] {
                els.iter_mut().for_each(|k| self.only_on(k, hidden));
            }
            for (i, d) in s.over.iter().enumerate() {
                if let (Some(d), Some(Kid::El(e))) = (d, els.last()) {
                    let (d, class) = (self.variant(*d, id, &inner[0]), e.class.split(' ').next().unwrap_or_default().to_string());
                    if !d.is_empty() && !class.is_empty() {
                        look.states.push((format!("{} .{class}", [":hover", ":active"][i]), d));
                    }
                }
            }
            if main.contains(&id) {
                middle = Some((middle.map_or(kids.len(), |m| m.0), kids.len() + els.len()));
            }
            kids.extend(els);
        }
        if let Some((from, to)) = middle {
            let inside: Vec<Kid> = kids.drain(from..to).collect();
            kids.insert(from, main_element(inside));
        }
        kids
    }

    /// Shows an element only on some widths, with one more class.
    fn only_on(&mut self, k: &mut Kid, hidden: [bool; 3]) {
        let Kid::El(e) = k else { return };
        let name = match hidden {
            [false, true, true] => "only-desktop",
            [false, true, false] => "not-tablet",
            [false, false, true] => "not-phone",
            [true, false, true] => "only-tablet",
            [true, true, false] => "only-phone",
            _ => "not-desktop",
        };
        e.class = format!("{} {name}", e.class).trim().to_string();
    }

    /// The sections between the header and the footer.
    fn main_of(&self, kids: &[NodeId]) -> HashSet<NodeId> {
        let tag = |id: &NodeId| self.doc.get(*id).map_or("", |n| self.tag(n));
        let is_outer = kids.iter().any(|k| matches!(tag(k), "section" | "header"));
        let parent = kids.first().and_then(|k| self.doc.get(*k)).and_then(|n| n.parent);
        if !is_outer || parent.is_none_or(|p| !self.is_outer(p)) {
            return HashSet::new();
        }
        let in_flow = |k: &&NodeId| self.doc.get(**k).is_some_and(|n| !n.layout_child.absolute);
        kids.iter().filter(|k| !matches!(tag(k), "header" | "footer")).filter(in_flow).copied().collect()
    }

    /// Whether the sections of the page are the children of this frame.
    fn is_outer(&self, id: NodeId) -> bool {
        let mut at = self.pages[self.page].frame;
        for _ in 0..MAX_LEVELS {
            if at == id {
                return true;
            }
            match self.kids(at).as_slice() {
                [one] => at = *one,
                _ => return false,
            }
        }
        false
    }

    /// Gives the fields of a form their names, and finds the texts that are their labels.
    fn name_fields(&mut self, form: NodeId) {
        let fields = super::forms::fields_of(self.doc, form);
        for (id, name) in fields.iter().zip(super::forms::names(self.doc, &fields)) {
            let own = std::iter::once(name.clone()).chain((2..).map(|i| format!("{name}-{i}"))).map(|n| format!("field-{n}"));
            let own = own.into_iter().find(|n| self.fields.values().all(|f| f.0 != *n)).unwrap_or_default();
            if let Some(l) = super::forms::label_layer(self.doc, *id) {
                self.labels.insert(l, own.clone());
            }
            self.fields.insert(*id, (own, name));
        }
        self.submits.extend(super::forms::button_of(self.doc, form));
    }

    /// The look of a drawn box for a control that a browser draws: the words in the box are its example.
    fn field_look(&self, n: &Node, kind: vds_doc::SiteFieldKind, inner: &Around, look: &mut Look) {
        let small = kind == vds_doc::SiteFieldKind::Checkbox;
        for d in [&mut look.base, &mut look.tablet, &mut look.phone] {
            for p in ["display", "flex-direction", "gap", "align-items", "justify-content", "container-type", "flex-wrap", "row-gap", "height", "aspect-ratio"]
            {
                d.drop(p);
            }
            if small {
                d.0.retain(|(p, _)| is_place(p) || p == "margin");
            }
        }
        look.base.set(if small { "height" } else { "min-height" }, px(n.size.y));
        if small {
            return;
        }
        let mut example = Decls::default();
        if let Some((w, t)) = super::forms::words_in(self.doc, n.id).and_then(|w| Some((w, text(w)?))) {
            self.write_text(w, t, inner, &mut example);
        }
        for p in ["font-family", "font-size", "font-weight", "line-height", "letter-spacing"] {
            if let Some(v) = example.get(p) {
                look.base.set(p, v);
            }
        }
        let mut label = Decls::default();
        if let Some((w, t)) = super::forms::label_layer(self.doc, n.id).and_then(|l| self.doc.get(l)).and_then(|w| Some((w, text(w)?))) {
            self.write_text(w, t, inner, &mut label);
        }
        if let Some(c) = label.get("color").or(example.get("color")) {
            look.base.set("color", c);
        }
        if let Some(c) = example.get("color") {
            look.states.push(("::placeholder".into(), Decls(vec![("color".into(), c.into()), ("opacity".into(), "1".into())])));
        }
    }

    /// The text of an entry as elements.
    fn prose(&mut self, n: &Node, body: &str) -> Vec<Kid> {
        let (doc, up) = (self.doc, self.up());
        let named = self.named.get(&n.id).cloned().unwrap_or_default();
        let assets = &mut self.assets;
        super::prose::elements(body, &mut |path| {
            let key = named.get(path)?;
            let size = image::ImageReader::new(std::io::Cursor::new(doc.images.get(key)?.as_slice())).with_guessed_format().ok()?.into_dimensions().ok()?;
            Some((up.clone() + &assets.stored(doc, key, path)?, size.0, size.1))
        })
    }

    fn up(&self) -> String {
        "../".repeat(self.pages[self.page].page.slug.matches('/').count())
    }

    fn drawing(&mut self, n: &Node, props: &vds_doc::SiteProps) -> El {
        let b = render_bounds(self.doc, n.id);
        let (light, dark) = self.assets.drawing(self.doc, self.dark, n);
        let up = self.up();
        let mut img = El::new("img");
        img.attr("src", format!("{up}{light}"));
        img.attr("alt", props.alt.clone().unwrap_or_default());
        img.attr("width", short(b.w, 0));
        img.attr("height", short(b.h, 0));
        let Some(dark) = dark else { return img };
        // `picture` takes the class, and the drawing fills it.
        let mut source = El::new("source");
        source.attr("srcset", format!("{up}{dark}"));
        source.attr("media", "(prefers-color-scheme: dark)");
        let mut p = El::new("picture");
        p.kids = vec![Kid::El(source), Kid::El(img)];
        p
    }

    // Text

    fn words(&mut self, n: &Node, t: &TextProps, tag: &mut &'static str, inline: bool) -> Vec<Kid> {
        let items = t.paragraph_lists();
        if items.iter().all(Option::is_none) || inline {
            return vec![Kid::Text(self.spaced(n, t))];
        }
        // Lists are blocks, so the text around them becomes paragraphs.
        *tag = "div";
        let mut out: Vec<Kid> = Vec::new();
        let mut last: Option<(ListKind, u8)> = None;
        for (range, item) in paragraph_ranges(&t.content).into_iter().zip(items) {
            let inside = self.runs(n, t, range);
            let Some(item) = item else {
                let mut p = El::new("p");
                p.kids = vec![Kid::Text(inside)];
                out.push(Kid::El(p));
                last = None;
                continue;
            };
            let mut li = El::new("li");
            li.kids = vec![Kid::Text(inside)];
            let kind = (item.kind, item.level);
            if last != Some(kind) {
                let mut list = El::new(if item.kind == ListKind::Bullet { "ul" } else { "ol" });
                list.class = if item.level == 0 { "list".into() } else { "list inner".into() };
                out.push(Kid::El(list));
            }
            last = Some(kind);
            if let Some(Kid::El(list)) = out.last_mut() {
                list.kids.push(Kid::El(li));
            }
        }
        out
    }

    /// The whole text, with room between the paragraphs.
    fn spaced(&mut self, n: &Node, t: &TextProps) -> String {
        let space = t.style.paragraph_spacing;
        if space <= 0. || !t.content.contains('\n') {
            return self.runs(n, t, 0..t.content.len());
        }
        let mut gap = Decls::default();
        gap.set("display", "block");
        gap.set("height", px(space));
        let class = self.sheet.class(&format!("{} gap", n.name), Look { base: gap, ..Default::default() });
        let part = |range: std::ops::Range<usize>, this: &mut Self| if range.is_empty() { "<br>".into() } else { this.runs(n, t, range) };
        let parts: Vec<String> = paragraph_ranges(&t.content).into_iter().map(|r| part(r, self)).collect();
        parts.join(&format!("<span class=\"{class}\"></span>"))
    }

    /// Text with a `span` for each part that looks different.
    fn runs(&mut self, n: &Node, t: &TextProps, range: std::ops::Range<usize>) -> String {
        let mut cuts: Vec<usize> = vec![range.start, range.end];
        cuts.extend(t.runs.iter().flat_map(|r| [r.start, r.end]).filter(|c| range.contains(c) && t.content.is_char_boundary(*c)));
        cuts.sort_unstable();
        cuts.dedup();
        let mut out = String::new();
        for w in cuts.windows(2) {
            let part = lines(t.content.get(w[0]..w[1]).unwrap_or_default());
            match t.runs.iter().find(|r| r.start <= w[0] && r.end >= w[1]).filter(|r| r.style != t.style) {
                Some(r) => {
                    let look = Look { base: self.run_look(&t.style, &r.style), ..Default::default() };
                    let class = self.sheet.class(&format!("{} part", n.name), look);
                    out.push_str(&format!("<span class=\"{class}\">{part}</span>"));
                }
                None => out.push_str(&part),
            }
        }
        out
    }

    fn run_look(&self, base: &TextStyle, s: &TextStyle) -> Decls {
        let all = |s: &TextStyle| {
            let mut d = Decls(text_style_css(s).into_iter().flat_map(declarations).collect());
            if let Some(PaintKind::Solid(c)) = s.fills.iter().find(|p| p.visible).map(|p| &p.kind) {
                d.set("color", css_color(c, s.fills[0].opacity));
            }
            d
        };
        let mut d = all(s).over(&all(base));
        d.drop("text-align");
        if d.get("font-size").is_some() {
            d.set("font-size", format!("{}em", short(s.font_size / base.font_size.max(0.1), 4)));
        }
        if let (Some(_), LineHeight::Pixels(h)) = (d.get("line-height"), s.line_height) {
            d.set("line-height", short(h / s.font_size.max(0.1), 4));
        }
        d
    }

    // Links

    fn target(&mut self, id: NodeId) -> To {
        match link_of(self.doc, id) {
            Some(SiteLink::Contact(to)) => To::Href(to, false),
            Some(SiteLink::Web(url)) => To::Href(url, true),
            Some(SiteLink::Layer(to)) => self.anchors.get(&to).map_or(To::Nowhere, |a| To::Href(format!("#{a}"), false)),
            Some(SiteLink::Page(to)) => match page_with(self.pages, to) {
                Some(p) => To::Href(self.up() + &p.file(), false),
                None => To::Nowhere,
            },
            None => self.overlay(id),
        }
    }

    /// Overlays of the prototype open without a script, as popovers.
    fn overlay(&mut self, id: NodeId) -> To {
        let p = prototype_of(self.doc, id);
        let Some(r) = p.reactions.iter().find(|r| r.trigger == Trigger::OnClick) else { return To::Nowhere };
        match r.actions.first() {
            Some(Action::OpenOverlay { dest, .. }) if self.doc.get(*dest).is_some() => {
                let known = self.overlays.iter().find(|o| o.0 == *dest).map(|o| o.1.clone());
                let name = known.unwrap_or_else(|| {
                    let name = format!("overlay-{}", self.overlays.len() + 1);
                    self.overlays.push((*dest, name.clone()));
                    name
                });
                To::Open(name)
            }
            Some(Action::CloseOverlay) => {
                let own = std::iter::successors(Some(id), |id| self.doc.get(*id)?.parent).find_map(|a| self.overlays.iter().find(|o| o.0 == a));
                own.map_or(To::Nowhere, |o| To::Close(o.1.clone()))
            }
            _ => To::Nowhere,
        }
    }

    fn link(&mut self, el: &mut El, to: To, look: &mut Look) {
        let put = |el: &mut El, to: To| match to {
            To::Href(href, out) => {
                el.attr("href", href);
                if out {
                    el.attr("rel", "noopener noreferrer");
                    el.attr("target", "_blank");
                }
            }
            To::Open(name) => {
                el.attr("type", "button");
                el.attr("popovertarget", name);
            }
            To::Close(name) => {
                el.attr("type", "button");
                el.attr("popovertarget", name);
                el.attr("popovertargetaction", "hide");
            }
            To::Nowhere => {}
        };
        let tag = if matches!(to, To::Href(..)) { "a" } else { "button" };
        if is_heading(el.tag) || el.tag == "li" || el.tag == "p" && look.base.get("width").is_some() {
            let mut a = El::new(tag);
            put(&mut a, to);
            a.kids = std::mem::take(&mut el.kids);
            el.kids = vec![Kid::El(a)];
            if el.tag == "li" {
                // The whole item can be clicked, so the link has its layout.
                let class = self.sheet.class("item link", Look { base: Decls(vec![("display".into(), "contents".into())]), ..Default::default() });
                if let Some(Kid::El(a)) = el.kids.first_mut() {
                    a.class = class;
                }
            }
        } else if matches!(el.tag, "img" | "picture") {
            let picture = std::mem::take(el);
            *el = El::new(tag);
            put(el, to);
            let mut inside = picture;
            inside.class = "fill".into();
            el.kids = vec![Kid::El(inside)];
            if look.base.get("display").is_none() {
                look.base.set("display", "block");
            }
        } else {
            el.tag = tag;
            put(el, to);
            if look.base.get("display").is_none() && !el.kids.iter().all(|k| matches!(k, Kid::Text(_))) {
                look.base.set("display", "block");
            }
        }
        if tag == "button" {
            look.base.set("cursor", "pointer");
        }
    }

    /// Links behind a button. The browser opens and closes them without a script.
    fn menu(&mut self, id: NodeId, nav: &mut El, look: &mut Look, ways: [Way; 2]) -> El {
        self.menus += 1;
        let name = if self.menus == 1 { "menu".to_string() } else { format!("menu-{}", self.menus) };
        nav.attr("id", name.clone());
        nav.attr("popover", "");
        if let Some(fill) = self.ground(id) {
            look.base.set("--menu-fill", fill);
        }
        self.closes |= self.kids(id).iter().any(|k| matches!(link_of(self.doc, *k), Some(SiteLink::Layer(_))));
        (look.tablet, look.phone) = Default::default();
        look.kind = if is_menu(&ways[0]) { "menu menu-tablet" } else { "menu" };
        let mut b = El::new("button");
        b.class = if is_menu(&ways[0]) { "menu-button menu-tablet".into() } else { "menu-button".into() };
        b.attr("type", "button");
        b.attr("popovertarget", name);
        b.attr("aria-label", "Menu");
        b.kids = vec![Kid::El(El::new("span"))];
        b
    }

    /// The color behind a layer.
    fn ground(&self, id: NodeId) -> Option<String> {
        let up = std::iter::successors(self.doc.get(id), |n| self.doc.get(n.parent?));
        let plain = |n: &&Node| n.fills.iter().any(|p| p.visible && p.opacity > 0.9 && matches!(&p.kind, PaintKind::Solid(c) if c.a > 0.9));
        let n = up.take_while(|n| !matches!(n.kind, NodeKind::Page { .. })).find(plain)?;
        declarations(css_for(self.doc, n.id)).into_iter().find(|d| d.0 == "background").map(|d| d.1).filter(|v| !v.contains("url("))
    }

    // Effects

    fn effects(&mut self, props: &vds_doc::SiteProps, n: &Node, look: &mut Look) {
        let reveal = match props.reveal {
            SiteReveal::None => None,
            SiteReveal::Fade => Some("reveal-fade"),
            SiteReveal::Rise => Some("reveal-rise"),
            SiteReveal::Scale => Some("reveal-scale"),
            SiteReveal::Slide => Some("reveal-slide"),
            SiteReveal::Blur => Some("reveal-blur"),
            SiteReveal::Drop => Some("reveal-drop"),
            SiteReveal::SlideLeft => Some("reveal-slide-left"),
            SiteReveal::Shrink => Some("reveal-shrink"),
            SiteReveal::Wipe => Some("reveal-wipe"),
            SiteReveal::Flip => Some("reveal-flip"),
        };
        if props.parallax != 0. {
            look.scroll.set("--parallax", px(props.parallax * 120.));
            look.scroll.set("animation", "parallax linear both");
            look.scroll.set("animation-timeline", "view()");
        } else if let Some(name) = reveal {
            look.scroll.set("animation", format!("{name} ease-out both"));
            look.scroll.set("animation-timeline", "view()");
            look.scroll.set("animation-range", format!("entry 0% entry {}", if n.size.y > 700. { "40%" } else { "90%" }));
        }
        let (hover, lift) = match props.hover {
            SiteHover::None => (Decls::default(), false),
            SiteHover::Lift => (Decls(vec![("translate".into(), "0 -4px".into())]), true),
            SiteHover::Grow => (Decls(vec![("scale".into(), "1.03".into())]), true),
            SiteHover::Dim => (Decls(vec![("opacity".into(), short(n.opacity * 0.7, 2))]), false),
            SiteHover::Shadow => (Decls(vec![("filter".into(), "drop-shadow(0 12px 20px rgba(0, 0, 0, 0.22))".into())]), false),
            SiteHover::Brighten => (Decls(vec![("filter".into(), "brightness(1.1)".into())]), false),
            SiteHover::Tilt => (Decls(vec![("rotate".into(), "-1.5deg".into())]), true),
        };
        const ALL: &str = "translate 0.25s ease, scale 0.25s ease, rotate 0.25s ease, opacity 0.2s ease, filter 0.2s ease";
        if !hover.is_empty() {
            let own = match props.hover {
                SiteHover::Shadow | SiteHover::Brighten => "filter 0.2s ease",
                SiteHover::Tilt => "rotate 0.25s ease",
                _ if lift => "translate 0.25s ease, scale 0.25s ease",
                _ => "opacity 0.2s ease",
            };
            look.base.set("transition", own);
            match lift {
                true => look.motion.push((":hover".into(), hover)),
                false => look.states.push((":hover".into(), hover)),
            }
        }
        if props.press {
            look.base.set("transition", ALL);
            look.motion.push((":active".into(), Decls(vec![("scale".into(), "0.96".into())])));
        }
    }

    /// A band that keeps moving: its content twice, one after the other.
    fn marquee(&mut self, el: &mut El, look: &mut Look, seconds: f32, inner: &Around) {
        let gap = inner.auto.map_or(0., |a| a.item_spacing.max(0.));
        let mut track = Look::default();
        for (p, v) in [
            ("display", "flex".to_string()),
            ("flex", "none".into()),
            ("align-items", look.base.get("align-items").unwrap_or("center").into()),
            ("gap", px(gap)),
            ("width", "max-content".into()),
        ] {
            track.base.set(p, v);
        }
        track.motion.push((
            String::new(),
            Decls(vec![("--marquee-gap".into(), px(gap)), ("animation".into(), format!("marquee {}s linear infinite", short(seconds, 1)))]),
        ));
        look.base.set("overflow", "clip");
        look.base.set("min-width", "0");
        (look.tablet, look.phone) = Default::default();
        for k in &mut el.kids {
            if let Kid::El(e) = k {
                e.class = format!("{} still", e.class);
            }
        }
        let mut copies = el.kids.clone();
        copies.iter_mut().for_each(|k| {
            if let Kid::El(e) = k {
                e.attr("aria-hidden", "true");
                only_seen(e);
            }
        });
        let mut band = El::new("div");
        band.class = self.sheet.class("marquee track", track);
        band.kids = std::mem::take(&mut el.kids);
        band.kids.extend(copies);
        el.kids = vec![Kid::El(band)];
    }

    /// Variants that show on hover and press.
    fn states(&mut self, same: Same, around: &[Around; 3], look: &mut Look) {
        let Some(id) = same.ids[0] else { return };
        if same.over != [None; 2] {
            return;
        }
        let over = self.variants(id);
        for (i, to) in over.into_iter().enumerate() {
            let Some(to) = to else { continue };
            let mut d = self.variant(to, id, &around[0]);
            d.0.retain(|(p, _)| !is_place(p) || matches!(p.as_str(), "padding" | "gap"));
            let state = [":hover", ":active"][i];
            if !d.is_empty() {
                look.states.push((state.into(), d));
            }
            if look.states.iter().any(|s| s.0.starts_with(state)) && look.base.get("transition").is_none() {
                look.base.set("transition", "all 0.2s ease");
            }
        }
    }

    /// The variants that a layer changes to under the pointer.
    fn variants(&self, id: NodeId) -> [Option<NodeId>; 2] {
        let mut out = [None; 2];
        for r in &prototype_of(self.doc, id).reactions {
            let slot = match r.trigger {
                Trigger::WhileHovering | Trigger::MouseEnter { .. } => 0,
                Trigger::WhilePressing | Trigger::MouseDown { .. } => 1,
                _ => continue,
            };
            each_action(&r.actions, &mut |a| {
                if let Action::ChangeTo { dest } = a {
                    out[slot] = Some(*dest).filter(|d| self.doc.get(*d).is_some());
                }
            });
        }
        out
    }

    /// What differs when `to` is shown in place of `id`.
    fn variant(&mut self, to: NodeId, id: NodeId, a: &Around) -> Decls {
        let (Some(from), Some(to)) = (self.doc.get(id), self.doc.get(to)) else { return Decls::default() };
        if is_vector_asset(self.doc, id) {
            return Decls::default();
        }
        let look = |b: &mut Self, n: &Node| {
            let inner = b.inside(n, a);
            b.looks(n, a, &inner)[0].clone()
        };
        let before = look(self, from);
        let mut d = look(self, to).over(&before);
        d.0.retain(|(p, _)| !matches!(p.as_str(), "position" | "left" | "top" | "width" | "flex" | "max-width" | "min-width" | "aspect-ratio" | "white-space"));
        d
    }
}

/// Where a click leads in the words of the page.
enum To {
    Href(String, bool),
    Open(String),
    Close(String),
    Nowhere,
}

/// Takes a copy out of the way of the keyboard. The pointer can still use its links.
fn only_seen(el: &mut El) {
    el.attrs.retain(|a| a.0 != "id");
    if matches!(el.tag, "a" | "button") {
        el.attr("tabindex", "-1");
    }
    for k in &mut el.kids {
        if let Kid::El(e) = k {
            only_seen(e);
        }
    }
}

fn main_element(kids: Vec<Kid>) -> Kid {
    let mut main = El::new("main");
    main.class = "main".into();
    main.kids = kids;
    Kid::El(main)
}

fn is_heading(tag: &str) -> bool {
    matches!(tag, "h1" | "h2" | "h3")
}

fn n_text_fills(n: &Node) -> Vec<Paint> {
    text(n).map(|t| t.style.fills.clone()).unwrap_or_default()
}

/// Prices and other numbers are no headings.
fn starts_with_a_letter(doc: &Document, id: NodeId) -> bool {
    doc.get(id).and_then(text).and_then(|t| t.content.chars().next()).is_some_and(char::is_alphabetic)
}

pub(super) fn looks_like_button(doc: &Document, n: &Node, kids: &[NodeId]) -> bool {
    let has_text = kids.iter().any(|k| text(&doc.nodes[k]).is_some());
    has_text && n.size.x <= 420. && n.size.y <= 96. && kids.len() <= 4 && named(n, &["button", "btn", "cta"])
}

/// Whether layers are items of one kind: copies of one component, or frames with one name.
fn alike(doc: &Document, kids: &[NodeId]) -> bool {
    let kind = |id: &NodeId| {
        let n = &doc.nodes[id];
        if n.kind.frame_props().is_none() || n.children.is_empty() || is_vector_asset(doc, *id) {
            return None;
        }
        Some(match vds_doc::instance_component(n) {
            Some(c) => c.0.to_string(),
            None => n.name.trim_end_matches(|c: char| c.is_ascii_digit() || c == ' ').to_lowercase(),
        })
    };
    let first = kids.first().and_then(kind);
    first.is_some()
        && kids.iter().all(|k| kind(k) == first)
        && !kids.iter().any(|k| link_of(doc, *k).is_some() && looks_like_button(doc, &doc.nodes[k], &doc.nodes[k].children))
}

/// A short line stays on one line.
fn stays_whole(t: &TextProps) -> bool {
    t.content.chars().count() <= 26 && !t.content.contains('\n') && t.style.font_size <= 32.
}

/// The size of a text on a phone, small enough for its longest word.
fn least_font(t: &TextProps) -> f32 {
    let size = t.style.font_size;
    if size <= 24. {
        return size;
    }
    let long = t.content.split(|c: char| c.is_whitespace() || c == '-').map(|w| w.chars().count()).max().unwrap_or(1).max(1);
    let least = 24. + (size - 24.) * 0.38;
    least.min(310. / (long as f32 * 0.6)).max(20.)
}

/// Lines of CSS as pairs.
fn declarations(css: String) -> Vec<(String, String)> {
    css.lines().filter_map(|l| l.trim_end_matches(';').split_once(": ").map(|(p, v)| (p.to_string(), v.to_string()))).collect()
}

/// What this module decides itself instead of taking it from the CSS of the layer.
fn is_place(p: &str) -> bool {
    matches!(
        p,
        "position"
            | "left"
            | "top"
            | "right"
            | "bottom"
            | "display"
            | "width"
            | "height"
            | "flex"
            | "align-self"
            | "flex-shrink"
            | "padding"
            | "flex-direction"
            | "justify-content"
            | "align-items"
            | "flex-wrap"
            | "align-content"
            | "gap"
            | "min-height"
            | "z-index"
    )
}

/// A background without the layers that show `picture`.
fn without_layer(v: &str, picture: &str) -> String {
    let (mut parts, mut depth) = (vec![String::new()], 0i32);
    for c in v.chars() {
        depth += i32::from(c == '(') - i32::from(c == ')');
        match parts.last_mut() {
            Some(last) if c != ',' || depth > 0 => last.push(c),
            _ => parts.push(String::new()),
        }
    }
    let kept: Vec<&str> = parts.iter().filter(|p| !p.contains(picture)).map(|p| p.trim()).collect();
    if kept.is_empty() { "none".into() } else { kept.join(", ") }
}

/// A font with one that every device has.
pub fn font_stack(family: &str) -> String {
    let name = family.to_lowercase();
    let last = if ["mono", "code", "courier", "consol"].iter().any(|w| name.contains(w)) {
        "monospace"
    } else if ["serif", "georgia", "times", "garamond", "playfair", "lora", "merriweather"].iter().any(|w| name.contains(w)) && !name.contains("sans") {
        "serif"
    } else {
        "system-ui, sans-serif"
    };
    format!("{}, {last}", font_family_css(family))
}

/// Leaves out what every text has anyway.
fn plain_text(d: &mut Decls, font: &str) {
    for (p, v) in [("font-style", "normal"), ("font-weight", "400"), ("line-height", "normal")] {
        if d.get(p) == Some(v) {
            d.drop(p);
        }
    }
    if d.get("font-family") == Some(&font_family_css(font)) {
        d.drop("font-family");
    }
}
