//! The right panel of the Website mode.

use crate::overlays::dialogs::{Ask, Dialog};
use gpui::{AnyElement, Context, Role, SharedString, Window, div, prelude::*, px};
use vouy_design_core::Editor;
use vouy_design_core::doc::*;
use vouy_design_core::site::{Block, Mode, NARROW, PagePlan, SiteChange, SiteLink, TABLET, free_slug, link_of, pages, problems, props_of};

use super::menus::{BANDS, DRIFTS, HOVERS, NARROWS, REVEALS, TAGS};
use super::{SitePick, SiteText};
use crate::panels::left::blocks::block_picture;
use crate::panels::right::prototype::note;
use crate::panels::right::{Choice, Common, Key};
use crate::theme::Theme;
use crate::thumbs;
use crate::ui::{self, Tips, section};
use crate::workspace::Workspace;

/// Problems the panel lists.
const LISTED: usize = 6;

/// The gap between the pictures of the ready sections.
const TILES: f32 = 6.;
/// The most pixels of such a picture, at twice the size it is shown at.
const PICTURE: (u32, u32) = (320, 176);

/// Every ready section on white, as on the page it is made for.
fn section_pictures() -> Vec<(&'static str, image::RgbaImage)> {
    let mut ed = Editor::blank("");
    let Ok(page) = ed.add_site_start("Page") else { return Vec::new() };
    let draw = |(block, id, _): (Block, &'static str, &str)| {
        let made = ed.add_site_block(page, block, None).ok()?;
        let mut picture = thumbs::layer(&ed.doc, made, PICTURE)?;
        for p in picture.pixels_mut() {
            let a = u32::from(p.0[3]);
            let [r, g, b] = [0, 1, 2].map(|i| ((u32::from(p.0[i]) * a + 255 * (255 - a)) / 255) as u8);
            p.0 = [r, g, b, 255];
        }
        Some((id, picture))
    };
    Block::ALL.into_iter().filter_map(draw).collect()
}

/// Whether the page a layer is on is one of these, and as what.
fn plan_with(plans: &[PagePlan], frame: NodeId) -> Option<(&PagePlan, Option<&'static str>)> {
    plans.iter().find_map(|p| match () {
        _ if p.frame == frame => Some((p, None)),
        _ if p.page.phone == Some(frame) => Some((p, Some("phone"))),
        _ if p.page.tablet == Some(frame) => Some((p, Some("tablet"))),
        _ => None,
    })
}

fn name_in<T: Copy + PartialEq>(list: &[(T, &'static str)], now: Common<T>) -> &'static str {
    match now {
        Common::One(v) => list.iter().find(|(t, _)| *t == v).map_or("Custom", |(_, name)| *name),
        _ => "Mixed",
    }
}

/// A label with its control.
pub(super) fn line(label: &'static str, control: AnyElement, cx: &gpui::App) -> AnyElement {
    let t = Theme::get(cx);
    div()
        .min_h(px(28.))
        .flex()
        .items_center()
        .gap(px(8.))
        .child(div().w(px(76.)).flex_none().truncate().text_color(t.muted).child(label))
        .child(div().flex_1().min_w_0().flex().items_center().child(control))
        .into_any_element()
}

fn has_picture(n: &Node) -> bool {
    n.children.is_empty() && !matches!(n.kind, NodeKind::Text(_)) && n.fills.iter().any(|p| matches!(p.kind, PaintKind::Image { .. }))
}

impl Workspace {
    pub fn site_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        let ids = self.ed.top_selection();
        let plans = pages(&self.ed.doc);
        if ids.is_empty() {
            out.push(self.site_settings(window, cx));
            out.push(self.site_pages(&plans, cx));
            out.push(self.site_modes(cx));
            out.push(self.site_collections(cx));
            out.push(self.site_problems(cx));
            return out;
        }
        let frame = matches!(ids[..], [id] if self.site_frames().contains(&id));
        if frame {
            if !self.is_entry_page(ids[0]) {
                out.push(self.site_page_section(ids[0], &plans, window, cx));
            }
            out.extend(self.entry_page_section(ids[0], window, cx));
            out.push(self.block_section(ids[0], cx));
            return out;
        }
        out.push(self.site_layer(&ids, window, cx));
        if let [id] = ids[..] {
            out.extend(self.entry_section(id, window, cx));
            out.extend(self.form_section(id, window, cx));
        }
        out.push(self.site_effects(&ids, cx));
        out
    }

    /// A field for words. What is typed counts when it is left or with Enter.
    pub(super) fn site_box(
        &mut self,
        text: SiteText,
        shown: &str,
        empty: &'static str,
        before: Option<&'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let field = self.field(Key::Site(text), shown, window, cx);
        field.update(cx, |f, _| f.set_placeholder(empty));
        let t = Theme::get(cx);
        let kind = format!("{text:?}").split('(').next().unwrap_or_default().to_string();
        ui::field_box(SharedString::from(format!("site-{text:?}")), cx)
            .debug_selector(move || format!("site-{kind}"))
            .tip(text.name())
            .gap(px(2.))
            .children(before.map(|b| div().flex_none().text_color(t.faint).child(b)))
            .child(div().flex_1().min_w_0().child(field))
            .into_any_element()
    }

    pub(super) fn site_choose(&self, pick: SitePick, value: impl Into<SharedString>, tip: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let kind = format!("{pick:?}").split('(').next().unwrap_or_default().to_string();
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .debug_selector(move || format!("site-pick-{kind}"))
            .child(self.choose(Choice::Site(pick), value, tip, cx))
            .into_any_element()
    }

    fn site_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let s = self.ed.site().clone();
        let icon = s.icon.map_or("The first letter".into(), |id| self.name_of_layer(id));
        let narrow = if s.narrow == 0 { NARROW } else { s.narrow };
        let tablet = if s.tablet == 0 { TABLET } else { s.tablet };
        let rows = vec![
            line("Name", self.site_box(SiteText::Name, &s.name, "Name of the site", None, window, cx), cx),
            line("Address", self.site_box(SiteText::Address, &s.address, "https://example.com", None, window, cx), cx),
            line("Language", self.site_box(SiteText::Language, &s.language, "en", None, window, cx), cx),
            line("Icon", self.site_choose(SitePick::Icon, icon, "The small picture in the tab of the browser", cx), cx),
            line("Stack below", self.site_box(SiteText::Narrow, &narrow.to_string(), "640", None, window, cx), cx),
            line("Tablet below", self.site_box(SiteText::Tablet, &tablet.to_string(), "900", None, window, cx), cx),
            self.site_actions(cx),
        ];
        section("Site", None, rows, cx)
    }

    fn site_actions(&self, cx: &mut Context<Self>) -> AnyElement {
        let check = ui::button("site-check", "Check before export", false, cx).debug_selector(|| "site-check".into());
        let publish = ui::button("site-publish", "Publish to GitHub Pages", false, cx).debug_selector(|| "site-publish".into());
        let widths = ui::button("site-widths", "Preview widths", false, cx).debug_selector(|| "site-widths".into());
        div()
            .flex()
            .flex_wrap()
            .gap(px(TILES))
            .child(widths.on_click(cx.listener(|this, _, _, cx| this.preview_widths(cx))))
            .child(check.on_click(cx.listener(|this, _, _, cx| this.check_site(cx))))
            .child(publish.on_click(cx.listener(|this, _, window, cx| {
                this.settle(cx);
                this.pick(Ask::PublishFolder, window, cx);
            })))
            .into_any_element()
    }

    fn check_site(&mut self, cx: &mut Context<Self>) {
        self.settle(cx);
        match vouy_design_core::site::report(&self.ed.doc) {
            Ok(r) => self.dialog = Some(Dialog::SiteReport(r.lines())),
            Err(e) => self.say(e.to_string(), true, cx),
        }
        cx.notify();
    }

    fn site_modes(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let buttons = Mode::ALL.map(|(mode, id, name)| {
            ui::button(id, name, false, cx).debug_selector(move || format!("mode-{id}")).on_click(cx.listener(move |this, _, _, cx| {
                this.settle(cx);
                let done = this.ed.add_site_mode(mode, "");
                if this.check(done, cx).is_some() {
                    let area = this.ed.selection_bounds();
                    this.fly_to(area, cx);
                }
            }))
        });
        let row = div().flex().flex_wrap().gap(px(TILES)).children(buttons).into_any_element();
        section("Start a new page", None, vec![row], cx)
    }

    fn site_pages(&mut self, plans: &[PagePlan], cx: &mut Context<Self>) -> AnyElement {
        let mut rows: Vec<AnyElement> = plans.iter().enumerate().map(|(i, p)| self.page_row(i, p, cx)).collect();
        let rest: Vec<NodeId> = self.site_frames().into_iter().filter(|id| plan_with(plans, *id).is_none() && !self.is_entry_page(*id)).collect();
        if !rest.is_empty() && !plans.is_empty() {
            rows.push(note("Not on the site", cx));
        }
        rows.extend(rest.into_iter().enumerate().map(|(i, id)| self.other_row(i, id, cx)));
        if rows.is_empty() {
            rows.push(note("Every frame becomes a page. Draw one, or start with a page that has a few sections.", cx));
            let start = ui::button("site-start", "Start a page", false, cx).debug_selector(|| "site-start".into());
            rows.push(div().flex().child(start.on_click(cx.listener(|this, _, _, cx| this.start_page(cx)))).into_any_element());
        }
        let add = ui::tool("site-new", "plus", false, true, cx)
            .debug_selector(|| "site-new".into())
            .tip("Add a page with a few sections")
            .on_click(cx.listener(|this, _, _, cx| this.start_page(cx)));
        section("Pages", Some(add.into_any_element()), rows, cx)
    }

    fn page_row(&self, i: usize, p: &PagePlan, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let (frame, name) = (p.frame, self.name_of_layer(p.frame));
        let versions = [(p.page.tablet, "tablet"), (p.page.phone, "phone")].into_iter().filter(|(id, _)| id.is_some());
        ui::list_row(("site-page", i), false, cx)
            .debug_selector(move || format!("site-page-{i}"))
            .aria_label(name.clone())
            .child(ui::icon("page", 13., t.muted))
            .child(div().flex_1().min_w_0().truncate().child(name))
            .children(versions.map(|(_, icon)| ui::icon(icon, 12., t.faint)))
            .child(div().flex_none().max_w(px(90.)).truncate().text_size(px(12.5)).text_color(t.faint).child(format!("/{}", p.page.slug)))
            .on_click(cx.listener(move |this, _, _, cx| this.show_layer(frame, cx)))
            .into_any_element()
    }

    fn other_row(&self, i: usize, frame: NodeId, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let name = self.name_of_layer(frame);
        div()
            .flex()
            .items_center()
            .child(
                ui::list_row(("site-frame", i), false, cx)
                    .flex_1()
                    .min_w_0()
                    .aria_label(name.clone())
                    .child(ui::icon("frame", 13., t.faint))
                    .child(div().flex_1().min_w_0().truncate().text_color(t.muted).child(name))
                    .on_click(cx.listener(move |this, _, _, cx| this.show_layer(frame, cx))),
            )
            .child(
                ui::tool(("site-add", i), "plus", false, true, cx)
                    .debug_selector(move || format!("site-add-{i}"))
                    .tip("Make it a page")
                    .on_click(cx.listener(move |this, _, _, cx| this.add_site_page(frame, cx))),
            )
            .into_any_element()
    }

    /// Selects a layer and moves the view to it, on whichever page it is.
    pub fn show_layer(&mut self, id: NodeId, cx: &mut Context<Self>) {
        self.settle(cx);
        if let Some(page) = self.ed.doc.page_of(id) {
            self.go_to_layer(page, id, cx);
        }
    }

    pub fn add_site_page(&mut self, frame: NodeId, cx: &mut Context<Self>) {
        self.settle(cx);
        let slug = self.free_address(frame);
        let done = self.ed.set_site_page(frame, Some(SitePage { slug, ..Default::default() }));
        self.check(done, cx);
    }

    fn free_address(&self, frame: NodeId) -> String {
        let plans = pages(&self.ed.doc);
        if plans.is_empty() { String::new() } else { free_slug(&self.name_of_layer(frame), |s| plans.iter().any(|p| p.page.slug == s)) }
    }

    /// Draws a page with a few sections to change.
    fn start_page(&mut self, cx: &mut Context<Self>) {
        self.settle(cx);
        let name = if pages(&self.ed.doc).is_empty() { "Home" } else { "Page" };
        let done = self.ed.add_site_start(name);
        if self.check(done, cx).is_some() {
            let area = self.ed.selection_bounds();
            self.fly_to(area, cx);
        }
    }

    fn draw_sections(&mut self, cx: &mut Context<Self>) {
        if self.site.pictures.is_some() {
            return;
        }
        self.site.pictures = Some(Default::default());
        cx.spawn(async move |this, cx| {
            let drawn = cx.background_executor().spawn(async { thumbs::with_room(section_pictures).unwrap_or_default() }).await;
            let _ = this.update(cx, |this, cx| {
                this.site.pictures = Some(drawn.into_iter().filter_map(|(id, image)| Some((id, thumbs::upload(image)?))).collect());
                cx.notify();
            });
        })
        .detach();
    }

    fn block_section(&mut self, frame: NodeId, cx: &mut Context<Self>) -> AnyElement {
        self.draw_sections(cx);
        let t = Theme::get(cx);
        let wide = ((self.panel_width(false) - 24. - TILES) / 2.).floor();
        let tiles = Block::ALL.map(|(block, id, name)| {
            let image = self.site.pictures.as_ref().and_then(|p| p.get(id).cloned());
            ui::stop(div().id(id))
                .role(Role::Button)
                .debug_selector(move || format!("block-{id}"))
                .aria_label(format!("Add {name}"))
                .w(px(wide))
                .flex()
                .flex_none()
                .flex_col()
                .cursor_pointer()
                .group("section")
                .child(block_picture(image, (wide * 0.55).round(), &t).group_hover("section", |s| s.border_color(t.faint)))
                .child(div().px(px(3.)).pt(px(3.)).pb(px(4.)).truncate().text_color(t.soft).child(name))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settle(cx);
                    let done = this.ed.add_site_block(frame, block, None);
                    if this.check(done, cx).is_some() {
                        // The page stays selected, so that the next section can follow.
                        let area = this.ed.selection_bounds();
                        this.ed.select([frame]);
                        this.bring_into_view(area, cx);
                    }
                }))
        });
        section("Add a section", None, vec![div().flex().flex_wrap().gap(px(TILES)).children(tiles).into_any_element()], cx)
    }

    fn site_problems(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let state = self.ed.state();
        let old = self.site.problems.take().filter(|(at, _)| *at == state);
        let (_, list) = self.site.problems.insert(old.unwrap_or_else(|| (state, problems(&self.ed.doc))));
        let list = list.clone();
        let t = Theme::get(cx);
        let count = list.len();
        let mut rows: Vec<AnyElement> = Vec::new();
        for (i, p) in list.into_iter().take(LISTED).enumerate() {
            let row = ui::list_row(("site-problem", i), false, cx)
                .h_auto()
                .items_start()
                .py(px(5.))
                .debug_selector(move || format!("site-problem-{i}"))
                .aria_label(p.text.clone())
                .child(div().mt(px(2.)).flex_none().child(ui::icon("alert", 13., t.muted)))
                .child(div().flex_1().min_w_0().text_size(px(12.5)).text_color(t.soft).child(p.text));
            rows.push(match p.layer {
                Some(id) => row.on_click(cx.listener(move |this, _, _, cx| this.show_layer(id, cx))).into_any_element(),
                None => row.into_any_element(),
            });
        }
        if count > LISTED {
            rows.push(note(format!("And {} more", count - LISTED), cx));
        }
        if rows.is_empty() {
            rows.push(note("Nothing is missing.", cx));
        }
        section("To check", None, rows, cx)
    }

    fn site_page_section(&mut self, frame: NodeId, plans: &[PagePlan], window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some((plan, version)) = plan_with(plans, frame) else {
            let add = ui::tool("page-add", "plus", false, true, cx)
                .debug_selector(|| "page-add".into())
                .tip("Make it a page of the site")
                .on_click(cx.listener(move |this, _, _, cx| this.add_site_page(frame, cx)));
            return section("Page", Some(add.into_any_element()), vec![note("This frame is not on the site.", cx)], cx);
        };
        if let Some(device) = version {
            let main = plan.frame;
            let rows = vec![
                note(format!("This is how {} looks on a {device}.", self.name_of_layer(main)), cx),
                ui::button("page-main", "Go to the page", false, cx).on_click(cx.listener(move |this, _, _, cx| this.show_layer(main, cx))).into_any_element(),
            ];
            return section("Page", None, rows, cx);
        }
        let p = plan.page.clone();
        let name = |this: &Self, id: Option<NodeId>| id.map_or("None".into(), |id| this.name_of_layer(id));
        let (phone, tablet, share) = (name(self, p.phone), name(self, p.tablet), name(self, p.share));
        let rows = vec![
            line("Address", self.site_box(SiteText::Slug(frame), &p.slug, "start page", Some("/"), window, cx), cx),
            line("Title", self.site_box(SiteText::Title(frame), &p.title, "Name of the frame", None, window, cx), cx),
            line("Description", self.site_box(SiteText::Description(frame), &p.description, "For search engines", None, window, cx), cx),
            line("Phone", self.site_choose(SitePick::Phone(frame), phone, "The frame that shows this page on a phone. Without one the page adapts.", cx), cx),
            line(
                "Tablet",
                self.site_choose(SitePick::Tablet(frame), tablet, "The frame that shows this page on a tablet. Without one the page adapts.", cx),
                cx,
            ),
            line("Link picture", self.site_choose(SitePick::Share(frame), share, "The frame that is shown when someone shares the page", cx), cx),
            line("Translate to", self.site_box(SiteText::Translate(frame), "", "fr", None, window, cx), cx),
            ui::switch("Hide from search engines", p.noindex, cx, {
                let hidden = p.noindex;
                move |this, cx| this.change_page(frame, cx, |p| p.noindex = !hidden)
            }),
        ];
        let remove = ui::tool("page-remove", "minus", false, true, cx).debug_selector(|| "page-remove".into()).tip("Take it off the site").on_click(
            cx.listener(move |this, _, _, cx| {
                this.settle(cx);
                let done = this.ed.set_site_page(frame, None);
                this.check(done, cx);
            }),
        );
        section("Page", Some(remove.into_any_element()), rows, cx)
    }

    fn site_layer(&mut self, ids: &[NodeId], window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let mut rows = Vec::new();
        if let [id] = *ids {
            let link = link_of(&self.ed.doc, id);
            let shown = match &link {
                Some(SiteLink::Page(to)) => self.name_of_layer(*to),
                _ => self.link_kind(id).to_string(),
            };
            rows.push(line("Link", self.site_choose(SitePick::Link(id), shown, "Where a click leads", cx), cx));
            match link {
                Some(SiteLink::Layer(to)) => {
                    let name = self.name_of_layer(to);
                    rows.push(line("", self.site_choose(SitePick::Part(id), name, "The part of the page it scrolls to", cx), cx));
                }
                Some(SiteLink::Web(url)) => rows.push(line("", self.site_box(SiteText::Url(id), &url, "https://example.com", None, window, cx), cx)),
                Some(SiteLink::Contact(to)) => {
                    let shown = to.trim_start_matches("mailto:").trim_start_matches("tel:").to_string();
                    rows.push(line("", self.site_box(SiteText::Url(id), &shown, "Mail address or phone number", None, window, cx), cx));
                }
                _ => {}
            }
        }
        let tag = name_in(&TAGS, self.site_common(|p| p.tag));
        rows.push(line("Element", self.site_choose(SitePick::Tag, tag, "What it is for screen readers and search engines", cx), cx));
        if let [id] = *ids
            && self.ed.doc.get(id).is_some_and(has_picture)
        {
            let alt = props_of(&self.ed.doc, id).alt.clone();
            let decor = alt.as_deref() == Some("");
            if !decor {
                rows.push(line("Picture", self.site_box(SiteText::Alt(id), alt.as_deref().unwrap_or_default(), "What it shows", None, window, cx), cx));
            }
            rows.push(ui::switch("Only decoration", decor, cx, move |this, cx| {
                let alt = Some((!decor).then(String::new));
                this.change_site(SiteChange { alt, ..Default::default() }, cx);
            }));
        }
        if let [id] = *ids {
            let props = props_of(&self.ed.doc, id).into_owned();
            let node = self.ed.doc.get(id);
            let holds = node.is_some_and(|n| !n.children.is_empty() && n.kind.frame_props().is_some_and(|f| f.auto_layout.is_some()));
            let picture = node.is_some_and(has_picture);
            rows.push(line("Tags", self.site_box(SiteText::Tags(id), &props.tags, "For filters", None, window, cx), cx));
            if holds {
                let (search, filters) = (props.search, props.filters);
                rows.push(ui::switch("Search box", search, cx, move |this, cx| {
                    this.change_site(SiteChange { search: Some(!search), ..Default::default() }, cx);
                }));
                rows.push(ui::switch("Filter buttons", filters, cx, move |this, cx| {
                    this.change_site(SiteChange { filters: Some(!filters), ..Default::default() }, cx);
                }));
                let shown = if props.per_page == 0 { String::new() } else { props.per_page.to_string() };
                rows.push(line("Per page", self.site_box(SiteText::PerPage(id), &shown, "All", None, window, cx), cx));
            }
            if picture {
                let zoom = props.zoom;
                rows.push(ui::switch("Opens larger on click", zoom, cx, move |this, cx| {
                    this.change_site(SiteChange { zoom: Some(!zoom), ..Default::default() }, cx);
                }));
            }
        }
        let narrow = name_in(&NARROWS, self.site_common(|p| p.narrow));
        rows.push(line("On phones", self.site_choose(SitePick::Narrow, narrow, "What it does on a narrow screen", cx), cx));
        section("On the site", None, rows, cx)
    }

    fn site_effects(&mut self, ids: &[NodeId], cx: &mut Context<Self>) -> AnyElement {
        let reveal = name_in(&REVEALS, self.site_common(|p| p.reveal));
        let hover = name_in(&HOVERS, self.site_common(|p| p.hover));
        let drift = name_in(&DRIFTS, self.site_common(|p| p.parallax));
        let press = self.site_common(|p| p.press).one() == Some(true);
        let mut rows = vec![
            line("Appear", self.site_choose(SitePick::Reveal, reveal, "How it comes in when it is scrolled to", cx), cx),
            line("Pointer", self.site_choose(SitePick::Hover, hover, "What it does under the pointer", cx), cx),
            line("Parallax", self.site_choose(SitePick::Drift, drift, "How far it moves against the scrolling", cx), cx),
        ];
        let row = |id: &NodeId| {
            let n = self.ed.doc.get(*id);
            n.and_then(|n| n.kind.frame_props()).and_then(|f| f.auto_layout.as_ref()).is_some_and(|l| l.direction == LayoutDirection::Horizontal)
        };
        if ids.iter().all(row) {
            let band = name_in(&BANDS, self.site_common(|p| p.marquee));
            rows.push(line("Moving band", self.site_choose(SitePick::Band, band, "The row runs by without an end", cx), cx));
        }
        rows.push(ui::switch("Gives way when pressed", press, cx, move |this, cx| {
            this.change_site(SiteChange { press: Some(!press), ..Default::default() }, cx);
        }));
        section("Effects", None, rows, cx)
    }

    /// Takes what was typed into one of the text fields.
    pub fn site_typed(&mut self, text: SiteText, typed: &str, cx: &mut Context<Self>) {
        self.edited = None;
        let mut site = self.ed.site().clone();
        let done = match text {
            SiteText::Name => {
                site.name = typed.into();
                self.ed.set_site(site)
            }
            SiteText::Address => {
                site.address = typed.into();
                self.ed.set_site(site)
            }
            SiteText::Language => {
                site.language = typed.into();
                self.ed.set_site(site)
            }
            SiteText::Narrow => {
                // A number that cannot be is refused with the range that can.
                let width = typed.trim_end_matches("px").trim().parse::<u16>().ok().filter(|w| *w > 0);
                site.narrow = if typed.is_empty() || width == Some(NARROW) { 0 } else { width.unwrap_or(1) };
                self.ed.set_site(site)
            }
            SiteText::Tablet => {
                let width = typed.trim_end_matches("px").trim().parse::<u16>().ok().filter(|w| *w > 0);
                site.tablet = if typed.is_empty() || width == Some(TABLET) { 0 } else { width.unwrap_or(1) };
                self.ed.set_site(site)
            }
            SiteText::Translate(id) => {
                if typed.trim().is_empty() {
                    return;
                }
                let done = self.ed.add_site_translation(id, typed).map(|_| ());
                if self.check(done, cx).is_some() {
                    let area = self.ed.selection_bounds();
                    self.fly_to(area, cx);
                }
                return;
            }
            SiteText::Tags(id) => {
                if props_of(&self.ed.doc, id).tags == typed {
                    return;
                }
                self.ed.change_site(&[id], &SiteChange { tags: Some(typed.into()), ..Default::default() })
            }
            SiteText::PerPage(id) => {
                let count = typed.trim().parse::<u16>().unwrap_or(0);
                if props_of(&self.ed.doc, id).per_page == count {
                    return;
                }
                self.ed.change_site(&[id], &SiteChange { per_page: Some(count), ..Default::default() })
            }
            SiteText::Slug(id) => return self.page_typed(id, typed, |p| &mut p.slug, cx),
            SiteText::Title(id) => return self.page_typed(id, typed, |p| &mut p.title, cx),
            SiteText::Description(id) => return self.page_typed(id, typed, |p| &mut p.description, cx),
            SiteText::Alt(id) => {
                let alt = (!typed.is_empty()).then(|| typed.to_string());
                if props_of(&self.ed.doc, id).alt == alt {
                    return;
                }
                self.ed.change_site(&[id], &SiteChange { alt: Some(alt), ..Default::default() })
            }
            SiteText::Url(id) => {
                let link = typed_link(link_of(&self.ed.doc, id), typed);
                if link.is_none() || link == link_of(&self.ed.doc, id) {
                    return;
                }
                self.ed.set_site_link(id, link)
            }
            text => return self.entry_typed(text, typed, cx),
        };
        self.check(done, cx);
    }

    fn page_typed(&mut self, frame: NodeId, typed: &str, field: impl Fn(&mut SitePage) -> &mut String, cx: &mut Context<Self>) {
        let same = pages(&self.ed.doc).into_iter().find(|p| p.frame == frame).is_none_or(|mut p| field(&mut p.page) == typed);
        if !same {
            self.change_page(frame, cx, |p| *field(p) = typed.into());
        }
    }
}

/// What was typed as the kind of link that is there. Mail addresses and numbers need no beginning.
fn typed_link(now: Option<SiteLink>, typed: &str) -> Option<SiteLink> {
    if typed.is_empty() {
        return None;
    }
    Some(match now? {
        SiteLink::Contact(_) if typed.contains(':') => SiteLink::Contact(typed.into()),
        SiteLink::Contact(_) if typed.contains('@') => SiteLink::Contact(format!("mailto:{typed}")),
        SiteLink::Contact(_) => SiteLink::Contact(format!("tel:{typed}")),
        _ if typed.contains("://") => SiteLink::Web(typed.into()),
        _ => SiteLink::Web(format!("https://{typed}")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ready_section_has_a_picture() {
        let all = section_pictures();
        assert_eq!(all.len(), Block::ALL.len());
        for (id, picture) in all {
            let first = picture.get_pixel(0, 0);
            assert!(picture.pixels().any(|p| p != first), "{id} is empty");
        }
    }
}
