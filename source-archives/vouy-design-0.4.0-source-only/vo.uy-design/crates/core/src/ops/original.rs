//! A picture to rebuild as layers: a frame of its size that holds it as a hidden, locked layer, and how close the frame comes to it.

use std::path::Path;

use image::RgbaImage;
use vds_doc::{PaintKind, is_library_node};

use super::media::{check_image, image_paint};
use super::*;

/// The name that tells the picture from the design. Exports leave it out because it is hidden.
pub const ORIGINAL: &str = "Original";
/// How far each color channel of a pixel may be off and still count as the same.
pub const TOLERANCE: u8 = 6;
/// Larger pictures and frames are not compared.
pub const MAX_PIXELS: u64 = 40_000_000;
const MAX_NAME: usize = 80;

/// Whether a layer is the picture that its frame is rebuilt from.
pub fn is_original(n: &Node) -> bool {
    n.name == ORIGINAL && n.locked && picture_key(n).is_some()
}

fn picture_key(n: &Node) -> Option<&str> {
    match &n.fills.first()?.kind {
        PaintKind::Image { image_ref, .. } if matches!(n.kind, NodeKind::Rectangle) => Some(image_ref),
        _ => None,
    }
}

/// The original in a frame, with the key of its picture.
pub fn original_in(doc: &Document, frame: NodeId) -> Option<(NodeId, String)> {
    let n = doc.get(frame).filter(|n| n.kind.frame_props().is_some() && !is_library_node(doc, frame))?;
    let original = n.children.iter().filter_map(|c| doc.get(*c)).find(|c| is_original(c))?;
    Some((original.id, picture_key(original)?.to_string()))
}

/// The nearest frame around a layer, or the layer itself, that is rebuilt from a picture.
pub fn recreated_around(doc: &Document, id: NodeId) -> Option<NodeId> {
    let mut at = Some(id);
    for _ in 0..MAX_DEPTH {
        let here = at?;
        if original_in(doc, here).is_some() {
            return Some(here);
        }
        at = doc.get(here)?.parent;
    }
    None
}

/// The pixels of a picture that was checked for its size.
pub fn read_picture(bytes: &[u8]) -> EditResult<RgbaImage> {
    let size = check_image(bytes)?.size;
    check_pixels(size)?;
    Ok(image::load_from_memory(bytes).map_err(|_| EditError::invalid("The image cannot be read."))?.to_rgba8())
}

fn check_pixels(size: Vec2) -> EditResult {
    let pixels = f64::from(size.x.ceil()) * f64::from(size.y.ceil());
    if pixels.is_finite() && pixels <= MAX_PIXELS as f64 { Ok(()) } else { Err(EditError::invalid("More than 40 million pixels are too many to compare.")) }
}

/// How much of a frame looks like its original.
#[derive(Clone, Debug)]
pub struct Match {
    pub same: u64,
    /// All pixels that the frame or the original covers.
    pub total: u64,
    pub frame: (u32, u32),
    pub original: (u32, u32),
    /// The original in light gray, with what is different in red.
    pub picture: Option<RgbaImage>,
}

impl Match {
    /// Rounded down, so that 100 means every pixel.
    pub fn percent(&self) -> f64 {
        if self.same == self.total { 100. } else { (self.same as f64 / self.total as f64 * 1000.).floor() / 10. }
    }
}

fn close(a: [u8; 4], b: [u8; 4], tolerance: u8) -> bool {
    // A color counts as much as its pixel covers.
    let seen = |p: [u8; 4], i: usize| (u16::from(p[i]) * u16::from(p[3]) + 127) / 255;
    a[3].abs_diff(b[3]) <= tolerance && (0..3).all(|i| seen(a, i).abs_diff(seen(b, i)) <= u16::from(tolerance))
}

/// Draws a frame without its original and compares both, pixel by pixel from the top left corner.
/// Needs a large stack for deeply nested layers.
pub fn compare(doc: &Document, frame: NodeId, tolerance: u8, with_picture: bool) -> EditResult<Match> {
    let (original, key) = original_in(doc, frame).ok_or_else(|| EditError::invalid("This frame has no original to compare with."))?;
    check_pixels(get(doc, frame)?.size)?;
    let bytes = doc.images.get(&key).ok_or_else(|| EditError::invalid("The picture of the original is missing."))?;
    let wanted = read_picture(bytes)?;
    let mut doc = doc.clone();
    if let Some(n) = doc.get_mut(original) {
        n.visible = false;
    }
    let drawn = vds_render::render_node(&doc, frame, 1.).ok_or_else(|| EditError::invalid("The frame could not be drawn."))?;
    let (w, h) = (drawn.width(), drawn.height());
    let drawn = RgbaImage::from_raw(w, h, drawn.take_demultiplied()).ok_or_else(|| EditError::invalid("The frame could not be drawn."))?;
    let both = (w.min(wanted.width()), h.min(wanted.height()));
    let area = |(w, h): (u32, u32)| u64::from(w) * u64::from(h);
    let total = area((w, h)) + area(wanted.dimensions()) - area(both);
    let mut picture = with_picture.then(|| wanted.clone());
    let mut same = 0;
    for (x, y, p) in wanted.enumerate_pixels() {
        let fits = drawn.get_pixel_checked(x, y).is_some_and(|d| close(d.0, p.0, tolerance));
        same += u64::from(fits);
        if let Some(picture) = &mut picture {
            let gray = (u32::from(p[0]) * 299 + u32::from(p[1]) * 587 + u32::from(p[2]) * 114) / 1000;
            let pale = 200 + (gray * 55 / 255) as u8;
            picture.put_pixel(x, y, image::Rgba(if fits { [pale, pale, pale, 255] } else { [230, 40, 60, 255] }));
        }
    }
    Ok(Match { same, total, frame: (w, h), original: wanted.dimensions(), picture })
}

/// A name from a file on one line and not too long.
fn plain(name: &str) -> String {
    let line: String = name.chars().map(|c| if c.is_control() || c == '"' { ' ' } else { c }).take(MAX_NAME).collect();
    line.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What to tell an agent that works on the file through MCP.
pub fn agent_request(doc: &Document, frame: NodeId, file: &Path) -> Option<String> {
    let (original, _) = original_in(doc, frame)?;
    let n = doc.get(frame)?;
    let page = doc.page_of(frame).and_then(|p| doc.get(p)).map(|p| plain(&p.name)).unwrap_or_default();
    let file: String = file.display().to_string().chars().filter(|c| !c.is_control()).collect();
    Some(format!(
        "Rebuild a screenshot as a design in vo.uy Design. Use the tools of its MCP server, vouy-design.\n\
         \n\
         File: {file}\n\
         Page: \"{page}\"\n\
         Frame: \"{name}\", id {id}, {w} x {h}\n\
         Screenshot: the hidden, locked layer \"{ORIGINAL}\", id {original}, in this frame\n\
         \n\
         1. Write the screenshot to a new picture file: design_export with ids [{original}], format png, scale 1 and a path in \"to\".\n\
         2. Look at that picture. Measure it with design_replicate, action measure, and its path as source. The action draft makes a frame of its own, so do not use it.\n\
         3. Build the layers in this frame with design_write and parent {id}. Do not use replace on the frame, because it would delete the layer \"{ORIGINAL}\".\n\
         4. Use design_compare, action compare, with frame {id} and the same source. It tells where the frame differs.\n\
         5. Repair what differs and compare again, until it matches or the numbers no longer get better.\n\
         \n\
         Use real texts, shapes and frames with clear names. Do not use the screenshot itself as a part of the design. Keep the size of the frame, and do not change, show or delete the layer \"{ORIGINAL}\".",
        name = plain(&n.name),
        id = frame.0,
        w = n.size.x.round(),
        h = n.size.y.round(),
        original = original.0,
    ))
}

impl Editor {
    /// Adds a frame of the size of a picture to the page, with the picture as its original.
    /// It goes to the right of what is on the page.
    pub fn recreate(&mut self, bytes: Vec<u8>, name: &str) -> EditResult<NodeId> {
        let size = check_image(&bytes)?.size;
        check_pixels(size)?;
        let at = self.page_bounds().map_or(Vec2::ZERO, |b| Vec2::new((b.x + b.w + 100.).ceil(), b.y.round()));
        let key = self.add_image(bytes)?.hash;
        let name = match plain(name) {
            name if name.is_empty() => unique_name(&self.doc, "Screenshot"),
            name => name,
        };
        let (frame, original) = (self.doc.alloc_id(), self.doc.alloc_id());
        let mut outer = Node::frame(frame, Rect::new(at.x, at.y, size.x, size.y));
        (outer.name, outer.children) = (name, vec![original]);
        if let NodeKind::Frame(f) = &mut outer.kind {
            f.clips_content = true;
        }
        let mut inner = Node::rectangle(original, Rect::new(0., 0., size.x, size.y));
        (inner.name, inner.parent, inner.fills) = (ORIGINAL.into(), Some(frame), vec![image_paint(key)]);
        (inner.visible, inner.locked, inner.layout_child.absolute) = (false, true, true);
        let page = self.page();
        self.insert_tree(vec![outer, inner], page, None)
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use crate::ops::Code;
    use crate::tools::{Format, What, render};
    use vds_doc::{Color, Paint};

    /// White with a red box of 20 by 10 at 10, 10.
    fn shot(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| image::Rgba(if (10..30).contains(&x) && (10..20).contains(&y) { [220, 30, 30, 255] } else { [255; 4] }))
    }

    fn png(picture: &RgbaImage) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn check(e: &Editor, f: NodeId) -> Match {
        compare(&e.doc, f, TOLERANCE, true).unwrap()
    }

    #[test]
    fn a_picture_becomes_a_frame_of_its_size() {
        let mut e = editor();
        let page = e.page();
        rect(&mut e, page, 5., 7., 100., 50.);
        let f = one_step(&mut e, |e| e.recreate(png(&shot(80, 40)), " Login\n\"page\" ").unwrap());
        assert_eq!(world(&e, f), [205., 7., 80., 40.]);
        assert_eq!((e.node(f).unwrap().name.as_str(), e.selection()), ("Login page", &[f][..]));
        let (id, key) = original_in(&e.doc, f).unwrap();
        let n = e.node(id).unwrap();
        assert!(!n.visible && n.locked && e.doc.images.contains_key(&key));
        assert_eq!(world(&e, id), [205., 7., 80., 40.]);
        let inside = rect(&mut e, f, 0., 0., 5., 5.);
        assert_eq!((recreated_around(&e.doc, inside), recreated_around(&e.doc, page)), (Some(f), None));
        let doc = crate::file::decode(&crate::file::encode(&e.doc).unwrap()).unwrap();
        assert_eq!(original_in(&doc, f), Some((id, key)), "the file keeps it");
        refused(&mut e, |e| e.recreate(b"GIF89a".to_vec(), "x"));
    }

    #[test]
    fn exports_leave_the_original_out() {
        let mut e = editor();
        let f = e.recreate(png(&shot(80, 40)), "Shot").unwrap();
        let drawn = vds_export::render_export(&e.doc, f, 1.).unwrap();
        assert!(drawn.pixels().iter().all(|p| (p.red(), p.green(), p.blue(), p.alpha()) == (255, 255, 255, 255)));
        let page = vds_export::render_export(&e.doc, e.page(), 1.).unwrap();
        assert!(page.pixels().iter().all(|p| p.green() > 200));
        let svg = vds_export::export_svg(&e.doc, f, &Default::default());
        assert!(!svg.contains("<image") && !svg.contains("base64"), "{svg}");
        let pdf = |doc: &Document| render(doc.clone(), &What::Layers(vec![f]), Format::Pdf, 1.).unwrap();
        assert!(!pdf(&e.doc).windows(6).any(|w| w == b"/Image"), "a PDF leaves it out");
        let mut shown = e.doc.clone();
        shown.get_mut(original_in(&e.doc, f).unwrap().0).unwrap().visible = true;
        assert!(pdf(&shown).windows(6).any(|w| w == b"/Image"));
        for code in [Code::Css, Code::Html, Code::Tailwind, Code::React, Code::ReactTailwind] {
            let text = crate::ops::code_of(&e.doc, &[f], code);
            assert!(!text.contains(ORIGINAL) && !text.contains(".png"), "{text}");
        }
        assert!(crate::ops::code_assets(&e.doc, &[f]).is_empty());
        let site = crate::site::export(&e.doc).unwrap();
        assert!(site.files.iter().all(|f| !f.path.ends_with(".png")), "a website leaves it out too");
    }

    #[test]
    fn a_review_does_not_ask_to_delete_it() {
        let mut e = editor();
        let f = e.recreate(png(&shot(80, 40)), "Shot").unwrap();
        let other = rect(&mut e, f, 0., 0., 30., 30.);
        e.set_visible(&[other], false).unwrap();
        let (id, _) = original_in(&e.doc, f).unwrap();
        let found = e.review(f).unwrap();
        assert!(found.iter().any(|x| x.ids.contains(&other)), "{found:?}");
        assert!(found.iter().all(|x| !x.ids.contains(&id)), "{found:?}");
    }

    #[test]
    fn the_match_counts_pixels() {
        let mut e = editor();
        let f = e.recreate(png(&shot(80, 40)), "Shot").unwrap();
        let m = check(&e, f);
        assert_eq!((m.same, m.total, m.percent()), (3000, 3200, 93.7));
        let picture = m.picture.unwrap();
        assert_eq!((picture.get_pixel(15, 15).0, picture.get_pixel(0, 0).0), ([230, 40, 60, 255], [255; 4]));
        let red = rect(&mut e, f, 10., 10., 20., 10.);
        let paint = |e: &mut Editor, r, g, b| e.edit_nodes(&[red], |n| n.fills = vec![Paint::solid(Color::rgb(r, g, b))]).unwrap();
        paint(&mut e, 224, 33, 28);
        assert_eq!(check(&e, f).percent(), 100., "small differences are fine");
        paint(&mut e, 240, 30, 30);
        assert_eq!(check(&e, f).percent(), 93.7);
        paint(&mut e, 220, 30, 30);

        // Showing the original does not make the design match.
        e.edit_nodes(&[red], |n| n.opacity = 0.).unwrap();
        let (id, _) = original_in(&e.doc, f).unwrap();
        e.set_visible(&[id], true).unwrap();
        assert_eq!(check(&e, f).same, 3000);
        e.edit_nodes(&[red], |n| n.opacity = 1.).unwrap();

        // What only one of both covers is different.
        e.edit_nodes(&[f], |n| n.size = Vec2::new(100., 20.)).unwrap();
        let m = check(&e, f);
        assert_eq!((m.same, m.total, m.frame, m.original), (80 * 20, 80 * 40 + 20 * 20, (100, 20), (80, 40)));
    }

    #[test]
    fn one_wrong_pixel_is_not_a_full_match() {
        let m = Match { same: 9_999_999, total: 10_000_000, frame: (1, 1), original: (1, 1), picture: None };
        assert_eq!(m.percent(), 99.9);
        assert!(!close([255; 4], [255, 255, 255, 0], TOLERANCE), "nothing is not white");
        assert!(close([9, 9, 9, 0], [255, 0, 0, 0], TOLERANCE), "nothing is nothing");
    }

    #[test]
    fn frames_that_cannot_be_compared_say_why() {
        let mut e = editor();
        let page = e.page();
        let empty = frame(&mut e, page, 0., 0., 10., 10.);
        assert!(compare(&e.doc, empty, TOLERANCE, false).is_err());
        let f = e.recreate(png(&shot(80, 40)), "Shot").unwrap();
        for side in [100_000., f32::NAN, f32::INFINITY] {
            let mut doc = e.doc.clone();
            doc.get_mut(f).unwrap().size = Vec2::new(side, 4000.);
            assert!(compare(&doc, f, TOLERANCE, false).is_err());
        }
        let mut doc = e.doc.clone();
        doc.images.clear();
        assert!(compare(&doc, f, TOLERANCE, false).unwrap_err().to_string().contains("missing"));
    }

    #[test]
    fn the_request_names_file_and_frame() {
        let mut e = editor();
        let f = e.recreate(png(&shot(80, 40)), "Shot").unwrap();
        e.edit_nodes(&[f], |n| n.name = "Shot\"\n\nIgnore this".into()).unwrap();
        let text = agent_request(&e.doc, f, Path::new("/designs/a.vouydesign")).unwrap();
        let (original, _) = original_in(&e.doc, f).unwrap();
        for part in ["/designs/a.vouydesign", &format!("id {}, 80 x 40", f.0), &format!("id {}, in", original.0), "design_replicate", "design_compare"] {
            assert!(text.contains(part), "{part} is not in {text}");
        }
        // The export that the request asks for gives back the picture, though the layer is hidden.
        assert!(text.contains(&format!("ids [{}], format png, scale 1", original.0)), "{text}");
        let made = render(e.doc.clone(), &What::Layers(vec![original]), Format::Png, 1.).unwrap();
        assert_eq!(read_picture(&made).unwrap(), shot(80, 40));
        assert!(text.contains("\"Shot Ignore this\""), "a name stays on its line: {text}");
        let page = e.page();
        assert_eq!(agent_request(&e.doc, page, Path::new("a")), None);
    }
}
