//! The parts of the Website panel for collections of entries and for forms.

use std::path::{Path, PathBuf};

use gpui::{AnyElement, Context, Window, div, prelude::*, px};
use vouy_design_core::doc::*;
use vouy_design_core::ops::prototype::screen_of;
use vouy_design_core::site::collections::{BODY, PAGE, collection, collection_for, read_entries};
use vouy_design_core::site::{forms, props_of};
use vouy_design_core::tools;

use super::menus::{Row, item};
use super::panel::line;
use super::{SitePick, SiteText};
use crate::overlays::dialogs::Ask;
use crate::panels::right::prototype::note;
use crate::theme::Theme;
use crate::ui::{self, Tips, section};
use crate::workspace::Workspace;

const KINDS: [(SiteFieldKind, &str); 5] = [
    (SiteFieldKind::Text, "Text"),
    (SiteFieldKind::Email, "Mail address"),
    (SiteFieldKind::Long, "Long text"),
    (SiteFieldKind::Choice, "Choice"),
    (SiteFieldKind::Checkbox, "Checkbox"),
];

fn kind_name(kind: SiteFieldKind) -> &'static str {
    KINDS.iter().find(|k| k.0 == kind).map_or("", |k| k.1)
}

fn has_layout(n: &Node) -> bool {
    n.kind.frame_props().is_some_and(|f| f.auto_layout.is_some()) && !matches!(n.kind, NodeKind::Instance { .. })
}

fn holds_picture(n: &Node) -> bool {
    n.children.is_empty() && matches!(n.kind, NodeKind::Rectangle | NodeKind::Ellipse(_) | NodeKind::Frame(_))
}

impl Workspace {
    /// The collections of the site, when nothing is selected.
    pub(super) fn site_collections(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let mut rows: Vec<AnyElement> = Vec::new();
        for (i, c) in self.ed.site().collections.iter().enumerate() {
            let (name, again) = (c.name.clone(), c.name.clone());
            let count = if c.entries.len() == 1 { "1 entry".to_string() } else { format!("{} entries", c.entries.len()) };
            rows.push(
                div()
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .debug_selector(move || format!("site-collection-{i}"))
                    .child(div().flex_1().min_w_0().truncate().child(c.name.clone()))
                    .child(div().flex_none().text_size(px(12.5)).text_color(t.faint).child(count))
                    .child(
                        ui::tool(("site-again", i), "retry", false, true, cx)
                            .debug_selector(move || format!("site-again-{i}"))
                            .tip("Read the entries again")
                            .on_click(cx.listener(move |this, _, _, cx| this.read_entries_again(&again, cx))),
                    )
                    .child(
                        ui::tool(("site-forget", i), "minus", false, true, cx)
                            .debug_selector(move || format!("site-forget-{i}"))
                            .tip("Remove these entries from the site")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.settle(cx);
                                let done = this.ed.remove_collection(&name);
                                this.check(done, cx);
                            })),
                    )
                    .into_any_element(),
            );
        }
        if rows.is_empty() {
            rows.push(note("Entries such as posts or products fill cards and pages. They come from a CSV file or a folder with Markdown files.", cx));
        }
        let add = |id: &'static str, label: &'static str, ask: Ask, cx: &mut Context<Self>| {
            ui::button(id, label, false, cx).debug_selector(move || id.into()).on_click(cx.listener(move |this, _, window, cx| {
                this.settle(cx);
                this.pick(ask, window, cx);
            }))
        };
        let table = add("site-csv", "CSV file", Ask::Entries, cx);
        let folder = add("site-markdown", "Markdown folder", Ask::EntriesFolder, cx);
        rows.push(div().pt(px(4.)).flex().gap(px(6.)).child(table).child(folder).into_any_element());
        section("Collections", None, rows, cx)
    }

    /// Reads a file or folder that was chosen. The collection gets its name.
    pub fn add_entries(&mut self, path: &Path, cx: &mut Context<Self>) {
        let name = path.file_stem().map(|n| n.to_string_lossy().trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| "Entries".into());
        let taken = |s: &str| collection(&self.ed.doc, s).is_some_and(|c| Path::new(&c.source) != path);
        let name = std::iter::once(name.clone()).chain((2..).map(|i| format!("{name} {i}"))).find(|n| !taken(n)).unwrap_or(name);
        self.load_entries(&name, path.into(), cx);
    }

    fn read_entries_again(&mut self, name: &str, cx: &mut Context<Self>) {
        self.settle(cx);
        let source = collection(&self.ed.doc, name).map(|c| PathBuf::from(&c.source)).unwrap_or_default();
        if source.exists() && source.is_absolute() {
            self.load_entries(name, source, cx);
        } else {
            self.say("The file or folder of these entries is not on this computer. Add them again.", true, cx);
        }
    }

    fn load_entries(&mut self, name: &str, path: PathBuf, cx: &mut Context<Self>) {
        let is_folder = path.is_dir();
        let root = if is_folder { path.clone() } else { path.parent().map(PathBuf::from).unwrap_or_default() };
        let space = tools::Workspace::new(vec![root]).map_err(|e| e.to_string());
        let read = space.and_then(|s| read_entries(&s, &path.to_string_lossy()).map_err(|e| e.to_string()));
        match read {
            Ok((place, found)) => {
                let (count, notes) = (found.entries.len(), found.notes.clone());
                let done = self.ed.set_collection(name, &place, found);
                if self.check(done, cx).is_some() {
                    match notes.first() {
                        Some(n) => self.say(n.clone(), true, cx),
                        None => self.say(format!("{name} has {count} {}.", if count == 1 { "entry" } else { "entries" }), false, cx),
                    }
                }
            }
            Err(e) => self.say(e, true, cx),
        }
        cx.notify();
    }

    /// Whether every entry of a collection has a page from this frame.
    pub(super) fn is_entry_page(&self, frame: NodeId) -> bool {
        self.ed.site().collections.iter().any(|c| c.template == Some(frame))
    }

    pub(super) fn entry_page_section(&mut self, frame: NodeId, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.ed.site().collections.is_empty() {
            return None;
        }
        let now = self.ed.site().collections.iter().find(|c| c.template == Some(frame)).map(|c| (c.name.clone(), c.slug.clone()));
        let shown = now.as_ref().map_or("None".into(), |c| c.0.clone());
        let mut rows =
            vec![line("Page for", self.site_choose(SitePick::EntryPage(frame), shown, "Every entry of the collection gets a page like this one", cx), cx)];
        if let Some((_, slug)) = now {
            rows.push(line("Address", self.site_box(SiteText::EntrySlug(frame), &slug, "blog", Some("/"), window, cx), cx));
        }
        Some(section("Entries", None, rows, cx))
    }

    /// What a layer shows of an entry.
    pub(super) fn entry_section(&mut self, id: NodeId, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.ed.site().collections.is_empty() {
            return None;
        }
        let n = self.ed.doc.get(id)?;
        let (is_text, is_picture, is_list) = (matches!(n.kind, NodeKind::Text(_)), holds_picture(n), has_layout(n));
        let props = props_of(&self.ed.doc, id).into_owned();
        let inside = collection_for(&self.ed.doc, id).is_some();
        let none = |s: &str| if s.is_empty() { "None".to_string() } else { s.to_string() };
        let mut rows = Vec::new();
        if is_list && (!inside || props.list.is_some()) || props.list.is_some() {
            let list = props.list.clone().unwrap_or_default();
            rows.push(line("List of", self.site_choose(SitePick::Entries(id), none(&list.collection), "Repeats the first card for each entry", cx), cx));
            if props.list.is_some() {
                let sort = if list.sort.is_empty() { "As in the source".into() } else { list.sort.clone() };
                rows.push(line("Sort by", self.site_choose(SitePick::Sort(id), sort, "The field that decides the order", cx), cx));
                let limit = if list.limit == 0 { String::new() } else { list.limit.to_string() };
                rows.push(line("At most", self.site_box(SiteText::Limit(id), &limit, "All entries", None, window, cx), cx));
                let down = list.descending;
                rows.push(ui::switch("Last one first", down, cx, move |this, cx| this.change_list(id, cx, |l| l.descending = !down)));
            }
        }
        if inside {
            if is_text {
                rows.push(line("Words", self.site_choose(SitePick::BindText(id), none(&props.bind.text), "The field whose words this layer shows", cx), cx));
            }
            if is_picture {
                rows.push(line(
                    "Picture",
                    self.site_choose(SitePick::BindPicture(id), none(&props.bind.picture), "The field with the picture for this layer", cx),
                    cx,
                ));
            }
            let link = if props.bind.link == PAGE { "Page of the entry".into() } else { none(&props.bind.link) };
            rows.push(line("Link to", self.site_choose(SitePick::BindLink(id), link, "The field with the address that a click opens", cx), cx));
        }
        (!rows.is_empty()).then(|| section("Entries", None, rows, cx))
    }

    pub(super) fn form_section(&mut self, id: NodeId, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let doc = &self.ed.doc;
        let n = doc.get(id)?;
        let is_frame = n.kind.frame_props().is_some();
        let boxed = is_frame || matches!(n.kind, NodeKind::Rectangle);
        let props = props_of(doc, id).into_owned();
        let in_form = forms::form_of(doc, id).is_some();
        if in_form && boxed || props.field.is_some() {
            let kind = props.field.as_ref().map_or("None", |f| kind_name(f.kind));
            let mut rows = vec![line("Field", self.site_choose(SitePick::Field(id), kind, "What people fill in here", cx), cx)];
            if let Some(f) = props.field {
                rows.push(line("Label", self.site_box(SiteText::Label(id), &f.label, "The text next to it", None, window, cx), cx));
                if f.kind != SiteFieldKind::Checkbox {
                    rows.push(line("Example", self.site_box(SiteText::Placeholder(id), &f.placeholder, "Shown while it is empty", None, window, cx), cx));
                }
                if f.kind == SiteFieldKind::Choice {
                    rows.push(line("Options", self.site_box(SiteText::Options(id), &f.options.join(", "), "One, two, three", None, window, cx), cx));
                }
                let on = f.required;
                rows.push(ui::switch("Has to be filled in", on, cx, move |this, cx| this.change_field(id, cx, |f| f.required = !on)));
            }
            return Some(section("Form", None, rows, cx));
        }
        if !is_frame || in_form || screen_of(doc, id) == Some(id) {
            return None;
        }
        let form = props.form;
        let on = form.is_some();
        let mut rows = vec![ui::switch("This frame is a form", on, cx, move |this, cx| {
            this.settle(cx);
            let done = this.ed.set_site_form(id, (!on).then(SiteForm::default));
            this.check(done, cx);
        })];
        if let Some(f) = form {
            rows.push(line("Send to", self.site_box(SiteText::SendTo(id), &f.action, "https:// or mailto:", None, window, cx), cx));
            if !f.action.starts_with("mailto:") {
                let how = if f.get { "In the address" } else { "In the background" };
                rows.push(line("Answers", self.site_choose(SitePick::Method(id), how, "How the answers are sent", cx), cx));
            }
            rows.push(line(
                "New field",
                self.site_choose(SitePick::NewField(id), "Choose a kind", "Draws a field with its label at the end of the form", cx),
                cx,
            ));
        }
        Some(section("Form", None, rows, cx))
    }

    fn change_list(&mut self, id: NodeId, cx: &mut Context<Self>, f: impl FnOnce(&mut SiteList)) {
        self.settle(cx);
        let mut list = props_of(&self.ed.doc, id).list.clone().unwrap_or_default();
        f(&mut list);
        let done = self.ed.set_site_list(id, Some(list));
        self.check(done, cx);
    }

    fn change_field(&mut self, id: NodeId, cx: &mut Context<Self>, f: impl FnOnce(&mut SiteField)) {
        self.settle(cx);
        let mut field = props_of(&self.ed.doc, id).field.clone().unwrap_or_else(|| self.ed.guess_site_field(id));
        f(&mut field);
        let done = self.ed.set_site_field(id, Some(field));
        self.check(done, cx);
    }

    pub(super) fn entry_typed(&mut self, text: SiteText, typed: &str, cx: &mut Context<Self>) {
        let typed = typed.trim();
        let props = match text {
            SiteText::Limit(id) | SiteText::SendTo(id) | SiteText::Label(id) | SiteText::Placeholder(id) | SiteText::Options(id) => {
                props_of(&self.ed.doc, id).into_owned()
            }
            _ => SiteProps::default(),
        };
        let field = props.field.unwrap_or_default();
        match text {
            SiteText::EntrySlug(frame) => {
                let now = self.ed.site().collections.iter().find(|c| c.template == Some(frame)).map(|c| (c.name.clone(), c.slug.clone()));
                if let Some((name, _)) = now.filter(|c| c.1 != typed) {
                    let done = self.ed.set_entry_pages(&name, Some(frame), typed);
                    self.check(done, cx);
                }
            }
            SiteText::Limit(id) => match typed.parse::<u16>() {
                _ if typed.is_empty() => self.change_list(id, cx, |l| l.limit = 0),
                Ok(limit) => self.change_list(id, cx, |l| l.limit = limit),
                Err(_) => self.say("Write how many entries the list shows, such as 6.", true, cx),
            },
            SiteText::SendTo(id) => {
                let form = props.form.unwrap_or_default();
                let to = if typed.contains('@') && !typed.contains(':') { format!("mailto:{typed}") } else { typed.to_string() };
                if form.action != to {
                    let done = self.ed.set_site_form(id, Some(SiteForm { action: to, ..form }));
                    self.check(done, cx);
                }
            }
            SiteText::Label(id) if field.label != typed => self.change_field(id, cx, |f| f.label = typed.into()),
            SiteText::Placeholder(id) if field.placeholder != typed => self.change_field(id, cx, |f| f.placeholder = typed.into()),
            SiteText::Options(id) if field.options.join(", ") != typed => {
                self.change_field(id, cx, |f| f.options = typed.split(',').map(|o| o.trim().to_string()).filter(|o| !o.is_empty()).collect());
            }
            _ => {}
        }
    }

    pub(super) fn entry_rows(&self, pick: SitePick) -> Vec<Row> {
        let doc = &self.ed.doc;
        let names: Vec<String> = doc.site.collections.iter().map(|c| c.name.clone()).collect();
        let bind = |id: NodeId, which: usize| {
            let b = props_of(doc, id).bind.clone();
            let now = [b.text, b.picture, b.link][which].clone();
            let set = move |to: String| {
                move |this: &mut Workspace, cx: &mut Context<Workspace>| {
                    let mut all = [None; 3];
                    all[which] = Some(to.as_str());
                    let done = this.ed.bind_site(&[id], all[0], all[1], all[2]);
                    this.check(done, cx);
                }
            };
            let mut rows = vec![item("None", now.is_empty(), set(String::new()))];
            if which == 2 {
                rows.push(item("Page of the entry", now == PAGE, set(PAGE.into())));
            }
            let fields = collection_for(doc, id).map(|c| c.fields.clone()).unwrap_or_default();
            let fields = fields.into_iter().filter(|f| which == 0 || !f.eq_ignore_ascii_case(BODY));
            rows.extend(fields.map(|f| item(f.clone(), now == f, set(f))));
            rows
        };
        match pick {
            SitePick::EntryPage(frame) => {
                let now = doc.site.collections.iter().find(|c| c.template == Some(frame)).map(|c| c.name.clone());
                let old = now.clone();
                let mut rows = vec![item("None", now.is_none(), move |this, cx| {
                    let Some(c) = old.as_ref().and_then(|n| collection(&this.ed.doc, n)) else { return };
                    let (name, slug) = (c.name.clone(), c.slug.clone());
                    let done = this.ed.set_entry_pages(&name, None, &slug);
                    this.check(done, cx);
                })];
                rows.extend(names.into_iter().map(|name| {
                    item(name.clone(), now.as_ref() == Some(&name), move |this, cx| {
                        let slug = collection(&this.ed.doc, &name).map(|c| c.slug.clone()).unwrap_or_default();
                        let done = this.ed.set_entry_pages(&name, Some(frame), &slug);
                        this.check(done, cx);
                    })
                }));
                rows
            }
            SitePick::Entries(id) => {
                let now = props_of(doc, id).list.clone();
                let mut rows = vec![item("None", now.is_none(), move |this, cx| {
                    let done = this.ed.set_site_list(id, None);
                    this.check(done, cx);
                })];
                rows.extend(names.into_iter().map(|name| {
                    item(name.clone(), now.as_ref().is_some_and(|l| l.collection == name), move |this, cx| {
                        let done = this.ed.set_site_list(id, Some(SiteList { collection: name.clone(), ..Default::default() }));
                        this.check(done, cx);
                    })
                }));
                rows
            }
            SitePick::Sort(id) => {
                let list = props_of(doc, id).list.clone().unwrap_or_default();
                let fields = collection(doc, &list.collection).map(|c| c.fields.clone()).unwrap_or_default();
                let mut rows = vec![item("As in the source", list.sort.is_empty(), move |this, cx| this.change_list(id, cx, |l| l.sort.clear()))];
                let fields = fields.into_iter().filter(|f| !f.eq_ignore_ascii_case(BODY));
                rows.extend(fields.map(|f| item(f.clone(), f == list.sort, move |this, cx| this.change_list(id, cx, |l| l.sort = f.clone()))));
                rows
            }
            SitePick::BindText(id) => bind(id, 0),
            SitePick::BindPicture(id) => bind(id, 1),
            SitePick::BindLink(id) => bind(id, 2),
            SitePick::Method(id) => {
                let form = props_of(doc, id).form.clone().unwrap_or_default();
                let row = |label: &str, get: bool| {
                    let action = form.action.clone();
                    item(label, form.get == get, move |this: &mut Workspace, cx: &mut Context<Workspace>| {
                        let done = this.ed.set_site_form(id, Some(SiteForm { action: action.clone(), get }));
                        this.check(done, cx);
                    })
                };
                vec![row("In the background", false), row("In the address", true)]
            }
            SitePick::Field(id) => {
                let now = props_of(doc, id).field.as_ref().map(|f| f.kind);
                let mut rows = vec![item("None", now.is_none(), move |this, cx| {
                    let done = this.ed.set_site_field(id, None);
                    this.check(done, cx);
                })];
                rows.extend(KINDS.into_iter().map(|(kind, name)| item(name, now == Some(kind), move |this, cx| this.change_field(id, cx, |f| f.kind = kind))));
                rows
            }
            SitePick::NewField(id) => {
                let make = move |kind: SiteFieldKind, name: &'static str| {
                    move |this: &mut Workspace, cx: &mut Context<Workspace>| {
                        let options = if kind == SiteFieldKind::Choice { vec!["One".into(), "Two".into()] } else { Vec::new() };
                        let done = this.ed.add_site_field(id, SiteField { kind, label: name.into(), options, ..Default::default() });
                        this.check(done, cx);
                    }
                };
                KINDS.into_iter().map(|(kind, name)| item(name, false, make(kind, name))).collect()
            }
            _ => Vec::new(),
        }
    }
}
