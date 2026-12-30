//! Text content, images and SVG files.

use std::io::Cursor;
use std::sync::Arc;

use image::{DynamicImage, ImageFormat, ImageReader};
use sha2::{Digest, Sha256};
use vds_doc::{Affine, ImageScaleMode, Node, NodeId, NodeKind, Paint, PaintKind, Rect, TextProps, Vec2, replace_text_range};
use vds_engine::layout;
use vds_svg::SvgNodes;

use super::*;
use crate::editor::{EditError, EditResult, Editor, edit_each, refit_text, to_local};

pub const MAX_IMAGE_SIDE: u32 = 16_384;
pub const MAX_IMAGE_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_SVG_BYTES: usize = 8 * 1024 * 1024;
const MAX_SVG_LEVELS: usize = 1000;
const SVG_STACK: usize = 64 * 1024 * 1024;
/// The endings of pictures that can be placed.
pub const IMAGE_FILES: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];
/// Above this a decoded image would take more than half a gigabyte of memory.
const MAX_IMAGE_PIXELS: u64 = 1 << 27;
/// WebP and GIF files are decoded at once, and a small file can hold a very large picture.
const MAX_CONVERTED_PIXELS: u64 = 1 << 26;

#[derive(Clone, Debug, PartialEq)]
pub struct ImageInfo {
    /// The key of the image in [`Document::images`].
    pub hash: String,
    pub size: Vec2,
}

impl Editor {
    /// Replaces the whole text of a text layer. It keeps the style of its first character.
    pub fn set_text(&mut self, id: NodeId, text: &str) -> EditResult {
        self.transact(|doc, tx| {
            if !matches!(layer(doc, id)?.kind, NodeKind::Text(_)) {
                return Err(EditError::invalid("This layer has no text."));
            }
            let text = clean_text(text);
            if let Some(NodeKind::Text(t)) = tx.ed.node(doc, id).map(|n| &mut n.kind)
                && t.content != text
            {
                replace_all(t, &text);
            }
            refit_text(doc, &mut tx.ed, id);
            layout::relayout_around(doc, &mut tx.ed, id);
            Ok(())
        })?;
        Ok(())
    }

    /// Stores a picture in the document, as PNG or JPEG, which every version of the app reads.
    /// WebP and GIF files are converted. This is no undo step: an image that no layer uses is not saved.
    pub fn add_image(&mut self, bytes: Vec<u8>) -> EditResult<ImageInfo> {
        let bytes = storable(bytes)?;
        let info = check_image(&bytes)?;
        self.doc.images.entry(info.hash.clone()).or_insert_with(|| Arc::new(bytes));
        Ok(info)
    }

    /// Adds an image as a rectangle in its own size, with its centre at the page point `at`.
    pub fn insert_image(&mut self, bytes: Vec<u8>, name: &str, parent: NodeId, at: Vec2) -> EditResult<NodeId> {
        check_room(&self.doc, parent, &[])?;
        page_inverse(&self.doc, parent)?;
        let info = self.add_image(bytes)?;
        let c = to_local(&self.doc, parent, at);
        let mut n = Node::rectangle(NodeId(0), Rect::new((c.x - info.size.x / 2.).round(), (c.y - info.size.y / 2.).round(), info.size.x, info.size.y));
        n.name = match name.trim() {
            "" => unique_name(&self.doc, "Image"),
            name => name.to_string(),
        };
        n.fills = vec![image_paint(info.hash)];
        self.insert(n, parent, None)
    }

    /// Fills layers with a picture.
    pub fn set_image_fill(&mut self, ids: &[NodeId], bytes: Vec<u8>) -> EditResult {
        check_layers(&self.doc, ids)?;
        if ids.iter().any(|id| self.doc.get(*id).is_some_and(|n| matches!(n.kind, NodeKind::Group | NodeKind::Line))) {
            return Err(EditError::invalid("Groups and lines cannot have an image fill."));
        }
        let paint = image_paint(self.add_image(bytes)?.hash);
        self.transact(|doc, tx| {
            edit_each(doc, &mut tx.ed, ids, &mut |n| match &mut n.kind {
                NodeKind::Text(t) => {
                    t.style.fills = vec![paint.clone()];
                    t.runs.iter_mut().for_each(|r| r.style.fills = vec![paint.clone()]);
                }
                _ => n.fills = vec![paint.clone()],
            });
            Ok(())
        })?;
        Ok(())
    }

    /// Adds an SVG as a frame of editable layers with its top left corner at the page point `at`.
    pub fn import_svg(&mut self, svg: &str, name: &str, parent: NodeId, at: Vec2) -> EditResult<NodeId> {
        self.import_svg_with_notes(svg, name, parent, at).map(|(id, _)| id)
    }

    /// Like [`Editor::import_svg`], and says in sentences what looks different from the SVG.
    pub fn import_svg_with_notes(&mut self, svg: &str, name: &str, parent: NodeId, at: Vec2) -> EditResult<(NodeId, Vec<String>)> {
        check_room(&self.doc, parent, &[])?;
        page_inverse(&self.doc, parent)?;
        let mut out = read_svg(&mut self.doc, svg, name)?;
        let p = to_local(&self.doc, parent, at);
        if let Some(root) = out.nodes.first_mut() {
            root.transform = Affine::translate(p.x, p.y);
        }
        let id = self.insert_tree(out.nodes, parent, None)?;
        for (key, bytes) in out.images {
            self.doc.images.entry(key).or_insert(bytes);
        }
        Ok((id, out.notes))
    }
}

pub(crate) fn read_svg(doc: &mut Document, svg: &str, name: &str) -> EditResult<SvgNodes> {
    if svg.len() > MAX_SVG_BYTES {
        return Err(EditError::invalid("The SVG is larger than 8 MB."));
    }
    let name = if name.trim().is_empty() { "SVG" } else { name.trim() };
    if is_nested_deeper(svg, MAX_SVG_LEVELS) {
        return Err(EditError::invalid("The elements of the SVG are nested too deeply."));
    }
    on_large_stack(|| vds_svg::svg_to_nodes(svg, name, &mut || doc.alloc_id()).map_err(|e| EditError::invalid(format!("The SVG cannot be read: {e}."))))
}

/// Runs the recursive SVG reader where small stacks of the calling thread do not matter.
fn on_large_stack<T: Send>(f: impl FnOnce() -> EditResult<T> + Send) -> EditResult<T> {
    std::thread::scope(|s| {
        let thread = std::thread::Builder::new().stack_size(SVG_STACK).spawn_scoped(s, f);
        thread.ok().and_then(|t| t.join().ok()).unwrap_or_else(|| Err(EditError::invalid("The SVG cannot be read.")))
    })
}

/// Whether elements are nested deeper than `limit`, found without recursion.
fn is_nested_deeper(svg: &str, limit: usize) -> bool {
    let mut depth = 0_usize;
    let mut rest = svg;
    while let Some(at) = rest.find('<') {
        rest = &rest[at..];
        let past = |end: &str| rest.find(end).map_or("", |i| &rest[i + end.len()..]);
        if rest.starts_with("<!--") {
            rest = past("-->");
        } else if rest.starts_with("<![CDATA[") {
            rest = past("]]>");
        } else if rest.starts_with("<?") {
            rest = past("?>");
        } else if rest.starts_with("<!DOCTYPE") {
            rest = &rest[tag_end(rest, "[>")..];
        } else if rest.starts_with("<!") {
            // The value of an entity can hold elements too.
            let end = tag_end(rest, ">");
            if rest[..end].split_once(['"', '\'']).is_some_and(|(_, value)| is_nested_deeper(value, limit)) {
                return true;
            }
            rest = &rest[end..];
        } else if rest.starts_with("</") {
            depth = depth.saturating_sub(1);
            rest = &rest[2..];
        } else {
            let end = tag_end(rest, ">");
            if !rest[..end].ends_with('/') {
                depth += 1;
            }
            if depth > limit {
                return true;
            }
            rest = &rest[end..];
        }
    }
    false
}

/// Where the first of `ends` is in the tag at the start of `s`, past quoted values.
fn tag_end(s: &str, ends: &str) -> usize {
    let mut quote = None;
    for (i, b) in s.bytes().enumerate() {
        match (quote, b) {
            (Some(q), _) if q == b => quote = None,
            (None, b'"' | b'\'') => quote = Some(b),
            (None, b) if ends.as_bytes().contains(&b) => return i,
            _ => {}
        }
    }
    s.len()
}

pub(super) fn image_paint(image_ref: String) -> Paint {
    Paint { kind: PaintKind::Image { image_ref, scale_mode: ImageScaleMode::Fill, props: Default::default() }, ..Paint::solid(vds_doc::Color::WHITE) }
}

/// The first frame of a WebP or GIF file as PNG. Other files stay as they are.
fn storable(bytes: Vec<u8>) -> EditResult<Vec<u8>> {
    let format = image::guess_format(&bytes).ok().filter(|f| matches!(f, ImageFormat::WebP | ImageFormat::Gif));
    let Some(format) = format.filter(|_| bytes.len() <= MAX_IMAGE_BYTES) else { return Ok(bytes) };
    let unreadable = |_| EditError::invalid("The image cannot be read.");
    let reader = || ImageReader::with_format(Cursor::new(bytes.as_slice()), format);
    let (w, h) = reader().into_dimensions().map_err(unreadable)?;
    check_size(w, h, MAX_CONVERTED_PIXELS)?;
    let picture = reader().decode().map_err(unreadable)?;
    let mut out = Cursor::new(Vec::new());
    let clear = picture.as_rgba8().is_some_and(|p| p.pixels().any(|p| p.0[3] < 255));
    let picture: DynamicImage = if clear { picture } else { picture.into_rgb8().into() };
    picture.write_to(&mut out, ImageFormat::Png).map_err(unreadable)?;
    if out.get_ref().len() > MAX_IMAGE_BYTES && !clear {
        // A large photo without transparent parts fits as JPEG.
        out = Cursor::new(Vec::new());
        picture.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 94)).map_err(unreadable)?;
    }
    Ok(out.into_inner())
}

fn check_size(w: u32, h: u32, most: u64) -> EditResult {
    if w == 0 || h == 0 {
        return Err(EditError::invalid("The image is empty."));
    }
    if w > MAX_IMAGE_SIDE || h > MAX_IMAGE_SIDE || u64::from(w) * u64::from(h) > most {
        return Err(EditError::invalid(format!("The image is too large: {w} by {h} pixels.")));
    }
    Ok(())
}

/// Reads the header of a stored PNG or JPEG file and names it by its content.
pub(crate) fn check_image(bytes: &[u8]) -> EditResult<ImageInfo> {
    let unreadable = |_| EditError::invalid("The image cannot be read.");
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(EditError::invalid("The image is larger than 32 MB."));
    }
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|e| unreadable(e.into()))?;
    if !matches!(reader.format(), Some(ImageFormat::Png | ImageFormat::Jpeg)) {
        return Err(EditError::invalid("Only PNG, JPEG, WebP and GIF images can be used."));
    }
    let (w, h) = reader.into_dimensions().map_err(unreadable)?;
    check_size(w, h, MAX_IMAGE_PIXELS)?;
    Ok(ImageInfo { hash: hex(&Sha256::digest(bytes)), size: Vec2::new(w as f32, h as f32) })
}

pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(super) fn clean_text(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n").chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect()
}

pub(super) fn replace_all(t: &mut TextProps, text: &str) {
    if let Some(first) = t.runs.iter().find(|r| r.start == 0 && r.end > 0) {
        t.style = first.style.clone();
    }
    t.runs.clear();
    let all = 0..t.content.len();
    replace_text_range(t, all, text);
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::testing::*;
    use super::*;
    use vds_doc::{Color, TextRun, TextStyle};

    pub fn picture(format: ImageFormat, w: u32, h: u32) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image::RgbImage::from_pixel(w, h, image::Rgb([200, 30, 30])).write_to(&mut out, format).unwrap();
        out.into_inner()
    }

    /// A PNG that only claims to be this large.
    fn claimed(w: u32, h: u32) -> Vec<u8> {
        let mut png = picture(ImageFormat::Png, 1, 1);
        png[16..20].copy_from_slice(&w.to_be_bytes());
        png[20..24].copy_from_slice(&h.to_be_bytes());
        let mut crc = u32::MAX;
        for b in &png[12..29] {
            crc ^= u32::from(*b);
            for _ in 0..8 {
                crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            }
        }
        png[29..33].copy_from_slice(&(!crc).to_be_bytes());
        png
    }

    #[test]
    fn text_is_replaced_and_fitted() {
        let mut e = editor();
        let page = e.page();
        let t = text(&mut e, page, "Hello world");
        let red = TextStyle { fills: vec![Paint::solid(Color::rgb(255, 0, 0))], ..Default::default() };
        let run = TextRun { start: 0, end: 5, style: red.clone() };
        e.edit_nodes(&[t], |n| {
            if let NodeKind::Text(t) = &mut n.kind {
                t.runs = vec![run.clone()];
            }
        })
        .unwrap();
        let before = e.node(t).unwrap().size;
        one_step(&mut e, |e| e.set_text(t, "One\r\nTwo\u{7} and a longer line").unwrap());
        let n = e.node(t).unwrap();
        let NodeKind::Text(props) = &n.kind else { panic!() };
        assert_eq!(props.content, "One\nTwo and a longer line");
        assert_eq!((props.style.clone(), props.runs.len()), (red, 0));
        assert!(n.size.x > before.x && n.size.y > before.y);
        let state = e.state();
        e.set_text(t, "One\nTwo and a longer line").unwrap();
        assert_eq!(e.state(), state);
        let r = rect(&mut e, page, 0., 0., 1., 1.);
        refused(&mut e, |e| e.set_text(r, "x"));
    }

    #[test]
    fn images_are_stored_once_by_content() {
        let mut e = editor();
        let png = picture(ImageFormat::Png, 40, 20);
        let a = e.add_image(png.clone()).unwrap();
        assert_eq!((a.hash.len(), a.size), (64, Vec2::new(40., 20.)));
        assert_eq!(e.add_image(png).unwrap(), a);
        assert_eq!(e.doc.images.len(), 1);
        assert!(!e.is_dirty());
        assert_eq!(e.add_image(picture(ImageFormat::Jpeg, 8, 9)).unwrap().size, Vec2::new(8., 9.));
    }

    #[test]
    fn webp_and_gif_are_stored_as_png() {
        let red = image::RgbaImage::from_pixel(6, 4, image::Rgba([200, 30, 30, 255]));
        let mut webp = Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(6, 4, image::Rgba([10, 20, 30, 128])).write_to(&mut webp, ImageFormat::WebP).unwrap();
        let mut moving = Vec::new();
        {
            let mut gif = image::codecs::gif::GifEncoder::new(&mut moving);
            let blue = image::RgbaImage::from_pixel(6, 4, image::Rgba([0, 0, 255, 255]));
            gif.encode_frames([red, blue].map(image::Frame::new)).unwrap();
        }
        for (bytes, first) in [(webp.into_inner(), [10, 20, 30, 128]), (moving, [200, 30, 30, 255])] {
            let mut e = editor();
            let info = e.add_image(bytes.clone()).unwrap();
            assert_eq!(info.size, Vec2::new(6., 4.));
            let stored = e.doc.images[&info.hash].clone();
            assert_eq!(image::guess_format(&stored).unwrap(), ImageFormat::Png);
            assert_eq!(check_image(&stored).unwrap(), info);
            let shown = image::load_from_memory(&stored).unwrap().to_rgba8().get_pixel(2, 2).0;
            assert!(shown.iter().zip(first).all(|(a, b)| a.abs_diff(b) < 6), "{shown:?}");
            let page = e.page();
            one_step(&mut e, |e| e.insert_image(bytes.clone(), "Moving", page, Vec2::ZERO).unwrap());
            assert!(e.add_image(bytes[..bytes.len() / 2].to_vec()).is_err());
        }
        // A tiny GIF that claims to be 16384 by 16384 pixels is refused before it is decoded.
        let mut huge = b"GIF89a\0\x40\0\x40\0\0\0".to_vec();
        huge.extend([0x2C, 0, 0, 0, 0, 0, 0x40, 0, 0x40, 0, 2, 0, 0x3B]);
        assert!(editor().add_image(huge).unwrap_err().to_string().contains("too large"));
    }

    #[test]
    fn other_files_and_huge_images_are_refused() {
        let mut e = editor();
        for bytes in
            [Vec::new(), b"GIF89a\x01\0\x01\0\0\0\0".to_vec(), b"<svg/>".to_vec(), picture(ImageFormat::Png, 4, 4)[..20].to_vec(), vec![0; MAX_IMAGE_BYTES + 1]]
        {
            assert!(e.add_image(bytes).is_err());
        }
        assert!(e.add_image(claimed(16_384, 100)).is_ok());
        assert!(e.add_image(claimed(16_385, 1)).unwrap_err().to_string().contains("16385"));
        assert!(e.add_image(claimed(16_384, 16_384)).is_err());
        assert_eq!(e.doc.images.len(), 1);
    }

    #[test]
    fn an_image_lands_around_its_point() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 100., 100., 200., 200.);
        let png = picture(ImageFormat::Png, 40, 20);
        let id = one_step(&mut e, |e| e.insert_image(png.clone(), "Photo", f, Vec2::new(150., 150.)).unwrap());
        assert_eq!(world(&e, id), [130., 140., 40., 20.]);
        assert_eq!(e.node(id).unwrap().name, "Photo");
        assert!(matches!(&e.node(id).unwrap().fills[0].kind, PaintKind::Image { image_ref, .. } if e.doc.images.contains_key(image_ref)));
        refused(&mut e, |e| e.insert_image(png.clone(), "", id, Vec2::ZERO));
        let t = text(&mut e, page, "Hi");
        one_step(&mut e, |e| e.set_image_fill(&[f, t], png.clone()).unwrap());
        assert!(matches!(e.node(f).unwrap().fills[0].kind, PaintKind::Image { .. }));
        assert!(e.node(t).unwrap().fills.is_empty());
        let g = e.group(&[id]).unwrap();
        refused(&mut e, |e| e.set_image_fill(&[g], png));
    }

    #[test]
    fn svg_becomes_layers() {
        let mut e = editor();
        let page = e.page();
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="30"><rect x="5" y="5" width="10" height="10" fill="#f00"/></svg>"##;
        let id = one_step(&mut e, |e| e.import_svg(svg, "Icon", page, Vec2::new(7., 8.)).unwrap());
        assert_eq!(world(&e, id), [7., 8., 40., 30.]);
        assert_eq!(e.node(id).unwrap().name, "Icon");
        assert!(!children(&e, id).is_empty());
        refused(&mut e, |e| e.import_svg("<svg", "x", page, Vec2::ZERO));
        refused(&mut e, |e| e.import_svg(&" ".repeat(MAX_SVG_BYTES + 1), "x", page, Vec2::ZERO));
    }

    #[test]
    fn deeply_nested_svg_files_are_refused() {
        let mut e = editor();
        let page = e.page();
        let nest = |open: &str, close: &str, n: usize| {
            format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9">{}<rect width="9" height="9"/>{}</svg>"#, open.repeat(n), close.repeat(n))
        };
        for (open, close) in [("<g>", "</g>"), ("<a x='/>'><!-- </a> -->", "</a>"), ("<svg><![CDATA[</svg>]]><path/>", "</svg>")] {
            let message = refused(&mut e, |e| e.import_svg(&nest(open, close, 100_000), "x", page, Vec2::ZERO));
            assert!(message.contains("nested"), "{message}");
        }
        let entity = format!(r#"<!DOCTYPE svg [<!ENTITY a "<g x=">]>{}"#, nest("<g>", "</g>", 100_000));
        assert!(refused(&mut e, |e| e.import_svg(&entity, "x", page, Vec2::ZERO)).contains("nested"));
        let entity = format!(r#"<!DOCTYPE svg [<!ENTITY a "{}{}">]>{}"#, "<g>".repeat(5000), "</g>".repeat(5000), nest("", "&a;", 1));
        assert!(refused(&mut e, |e| e.import_svg(&entity, "x", page, Vec2::ZERO)).contains("nested"));
        assert!(e.import_svg(&nest("<g>", "</g>", 400), "x", page, Vec2::ZERO).is_ok());
        assert!(e.import_svg(&nest("<g><!-- <g><g> --><path d='>' />", "</g>", 300), "x", page, Vec2::ZERO).is_ok());
        let chain: String = (0..5000).map(|i| format!("<g id='i{i}'><use href='#i{}'/></g>", i + 1)).collect();
        let _ = e.import_svg(&nest("", "", 0).replace("<rect", &format!("{chain}<rect")), "x", page, Vec2::ZERO);
    }

    #[test]
    fn a_panic_during_an_import_is_an_error() {
        let failed = on_large_stack(|| -> EditResult<()> { panic!("broken") });
        assert!(failed.unwrap_err().to_string().contains("cannot be read"));
        assert_eq!(on_large_stack(|| Ok(7)).unwrap(), 7);
    }
}
