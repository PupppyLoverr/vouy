//! Fonts with only the glyphs that a file uses.
//!
//! The outlines come from the renderer, so a weight of a variable font or a slanted face is what
//! the app shows. They are written as an OpenType CFF font whose glyph numbers are the codes in
//! the page.

use super::file::{num, pack, text, File};
use std::collections::HashMap;
use tiny_skia as sk;
use vds_render::{face_info, glyph_shape, FaceInfo, FaceKey, PlacedGlyph};

const MAX_GLYPHS: usize = 60_000;

struct Glyph {
    shape: Option<sk::Path>,
    /// In thousandths of the font size.
    width: f32,
    text: String,
}

pub struct Font {
    pub number: usize,
    info: FaceInfo,
    hollow: bool,
    glyphs: Vec<Glyph>,
    codes: HashMap<(u16, String), u16>,
}

#[derive(Default)]
pub struct Fonts {
    all: Vec<Font>,
    current: HashMap<(FaceKey, bool), usize>,
    infos: HashMap<FaceKey, FaceInfo>,
}

impl Fonts {
    pub fn info(&mut self, face: FaceKey) -> FaceInfo {
        let unknown = || FaceInfo {
            name: "Font".into(),
            family: "Font".into(),
            embeddable: false,
            italic: false,
            monospaced: false,
            ascent: 900.0,
            descent: -200.0,
            cap_height: 700.0,
        };
        self.infos.entry(face).or_insert_with(|| face_info(face).unwrap_or_else(unknown)).clone()
    }

    /// The object of the font, the code of the glyph in it and its width. A hollow font has no
    /// outlines and is for text that is painted in another way.
    pub fn code(&mut self, file: &mut File, g: &PlacedGlyph, hollow: bool) -> (usize, u16, f32) {
        let key = (g.face, hollow);
        let fits = self.current.get(&key).copied().filter(|i| self.all[*i].glyphs.len() < MAX_GLYPHS);
        let at = fits.unwrap_or_else(|| {
            let info = self.info(g.face);
            self.all.push(Font { number: file.alloc(), info, hollow, glyphs: Vec::new(), codes: HashMap::new() });
            self.current.insert(key, self.all.len() - 1);
            self.all.len() - 1
        });
        let font = &mut self.all[at];
        let code = *font.codes.entry((g.glyph, g.text.clone())).or_insert_with(|| {
            let shape = if hollow { None } else { glyph_shape(g.face, g.glyph) };
            let width = (g.advance / g.size.max(1e-3) * 1000.0).clamp(0.0, 16_000.0);
            font.glyphs.push(Glyph { shape, width: (width * 100.0).round() / 100.0, text: g.text.clone() });
            font.glyphs.len() as u16
        });
        (font.number, code, font.glyphs[code as usize - 1].width)
    }

    pub fn write(self, file: &mut File) {
        for (i, font) in self.all.into_iter().enumerate() {
            font.write(file, i);
        }
    }
}

impl Font {
    fn write(self, file: &mut File, index: usize) {
        // Six letters say that this is a part of a font.
        let tag: String = (0..6).rev().map(|p| (b'A' + (index / 26usize.pow(p) % 26) as u8) as char).collect();
        let plain: String = self.info.name.chars().filter(|c| c.is_ascii_alphanumeric() || "-_".contains(*c)).take(80).collect();
        let kind = if self.hollow { "-Hidden" } else { "" };
        let name = format!("{tag}+{}{kind}", if plain.is_empty() { "Font" } else { &plain });
        let bounds = self.glyphs.iter().filter_map(|g| g.shape.as_ref()).map(|p| p.bounds()).reduce(|a, b| a.join(&b).unwrap_or(a));
        let bbox = bounds.map_or([0.0, self.info.descent, 1000.0, self.info.ascent], |b| [b.left(), b.top(), b.right(), b.bottom()]);
        let bbox = bbox.map(|v| v.clamp(-16_000.0, 16_000.0).round() as i32);
        let data = file.stream("/Subtype /CIDFontType0C /Filter /FlateDecode", &pack(&cff(&name, &self.glyphs, bbox)));
        let flags = 4 | self.info.monospaced as u32 | (self.info.italic as u32) << 6;
        let descriptor = file.add(&format!(
            "<< /Type /FontDescriptor /FontName /{name} /FontFamily {} /Flags {flags} /FontBBox [{} {} {} {}] /ItalicAngle {} /Ascent {} /Descent {} /CapHeight {} /StemV 80 /FontFile3 {data} 0 R >>",
            text(&self.info.family),
            bbox[0],
            bbox[1],
            bbox[2],
            bbox[3],
            if self.info.italic { -12 } else { 0 },
            num(self.info.ascent, 0),
            num(self.info.descent, 0),
            num(self.info.cap_height, 0),
        ));
        let widths: Vec<String> = self.glyphs.iter().map(|g| num(g.width, 2)).collect();
        let descendant = file.add(&format!(
            "<< /Type /Font /Subtype /CIDFontType0 /BaseFont /{name} /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor {descriptor} 0 R /DW 0 /W [1 [{}]] >>",
            widths.join(" ")
        ));
        let map = file.packed("", self.unicode().as_bytes());
        let body =
            format!("<< /Type /Font /Subtype /Type0 /BaseFont /{name}-Identity-H /Encoding /Identity-H /DescendantFonts [{descendant} 0 R] /ToUnicode {map} 0 R >>");
        file.put(self.number, body.as_bytes());
    }

    fn unicode(&self) -> String {
        let mut out = String::from(
            "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
             /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
        );
        let named: Vec<(usize, &Glyph)> = self.glyphs.iter().enumerate().filter(|(_, g)| !g.text.is_empty()).collect();
        for part in named.chunks(100) {
            out += &format!("{} beginbfchar\n", part.len());
            for (i, g) in part {
                // One code can stand for at most 512 bytes.
                let units: String = g.text.encode_utf16().take(256).map(|u| format!("{u:04X}")).collect();
                out += &format!("<{:04X}> <{units}>\n", i + 1);
            }
            out += "endbfchar\n";
        }
        out + "endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n"
    }
}

fn integer(out: &mut Vec<u8>, v: i32) {
    match v {
        -107..=107 => out.push((v + 139) as u8),
        108..=1131 => out.extend([((v - 108) >> 8) as u8 + 247, (v - 108) as u8]),
        -1131..=-108 => out.extend([((-v - 108) >> 8) as u8 + 251, (-v - 108) as u8]),
        _ => {
            out.push(28);
            out.extend((v.clamp(-32_768, 32_767) as i16).to_be_bytes());
        }
    }
}

/// An integer of a fixed length, so that offsets can be worked out before they are known.
fn wide(out: &mut Vec<u8>, v: usize) {
    out.push(29);
    out.extend((v as i32).to_be_bytes());
}

fn list<T: AsRef<[u8]>>(items: &[T]) -> Vec<u8> {
    let mut out = (items.len() as u16).to_be_bytes().to_vec();
    if items.is_empty() {
        return out;
    }
    out.push(4);
    let mut at = 1u32;
    out.extend(at.to_be_bytes());
    for i in items {
        at += i.as_ref().len() as u32;
        out.extend(at.to_be_bytes());
    }
    items.iter().for_each(|i| out.extend_from_slice(i.as_ref()));
    out
}

fn drawn(g: &Glyph) -> Vec<u8> {
    let mut out = Vec::new();
    integer(&mut out, g.width.round() as i32);
    let mut pen = (0, 0);
    let mut to = |out: &mut Vec<u8>, x: f32, y: f32| {
        let p = (x.clamp(-16_000.0, 16_000.0).round() as i32, y.clamp(-16_000.0, 16_000.0).round() as i32);
        integer(out, p.0 - pen.0);
        integer(out, p.1 - pen.1);
        pen = p;
    };
    let mut last = sk::Point::zero();
    for s in g.shape.iter().flat_map(|p| p.segments()) {
        match s {
            sk::PathSegment::MoveTo(p) => {
                to(&mut out, p.x, p.y);
                out.push(21);
                last = p;
            }
            sk::PathSegment::LineTo(p) => {
                to(&mut out, p.x, p.y);
                out.push(5);
                last = p;
            }
            sk::PathSegment::QuadTo(c, p) => {
                to(&mut out, last.x + (c.x - last.x) * 2.0 / 3.0, last.y + (c.y - last.y) * 2.0 / 3.0);
                to(&mut out, p.x + (c.x - p.x) * 2.0 / 3.0, p.y + (c.y - p.y) * 2.0 / 3.0);
                to(&mut out, p.x, p.y);
                out.push(8);
                last = p;
            }
            sk::PathSegment::CubicTo(a, b, p) => {
                to(&mut out, a.x, a.y);
                to(&mut out, b.x, b.y);
                to(&mut out, p.x, p.y);
                out.push(8);
                last = p;
            }
            sk::PathSegment::Close => {}
        }
    }
    out.push(14);
    out
}

/// A CFF font with numbers in place of glyph names, as in Adobe Technical Note 5176.
fn cff(name: &str, glyphs: &[Glyph], bbox: [i32; 4]) -> Vec<u8> {
    let nothing = Glyph { shape: None, width: 0.0, text: String::new() };
    let chars: Vec<Vec<u8>> = std::iter::once(&nothing).chain(glyphs).map(drawn).collect();
    let chars = list(&chars);
    let count = glyphs.len() as u16 + 1;
    let top = |at: [usize; 4]| {
        let mut d = Vec::new();
        // Adobe and Identity are the first two strings of the font itself.
        integer(&mut d, 391);
        integer(&mut d, 392);
        integer(&mut d, 0);
        d.extend([12, 30]);
        bbox.iter().for_each(|v| integer(&mut d, *v));
        d.push(5);
        wide(&mut d, count as usize);
        d.extend([12, 34]);
        for (v, op) in at.into_iter().zip([&[15u8][..], &[12, 37], &[17], &[12, 36]]) {
            wide(&mut d, v);
            d.extend_from_slice(op);
        }
        list(&[d])
    };
    let mut out = vec![1, 0, 4, 4];
    out.extend(list(&[name.as_bytes()]));
    let strings = list(&["Adobe", "Identity"]);
    let start = out.len() + top([0; 4]).len() + strings.len() + 2;
    let mut charset = vec![2, 0, 1];
    charset.extend((count - 2).to_be_bytes());
    let mut select = vec![3, 0, 1, 0, 0, 0];
    select.extend(count.to_be_bytes());
    let private = {
        let mut p = Vec::new();
        integer(&mut p, 0);
        p.push(20);
        integer(&mut p, 0);
        p.push(21);
        p
    };
    let select_at = start + charset.len();
    let chars_at = select_at + select.len();
    let private_at = chars_at + chars.len();
    let array_at = private_at + private.len();
    let mut dict = Vec::new();
    integer(&mut dict, private.len() as i32);
    wide(&mut dict, private_at);
    dict.push(18);
    out.extend(top([start, select_at, chars_at, array_at]));
    out.extend(strings);
    out.extend([0, 0]);
    out.extend(charset);
    out.extend(select);
    out.extend(chars);
    out.extend(private);
    out.extend(list(&[dict]));
    out
}
