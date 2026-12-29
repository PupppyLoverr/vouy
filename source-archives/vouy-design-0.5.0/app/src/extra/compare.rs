//! What is different between this design and another file or version, and taking in the changes of a file.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{AnyElement, Context, FontWeight, RenderImage, Role, SharedString, Window, div, img, prelude::*, px};
use vouy_design_core::doc::{Document, NodeId, NodeKind};
use vouy_design_core::file;
use vouy_design_core::merge::{self, Change, Conflict, Merged, Side, What};
use vouy_design_core::versions::{Version, Versions};

use crate::commands::Cmd;
use crate::extra::ExtraSheet;
use crate::overlays::dialogs::{Ask, Dialog, ago};
use crate::theme::Theme;
use crate::thumbs;
use crate::ui::{self, Tips};
use crate::workspace::Workspace;

/// Rows that are drawn. The rest is counted.
const SHOWN: usize = 200;
/// Versions that are tried as the earlier one of two files.
const TRIED: usize = 40;
const PICTURE: (u32, u32) = (520, 320);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CompareCmd {
    File,
    Version,
    Last,
    Merge,
}

/// The same frame in the earlier and in the present design.
type Pictures = [Option<Arc<RenderImage>>; 2];

#[derive(Default)]
pub struct Compare {
    /// What the design was compared with.
    with: String,
    /// The document of the window that was compared.
    serial: u64,
    other: Option<Arc<Document>>,
    related: bool,
    pub changes: Vec<Change>,
    pages: BTreeMap<NodeId, String>,
    /// The change with pictures.
    open: Option<usize>,
    pub pictures: Option<Pictures>,
    pub merge: Option<Merge>,
    /// Counts up, so that late answers are left out.
    turn: u64,
}

pub struct Merge {
    base: Option<Arc<Document>>,
    /// What the earlier version is, in words.
    from: String,
    ours: Arc<Document>,
    theirs: Arc<Document>,
    pub conflicts: Vec<Conflict>,
    picks: BTreeSet<String>,
    /// Changes that come in, without those that are in question.
    count: usize,
    /// The state of the design that was merged.
    state: u64,
    busy: bool,
}

/// The version of this design that is closest to the other file, with its name. Both most likely started there.
fn earlier(versions: Option<Versions>, saved: Option<PathBuf>, theirs: &Document) -> Option<(String, Document)> {
    let kept = versions.into_iter().flat_map(|v| v.list().into_iter().take(TRIED).filter_map(move |one| Some((version_name(&one), v.load(&one.id).ok()?))));
    let saved = saved.and_then(|path| file::load(&path).ok()).map(|l| ("this file as it was last saved".to_string(), l.doc));
    let all = saved.into_iter().chain(kept).filter(|(_, d)| merge::related(d, theirs) && merge::can_follow(d, theirs));
    all.min_by_key(|(_, d)| merge::distance(d, theirs))
}

fn version_name(v: &Version) -> String {
    if v.name.is_empty() { format!("the version of {}", ago(v.at)) } else { format!("the version \"{}\"", v.name) }
}

fn together(base: Option<&Document>, ours: &Document, theirs: &Document, picks: &BTreeSet<String>) -> Merged {
    match base {
        Some(base) => merge::merge(base, ours, theirs, picks),
        None => merge::merge_two(ours, theirs, picks),
    }
}

/// The frame on the page that a layer is in, or the layer itself.
fn frame_of(doc: &Document, id: NodeId) -> Option<NodeId> {
    let mut at = doc.get(id)?;
    if matches!(at.kind, NodeKind::Page { .. }) {
        return None;
    }
    while let Some(up) = at.parent.and_then(|p| doc.get(p)).filter(|p| !matches!(p.kind, NodeKind::Page { .. })) {
        at = up;
    }
    Some(at.id)
}

impl Workspace {
    pub fn can_compare(&self, cmd: CompareCmd) -> bool {
        cmd != CompareCmd::Last || (self.extra.compare.other.is_some() && self.extra.compare.serial == self.file.serial)
    }

    pub fn run_compare(&mut self, cmd: CompareCmd, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            CompareCmd::File => self.pick(Ask::Compare, window, cx),
            CompareCmd::Merge => self.pick(Ask::Merge, window, cx),
            CompareCmd::Version => self.show_versions(window, cx),
            CompareCmd::Last => {
                let Some(other) = self.extra.compare.other.clone() else { return };
                let with = self.extra.compare.with.clone();
                self.compare_with(other, with, cx);
            }
        }
    }

    pub fn compare_picked(&mut self, path: PathBuf, merge: bool, cx: &mut Context<Self>) {
        self.settle(cx);
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        self.extra.compare.turn += 1;
        let (turn, serial) = (self.extra.compare.turn, self.file.serial);
        cx.spawn(async move |this, cx| {
            let read =
                cx.background_executor().spawn(async move { thumbs::with_room(move || file::load(&path).map(|l| l.doc).map_err(|e| e.to_string())) }).await;
            let _ = this.update(cx, |this, cx| {
                if this.extra.compare.turn != turn || this.file.serial != serial {
                    return;
                }
                match read.unwrap_or_else(|| Err("Something went wrong.".into())) {
                    Ok(doc) if merge => this.merge_with(Arc::new(doc), name, cx),
                    Ok(doc) => this.compare_with(Arc::new(doc), name, cx),
                    Err(e) => this.say(format!("{name} cannot be read. {e}"), true, cx),
                }
            });
        })
        .detach();
    }

    fn compare_version(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(versions) = self.versions() else { return };
        let version = versions.list().into_iter().find(|v| v.id == id);
        let name = version.as_ref().map(version_name).unwrap_or_default();
        match versions.load(id) {
            Ok(doc) => self.compare_with(Arc::new(doc), name, cx),
            Err(e) => self.say(format!("This version cannot be opened. {e}"), true, cx),
        }
    }

    /// Lists what is different now from `other`, which counts as the earlier one.
    pub fn compare_with(&mut self, other: Arc<Document>, with: String, cx: &mut Context<Self>) {
        self.settle(cx);
        let now = self.ed.doc.clone();
        self.extra.compare.turn += 1;
        let (turn, serial) = (self.extra.compare.turn, self.file.serial);
        cx.spawn(async move |this, cx| {
            let old = other.clone();
            let found = cx.background_executor().spawn(async move { thumbs::with_room(move || merge::compare(&old, &now)) }).await;
            let _ = this.update(cx, |this, cx| {
                if this.extra.compare.turn != turn || this.file.serial != serial {
                    return;
                }
                let Some(diff) = found else { return this.say("The designs could not be compared.", true, cx) };
                this.drop_pictures(cx);
                this.extra.compare =
                    Compare { with, serial, other: Some(other), related: diff.related, changes: diff.changes, pages: diff.pages, turn, ..Default::default() };
                this.dialog = Some(Dialog::Extra(ExtraSheet::Compare));
                cx.notify();
            });
        })
        .detach();
    }

    fn drop_pictures(&mut self, cx: &mut Context<Self>) {
        for image in self.extra.compare.pictures.take().into_iter().flatten().flatten() {
            cx.drop_image(image, None);
        }
    }

    /// Draws the frame around a changed layer as it was and as it is. A second click folds them away.
    pub fn show_change(&mut self, i: usize, cx: &mut Context<Self>) {
        self.drop_pictures(cx);
        let compare = &mut self.extra.compare;
        let same = compare.open == Some(i);
        compare.open = if same { None } else { Some(i) };
        cx.notify();
        let (Some(id), Some(old), false) = (compare.changes.get(i).and_then(|c| c.layer), compare.other.clone(), same) else { return };
        let (turn, new) = (compare.turn, self.ed.doc.clone());
        cx.spawn(async move |this, cx| {
            let draw = move || {
                let frame = frame_of(&new, id).or_else(|| frame_of(&old, id));
                let one = |doc: &Document| frame.filter(|f| doc.get(*f).is_some()).or_else(|| frame_of(doc, id)).and_then(|f| thumbs::layer(doc, f, PICTURE));
                [one(&old), one(&new)]
            };
            let made = cx.background_executor().spawn(async move { thumbs::with_room(draw) }).await;
            let _ = this.update(cx, |this, cx| {
                if this.extra.compare.turn == turn && this.extra.compare.open == Some(i) {
                    this.drop_pictures(cx);
                    this.extra.compare.pictures = Some(made.unwrap_or_default().map(|p| p.and_then(thumbs::upload)));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn go_to_change(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, page)) = self.extra.compare.changes.get(i).and_then(|c| c.layer.zip(c.page)) else { return };
        if self.ed.doc.get(id).is_none() || !self.ed.doc.pages.contains(&page) {
            return;
        }
        self.close_dialog(window, cx);
        if id == page { self.go_to_page(page, cx) } else { self.go_to_layer(page, id, cx) }
    }

    pub fn compare_button(&self, i: usize, id: &str, cx: &mut Context<Self>) -> AnyElement {
        let id = id.to_string();
        ui::word(("version-compare", i), "Compare", false, cx)
            .debug_selector(move || format!("version-compare-{i}"))
            .tip("List what is different now")
            .on_click(cx.listener(move |this, _, _, cx| this.compare_version(&id, cx)))
            .into_any_element()
    }

    pub fn compare_dialog(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let compare = &self.extra.compare;
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut page = None;
        for (i, c) in compare.changes.iter().take(SHOWN).enumerate() {
            if i == 0 || page != c.page {
                page = c.page;
                let name = page.map_or("File", |p| compare.pages.get(&p).map_or("Page", String::as_str)).to_string();
                rows.push(div().pt(px(8.)).pb(px(2.)).px(px(8.)).text_size(px(11.5)).text_color(t.faint).truncate().child(name).into_any_element());
            }
            rows.push(self.change_row(i, c, cx));
            if compare.open == Some(i) {
                rows.push(self.change_pictures(cx));
            }
        }
        if compare.changes.len() > SHOWN {
            let more = format!("{} more. The command vouy-design diff lists all of them.", compare.changes.len() - SHOWN);
            rows.push(div().p(px(8.)).text_color(t.muted).child(more).into_any_element());
        }
        let text = match compare.changes.len() {
            0 => format!("Nothing is different from {}.", compare.with),
            1 => format!("1 change since {}.", compare.with),
            n => format!("{n} changes since {}.", compare.with),
        };
        let empty = rows.is_empty();
        self.sheet(620., "What is different", cx)
            .text_size(px(12.5))
            .child(div().text_color(t.muted).child(text))
            .when(!compare.related, |d| {
                d.child(div().text_color(t.danger).child("These files do not share their layers. They are compared by layer id, so the list says little."))
            })
            .when(!empty, |d| d.child(div().id("changes").max_h(px(420.)).overflow_y_scroll().flex().flex_col().gap(px(2.)).children(rows)))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .child(ui::button("compare-done", "Done", true, cx).on_click(cx.listener(|this, _, window, cx| this.run(Cmd::Escape, window, cx)))),
            )
            .into_any_element()
    }

    fn change_row(&self, i: usize, c: &Change, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let there = c.layer.is_some_and(|id| self.ed.doc.get(id).is_some());
        let (word, color) = match c.what {
            What::Added => ("Added", t.accent),
            What::Removed => ("Removed", t.danger),
            What::Moved => ("Moved", t.muted),
            What::Changed => ("Changed", t.muted),
        };
        let details = c.details();
        let spoken = if details.is_empty() { format!("{word} {}", c.title) } else { format!("{word} {}, {details}", c.title) };
        let row = div()
            .id(("change", i))
            .role(if there { Role::Button } else { Role::ListItem })
            .aria_label(SharedString::from(spoken))
            .when(there, |d| d.tab_index(0))
            .debug_selector(move || format!("change-{i}"))
            .px(px(8.))
            .py(px(5.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(8.))
            .child(div().w(px(58.)).flex_none().text_color(color).child(word))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(c.title.clone()))
                    .when(!details.is_empty(), |d| d.child(div().text_color(t.muted).child(details))),
            );
        let row = if there {
            row.cursor_pointer()
                .hover(|s| s.bg(t.hover))
                .tip(SharedString::from(format!("Go to {}", c.title)))
                .on_click(cx.listener(move |this, _, window, cx| this.go_to_change(i, window, cx)))
        } else {
            row
        };
        let open = self.extra.compare.open == Some(i);
        row.when(c.layer.is_some() && c.layer != c.page, |d| {
            d.child(
                ui::tool(("change-look", i), "eye", open, true, cx).debug_selector(move || format!("change-look-{i}")).tip("Show before and after").on_click(
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.show_change(i, cx);
                    }),
                ),
            )
        })
        .into_any_element()
    }

    fn change_pictures(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let made = self.extra.compare.pictures.clone();
        let waiting = made.is_none();
        let sides = [("Before", 0), ("After", 1)].map(|(name, i)| {
            let picture = made.as_ref().and_then(|p| p[i].clone());
            let none = picture.is_none();
            div().flex_1().min_w_0().flex().flex_col().gap(px(4.)).child(div().text_size(px(11.5)).text_color(t.faint).child(name)).child(
                div()
                    .h(px(170.))
                    .rounded(px(8.))
                    .overflow_hidden()
                    .bg(t.field)
                    .border_1()
                    .border_color(t.ring)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(t.muted)
                    .children(picture.map(|p| img(p).size_full().object_fit(gpui::ObjectFit::Contain)))
                    .when(none, |d| d.child(if waiting { "Drawing" } else { "Not there" })),
            )
        });
        div().debug_selector(|| "change-pictures".into()).p(px(8.)).flex().gap(px(10.)).children(sides).into_any_element()
    }

    /// Finds the version both started from and puts the changes of `theirs` on top of this design.
    pub fn merge_with(&mut self, theirs: Arc<Document>, name: String, cx: &mut Context<Self>) {
        self.start_merge(theirs, name, false, cx);
    }

    /// Merges again without an earlier version, for when the wrong one was found.
    fn ask_about_all(&mut self, cx: &mut Context<Self>) {
        let Some(theirs) = self.extra.compare.merge.as_ref().filter(|m| !m.busy).map(|m| m.theirs.clone()) else { return };
        self.start_merge(theirs, self.extra.compare.with.clone(), true, cx);
    }

    fn start_merge(&mut self, theirs: Arc<Document>, name: String, ask_all: bool, cx: &mut Context<Self>) {
        self.settle(cx);
        if !merge::related(&self.ed.doc, &theirs) {
            self.say(format!("{name} does not share its layers with this design, so it cannot be merged. Copy and paste what you need."), true, cx);
            return;
        }
        let (ours, state, serial) = (Arc::new(self.ed.doc.clone()), self.ed.state(), self.file.serial);
        let (versions, saved) = (self.versions(), self.file.path.clone());
        self.extra.compare.turn += 1;
        let turn = self.extra.compare.turn;
        cx.spawn(async move |this, cx| {
            let (o, t) = (ours.clone(), theirs.clone());
            let work = move || {
                let base = if ask_all { None } else { earlier(versions, saved, &t) };
                let made = together(base.as_ref().map(|(_, d)| d), &o, &t, &BTreeSet::new());
                let count = merge::compare(&o, &made.doc).changes.len();
                (base, made.conflicts, count)
            };
            let made = cx.background_executor().spawn(async move { thumbs::with_room(work) }).await;
            let _ = this.update(cx, |this, cx| {
                if this.extra.compare.turn != turn || this.file.serial != serial {
                    return;
                }
                let Some((base, conflicts, count)) = made else { return this.say("The files could not be merged.", true, cx) };
                if !ask_all && conflicts.is_empty() && count == 0 {
                    return this.say(format!("{name} has nothing new."), false, cx);
                }
                this.drop_pictures(cx);
                let (from, base) = base.map(|(from, d)| (from, Arc::new(d))).unzip();
                let merge = Merge { base, from: from.unwrap_or_default(), ours, theirs, conflicts, picks: BTreeSet::new(), count, state, busy: false };
                this.extra.compare = Compare { with: name, serial, turn, merge: Some(merge), ..Default::default() };
                this.dialog = Some(Dialog::Extra(ExtraSheet::Merge));
                cx.notify();
            });
        })
        .detach();
    }

    pub fn choose_side(&mut self, i: usize, side: Side, cx: &mut Context<Self>) {
        let Some(merge) = &mut self.extra.compare.merge else { return };
        let Some(c) = merge.conflicts.get_mut(i) else { return };
        c.side = side;
        match side {
            Side::Ours => merge.picks.remove(&c.key),
            Side::Theirs => merge.picks.insert(c.key.clone()),
        };
        cx.notify();
    }

    /// Puts the merged design in place as one undo step.
    pub fn take_merge(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(merge) = self.extra.compare.merge.as_mut().filter(|m| !m.busy) else { return };
        merge.busy = true;
        let (base, ours, theirs, picks) = (merge.base.clone(), merge.ours.clone(), merge.theirs.clone(), merge.picks.clone());
        let (turn, serial) = (self.extra.compare.turn, self.file.serial);
        cx.spawn(async move |this, cx| {
            let work = move || together(base.as_deref(), &ours, &theirs, &picks).doc;
            let made = cx.background_executor().spawn(async move { thumbs::with_room(work) }).await;
            let _ = this.update(cx, |this, cx| {
                let open = matches!(this.dialog, Some(Dialog::Extra(ExtraSheet::Merge)));
                if this.extra.compare.turn != turn || this.file.serial != serial || !open {
                    return;
                }
                let state = this.extra.compare.merge.take().map(|m| m.state);
                this.dialog = this.behind.take();
                cx.notify();
                let Some(doc) = made else { return this.say("The files could not be merged.", true, cx) };
                if state != Some(this.ed.state()) {
                    return this.say("The design changed in the meantime. Merge the file again.", true, cx);
                }
                let page = this.ed.page();
                let done = this.ed.restore(doc);
                if this.check(done, cx).is_none() {
                    return;
                }
                this.forget();
                this.open_layers.retain(|id| this.ed.doc.nodes.contains_key(id));
                if this.ed.page() != page {
                    this.page_changed();
                }
                let name = this.extra.compare.with.clone();
                this.say(format!("Merged {name}. Undo takes it back."), false, cx);
            });
        })
        .detach();
        cx.notify();
    }

    pub fn merge_dialog(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let Some(merge) = &self.extra.compare.merge else { return self.sheet(480., "Merge from file", cx).into_any_element() };
        let name = &self.extra.compare.with;
        let count = match merge.count {
            0 => format!("Nothing from {name} fits without a question."),
            1 => format!("1 change comes in from {name}."),
            n => format!("{n} changes come in from {name}."),
        };
        let questions = match merge.conflicts.len() {
            0 => "Nothing was changed on both sides.".to_string(),
            1 => "1 thing was changed on both sides. Choose what stays.".to_string(),
            n => format!("{n} things were changed on both sides. Choose what stays."),
        };
        let blind = merge.base.is_none();
        let rows: Vec<AnyElement> = merge.conflicts.iter().take(SHOWN).enumerate().map(|(i, c)| self.clash_row(i, c, cx)).collect();
        let more = merge.conflicts.len().saturating_sub(SHOWN);
        let busy = merge.busy;
        self.sheet(620., "Merge from file", cx)
            .text_size(px(12.5))
            .child(div().text_color(t.muted).child(count).child(div().child(questions)))
            .child(div().text_color(t.muted).child(if blind {
                "No earlier version is used, so everything that differs is listed.".to_string()
            } else {
                format!(
                    "{name} counts as made from {}. What you changed before that can be replaced. If this is not right, ask about each difference.",
                    merge.from
                )
            }))
            .when(!rows.is_empty(), |d| d.child(div().id("conflicts").max_h(px(380.)).overflow_y_scroll().flex().flex_col().gap(px(6.)).children(rows)))
            .when(more > 0, |d| d.child(div().text_color(t.muted).child(format!("{more} more stay as they are here."))))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .when(!blind, |d| {
                        d.child(
                            ui::button("merge-ask", "Ask about each difference", false, cx)
                                .debug_selector(|| "merge-ask".into())
                                .on_click(cx.listener(|this, _, _, cx| this.ask_about_all(cx))),
                        )
                    })
                    .child(ui::button("merge-cancel", "Cancel", false, cx).on_click(cx.listener(|this, _, window, cx| this.run(Cmd::Escape, window, cx))))
                    .child(
                        ui::button("merge-take", if busy { "Merging" } else { "Merge" }, true, cx)
                            .debug_selector(|| "merge-take".into())
                            .on_click(cx.listener(|this, _, window, cx| this.take_merge(window, cx))),
                    ),
            )
            .into_any_element()
    }

    fn clash_row(&self, i: usize, c: &Conflict, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let side = |side: Side, label: &'static str, value: &str, cx: &mut Context<Self>| {
            let on = c.side == side;
            let name = if side == Side::Ours { "ours" } else { "theirs" };
            let help = SharedString::from(format!("{label}: {value}"));
            let spoken = SharedString::from(format!("{}, {}. {label}: {value}", c.title, c.property));
            ui::segment(SharedString::from(format!("side-{name}-{i}")), on, cx)
                .debug_selector(move || format!("side-{name}-{i}"))
                .aria_label(spoken)
                .tab_index(0)
                .tip(help)
                .px(px(8.))
                .min_w_0()
                .child(div().min_w_0().truncate().child(format!("{label}: {value}")))
                .on_click(cx.listener(move |this, _, _, cx| this.choose_side(i, side, cx)))
        };
        div()
            .id(("clash", i))
            .role(Role::Group)
            .aria_label(SharedString::from(format!("{}, {}", c.title, c.property)))
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(8.))
            .rounded(px(10.))
            .border_1()
            .border_color(t.ring)
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(c.title.clone()))
                    .child(div().flex_none().text_color(t.muted).child(c.property.clone())),
            )
            .child(ui::segments(cx).child(side(Side::Ours, "Here", &c.ours, cx)).child(side(Side::Theirs, "In the file", &c.theirs, cx)))
            .into_any_element()
    }
}
