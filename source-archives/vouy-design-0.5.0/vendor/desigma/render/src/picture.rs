//! Colour changes of picture paints (`vds_doc::ImageAdjust`), with a cache.

use crate::cache::{self, Key};
use crate::paint::{hash_bytes, load_image};
use std::sync::Arc;
use tiny_skia as sk;
use vds_doc::{Document, ImageAdjust};

/// [`load_image`] with the colours changed by `adjust`.
pub(crate) fn load_adjusted(doc: &Document, image_ref: &str, want: Option<(u32, u32)>, adjust: &ImageAdjust) -> Option<Arc<sk::Pixmap>> {
    let adjust = adjust.sane();
    if adjust.is_zero() {
        return load_image(doc, image_ref, want);
    }
    let id = hash_bytes(image_ref, doc.images.get(image_ref)?);
    cache::picture(Key::adjusted(id, want.unwrap_or_default(), adjust.values().map(f32::to_bits)), || {
        let plain = load_image(doc, image_ref, want)?;
        let mut pm = plain.as_ref().clone();
        adjust_pixels(&adjust, &mut pm);
        Some(Arc::new(pm))
    })
}

/// One channel through exposure (up to two stops), the colour cast and contrast.
fn curve(v: f32, gain: f32, contrast: f32) -> f32 {
    let linear = if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    let l = linear * gain;
    let v = if l <= 0.003_130_8 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
    let slope = if contrast < 0.0 { 1.0 + contrast } else { 1.0 + 2.0 * contrast };
    ((v - 0.5) * slope + 0.5).clamp(0.0, 1.0)
}

/// Changes the colours of a premultiplied picture in place. Alpha stays.
pub fn adjust_pixels(a: &ImageAdjust, pm: &mut sk::Pixmap) {
    let a = a.sane();
    if a.is_zero() {
        return;
    }
    let light = 2f32.powf(a.exposure * 2.0);
    // warmer is more red and less blue, a positive tint is more magenta
    let cast = [a.temperature * 0.5 + a.tint * 0.25, -a.tint * 0.5, -a.temperature * 0.5 + a.tint * 0.25].map(|c| 2f32.powf(c));
    let table: [Vec<f32>; 3] = cast.map(|c| (0..256).map(|i| curve(i as f32 / 255.0, light * c, a.contrast)).collect());
    let sat = 1.0 + a.saturation;
    let mut last = ([0u8; 4], [0u8; 4]);
    for px in pm.data_mut().as_chunks_mut::<4>().0.iter_mut() {
        if px[3] == 0 {
            continue;
        }
        if *px == last.0 {
            *px = last.1;
            continue;
        }
        let from = *px;
        let alpha = px[3] as u32;
        let straight = |v: u8| if alpha == 255 { v as usize } else { ((v as u32 * 255 + alpha / 2) / alpha).min(255) as usize };
        let mut c = [table[0][straight(px[0])], table[1][straight(px[1])], table[2][straight(px[2])]];
        let luma = |c: &[f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        let l = luma(&c);
        // both humps have a slope of at most 1, so the order of tones stays
        let tone = a.shadows * l * (1.0 - l) * (1.0 - l) + a.highlights * l * l * (1.0 - l);
        let l = l + tone;
        for v in &mut c {
            *v = (l + (*v + tone - l) * sat).clamp(0.0, 1.0);
        }
        for (out, v) in px.iter_mut().zip(c) {
            *out = (v * alpha as f32 + 0.5) as u8;
        }
        last = (from, *px);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(a: ImageAdjust, px: [u8; 4]) -> [u8; 4] {
        let mut pm = sk::Pixmap::new(1, 1).unwrap();
        pm.data_mut().copy_from_slice(&px);
        adjust_pixels(&a, &mut pm);
        pm.data().try_into().unwrap()
    }

    #[test]
    fn every_value_does_what_it_says() {
        let mid = [120, 100, 80, 255];
        let zero = ImageAdjust::default();
        assert_eq!(one(zero, mid), mid);
        let light = |p: [u8; 4]| p[..3].iter().map(|v| *v as i32).sum::<i32>();
        for s in [-1.0f32, 1.0] {
            let up = |a| (light(one(a, mid)) - light(mid)) * s as i32 > 0;
            assert!(up(ImageAdjust { exposure: s, ..zero }), "exposure {s}");
            assert!(up(ImageAdjust { shadows: s, ..zero }), "shadows {s}");
            assert!(up(ImageAdjust { highlights: s, ..zero }), "highlights {s}");
            let t = one(ImageAdjust { temperature: s, ..zero }, mid);
            assert!((t[0] as i32 - 120) * s as i32 > 0 && (t[2] as i32 - 80) * (s as i32) < 0);
            let t = one(ImageAdjust { tint: s, ..zero }, mid);
            assert!((t[1] as i32 - 100) * (s as i32) < 0);
        }
        let grey = one(ImageAdjust { saturation: -1.0, ..zero }, mid);
        assert!(grey[0] == grey[1] && grey[1] == grey[2]);
        assert_eq!(one(ImageAdjust { contrast: -1.0, ..zero }, mid), [128, 128, 128, 255]);
        // black and white stay when only the tones in between are moved
        for px in [[0, 0, 0, 255], [255, 255, 255, 255]] {
            assert_eq!(one(ImageAdjust { shadows: 1.0, highlights: -1.0, ..zero }, px), px);
        }
    }

    #[test]
    fn premultiplied_pixels_stay_valid() {
        let all = ImageAdjust { exposure: 1.0, contrast: 1.0, saturation: 1.0, temperature: 1.0, tint: 1.0, highlights: 1.0, shadows: 1.0 };
        for a in [0u8, 1, 7, 128, 255] {
            let p = one(all, [a, a / 2, a / 3, a]);
            assert!(p[3] == a && p[..3].iter().all(|v| *v <= a));
        }
        let bad = ImageAdjust { exposure: f32::NAN, contrast: 1e30, ..Default::default() };
        one(bad, [10, 20, 30, 40]);
    }
}
