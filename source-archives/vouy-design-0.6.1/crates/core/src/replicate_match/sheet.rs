//! The original, the design and their difference next to each other.

use std::io::Cursor;

use image::imageops::{self, FilterType};
use image::{ImageFormat, Rgba, RgbaImage};

use super::{Area, Picture, Region, distance, luma, seen};
use crate::editor::{EditError, EditResult};

/// The longest side of the picture, as for a preview of `design_export`.
const SIDE: f32 = 2048.;
const GAP: u32 = 8;
const BETWEEN: Rgba<u8> = Rgba([128, 128, 132, 255]);
const MARK: Rgba<u8> = Rgba([0, 90, 255, 255]);

/// A PNG of at most `limit` bytes. In the difference red is what differs, and the regions have a blue frame.
pub fn side_by_side(original: &Picture, made: &Picture, area: &Area, regions: &[Region], limit: usize) -> EditResult<Vec<u8>> {
    let (w, h) = (area.w() as f32, area.h() as f32);
    let mut scale = ((SIDE - 2. * GAP as f32) / 3. / w).min(SIDE / h);
    if scale >= 1. {
        // Small parts are easier to judge when each pixel is a clean square.
        scale = scale.min(6.).min(480. / w).floor().max(1.);
    }
    let panel = |f: &dyn Fn(usize, usize) -> [u8; 3]| {
        RgbaImage::from_fn(area.w() as u32, area.h() as u32, |x, y| {
            let [r, g, b] = f(area.x0 + x as usize, area.y0 + y as usize);
            Rgba([r, g, b, 255])
        })
    };
    let panels = [panel(&|x, y| seen(original.at(x, y))), panel(&|x, y| seen(made.at(x, y))), panel(&|x, y| difference(original, made, x, y))];
    loop {
        let (pw, ph) = (((w * scale) as u32).max(1), ((h * scale) as u32).max(1));
        let mut out = RgbaImage::from_pixel(pw * 3 + GAP * 2, ph, BETWEEN);
        let filter = if scale >= 1. { FilterType::Nearest } else { FilterType::Triangle };
        for (i, p) in panels.iter().enumerate() {
            let left = (pw + GAP) * i as u32;
            if (pw, ph) == p.dimensions() {
                imageops::replace(&mut out, p, i64::from(left), 0);
            } else {
                imageops::replace(&mut out, &imageops::resize(p, pw, ph, filter), i64::from(left), 0);
            }
        }
        for r in regions {
            let at = |v: usize, from: usize, max: u32| ((v.saturating_sub(from)) as f32 * scale).min(max as f32 - 1.) as u32;
            let (x0, x1) = (at(r.area.x0, area.x0, pw), at(r.area.x1, area.x0, pw));
            let (y0, y1) = (at(r.area.y0, area.y0, ph), at(r.area.y1, area.y0, ph));
            let left = (pw + GAP) * 2;
            for x in x0..=x1 {
                out.put_pixel(left + x, y0, MARK);
                out.put_pixel(left + x, y1, MARK);
            }
            for y in y0..=y1 {
                out.put_pixel(left + x0, y, MARK);
                out.put_pixel(left + x1, y, MARK);
            }
        }
        let mut png = Vec::new();
        out.write_to(&mut Cursor::new(&mut png), ImageFormat::Png).map_err(|_| EditError::invalid("The picture could not be written."))?;
        if png.len() <= limit {
            return Ok(png);
        }
        scale *= 0.7;
    }
}

fn difference(original: &Picture, made: &Picture, x: usize, y: usize) -> [u8; 3] {
    let (a, b) = (original.at(x, y), made.at(x, y));
    let ground = 200 + luma(a) / 5;
    match distance(a, b) {
        0 => [ground; 3],
        d => {
            let rest = (f32::from(ground) * (1. - (0.25 + f32::from(d) / 100.).min(1.))) as u8;
            [235, rest, rest]
        }
    }
}
