use std::io::Cursor;
use std::path::Path;

use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::{DecoderOptions, JpegScale};

const MOST: usize = 20_000;

type Picture = (Vec<[u8; 3]>, usize);

fn jpeg(bytes: &[u8], scale: Option<JpegScale>) -> Option<Picture> {
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB);
    let options = scale.map_or(options, |s| options.jpeg_set_scale(s));
    let mut d = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    let raw = d.decode().ok()?;
    let picture = (raw.as_chunks::<3>().0.to_vec(), d.dimensions()?.0);
    Some(upright(picture, d.exif().and_then(|e| turn(e)).unwrap_or(1)))
}

fn png(bytes: &[u8]) -> Option<Picture> {
    let mut d = png::Decoder::new(Cursor::new(bytes));
    d.set_transformations(png::Transformations::normalize_to_color8());
    let mut r = d.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()?];
    let info = r.next_frame(&mut buf).ok()?;
    let buf = &buf[..info.buffer_size()];
    let n = match info.color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => return None,
    };
    Some((buf.chunks_exact(n).map(|p| if n < 3 { [p[0]; 3] } else { [p[0], p[1], p[2]] }).collect(), info.width as usize))
}

fn read(bytes: &[u8], scale: Option<JpegScale>) -> Option<Picture> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) { png(bytes) } else { jpeg(bytes, scale) }
}

pub fn pixels(bytes: &[u8]) -> Option<Vec<[u8; 3]>> {
    read(bytes, Some(JpegScale::Eighth)).map(|p| p.0)
}

fn turn(exif: &[u8]) -> Option<u16> {
    let big = exif.starts_with(b"MM");
    let two = |at: usize| exif.get(at..at + 2).map(|b| if big { u16::from_be_bytes([b[0], b[1]]) } else { u16::from_le_bytes([b[0], b[1]]) });
    let first = exif.get(4..8).map(|b| if big { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) })? as usize;
    let count = usize::from(two(first)?);
    (0..count).map(|n| first + 2 + n * 12).find(|at| two(*at) == Some(0x0112)).and_then(|at| two(at + 8))
}

fn upright((px, wide): Picture, turn: u16) -> Picture {
    let high = px.len().checked_div(wide).unwrap_or(0);
    if !(2..=8).contains(&turn) || high == 0 {
        return (px, wide);
    }
    let (w, h) = if turn > 4 { (high, wide) } else { (wide, high) };
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let (a, b) = match turn {
                2 => (wide - 1 - x, y),
                3 => (wide - 1 - x, high - 1 - y),
                4 => (x, high - 1 - y),
                5 => (y, x),
                6 => (y, high - 1 - x),
                7 => (wide - 1 - y, high - 1 - x),
                _ => (wide - 1 - y, x),
            };
            out.push(px[b * wide + a]);
        }
    }
    (out, w)
}

pub fn smaller(bytes: &[u8], most: usize) -> Option<Vec<u8>> {
    let (px, wide) = read(bytes, None)?;
    let high = px.len().checked_div(wide)?;
    let k = wide.max(high).div_ceil(most.max(1)).max(1);
    let (w, h) = (wide / k, high / k);
    let mut out = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0usize; 3];
            for row in y * k..(y + 1) * k {
                for p in &px[row * wide + x * k..row * wide + (x + 1) * k] {
                    (sum[0], sum[1], sum[2]) = (sum[0] + usize::from(p[0]), sum[1] + usize::from(p[1]), sum[2] + usize::from(p[2]));
                }
            }
            out.extend(sum.map(|s| (s / (k * k)) as u8));
        }
    }
    let mut file = Vec::new();
    let mut e = png::Encoder::new(&mut file, u32::try_from(w).ok()?, u32::try_from(h).ok()?);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().ok()?.write_image_data(&out).ok()?;
    Some(file)
}

fn hsl(p: [u8; 3]) -> (f32, f32, f32) {
    let [r, g, b] = p.map(|c| f32::from(c) / 255.);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let l = (hi + lo) / 2.;
    let d = hi - lo;
    if d < 1e-4 {
        return (0., 0., l);
    }
    let s = d / (1. - (2. * l - 1.).abs()).max(1e-4);
    let h = if hi == r {
        ((g - b) / d).rem_euclid(6.)
    } else if hi == g {
        (b - r) / d + 2.
    } else {
        (r - g) / d + 4.
    };
    (h * 60., s.min(1.), l)
}

fn rgb(h: f32, s: f32, l: f32) -> u32 {
    let c = (1. - (2. * l - 1.).abs()) * s;
    let x = c * (1. - ((h / 60.).rem_euclid(2.) - 1.).abs());
    let m = l - c / 2.;
    let (r, g, b) = match (h / 60.) as u32 {
        0 => (c, x, 0.),
        1 => (x, c, 0.),
        2 => (0., c, x),
        3 => (0., x, c),
        4 => (x, 0., c),
        _ => (c, 0., x),
    };
    let to = |v: f32| ((v + m).clamp(0., 1.) * 255.).round() as u32;
    (to(r) << 16) | (to(g) << 8) | to(b)
}

pub fn colour(px: &[[u8; 3]]) -> Option<u32> {
    if px.is_empty() {
        return None;
    }
    let step = (px.len() / MOST).max(1);
    let mut weight = [0f32; 12];
    let mut sums = [(0f32, 0f32, 0f32); 12];
    let mut grey = (0f32, 0f32);
    for p in px.iter().step_by(step) {
        let (h, s, l) = hsl(*p);
        let w = s * (1. - (2. * l - 1.).abs());
        if w < 0.08 {
            grey = (grey.0 + l, grey.1 + 1.);
            continue;
        }
        let i = ((h / 30.) as usize).min(11);
        weight[i] += w;
        let (x, y) = (h.to_radians().cos(), h.to_radians().sin());
        sums[i] = (sums[i].0 + x * w, sums[i].1 + y * w, sums[i].2 + s * w);
    }
    let best = (0..12).max_by(|a, b| weight[*a].total_cmp(&weight[*b]))?;
    if weight[best] <= 0. {
        let l = if grey.1 > 0. { grey.0 / grey.1 } else { 0.8 };
        return Some(rgb(0., 0., l.clamp(0.72, 0.86)));
    }
    let (x, y, s) = sums[best];
    let h = y.atan2(x).to_degrees().rem_euclid(360.);
    let s = (s / weight[best]).clamp(0.45, 0.85);
    Some(rgb(h, s, 0.72))
}

pub fn of_file(path: &Path) -> Option<u32> {
    let bytes = std::fs::read(path).ok()?;
    colour(&pixels(&bytes)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_main_colour_wins_over_grey() {
        let mut px = vec![[30, 30, 30]; 600];
        px.extend(vec![[230, 120, 60]; 300]);
        px.extend(vec![[40, 90, 200]; 100]);
        let c = colour(&px).unwrap_or(0);
        let (h, _, l) = hsl([(c >> 16) as u8, (c >> 8) as u8, c as u8]);
        assert!((10. ..40.).contains(&h), "{h}");
        assert!((0.6..0.8).contains(&l));
    }

    #[test]
    fn a_grey_photo_gives_a_light_grey() {
        let c = colour(&[[90, 90, 90]; 50]).unwrap_or(0);
        assert_eq!(c >> 16, c & 0xff);
        assert!(colour(&[]).is_none());
    }

    #[test]
    fn pictures_are_read() {
        let mut out = Vec::new();
        {
            let mut e = png::Encoder::new(&mut out, 2, 1);
            e.set_color(png::ColorType::Rgb);
            e.set_depth(png::BitDepth::Eight);
            let Ok(mut w) = e.write_header() else { return };
            assert!(w.write_image_data(&[200, 40, 40, 200, 40, 40]).is_ok());
        }
        assert_eq!(pixels(&out), Some(vec![[200, 40, 40]; 2]));
        assert!(pixels(b"nope").is_none());
        let small = smaller(include_bytes!("../code/sim.jpg"), 128).unwrap_or_default();
        let (px, wide) = png(&small).unwrap_or_default();
        assert!(wide > 40 && wide <= 128 && px.len() / wide <= 128 && px.len() % wide == 0, "{wide} {}", px.len());
        assert!(smaller(b"nope", 128).is_none());
        let plain = include_bytes!("../code/sim.jpg");
        let turned = |order: &[u8], way: u8| {
            let little = order == b"II";
            let mut tiff = order.to_vec();
            for (n, wide) in [(42u32, 2), (8, 4), (1, 2), (0x0112, 2), (3, 2), (1, 4), (u32::from(way), 2), (0, 2), (0, 4)] {
                if little { tiff.extend(&n.to_le_bytes()[..wide]) } else { tiff.extend(&n.to_be_bytes()[4 - wide..]) }
            }
            let mut out = vec![0xff, 0xd8, 0xff, 0xe1];
            out.extend(u16::try_from(tiff.len() + 8).unwrap_or(0).to_be_bytes());
            out.extend(b"Exif\0\0");
            out.extend(tiff);
            out.extend(&plain[2..]);
            jpeg(&out, None).unwrap_or_default()
        };
        let (flat, across) = jpeg(plain, None).unwrap_or_default();
        let down = flat.len() / across;
        for order in [b"II", b"MM"] {
            assert_eq!(turned(order, 1), (flat.clone(), across));
            let (px, w) = turned(order, 6);
            assert_eq!((w, px.len() / w, px[w - 1], px[0]), (down, across, flat[0], flat[(down - 1) * across]));
            let (px, w) = turned(order, 8);
            assert_eq!((w, px[(across - 1) * w]), (down, flat[0]));
            assert_eq!(turned(order, 3).0.last(), flat.first());
        }
        let jpg = pixels(plain).unwrap_or_default();
        assert!(jpg.len() > 100);
        assert!(colour(&jpg).is_some());
    }
}
