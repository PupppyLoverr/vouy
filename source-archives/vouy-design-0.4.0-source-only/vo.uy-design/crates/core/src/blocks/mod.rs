//! Ready parts and whole designs, written as markup. Their colours are variables with light and
//! dark. A document that has variables with these names keeps its own values.

use std::collections::BTreeMap;

use vds_doc::{Color, LayoutDirection, NodeId, NodeKind, Rect, VariableCollection, VariableKind, VariableValue, Vec2};

use crate::editor::{EditError, EditResult, Editor};
use crate::markup::ink_on;
use crate::ops::{Write, Written};

const THEME: &str = include_str!("theme.txt");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    App,
    Website,
    Template,
}

impl Group {
    pub const ALL: [Group; 3] = [Group::App, Group::Website, Group::Template];

    pub fn label(self) -> &'static str {
        match self {
            Group::App => "App",
            Group::Website => "Website",
            Group::Template => "Templates",
        }
    }
}

#[derive(Debug)]
pub struct Block {
    pub id: &'static str,
    pub name: &'static str,
    /// One line that says what is in it.
    pub about: &'static str,
    pub group: Group,
    body: &'static str,
}

macro_rules! list {
    ($($group:ident $id:literal $name:literal $about:literal),* $(,)?) => {
        &[$(Block { id: $id, name: $name, about: $about, group: Group::$group, body: include_str!(concat!($id, ".txt")) }),*]
    };
}

const ALL: &[Block] = list![
    App "app-bar" "App bar" "Title with back and more",
    App "tab-bar" "Tab bar" "Four tabs with icons",
    App "list" "List" "Rows with icon, title and line",
    App "card" "Card" "Picture, title, text and button",
    App "form" "Form" "Fields, checkbox and button",
    App "sign-in" "Sign in" "A whole screen to sign in",
    App "settings" "Settings" "Profile, switches and rows",
    App "chat" "Chat" "Messages and a field to write",
    App "dialog" "Dialog" "A question over a dimmed screen",
    App "empty" "Empty state" "What to do when nothing is there",
    Website "nav" "Navigation" "Logo, links and buttons",
    Website "hero-center" "Hero, centered" "Large headline with two buttons",
    Website "hero-split" "Hero, with picture" "Headline beside a picture",
    Website "hero-screen" "Hero, with product" "Headline over an app window",
    Website "features" "Features" "Three cards with icons",
    Website "steps" "Steps" "Three steps in a row",
    Website "pricing" "Pricing" "Three plans side by side",
    Website "quote" "Quote" "One sentence from a person",
    Website "faq" "Questions" "Questions, the first one open",
    Website "cta" "Call to action" "Colored box with a button",
    Website "footer" "Footer" "Logo, three lists and icons",
    Template "phone-app" "Phone app" "Five linked screens",
    Template "landing" "Landing page" "A whole website, 1440 wide",
    Template "dashboard" "Dashboard" "Numbers, charts and a list",
    Template "portfolio" "Portfolio" "Your work on one page",
    Template "pitch" "Pitch deck" "Six slides, 1920 × 1080",
    Template "social" "Social posts" "Three posts and a story",
    // gen
    App "search-bar" "Search bar" "Search with filter chips",
    App "segments" "Segmented control" "Switch between three views",
    App "profile" "Profile header" "Picture, name, numbers and buttons",
    App "stat-tiles" "Number tiles" "Four numbers in a grid",
    App "progress" "Progress list" "Goals with bars",
    App "notifications" "Notifications" "What happened while you were away",
    App "calendar" "Calendar" "A month to pick a day in",
    App "player" "Music player" "Cover, progress and controls",
    App "product-grid" "Product grid" "Four things to buy",
    App "cart" "Cart" "What is in the basket and the total",
    App "order-status" "Order status" "Steps of a delivery",
    App "welcome-ideas" "Welcome, ideas" "A welcome screen",
    App "welcome-share" "Welcome, sharing" "A welcome screen",
    App "welcome-safe" "Welcome, privacy" "A welcome screen",
    App "permission" "Permission request" "Ask before sending notifications",
    App "toast" "Toast" "A short message with undo",
    App "sheet" "Bottom sheet" "Actions that slide up",
    App "files" "File list" "Files with size and date",
    App "contacts" "Contacts" "People with a call button",
    App "inbox" "Inbox" "Messages with a preview",
    App "weather" "Weather" "Today and the next days",
    App "activity" "Activity rings" "Today at a glance",
    App "habits" "Habit list" "Tick what you did",
    App "recipe" "Recipe" "Picture, facts and what you need",
    App "event" "Event card" "When, where and who is coming",
    App "review-form" "Rating form" "Stars and a comment",
    App "upload" "Upload" "A place to drop a file",
    App "reset-password" "Reset password" "Ask for a new password",
    App "verify-code" "Code check" "Six digit code",
    App "error-screen" "Error screen" "Your work is safe. Try once more.",
    App "success" "Success screen" "Your order is placed. We sent the details by email.",
    App "no-results" "No results" "Try fewer or shorter words.",
    App "plans-mobile" "Plan picker" "Two plans to choose from",
    App "wallet" "Balance" "Money and quick actions",
    App "transactions" "Transactions" "Money in and out",
    App "board-column" "Board column" "Cards of one stage",
    App "todo" "To do list" "Tasks with a box each",
    App "poll" "Poll" "A question with results",
    App "comments" "Comment thread" "Comments with a reply field",
    App "stories" "Story row" "Round pictures of people",
    App "feed-post" "Feed post" "A picture with likes",
    App "booking" "Booking" "Pick a time",
    App "map-card" "Place card" "A place with directions",
    App "account-menu" "Account menu" "Profile and links",
    Website "nav-centered" "Navigation, centered" "Logo between the links",
    Website "nav-pill" "Navigation, pill" "A floating bar",
    Website "banner" "Announcement bar" "One line at the top",
    Website "hero-email" "Hero, email" "A headline and a sign up field",
    Website "hero-stats" "Hero, numbers" "A headline with three numbers",
    Website "hero-app" "Hero, app" "Words next to a phone",
    Website "hero-search" "Hero, search" "A large search field",
    Website "logo-strip" "Logo strip" "Names of who uses it",
    Website "features-cards" "Features, cards" "Three linked cards",
    Website "feature-left" "Feature, picture left" "Words beside a picture",
    Website "feature-right" "Feature, picture right" "Words beside a picture",
    Website "bento" "Features, bento" "Tiles of different widths",
    Website "stats-band" "Numbers band" "Four numbers on the accent",
    Website "testimonials" "Testimonials" "Three things people said",
    Website "quote-big" "Quote, large" "One large quote",
    Website "team" "Team" "Four people",
    Website "blog-grid" "Blog, cards" "Three posts",
    Website "blog-list" "Blog, list" "Posts one below the other",
    Website "article" "Article" "Title, author and text",
    Website "pricing-two" "Prices, two plans" "Free and paid",
    Website "compare-table" "Comparison table" "Two plans line by line",
    Website "faq-columns" "Questions, two columns" "Four answers",
    Website "contact" "Contact form" "A form with ways to reach you",
    Website "newsletter" "Newsletter" "Ask for an email address",
    Website "cta-split" "Call to action, split" "Words left, buttons right",
    Website "footer-simple" "Footer, one line" "Name, links and year",
    Website "gallery" "Gallery" "Six pictures",
    Website "shop-grid" "Store, products" "Four products",
    Website "product-detail" "Store, one product" "Picture, price and choices",
    Website "changelog" "Changelog" "What changed, by date",
    Website "roadmap" "Roadmap" "Now, next and later",
    Website "jobs" "Open jobs" "Roles to apply for",
    Website "schedule" "Event schedule" "Talks by the hour",
    Website "integrations" "Integrations" "Tools it works with",
    Website "code-sample" "Code sample" "Code next to words",
    Website "docs-layout" "Docs page" "Contents, text and outline",
    Website "link-page" "Link page" "One screen of links",
    Website "waitlist" "Waitlist" "One screen to collect addresses",
    Website "not-found" "Page not found" "A friendly 404",
    Website "steps-numbers" "How it works, numbered" "Three steps across",
    Template "saas-site" "Software website" "A whole page for an app",
    Template "product-site" "Product website" "One product, told in order",
    Template "agency-site" "Studio website" "Work, people and contact",
    Template "blog-home" "Blog home" "Posts and a letter",
    Template "article-page" "Article page" "One story to read",
    Template "store-front" "Store front" "Products and a letter",
    Template "product-page" "Product page" "One thing to buy",
    Template "pricing-page" "Pricing page" "Plans, a table and answers",
    Template "about-page" "About page" "Who you are",
    Template "contact-page" "Contact page" "A form and answers",
    Template "careers-page" "Careers page" "Why join, and open roles",
    Template "event-page" "Event page" "A day with a plan",
    Template "release-page" "Release notes page" "What changed and what is next",
    Template "developer-page" "Developer page" "Code, tools and docs",
    Template "coming-soon" "Coming soon" "A waitlist and the plan",
    Template "course-site" "Course website" "Search, lessons and prices",
    Template "shop-app" "Shop app" "Browse, basket and order",
    Template "money-app" "Money app" "Balance, payments and goals",
    Template "health-app" "Health app" "Activity, habits and weather",
    Template "social-app" "Social app" "Feed, people and messages",
    Template "work-app" "Team app" "Tasks, board and chat",
    Template "food-app" "Cooking app" "Recipes and a shopping list",
    Template "booking-app" "Booking app" "Find a place and book it",
    Template "welcome-flow" "Welcome flow" "Three screens to start",
    Template "account-flow" "Account flow" "Forgot, code and account",
    // end gen
];

/// Parts to put into a design.
pub fn blocks() -> impl Iterator<Item = &'static Block> {
    ALL.iter().filter(|b| b.group != Group::Template)
}

/// Whole designs to start from.
pub fn templates() -> impl Iterator<Item = &'static Block> {
    ALL.iter().filter(|b| b.group == Group::Template)
}

pub fn all() -> &'static [Block] {
    ALL
}

pub fn find(id: &str) -> Option<&'static Block> {
    ALL.iter().find(|b| b.id == id)
}

impl Block {
    /// The markup with its variables. A line such as `@nav` stands for that block, as wide as what is around it.
    pub fn markup(&self) -> String {
        let mut out = String::new();
        for line in self.body.lines() {
            match line.trim().strip_prefix('@').and_then(find) {
                Some(b) => out.push_str(&b.body.replacen(" w=1440", " w=fill", 1).replacen(" w=390", " w=fill", 1)),
                None => out.push_str(line),
            }
            out.push('\n');
        }
        // The variables of the block itself come first, so they win over those of the theme.
        match out.find("</vars>").map(|at| at + "</vars>".len()) {
            Some(at) => format!("{}\n{THEME}{}", &out[..at], &out[at..]),
            None => format!("{THEME}{out}"),
        }
    }

    /// A new document with only this in it.
    pub fn document(&self) -> EditResult<Editor> {
        let mut e = Editor::blank(self.name);
        let page = e.page();
        e.place_block(self, page, None)?;
        e.clear_selection();
        Ok(e)
    }
}

/// The outer layers without their x and y, for a parent that places them itself.
fn without_places(markup: &str) -> String {
    let place = |word: &&str| word.starts_with("x=") || word.starts_with("y=");
    let line = |l: &str| {
        if l.starts_with('<') { l.split(' ').enumerate().filter(|(i, w)| *i > 6 || !place(w)).map(|w| w.1).collect::<Vec<_>>().join(" ") } else { l.into() }
    };
    markup.lines().map(line).collect::<Vec<_>>().join("\n")
}

impl Editor {
    /// The theme as it suits this document: in the collection that has such colors already, and with the
    /// colors on and beside an accent of its own.
    fn theme(&self) -> String {
        let names: Vec<&str> = THEME.split("name=\"").skip(1).filter_map(|l| l.split('"').next()).collect();
        let is = |c: &VariableCollection, name: &str| c.modes.iter().any(|m| m.name.eq_ignore_ascii_case(name));
        let has = |c: &VariableCollection| c.variables.iter().filter_map(|v| self.doc.variables.get(v)).any(|v| names.contains(&v.name.as_str()));
        let mut out = THEME.to_string();
        if let Some(home) = self.variable_collections().iter().find(|c| is(c, "light") && is(c, "dark") && has(c))
            && !home.name.contains(['"', '<', '&'])
        {
            out = out.replacen("\"Theme\"", &format!("\"{}\"", home.name), 1);
        }
        let Some(accent) = self.doc.variables.values().find(|v| v.name == "accent" && v.kind == VariableKind::Color) else { return out };
        let all = self.colors_named("accent").unwrap_or_default();
        let modes = self.doc.variable_collections.get(&accent.collection).map(|c| c.modes.as_slice()).unwrap_or_default();
        let of = |mode: &str| {
            let id = modes.iter().find(|m| m.name.eq_ignore_ascii_case(mode)).map(|m| &m.id);
            match id.and_then(|id| accent.values.get(id)) {
                Some(VariableValue::Color(c)) => Some(*c),
                _ => all.first().copied(),
            }
        };
        let (Some(light), Some(dark)) = (of("light"), of("dark")) else { return out };
        let mix = |c: Color, back: f32, part: f32| {
            let of = |v: f32| ((v * part + back * (1. - part)).clamp(0., 1.) * 255.).round() as u8;
            format!("#{:02X}{:02X}{:02X}", of(c.r), of(c.g), of(c.b))
        };
        let fresh = [("on-accent", ink_on(&[light]).to_string(), ink_on(&[dark]).to_string()), ("accent-soft", mix(light, 1., 0.12), mix(dark, 0.07, 0.2))];
        let line = |l: &str| match fresh.iter().find(|f| l.contains(&format!("\"{}\"", f.0))) {
            Some((name, light, dark)) => format!("  <var name=\"{name}\" light=\"{light}\" dark=\"{dark}\"/>\n"),
            None => format!("{l}\n"),
        };
        out.lines().map(line).collect()
    }

    /// Gives the components of a block names that no component of the document has, so that a block can be placed twice.
    fn own_components(&self, mut markup: String) -> String {
        let taken: Vec<&str> =
            self.doc.nodes.values().filter(|n| matches!(n.kind, NodeKind::Component(_) | NodeKind::ComponentSet(_))).map(|n| n.name.as_str()).collect();
        let names: Vec<String> = markup.split("<component name=\"").skip(1).filter_map(|p| p.split('"').next().map(String::from)).collect();
        for name in names.iter().filter(|n| taken.contains(&n.as_str())) {
            let free = (2..).map(|i| format!("{name} {i}")).find(|n| !taken.contains(&n.as_str())).unwrap_or_default();
            markup = markup.replace(&format!("<component name=\"{name}\""), &format!("<component name=\"{free}\""));
            markup = markup.replace(&format!("of=\"{name}\""), &format!("of=\"{free}\""));
        }
        markup
    }

    /// Adds a block as one undo step. In a row or col it takes the width that is there.
    pub fn place_block(&mut self, block: &Block, parent: NodeId, index: Option<usize>) -> EditResult<Written> {
        let node = self.node(parent)?;
        let on_page = matches!(node.kind, NodeKind::Page { .. });
        let taken = self.bounds_of(&node.children).filter(|_| on_page);
        let markup = block.markup().replacen(THEME, &self.theme(), 1);
        let markup = if on_page { markup } else { without_places(&markup) };
        let markup = self.own_components(markup);
        self.one_step(|e| {
            let done = e.write_markup(&markup, Write::Into { parent, index }, &BTreeMap::new())?;
            // Screens with a place of their own go next to what is there, all together.
            let new = e.bounds_of(&done.roots).ok_or_else(|| EditError::invalid("This block is empty."))?;
            if let Some(b) = taken.filter(|b| new.x < b.x + b.w) {
                e.nudge(&done.roots, (b.x + b.w + 100. - new.x).round(), (b.y - new.y).round())?;
            }
            Ok(done)
        })
    }

    /// The place a block gets at a point of the page: between the parts of the screen there, or on the page.
    pub fn block_place(&self, at: Vec2) -> (NodeId, usize) {
        let page = self.page();
        let on = |id: &NodeId| {
            let n = self.doc.get(*id).filter(|n| n.visible && !n.locked)?;
            let frame = matches!(n.kind, NodeKind::Frame(_) | NodeKind::Component(_));
            frame.then(|| self.bounds(*id)).flatten().filter(|b| b.contains(at)).map(|_| n)
        };
        let Some(screen) = self.page_node().children.iter().rev().find_map(on) else { return (page, usize::MAX) };
        let Some(layout) = screen.kind.frame_props().and_then(|f| f.auto_layout) else { return (screen.id, usize::MAX) };
        let before = |id: &NodeId| {
            let part = |b: Rect| if layout.direction == LayoutDirection::Horizontal { at.x < b.x + b.w / 2. } else { at.y < b.y + b.h / 2. };
            self.doc.get(*id).is_some_and(|n| n.visible && !n.layout_child.absolute) && self.bounds(*id).is_some_and(part)
        };
        (screen.id, screen.children.iter().position(before).unwrap_or(screen.children.len()))
    }

    /// Puts a block where it was dropped, as one undo step.
    pub fn drop_block(&mut self, block: &Block, at: Vec2) -> EditResult<Written> {
        if !(at.x.is_finite() && at.y.is_finite()) {
            return Err(EditError::invalid("That number is too large."));
        }
        let (parent, index) = self.block_place(at);
        let flows = self.node(parent)?.kind.frame_props().is_some_and(|f| f.auto_layout.is_some());
        self.one_step(|e| {
            let done = e.place_block(block, parent, Some(index))?;
            if flows {
                return Ok(done);
            }
            let area = done.roots.iter().filter_map(|id| e.bounds(*id)).reduce(|a, b| a.union(&b));
            if let Some(b) = area {
                e.nudge(&done.roots, (at.x - b.x - b.w / 2.).round(), (at.y - b.y - b.h / 2.).round())?;
            }
            Ok(done)
        })
    }

    /// Adds a block to the chosen screen if that has auto layout, or else to the page. One undo step.
    pub fn add_block(&mut self, block: &Block) -> EditResult<Written> {
        let page = self.page();
        let takes = |id: &NodeId| {
            self.doc.get(*id).is_some_and(|n| n.parent == Some(page) && !n.locked && n.kind.frame_props().is_some_and(|f| f.auto_layout.is_some()))
        };
        let parent = Some(self.selection()).filter(|s| s.len() == 1).and_then(|s| s.first().copied()).filter(takes).unwrap_or(page);
        self.place_block(block, parent, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dropped_block_goes_into_the_screen_below_it() {
        let mut e = find("landing").unwrap().document().unwrap();
        let screen = e.page_node().children[0];
        let count = e.node(screen).unwrap().children.len();
        let second = e.bounds(e.node(screen).unwrap().children[1]).unwrap();
        let done = e.drop_block(find("faq").unwrap(), Vec2::new(second.x + 20., second.y + 4.)).unwrap();
        assert_eq!(e.node(screen).unwrap().children[1], done.roots[0]);
        assert_eq!(e.bounds(done.roots[0]).unwrap().w, e.bounds(screen).unwrap().w);
        e.undo().unwrap();
        assert_eq!(e.node(screen).unwrap().children.len(), count);

        let done = e.drop_block(find("dialog").unwrap(), Vec2::new(-3000., 500.)).unwrap();
        let b = e.bounds(done.roots[0]).unwrap();
        assert_eq!(e.node(done.roots[0]).unwrap().parent, Some(e.page()));
        assert!((b.x + b.w / 2. + 3000.).abs() <= 1. && (b.y + b.h / 2. - 500.).abs() <= 1.);
        assert!(e.drop_block(find("dialog").unwrap(), Vec2::new(f32::NAN, 0.)).is_err());

        // A deck has its slides in two rows. They stay together beside what is there, or stand in a row or col.
        e.undo().unwrap();
        e.clear_selection();
        let right = e.page_bounds().unwrap();
        let slides = e.add_block(find("pitch").unwrap()).unwrap().roots;
        let area = e.bounds_of(&slides).unwrap();
        assert_eq!((area.x, area.w, area.h), (right.x + right.w + 100., 6080., 2320.));
        e.undo().unwrap();
        assert_eq!(e.page_node().children.len(), 1, "one step");
        let slides = e.place_block(find("pitch").unwrap(), screen, None).unwrap().roots;
        assert!(slides.windows(2).all(|s| e.bounds(s[0]).unwrap().y < e.bounds(s[1]).unwrap().y));

        e.select([screen]);
        let done = e.add_block(find("footer").unwrap()).unwrap();
        assert_eq!(e.node(screen).unwrap().children.last(), Some(&done.roots[0]));
        e.clear_selection();
        let done = e.add_block(find("footer").unwrap()).unwrap();
        assert_eq!(e.node(done.roots[0]).unwrap().parent, Some(e.page()));
    }

    #[test]
    fn every_block_is_made_and_has_nothing_to_repair() {
        for b in all() {
            let mut e = b.document().unwrap_or_else(|m| panic!("{}: {m}", b.id));
            let page = e.page();
            let found = e.review(page).unwrap();
            assert!(found.is_empty(), "{}: {:#?}", b.id, found.iter().map(|f| &f.message).collect::<Vec<_>>());
            e.undo().unwrap();
            assert!(e.page_node().children.is_empty() && e.variable_collections().is_empty(), "{} is one step", b.id);
        }
    }

    #[test]
    fn dark_mode_can_be_read_too() {
        for b in all() {
            let mut e = b.document().unwrap();
            let c = e.variable_collections()[0].clone();
            let dark = c.modes.iter().find(|m| m.name == "dark").unwrap().id.clone();
            let tops = e.page_node().children.clone();
            e.set_variable_mode(&tops, &c.id, Some(&dark)).unwrap();
            let page = e.page();
            let found = e.review(page).unwrap();
            assert!(found.is_empty(), "{}: {:#?}", b.id, found.iter().map(|f| &f.message).collect::<Vec<_>>());
        }
    }

    #[test]
    fn a_block_suits_the_accent_that_is_there() {
        let mut e = Editor::blank("t");
        let vars = r##"<vars collection="Tokens"><var name="accent" Light="#FFD400" Dark="#7FD1A8"/></vars>"##;
        let page = e.page();
        e.write_markup(vars, Write::Into { parent: page, index: None }, &BTreeMap::new()).unwrap();
        let done = e.place_block(find("cta").unwrap(), page, None).unwrap();
        e.place_block(find("pricing").unwrap(), page, None).unwrap();
        let c: Vec<_> = e.variable_collections().into_iter().cloned().collect();
        assert_eq!((c.len(), c[0].modes.len()), (1, 2), "one collection with one light and one dark");
        assert_eq!(e.review(done.roots[0]).unwrap().len(), 0);
        let dark = c[0].modes[1].id.clone();
        e.set_variable_mode(&done.roots, &c[0].id, Some(&dark)).unwrap();
        assert_eq!(e.review(done.roots[0]).unwrap().len(), 0);
    }

    #[test]
    fn a_block_with_components_can_be_placed_twice() {
        let mut e = Editor::blank("t");
        let page = e.page();
        e.place_block(find("team").unwrap(), page, None).unwrap();
        e.place_block(find("team").unwrap(), page, None).unwrap();
        let mains: Vec<_> = e.doc.nodes.values().filter(|n| matches!(n.kind, NodeKind::Component(_))).map(|n| n.name.clone()).collect();
        assert_eq!(mains.len(), 2);
        assert!(mains.contains(&"Team member".to_string()) && mains.contains(&"Team member 2".to_string()));
    }

    #[test]
    fn a_block_uses_the_colors_that_are_there() {
        let mut e = Editor::blank("t");
        let c = e.add_variable_collection("Mine").unwrap();
        e.add_variable(&c, "accent", vds_doc::VariableKind::Color, Some(vds_doc::VariableValue::Color(vds_doc::Color::rgb(200, 0, 0)))).unwrap();
        let page = e.page();
        e.place_block(find("cta").unwrap(), page, None).unwrap();
        e.place_block(find("nav").unwrap(), page, None).unwrap();
        assert_eq!(e.doc.variables.values().filter(|v| v.name == "accent").count(), 1);
        assert_eq!(e.doc.variables.values().filter(|v| v.name == "ink").count(), 1);
    }
}
