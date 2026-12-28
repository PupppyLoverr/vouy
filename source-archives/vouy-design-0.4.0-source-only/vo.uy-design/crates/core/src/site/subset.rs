//! Makes a TrueType font lighter by emptying the outlines of characters that the site does not have.
//! Glyph numbers stay, so every table that names them stays right.

use std::collections::{BTreeSet, HashSet};

/// Kept whatever the text says: Latin, punctuation, money, arrows and private use.
const ALWAYS: [(u32, u32); 5] = [(0x20, 0x24F), (0x2000, 0x206F), (0x20A0, 0x20CF), (0x2190, 0x21FF), (0xE000, 0xF8FF)];

fn u16_at(b: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?)))
}

fn u32_at(b: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// The glyphs that the glyph at `data` is put together from.
fn parts(data: &[u8]) -> Vec<usize> {
    let mut out = Vec::new();
    if u16_at(data, 0).is_none_or(|n| n < 0x8000) {
        return out;
    }
    let mut at = 10;
    while let (Some(flags), Some(glyph)) = (u16_at(data, at), u16_at(data, at + 2)) {
        out.push(glyph);
        at += 4 + if flags & 1 != 0 { 4 } else { 2 };
        at += match flags {
            f if f & 0x8 != 0 => 2,
            f if f & 0x40 != 0 => 4,
            f if f & 0x80 != 0 => 8,
            _ => 0,
        };
        if flags & 0x20 == 0 {
            break;
        }
    }
    out
}

/// The variations of the glyphs without those of the emptied ones.
fn variations(gvar: &[u8], count: usize, empty: &HashSet<usize>) -> Option<Vec<u8>> {
    let long = u16_at(gvar, 14)? & 1 != 0;
    let base = u32_at(gvar, 16)?;
    let offset = |i: usize| if long { u32_at(gvar, 20 + i * 4) } else { Some(u16_at(gvar, 20 + i * 2)? * 2) };
    if u16_at(gvar, 12)? != count {
        return None;
    }
    let shared = u32_at(gvar, 8)?;
    let tuples = gvar.get(shared..shared + u16_at(gvar, 6)? * u16_at(gvar, 4)? * 2)?;
    let mut data = Vec::new();
    let mut offsets = vec![0usize];
    for i in 0..count {
        let raw = gvar.get(base + offset(i)?..base + offset(i + 1)?)?;
        if !empty.contains(&i) {
            data.extend_from_slice(raw);
            data.resize(data.len().next_multiple_of(2), 0);
        }
        offsets.push(data.len());
    }
    let start = 20 + (count + 1) * 4;
    let mut out = gvar.get(..8)?.to_vec();
    out.extend_from_slice(&(start as u32).to_be_bytes());
    out.extend_from_slice(gvar.get(12..14)?);
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&((start + tuples.len()) as u32).to_be_bytes());
    offsets.iter().for_each(|o| out.extend_from_slice(&(*o as u32).to_be_bytes()));
    out.extend_from_slice(tuples);
    out.extend_from_slice(&data);
    Some(out)
}

/// `None` when the font is of a kind this does not do, or nothing would be gained.
pub fn subset(font: &[u8], used: &BTreeSet<char>) -> Option<Vec<u8>> {
    let face = ttf_parser::Face::parse(font, 0).ok()?;
    let tables: Vec<([u8; 4], &[u8])> = (0..u16_at(font, 4)?)
        .map(|i| {
            let at = 12 + i * 16;
            let from = u32_at(font, at + 8)?;
            Some((font.get(at..at + 4)?.try_into().ok()?, font.get(from..from + u32_at(font, at + 12)?)?))
        })
        .collect::<Option<_>>()?;
    let table = |tag: &[u8; 4]| tables.iter().find(|t| t.0 == *tag).map(|t| t.1);
    let (glyf, loca, head) = (table(b"glyf")?, table(b"loca")?, table(b"head")?);
    let long = u16_at(head, 50)? != 0;
    let count = usize::from(face.number_of_glyphs());
    let offset = |i: usize| if long { u32_at(loca, i * 4) } else { Some(u16_at(loca, i * 2)? * 2) };
    let glyphs: Vec<&[u8]> = (0..count).map(|i| glyf.get(offset(i)?..offset(i + 1)?)).collect::<Option<_>>()?;

    let kept = |c: u32| ALWAYS.iter().any(|r| (r.0..=r.1).contains(&c)) || char::from_u32(c).is_some_and(|c| used.contains(&c));
    let (mut empty, mut needed) = (HashSet::new(), Vec::new());
    for sub in face.tables().cmap?.subtables {
        if !sub.is_unicode() {
            continue;
        }
        sub.codepoints(|c| {
            if let Some(g) = sub.glyph_index(c) {
                if kept(c) {
                    needed.push(usize::from(g.0))
                } else {
                    let _ = empty.insert(usize::from(g.0));
                }
            }
        });
    }
    // Glyphs that no character names, such as ligatures, stay, and so does all that they are made of.
    needed.extend((0..count).filter(|g| !empty.contains(g)));
    needed.push(0);
    let mut seen = HashSet::new();
    while let Some(g) = needed.pop() {
        if seen.insert(g) && g < count {
            empty.remove(&g);
            needed.extend(parts(glyphs[g]));
        }
    }
    if empty.is_empty() {
        return None;
    }

    let (mut new_glyf, mut new_loca) = (Vec::new(), Vec::new());
    for i in 0..=count {
        match long {
            true => new_loca.extend_from_slice(&(new_glyf.len() as u32).to_be_bytes()),
            false => new_loca.extend_from_slice(&u16::try_from(new_glyf.len() / 2).ok()?.to_be_bytes()),
        }
        if let Some(glyph) = glyphs.get(i).filter(|_| !empty.contains(&i)) {
            new_glyf.extend_from_slice(glyph);
            new_glyf.resize(new_glyf.len().next_multiple_of(2), 0);
        }
    }
    let gvar = match table(b"gvar") {
        Some(g) => Some(variations(g, count, &empty)?),
        None => None,
    };
    let mut out = font.get(..12)?.to_vec();
    let mut body = Vec::new();
    let start = 12 + tables.len() * 16;
    for (tag, data) in &tables {
        let data: &[u8] = match tag {
            b"glyf" => &new_glyf,
            b"loca" => &new_loca,
            b"gvar" => gvar.as_deref().unwrap_or(data),
            _ => data,
        };
        let sum = data.chunks(4).fold(0u32, |s, c| {
            let mut word = [0; 4];
            word[..c.len()].copy_from_slice(c);
            s.wrapping_add(u32::from_be_bytes(word))
        });
        out.extend_from_slice(tag);
        for v in [sum, (start + body.len()) as u32, data.len() as u32] {
            out.extend_from_slice(&v.to_be_bytes());
        }
        body.extend_from_slice(data);
        body.resize(body.len().next_multiple_of(4), 0);
    }
    out.extend_from_slice(&body);
    (out.len() < font.len()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unused_letters_weigh_nothing_and_used_ones_stay() {
        let font = vds_fonts::bundled()[0].data;
        let used: BTreeSet<char> = ['ж'].into();
        let small = subset(font, &used).expect("a lighter font");
        assert!(small.len() < font.len(), "{} of {}", small.len(), font.len());
        let (old, new) = (ttf_parser::Face::parse(font, 0).unwrap(), ttf_parser::Face::parse(&small, 0).unwrap());
        for c in ['A', 'é', 'ж', '€'] {
            let g = old.glyph_index(c).unwrap();
            assert_eq!(new.glyph_bounding_box(g), old.glyph_bounding_box(g), "{c}");
        }
        if let Some(g) = old.glyph_index('λ') {
            assert!(new.glyph_bounding_box(g).is_none());
        }
        assert!(subset(b"nothing", &used).is_none());
    }
}
