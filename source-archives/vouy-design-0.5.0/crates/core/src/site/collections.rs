//! Collections: entries from a CSV file or a folder of Markdown files, and the layers that show them.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use vds_doc::{Document, NodeId, NodeKind, SiteBind, SiteCollection, SiteEntry, SiteList, SiteSettings};

use super::edit::{layer, props_of, put, short};
use super::plan::{Problem, clean_slug, kebab};
use super::{MAX_TITLE, prose};
use crate::editor::{EditError, EditResult, Editor};
use crate::ops::cells;
use crate::ops::prototype::screen_of;
use crate::tools::Workspace;

pub const MAX_ENTRIES: usize = 500;
pub const MAX_COLLECTIONS: usize = 20;
const MAX_FIELDS: usize = 40;
const MAX_VALUE: usize = 200_000;
const MAX_ALL: usize = 8 * 1024 * 1024;
const MAX_PICTURES: usize = 500;
const MAX_PICTURE_BYTES: usize = 100_000_000;
const MARKDOWN: &[&str] = &["md", "markdown"];
const IMAGES: &[&str] = &["png", "jpg", "jpeg"];
/// The field with the text below the head of a Markdown file.
pub const BODY: &str = "body";
/// Instead of a field, for a link: the page of the entry.
pub const PAGE: &str = "page";

/// What a source holds.
#[derive(Debug, Default)]
pub struct Found {
    pub fields: Vec<String>,
    pub entries: Vec<SiteEntry>,
    /// The files that the entries name.
    pub pictures: Vec<(String, Vec<u8>)>,
    /// What was left out, in sentences.
    pub notes: Vec<String>,
}

/// A source on another computer would open a connection.
fn is_local(source: &str) -> bool {
    let mut start = source.chars().take(2);
    !(start.next().is_some_and(|c| matches!(c, '/' | '\\')) && start.next().is_some_and(|c| matches!(c, '/' | '\\')))
}

/// Reads a CSV file or the Markdown files of a folder. Nothing outside of `space` is read. Also gives the full path.
pub fn read_entries(space: &Workspace, source: &str) -> EditResult<(String, Found)> {
    let said = |e: crate::tools::ToolError| EditError::invalid(e.to_string());
    let source = source.trim().trim_end_matches(['/', '\\']);
    if source.is_empty() || !is_local(source) {
        return Err(EditError::invalid("Give a CSV file or a folder with Markdown files on this computer."));
    }
    let is_table = source.to_ascii_lowercase().ends_with(".csv");
    let (place, base, mut found) = if is_table {
        let bytes = space.read(source, &["csv"], MAX_ALL).map_err(said)?;
        let text = String::from_utf8(bytes).map_err(|_| EditError::invalid("The CSV file is not UTF-8 text."))?;
        let base = source.rfind(['/', '\\']).map_or("", |i| &source[..=i]).to_string();
        (space.place(source, &["csv"]).map_err(said)?, base, table(&text)?)
    } else {
        let inside = space.place(&format!("{source}/x.md"), MARKDOWN).map_err(said)?;
        let folder = inside.parent().unwrap_or(&inside).to_path_buf();
        let list = std::fs::read_dir(&folder).map_err(|_| EditError::invalid("There is no such folder. Give a CSV file or a folder with Markdown files."))?;
        let mut names: Vec<String> = Vec::new();
        for name in list.take(20_000).filter_map(|f| f.ok()?.file_name().into_string().ok()) {
            let ending = name.rsplit_once('.').is_some_and(|(stem, e)| !stem.is_empty() && MARKDOWN.iter().any(|m| e.eq_ignore_ascii_case(m)));
            if ending && !name.starts_with('.') {
                names.push(name);
            }
        }
        names.sort();
        if names.len() > MAX_ENTRIES {
            return Err(EditError::invalid(format!("The folder has more than {MAX_ENTRIES} Markdown files.")));
        }
        let mut files = Vec::new();
        let mut size = 0;
        for name in names {
            let bytes = space.read(&format!("{source}/{name}"), MARKDOWN, MAX_ALL).map_err(said)?;
            size += bytes.len();
            if size > MAX_ALL {
                return Err(EditError::invalid("The entries hold more than 8 MB of text."));
            }
            let text = String::from_utf8(bytes).map_err(|_| EditError::invalid(format!("{name} is not UTF-8 text.")))?;
            files.push((name, text));
        }
        (folder, format!("{source}/"), markdown(&files)?)
    };
    let mut bytes = 0;
    for path in wanted(&found) {
        let short_path = path.trim_start_matches("./").trim_start_matches('/');
        let data = is_local(&path).then(|| space.read(&format!("{base}{short_path}"), IMAGES, crate::ops::MAX_IMAGE_BYTES).ok()).flatten();
        match data.filter(|d| crate::ops::check_image(d).is_ok()) {
            Some(d) if found.pictures.len() < MAX_PICTURES && bytes + d.len() <= MAX_PICTURE_BYTES => {
                bytes += d.len();
                found.pictures.push((path, d));
            }
            Some(_) => return Err(EditError::invalid(format!("The entries name more than {MAX_PICTURES} pictures or 100 MB of them."))),
            None if found.notes.len() < 20 => {
                found.notes.push(format!("The picture {} was not found next to the entries, or is no PNG or JPEG file.", short(&path, 200)))
            }
            None => {}
        }
    }
    Ok((crate::tools::plain_path(&place).display().to_string(), found))
}

/// The pictures that the entries name.
fn wanted(found: &Found) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for e in &found.entries {
        for (field, value) in found.fields.iter().zip(&e.values) {
            if field.eq_ignore_ascii_case(BODY) {
                out.extend(prose::pictures(value).into_iter().filter(|p| !p.contains("://")));
            } else if value.len() < 500
                && !value.contains("://")
                && value.rsplit_once('.').is_some_and(|(_, e)| IMAGES.iter().any(|i| e.eq_ignore_ascii_case(i)))
            {
                out.insert(value.clone());
            }
        }
    }
    out
}

/// The first line of a table has the names of the fields.
fn table(text: &str) -> EditResult<Found> {
    let text = text.trim_start_matches('\u{feff}');
    let first = text.lines().next().unwrap_or_default();
    let sep = [',', ';', '\t'].into_iter().rev().max_by_key(|s| first.matches(*s).count()).unwrap_or(',');
    let mut rows = cells(text, sep).into_iter().filter(|r| r.iter().any(|c| !c.is_empty()));
    let mut fields: Vec<String> = Vec::new();
    for (i, name) in rows.next().unwrap_or_default().iter().enumerate() {
        let name = match short(name, 80) {
            n if n.is_empty() => format!("Column {}", i + 1),
            n => n,
        };
        if fields.contains(&name) {
            return Err(EditError::invalid(format!("Two columns are called \"{name}\".")));
        }
        fields.push(name);
    }
    let mut out = Vec::new();
    for mut row in rows {
        row.resize(fields.len(), String::new());
        out.push(row);
    }
    let slug = fields.iter().position(|f| f.eq_ignore_ascii_case("slug"));
    let title = title_at(&fields);
    let names = out.iter().map(|r| slug.and_then(|i| r.get(i)).filter(|s| !s.is_empty()).or_else(|| r.get(title)).cloned().unwrap_or_default()).collect();
    finish(fields, out, names, Vec::new())
}

/// The field with the title, or the first one.
fn title_at(fields: &[String]) -> usize {
    ["title", "name"].iter().find_map(|n| fields.iter().position(|f| f.eq_ignore_ascii_case(n))).unwrap_or(0)
}

fn finish(fields: Vec<String>, rows: Vec<Vec<String>>, names: Vec<String>, notes: Vec<String>) -> EditResult<Found> {
    if fields.is_empty() || rows.is_empty() {
        return Err(EditError::invalid("There are no entries in this. A table needs a line with names above its rows."));
    }
    if fields.len() > MAX_FIELDS || rows.len() > MAX_ENTRIES {
        return Err(EditError::invalid(format!("A collection can have at most {MAX_ENTRIES} entries with {MAX_FIELDS} fields.")));
    }
    if rows.iter().flatten().any(|v| v.len() > MAX_VALUE) {
        return Err(EditError::invalid("One of the texts is longer than 200 KB."));
    }
    let mut used = HashSet::new();
    let entries =
        rows.into_iter().zip(names).map(|(values, name)| SiteEntry { slug: own_slug(&name, &mut used), values: values.iter().map(|v| tidy(v)).collect() });
    Ok(Found { entries: entries.collect(), fields, notes, pictures: Vec::new() })
}

fn tidy(v: &str) -> String {
    v.replace("\r\n", "\n").chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect()
}

/// One part of an address that no other entry has.
fn own_slug(name: &str, used: &mut HashSet<String>) -> String {
    let base = clean_slug(&kebab(name)).ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "entry".into());
    let slug = std::iter::once(base.clone()).chain((2..).map(|i| format!("{base}-{i}"))).find(|s| !used.contains(s)).unwrap_or_default();
    used.insert(slug.clone());
    slug
}

fn unquoted(v: &str) -> String {
    let v = v.trim();
    let inside = ['"', '\''].iter().find_map(|q| v.strip_prefix(*q)?.strip_suffix(*q));
    match inside {
        Some(s) => s.replace("\\\"", "\"").replace("''", "'"),
        None => v.split(" #").next().unwrap_or(v).trim_end().to_string(),
    }
}

/// The names and values between two lines of dashes, and the text after them.
fn head(text: &str) -> (Vec<(String, String)>, &str) {
    let text = text.trim_start_matches('\u{feff}');
    let Some(rest) = text.strip_prefix("---").and_then(|r| r.strip_prefix('\n').or_else(|| r.strip_prefix("\r\n"))) else { return (Vec::new(), text) };
    let mut out: Vec<(String, String)> = Vec::new();
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        at += line.len();
        let s = line.trim_end();
        if s == "---" || s == "..." {
            return (out, &rest[at..]);
        }
        let own = !s.starts_with([' ', '\t', '#', '-']);
        if let Some((key, value)) = s.split_once(':').filter(|(k, _)| own && !k.is_empty()) {
            let value = value.trim();
            let value = match value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
                Some(list) => list.split(',').map(unquoted).filter(|v| !v.is_empty()).collect::<Vec<_>>().join(", "),
                None if matches!(value, "|" | ">" | "|-" | ">-") => String::new(),
                None => unquoted(value),
            };
            out.push((short(key, 80), value));
        } else if let Some((_, value)) = out.last_mut().filter(|_| !own && !s.starts_with('#')) {
            // Lines of a list and longer texts belong to the name above them.
            let (more, between) = match s.trim_start().strip_prefix("- ") {
                Some(item) => (unquoted(item), ", "),
                None => (s.trim().to_string(), "\n"),
            };
            if !value.is_empty() && !more.is_empty() {
                value.push_str(between);
            }
            value.push_str(&more);
        }
    }
    // Without a second line of dashes it is all text.
    (Vec::new(), text)
}

fn markdown(files: &[(String, String)]) -> EditResult<Found> {
    let mut fields: Vec<String> = vec!["title".into(), "date".into()];
    let (mut all, mut names, mut drafts) = (Vec::new(), Vec::new(), 0);
    for (file, text) in files {
        let (head, body) = head(text);
        let mut values: BTreeMap<String, String> = BTreeMap::new();
        for (key, value) in head {
            let special = ["slug", "draft", BODY].iter().find(|k| key.eq_ignore_ascii_case(k)).map(|k| k.to_string());
            let known = special.clone().or_else(|| fields.iter().find(|f| f.eq_ignore_ascii_case(&key)).cloned());
            let key = known.unwrap_or(key);
            if special.is_none() && !fields.contains(&key) {
                fields.push(key.clone());
            }
            values.insert(key, value);
        }
        if fields.len() > MAX_FIELDS {
            return Err(EditError::invalid(format!("The files have more than {MAX_FIELDS} different fields.")));
        }
        if values.get("draft").is_some_and(|d| d.eq_ignore_ascii_case("true")) {
            drafts += 1;
            continue;
        }
        let stem = file.rsplit_once('.').map_or(file.as_str(), |f| f.0);
        // Many people begin the name of a file with the day.
        let undated = stem.get(..10).filter(|d| is_day(d)).and_then(|_| stem[10..].strip_prefix('-')).filter(|s| !s.is_empty());
        let (dated, name) = (undated.is_some(), undated.unwrap_or(stem));
        let mut body = body.trim().to_string();
        if values.get("title").is_none_or(String::is_empty) {
            let (first, rest) = body.split_once('\n').unwrap_or((&body, ""));
            match first.strip_prefix("# ") {
                Some(title) => {
                    values.insert("title".into(), title.trim().into());
                    body = rest.trim().to_string();
                }
                None => drop(values.insert("title".into(), name.replace(['-', '_'], " "))),
            }
        }
        if dated && values.get("date").is_none_or(String::is_empty) {
            values.insert("date".into(), stem[..10].into());
        }
        names.push(values.get("slug").filter(|s| !s.is_empty()).cloned().unwrap_or_else(|| name.into()));
        values.insert(BODY.into(), body);
        all.push(values);
    }
    fields.push(BODY.into());
    let rows = all.into_iter().map(|mut v| fields.iter().map(|f| v.remove(f).unwrap_or_default()).collect()).collect();
    let notes = if drafts > 0 { vec![format!("{drafts} files say that they are drafts and were left out.")] } else { Vec::new() };
    finish(fields, rows, names, notes)
}

/// Whether it is a day such as 2026-12-25.
fn is_day(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10 && b.iter().enumerate().all(|(i, c)| if matches!(i, 4 | 7) { *c == b'-' } else { c.is_ascii_digit() })
}

/// A day at the start of a value as feeds write it.
pub(super) fn feed_date(s: &str) -> Option<String> {
    let day = s.get(..10).filter(|d| is_day(d))?;
    let n = |r: std::ops::Range<usize>| day[r].parse::<i64>().ok();
    let (y, m, d) = (n(0..4)?, n(5..7)?, n(8..10)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || y < 1 {
        return None;
    }
    // Days since a Sunday, counted in years that begin in March.
    let (a, b) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    let days = 365 * a + a / 4 - a / 100 + a / 400 + (153 * b + 2) / 5 + d - 1;
    let week = ["Wed", "Thu", "Fri", "Sat", "Sun", "Mon", "Tue"][days.rem_euclid(7) as usize];
    let months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    Some(format!("{week}, {d:02} {} {y:04} 00:00:00 +0000", months[m as usize - 1]))
}

pub fn collection<'a>(doc: &'a Document, name: &str) -> Option<&'a SiteCollection> {
    doc.site.collections.iter().find(|c| c.name == name)
}

/// The value of a field of one entry.
pub fn value<'a>(c: &'a SiteCollection, entry: &'a SiteEntry, field: &str) -> &'a str {
    let at = c.fields.iter().position(|f| f == field).or_else(|| c.fields.iter().position(|f| f.eq_ignore_ascii_case(field)));
    at.and_then(|i| entry.values.get(i)).map_or("", String::as_str)
}

pub fn title_of<'a>(c: &SiteCollection, entry: &'a SiteEntry) -> &'a str {
    entry.values.get(title_at(&c.fields)).map_or("", String::as_str)
}

/// The address of the page of an entry.
pub(crate) fn address_of(c: &SiteCollection, entry: &SiteEntry) -> String {
    if c.slug.is_empty() { entry.slug.clone() } else { format!("{}/{}", c.slug, entry.slug) }
}

/// One or two sentences about an entry.
pub(crate) fn summary(c: &SiteCollection, entry: &SiteEntry) -> String {
    let own = ["description", "summary", "excerpt"].iter().map(|f| value(c, entry, f)).find(|v| !v.is_empty());
    match own {
        Some(s) => short(s, super::MAX_DESCRIPTION),
        None => {
            let body = value(c, entry, BODY);
            let part: String = body.chars().take(2000).collect();
            let text = prose::plain(&part).replace('\n', " ");
            let cut: String = text.chars().take(160).collect();
            if cut.len() < text.len() { cut.rsplit_once(' ').map_or(cut.clone(), |c| format!("{}...", c.0)) } else { cut }
        }
    }
}

/// The entries that a list shows, by their place in the collection.
pub(crate) fn shown(c: &SiteCollection, list: &SiteList) -> Vec<usize> {
    let mut out: Vec<usize> = (0..c.entries.len()).collect();
    if !list.sort.is_empty() {
        let key = |i: &usize| value(c, &c.entries[*i], &list.sort);
        let number = |s: &str| s.parse::<f64>().ok().filter(|v| v.is_finite());
        let all_numbers = out.iter().all(|i| key(i).is_empty() || number(key(i)).is_some());
        out.sort_by(|a, b| match all_numbers {
            true => number(key(a)).unwrap_or(f64::MIN).total_cmp(&number(key(b)).unwrap_or(f64::MIN)),
            false => key(a).to_lowercase().cmp(&key(b).to_lowercase()),
        });
    }
    if list.descending {
        out.reverse();
    }
    if list.limit > 0 {
        out.truncate(list.limit.into());
    }
    out
}

/// The collection that fills a layer: that of the list it is in, or that of its page.
pub fn collection_for(doc: &Document, id: NodeId) -> Option<&SiteCollection> {
    let up = std::iter::successors(doc.get(id).and_then(|n| n.parent), |p| doc.get(*p)?.parent);
    if let Some(l) = up.filter_map(|p| doc.get(p)?.site.as_ref()?.list.as_ref()).next() {
        return collection(doc, &l.collection);
    }
    let screen = screen_of(doc, id)?;
    let main = super::plan::all_pages(doc).into_iter().find(|p| p.page.tablet == Some(screen) || p.page.phone == Some(screen)).map_or(screen, |p| p.frame);
    doc.site.collections.iter().find(|c| c.template == Some(main))
}

impl Editor {
    /// Adds a collection, or gives one with this name new entries. Lists and pages that show it stay.
    pub fn set_collection(&mut self, name: &str, source: &str, found: Found) -> EditResult {
        let name = short(name, MAX_TITLE);
        if name.is_empty() {
            return Err(EditError::invalid("A collection needs a name."));
        }
        let mut pictures = BTreeMap::new();
        for (path, bytes) in found.pictures {
            pictures.insert(path, self.add_image(bytes)?.hash);
        }
        let mut site = self.doc.site.clone();
        let old = site.collections.iter().position(|c| c.name == name);
        let new = SiteCollection {
            slug: old.map_or_else(|| kebab(&name), |i| site.collections[i].slug.clone()),
            template: old.and_then(|i| site.collections[i].template),
            source: source.into(),
            fields: found.fields,
            entries: found.entries,
            pictures,
            name,
        };
        match old {
            Some(i) => site.collections[i] = new,
            None if site.collections.len() >= MAX_COLLECTIONS => {
                return Err(EditError::invalid(format!("A site can have at most {MAX_COLLECTIONS} collections.")));
            }
            None => site.collections.push(new),
        }
        self.set_site(site)
    }

    pub fn remove_collection(&mut self, name: &str) -> EditResult {
        known(&self.doc, name)?;
        let mut site = self.doc.site.clone();
        site.collections.retain(|c| c.name != name);
        self.set_site(site)
    }

    /// Chooses the frame that every entry has a page from, and the address below which these pages are.
    pub fn set_entry_pages(&mut self, name: &str, frame: Option<NodeId>, slug: &str) -> EditResult {
        known(&self.doc, name)?;
        if let Some(id) = frame {
            layer(&self.doc, id)?;
            if screen_of(&self.doc, id) != Some(id) || !self.doc.get(id).is_some_and(|n| matches!(n.kind, NodeKind::Frame(_))) {
                return Err(EditError::invalid("Only a frame that is not inside another one can be the page of entries."));
            }
        }
        let slug = clean_slug(slug)?;
        if slug.split('/').count() > 3 {
            return Err(EditError::invalid("The address above the pages of entries can have at most three parts."));
        }
        let mut site = self.doc.site.clone();
        for c in &mut site.collections {
            if c.name == name {
                (c.template, c.slug) = (frame, slug.clone());
            } else if frame.is_some() && c.template == frame {
                c.template = None;
            }
        }
        self.set_site(site)
    }

    /// Makes a frame repeat its first layer for each entry of a collection, or stops that.
    pub fn set_site_list(&mut self, id: NodeId, list: Option<SiteList>) -> EditResult {
        let n = layer(&self.doc, id)?;
        if let Some(l) = &list {
            let c = known(&self.doc, &l.collection)?;
            if !n.kind.frame_props().is_some_and(|f| f.auto_layout.is_some()) || !n.children.iter().any(|k| self.doc.get(*k).is_some_and(|k| k.visible)) {
                return Err(EditError::invalid("A list of entries is a frame with auto layout and at least one card in it."));
            }
            let mut around = std::iter::successors(n.parent, |p| self.doc.get(*p)?.parent).filter_map(|p| self.doc.get(p));
            if matches!(n.kind, NodeKind::Instance { .. }) || around.clone().any(|p| matches!(p.kind, NodeKind::Instance { .. })) {
                return Err(EditError::invalid("A list of entries can not be inside an instance. Detach the instance first."));
            }
            let mut inner = false;
            self.doc.walk(id, |k, _| inner |= k.id != id && k.site.as_ref().is_some_and(|s| s.list.is_some()));
            if inner || around.any(|p| p.site.as_ref().is_some_and(|s| s.list.is_some())) {
                return Err(EditError::invalid("A list of entries can not be inside another one."));
            }
            if !l.sort.is_empty() && !c.fields.contains(&l.sort) {
                return Err(no_field(c, &l.sort));
            }
        }
        self.transact(|doc, tx| {
            put(doc, tx, id, |s| s.list = list);
            Ok(())
        })?;
        Ok(())
    }

    /// Says which field of an entry a layer shows. What is `None` stays, and an empty name takes the field away.
    pub fn bind_site(&mut self, ids: &[NodeId], text: Option<&str>, picture: Option<&str>, link: Option<&str>) -> EditResult {
        for id in ids {
            let n = layer(&self.doc, *id)?;
            for (field, is_link) in [(text, false), (picture, false), (link, true)].into_iter().filter_map(|(f, l)| f.filter(|f| !f.is_empty()).map(|f| (f, l)))
            {
                let has = |c: &SiteCollection| c.fields.iter().any(|f| f == field) || (is_link && field == PAGE);
                match collection_for(&self.doc, *id) {
                    Some(c) if !has(c) => return Err(no_field(c, field)),
                    None if !self.doc.site.collections.iter().any(has) => {
                        return Err(EditError::invalid(format!("No collection has a field \"{}\".", short(field, 80))));
                    }
                    _ => {}
                }
            }
            if text.is_some_and(|t| !t.is_empty()) && !matches!(n.kind, NodeKind::Text(_)) {
                return Err(EditError::invalid("Only a text layer can show the words of a field."));
            }
            let holds = matches!(n.kind, NodeKind::Rectangle | NodeKind::Ellipse(_) | NodeKind::Frame(_)) && n.children.is_empty();
            if picture.is_some_and(|t| !t.is_empty()) && !holds {
                return Err(EditError::invalid("A picture needs a rectangle, an ellipse or an empty frame."));
            }
        }
        self.transact(|doc, tx| {
            for id in ids {
                let mut now = props_of(doc, *id).into_owned();
                now.page = doc.get(*id).and_then(|n| n.site.as_ref()).and_then(|s| s.page.clone());
                for (slot, new) in [(&mut now.bind.text, text), (&mut now.bind.picture, picture), (&mut now.bind.link, link)] {
                    if let Some(new) = new {
                        *slot = new.into();
                    }
                }
                put(doc, tx, *id, |s| *s = now);
            }
            Ok(())
        })?;
        Ok(())
    }
}

fn known<'a>(doc: &'a Document, name: &str) -> EditResult<&'a SiteCollection> {
    collection(doc, name).ok_or_else(|| {
        let all: Vec<&str> = doc.site.collections.iter().map(|c| c.name.as_str()).collect();
        let there = if all.is_empty() { "The site has none yet.".to_string() } else { format!("There are: {}.", all.join(", ")) };
        EditError::invalid(format!("There is no collection \"{}\". {there}", short(name, 80)))
    })
}

fn no_field(c: &SiteCollection, field: &str) -> EditError {
    EditError::invalid(format!("The collection \"{}\" has no field \"{}\". There are: {}.", c.name, short(field, 80), c.fields.join(", ")))
}

/// Brings the collections of a file into their limits.
pub(super) fn repair(site: &mut SiteSettings, keep: impl Fn(NodeId) -> Option<NodeId>) {
    let mut names = HashSet::new();
    site.collections.truncate(MAX_COLLECTIONS);
    for c in &mut site.collections {
        c.name = short(&c.name, MAX_TITLE);
        if !is_local(&c.source) || c.source.len() > 4096 {
            c.source.clear();
        }
        c.slug = clean_slug(&c.slug).ok().filter(|s| s.split('/').count() <= 3).unwrap_or_else(|| "entries".into());
        c.template = c.template.and_then(&keep);
        c.fields.truncate(MAX_FIELDS);
        c.fields.iter_mut().for_each(|f| *f = short(f, 80));
        c.entries.truncate(MAX_ENTRIES);
        let mut used = HashSet::new();
        for e in &mut c.entries {
            if clean_slug(&e.slug).ok().as_ref() != Some(&e.slug) || e.slug.is_empty() || e.slug.contains('/') || !used.insert(e.slug.clone()) {
                e.slug = own_slug(&e.slug, &mut used);
            }
            e.values.resize(c.fields.len(), String::new());
            for v in &mut e.values {
                *v = tidy(v);
                if v.len() > MAX_VALUE {
                    let end = (0..=MAX_VALUE).rev().find(|i| v.is_char_boundary(*i)).unwrap_or(0);
                    v.truncate(end);
                }
            }
        }
    }
    site.collections.retain(|c| !c.name.is_empty() && names.insert(c.name.clone()));
}

pub(super) fn keep_limits(list: &mut Option<SiteList>, bind: &mut SiteBind) {
    if let Some(l) = list {
        l.collection = short(&l.collection, MAX_TITLE);
        l.sort = short(&l.sort, 80);
        l.limit = l.limit.min(MAX_ENTRIES as u16);
    }
    for f in [&mut bind.text, &mut bind.picture, &mut bind.link] {
        *f = short(f, 80);
    }
}

pub(super) fn problems(doc: &Document, out: &mut Vec<Problem>) {
    let frames: Vec<NodeId> = super::plan::all_pages(doc).into_iter().flat_map(|p| [Some(p.frame), p.page.tablet, p.page.phone]).flatten().collect();
    let mut used: HashSet<String> = super::pages(doc).into_iter().map(|p| p.page.slug).collect();
    for c in &doc.site.collections {
        if c.entries.is_empty() {
            out.push(Problem { layer: None, text: format!("The collection \"{}\" has no entries.", c.name) });
        }
        let Some(template) = c.template else { continue };
        if !frames.contains(&template) {
            out.push(Problem { layer: Some(template), text: format!("The entries of \"{}\" have no pages, because their frame is hidden.", c.name) });
        } else if let Some(e) = c.entries.iter().find(|e| !used.insert(address_of(c, e))) {
            out.push(Problem { layer: Some(template), text: format!("Another page has the address \"{}\" of an entry in \"{}\".", address_of(c, e), c.name) });
        }
    }
    for frame in frames {
        doc.walk(frame, |n, _| {
            let p = props_of(doc, n.id);
            if let Some(l) = p.list.as_ref().filter(|l| collection(doc, &l.collection).is_none()) {
                out.push(Problem {
                    layer: Some(n.id),
                    text: format!("\"{}\" shows the collection \"{}\", which is not there.", short(&n.name, 60), l.collection),
                });
            }
            if p.bind.is_empty() || !n.visible {
                return;
            }
            let Some(c) = collection_for(doc, n.id) else {
                out.push(Problem {
                    layer: Some(n.id),
                    text: format!("\"{}\" shows a field, but is in no list and on no page of entries.", short(&n.name, 60)),
                });
                return;
            };
            for f in [&p.bind.text, &p.bind.picture, &p.bind.link].into_iter().filter(|f| !f.is_empty()) {
                if *f == PAGE && *f == p.bind.link {
                    if c.template.is_none() {
                        out.push(Problem {
                            layer: Some(n.id),
                            text: format!("\"{}\" leads to the page of an entry, but the entries of \"{}\" have no pages.", short(&n.name, 60), c.name),
                        });
                    }
                } else if !c.fields.contains(f) {
                    out.push(Problem {
                        layer: Some(n.id),
                        text: format!("\"{}\" shows the field \"{f}\", which \"{}\" does not have.", short(&n.name, 60), c.name),
                    });
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_becomes_entries() {
        let f = table("\u{feff}Name;Price;Photo\nRed, small;12;a.png\n\"Big; blue\";3\n").unwrap();
        assert_eq!(f.fields, ["Name", "Price", "Photo"]);
        assert_eq!(f.entries[1].values, ["Big; blue", "3", ""]);
        assert_eq!([&f.entries[0].slug, &f.entries[1].slug], ["red-small", "big-blue"]);
        assert_eq!(wanted(&f).into_iter().collect::<Vec<_>>(), ["a.png"]);
        assert!(table("a,a\n1,2").is_err() && table("a,b").is_err() && table("").is_err());
        let c = SiteCollection { fields: f.fields, entries: f.entries, ..Default::default() };
        let list = |sort: &str, descending, limit| shown(&c, &SiteList { sort: sort.into(), descending, limit, ..Default::default() });
        assert_eq!((list("Price", false, 0), list("Price", true, 1), list("Name", false, 0)), (vec![1, 0], vec![0], vec![1, 0]));
    }

    #[test]
    fn markdown_files_become_entries() {
        let files = [
            ("2026-03-01-hello-world.md", "# Hello\n\nText with ![x](p/a.png)"),
            ("b.md", "---\ntitle: \"Two: words\" \ndate: 2026-01-02\ntags: [a, 'b']\nslug: hello-world\ntext: >\n  one\n  two\n---\nBody\n"),
            ("c.md", "---\ndraft: true\n---\n"),
            ("con.md", "--- not a head"),
            ("123456789\u{e9}x.md", "---\nSlug: own\nDraft: false\n---\n"),
        ];
        let f = markdown(&files.map(|(a, b)| (a.to_string(), b.to_string()))).unwrap();
        assert_eq!(f.fields, ["title", "date", "tags", "text", "body"]);
        assert_eq!(f.entries[0].values, ["Hello", "2026-03-01", "", "", "Text with ![x](p/a.png)"]);
        assert_eq!(f.entries[1].values, ["Two: words", "2026-01-02", "a, b", "one\ntwo", "Body"]);
        assert_eq!(f.entries.iter().map(|e| e.slug.as_str()).collect::<Vec<_>>(), ["hello-world", "hello-world-2", "entry", "own"]);
        assert_eq!(f.notes.len(), 1);
        assert_eq!(wanted(&f).into_iter().collect::<Vec<_>>(), ["p/a.png"]);
    }

    #[test]
    fn days_of_feeds() {
        assert_eq!(feed_date("2026-12-25").unwrap(), "Fri, 25 Dec 2026 00:00:00 +0000");
        assert_eq!(feed_date("2000-02-29T10:00").unwrap(), "Tue, 29 Feb 2000 00:00:00 +0000");
        assert!(feed_date("2026-13-01").is_none() && feed_date("soon").is_none());
    }

    #[test]
    fn sources_stay_on_this_computer() {
        assert!(!is_local("//server/x") && !is_local("\\\\server\\x") && is_local("/home/x") && is_local("C:\\x"));
    }
}
