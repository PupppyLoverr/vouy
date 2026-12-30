//! The files of the site: pages, one style sheet, pictures, drawings and fonts.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use vds_doc::{Document, Node, NodeId, NodeKind, Paint, PaintKind};
use vds_engine::edit::Edit;
use vds_export::{css_color, export_jpg, export_png, export_svg, font_family_css, is_vector_asset};

use super::build::{Builder, font_stack};
use super::flow;
use super::html::{self, El, Head, Kid};
use super::plan::{PagePlan, kebab, pages, title};
use super::{NARROW, fonts};
use crate::editor::{EditError, EditResult, Editor};
use crate::file::{FileError, write_atomic};
use crate::ops::prototype::{each_action, prototype_of};

const BASE: &str = include_str!("base.css");
/// For search, filters, larger pictures, lists of headings and translations, only where a site has them.
const EXTRAS: &str = include_str!("extras.css");
/// Pages without a chosen picture for links get one made of their top, up to this many.
const SHARED: usize = 20;
/// Wider pictures are made smaller.
const MAX_WIDTH: u32 = 2400;
const HEAVY: usize = 600_000;
/// Pictures of more bytes than this also get narrower copies of these widths.
const SMALL: usize = 60_000;
const WIDTHS: [u32; 2] = [640, 1280];
const MAX_BYTES: usize = 300_000_000;

/// One file, with its path below the folder of the site.
pub struct File {
    pub path: String,
    pub bytes: Vec<u8>,
}

pub struct Site {
    pub files: Vec<File>,
    pub pages: usize,
    /// What differs from the design, in sentences.
    pub notes: Vec<String>,
}

/// The pictures and drawings of the site, each once.
#[derive(Default)]
pub struct Assets<'a> {
    files: BTreeMap<String, Vec<u8>>,
    known: HashMap<[u8; 32], String>,
    pictures: HashMap<(String, String), Option<String>>,
    bytes: usize,
    narrower: HashMap<String, Vec<(String, u32)>>,
    pub too_big: bool,
    kept: std::marker::PhantomData<&'a ()>,
}

impl Assets<'_> {
    pub fn add(&mut self, name: &str, ending: &str, bytes: Vec<u8>) -> String {
        let hash: [u8; 32] = Sha256::digest(&bytes).into();
        if let Some(path) = self.known.get(&hash) {
            return path.clone();
        }
        self.bytes += bytes.len();
        self.too_big |= self.bytes > MAX_BYTES;
        let base = match kebab(name) {
            s if s.is_empty() => "picture".to_string(),
            s => s,
        };
        let mut path = format!("assets/{base}.{ending}");
        let mut at = 2;
        while self.files.contains_key(&path) {
            path = format!("assets/{base}-{at}.{ending}");
            at += 1;
        }
        self.known.insert(hash, path.clone());
        self.files.insert(path.clone(), if self.too_big { Vec::new() } else { bytes });
        path
    }

    /// The file for the picture of a fill.
    pub fn picture(&mut self, doc: &Document, n: &Node, p: &Paint) -> Option<String> {
        let PaintKind::Image { image_ref, props, .. } = &p.kind else { return None };
        let plain = props.is_default();
        let key = if plain { (image_ref.clone(), String::new()) } else { (image_ref.clone(), format!("{props:?} {:?}", n.size)) };
        if let Some(known) = self.pictures.get(&key) {
            return known.clone();
        }
        let data = doc.images.get(image_ref)?;
        // A crop, a turn or changed colours are worked into the picture.
        let made = if plain { for_the_web(data) } else { drawn(doc, n, p).and_then(|b| for_the_web(&b)) };
        let path = made.map(|(bytes, ending)| self.add(&n.name, ending, bytes));
        self.pictures.insert(key, path.clone());
        path
    }

    /// Narrower copies of a large picture, for small screens, with the whole one last. Empty when none is needed.
    pub fn smaller(&mut self, doc: &Document, p: &Paint) -> Vec<(String, u32)> {
        let PaintKind::Image { image_ref, props, .. } = &p.kind else { return Vec::new() };
        if !props.is_default() {
            return Vec::new();
        }
        let Some(whole) = self.pictures.get(&(image_ref.clone(), String::new())).cloned().flatten() else { return Vec::new() };
        if let Some(known) = self.narrower.get(image_ref) {
            return known.clone();
        }
        let Some(data) = doc.images.get(image_ref).filter(|d| d.len() > SMALL) else { return Vec::new() };
        let Ok(img) = image::load_from_memory(data) else { return Vec::new() };
        let full = img.width().min(MAX_WIDTH);
        let mut out = Vec::new();
        for width in WIDTHS.into_iter().filter(|w| w * 5 < full * 4) {
            let small = img.resize(width, u32::MAX, image::imageops::FilterType::Lanczos3);
            let clear = small.color().has_alpha();
            let mut bytes = std::io::Cursor::new(Vec::new());
            let made = match clear {
                true => small.write_to(&mut bytes, image::ImageFormat::Png),
                false => small.to_rgb8().write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 82)),
            };
            if made.is_ok() {
                let name = whole.trim_start_matches("assets/").rsplit_once('.').map_or("picture", |n| n.0).to_string();
                out.push((self.add(&format!("{name} {width}"), if clear { "png" } else { "jpg" }, bytes.into_inner()), width));
            }
        }
        if !out.is_empty() {
            out.push((whole, full));
        }
        self.narrower.insert(image_ref.clone(), out.clone());
        out
    }

    /// The file for a picture of the document that no layer shows.
    pub fn stored(&mut self, doc: &Document, key: &str, path: &str) -> Option<String> {
        let at = (key.to_string(), "text".to_string());
        if let Some(known) = self.pictures.get(&at) {
            return known.clone();
        }
        let name = path.rsplit('/').next().and_then(|n| n.rsplit_once('.')).map_or("picture", |n| n.0);
        let made = for_the_web(doc.images.get(key)?).map(|(bytes, ending)| self.add(name, ending, bytes));
        self.pictures.insert(at, made.clone());
        made
    }

    /// The file for a shape, and another one where it differs in the dark.
    pub fn drawing(&mut self, doc: &Document, dark: Option<&Document>, n: &Node) -> (String, Option<String>) {
        let svg = |doc: &Document| export_svg(doc, n.id, &Default::default());
        let light = svg(doc);
        let other = dark.map(svg).filter(|d| *d != light);
        let path = self.add(&n.name, "svg", light.into_bytes());
        let other = other.map(|d| self.add(&format!("{} dark", n.name), "svg", d.into_bytes()));
        (path, other)
    }
}

/// A picture as a browser takes it: smaller when it is far larger than any window shows.
fn for_the_web(data: &[u8]) -> Option<(Vec<u8>, &'static str)> {
    use image::ImageFormat::{Gif, Jpeg, Png, WebP};
    let format = image::guess_format(data).ok()?;
    let ending = match format {
        Png => "png",
        Jpeg => "jpg",
        Gif => "gif",
        WebP => "webp",
        _ => return None,
    };
    let (w, _) = image::ImageReader::with_format(std::io::Cursor::new(data), format).into_dimensions().ok()?;
    if !matches!(format, Png | Jpeg) || (w <= MAX_WIDTH && data.len() <= HEAVY) {
        return Some((data.to_vec(), ending));
    }
    let Ok(img) = image::load_from_memory_with_format(data, format) else { return Some((data.to_vec(), ending)) };
    let img = if w > MAX_WIDTH { img.resize(MAX_WIDTH, u32::MAX, image::imageops::FilterType::Lanczos3) } else { img };
    let clear = img.color().has_alpha() && img.to_rgba8().pixels().any(|p| p.0[3] < 255);
    let mut out = std::io::Cursor::new(Vec::new());
    let (made, ending) = match clear {
        true => (img.write_to(&mut out, Png), "png"),
        false => (img.to_rgb8().write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 84)), "jpg"),
    };
    // The WebP encoder here is lossless, so it only competes with PNG.
    if ending == "png" && made.is_ok() {
        let mut webp = std::io::Cursor::new(Vec::new());
        if img.to_rgba8().write_to(&mut webp, WebP).is_ok() && webp.get_ref().len() < out.get_ref().len().min(data.len()) {
            return Some((webp.into_inner(), "webp"));
        }
    }
    match made.is_ok() && (out.get_ref().len() < data.len() || w > MAX_WIDTH) {
        true => Some((out.into_inner(), ending)),
        false => Some((data.to_vec(), if format == Png { "png" } else { "jpg" })),
    }
}

/// A picture as the app draws it, without corners and effects.
fn drawn(doc: &Document, n: &Node, p: &Paint) -> Option<Vec<u8>> {
    let mut one = Document::new("picture");
    let page = one.add_page("Page");
    if let PaintKind::Image { image_ref, .. } = &p.kind {
        one.images.insert(image_ref.clone(), doc.images.get(image_ref)?.clone());
    }
    let id = one.alloc_id();
    let mut m = Node::rectangle(id, vds_doc::Rect::new(0., 0., n.size.x, n.size.y));
    m.fills = vec![Paint { opacity: 1., ..p.clone() }];
    one.insert(page, m).ok()?;
    let scale = 2f32.min(MAX_WIDTH as f32 / n.size.x.max(1.)).min(8000. / n.size.y.max(1.));
    Some(export_png(&one, id, scale)).filter(|b| !b.is_empty())
}

/// A collection with a mode for the dark, or one for the light when it is dark by itself.
struct Dark {
    collection: String,
    mode: String,
    scheme: &'static str,
}

fn dark_modes(doc: &Document) -> Vec<Dark> {
    let has = |name: &str, word: &str| name.to_lowercase().contains(word);
    let mode = |c: &vds_doc::VariableCollection| {
        let base = c.modes.iter().find(|m| m.id == c.default_mode)?;
        let (word, scheme) = if has(&base.name, "dark") { ("light", "light") } else { ("dark", "dark") };
        let other = c.modes.iter().find(|m| m.id != c.default_mode && has(&m.name, word))?;
        Some(Dark { collection: c.id.clone(), mode: other.id.clone(), scheme })
    };
    doc.variable_collections.values().filter_map(mode).collect()
}

/// Rules of the variables: selector and lines.
fn token_blocks(css: &str) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for line in css.lines() {
        if let Some(selector) = line.strip_suffix(" {") {
            out.push((selector.into(), Vec::new()));
        } else if let Some((_, lines)) = out.last_mut().filter(|_| line.trim_start().starts_with("--")) {
            lines.push(line.trim().into());
        }
    }
    out
}

fn property(line: &str) -> &str {
    line.split(':').next().unwrap_or_default()
}

/// The custom properties that the pages use, with the dark mode where the variables have one.
fn tokens(doc: &Document, used: &str, darks: &[Dark]) -> String {
    let mut blocks = token_blocks(&crate::ops::tokens_css(doc));
    let mut names: HashSet<String> = HashSet::new();
    let mut open: Vec<String> = vec![used.to_string()];
    while let Some(text) = open.pop() {
        for part in text.split("var(").skip(1) {
            let name = part.split([')', ',']).next().unwrap_or_default().trim().to_string();
            if names.insert(name.clone()) {
                open.extend(blocks.iter().flat_map(|b| &b.1).filter(|l| property(l) == name).cloned());
            }
        }
    }
    blocks.iter_mut().for_each(|b| b.1.retain(|l| names.contains(property(l))));
    let attributes = crate::ops::mode_attributes(doc);
    let mut out = String::new();
    let mut rule = |selector: &str, lines: &[String], media: Option<&str>| {
        if lines.is_empty() {
            return;
        }
        let pad = if media.is_some() { "  " } else { "" };
        let body: String = lines.iter().map(|l| format!("{pad}  {l}\n")).collect();
        match media {
            Some(m) => out.push_str(&format!("@media (prefers-color-scheme: {m}) {{\n  {selector} {{\n{body}  }}\n}}\n\n")),
            None => out.push_str(&format!("{selector} {{\n{body}}}\n\n")),
        }
    };
    let root: Vec<String> = blocks.iter().find(|b| b.0 == ":root").map(|b| b.1.clone()).unwrap_or_default();
    rule(":root", &root, None);
    for (collection, attribute, modes) in &attributes {
        let own = |mode: &String| blocks.iter().find(|b| b.0 == format!("[data-{attribute}=\"{mode}\"]")).map(|b| b.1.clone()).unwrap_or_default();
        if let Some(d) = darks.iter().find(|d| d.collection == *collection)
            && let Some((_, name)) = modes.iter().find(|m| m.0 == d.mode)
        {
            let lines = own(name);
            rule(":root", &lines, Some(d.scheme));
            let changed: HashSet<&str> = lines.iter().map(|l| property(l)).collect();
            let back: Vec<String> = root.iter().filter(|l| changed.contains(property(l))).cloned().collect();
            rule(&format!("[data-{attribute}=\"default\"]"), &back, None);
        }
        for (_, name) in modes {
            rule(&format!("[data-{attribute}=\"{name}\"]"), &own(name), None);
        }
    }
    out
}

/// Makes the site. Nothing is written.
pub fn export(doc: &Document) -> EditResult<Site> {
    let mut plans = pages(doc);
    if plans.is_empty() {
        return Err(EditError::invalid("The site has no page yet. Draw a frame, or add one to the site."));
    }
    if !plans.iter().any(|p| p.page.slug.is_empty()) {
        plans[0].page.slug.clear();
    }
    let mut copy = Editor::open(doc.clone());
    let texts = crate::ops::expand(&mut copy, &mut plans)?;
    let mut seen = HashSet::new();
    if let Some(p) = plans.iter().find(|p| !seen.insert(p.page.slug.clone())) {
        return Err(EditError::invalid(format!("Two pages have the address \"{}\". Change one of them.", p.file())));
    }
    let mut work = copy.doc;
    let mut frames: BTreeSet<NodeId> = plans.iter().flat_map(|p| [Some(p.frame), p.page.tablet, p.page.phone]).flatten().collect();
    // Frames that open over a page are on it too.
    let mut open: Vec<NodeId> = frames.iter().copied().collect();
    while let Some(id) = open.pop() {
        work.walk(id, |n, _| {
            for r in &prototype_of(&work, n.id).reactions {
                each_action(&r.actions, &mut |a| {
                    if let vds_doc::Action::OpenOverlay { dest, .. } = a
                        && frames.insert(*dest)
                    {
                        open.push(*dest);
                    }
                });
            }
        });
    }
    // Keys of a position count from the frame that the layer was drawn in.
    let still = work.clone();
    let mut nudges = flow::Nudges::new();
    for id in &frames {
        nudges.extend(flow::arrange(&mut work, *id));
    }
    let darks = dark_modes(&work);
    let dark_doc = (!darks.is_empty()).then(|| {
        let mut d = work.clone();
        for id in &frames {
            if let Some(n) = d.get_mut(*id) {
                darks.iter().for_each(|m| {
                    if !n.variables.modes.contains_key(&m.collection) {
                        n.variables.modes.insert(m.collection.clone(), m.mode.clone());
                    }
                });
            }
        }
        vds_engine::variables::settle(&mut d, &mut Edit::new());
        d
    });

    let used = fonts::used(&work, &frames);
    let mut b = Builder::new(&work, dark_doc.as_ref(), &nudges, &plans, Assets::default());
    b.font = fonts::usual(&used);
    for (id, (c, i)) in texts {
        let c = &doc.site.collections[c];
        b.bodies.insert(id, super::collections::value(c, &c.entries[i], super::collections::BODY).into());
        b.named.insert(id, c.pictures.clone());
    }
    let mut sends = Vec::new();
    let bodies: Vec<(El, bool)> = (0..plans.len())
        .map(|i| {
            let body = b.body(i);
            sends.push(b.sends.iter().cloned().collect::<Vec<_>>().join(" "));
            (body, b.closes)
        })
        .collect();

    let settings = &doc.site;
    let phone = if settings.narrow == 0 { NARROW } else { settings.narrow };
    let tablet = if settings.tablet == 0 { super::TABLET } else { settings.tablet }.max(phone);
    let icon = settings.icon.and_then(|id| square(&work, id)).map(|bytes| b.assets.add("icon", "png", bytes));
    let shares: Vec<Option<String>> = plans
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let wanted = !settings.address.is_empty() && (i < SHARED || p.page.share.is_some());
            wanted.then(|| share(&work, p)).flatten().map(|bytes| b.assets.add(&format!("share {}", p.page.slug), "jpg", bytes))
        })
        .collect();
    let (faces, font_notes) = fonts::faces(&used, &mut b.assets, fonts::characters(&work).as_ref());
    if b.assets.too_big {
        return Err(EditError::invalid("The pictures of this site are more than 300 MB. Use smaller ones."));
    }

    let rules = b.sheet.write(&still, tablet, phone);
    let base = BASE.replace("$FONT", &font_stack(&b.font)).replace("$TABLET", &tablet.to_string()).replace("$ABOVE_TABLET", &(tablet + 1).to_string());
    let base = base.replace("$PHONE", &phone.to_string()).replace("$ABOVE_PHONE", &(phone + 1).to_string());
    let tokens = tokens(&work, &rules, &darks);
    let scheme = match darks.is_empty() {
        true => String::new(),
        false => ":root {\n  color-scheme: light dark;\n}\n\n".into(),
    };
    let above = match b.above.get() {
        0. => String::new(),
        h => format!("html {{\n  scroll-padding-top: {}px;\n}}\n\n", h.ceil()),
    };
    let extras = if has_extras(doc) { EXTRAS } else { "" };
    let css = format!("{above}{faces}{scheme}{tokens}{base}{extras}\n{rules}");

    let mut files = Vec::new();
    let base_address = &settings.address;
    let language = |p: &PagePlan| [&p.page.language, &settings.language].into_iter().find(|l| !l.is_empty()).cloned().unwrap_or_else(|| "en".into());
    let address =
        |p: &PagePlan| (!base_address.is_empty()).then(|| if p.page.slug.is_empty() { base_address.clone() } else { format!("{base_address}{}", p.file()) });
    let color = |id: NodeId| match work.get(id)?.fills.iter().rfind(|p| p.visible)?.kind {
        PaintKind::Solid(c) => Some(css_color(&c, 1.)),
        _ => None,
    };
    let feeds = super::feed::feeds(doc);
    for (((p, (body, script)), share), sends) in plans.iter().zip(&bodies).zip(shares).zip(sends) {
        let head = Head {
            language: language(p),
            title: title(&work, p),
            description: p.page.description.clone(),
            address: address(p),
            share: share.filter(|_| !base_address.is_empty()).map(|s| format!("{base_address}{s}")),
            icon: icon.clone(),
            site: settings.name.clone(),
            color: color(p.frame).filter(|_| darks.is_empty()),
            dark: !darks.is_empty(),
            script: *script,
            up: "../".repeat(p.page.slug.matches('/').count()),
            sends,
            feeds: feeds.iter().map(|f| (f.title.clone(), f.path.clone())).collect(),
            noindex: p.page.noindex,
            alternates: versions(&plans, p).into_iter().filter_map(|v| Some((language(v), address(v)?))).collect(),
        };
        let mut body = body.clone();
        let others = versions(&plans, p);
        if !others.is_empty() {
            let mut nav = El::new("nav");
            nav.class = "languages".into();
            nav.attr("aria-label", "Language");
            for v in others {
                let code = language(v);
                let mut a = El::new("a");
                a.attr("href", head.up.clone() + &v.file());
                a.attr("hreflang", code.clone());
                if v.frame == p.frame {
                    a.attr("aria-current", "true");
                }
                a.kids = vec![Kid::Text(html::escape(&code.to_uppercase()))];
                nav.kids.push(Kid::El(a));
            }
            body.kids.push(Kid::El(nav));
        }
        files.push(File { path: p.file(), bytes: html::page(&head, &body).into_bytes() });
    }
    files.extend(feeds.into_iter().map(|f| File { path: f.path, bytes: f.text.into_bytes() }));
    if !plans.iter().any(|p| p.page.slug == "404") {
        files.push(File { path: "404.html".into(), bytes: missing(settings, icon.clone(), !darks.is_empty()).into_bytes() });
    }
    if bodies.iter().any(|b| b.1) {
        files.push(File { path: "site.js".into(), bytes: html::SCRIPT.as_bytes().to_vec() });
    }
    files.push(File { path: "site.css".into(), bytes: css.into_bytes() });
    let mut robots = String::from("User-agent: *\nAllow: /\n");
    let mut notes = Vec::new();
    if base_address.is_empty() {
        notes.push("There is no sitemap, because the site has no address yet.".into());
    } else {
        robots.push_str(&format!("\nSitemap: {base_address}sitemap.xml\n"));
        let urls: String = plans
            .iter()
            .filter(|p| p.page.slug != "404" && !p.page.noindex)
            .filter_map(address)
            .map(|a| format!("  <url><loc>{}</loc></url>\n", html::escape(&a)))
            .collect();
        let xml = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n{urls}</urlset>\n");
        files.push(File { path: "sitemap.xml".into(), bytes: xml.into_bytes() });
    }
    files.push(File { path: "robots.txt".into(), bytes: robots.into_bytes() });
    files.extend(b.assets.files.into_iter().map(|(path, bytes)| File { path, bytes }));
    notes.extend(font_notes);
    notes.extend(lost_motion(&still, &frames));
    Ok(Site { files, pages: plans.len(), notes })
}

/// Shapes are pictures on the page, so their colors can not change.
fn lost_motion(doc: &Document, frames: &BTreeSet<NodeId>) -> BTreeSet<String> {
    use vds_doc::motion::AnimProperty as P;
    let colors = [P::FillColor, P::StrokeColor, P::StrokeWeight, P::ShadowX, P::ShadowY, P::ShadowBlur, P::ShadowColor];
    let mut out = BTreeSet::new();
    for id in frames {
        doc.walk(*id, |n, _| {
            if n.visible && out.len() < 20 && colors.iter().any(|p| n.motion.animates(*p)) && is_vector_asset(doc, n.id) {
                out.insert(format!("The color animation of \"{}\" does not play on the website.", n.name));
            }
        });
    }
    out
}

/// The path of the site on its server, with a slash at the end.
fn root(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |a| a.1);
    rest.find('/').map_or("/", |i| &rest[i..])
}

fn missing(settings: &vds_doc::SiteSettings, icon: Option<String>, dark: bool) -> String {
    // A server shows this page at any address, so nothing on it is found from where it lies.
    let root = root(&settings.address);
    let mut body = El::new("body");
    body.class = "missing".into();
    let word = |tag: &'static str, s: &str| {
        let mut e = El::new(tag);
        e.kids = vec![Kid::Text(html::escape(s))];
        e
    };
    let mut main = El::new("main");
    let mut link = word("a", "Go to the start page");
    link.attr("href", root);
    main.kids = vec![Kid::El(word("h1", "Page not found")), Kid::El(word("p", "This page does not exist, or it has moved.")), Kid::El(link)];
    body.kids = vec![Kid::El(main)];
    let head = Head {
        language: if settings.language.is_empty() { "en".into() } else { settings.language.clone() },
        title: "Page not found".into(),
        description: String::new(),
        address: None,
        share: None,
        icon,
        site: settings.name.clone(),
        color: None,
        dark,
        script: false,
        up: root.into(),
        sends: String::new(),
        feeds: Vec::new(),
        noindex: true,
        alternates: Vec::new(),
    };
    html::page(&head, &body)
}

fn square(doc: &Document, id: NodeId) -> Option<Vec<u8>> {
    let n = doc.get(id)?;
    Some(export_png(doc, id, 256. / n.size.x.max(n.size.y).max(1.))).filter(|b| !b.is_empty())
}

/// The picture for links in other apps, 1200 wide: the chosen layer, or the top of the page.
fn share(doc: &Document, p: &PagePlan) -> Option<Vec<u8>> {
    let chosen = p.page.share.and_then(|id| doc.get(id)).filter(|n| !matches!(n.kind, NodeKind::Page { .. }));
    if let Some(n) = chosen {
        return Some(export_jpg(doc, n.id, (1200. / n.size.x.max(1.)).min(4000. / n.size.y.max(1.)), 85)).filter(|b| !b.is_empty());
    }
    let n = doc.get(p.frame)?;
    let scale = 1200. / n.size.x.max(1.);
    if n.size.y * scale > 6000. {
        return None;
    }
    let whole = image::load_from_memory(&export_jpg(doc, n.id, scale, 92)).ok()?;
    let top = whole.crop_imm(0, 0, whole.width(), whole.height().min(630)).to_rgb8();
    let mut out = Vec::new();
    top.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85)).ok()?;
    Some(out)
}

fn has_extras(doc: &Document) -> bool {
    let used = |n: &Node| {
        n.site.as_ref().is_some_and(|s| s.search || s.filters || s.zoom || s.per_page > 0 || s.page.as_ref().is_some_and(|p| p.translation_of.is_some()))
    };
    let listed = || doc.site.collections.iter().flat_map(|c| &c.entries).flat_map(|e| &e.values).any(|v| v.to_ascii_lowercase().contains("[toc]"));
    doc.nodes.values().any(used) || listed()
}

/// A page and its translations, the original first. Empty for a page that has none.
fn versions<'a>(plans: &'a [PagePlan], of: &PagePlan) -> Vec<&'a PagePlan> {
    let original = of.page.translation_of.filter(|id| plans.iter().any(|p| p.frame == *id)).unwrap_or(of.frame);
    let all: Vec<&PagePlan> = plans.iter().filter(|p| p.frame == original).chain(plans.iter().filter(|p| p.page.translation_of == Some(original))).collect();
    if all.len() > 1 { all } else { Vec::new() }
}

/// The files of the site that are in the folder already.
pub fn existing(site: &Site, folder: &Path) -> Vec<String> {
    site.files.iter().filter(|f| folder.join(&f.path).symlink_metadata().is_ok()).map(|f| f.path.clone()).collect()
}

/// The files in the order they are written: what pages need first, the start page last.
pub fn in_order(site: &Site) -> Vec<&File> {
    let mut out: Vec<&File> = site.files.iter().collect();
    out.sort_by_key(|f| (f.path.ends_with(".html"), f.path == "index.html", !f.path.starts_with("assets/")));
    out
}

/// Whether every file can be made or replaced, so that a site is never written half.
pub fn check_places(site: &Site, folder: &Path) -> Result<(), FileError> {
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let fail = |at: &Path, what: &str| {
        let name = at.strip_prefix(folder).unwrap_or(at).display().to_string();
        FileError::Invalid(format!("Nothing was written, because {what} named \"{name}\" is in the way in that folder."))
    };
    for f in &site.files {
        let mut at: PathBuf = folder.into();
        let parts: Vec<&str> = f.path.split('/').collect();
        for (i, part) in parts.iter().enumerate() {
            at.push(part);
            if !seen.insert(at.clone()) {
                continue;
            }
            let Ok(m) = at.symlink_metadata() else { continue };
            if m.file_type().is_symlink() {
                return Err(fail(&at, "a link"));
            }
            match (i + 1 < parts.len(), m.is_dir()) {
                (true, false) => return Err(fail(&at, "a file")),
                (false, true) => return Err(fail(&at, "a folder")),
                _ => {}
            }
        }
    }
    Ok(())
}

/// Writes the site into a folder, which is made when it does not exist. Other files in it stay.
pub fn write(site: &Site, folder: &Path, overwrite: bool) -> Result<(), FileError> {
    if !overwrite && !existing(site, folder).is_empty() {
        return Err(FileError::Exists);
    }
    check_places(site, folder)?;
    for f in in_order(site) {
        let mut at: PathBuf = folder.into();
        std::fs::create_dir_all(&at).map_err(FileError::write)?;
        let parts: Vec<&str> = f.path.split('/').collect();
        for (i, part) in parts.iter().enumerate() {
            at.push(part);
            // A link in the folder could lead anywhere.
            if at.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) {
                return Err(FileError::write(std::io::Error::other("a link stands in the way")));
            }
            if i + 1 < parts.len() {
                std::fs::create_dir_all(&at).map_err(FileError::write)?;
            }
        }
        write_atomic(&at, &f.bytes, overwrite)?;
    }
    Ok(())
}

/// The name of a font as CSS writes it.
pub(super) fn quoted(family: &str) -> String {
    font_family_css(family)
}
