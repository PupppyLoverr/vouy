//! Takes the plain background away from a picture, like a product photo on white.

use std::io::Cursor;

use image::{ImageFormat, RgbaImage};
use vds_doc::PaintKind;

use super::media::check_image;
use super::*;

/// How far a colour may be from the background, of 255 in each channel.
pub const TOLERANCE: std::ops::RangeInclusive<f32> = 1. ..=120.;
const MAX_PIXELS: u64 = 40_000_000;
/// The part of the edge that has to be the background.
const EVEN: f32 = 0.6;

fn apart(p: [u8; 4], q: [f32; 3]) -> f32 {
    (0..3).map(|i| (p[i] as f32 - q[i]).powi(2)).sum::<f32>().sqrt()
}

/// The picture as a PNG without the background that reaches in from its edges.
pub fn cut_out(bytes: &[u8], tolerance: f32) -> EditResult<Vec<u8>> {
    if !TOLERANCE.contains(&tolerance) {
        return Err(EditError::invalid("The tolerance has to be from 1 to 120."));
    }
    check_image(bytes)?;
    let mut picture = image::load_from_memory(bytes).map_err(|_| EditError::invalid("The image cannot be read."))?.to_rgba8();
    let (w, h) = picture.dimensions();
    if w as u64 * h as u64 > MAX_PIXELS {
        return Err(EditError::invalid("The picture has more than 40 million pixels."));
    }
    let back = backdrop(&picture, tolerance)?;
    let outside = flood(&picture, back, tolerance);
    soften(&mut picture, &outside, back);
    let mut out = Cursor::new(Vec::new());
    picture.write_to(&mut out, ImageFormat::Png).map_err(|_| EditError::invalid("The picture could not be written."))?;
    Ok(out.into_inner())
}

fn edge(w: u32, h: u32) -> impl Iterator<Item = (u32, u32)> {
    let rows = (0..w).flat_map(move |x| [(x, 0), (x, h - 1)]);
    rows.chain((0..h).flat_map(move |y| [(0, y), (w - 1, y)]))
}

/// The colour that most of the edge has.
fn backdrop(picture: &RgbaImage, tolerance: f32) -> EditResult<[f32; 3]> {
    let (w, h) = picture.dimensions();
    let pixels: Vec<[u8; 4]> = edge(w, h).map(|(x, y)| picture.get_pixel(x, y).0).collect();
    if pixels.iter().filter(|p| p[3] < 128).count() * 2 > pixels.len() {
        return Err(EditError::invalid("This picture has no background any more."));
    }
    let mut counts = std::collections::BTreeMap::<[u8; 3], usize>::new();
    for p in &pixels {
        *counts.entry([p[0] >> 4, p[1] >> 4, p[2] >> 4]).or_default() += 1;
    }
    let most = counts.into_iter().max_by_key(|(_, n)| *n).map(|(k, _)| k).unwrap_or_default();
    let mid = most.map(|v| (v as f32) * 16. + 8.);
    let near: Vec<&[u8; 4]> = pixels.iter().filter(|p| apart(**p, mid) < tolerance + 14.).collect();
    if (near.len() as f32) < pixels.len() as f32 * EVEN {
        return Err(EditError::invalid("The background of this picture is not plain enough to take it away."));
    }
    Ok(std::array::from_fn(|i| near.iter().map(|p| p[i] as f32).sum::<f32>() / near.len() as f32))
}

/// Which pixels can be reached from the edge over the background.
fn flood(picture: &RgbaImage, back: [f32; 3], tolerance: f32) -> Vec<bool> {
    let (w, h) = picture.dimensions();
    let mut outside = vec![false; (w * h) as usize];
    let mut open: Vec<(u32, u32)> = Vec::new();
    let mut visit = |x: u32, y: u32, open: &mut Vec<(u32, u32)>| {
        let at = (y * w + x) as usize;
        let p = picture.get_pixel(x, y).0;
        if !outside[at] && (p[3] < 8 || apart(p, back) <= tolerance) {
            outside[at] = true;
            open.push((x, y));
        }
    };
    for (x, y) in edge(w, h) {
        visit(x, y, &mut open);
    }
    while let Some((x, y)) = open.pop() {
        if x > 0 {
            visit(x - 1, y, &mut open);
        }
        if y > 0 {
            visit(x, y - 1, &mut open);
        }
        if x + 1 < w {
            visit(x + 1, y, &mut open);
        }
        if y + 1 < h {
            visit(x, y + 1, &mut open);
        }
    }
    outside
}

/// How far around an edge pixel the full colour of the picture is looked for.
const REACH: u32 = 2;

/// Clears the background, and takes its colour out of the pixels next to it, which are a mix of both.
fn soften(picture: &mut RgbaImage, outside: &[bool], back: [f32; 3]) {
    let (w, h) = picture.dimensions();
    let around = |x: u32, y: u32, r: u32| {
        let (xs, ys) = (x.saturating_sub(r)..=(x + r).min(w - 1), y.saturating_sub(r)..=(y + r).min(h - 1));
        ys.flat_map(move |y| xs.clone().map(move |x| (x, y)))
    };
    let out = |(x, y): (u32, u32)| outside[(y * w + x) as usize];
    let before = picture.clone();
    for (x, y, p) in picture.enumerate_pixels_mut() {
        if out((x, y)) {
            p.0 = [0; 4];
        } else if around(x, y, 1).any(out) {
            let inner = around(x, y, REACH).filter(|at| !out(*at)).map(|(x, y)| before.get_pixel(x, y).0);
            let Some(full) = inner.max_by(|a, b| apart(*a, back).total_cmp(&apart(*b, back))) else { continue };
            let way: [f32; 3] = std::array::from_fn(|i| full[i] as f32 - back[i]);
            let length = way.iter().map(|v| v * v).sum::<f32>();
            let part = (0..3).map(|i| (p.0[i] as f32 - back[i]) * way[i]).sum::<f32>() / length.max(1.);
            if part < 0.97 {
                p.0 = [full[0], full[1], full[2], (p.0[3] as f32 * part.clamp(0., 1.)).round() as u8];
            }
        }
    }
}

impl Editor {
    /// Shows other bytes in place of a picture, with the same crop and colours, wherever these layers have it.
    pub fn swap_picture(&mut self, ids: &[NodeId], old: &str, bytes: Vec<u8>) -> EditResult {
        check_layers(&self.doc, ids)?;
        let has =
            |id: &NodeId| self.doc.get(*id).is_some_and(|n| n.fills.iter().any(|p| matches!(&p.kind, PaintKind::Image { image_ref, .. } if image_ref == old)));
        if !ids.iter().any(has) {
            return Err(EditError::invalid("The picture is not in this layer any more."));
        }
        let new = self.add_image(bytes)?.hash;
        self.edit_nodes(ids, |n| {
            for p in &mut n.fills {
                if let PaintKind::Image { image_ref, .. } = &mut p.kind
                    && image_ref == old
                {
                    image_ref.clone_from(&new);
                }
            }
        })
        .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use image::Rgba;

    fn png(picture: &RgbaImage) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        picture.write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    /// A red disc with a white hole on an almost white background.
    fn disc() -> RgbaImage {
        RgbaImage::from_fn(80, 80, |x, y| {
            let d = (x as f32 - 39.5).hypot(y as f32 - 39.5);
            let mix = |a: f32| {
                let v = |c: f32, b: f32| (c * a + b * (1. - a)) as u8;
                Rgba([v(200., 246.), v(30., 246. + (x % 3) as f32), v(40., 246.), 255])
            };
            if d < 8. { Rgba([246, 246, 246, 255]) } else { mix((30.5 - d).clamp(0., 1.)) }
        })
    }

    #[test]
    fn a_plain_background_goes_and_holes_stay() {
        let out = image::load_from_memory(&cut_out(&png(&disc()), 24.).unwrap()).unwrap().to_rgba8();
        assert_eq!(out.dimensions(), (80, 80));
        assert_eq!(out.get_pixel(2, 2).0[3], 0);
        assert_eq!(out.get_pixel(39, 20).0, [200, 30, 40, 255]);
        assert_eq!(out.get_pixel(40, 40).0[3], 255, "white inside is part of the picture");
        // No light seam: what is half see-through has the colour of the disc.
        let edge: Vec<_> = out.pixels().filter(|p| (30..225).contains(&p.0[3])).collect();
        assert!(!edge.is_empty() && edge.iter().all(|p| p.0[1] < 60), "{edge:?}");
        assert!(cut_out(&png(&out), 24.).unwrap_err().to_string().contains("no background"));
    }

    #[test]
    fn busy_pictures_and_bad_numbers_are_refused() {
        let busy = RgbaImage::from_fn(40, 40, |x, y| Rgba([(x * 6) as u8, (y * 6) as u8, ((x * y) % 255) as u8, 255]));
        assert!(cut_out(&png(&busy), 24.).unwrap_err().to_string().contains("plain enough"));
        assert!(cut_out(&png(&disc()), f32::NAN).is_err());
        assert!(cut_out(b"nothing", 24.).is_err());
        assert!(cut_out(&png(&RgbaImage::from_pixel(1, 1, Rgba([9, 9, 9, 255]))), 24.).is_ok());
    }

    #[test]
    fn the_new_picture_takes_the_place_of_the_old() {
        let mut e = editor();
        let page = e.page();
        let id = e.insert_image(png(&disc()), "Disc", page, Vec2::ZERO).unwrap();
        let hash = |e: &Editor| match &e.node(id).unwrap().fills[0].kind {
            PaintKind::Image { image_ref, .. } => image_ref.clone(),
            _ => panic!(),
        };
        let old = hash(&e);
        let bytes = cut_out(&png(&disc()), 24.).unwrap();
        one_step(&mut e, |e| e.swap_picture(&[id], &old, bytes.clone()).unwrap());
        assert_ne!(hash(&e), old);
        refused(&mut e, |e| e.swap_picture(&[id], &old, bytes));
    }
}
