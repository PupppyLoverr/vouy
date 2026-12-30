//! The fonts of the site, as files that a browser takes.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;

use flate2::Compression;
use flate2::write::ZlibEncoder;
use vds_doc::{Document, NodeId};
use vds_render::{font_file, resolve_font};

use super::files::{Assets, quoted};

/// Larger fonts, mostly those for thousands of characters, stay out.
const MAX_FONT: usize = 4_000_000;

/// Family, weight and slant, with how many characters use them.
pub type Used = BTreeMap<(String, u16, bool), usize>;

pub fn used(doc: &Document, frames: &BTreeSet<NodeId>) -> Used {
    let mut out = Used::new();
    for id in frames {
        doc.walk(*id, |n, _| {
            let Some(t) = n.kind.any_text() else { return };
            for (s, long) in std::iter::once((&t.style, t.content.len())).chain(t.runs.iter().map(|r| (&r.style, r.end.saturating_sub(r.start)))) {
                *out.entry((s.font_family.clone(), s.font_weight, s.italic)).or_default() += long;
            }
        });
    }
    out
}

/// The family that most of the text has.
pub fn usual(used: &Used) -> String {
    let mut sums: BTreeMap<&str, usize> = BTreeMap::new();
    used.iter().for_each(|((family, ..), n)| *sums.entry(family).or_default() += n);
    sums.into_iter().max_by_key(|s| s.1).map_or("Inter".into(), |s| s.0.into())
}

/// Every character the pages can show, in both cases. `None` when visitors can type, which can be anything.
pub fn characters(doc: &Document) -> Option<BTreeSet<char>> {
    let typed = |n: &vds_doc::Node| n.site.as_ref().is_some_and(|s| s.form.is_some() || s.search);
    if doc.nodes.values().any(typed) {
        return None;
    }
    let mut out = BTreeSet::new();
    let mut add = |s: &str| {
        for c in s.chars() {
            out.insert(c);
            out.extend(c.to_uppercase().chain(c.to_lowercase()));
        }
    };
    doc.nodes.values().filter_map(|n| n.kind.any_text()).for_each(|t| add(&t.content));
    for n in doc.nodes.values().filter_map(|n| n.site.as_ref()) {
        add(&n.tags);
    }
    for c in &doc.site.collections {
        c.entries.iter().flat_map(|e| &e.values).for_each(|v| add(v));
    }
    Some(out)
}

/// The rules that load the fonts, and what to say about them.
pub fn faces(used: &Used, assets: &mut Assets, only: Option<&BTreeSet<char>>) -> (String, Vec<String>) {
    let (mut css, mut notes, mut done) = (String::new(), BTreeSet::new(), BTreeSet::new());
    for (family, weight, italic) in used.keys() {
        let Some(found) = resolve_font(family, *weight, *italic) else { continue };
        let own = vds_fonts::bundled().iter().filter(|f| f.family == found.family).min_by_key(|f| {
            let far = weight.saturating_sub(f.max_weight) + f.min_weight.saturating_sub(*weight);
            (f.italic != *italic, far)
        });
        let (data, range) = match own.filter(|_| found.bundled) {
            Some(f) => (f.data.to_vec(), if f.min_weight == f.max_weight { f.min_weight.to_string() } else { format!("{} {}", f.min_weight, f.max_weight) }),
            None => {
                let Some(data) = font_file(&found.family, *weight, *italic) else { continue };
                if data.len() > MAX_FONT || !may_embed(&data) {
                    notes.insert(format!("The font {family} is not in the site. Browsers without it show another one."));
                    continue;
                }
                notes.insert(format!("The site has a copy of the font {}. Make sure that its license allows this.", found.family));
                let moves = table(&data, b"fvar").is_some();
                (data, if moves { "100 900".into() } else { weight.to_string() })
            }
        };
        let slant = if *italic { "italic" } else { "normal" };
        if !done.insert((family.clone(), range.clone(), slant)) {
            continue;
        }
        let name = format!("{} {}{}", found.family, range.replace(' ', "-"), if *italic { " italic" } else { "" });
        let data = only.and_then(|chars| super::subset::subset(&data, chars)).unwrap_or(data);
        let (bytes, ending, format) = match woff(&data) {
            Some(b) => (b, "woff", "woff"),
            None => (data, "ttf", "truetype"),
        };
        let path = assets.add(&name, ending, bytes);
        css.push_str(&format!(
            "@font-face {{\n  font-family: {};\n  font-style: {slant};\n  font-weight: {range};\n  font-display: swap;\n  src: url(\"{path}\") format(\"{format}\");\n}}\n\n",
            quoted(family)
        ));
    }
    (css, notes.into_iter().collect())
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// Tag, checksum, place and length.
type Table = ([u8; 4], u32, usize, usize);

/// The tables of a single font.
fn tables(font: &[u8]) -> Option<Vec<Table>> {
    if !matches!(u32_at(font, 0)?, 0x0001_0000 | 0x4F54_544F | 0x7472_7565) {
        return None;
    }
    let count = u16::from_be_bytes(font.get(4..6)?.try_into().ok()?);
    (0..usize::from(count))
        .map(|i| {
            let at = 12 + i * 16;
            let (from, len) = (u32_at(font, at + 8)? as usize, u32_at(font, at + 12)? as usize);
            font.get(from..from.checked_add(len)?)?;
            Some((font.get(at..at + 4)?.try_into().ok()?, u32_at(font, at + 4)?, from, len))
        })
        .collect()
}

fn table<'a>(font: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
    let t = tables(font)?.into_iter().find(|t| t.0 == *tag)?;
    font.get(t.2..t.2 + t.3)
}

/// Whether the font says that it may not go along with a document.
fn may_embed(font: &[u8]) -> bool {
    let rights = table(font, b"OS/2").and_then(|t| Some(u16::from_be_bytes(t.get(8..10)?.try_into().ok()?)));
    rights.is_none_or(|r| r & 0xF != 2)
}

/// The same font as WOFF, which is about half as large.
fn woff(font: &[u8]) -> Option<Vec<u8>> {
    let tables = tables(font)?;
    let mut data = Vec::new();
    let mut list = Vec::new();
    let start = 44 + tables.len() * 20;
    let mut full = 12 + tables.len() * 16;
    for (tag, sum, from, len) in &tables {
        let raw = &font[*from..from + len];
        let mut z = ZlibEncoder::new(Vec::new(), Compression::best());
        z.write_all(raw).ok()?;
        let packed = z.finish().ok()?;
        let body = if packed.len() < raw.len() { &packed[..] } else { raw };
        list.extend_from_slice(tag);
        for v in [start + data.len(), body.len(), *len] {
            list.extend_from_slice(&(v as u32).to_be_bytes());
        }
        list.extend_from_slice(&sum.to_be_bytes());
        data.extend_from_slice(body);
        data.resize(data.len().next_multiple_of(4), 0);
        full += len.next_multiple_of(4);
    }
    let mut out = b"wOFF".to_vec();
    out.extend_from_slice(font.get(..4)?);
    out.extend_from_slice(&((start + data.len()) as u32).to_be_bytes());
    out.extend_from_slice(&(tables.len() as u16).to_be_bytes());
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(&(full as u32).to_be_bytes());
    out.extend_from_slice(&[0, 1, 0, 0]);
    out.extend_from_slice(&[0; 20]);
    out.extend_from_slice(&list);
    out.extend_from_slice(&data);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fonts_get_smaller_and_broken_ones_are_refused() {
        let font = vds_fonts::bundled()[0].data;
        let small = woff(font).unwrap();
        assert!(small.starts_with(b"wOFF") && small.len() < font.len() * 3 / 4, "{} of {}", small.len(), font.len());
        assert!(table(font, b"fvar").is_some() && may_embed(font));
        for bad in [&font[..200], b"", b"\0\x01\0\0\xff\xff\0\0"] {
            assert!(woff(bad).is_none());
        }
    }
}
