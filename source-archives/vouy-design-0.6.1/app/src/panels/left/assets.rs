//! The Assets tab: the components of the document in their folders, and those of the libraries it uses.
//! A click puts an instance in the middle of the view, a drag puts it where it is dropped.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use gpui::{
    AnyElement, Context, ListAlignment, ListOffset, ListState, MouseButton, MouseDownEvent, Pixels, Point, RenderImage, SharedString, Window, div, img, list,
    prelude::*, px,
};
use vouy_design_core::doc::{NodeId, NodeKind, StyleProperty, Vec2, instance_component, is_top_instance, local_key, variant_set};
use vouy_design_core::ops::{AssetInfo, Thumbnail, ThumbnailCache, ThumbnailJob};

use super::libraries::Shown;
use crate::commands::Cmd;
use crate::overlays::menus::Menu;
use crate::panels::right::{Key, style_icon};
use crate::theme::{COMPONENT, Theme};
use crate::ui::{self, Tips};
use crate::workspace::Workspace;

/// Pictures are drawn at twice the size they are shown at.
const PICTURE: u32 = 200;
const TILE: f32 = 118.;
const GAP: f32 = 6.;
/// The least width of a tile.
const WIDE: f32 = 88.;

/// A component that can be placed: one that is in this document, or one of a library file.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Piece {
    Own(NodeId),
    Library {
        id: String,
        key: String,
    },
    /// A block that comes with the program.
    Block(&'static str),
}

/// What the assets panel keeps between frames, for the document that is open.
#[derive(Default)]
pub struct Shelf {
    cache: ThumbnailCache,
    drawn: Option<(u64, u64)>,
    busy: bool,
    images: HashMap<Piece, (Arc<Thumbnail>, Arc<RenderImage>)>,
    old_images: Vec<Arc<RenderImage>>,
    assets: Option<(u64, Arc<Vec<AssetInfo>>)>,
    folded: HashSet<String>,
    rows: Arc<Vec<Row>>,
    list: Option<ListState>,
    pub libraries: BTreeMap<String, Shown>,
    /// The library whose file is asked for.
    pub wanted: Option<String>,
    /// The library whose menu is open.
    pub menu_of: Option<String>,
    /// The files are being looked at.
    pub looking: bool,
    /// Counts what was read, so that pictures and lists follow.
    pub read: u64,
    /// The component set outlines of a page, for one state of the document.
    pub sets: Option<(u64, NodeId, Vec<NodeId>)>,
    /// Where a component that is dragged would land.
    pub landing: Option<(NodeId, usize)>,
    pub blocks: super::blocks::Pictures,
    /// The blocks are shown, not the components.
    pub show_blocks: bool,
}

impl Shelf {
    pub fn fold(&mut self, id: &str) {
        if !self.folded.remove(id) {
            self.folded.insert(id.to_string());
        }
    }

    pub fn unfold(&mut self, id: &str) {
        self.folded.remove(id);
    }
}

/// A component on its way to the canvas.
#[derive(Clone)]
pub struct Carried {
    pub piece: Piece,
    name: SharedString,
    picture: Option<Arc<RenderImage>>,
}

impl Carried {
    pub fn new(piece: Piece, name: impl Into<SharedString>, picture: Option<Arc<RenderImage>>) -> Self {
        Self { piece, name: name.into(), picture }
    }
}

impl Render for Carried {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::get(cx);
        ui::float(&t)
            .w(px(112.))
            .p(px(6.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .opacity(0.9)
            .font_family("Geist")
            .text_size(px(12.5))
            .text_color(t.text)
            .child(picture(self.picture.clone(), (100., 60.)))
            .child(div().max_w_full().truncate().child(self.name.clone()))
    }
}

/// A picture of a component in the middle of a box.
pub fn picture(image: Option<Arc<RenderImage>>, (width, height): (f32, f32)) -> gpui::Div {
    let base = div().w(px(width)).h(px(height)).flex().flex_none().items_center().justify_center();
    let Some(image) = image else { return base.child(ui::icon("component", (height / 4.).max(12.), COMPONENT)) };
    let size = image.size(0);
    let (w, h) = (i32::from(size.width) as f32, i32::from(size.height) as f32);
    let scale = (width / w).min(height / h).min(0.5);
    let (w, h) = ((w * scale).round().max(3.), (h * scale).round().max(3.));
    // The outermost pixels mix with other pictures in the memory of the graphics card, so they are cut off.
    let cut = div().relative().flex_none().overflow_hidden().w(px(w - 2.)).h(px(h - 2.));
    base.child(cut.child(img(image).absolute().left(px(-1.)).top(px(-1.)).w(px(w)).h(px(h))))
}

/// An empty edge around a picture, which is what gets cut off.
fn with_edge(picture: image::RgbaImage) -> image::RgbaImage {
    const EDGE: u32 = 3;
    let mut out = image::RgbaImage::new(picture.width() + 2 * EDGE, picture.height() + 2 * EDGE);
    image::imageops::replace(&mut out, &picture, EDGE as i64, EDGE as i64);
    out
}

/// One component as a tile or a row of a list.
#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    pub piece: Piece,
    pub name: String,
    pub folder: Vec<String>,
    note: String,
    help: String,
}

impl Tile {
    fn found(&self, wanted: &str) -> bool {
        wanted.is_empty() || self.path().to_lowercase().contains(wanted) || self.help.to_lowercase().contains(wanted)
    }

    pub fn path(&self) -> String {
        self.folder.iter().map(String::as_str).chain([self.name.as_str()]).collect::<Vec<_>>().join("/")
    }
}

/// The id and name of a library, and what it has.
type Shelved = (String, String, Vec<Tile>);

#[derive(Clone, Debug, PartialEq)]
enum Row {
    Folder {
        id: String,
        name: String,
        count: usize,
        open: bool,
        inner: bool,
    },
    Tiles(Vec<Tile>),
    Libraries,
    NoLibraries,
    Library {
        id: String,
        name: String,
        open: bool,
    },
    Updates {
        id: String,
        count: usize,
    },
    /// `back` when the library only has to go on the list again.
    Lost {
        id: String,
        why: String,
        back: bool,
    },
    Note(&'static str),
    Style {
        id: String,
        key: String,
        name: String,
        property: StyleProperty,
    },
    Nothing,
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn note(variants: usize, uses: usize) -> String {
    let uses = if uses == 0 { "Not used".to_string() } else { plural(uses, "use", "uses") };
    if variants > 0 { format!("{uses}, {}", plural(variants, "variant", "variants")) } else { uses }
}

impl Workspace {
    /// The components of the document with their use counts, listed once for each state of it.
    pub fn assets(&mut self) -> Arc<Vec<AssetInfo>> {
        let state = self.ed.state();
        match &self.shelf.assets {
            // During a drag the layers change with every move, and no component comes or goes.
            Some((at, list)) if *at == state || self.ed.is_live() => list.clone(),
            _ => {
                let list = Arc::new(self.ed.assets());
                self.shelf.assets = Some((state, list.clone()));
                list
            }
        }
    }

    fn own_tile(info: &AssetInfo) -> Tile {
        Tile {
            piece: Piece::Own(info.id),
            name: info.name.clone(),
            folder: info.folder.clone(),
            note: note(info.variants.len(), info.uses),
            help: info.description.clone(),
        }
    }

    /// Everything that can be placed: the components of the document, then those of its libraries by library.
    pub fn pieces(&mut self) -> (Vec<Tile>, Vec<Shelved>) {
        let assets = self.assets();
        let own = assets.iter().filter(|a| a.page.is_some()).map(Self::own_tile).collect();
        let copy_of = |id: &str, key: &str| self.ed.doc.library.external.get(&local_key(id, key)).and_then(|e| e.node);
        let by_id: HashMap<NodeId, &AssetInfo> = assets.iter().filter(|a| a.page.is_none()).map(|a| (a.id, a)).collect();
        let mut out = Vec::new();
        for info in self.ed.libraries() {
            let tiles = match self.shelf.libraries.get(&info.id).and_then(Shown::library).filter(|_| info.enabled) {
                Some(lib) => {
                    let tile = |c: vouy_design_core::library::LibraryComponent| {
                        let uses = copy_of(&info.id, &c.key).and_then(|n| by_id.get(&n)).map_or(0, |a| a.uses);
                        Tile {
                            piece: Piece::Library { id: info.id.clone(), key: c.key },
                            name: c.name,
                            folder: c.folder,
                            note: note(c.variants, uses),
                            help: c.description,
                        }
                    };
                    lib.components().into_iter().map(tile).collect()
                }
                // Without the file the copies in the document can still be placed.
                None => {
                    let copies = self.ed.doc.library.external.values().filter(|e| e.library_id == info.id).filter_map(|e| by_id.get(&e.node?));
                    copies.map(|a| Self::own_tile(a)).collect()
                }
            };
            out.push((info.id, info.name, tiles));
        }
        (own, out)
    }

    fn columns(&self) -> usize {
        (((self.panel_width(true) - 16. + GAP) / (WIDE + GAP)) as usize).clamp(2, 5)
    }

    fn asset_rows(&mut self, wanted: &str) -> Vec<Row> {
        let (own, libraries) = self.pieces();
        let columns = self.columns();
        let searching = !wanted.is_empty();
        let mut rows = Vec::new();
        let add = |rows: &mut Vec<Row>, tiles: Vec<Tile>, scope: &str, folded: &HashSet<String>| {
            let mut groups: BTreeMap<String, Vec<Tile>> = BTreeMap::new();
            for tile in tiles.into_iter().filter(|t| t.found(wanted)) {
                groups.entry(tile.folder.join(" / ")).or_default().push(tile);
            }
            for (name, tiles) in groups {
                // Components without a folder come first and have no heading.
                let open = if name.is_empty() {
                    true
                } else {
                    let id = format!("{scope}/{name}");
                    let open = searching || !folded.contains(&id);
                    rows.push(Row::Folder { id, name, count: tiles.len(), open, inner: !scope.is_empty() });
                    open
                };
                if open {
                    rows.extend(tiles.chunks(columns).map(|c| Row::Tiles(c.to_vec())));
                }
            }
        };
        let empty = own.is_empty();
        add(&mut rows, own, "", &self.shelf.folded);
        if empty && !searching {
            rows.push(Row::Nothing);
        }
        if !searching {
            rows.push(Row::Libraries);
            if libraries.is_empty() {
                rows.push(Row::NoLibraries);
            }
        }
        let known = self.ed.libraries();
        for (id, name, tiles) in libraries {
            let open = searching || !self.shelf.folded.contains(&id);
            let from = rows.len();
            rows.push(Row::Library { id: id.clone(), name, open });
            if !searching {
                let enabled = known.iter().any(|l| l.id == id && l.enabled);
                let known_file = matches!(self.shelf.libraries.get(&id), Some(Shown::Ready { gone: false, .. }));
                match self.shelf.libraries.get(&id) {
                    Some(Shown::Lost(why)) => rows.push(Row::Lost { id: id.clone(), why: why.clone(), back: false }),
                    Some(Shown::Reading) => rows.push(Row::Note("Reading the file.")),
                    _ if !enabled => {
                        rows.push(Row::Lost { id: id.clone(), why: "Taken off the list. What you placed from it stays.".into(), back: known_file })
                    }
                    Some(Shown::Ready { gone, .. }) => {
                        if *gone {
                            rows.push(Row::Lost { id: id.clone(), why: "The file was moved or deleted.".into(), back: false });
                        }
                        let count = self.library_news(&id).iter().filter(|u| super::libraries::can_take(u)).count();
                        if count > 0 {
                            rows.push(Row::Updates { id: id.clone(), count });
                        }
                    }
                    None => {}
                }
            }
            if open {
                let none = tiles.is_empty();
                add(&mut rows, tiles, &id, &self.shelf.folded);
                let styles = self.shelf.libraries.get(&id).and_then(Shown::library).map(|l| l.styles()).unwrap_or_default();
                let styles: Vec<_> = styles.into_iter().filter(|s| s.name.to_lowercase().contains(wanted)).collect();
                if none && styles.is_empty() && !searching && matches!(self.shelf.libraries.get(&id), Some(Shown::Ready { .. })) {
                    rows.push(Row::Note("This file has no components or styles."));
                }
                if !styles.is_empty() {
                    let folder = format!("{id}/styles:");
                    let open = searching || !self.shelf.folded.contains(&folder);
                    rows.push(Row::Folder { id: folder, name: "Styles".into(), count: styles.len(), open, inner: true });
                    if open {
                        rows.extend(styles.into_iter().map(|s| Row::Style { id: id.clone(), key: s.key, name: s.name, property: s.property }));
                    }
                }
            }
            if searching && rows.len() == from + 1 {
                rows.pop();
            }
        }
        rows
    }

    fn asset_search(&self, cx: &gpui::App) -> String {
        self.fields.get(&Key::AssetSearch).map(|(f, _)| f.read(cx).text().trim().to_lowercase()).unwrap_or_default()
    }

    /// Enter in the search field places the first component it found.
    pub fn place_first_found(&mut self, cx: &mut Context<Self>) {
        let wanted = self.asset_search(cx);
        if self.shelf.show_blocks {
            let first = super::blocks::found(&wanted).into_iter().next();
            return first.into_iter().for_each(|b| self.add_block(b.id, cx));
        }
        let first = self.asset_rows(&wanted).into_iter().find_map(|r| match r {
            Row::Tiles(tiles) => tiles.into_iter().next(),
            _ => None,
        });
        if let Some(tile) = first {
            self.place_piece(&tile.piece, cx);
        }
    }

    pub fn assets_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.draw_pictures(cx);
        let typed = self.fields.get(&Key::AssetSearch).map(|(f, _)| f.read(cx).text().to_string()).unwrap_or_default();
        let search = self.field(Key::AssetSearch, &typed, window, cx);
        let blocks = self.shelf.show_blocks;
        search.update(cx, |f, _| f.set_placeholder(if blocks { "Search blocks" } else { "Search components" }));
        let wanted = self.asset_search(cx);
        let parts = [("Components", false), ("Blocks", true)].map(|(name, on)| {
            ui::segment(name, blocks == on, cx).text_size(px(12.5)).aria_label(name).debug_selector(|| format!("assets-{name}")).child(name).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.shelf.show_blocks = on;
                    cx.notify();
                }),
            )
        });
        let head = div().flex().flex_none().flex_col().gap(px(8.)).child(ui::segments(cx).children(parts)).child(ui::search_box("asset-search", search, cx));
        if blocks {
            let body = self.blocks_part(&wanted, cx);
            return div().flex_1().min_h_0().flex().flex_col().gap(px(8.)).child(head).child(body).into_any_element();
        }
        let rows = self.asset_rows(&wanted);
        let none = rows.is_empty();
        let state = self.shelf.list.get_or_insert_with(|| ListState::new(0, ListAlignment::Top, px(300.))).clone();
        if *self.shelf.rows != rows {
            // The list measures rows once, and other rows have other heights.
            let same = self.shelf.rows.iter().zip(&rows).take_while(|(a, b)| a == b).count();
            let tail = self.shelf.rows[same..].iter().rev().zip(rows[same..].iter().rev()).take_while(|(a, b)| a == b).count();
            let top = state.logical_scroll_top();
            if state.item_count() == self.shelf.rows.len() {
                state.splice(same..self.shelf.rows.len() - tail, rows.len() - tail - same);
            } else {
                state.reset(rows.len());
            }
            if top.item_ix < rows.len() {
                state.scroll_to(ListOffset { ..top });
            }
            self.shelf.rows = Arc::new(rows);
        }
        let body = if none {
            ui::empty_state("search", "Nothing found", "No component or style has this name.", cx)
        } else {
            list(state, cx.processor(|this, i: usize, _, cx| div().w_full().child(this.asset_row(i, cx)).into_any_element()))
                .flex_1()
                .min_h_0()
                .into_any_element()
        };
        div().flex_1().min_h_0().flex().flex_col().gap(px(8.)).child(head).child(body).into_any_element()
    }

    fn fold(&mut self, id: &str, cx: &mut Context<Self>) {
        self.shelf.fold(id);
        cx.notify();
    }

    fn asset_row(&mut self, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let rows = self.shelf.rows.clone();
        let Some(row) = rows.get(i) else { return div().into_any_element() };
        let chevron = |open: bool| ui::icon(if open { "chevron-down" } else { "chevron-right" }, 9., t.faint);
        match row {
            Row::Folder { id, name, count, open, inner } => {
                let folder = id.clone();
                ui::list_row(("folder", i), false, cx)
                    .debug_selector(|| format!("folder-{name}"))
                    .when(*inner, |d| d.pl(px(16.)))
                    .child(chevron(*open))
                    .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                    .child(div().pr(px(4.)).text_size(px(11.5)).text_color(t.faint).child(count.to_string()))
                    .on_click(cx.listener(move |this, _, _, cx| this.fold(&folder, cx)))
                    .into_any_element()
            }
            Row::Tiles(tiles) => {
                let columns = self.columns();
                let before = rows[..i].iter().map(|r| if let Row::Tiles(t) = r { t.len() } else { 0 }).sum::<usize>();
                let width = (self.panel_width(true) - 16. - GAP * (columns - 1) as f32) / columns as f32;
                let cells: Vec<AnyElement> = tiles.iter().enumerate().map(|(k, tile)| self.tile(before + k, tile, width, cx)).collect();
                div().h(px(TILE)).pb(px(GAP)).flex().gap(px(GAP)).children(cells).into_any_element()
            }
            Row::Nothing => {
                ui::empty_state("component", "No components yet", "Select a layer and create a component. It shows here, ready to be placed again.", cx)
            }
            Row::Libraries => {
                let add = ui::tool("add-library", "plus", false, true, cx)
                    .debug_selector(|| "add-library".into())
                    .cmd_tip(Cmd::AddLibrary)
                    .on_click(cx.listener(|this, _, window, cx| this.run(Cmd::AddLibrary, window, cx)));
                div().pt(px(6.)).child(ui::section_head("Libraries", cx).pl(px(8.)).child(add)).into_any_element()
            }
            Row::NoLibraries => self.remark("Add a design file to use its components here. The file is only read.", cx),
            Row::Note(text) => self.remark(*text, cx),
            Row::Library { id, name, open } => {
                let (folder, menu) = (id.clone(), id.clone());
                let more = ui::tool(("library-more", i), "more", false, true, cx).debug_selector(|| format!("library-more-{name}")).tip("More").on_click(
                    cx.listener(move |this, e, _, cx| {
                        cx.stop_propagation();
                        this.library_menu_for(&menu, e, cx);
                    }),
                );
                ui::list_row(("library", i), false, cx)
                    .debug_selector(|| format!("library-{name}"))
                    .child(chevron(*open))
                    .child(ui::icon("files", 13., t.muted))
                    .child(div().flex_1().min_w_0().truncate().text_color(t.text).child(name.clone()))
                    .child(more)
                    .on_click(cx.listener(move |this, _, _, cx| this.fold(&folder, cx)))
                    .into_any_element()
            }
            Row::Updates { id, count } => {
                let id = id.clone();
                div()
                    .h(px(36.))
                    .pl(px(16.))
                    .pr(px(4.))
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .text_size(px(12.5))
                    .text_color(t.text)
                    .child(div().size(px(6.)).rounded_full().flex_none().bg(COMPONENT))
                    .child(div().flex_1().min_w_0().truncate().child(plural(*count, "update", "updates")))
                    .child(
                        ui::button(("library-review", i), "Review", false, cx)
                            .h(px(26.))
                            .px(px(11.))
                            .text_size(px(12.5))
                            .debug_selector(|| "library-review".into())
                            .on_click(cx.listener(move |this, _, _, cx| this.review_updates(&id, cx))),
                    )
                    .into_any_element()
            }
            Row::Lost { id, why, back } => {
                let (id, back) = (id.clone(), *back);
                div()
                    .px(px(8.))
                    .pb(px(8.))
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(6.))
                    .child(div().text_size(px(12.5)).text_color(t.muted).child(why.clone()))
                    .child(
                        ui::button(("library-find", i), if back { "Put it back" } else { "Choose the file" }, false, cx)
                            .h(px(26.))
                            .px(px(11.))
                            .text_size(px(12.5))
                            .debug_selector(|| "library-find".into())
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    if back { this.put_library_back(&id, cx) } else { this.ask_library(Some(id.clone()), window, cx) }
                                },
                            )),
                    )
                    .into_any_element()
            }
            Row::Style { id, key, name, property } => {
                let (id, key, any) = (id.clone(), key.clone(), !self.ed.editable_selection().is_empty());
                ui::list_row(("library-style", i), false, cx)
                    .debug_selector(|| format!("library-style-{name}"))
                    .pl(px(30.))
                    .child(ui::icon(style_icon(*property), 13., t.muted))
                    .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                    .help(if any { "Use this style on the selected layers" } else { "Select layers to use this style on" })
                    .on_click(cx.listener(move |this, _, _, cx| this.use_library_style(&id, &key, cx)))
                    .into_any_element()
            }
        }
    }

    fn remark(&self, text: impl Into<SharedString>, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        div().px(px(8.)).pb(px(8.)).text_size(px(12.5)).text_color(t.faint).child(text.into()).into_any_element()
    }

    fn tile(&self, i: usize, tile: &Tile, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let image = self.picture_of(&tile.piece);
        let carried = Carried { piece: tile.piece.clone(), name: tile.name.clone().into(), picture: image.clone() };
        let (piece, held) = (tile.piece.clone(), tile.piece.clone());
        let help = if tile.help.is_empty() {
            format!("{}. {}. Click or drag to place an instance.", tile.name, tile.note)
        } else {
            format!("{}. {}. {}", tile.name, tile.note, tile.help)
        };
        // Components are made for the page, so they are shown on its color.
        let back = self.page_color();
        let back = gpui::Rgba { r: back.r, g: back.g, b: back.b, a: back.a };
        ui::stop(div().id(("asset", i)))
            .debug_selector(|| format!("asset-{i}"))
            .w(px(width))
            .flex_none()
            .h_full()
            .p(px(4.))
            .flex()
            .flex_col()
            .rounded(px(10.))
            .cursor_pointer()
            .hover(|s| s.bg(t.hover))
            .tip(help)
            .child(div().h(px(68.)).flex().flex_none().items_center().justify_center().rounded(px(8.)).bg(back).child(picture(image, (width - 22., 54.))))
            .child(div().px(px(3.)).pt(px(4.)).truncate().text_size(px(12.5)).text_color(t.text).child(tile.name.clone()))
            .child(div().px(px(3.)).truncate().text_size(px(11.5)).text_color(t.faint).child(tile.note.clone()))
            .on_drag(carried, |carried, _, _, cx| cx.new(|_| carried.clone()))
            .on_click(cx.listener(move |this, _, _, cx| this.place_piece(&piece, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    this.asset_menu_for(held.clone(), e.position, cx);
                }),
            )
            .into_any_element()
    }

    pub fn picture_of(&self, piece: &Piece) -> Option<Arc<RenderImage>> {
        self.shelf.images.get(piece).map(|(_, image)| image.clone())
    }

    /// Puts an instance on the page, in the middle of what is seen of it.
    pub fn place_piece(&mut self, piece: &Piece, cx: &mut Context<Self>) {
        if let Piece::Block(id) = piece {
            return self.add_block(id, cx);
        }
        self.settle(cx);
        let (at, page) = (self.middle(), self.ed.page());
        let lib = self.library_of(piece);
        let made = self.ed.one_step(|ed| {
            let id = match (piece, &lib) {
                (Piece::Own(id), _) => ed.create_instance(*id, page, at)?,
                (Piece::Library { key, .. }, Some(lib)) => {
                    let id = ed.insert_library_component(lib, key, at)?;
                    // A frame in the middle of the view was not chosen, so it does not take the instance in.
                    if ed.doc.get(id).is_some_and(|n| n.parent != Some(page)) {
                        ed.move_to(&[id], page, usize::MAX)?;
                    }
                    id
                }
                _ => return Err(vouy_design_core::EditError::invalid("The file of this library was not read yet.")),
            };
            if let Some(b) = ed.bounds(id) {
                ed.nudge(&[id], (at.x - b.x - b.w / 2.).round(), (at.y - b.y - b.h / 2.).round())?;
            }
            Ok(id)
        });
        self.check(made, cx);
    }

    /// Puts an instance where it was dropped: into the frame there, and between its layers in an auto layout.
    pub fn drop_component(&mut self, carried: &Carried, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.shelf.landing = None;
        self.settle(cx);
        // The frame under the pointer would stay marked until the pointer moves.
        self.hover = None;
        self.hover_changed(cx);
        let p = self.to_page(at);
        if let Piece::Block(id) = carried.piece {
            return self.drop_block(id, p, cx);
        }
        let made = match (&carried.piece, self.library_of(&carried.piece)) {
            (Piece::Own(id), _) => self.ed.insert_component(*id, p),
            (Piece::Library { key, .. }, Some(lib)) => self.ed.insert_library_component(&lib, key, p),
            _ => return,
        };
        self.check(made, cx);
    }

    fn asset_menu_for(&mut self, piece: Piece, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Piece::Own(id) = piece else { return };
        self.settle(cx);
        self.menu = Some((Menu::Asset(id), at));
        cx.notify();
    }

    /// What can be done with one component of the document.
    pub fn asset_menu(&mut self, id: NodeId, cx: &mut Context<Self>) -> AnyElement {
        let page = self.ed.doc.page_of(id).filter(|p| self.ed.doc.pages.contains(p));
        let chosen = self.ed.editable_selection();
        let instances: Vec<NodeId> = chosen.into_iter().filter(|i| self.ed.doc.get(*i).is_some_and(|n| matches!(n.kind, NodeKind::Instance { .. }))).collect();
        let mut used = Vec::new();
        self.ed.doc.walk(self.ed.page(), |n, _| {
            let shows = instance_component(n).is_some_and(|c| c == id || variant_set(&self.ed.doc, c) == Some(id));
            used.extend((shows && is_top_instance(n)).then_some(n.id));
        });
        let swap = !instances.is_empty();
        let row = |name: &'static str, label: &'static str, on: bool, cx: &mut Context<Self>| {
            ui::menu_row(name, label, None, false, on, cx).debug_selector(move || name.into())
        };
        div()
            .flex()
            .flex_col()
            .child(row("asset-place", "Place an instance", true, cx).on_click(cx.listener(move |this, _, _, cx| {
                this.menu = None;
                this.place_piece(&Piece::Own(id), cx);
            })))
            .child(row("asset-main", "Go to the main component", page.is_some(), cx).when_some(page, |d, page| {
                d.on_click(cx.listener(move |this, _, _, cx| {
                    this.menu = None;
                    this.go_to_layer(page, id, cx);
                }))
            }))
            .child(row("asset-uses", "Select the instances on this page", !used.is_empty(), cx).when(!used.is_empty(), |d| {
                d.on_click(cx.listener(move |this, _, _, cx| {
                    this.menu = None;
                    this.ed.select(used.clone());
                    let area = this.ed.selection_bounds();
                    this.fly_to(area, cx);
                    cx.notify();
                }))
            }))
            .child(row("asset-swap", "Use it in the selected instances", swap, cx).when(swap, |d| {
                d.on_click(cx.listener(move |this, _, _, cx| {
                    this.menu = None;
                    let done = this.ed.one_step(|ed| instances.iter().try_for_each(|i| ed.swap_instance(*i, id)));
                    this.check(done, cx);
                }))
            }))
            .into_any_element()
    }

    /// Shows the page of a layer, selects the layer and moves the view to it.
    pub fn go_to_layer(&mut self, page: NodeId, id: NodeId, cx: &mut Context<Self>) {
        self.ai_let_go();
        self.go_to_page(page, cx);
        self.fit_pending = false;
        self.ed.select([id]);
        let area = self.ed.selection_bounds();
        self.fly_to(area, cx);
        cx.notify();
    }

    /// Draws the components again when the document or a library changed. The work is done on another thread.
    pub fn draw_pictures(&mut self, cx: &mut Context<Self>) {
        for image in std::mem::take(&mut self.shelf.old_images) {
            cx.drop_image(image, None);
        }
        let state = (self.ed.state(), self.shelf.read);
        if self.shelf.busy || self.ed.is_live() || self.shelf.drawn == Some(state) {
            return;
        }
        self.shelf.busy = true;
        let mut jobs: Vec<(Piece, ThumbnailJob)> = Vec::new();
        for info in self.assets().iter() {
            jobs.extend(ThumbnailJob::new(&self.ed.doc, info.id, PICTURE).map(|job| (Piece::Own(info.id), job)));
        }
        for (id, shown) in &self.shelf.libraries {
            let Some(lib) = shown.library() else { continue };
            for c in lib.components() {
                jobs.extend(ThumbnailJob::new(lib.document(), c.id, PICTURE).map(|job| (Piece::Library { id: id.clone(), key: c.key }, job)));
            }
        }
        let (cache, serial) = (self.shelf.cache.clone(), self.file.serial);
        cx.spawn(async move |this, cx| {
            let work = cx.background_executor().spawn(async move {
                crate::thumbs::with_room(move || jobs.into_iter().filter_map(|(piece, job)| Some((piece, job.run(&cache)?))).collect::<Vec<_>>())
            });
            let made = work.await.unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                if this.file.serial != serial {
                    return;
                }
                this.shelf.busy = false;
                this.shelf.drawn = Some(state);
                let mut old = std::mem::take(&mut this.shelf.images);
                for (piece, thumb) in made {
                    match old.remove(&piece) {
                        Some((before, image)) if Arc::ptr_eq(&before, &thumb) => {
                            this.shelf.images.insert(piece, (thumb, image));
                        }
                        gone => {
                            this.shelf.old_images.extend(gone.map(|(_, image)| image));
                            let picture = image::RgbaImage::from_raw(thumb.width, thumb.height, thumb.rgba.clone());
                            if let Some(image) = picture.map(with_edge).and_then(crate::thumbs::upload) {
                                this.shelf.images.insert(piece, (thumb, image));
                            }
                        }
                    }
                }
                this.shelf.old_images.extend(old.into_values().map(|(_, image)| image));
                cx.notify();
            });
        })
        .detach();
    }

    /// The names of the components for the command palette.
    pub fn piece_names(&mut self) -> Vec<(Piece, String, String)> {
        let (own, libraries) = self.pieces();
        let own = own.into_iter().map(|t| (t.piece.clone(), t.path(), "Place component".to_string()));
        let theirs = libraries.into_iter().flat_map(|(_, name, tiles)| tiles.into_iter().map(move |t| (t.piece.clone(), t.path(), format!("From {name}"))));
        let blocks = vouy_design_core::blocks::all().iter().map(|b| (Piece::Block(b.id), b.name.to_string(), "Add block".to_string()));
        own.chain(theirs).chain(blocks).collect()
    }

    /// The page point a component would be dropped at, unless a panel is there.
    pub fn over_canvas(&self, at: Point<Pixels>) -> Option<Vec2> {
        let p = self.to_local(at);
        self.free().contains(p).then(|| self.to_page(at))
    }
}
