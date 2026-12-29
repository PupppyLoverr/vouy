//! What agents propose for the open file: the bar that says so, a look at before and after, and the answer.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use gpui::{AnyElement, Context, FontWeight, Hsla, RenderImage, SharedString, Window, div, img, prelude::*, px};
use image::RgbaImage;
use vouy_design_core::adopt::{self, Clash, Merged, Touch};
use vouy_design_core::doc::{Document, NodeId, Rect, Vec2};
use vouy_design_core::proposals::{Proposal, Proposals, State};
use vouy_design_core::render::{Viewport, render_page, tiny_skia::Pixmap};
use vouy_design_core::showing::{MAX_SELECTED, Showing, Sign};
use vouy_design_core::{Editor, paths};

use crate::extra::ExtraSheet;
use crate::overlays::dialogs::Dialog;
use crate::theme::Theme;
use crate::thumbs;
use crate::ui;
use crate::workspace::Workspace;

/// Marks what a proposal changes, apart from the selection and the guides.
const OFFER: Hsla = Hsla { h: 0.43, s: 0.75, l: 0.4, a: 1. };
const MOST_MARKS: usize = 300;
/// Changes that are searched for layers on the page, with each picture of the canvas.
const MOST_LOOKED_AT: usize = 5000;
const MOST_FRAMES: usize = 60;
const LISTED: usize = 60;
/// The space for one picture in the sheet.
const PICTURE: (f32, f32) = (330., 230.);
const AROUND: f32 = 24.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Answer {
    Look,
    Accept,
    Reject,
}

impl Answer {
    pub fn icon(self) -> &'static str {
        match self {
            Answer::Look => "eye",
            Answer::Accept => "check",
            Answer::Reject => "close",
        }
    }
}

type Seen = (PathBuf, u32, Option<SystemTime>);
/// How many wait behind the first one, which one that is, and its content when it is a new one.
type Found = (usize, Option<Seen>, Option<Result<Offer, (Seen, String)>>);
/// A picture, the changed layers as parts of it, and its size in the sheet.
type Side = (Option<RgbaImage>, Vec<[f32; 4]>, (f32, f32));

/// A finished proposal for the open file.
pub struct Offer {
    seen: Seen,
    proposal: Proposal,
    base: Document,
    copy: Document,
    changes: Vec<(NodeId, Touch)>,
}

#[derive(Default)]
pub struct Offers {
    /// Says to tools what this window shows.
    sign: Arc<Mutex<Option<Sign>>>,
    now: Option<Arc<Offer>>,
    /// Finished ones behind the first.
    more: usize,
    /// Those that could not be read. They are told about once.
    broken: HashSet<Seen>,
    look: Look,
}

/// The open sheet with before and after.
#[derive(Default)]
struct Look {
    round: u64,
    /// The keys of the conflicts that the agent wins.
    take: BTreeSet<String>,
    conflicts: Vec<adopt::Conflict>,
    pages: Vec<(NodeId, String)>,
    page: usize,
    pictures: Option<[Picture; 2]>,
}

struct Picture {
    image: Option<Arc<RenderImage>>,
    /// The size in the sheet.
    size: (f32, f32),
    /// The changed layers as parts of the picture.
    frames: Vec<[f32; 4]>,
}

fn waiting(store: &Proposals) -> Vec<Proposal> {
    store.list().into_iter().filter(|p| p.state == State::Ready).collect()
}

fn read(store: &Proposals, path: &Path, broken: &HashSet<Seen>, known: Option<&Seen>) -> Found {
    let seen = |p: &Proposal| (path.to_path_buf(), p.number, store.turned_at(p.number));
    let ready: Vec<Proposal> = waiting(store).into_iter().filter(|p| !broken.contains(&seen(p))).collect();
    let more = ready.len().saturating_sub(1);
    let Some(proposal) = ready.into_iter().next() else { return (0, None, None) };
    let seen = seen(&proposal);
    if known == Some(&seen) {
        return (more, Some(seen), None);
    }
    let made = store.load(proposal.number).map_err(|e| (seen.clone(), e.to_string())).map(|(base, copy)| {
        let changes = adopt::changes(&base, &copy);
        Offer { seen: seen.clone(), proposal, base, copy, changes }
    });
    (more, Some(seen), Some(made))
}

fn page_in(docs: [&Document; 2], id: NodeId) -> Option<NodeId> {
    docs.iter().find_map(|d| d.page_of(id))
}

/// Both sides of one page around the layers that change, at the same place.
fn pictures(docs: [Document; 2], page: NodeId, changes: &[(NodeId, Touch)]) -> [Side; 2] {
    let eds = docs.map(Editor::open);
    let whole: HashSet<NodeId> = changes.iter().filter(|(_, t)| *t != Touch::Changed).map(|(id, _)| *id).collect();
    let here = |e: &Editor| -> Vec<(NodeId, Rect)> {
        let inside = |id: &NodeId| e.doc.get(*id).and_then(|n| n.parent).is_some_and(|p| whole.contains(&p));
        let own = changes.iter().map(|(id, _)| *id).filter(|id| *id != page && e.doc.page_of(*id) == Some(page) && !inside(id));
        own.filter_map(|id| Some((id, e.bounds(id)?))).collect()
    };
    let marks = eds.each_ref().map(here);
    let top = |e: &Editor, mut id: NodeId| {
        while let Some(p) = e.doc.get(id).and_then(|n| n.parent).filter(|p| *p != page) {
            id = p;
        }
        e.bounds(id)
    };
    let tops = eds.iter().zip(&marks).flat_map(|(e, m)| m.iter().filter_map(|(id, _)| top(e, *id)).collect::<Vec<_>>());
    let area = tops.reduce(|a, b| a.union(&b)).filter(|b| [b.x, b.y, b.w, b.h].iter().all(|v| v.is_finite()));
    let area = area.unwrap_or(Rect::new(0., 0., PICTURE.0, PICTURE.1));
    let area = Rect::new(area.x - AROUND, area.y - AROUND, area.w + 2. * AROUND, area.h + 2. * AROUND);
    // As wide and high as the place for it.
    let (w, h) = (area.w.max(area.h * PICTURE.0 / PICTURE.1), area.h.max(area.w * PICTURE.1 / PICTURE.0));
    let area = Rect::new(area.x - (w - area.w) / 2., area.y - (h - area.h) / 2., w, h);
    let scale = (PICTURE.0 / area.w).min(PICTURE.1 / area.h);
    let shown = ((area.w * scale).max(1.), (area.h * scale).max(1.));
    let mut marks = marks.into_iter();
    eds.map(|e| {
        let mut image = None;
        if e.doc.pages.contains(&page)
            && let Some(mut target) = Pixmap::new((shown.0 * 2.).ceil() as u32, (shown.1 * 2.).ceil() as u32)
        {
            render_page(&e.doc, page, &Viewport { offset: Vec2::new(area.x, area.y), zoom: scale * 2., dpr: 1. }, &mut target);
            let (w, h) = (target.width(), target.height());
            image = RgbaImage::from_raw(w, h, target.take_demultiplied());
        }
        let part = |r: Rect| [(r.x - area.x) / area.w, (r.y - area.y) / area.h, r.w / area.w, r.h / area.h];
        let frames = marks.next().unwrap_or_default().into_iter().take(MOST_FRAMES).map(|(_, r)| part(r)).collect();
        (image, frames, shown)
    })
}

impl Workspace {
    fn store(&self) -> Option<Proposals> {
        Some(Proposals::of(&paths::data_dir(), self.file.path.as_deref()?))
    }

    /// The proposal to decide about, when it is one for the file that is open now.
    pub fn offer(&self) -> Option<Arc<Offer>> {
        self.extra.offers.now.clone().filter(|o| !self.home && self.file.path.as_ref() == Some(&o.seen.0))
    }

    fn shown_now(&self, window: &Window) -> Option<Showing> {
        let path = self.file.path.as_deref().filter(|_| !self.home)?;
        let (area, page) = (self.island(), self.ed.page_node());
        let (from, to) = (self.view.to_page(Vec2::new(area.x, area.y)), self.view.to_page(Vec2::new(area.x + area.w, area.y + area.h)));
        Some(Showing {
            file: Showing::name_of(path),
            page: page.id.0,
            page_name: page.name.clone(),
            selection: self.ed.selection().iter().take(MAX_SELECTED).map(|id| id.0).collect(),
            selected: self.ed.selection().len(),
            view: [from.x, from.y, to.x - from.x, to.y - from.y].map(f32::round),
            zoom: self.view.zoom,
            unsaved: self.unsaved(),
            active: window.is_window_active(),
        })
    }

    /// Looks for finished proposals and says to tools what is shown here. Called every few seconds.
    pub fn watch_proposals(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (sign, now) = (self.extra.offers.sign.clone(), self.shown_now(window));
        let write = move || {
            let mut sign = sign.lock().unwrap_or_else(PoisonError::into_inner);
            match now {
                None => *sign = None,
                Some(now) => {
                    if sign.is_none() {
                        *sign = Sign::new(&paths::data_dir()).ok();
                    }
                    // Without it tools only do not know what is selected.
                    let _ = sign.as_mut().map(|s| s.show(now));
                }
            }
        };
        cx.background_executor().spawn(async move { write() }).detach();

        let Some((store, path)) = self.store().zip(self.file.path.clone()) else {
            self.extra.offers.now = None;
            return;
        };
        let broken = self.extra.offers.broken.clone();
        let known = self.extra.offers.now.as_ref().map(|o| o.seen.clone());
        cx.spawn(async move |this, cx| {
            let work = {
                let path = path.clone();
                move || read(&store, &path, &broken, known.as_ref())
            };
            let found = cx.background_executor().spawn(async move { thumbs::with_room(work) }).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(found) = found.filter(|_| this.file.path.as_ref() == Some(&path)) {
                    this.offered(found, cx);
                }
            });
        })
        .detach();
    }

    fn offered(&mut self, (more, seen, made): Found, cx: &mut Context<Self>) {
        let offers = &mut self.extra.offers;
        let before = (offers.now.as_ref().map(|o| o.seen.clone()), offers.more);
        offers.more = more;
        match made {
            Some(Ok(offer)) => offers.now = Some(Arc::new(offer)),
            Some(Err((seen, why))) => {
                offers.now = None;
                offers.broken.insert(seen);
                self.say(format!("A proposal for this file could not be read. {why}"), true, cx);
            }
            None if offers.now.as_ref().map(|o| &o.seen) != seen.as_ref() => offers.now = None,
            None => {}
        }
        let offers = &self.extra.offers;
        let now = offers.now.as_ref().map(|o| o.seen.clone());
        if (now.clone(), more) != before {
            // The sheet shows a proposal that is gone or another one now.
            if now != before.0 && matches!(self.dialog, Some(Dialog::Extra(ExtraSheet::Proposal))) {
                self.dialog = None;
            }
            self.redraw_canvas(cx);
            cx.notify();
        }
    }

    fn merged(&self, offer: &Offer, take: &BTreeSet<String>) -> Result<Merged, String> {
        adopt::merge(&offer.base, &self.ed.doc, &offer.copy, take)
    }

    pub fn answer_proposal(&mut self, answer: Answer, window: &mut Window, cx: &mut Context<Self>) {
        let Some(offer) = self.offer() else { return };
        match answer {
            Answer::Look => {
                self.settle(cx);
                self.extra.offers.look = Look { round: self.extra.offers.look.round, ..Default::default() };
                let docs = [&offer.base, &offer.copy];
                let mut pages: Vec<NodeId> = offer.changes.iter().filter_map(|(id, _)| page_in([docs[1], docs[0]], *id)).collect();
                let mut seen = HashSet::new();
                pages.retain(|p| seen.insert(*p));
                // The page that is shown comes first.
                pages.sort_by_key(|p| *p != self.ed.page());
                let name = |p: &NodeId| docs.iter().rev().find_map(|d| d.get(*p)).map(|n| n.name.clone()).unwrap_or_default();
                self.extra.offers.look.pages = pages.iter().map(|p| (*p, name(p))).collect();
                self.dialog = Some(Dialog::Extra(ExtraSheet::Proposal));
                self.compare_again(cx);
            }
            Answer::Accept => self.accept_proposal(&offer, window, cx),
            Answer::Reject => {
                let done = self.store().map(|s| s.turn(offer.proposal.number, &[State::Ready], State::Rejected));
                self.answered(window, cx);
                match done {
                    Some(Err(e)) => self.say(format!("The proposal was not rejected. {e}"), true, cx),
                    _ => self.say("Rejected. The design is as it was.", false, cx),
                }
            }
        }
        cx.notify();
    }

    fn answered(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.extra.offers.now = None;
        self.extra.offers.look = Look { round: self.extra.offers.look.round + 1, ..Default::default() };
        if matches!(self.dialog, Some(Dialog::Extra(ExtraSheet::Proposal))) {
            self.close_dialog(window, cx);
        }
        self.redraw_canvas(cx);
    }

    fn accept_proposal(&mut self, offer: &Offer, window: &mut Window, cx: &mut Context<Self>) {
        self.settle(cx);
        let looking = matches!(self.dialog, Some(Dialog::Extra(ExtraSheet::Proposal)));
        let take = if looking { self.extra.offers.look.take.clone() } else { BTreeSet::new() };
        let merged = match self.merged(offer, &take) {
            Ok(merged) => merged,
            Err(why) => return self.say(format!("The proposal does not fit your changes. {why}"), true, cx),
        };
        // Nobody decided about these yet.
        if !merged.conflicts.is_empty() && (!looking || merged.conflicts != self.extra.offers.look.conflicts) {
            return self.answer_proposal(Answer::Look, window, cx);
        }
        let Some(store) = self.store() else { return };
        let number = offer.proposal.number;
        if store.turned_at(number) != offer.seen.2 {
            self.answered(window, cx);
            return self.say("The agent changed this proposal just now. Look at it again.", true, cx);
        }
        if let Err(e) = store.turn(number, &[State::Ready], State::Accepted) {
            self.answered(window, cx);
            return self.say(format!("The proposal was not accepted. {e}"), true, cx);
        }
        let page = self.ed.page();
        let done = self.ed.restore(merged.doc);
        if self.check(done, cx).is_none() {
            let _ = store.turn(number, &[State::Accepted], State::Ready);
            return;
        }
        self.forget();
        self.open_layers.retain(|id| self.ed.doc.nodes.contains_key(id));
        if self.ed.page() != page {
            self.page_changed();
        }
        self.answered(window, cx);
        self.say(format!("Accepted: {}. Undo takes it back.", offer.proposal.title), false, cx);
    }

    /// Works out the sheet again after something in it changed.
    fn compare_again(&mut self, cx: &mut Context<Self>) {
        let Some(offer) = self.offer() else { return };
        let merged = match self.merged(&offer, &self.extra.offers.look.take) {
            Ok(merged) => merged,
            Err(why) => {
                self.dialog = None;
                return self.say(format!("The proposal does not fit your changes. {why}"), true, cx);
            }
        };
        let look = &mut self.extra.offers.look;
        look.round += 1;
        look.conflicts = merged.conflicts;
        let (round, Some((page, _))) = (look.round, look.pages.get(look.page).cloned()) else { return };
        let (docs, changes) = ([self.ed.doc.clone(), merged.doc], offer.changes.clone());
        cx.spawn(async move |this, cx| {
            let made = cx.background_executor().spawn(async move { thumbs::with_room(move || pictures(docs, page, &changes)) }).await;
            let _ = this.update(cx, |this, cx| {
                if this.extra.offers.look.round == round
                    && let Some(made) = made
                {
                    this.extra.offers.look.pictures = Some(made.map(|(image, frames, size)| Picture { image: image.and_then(thumbs::upload), size, frames }));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Layers in the document that the proposal changes or removes.
    pub fn paint_proposal(&self, window: &mut Window) {
        let Some(offer) = self.offer().filter(|_| !self.preview) else { return };
        let page = self.ed.page();
        let here = offer.changes.iter().take(MOST_LOOKED_AT).map(|(id, _)| *id).filter(|id| *id != page && self.ed.doc.page_of(*id) == Some(page));
        for id in here.take(MOST_MARKS) {
            self.outline(&self.screen_corners(id), 2., OFFER, window);
        }
    }

    fn answer_button(&self, id: &'static str, label: &'static str, answer: Answer, cx: &mut Context<Self>) -> AnyElement {
        ui::button(id, label, answer == Answer::Accept, cx)
            .debug_selector(move || id.into())
            .on_click(cx.listener(move |this, _, window, cx| this.answer_proposal(answer, window, cx)))
            .into_any_element()
    }

    pub fn proposal_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let offer = self.offer().filter(|_| !self.preview && self.dialog.is_none())?;
        let t = Theme::get(cx);
        let count = offer.changes.len();
        let mut told = match count {
            0 => "no layers changed".to_string(),
            1 => "1 layer changed".to_string(),
            n => format!("{n} layers changed"),
        };
        if self.extra.offers.more > 0 {
            told += &format!(", {} more", self.extra.offers.more);
        }
        let free = self.free();
        let bar = ui::float(&t)
            .id("proposal-bar")
            .debug_selector(|| "proposal-bar".into())
            .max_w(px(free.w))
            .pl(px(14.))
            .pr(px(7.))
            .py(px(6.))
            .flex()
            .items_center()
            .gap(px(8.))
            .occlude()
            .child(div().size(px(8.)).flex_none().rounded_full().bg(OFFER))
            .child(div().min_w_0().truncate().child(format!("Agent proposes: {}", offer.proposal.title)))
            .child(div().flex_none().pr(px(6.)).text_color(t.muted).child(told))
            .child(self.answer_button("proposal-look", "Look", Answer::Look, cx))
            .child(self.answer_button("proposal-reject", "Reject", Answer::Reject, cx))
            .child(self.answer_button("proposal-accept", "Accept", Answer::Accept, cx));
        let place = div().absolute().left(px(free.x)).top(px(free.y)).w(px(free.w)).flex().justify_center().child(bar);
        Some(place.into_any_element())
    }

    pub fn proposal_dialog(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let Some(offer) = self.offer() else { return div().into_any_element() };
        let look = &self.extra.offers.look;
        let picture = |i: usize, title: &'static str| {
            let shown = look.pictures.as_ref().map(|p| &p[i]);
            let inner = shown.map(|p| {
                let frame = |[x, y, w, h]: &[f32; 4]| {
                    let (x, y, w, h) = (x * p.size.0, y * p.size.1, w * p.size.0, h * p.size.1);
                    div().absolute().left(px(x - 2.)).top(px(y - 2.)).w(px(w + 4.)).h(px(h + 4.)).rounded(px(3.)).border_1().border_color(OFFER)
                };
                div()
                    .relative()
                    .w(px(p.size.0))
                    .h(px(p.size.1))
                    .overflow_hidden()
                    .children(p.image.clone().map(|i| img(i).size_full()))
                    .children(p.frames.iter().map(frame).collect::<Vec<_>>())
            });
            div().flex().flex_col().gap(px(6.)).child(div().text_size(px(12.5)).text_color(t.muted).child(title)).child(
                div()
                    .w(px(PICTURE.0))
                    .h(px(PICTURE.1))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(10.))
                    .overflow_hidden()
                    .bg(t.field)
                    .border_1()
                    .border_color(t.ring)
                    .children(inner),
            )
        };
        let pages: Vec<AnyElement> = look
            .pages
            .iter()
            .enumerate()
            .map(|(i, (_, name))| {
                ui::word(("proposal-page", i), name.clone(), i == look.page, cx)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.extra.offers.look.page = i;
                        this.compare_again(cx);
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let conflicts: Vec<AnyElement> = look.conflicts.iter().enumerate().map(|(i, c)| self.conflict_row(i, c, cx)).collect();
        let mut counts: HashMap<&str, usize> = HashMap::new();
        let rows: Vec<String> = offer
            .changes
            .iter()
            .filter_map(|(id, touch)| {
                let what = match touch {
                    Touch::New => "New",
                    Touch::Changed => "Changed",
                    Touch::Removed => "Removed",
                };
                *counts.entry(what).or_default() += 1;
                let node = offer.copy.get(*id).or_else(|| offer.base.get(*id))?;
                Some(format!("{what}: {}", node.name))
            })
            .collect();
        let told: Vec<String> = ["New", "Changed", "Removed"].iter().filter_map(|k| Some(format!("{} {}", counts.get(k)?, k.to_lowercase()))).collect();
        let left = rows.len().saturating_sub(LISTED);
        let told = if told.is_empty() { "No layer changes. Variables, styles or settings of the file do.".into() } else { told.join(", ") };
        let room = (self.area.size.height - px(if conflicts.is_empty() { 500. } else { 640. })).max(px(50.)).min(px(130.));
        self.sheet(2. * PICTURE.0 + 54., "Proposal of an agent", cx)
            .debug_selector(|| "proposal-sheet".into())
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .text_size(px(12.5))
                    .child(div().min_w_0().truncate().font_weight(FontWeight::MEDIUM).child(offer.proposal.title.clone()))
                    .child(div().flex_none().text_color(t.muted).child(told)),
            )
            .when(pages.len() > 1, |d| d.child(div().id("proposal-pages").flex().gap(px(4.)).overflow_x_scroll().children(pages)))
            .child(div().flex().gap(px(12.)).child(picture(0, "Before")).child(picture(1, "After")))
            .when(!conflicts.is_empty(), |d| {
                d.child(div().text_size(px(12.5)).child("You changed these too. Yours stay unless you choose otherwise."))
                    .child(div().id("proposal-conflicts").max_h(px(130.)).overflow_y_scroll().flex().flex_col().gap(px(4.)).children(conflicts))
            })
            .child(
                div()
                    .id("proposal-layers")
                    .max_h(room)
                    .overflow_y_scroll()
                    .text_size(px(12.5))
                    .text_color(t.soft)
                    .children(rows.into_iter().take(LISTED).map(|r| div().truncate().child(r)))
                    .when(left > 0, |d| d.child(div().text_color(t.muted).child(format!("and {left} more")))),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        ui::button("proposal-later", "Decide later", false, cx)
                            .debug_selector(|| "proposal-later".into())
                            .on_click(cx.listener(|this, _, window, cx| this.close_dialog(window, cx))),
                    )
                    .child(self.answer_button("proposal-sheet-reject", "Reject", Answer::Reject, cx))
                    .child(self.answer_button("proposal-sheet-accept", "Accept", Answer::Accept, cx)),
            )
            .into_any_element()
    }

    fn conflict_row(&self, i: usize, c: &adopt::Conflict, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let agent = self.extra.offers.look.take.contains(&c.key);
        let (why, mine, theirs) = match c.kind {
            Clash::BothChanged => ("changed by both", "Keep mine", "Take the agent's"),
            Clash::RemovedHere => ("you removed it", "Leave it out", "Bring it back"),
            Clash::RemovedThere => ("the agent removed it", "Keep it", "Remove it"),
        };
        let choice = |side: &'static str, label: &'static str, on: bool, cx: &mut Context<Self>| {
            let key = c.key.clone();
            ui::word(SharedString::from(format!("conflict-{i}-{side}")), label, on, cx).debug_selector(move || format!("conflict-{i}-{side}")).on_click(
                cx.listener(move |this, _, _, cx| {
                    let take = &mut this.extra.offers.look.take;
                    if side == "agent" {
                        take.insert(key.clone())
                    } else {
                        take.remove(&key)
                    };
                    this.compare_again(cx);
                    cx.notify();
                }),
            )
        };
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(12.5))
            .child(div().min_w_0().truncate().child(c.name.clone()))
            .child(div().flex_1().whitespace_nowrap().text_color(t.muted).child(why))
            .child(choice("mine", mine, !agent, cx))
            .child(choice("agent", theirs, agent, cx))
            .into_any_element()
    }
}
