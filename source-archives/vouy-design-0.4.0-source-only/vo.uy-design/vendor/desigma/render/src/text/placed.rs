//! Laid out text as glyphs of fonts with their places, for exporters that embed fonts.

use super::*;

/// One font as text is drawn with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FaceKey {
    id: fontdb::ID,
    weight: u16,
    slanted: bool,
}

#[derive(Clone, Debug)]
pub struct FaceInfo {
    /// The PostScript name.
    pub name: String,
    pub family: String,
    /// Whether the maker of the font lets files hold a part of it.
    pub embeddable: bool,
    pub italic: bool,
    pub monospaced: bool,
    /// In thousandths of the font size.
    pub ascent: f32,
    pub descent: f32,
    pub cap_height: f32,
}

#[derive(Clone, Debug)]
pub struct PlacedGlyph {
    pub style: usize,
    pub face: FaceKey,
    pub glyph: u16,
    /// Where the glyph starts on its baseline, in the space of the layer.
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub advance: f32,
    /// The characters it shows. The other glyphs of the same characters have none.
    pub text: String,
}

pub struct PlacedText {
    pub styles: Vec<d::TextStyle>,
    pub glyphs: Vec<PlacedGlyph>,
    /// Underlines, lines through text and bullets, with their style.
    pub shapes: Vec<(usize, sk::Path)>,
    /// All of a style as one outline.
    pub outlines: Vec<Option<sk::Path>>,
}

/// Lays out `props` in a box of `size` exactly as it is drawn.
pub fn placed_text(props: &TextProps, size: Vec2) -> PlacedText {
    let outlines = layout(props, size).paths.clone();
    with_fonts(|fonts| {
        let (shaper, paras, fl) = laid_out(fonts, props, size);
        let mut glyphs = Vec::new();
        let mut shapes = Vec::new();
        let mut add = |list: &[flow::PGlyph], text: &str, dx: f32, baseline: f32, skip: usize| {
            let mut last = None;
            for g in list.iter().filter(|g| g.end > skip) {
                let own = last != Some((g.start, g.end));
                last = Some((g.start, g.end));
                glyphs.push(PlacedGlyph {
                    style: g.style,
                    face: FaceKey { id: g.key.font_id, weight: g.key.font_weight.0, slanted: g.key.flags.contains(CacheKeyFlags::FAKE_ITALIC) },
                    glyph: g.key.glyph_id,
                    x: dx + g.x + g.fs * g.x_off,
                    y: baseline + g.y - g.fs * g.y_off,
                    size: g.fs,
                    advance: g.w,
                    text: if own { text.get(g.start..g.end).unwrap_or_default().to_string() } else { String::new() },
                });
            }
        };
        for (li, line) in fl.lines.iter().enumerate() {
            let para = &paras[line.para];
            for m in fl.markers.iter().filter(|m| m.line == li) {
                if m.shape.is_some() {
                    let mut pb = sk::PathBuilder::new();
                    marker_outline(fonts, &mut pb, m, line.baseline);
                    shapes.extend(pb.finish().map(|p| (m.style, p)));
                } else {
                    let label = para.marker.and_then(|k| k.label()).unwrap_or_default();
                    add(&m.glyphs, &label, m.x, line.baseline, 0);
                }
            }
            add(&line.glyphs, &para.text, 0.0, line.baseline, para.mark_len);
            for dc in &line.decos {
                for (offset, thickness) in [dc.underline, dc.strike].into_iter().flatten() {
                    let t = (thickness * dc.fs).max(1.0);
                    let bar = sk::Rect::from_xywh(dc.x0, line.baseline - offset * dc.fs, dc.x1 - dc.x0, t);
                    shapes.extend(bar.map(|r| (dc.style, sk::PathBuilder::from_rect(r))));
                }
            }
        }
        PlacedText { styles: shaper.styles, glyphs, shapes, outlines }
    })
}

/// The outline of a glyph with 1000 units to the font size, y going up.
pub fn glyph_shape(face: FaceKey, glyph: u16) -> Option<sk::Path> {
    let mut flags = CacheKeyFlags::DISABLE_HINTING;
    flags.set(CacheKeyFlags::FAKE_ITALIC, face.slanted);
    let key = cosmic_text::CacheKey::new(face.id, glyph, 1000.0, (0.0, 0.0), Weight(face.weight), flags).0;
    with_fonts(|f| {
        let cmds = f.swash.get_outline_commands_uncached(&mut f.fs, key)?;
        let mut pb = sk::PathBuilder::new();
        for c in cmds.iter() {
            match *c {
                Command::MoveTo(p) => pb.move_to(p.x, p.y),
                Command::LineTo(p) => pb.line_to(p.x, p.y),
                Command::QuadTo(a, p) => pb.quad_to(a.x, a.y, p.x, p.y),
                Command::CurveTo(a, b, p) => pb.cubic_to(a.x, a.y, b.x, b.y, p.x, p.y),
                Command::Close => pb.close(),
            }
        }
        pb.finish()
    })
}

pub fn face_info(face: FaceKey) -> Option<FaceInfo> {
    with_fonts(|f| {
        let db = f.fs.db();
        let info = db.face(face.id)?;
        let family = info.families.first().map(|(n, _)| n.clone()).unwrap_or_default();
        db.with_face_data(face.id, |data, index| {
            let font = ttf_parser::Face::parse(data, index).ok()?;
            let em = 1000.0 / font.units_per_em() as f32;
            // A font that says nothing about it may be embedded.
            let open = font.tables().os2.is_none() || (font.is_subsetting_allowed() && font.is_outline_embedding_allowed());
            Some(FaceInfo {
                name: info.post_script_name.clone(),
                family,
                embeddable: open && font.permissions() != Some(ttf_parser::Permissions::Restricted),
                italic: font.is_italic() || face.slanted,
                monospaced: font.is_monospaced(),
                ascent: font.ascender() as f32 * em,
                descent: font.descender() as f32 * em,
                cap_height: font.capital_height().unwrap_or(font.ascender()) as f32 * em,
            })
        })?
    })
}
