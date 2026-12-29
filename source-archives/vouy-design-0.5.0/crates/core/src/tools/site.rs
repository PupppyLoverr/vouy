//! `design_site`: the pages of a website, what layers are on them, and the files.

use serde_json::{Value, json};
use vds_doc::{SiteHover, SiteNarrow, SitePage, SiteReveal, SiteTag};

use super::extra::{float, text};
use super::operation::{Actions, Applied, Finder, ids_schema, one_of, range, target_schema};
use super::scope::{self, Workspace};
use super::site_data;
use super::{ToolError, look::number};
use crate::editor::{EditError, EditResult, Editor};
use crate::ops::prototype::MAX_URL;
use crate::site::{self, Block, SiteChange, SiteLink};

pub const ACTIONS: &Actions = &[
    ("settings", &[], &["name", "address", "language", "stack_at", "tablet_at", "icon"]),
    ("page", &["id"], &["slug", "title", "description", "language", "share", "tablet", "phone", "noindex", "translation_of"]),
    ("remove_page", &["id"], &[]),
    ("new_page", &[], &["name", "mode"]),
    ("translate", &["id", "language"], &[]),
    ("add_section", &["id", "section"], &["index"]),
    ("link", &["ids"], &["to_page", "to_layer", "url", "contact"]),
    ("collection", &["collection"], &["source", "slug", "template"]),
    ("read_again", &["collection"], &[]),
    ("remove_collection", &["collection"], &[]),
    ("entries", &["ids"], &["collection", "sort", "descending", "limit"]),
    ("bind", &["ids"], &["text_field", "picture_field", "link_field"]),
    ("form", &["id"], &["send_to", "method"]),
    ("field", &["id"], FIELD),
    ("add_field", &["id", "label"], FIELD),
    ("layer", &["ids"], &["tag", "alt", "reveal", "hover", "press", "marquee", "parallax", "narrow", "tags", "search", "filters", "per_page", "zoom"]),
];
const FIELD: &[&str] = &["kind", "label", "required", "placeholder", "options"];
pub const READS: &Actions = &[("list", &[], &[]), ("check", &[], &[]), ("report", &[], &[]), ("export", &["to"], &["overwrite"])];

/// The endings of everything that a site is made of.
const FILES: &[&str] = &["html", "css", "js", "xml", "txt", "png", "jpg", "gif", "webp", "svg", "woff", "ttf"];

const TAGS: [(&str, SiteTag); 14] = [
    ("auto", SiteTag::Auto),
    ("div", SiteTag::Div),
    ("header", SiteTag::Header),
    ("nav", SiteTag::Nav),
    ("section", SiteTag::Section),
    ("article", SiteTag::Article),
    ("aside", SiteTag::Aside),
    ("footer", SiteTag::Footer),
    ("list", SiteTag::List),
    ("button", SiteTag::Button),
    ("h1", SiteTag::H1),
    ("h2", SiteTag::H2),
    ("h3", SiteTag::H3),
    ("p", SiteTag::P),
];
const REVEALS: [(&str, SiteReveal); 11] = [
    ("none", SiteReveal::None),
    ("fade", SiteReveal::Fade),
    ("rise", SiteReveal::Rise),
    ("scale", SiteReveal::Scale),
    ("slide", SiteReveal::Slide),
    ("blur", SiteReveal::Blur),
    ("drop", SiteReveal::Drop),
    ("slide_left", SiteReveal::SlideLeft),
    ("shrink", SiteReveal::Shrink),
    ("wipe", SiteReveal::Wipe),
    ("flip", SiteReveal::Flip),
];
const HOVERS: [(&str, SiteHover); 7] = [
    ("none", SiteHover::None),
    ("lift", SiteHover::Lift),
    ("grow", SiteHover::Grow),
    ("dim", SiteHover::Dim),
    ("shadow", SiteHover::Shadow),
    ("brighten", SiteHover::Brighten),
    ("tilt", SiteHover::Tilt),
];
const NARROWS: [(&str, SiteNarrow); 9] = [
    ("auto", SiteNarrow::Auto),
    ("stack", SiteNarrow::Stack),
    ("reverse", SiteNarrow::Reverse),
    ("wrap", SiteNarrow::Wrap),
    ("pairs", SiteNarrow::Pairs),
    ("scroll", SiteNarrow::Scroll),
    ("keep", SiteNarrow::Keep),
    ("menu", SiteNarrow::Menu),
    ("hide", SiteNarrow::Hide),
];

pub(super) fn names<T>(list: &[(&'static str, T)]) -> Vec<&'static str> {
    list.iter().map(|x| x.0).collect()
}

fn named<T: Copy>(list: &[(&'static str, T)], args: &Value, key: &str) -> Option<T> {
    list.iter().find(|x| args[key] == x.0).map(|x| x.1)
}

fn name_of<T: PartialEq>(list: &[(&'static str, T)], value: &T) -> &'static str {
    list.iter().find(|x| x.1 == *value).map_or("", |x| x.0)
}

pub fn fields() -> Value {
    let words = |max: usize, what: &str| json!({"type": "string", "maxLength": max, "description": what});
    let mut out = json!({
        "action": "Frames are pages. list shows them, check says what is missing, export writes HTML, one style sheet, pictures and fonts into a folder. \
                   link and layer change layers. Without pages of its own, a site has one for every frame on the first page",
        "name": words(site::MAX_TITLE, "Name of the site. For new_page, the name of its frame"),
        "mode": one_of(&site::Mode::ALL.map(|m| m.1), "For new_page: the kind of site it starts. page if not given"),
        "section": one_of(&Block::ALL.map(|b| b.1), "A section with words to replace, made of plain layers with auto layout"),
        "index": {"type": "integer", "minimum": 0, "maximum": 10000, "description": "Place among the layers of the page. At the end, above a footer, without it"},
        "address": words(MAX_URL, "Where the site will be, such as https://example.com. Needed for a sitemap and for pictures in links"),
        "language": words(20, "Language of the site or the page, such as en"),
        "stack_at": range(f64::from(*site::NARROW_RANGE.start()), f64::from(*site::NARROW_RANGE.end()), "At this width and below, rows stack. 640 if never set"),
        "icon": target_schema("The layer for the icon of the site"),
        "id": target_schema("The frame of the page"),
        "slug": words(200, "Address below that of the site, such as about or blog/first. Empty for the start page. For a collection, what is in front of the entries"),
        "title": words(site::MAX_TITLE, "Title in the tab and in search results"),
        "description": words(site::MAX_DESCRIPTION, "One or two sentences for search results"),
        "share": target_schema("The layer that is drawn for links to this page in other apps"),
        "tablet": target_schema("The frame with this page for tablets"),
        "phone": target_schema("The frame with this page for phones"),
        "ids": ids_schema(),
        "to_page": target_schema("The frame of the page that a click opens"),
        "to_layer": target_schema("The layer on the same page that a click scrolls to"),
        "url": words(MAX_URL, "A web address, http or https. It opens in a new tab"),
        "contact": words(300, "mailto: with an address, or tel: with a number"),
        "tag": one_of(&names(&TAGS), "The HTML element. auto finds it from the name, the place and the size"),
        "alt": words(site::MAX_ALT, "What a picture shows, for people who do not see it. Empty for decoration"),
        "reveal": one_of(&names(&REVEALS), "How the layer comes in when it is scrolled to"),
        "hover": one_of(&names(&HOVERS), "What the layer does under the pointer"),
        "press": {"type": "boolean", "description": "Gets a little smaller while it is pressed"},
        "marquee": range(0., 600., "Seconds for one round of a row that keeps moving. 0 stops it"),
        "parallax": range(-1., 1., "How far the layer moves against the page while it scrolls. 0 stops it"),
        "narrow": one_of(&names(&NARROWS), "What a row does on a narrow screen. menu puts links behind a button, hide leaves the layer out"),
        "to": {"type": "string", "minLength": 1, "maxLength": 4096, "description": "For export: the folder. It is made if it does not exist"},
        "overwrite": {"type": "boolean", "description": "For export: replace files that exist"}
    });
    let modes = json!({
        "tablet_at": range(f64::from(*site::TABLET_RANGE.start()), f64::from(*site::TABLET_RANGE.end()), "At this width and below, the tablet style applies. 900 if never set"),
        "noindex": {"type": "boolean", "description": "Asks search engines to leave the page out"},
        "translation_of": target_schema("The frame of the page that this one is a translation of"),
        "tags": words(400, "Words with commas between them that filters show the layer by"),
        "search": {"type": "boolean", "description": "A box that searches the layers directly in this one"},
        "filters": {"type": "boolean", "description": "A button for each tag of the layers directly in this one"},
        "per_page": range(0., 200., "How many layers directly in this one are seen at once. 0 shows all"),
        "zoom": {"type": "boolean", "description": "A picture opens larger when it is clicked"}
    });
    if let Some(out) = out.as_object_mut() {
        for more in [modes, site_data::fields()] {
            if let Value::Object(more) = more {
                out.extend(more);
            }
        }
    }
    out
}

pub fn apply(e: &mut Editor, args: &Value, find: &Finder) -> EditResult<Applied> {
    let layer = |e: &Editor, key: &str| args.get(key).map(|_| find.node_in(e, args, key)).transpose();
    let word = |key: &str, old: String| args[key].as_str().map_or(old, String::from);
    match text(args, "action") {
        "settings" => {
            let old = e.site().clone();
            let narrow = float(args, "stack_at").map_or(old.narrow, |v| v as u16);
            let icon = layer(e, "icon")?.or(old.icon);
            let tablet = float(args, "tablet_at").map_or(old.tablet, |v| v as u16);
            let new = vds_doc::SiteSettings {
                name: word("name", old.name),
                address: word("address", old.address),
                language: word("language", old.language),
                icon,
                narrow,
                tablet,
                ..old
            };
            e.set_site(new)?;
            Ok(Applied::default())
        }
        "page" => {
            let id = find.node_in(e, args, "id")?;
            let known = site::pages(&e.doc).into_iter().find(|p| p.frame == id).map(|p| p.page);
            let new = known.is_none();
            let old = known.unwrap_or_default();
            let slug = match args["slug"].as_str() {
                Some(s) => s.to_string(),
                None if new => return Err(EditError::invalid("A new page needs a \"slug\".")),
                None => old.slug,
            };
            let page = SitePage {
                slug,
                title: word("title", old.title),
                description: word("description", old.description),
                language: word("language", old.language),
                share: layer(e, "share")?.or(old.share),
                tablet: layer(e, "tablet")?.or(old.tablet),
                phone: layer(e, "phone")?.or(old.phone),
                noindex: args["noindex"].as_bool().unwrap_or(old.noindex),
                translation_of: layer(e, "translation_of")?.or(old.translation_of),
            };
            e.set_site_page(id, Some(page))?;
            Ok(Applied::of(vec![id]))
        }
        "new_page" => {
            let mode = site::Mode::ALL.iter().find(|m| args["mode"] == m.1).map_or(site::Mode::Page, |m| m.0);
            let name = args["name"].as_str().unwrap_or(if mode == site::Mode::Page { "Home" } else { "" });
            Ok(Applied::of(vec![e.add_site_mode(mode, name)?]))
        }
        "translate" => {
            let id = find.node_in(e, args, "id")?;
            Ok(Applied::of(vec![e.add_site_translation(id, text(args, "language"))?]))
        }
        "add_section" => {
            let id = find.node_in(e, args, "id")?;
            let block = Block::ALL.iter().find(|b| args["section"] == b.1).ok_or_else(|| EditError::invalid("There is no section with this name."))?;
            Ok(Applied::of(vec![e.add_site_block(id, block.0, args["index"].as_u64().map(|i| i as usize))?]))
        }
        "remove_page" => {
            let id = find.node_in(e, args, "id")?;
            e.set_site_page(id, None)?;
            Ok(Applied::of(vec![id]))
        }
        "link" => {
            let ids = find.layers(e, args)?;
            let mut links = Vec::new();
            links.extend(layer(e, "to_page")?.map(SiteLink::Page));
            links.extend(layer(e, "to_layer")?.map(SiteLink::Layer));
            links.extend(args["url"].as_str().map(|u| SiteLink::Web(u.into())));
            links.extend(args["contact"].as_str().map(|u| SiteLink::Contact(u.into())));
            if links.len() > 1 {
                return Err(EditError::invalid("Give only one of \"to_page\", \"to_layer\", \"url\" and \"contact\", or none to remove the link."));
            }
            ids.iter().try_for_each(|id| e.set_site_link(*id, links.first().cloned()))?;
            Ok(Applied::of(ids))
        }
        "remove_collection" | "entries" | "bind" | "form" | "field" | "add_field" => site_data::apply(e, args, find),
        _ => {
            let ids = find.layers(e, args)?;
            let change = SiteChange {
                tag: named(&TAGS, args, "tag"),
                alt: args["alt"].as_str().map(|a| Some(a.into())),
                reveal: named(&REVEALS, args, "reveal"),
                hover: named(&HOVERS, args, "hover"),
                press: args["press"].as_bool(),
                marquee: float(args, "marquee"),
                parallax: float(args, "parallax"),
                narrow: named(&NARROWS, args, "narrow"),
                tags: args["tags"].as_str().map(String::from),
                search: args["search"].as_bool(),
                filters: args["filters"].as_bool(),
                per_page: float(args, "per_page").map(|v| v as u16),
                zoom: args["zoom"].as_bool(),
            };
            if change == SiteChange::default() {
                return Err(EditError::invalid("Give at least one thing to change, such as \"tag\" or \"alt\"."));
            }
            e.change_site(&ids, &change)?;
            Ok(Applied::of(ids))
        }
    }
}

fn problems(e: &Editor) -> Vec<Value> {
    site::problems(&e.doc).into_iter().take(200).map(|p| json!({"id": p.layer.map(|l| l.0), "problem": p.text})).collect()
}

fn link(l: &SiteLink) -> Value {
    match l {
        SiteLink::Page(id) => json!({"to_page": id.0}),
        SiteLink::Layer(id) => json!({"to_layer": id.0}),
        SiteLink::Web(url) => json!({"url": url}),
        SiteLink::Contact(to) => json!({"contact": to}),
    }
}

/// What a layer is on the site, as far as somebody chose it.
fn chosen(e: &Editor, id: vds_doc::NodeId) -> Option<Value> {
    let p = site::props_of(&e.doc, id);
    let mut out = serde_json::Map::new();
    let mut put = |key: &str, on: bool, v: Value| {
        if on {
            out.insert(key.into(), v);
        }
    };
    put("tag", p.tag != SiteTag::Auto, json!(name_of(&TAGS, &p.tag)));
    put("alt", p.alt.is_some(), json!(p.alt));
    put("reveal", p.reveal != SiteReveal::None, json!(name_of(&REVEALS, &p.reveal)));
    put("hover", p.hover != SiteHover::None, json!(name_of(&HOVERS, &p.hover)));
    put("press", p.press, json!(true));
    put("marquee", p.marquee != 0., json!(number(p.marquee)));
    put("parallax", p.parallax != 0., json!(number(p.parallax)));
    put("narrow", p.narrow != SiteNarrow::Auto, json!(name_of(&NARROWS, &p.narrow)));
    put("tags", !p.tags.is_empty(), json!(p.tags));
    put("search", p.search, json!(true));
    put("filters", p.filters, json!(true));
    put("per_page", p.per_page > 0, json!(p.per_page));
    put("zoom", p.zoom, json!(true));
    site_data::chosen(&p, &mut out);
    if let Some(l) = site::link_of(&e.doc, id) {
        out.insert("link".into(), link(&l));
    }
    if out.is_empty() {
        return None;
    }
    out.insert("id".into(), json!(id.0));
    Some(out.into())
}

pub fn look(e: &Editor, args: &Value) -> EditResult<Value> {
    if text(args, "action") == "check" {
        return Ok(json!({"problems": problems(e)}));
    }
    if text(args, "action") == "report" {
        let r = site::report(&e.doc)?;
        return Ok(
            json!({"pages": r.weights.iter().map(|(p, b)| json!({"file": p, "bytes": b})).collect::<Vec<_>>(), "speed": r.speed, "accessibility": r.access}),
        );
    }
    let s = e.site();
    let mut layers = Vec::new();
    let pages: Vec<Value> = site::pages(&e.doc)
        .iter()
        .map(|p| {
            let id = |v: Option<vds_doc::NodeId>| v.map(|v| v.0);
            json!({"id": p.frame.0, "file": p.file(), "slug": p.page.slug, "title": p.page.title, "description": p.page.description,
                "language": p.page.language, "share": id(p.page.share), "tablet": id(p.page.tablet), "phone": id(p.page.phone)})
        })
        .collect();
    let templates = s.collections.iter().filter_map(|c| c.template);
    for frame in site::pages(&e.doc).iter().map(|p| p.frame).chain(templates) {
        e.doc.walk(frame, |n, _| layers.extend(chosen(e, n.id)));
    }
    let stack_at = if s.narrow == 0 { site::NARROW } else { s.narrow };
    let left_out = layers.len().saturating_sub(500);
    layers.truncate(500);
    let mut out = json!({"name": s.name, "address": s.address, "language": s.language, "stack_at": stack_at, "icon": s.icon.map(|i| i.0),
        "pages_chosen": s.chosen, "collections": site_data::collections(e), "pages": pages, "layers": layers});
    if left_out > 0 {
        out["layers_left_out"] = json!(left_out);
    }
    Ok(out)
}

/// Writes the files of the site into a folder of the workspace, or nothing when one is in the way.
pub fn export(e: &Editor, args: &Value, space: &Workspace) -> Result<Value, ToolError> {
    let made = site::export(&e.doc)?;
    let folder = text(args, "to").trim_end_matches('/');
    let overwrite = args["overwrite"] == true;
    let mut places = Vec::new();
    let order = site::in_order(&made);
    for f in &order {
        let path = format!("{folder}/{}", f.path);
        let place = space.place(&path, FILES)?;
        if place.symlink_metadata().is_ok() && !overwrite {
            return Err(ToolError(format!("{path} already exists. Nothing was written. Set overwrite to true to replace it.")));
        }
        places.push((path, place));
    }
    let mut files = Vec::new();
    if let Some(root) = space.place(&format!("{folder}/x.html"), FILES)?.parent() {
        site::check_places(&made, root)?;
    }
    for (f, (path, place)) in order.iter().zip(places) {
        space.write(&path, FILES, &f.bytes, overwrite)?;
        files.push(json!({"path": scope::plain(&place), "bytes": f.bytes.len()}));
    }
    Ok(json!({"files": files, "problems": problems(e), "notes": made.notes}))
}
