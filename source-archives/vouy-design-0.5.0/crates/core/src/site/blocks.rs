//! Sections to start a page with. They are plain layers with auto layout, so everything in them can be changed.

use vds_doc::{
    AutoLayout, Color, LayoutAlign, LayoutDirection, LineHeight, Node, NodeId, NodeKind, Paint, PaintKind, Rect, SiteField, SiteFieldKind, SiteForm, SiteHover,
    SitePage, SiteReveal, Sizing, TextAlignH, TextAutoResize,
};

use super::{SiteChange, SiteLink, clean_slug, pages};
use crate::editor::{EditError, EditResult, Editor};
use crate::ops::Placement;
use crate::ops::prototype::screen_of;

#[path = "modes.rs"]
mod modes;
pub use modes::Mode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    Header,
    Hero,
    Features,
    Picture,
    Quote,
    Prices,
    Questions,
    Call,
    Form,
    Footer,
}

impl Block {
    /// The name in tools, and the one people see.
    pub const ALL: [(Block, &str, &str); 10] = [
        (Block::Header, "header", "Header"),
        (Block::Hero, "hero", "Opening"),
        (Block::Features, "features", "Features"),
        (Block::Picture, "picture", "Picture and text"),
        (Block::Quote, "quote", "Quote"),
        (Block::Prices, "prices", "Prices"),
        (Block::Questions, "questions", "Questions"),
        (Block::Call, "call", "Call to action"),
        (Block::Form, "form", "Contact form"),
        (Block::Footer, "footer", "Footer"),
    ];

    fn title(self) -> &'static str {
        Self::ALL.iter().find(|b| b.0 == self).map_or("", |b| b.2)
    }
}

/// What a new page starts with.
const START: [Block; 6] = [Block::Header, Block::Hero, Block::Features, Block::Picture, Block::Questions, Block::Footer];

const WIDE: f32 = 1440.;
/// A frame narrower than this is one for phones.
const PHONE: f32 = 700.;

const DOWN: LayoutDirection = LayoutDirection::Vertical;
const ACROSS: LayoutDirection = LayoutDirection::Horizontal;
use LayoutAlign::{Center, SpaceBetween, Start};

struct Look {
    ink: Color,
    soft: Color,
    paper: Color,
    tint: Color,
    small: bool,
}

/// How wide a layer is.
#[derive(Clone, Copy, PartialEq)]
enum Wide {
    Hug,
    Fill,
    Px(f32),
}

struct Stack {
    way: LayoutDirection,
    gap: f32,
    /// Above and below, then at the sides.
    pad: [f32; 2],
    align: LayoutAlign,
    justify: LayoutAlign,
}

impl Stack {
    fn new(way: LayoutDirection, gap: f32) -> Self {
        Self { way, gap, pad: [0.; 2], align: Start, justify: Start }
    }

    fn pad(self, v: f32, h: f32) -> Self {
        Self { pad: [v, h], ..self }
    }

    fn middle(self) -> Self {
        Self { align: Center, ..self }
    }

    fn apart(self) -> Self {
        Self { justify: SpaceBetween, ..self }
    }
}

struct Pen<'a> {
    e: &'a mut Editor,
    look: Look,
}

fn grey(v: u8) -> Color {
    let v = f32::from(v) / 255.;
    Color { r: v, g: v, b: v, a: 1. }
}

impl Look {
    /// Dark words on a light page, and the other way round.
    fn on(e: &Editor, frame: NodeId) -> Self {
        let n = e.doc.get(frame);
        let fill = n.and_then(|n| n.fills.iter().rev().find(|p| p.visible)).and_then(|p| match p.kind {
            PaintKind::Solid(c) => Some(c),
            _ => None,
        });
        let c = fill.unwrap_or(Color::WHITE);
        let dark = c.a > 0.5 && 0.299 * c.r + 0.587 * c.g + 0.114 * c.b < 0.45;
        let small = n.is_some_and(|n| n.size.x < PHONE);
        match dark {
            true => Self { ink: grey(245), soft: grey(170), paper: c, tint: Color::WHITE.with_alpha(0.08), small },
            false => Self { ink: grey(20), soft: grey(95), paper: c, tint: Color::BLACK.with_alpha(0.05), small },
        }
    }
}

impl Pen<'_> {
    fn stack(&mut self, parent: NodeId, name: &str, wide: Wide, s: Stack, fill: Option<Color>) -> EditResult<NodeId> {
        let w = if let Wide::Px(w) = wide { w } else { 100. };
        let mut n = Node::frame(NodeId(0), Rect::new(0., 0., w, 100.));
        (n.name, n.fills) = (name.into(), fill.map(Paint::solid).into_iter().collect());
        let id = self.e.insert(n, parent, None)?;
        let along = if matches!(wide, Wide::Px(_)) { Sizing::Fixed } else { Sizing::Hug };
        let (primary, counter) = if s.way == ACROSS { (along, Sizing::Hug) } else { (Sizing::Hug, along) };
        let [v, h] = s.pad;
        self.e.set_auto_layout(
            id,
            Some(AutoLayout {
                direction: s.way,
                item_spacing: s.gap,
                padding: [v, h, v, h],
                counter_align: s.align,
                primary_align: s.justify,
                primary_sizing: primary,
                counter_sizing: counter,
                ..Default::default()
            }),
        )?;
        self.fill(id, parent, wide)?;
        Ok(id)
    }

    /// Lets a layer take the width of its row, where there is one.
    fn fill(&mut self, id: NodeId, parent: NodeId, wide: Wide) -> EditResult {
        let in_row = self.e.doc.get(parent).and_then(|n| n.kind.frame_props()).is_some_and(|f| f.auto_layout.is_some());
        if wide == Wide::Fill && in_row {
            self.e.set_sizing(&[id], Some(Sizing::Fill), None)?;
        }
        Ok(())
    }

    fn text(&mut self, parent: NodeId, name: &str, s: &str, (size, weight): (f32, u16), ink: Color, wide: bool) -> EditResult<NodeId> {
        let size = if self.look.small && size > 30. { (size * 0.58).round().max(28.) } else { size };
        let id = self.e.insert(Node::text(NodeId(0), Rect::new(0., 0., 10., 10.), s, Default::default()), parent, None)?;
        self.e.rename(id, name)?;
        self.e.edit_nodes(&[id], |n| {
            if let NodeKind::Text(t) = &mut n.kind {
                (t.style.font_size, t.style.font_weight) = (size, weight);
                t.style.line_height = LineHeight::Pixels((size * if size > 30. { 1.12 } else { 1.5 }).round());
                t.style.letter_spacing = if size > 30. { size * -0.02 } else { 0. };
                t.style.fills = vec![Paint::solid(ink)];
                t.auto_resize = if wide { TextAutoResize::Height } else { TextAutoResize::WidthAndHeight };
            }
        })?;
        self.fill(id, parent, if wide { Wide::Fill } else { Wide::Hug })?;
        Ok(id)
    }

    fn centered(&mut self, id: NodeId) -> EditResult {
        self.e.edit_nodes(&[id], |n| {
            if let NodeKind::Text(t) = &mut n.kind {
                t.style.align_h = TextAlignH::Center;
            }
        })?;
        Ok(())
    }

    fn round(&mut self, id: NodeId, r: f32) -> EditResult {
        self.e.edit_nodes(&[id], |n| n.corner_radii = [r; 4])?;
        Ok(())
    }

    fn button(&mut self, parent: NodeId, label: &str, main: bool) -> EditResult<NodeId> {
        let (fill, ink) = if main { (self.look.ink, self.look.paper) } else { (self.look.tint, self.look.ink) };
        let b = self.stack(parent, "Button", Wide::Hug, Stack::new(ACROSS, 8.).pad(12., 22.).middle(), Some(fill))?;
        self.round(b, 24.)?;
        self.text(b, "Label", label, (16., 500), ink, false)?;
        self.e.change_site(&[b], &SiteChange { hover: Some(SiteHover::Dim), press: Some(true), ..Default::default() })?;
        Ok(b)
    }

    /// A label with a box below it, or a box with its label behind it. Gives the box.
    fn field(&mut self, form: NodeId, f: &SiteField) -> EditResult<NodeId> {
        let (ink, soft, tint) = (self.look.ink, self.look.soft, self.look.tint);
        let small = f.kind == SiteFieldKind::Checkbox;
        let way = if small { Stack::new(ACROSS, 10.).middle() } else { Stack::new(DOWN, 8.) };
        let row = self.stack(form, &format!("{} field", f.label), Wide::Fill, way, None)?;
        if small {
            let mut n = Node::rectangle(NodeId(0), Rect::new(0., 0., 20., 20.));
            (n.name, n.corner_radii, n.fills) = ("Box".into(), [5.; 4], vec![Paint::solid(tint)]);
            let id = self.e.insert(n, row, None)?;
            self.text(row, "Label", &f.label, (16., 400), ink, false)?;
            self.e.set_site_field(id, Some(f.clone()))?;
            return Ok(id);
        }
        self.text(row, "Label", &f.label, (15., 500), ink, false)?;
        let id = self.stack(row, "Box", Wide::Fill, Stack::new(DOWN, 0.).pad(14., 16.), Some(tint))?;
        self.round(id, 10.)?;
        let words = if f.placeholder.is_empty() { " " } else { &f.placeholder };
        self.text(id, "Example", words, (16., 400), soft, true)?;
        if f.kind == SiteFieldKind::Long {
            self.e.set_sizing(&[id], None, Some(Sizing::Fixed))?;
            self.e.place(&[id], Placement { h: Some(140.), ..Default::default() })?;
        }
        self.e.set_site_field(id, Some(f.clone()))?;
        Ok(id)
    }

    fn across(&self) -> LayoutDirection {
        if self.look.small { DOWN } else { ACROSS }
    }

    /// The padding of a section.
    fn room(&self) -> (f32, f32) {
        if self.look.small { (56., 24.) } else { (112., 80.) }
    }

    fn cards(&mut self, parent: NodeId, name: &str, all: &[[&str; 3]]) -> EditResult {
        let row = self.stack(parent, name, Wide::Fill, Stack::new(self.across(), 24.), None)?;
        for [small, big, text] in all {
            let card = self.stack(row, "Card", Wide::Fill, Stack::new(DOWN, 12.).pad(32., 32.), Some(self.look.tint))?;
            self.round(card, 20.)?;
            if !small.is_empty() {
                self.text(card, "Name", small, (17., 500), self.look.soft, true)?;
            }
            self.text(card, "Title", big, (if small.is_empty() { 22. } else { 36. }, 600), self.look.ink, true)?;
            self.text(card, "Text", text, (17., 400), self.look.soft, true)?;
            self.e.change_site(&[card], &SiteChange { reveal: Some(SiteReveal::Rise), ..Default::default() })?;
        }
        Ok(())
    }

    fn block(&mut self, parent: NodeId, block: Block, wide: Wide) -> EditResult<NodeId> {
        let ((v, h), small) = (self.room(), self.look.small);
        let (ink, soft) = (self.look.ink, self.look.soft);
        let s = match block {
            Block::Header => Stack::new(ACROSS, 32.).pad(20., h).middle().apart(),
            Block::Footer => Stack::new(self.across(), 24.).pad(40., h).middle().apart(),
            Block::Picture => Stack::new(self.across(), if small { 32. } else { 80. }).pad(v, h).middle(),
            Block::Questions => Stack::new(self.across(), if small { 24. } else { 80. }).pad(v, h),
            Block::Hero | Block::Quote | Block::Call => Stack::new(DOWN, 28.).pad(v, h).middle(),
            Block::Features | Block::Prices | Block::Form => Stack::new(DOWN, 48.).pad(v, h),
        };
        let words = if small { Wide::Fill } else { Wide::Px(820.) };
        let id = self.stack(parent, block.title(), wide, s, None)?;
        match block {
            Block::Header => {
                self.text(id, "Name", "Your name", (20., 600), ink, false)?;
                let nav = self.stack(id, "Nav", Wide::Hug, Stack::new(ACROSS, 28.).middle(), None)?;
                for s in ["Features", "Questions"] {
                    self.text(nav, s, s, (16., 400), ink, false)?;
                }
            }
            Block::Hero => {
                let t = self.stack(id, "Words", words, Stack::new(DOWN, 24.).middle(), None)?;
                let title = self.text(t, "Title", "Say what you make in one line", (72., 600), ink, true)?;
                self.centered(title)?;
                let lead = self.text(t, "Lead", "Then say who it is for and what gets better. Two sentences are enough.", (20., 400), soft, true)?;
                self.centered(lead)?;
                let row = self.stack(t, "Actions", Wide::Hug, Stack::new(ACROSS, 12.).pad(8., 0.).middle(), None)?;
                self.button(row, "Get started", true)?;
                self.button(row, "Learn more", false)?;
            }
            Block::Features => {
                self.text(id, "Title", "Three things that matter", (48., 600), ink, true)?;
                self.cards(
                    id,
                    "Cards",
                    &[
                        ["", "The first reason", "Explain it the way you would to a friend."],
                        ["", "The second reason", "One idea for each card keeps it easy to read."],
                        ["", "The third reason", "Numbers and examples say more than adjectives."],
                    ],
                )?;
            }
            Block::Picture => {
                let mut n = Node::rectangle(NodeId(0), Rect::new(0., 0., 320., if small { 260. } else { 440. }));
                (n.name, n.corner_radii, n.fills) = ("Picture".into(), [20.; 4], vec![Paint::solid(self.look.tint)]);
                let picture = self.e.insert(n, id, None)?;
                self.fill(picture, id, Wide::Fill)?;
                let t = self.stack(id, "Words", Wide::Fill, Stack::new(DOWN, 20.), None)?;
                self.text(t, "Title", "Show it in use", (44., 600), ink, true)?;
                self.text(t, "Text", "Put a picture in the box and tell what people see in it.", (18., 400), soft, true)?;
            }
            Block::Quote => {
                let t = self.stack(id, "Words", words, Stack::new(DOWN, 24.).middle(), None)?;
                let said = self.text(t, "Quote", "Write down what someone said about your work.", (36., 500), ink, true)?;
                self.centered(said)?;
                let who = self.text(t, "Who", "Name, and what they do", (17., 400), soft, true)?;
                self.centered(who)?;
            }
            Block::Prices => {
                self.text(id, "Title", "Prices", (48., 600), ink, true)?;
                self.cards(
                    id,
                    "Plans",
                    &[
                        ["Small", "0", "What people get without paying."],
                        ["Medium", "12", "What most people need."],
                        ["Large", "48", "What a whole team needs."],
                    ],
                )?;
            }
            Block::Questions => {
                self.text(id, "Title", "Questions", (44., 600), ink, true)?;
                let list = self.stack(id, "Answers", Wide::Fill, Stack::new(DOWN, 32.), None)?;
                for q in ["What do people ask first?", "What do they ask before they pay?", "Where do they get help?"] {
                    let one = self.stack(list, "Answer", Wide::Fill, Stack::new(DOWN, 8.), None)?;
                    self.text(one, "Question", q, (20., 600), ink, true)?;
                    self.text(one, "Text", "Answer in one or two sentences.", (17., 400), soft, true)?;
                }
            }
            Block::Call => {
                let title = self.text(id, "Title", "Ready when you are", (52., 600), ink, true)?;
                self.centered(title)?;
                self.button(id, "Get started", true)?;
            }
            Block::Form => {
                self.text(id, "Title", "Write to us", (48., 600), ink, true)?;
                let form = self.stack(id, "Form", if small { Wide::Fill } else { Wide::Px(560.) }, Stack::new(DOWN, 20.), None)?;
                self.e.set_site_form(form, Some(SiteForm::default()))?;
                let field = |kind, label: &str, placeholder: &str| SiteField {
                    kind,
                    label: label.into(),
                    placeholder: placeholder.into(),
                    required: true,
                    ..Default::default()
                };
                self.field(form, &field(SiteFieldKind::Text, "Name", "Your name"))?;
                self.field(form, &field(SiteFieldKind::Email, "Mail", "you@example.com"))?;
                self.field(form, &field(SiteFieldKind::Long, "Message", "What is it about?"))?;
                self.button(form, "Send", true)?;
            }
            Block::Footer => {
                self.text(id, "Rights", "Your name", (16., 400), soft, false)?;
                let mail = self.text(id, "Mail", "hello@example.com", (16., 400), ink, false)?;
                self.e.set_site_link(mail, Some(SiteLink::Contact("mailto:hello@example.com".into())))?;
            }
        }
        Ok(id)
    }
}

/// The links of the header lead to the sections with their names.
fn join(e: &mut Editor, page: NodeId) -> EditResult {
    let named = |e: &Editor, at: NodeId, name: &str| e.doc.get(at)?.children.iter().copied().find(|c| e.doc.get(*c).is_some_and(|n| n.name == name));
    let Some(nav) = named(e, page, "Header").and_then(|h| named(e, h, "Nav")) else { return Ok(()) };
    for name in ["Features", "Questions"] {
        if let (Some(link), Some(to)) = (named(e, nav, name), named(e, page, name)) {
            e.set_site_link(link, Some(SiteLink::Layer(to)))?;
        }
    }
    let actions = named(e, page, "Opening").and_then(|h| named(e, h, "Words")).and_then(|w| named(e, w, "Actions"));
    let buttons = actions.and_then(|a| e.doc.get(a)).map(|a| a.children.clone()).unwrap_or_default();
    for (button, to) in buttons.into_iter().zip(["Questions", "Features"]) {
        if let Some(to) = named(e, page, to) {
            e.set_site_link(button, Some(SiteLink::Layer(to)))?;
        }
    }
    Ok(())
}

impl Editor {
    /// Adds a section at the end of a page of the site, or before the layer at `index`.
    pub fn add_site_block(&mut self, frame: NodeId, block: Block, index: Option<usize>) -> EditResult<NodeId> {
        let n = self.doc.get(frame).ok_or(EditError::NoLayer(frame.0))?;
        if screen_of(&self.doc, frame) != Some(frame) || !matches!(n.kind, NodeKind::Frame(_)) {
            return Err(EditError::invalid("Sections go into a frame that is not inside another one."));
        }
        let column = match n.kind.frame_props().and_then(|f| f.auto_layout.as_ref()) {
            None => false,
            Some(a) if a.direction == DOWN => true,
            Some(_) => return Err(EditError::invalid("This frame is a row. Sections need a frame without auto layout, or one that stacks downwards.")),
        };
        let (width, count) = (n.size.x, n.children.len());
        // Below what is there already, but above a footer.
        let last = n.children.last().and_then(|c| self.doc.get(*c)).is_some_and(|n| n.name == Block::Footer.title());
        let index = index.map(|i| i.min(count)).or_else(|| (column && last && block != Block::Footer).then(|| count - 1));
        let end = n.children.iter().filter_map(|c| self.bounds(*c)).map(|b| b.y + b.h).fold(f32::MIN, f32::max);
        let top = self.bounds(frame).map_or(0., |b| b.y);
        self.one_step(|e| {
            let look = Look::on(e, frame);
            let id = Pen { e, look }.block(frame, block, if column { Wide::Fill } else { Wide::Px(width) })?;
            if column {
                if let Some(i) = index {
                    e.move_to(&[id], frame, i)?;
                }
            } else {
                let y = (end - top).max(0.);
                e.place(&[id], Placement { x: Some(0.), y: Some(y), ..Default::default() })?;
                let tall = y + e.doc.get(id).map_or(0., |n| n.size.y);
                if e.doc.get(frame).is_some_and(|n| n.size.y < tall) {
                    e.place(&[frame], Placement { h: Some(tall), ..Default::default() })?;
                }
            }
            e.select([id]);
            Ok(id)
        })
    }

    /// Draws a field with its label at the end of a form, above the button that sends it. Gives the box of the field.
    pub fn add_site_field(&mut self, form: NodeId, field: SiteField) -> EditResult<NodeId> {
        let n = self.doc.get(form).ok_or(EditError::NoLayer(form.0))?;
        if super::props_of(&self.doc, form).form.is_none() {
            return Err(EditError::invalid("This frame is no form yet."));
        }
        if n.kind.frame_props().and_then(|f| f.auto_layout.as_ref()).is_none_or(|a| a.direction != DOWN) {
            return Err(EditError::invalid("New fields need a form with auto layout that stacks downwards."));
        }
        if field.label.trim().is_empty() {
            return Err(EditError::invalid("A new field needs a label."));
        }
        let button = super::forms::button_of(&self.doc, form);
        let at = n.children.iter().position(|c| Some(*c) == button);
        self.one_step(|e| {
            let look = Look::on(e, screen_of(&e.doc, form).unwrap_or(form));
            let id = Pen { e, look }.field(form, &field)?;
            if let (Some(at), Some(row)) = (at, e.doc.get(id).and_then(|n| n.parent)) {
                e.move_to(&[row], form, at)?;
            }
            e.select([id]);
            Ok(id)
        })
    }

    /// Draws a new page with a few sections beside what is there, and puts it on the site.
    pub fn add_site_start(&mut self, name: &str) -> EditResult<NodeId> {
        let name = if name.trim().is_empty() { "Home" } else { name.trim() };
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
            for block in START {
                pen.block(id, block, Wide::Fill)?;
            }
            join(e, id)?;
            // Every frame is a page until somebody chose, and then this one is chosen too.
            if chosen || !slug.is_empty() {
                e.set_site_page(id, Some(SitePage { slug, ..Default::default() }))?;
            }
            e.select([id]);
            Ok(id)
        })
    }
}

/// An address made from a name that is not taken yet.
pub fn free_slug(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let name = name.to_lowercase();
    let words: Vec<&str> = name.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let base: String = words.join("-").chars().take(50).collect();
    let base = clean_slug(base.trim_matches('-')).ok().filter(|b| !b.is_empty()).unwrap_or_else(|| "page".into());
    if !taken(&base) { base } else { (2..).map(|n| format!("{base}-{n}")).find(|s| !taken(s)).unwrap_or(base) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::site;

    #[test]
    fn a_page_starts_with_sections_and_is_one_step() {
        let mut e = Editor::blank("x");
        let before = e.state();
        let home = e.add_site_start("").unwrap();
        assert_eq!(e.doc.get(home).unwrap().children.len(), START.len());
        assert_eq!(site::problems(&e.doc).iter().filter(|p| p.text.contains("nowhere")).count(), 0);
        let second = e.add_site_start("About us").unwrap();
        let all = site::pages(&e.doc);
        assert_eq!(all.iter().map(|p| (p.frame, p.page.slug.as_str())).collect::<Vec<_>>(), [(home, ""), (second, "about-us")]);
        assert_eq!(site::export(&e.doc).unwrap().pages, 2);
        e.undo().unwrap();
        e.undo().unwrap();
        assert_eq!(e.state(), before);
    }

    #[test]
    fn every_section_goes_into_every_kind_of_page() {
        for (block, _, title) in Block::ALL {
            for width in [390., 1440.] {
                let mut e = Editor::blank("x");
                let mut n = Node::frame(NodeId(0), Rect::new(0., 0., width, 200.));
                n.fills = vec![Paint::solid(grey(10))];
                let page = e.page();
                let frame = e.insert(n, page, None).unwrap();
                e.insert(Node::rectangle(NodeId(0), Rect::new(0., 0., 50., 90.)), frame, None).unwrap();
                let id = e.add_site_block(frame, block, None).unwrap();
                let (b, f) = (e.bounds(id).unwrap(), e.bounds(frame).unwrap());
                assert_eq!((b.y - f.y, b.w), (90., width), "{title}");
                assert!(b.y + b.h <= f.y + f.h + 0.5, "{title} fits its page");
                assert!(e.add_site_block(id, block, None).is_err(), "a section is not a page");
            }
        }
    }

    #[test]
    fn sections_stay_above_the_footer() {
        let mut e = Editor::blank("x");
        let home = e.add_site_start("Home").unwrap();
        let id = e.add_site_block(home, Block::Prices, None).unwrap();
        let kids = e.doc.get(home).unwrap().children.clone();
        assert_eq!(kids.iter().position(|k| *k == id), Some(kids.len() - 2));
    }
}
