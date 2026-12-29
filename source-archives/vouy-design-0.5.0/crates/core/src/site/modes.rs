//! Kinds of site to start from, and translations of a page.

use vds_doc::{Node, NodeId, Paint, Rect, SiteField, SiteFieldKind, SiteForm, SitePage};

use super::{Block, DOWN, Look, Pen, Stack, WIDE, Wide, free_slug, grey};
use crate::editor::{EditError, EditResult, Editor};
use crate::ops::Placement;
use crate::site::{SiteChange, SiteLink, pages};
use vds_doc::Color;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Page,
    Blog,
    Docs,
    Portfolio,
    Store,
    Links,
}

impl Mode {
    /// The name in tools, and the one people see.
    pub const ALL: [(Mode, &str, &str); 6] = [
        (Mode::Page, "page", "Page"),
        (Mode::Blog, "blog", "Blog"),
        (Mode::Docs, "docs", "Docs"),
        (Mode::Portfolio, "portfolio", "Portfolio"),
        (Mode::Store, "store", "Store front"),
        (Mode::Links, "links", "Link page and waitlist"),
    ];
}

/// Where the example links of a store lead until the owner puts in payment links.
const PAY: &str = "https://example.com/pay";

impl Pen<'_> {
    /// Cards in a row that wraps, which visitors can search or filter.
    fn grid(&mut self, parent: NodeId, name: &str, change: SiteChange) -> EditResult<NodeId> {
        let row = self.stack(parent, name, Wide::Fill, Stack::new(self.across(), 24.), None)?;
        if !self.look.small {
            self.e.edit_nodes(&[row], |n| {
                if let Some(a) = n.kind.frame_props_mut().and_then(|f| f.auto_layout.as_mut()) {
                    (a.wrap, a.counter_spacing) = (true, 24.);
                }
            })?;
        }
        self.e.change_site(&[row], &change)?;
        Ok(row)
    }

    fn card(&mut self, row: NodeId, tags: &str, picture: bool) -> EditResult<NodeId> {
        let wide = if self.look.small { Wide::Fill } else { Wide::Px(410.) };
        let card = self.stack(row, "Card", wide, Stack::new(DOWN, 12.).pad(20., 20.), Some(self.look.tint))?;
        self.round(card, 20.)?;
        if picture {
            let mut n = Node::rectangle(NodeId(0), Rect::new(0., 0., 370., 240.));
            (n.name, n.corner_radii, n.fills) = ("Picture".into(), [12.; 4], vec![Paint::solid(self.look.tint)]);
            let id = self.e.insert(n, card, None)?;
            self.fill(id, card, Wide::Fill)?;
            self.e.change_site(&[id], &SiteChange { zoom: Some(true), ..Default::default() })?;
        }
        self.e.change_site(&[card], &SiteChange { tags: Some(tags.into()), ..Default::default() })?;
        Ok(card)
    }

    fn heading(&mut self, parent: NodeId, title: &str, lead: &str) -> EditResult {
        let (ink, soft) = (self.look.ink, self.look.soft);
        self.text(parent, "Title", title, (48., 600), ink, true)?;
        self.text(parent, "Lead", lead, (18., 400), soft, true)?;
        Ok(())
    }

    fn section(&mut self, page: NodeId, name: &str) -> EditResult<NodeId> {
        let (v, h) = self.room();
        self.stack(page, name, Wide::Fill, Stack::new(DOWN, 32.).pad(v * 0.7, h), None)
    }

    fn mode(&mut self, page: NodeId, mode: Mode) -> EditResult {
        let (ink, soft) = (self.look.ink, self.look.soft);
        match mode {
            Mode::Page => {
                for block in super::START {
                    self.block(page, block, Wide::Fill)?;
                }
                return Ok(());
            }
            Mode::Links => {}
            _ => {
                self.block(page, Block::Header, Wide::Fill)?;
            }
        }
        match mode {
            Mode::Page => {}
            Mode::Blog => {
                let s = self.section(page, "Posts")?;
                self.heading(s, "Writing", "Notes on what we make and why.")?;
                let grid = self.grid(s, "Post list", SiteChange { search: Some(true), filters: Some(true), per_page: Some(6), ..Default::default() })?;
                for (i, tag) in ["News", "Guides", "News", "Stories", "Guides", "News", "Stories"].iter().enumerate() {
                    let card = self.card(grid, tag, false)?;
                    self.text(card, "Date", "12 March", (14., 400), soft, true)?;
                    self.text(card, "Title", &format!("Post number {}", i + 1), (24., 600), ink, true)?;
                    self.text(card, "Text", "One or two sentences that say what the post is about.", (16., 400), soft, true)?;
                }
            }
            Mode::Docs => {
                let s = self.section(page, "Guide")?;
                self.heading(s, "Documentation", "Everything you need to get going.")?;
                let index = self.stack(s, "Contents", Wide::Fill, Stack::new(DOWN, 8.), None)?;
                for name in ["Start", "Daily use", "Help"] {
                    let link = self.text(index, name, name, (17., 500), ink, false)?;
                    let part = self.stack(s, &format!("{name} part"), Wide::Fill, Stack::new(DOWN, 12.).pad(24., 0.), None)?;
                    self.text(part, "Heading", name, (30., 600), ink, true)?;
                    self.text(part, "Text", "Explain one thing here, in the order people do it.", (17., 400), soft, true)?;
                    self.e.set_site_link(link, Some(SiteLink::Layer(part)))?;
                }
            }
            Mode::Portfolio => {
                let s = self.section(page, "Work")?;
                self.heading(s, "Selected work", "A few things worth showing.")?;
                let grid = self.grid(s, "Gallery", SiteChange { filters: Some(true), ..Default::default() })?;
                for (i, tag) in ["Brand", "Web", "Print", "Web", "Brand", "Print"].iter().enumerate() {
                    let card = self.card(grid, tag, true)?;
                    self.text(card, "Title", &format!("Project {}", i + 1), (20., 600), ink, true)?;
                }
                self.block(page, Block::Call, Wide::Fill)?;
            }
            Mode::Store => {
                let s = self.section(page, "Products")?;
                self.heading(s, "Shop", "Payment happens on the page of your payment provider.")?;
                let grid = self.grid(s, "Product list", SiteChange { search: Some(true), filters: Some(true), ..Default::default() })?;
                for (i, (tag, price)) in [("Prints", "20"), ("Prints", "35"), ("Objects", "48")].into_iter().enumerate() {
                    let card = self.card(grid, tag, true)?;
                    self.text(card, "Title", &format!("Product {}", i + 1), (20., 600), ink, true)?;
                    self.text(card, "Price", price, (17., 400), soft, true)?;
                    let buy = self.button(card, "Buy", true)?;
                    self.e.set_site_link(buy, Some(SiteLink::Web(PAY.into())))?;
                }
            }
            Mode::Links => {
                let (v, h) = self.room();
                let s = self.stack(page, "Links", Wide::Fill, Stack::new(DOWN, 16.).pad(v * 0.7, h).middle(), None)?;
                let mut n = Node::ellipse(NodeId(0), Rect::new(0., 0., 96., 96.));
                (n.name, n.fills) = ("Portrait".into(), vec![Paint::solid(self.look.tint)]);
                self.e.insert(n, s, None)?;
                self.text(s, "Name", "Your name", (32., 600), ink, false)?;
                self.text(s, "Line", "What you do, in one line.", (17., 400), soft, false)?;
                for (i, label) in ["My latest work", "Write to me", "Read the news"].into_iter().enumerate() {
                    let link = self.button(s, label, i == 0)?;
                    self.e.set_site_link(link, Some(SiteLink::Web("https://example.com".into())))?;
                }
                self.text(s, "Waitlist title", "Join the waitlist", (22., 600), ink, false)?;
                let wide = if self.look.small { Wide::Fill } else { Wide::Px(420.) };
                let form = self.stack(s, "Waitlist", wide, Stack::new(DOWN, 12.), None)?;
                self.e.set_site_form(form, Some(SiteForm { action: "mailto:hello@example.com".into(), ..Default::default() }))?;
                let email =
                    SiteField { kind: SiteFieldKind::Email, label: "Mail".into(), placeholder: "you@example.com".into(), required: true, ..Default::default() };
                self.field(form, &email)?;
                self.button(form, "Join", true)?;
            }
        }
        self.block(page, Block::Footer, Wide::Fill)?;
        Ok(())
    }
}

impl Editor {
    /// Draws a new page of one kind beside what is there, and puts it on the site.
    pub fn add_site_mode(&mut self, mode: Mode, name: &str) -> EditResult<NodeId> {
        if mode == Mode::Page {
            return self.add_site_start(name);
        }
        let title = Mode::ALL.iter().find(|m| m.0 == mode).map_or("Home", |m| m.2);
        let name = if name.trim().is_empty() { title } else { name.trim() };
        let taken = pages(&self.doc);
        let slug = if taken.is_empty() { String::new() } else { free_slug(name, |s| taken.iter().any(|p| p.page.slug == s)) };
        let chosen = self.doc.site.chosen;
        let at = self.page_bounds().map_or((0., 0.), |b| (b.x + b.w + 120., b.y));
        self.one_step(|e| {
            let page = e.page();
            let look = Look { ink: grey(20), soft: grey(95), paper: Color::WHITE, tint: Color::BLACK.with_alpha(0.05), small: false };
            let mut pen = Pen { e, look };
            let id = pen.stack(page, name, Wide::Px(WIDE), Stack::new(DOWN, 0.), Some(Color::WHITE))?;
            pen.e.place(&[id], Placement { x: Some(at.0), y: Some(at.1), ..Default::default() })?;
            pen.mode(id, mode)?;
            if chosen || !slug.is_empty() {
                e.set_site_page(id, Some(SitePage { slug, ..Default::default() }))?;
            }
            e.select([id]);
            Ok(id)
        })
    }

    /// Copies a page beside itself as its translation into `language`. The words are then changed by hand.
    pub fn add_site_translation(&mut self, frame: NodeId, language: &str) -> EditResult<NodeId> {
        let all = pages(&self.doc);
        let plan = all.iter().find(|p| p.frame == frame).ok_or_else(|| EditError::invalid("This frame is not a page of the site."))?;
        let language = language.trim().to_ascii_lowercase();
        if !(2..=10).contains(&language.len()) || !language.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(EditError::invalid("Give a language code, such as fr or pt-br."));
        }
        let original = plan.page.translation_of.unwrap_or(frame);
        let slug = [language.as_str(), plan.page.slug.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("/");
        if all.iter().any(|p| p.page.slug == slug) {
            return Err(EditError::invalid("There is a page in this language already."));
        }
        let page = SitePage { slug, language, translation_of: Some(original), tablet: None, phone: None, ..plan.page.clone() };
        let width = self.bounds(frame).map_or(WIDE, |b| b.w);
        let right = self.page_bounds().map_or(0., |b| b.x + b.w);
        let left = self.bounds(frame).map_or(0., |b| b.x);
        self.one_step(|e| {
            let by = vds_doc::Vec2::new((right - left + 120.).max(width + 120.), 0.);
            let id = *e.duplicate(&[frame], by)?.first().ok_or(EditError::NoLayer(frame.0))?;
            e.set_site_page(frame, Some(all.iter().find(|p| p.frame == frame).map(|p| p.page.clone()).unwrap_or_default()))?;
            e.set_site_page(id, Some(page))?;
            e.select([id]);
            Ok(id)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::site;

    #[test]
    fn every_kind_of_site_exports_and_is_one_step() {
        for (mode, id, _) in Mode::ALL {
            let mut e = Editor::blank("x");
            let before = e.state();
            e.add_site_mode(mode, "").unwrap();
            let made = site::export(&e.doc).unwrap();
            let file = |name: &str| made.files.iter().find(|f| f.path == name).map(|f| String::from_utf8_lossy(&f.bytes).into_owned()).unwrap_or_default();
            let html = file("index.html");
            match mode {
                Mode::Blog => assert!(html.contains("data-search") && html.contains("data-per=\"6\"") && html.contains("data-tags=\"Guides\""), "{html}"),
                Mode::Store => assert!(html.contains(PAY) && html.contains("data-filters"), "{html}"),
                Mode::Links => assert!(html.contains("<form") && html.contains("type=\"email\""), "{html}"),
                _ => {}
            }
            let interactive = matches!(mode, Mode::Blog | Mode::Portfolio | Mode::Store);
            assert!(!interactive || html.contains("site.js"), "{id}");
            assert!(site::report(&e.doc).unwrap().weights.len() == 1, "{id}");
            e.undo().unwrap();
            assert_eq!(e.state(), before, "{id}");
        }
    }

    #[test]
    fn a_translation_is_its_own_page_and_both_say_so() {
        let mut e = Editor::blank("x");
        let home = e.add_site_start("Home").unwrap();
        e.set_site(vds_doc::SiteSettings { address: "https://example.com/".into(), ..e.site().clone() }).unwrap();
        e.add_site_translation(home, "fr").unwrap();
        assert!(e.add_site_translation(home, "fr").is_err());
        assert!(e.add_site_translation(home, "<x>").is_err());
        let made = site::export(&e.doc).unwrap();
        let fr = made.files.iter().find(|f| f.path == "fr.html").expect("the page in French");
        let fr = String::from_utf8_lossy(&fr.bytes);
        assert!(fr.contains("<html lang=\"fr\">") && fr.contains("hreflang=\"en\"") && fr.contains("class=\"languages\""), "{fr}");
    }
}
