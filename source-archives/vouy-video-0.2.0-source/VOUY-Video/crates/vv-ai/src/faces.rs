//! Finds faces with YuNet.

use crate::models::net::{Net, flat};
use rayon::prelude::*;
use rten_tensor::Tensor;
use std::sync::OnceLock;
use vv_frame::Frame;

/// Longest side of the picture the model sees.
const SIDE: usize = 640;
const SURE: f32 = 0.6;
/// Share of overlap at which two boxes are the same face.
const SAME: f32 = 0.3;

fn net() -> &'static Net {
    static NET: OnceLock<Net> = OnceLock::new();
    NET.get_or_init(|| Net::bundled(include_bytes!("../assets/yunet.onnx")))
}

/// Faces as x, y, width, height from 0 to 1, with a confidence. Uses a small built-in model.
pub fn find(frame: &Frame) -> Vec<([f32; 4], f32)> {
    look(frame, SIDE)
}

/// Like [`find`] with another working size. Smaller is faster and misses small faces.
pub(crate) fn look(frame: &Frame, side: usize) -> Vec<([f32; 4], f32)> {
    let (fw, fh) = frame.size();
    if fw < 8 || fh < 8 {
        return vec![];
    }
    let k = side as f32 / fw.max(fh) as f32;
    let fit = |v: usize| ((v as f32 * k / 32.0).round() as usize * 32).max(32);
    let (w, h) = (fit(fw), fit(fh));
    let small = frame.resized(w, h);
    let mut data = vec![0f32; 3 * w * h];
    // The model wants blue, green, red from 0 to 255.
    data.par_chunks_mut(w * h).enumerate().for_each(|(c, plane)| {
        for (o, p) in plane.iter_mut().zip(small.pixels()) {
            *o = (p[2 - c] * 255.0).clamp(0.0, 255.0);
        }
    });
    detect(data, w, h).unwrap_or_default()
}

fn detect(data: Vec<f32>, w: usize, h: usize) -> crate::Result<Vec<([f32; 4], f32)>> {
    let net = net();
    let mut names = vec![];
    for part in ["cls", "obj", "bbox"] {
        for step in [8, 16, 32] {
            names.push(net.id(&format!("{part}_{step}"))?);
        }
    }
    let out = net.run(vec![(net.input(0), Tensor::from_data(&[1, 3, h, w], data).into())], &names)?;
    let out: Vec<Vec<f32>> = out.into_iter().map(flat).collect::<crate::Result<_>>()?;
    let mut found = vec![];
    for (i, step) in [8usize, 16, 32].into_iter().enumerate() {
        let (class, object, boxes) = (&out[i], &out[i + 3], &out[i + 6]);
        let (columns, s) = (w / step, step as f32);
        for (n, (c, o)) in class.iter().zip(object).enumerate() {
            let score = (c.clamp(0.0, 1.0) * o.clamp(0.0, 1.0)).sqrt();
            if score < SURE {
                continue;
            }
            let b = &boxes[n * 4..][..4];
            let (x, y) = (((n % columns) as f32 + b[0]) * s, ((n / columns) as f32 + b[1]) * s);
            let (bw, bh) = (b[2].exp() * s, b[3].exp() * s);
            let x0 = ((x - bw / 2.0) / w as f32).clamp(0.0, 1.0);
            let y0 = ((y - bh / 2.0) / h as f32).clamp(0.0, 1.0);
            let x1 = ((x + bw / 2.0) / w as f32).clamp(0.0, 1.0);
            let y1 = ((y + bh / 2.0) / h as f32).clamp(0.0, 1.0);
            if x1 > x0 && y1 > y0 {
                found.push(([x0, y0, x1 - x0, y1 - y0], score));
            }
        }
    }
    Ok(strongest(found))
}

/// Keeps the surest of boxes that cover the same place.
fn strongest(mut found: Vec<([f32; 4], f32)>) -> Vec<([f32; 4], f32)> {
    found.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut kept: Vec<([f32; 4], f32)> = vec![];
    for f in found {
        if kept.iter().all(|k| overlap(&k.0, &f.0) < SAME) {
            kept.push(f);
        }
    }
    kept
}

/// Shared area divided by the area both cover.
pub(crate) fn overlap(a: &[f32; 4], b: &[f32; 4]) -> f32 {
    let w = (a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0]);
    let h = (a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1]);
    if w <= 0.0 || h <= 0.0 {
        return 0.0;
    }
    w * h / (a[2] * a[3] + b[2] * b[3] - w * h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_one_box_per_face() {
        let k = strongest(vec![([0.1, 0.1, 0.2, 0.2], 0.7), ([0.11, 0.1, 0.2, 0.2], 0.9), ([0.6, 0.6, 0.1, 0.1], 0.8)]);
        assert_eq!(k.iter().map(|f| f.1).collect::<Vec<_>>(), [0.9, 0.8]);
    }

    #[test]
    fn a_plain_picture_has_no_faces() {
        assert!(find(&Frame::filled(320, 180, [0.5, 0.4, 0.3, 1.0])).is_empty());
        assert!(find(&Frame::new(2, 2)).is_empty());
    }
}
