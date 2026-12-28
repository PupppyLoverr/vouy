//! Writes animated GIF. Each scene gets its own palette, made from all of its pictures. Pixels that
//! did not change stay see-through, which keeps files small and flat areas still.

use crate::pack::bayer;
use rayon::prelude::*;
use std::io::Write;
use vv_frame::Frame;

/// Pictures waiting for a palette may use this much memory.
const HOLD: usize = 192 << 20;
/// Colours in a palette. The last index means "see-through".
const COLOURS: usize = 255;
const CLEAR: u8 = 255;
const SIDE: usize = 32;

struct Held {
    /// Start in hundredths of a second.
    at: u64,
    rgba: Vec<[u8; 4]>,
}

pub struct GifWriter<W: Write> {
    out: W,
    w: usize,
    h: usize,
    alpha: bool,
    held: Vec<Held>,
    /// What the viewer shows now, and the source colour it was made from.
    canvas: Vec<[u8; 4]>,
    source: Vec<[u8; 4]>,
    /// Encoded picture that waits for the next one, because its length is not known yet.
    waiting: Option<(u64, Vec<u8>)>,
    written: u64,
}

impl<W: Write> GifWriter<W> {
    pub fn new(mut out: W, w: usize, h: usize, alpha: bool, comment: &str) -> std::io::Result<Self> {
        let mut head = b"GIF89a".to_vec();
        head.extend((w as u16).to_le_bytes());
        head.extend((h as u16).to_le_bytes());
        head.extend([0x70, 0, 0]);
        // Repeat for ever.
        head.extend(b"\x21\xff\x0bNETSCAPE2.0\x03\x01\x00\x00\x00");
        if !comment.is_empty() {
            head.extend([0x21, 0xfe]);
            for part in comment.as_bytes().chunks(255) {
                head.push(part.len() as u8);
                head.extend(part);
            }
            head.push(0);
        }
        out.write_all(&head)?;
        Ok(GifWriter { out, w, h, alpha, held: vec![], canvas: vec![[0; 4]; w * h], source: vec![[0; 4]; w * h], waiting: None, written: head.len() as u64 })
    }

    pub fn bytes(&self) -> u64 {
        self.written
    }

    pub fn add(&mut self, f: &Frame, at: u64) -> std::io::Result<()> {
        let mut rgba = f.to_rgba8().as_chunks::<4>().0.to_vec();
        for p in rgba.iter_mut() {
            *p = if !self.alpha || p[3] >= 128 { [p[0], p[1], p[2], 255] } else { [0; 4] };
        }
        if !self.alpha {
            // Without transparency the picture sits on black.
            rgba.iter_mut().zip(f.pixels()).filter(|(_, s)| s[3] < 0.998).for_each(|(p, s)| {
                *p = [0, 1, 2, 3].map(|c| if c == 3 { 255 } else { (s[c] * 255.0 + 0.5).clamp(0.0, 255.0) as u8 });
            });
        }
        let cut = self.held.last().is_some_and(|l| new_scene(&l.rgba, &rgba));
        if cut || (self.held.len() + 1) * rgba.len() * 4 > HOLD {
            self.flush()?;
        }
        self.held.push(Held { at, rgba });
        Ok(())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let held = std::mem::take(&mut self.held);
        if held.is_empty() {
            return Ok(());
        }
        let palette = Palette::build(held.iter().map(|h| h.rgba.as_slice()));
        for h in held {
            self.picture(h, &palette)?;
        }
        Ok(())
    }

    fn picture(&mut self, h: Held, palette: &Palette) -> std::io::Result<()> {
        let w = self.w;
        if self.alpha {
            // The viewer clears each picture before the next, so every one is complete.
            self.canvas.fill([0; 4]);
            self.source.fill([0; 4]);
        }
        let mut index = vec![CLEAR; w * self.h];
        index.par_chunks_mut(w).zip(self.canvas.par_chunks_mut(w)).zip(self.source.par_chunks_mut(w)).zip(h.rgba.par_chunks(w)).enumerate().for_each(
            |(y, (((index, canvas), source), now))| {
                for x in 0..w {
                    let n = now[x];
                    // Film noise of a step or two does not redraw a pixel.
                    if n[3] == 0 || (canvas[x][3] != 0 && (0..3).all(|c| n[c].abs_diff(source[x][c]) <= 2)) {
                        continue;
                    }
                    let i = palette.pick(n, x, y);
                    let c = palette.colours[i as usize];
                    source[x] = n;
                    if canvas[x] != [c[0], c[1], c[2], 255] {
                        canvas[x] = [c[0], c[1], c[2], 255];
                        index[x] = i;
                    }
                }
            },
        );
        let changed = |y: &usize| index[y * w..(y + 1) * w].iter().any(|i| *i != CLEAR);
        let (top, bottom) = match ((0..self.h).find(changed), (0..self.h).rfind(changed)) {
            (Some(a), Some(b)) => (a, b + 1),
            _ if self.alpha || self.waiting.is_none() => (0, 1),
            // Nothing moved, so the last picture simply stays longer.
            _ => return Ok(()),
        };
        let used = |x: &usize| (top..bottom).any(|y| index[y * w + x] != CLEAR);
        let left = (0..w).find(used).unwrap_or(0);
        let right = (0..w).rfind(used).map_or(left + 1, |x| x + 1);
        let mut data = vec![0x2c];
        for v in [left, top, right - left, bottom - top] {
            data.extend((v as u16).to_le_bytes());
        }
        data.push(0x87);
        for i in 0..256 {
            data.extend(palette.colours.get(i).copied().unwrap_or([0; 3]));
        }
        let pixels: Vec<u8> = (top..bottom).flat_map(|y| index[y * w + left..y * w + right].iter().copied()).collect();
        lzw(&pixels, &mut data);
        self.release(h.at)?;
        self.waiting = Some((h.at, data));
        Ok(())
    }

    /// Writes the waiting picture, now that the time of the next one is known.
    fn release(&mut self, until: u64) -> std::io::Result<()> {
        let Some((at, data)) = self.waiting.take() else { return Ok(()) };
        // Browsers slow down pictures that stay for less than two hundredths.
        let hold = until.saturating_sub(at).clamp(2, 65535) as u16;
        let after: u8 = if self.alpha { 2 } else { 1 };
        let mut block = vec![0x21, 0xf9, 4, (after << 2) | 1];
        block.extend(hold.to_le_bytes());
        block.extend([CLEAR, 0]);
        block.extend(&data);
        self.written += block.len() as u64;
        self.out.write_all(&block)
    }

    /// `end` is when the last picture stops, in hundredths of a second.
    pub fn finish(mut self, end: u64) -> std::io::Result<W> {
        self.flush()?;
        self.release(end)?;
        self.out.write_all(&[0x3b])?;
        self.out.flush()?;
        Ok(self.out)
    }
}

/// A cut changes most of the colours at once.
fn new_scene(a: &[[u8; 4]], b: &[[u8; 4]]) -> bool {
    let bins = |s: &[[u8; 4]]| {
        let mut h = [0i32; 512];
        s.iter().step_by(7).for_each(|p| h[((p[0] >> 5) as usize) << 6 | ((p[1] >> 5) as usize) << 3 | (p[2] >> 5) as usize] += 1);
        h
    };
    let (x, y) = (bins(a), bins(b));
    let moved: i32 = x.iter().zip(&y).map(|(a, b)| (a - b).abs()).sum();
    moved > (a.len().div_ceil(7) as i32) * 9 / 10
}

struct Palette {
    colours: Vec<[u8; 3]>,
    /// Nearest entry for every colour on a coarse grid of 64 steps per channel.
    near: Vec<u8>,
    /// Typical distance between entries, for the strength of the dither pattern.
    spread: f32,
}

#[derive(Clone, Copy, Default)]
struct Bin {
    n: f64,
    sum: [f64; 3],
}

impl Palette {
    fn build<'a>(frames: impl Iterator<Item = &'a [[u8; 4]]>) -> Palette {
        // Average colour and count for each cell of a 32 x 32 x 32 cube.
        let mut bins = vec![Bin::default(); SIDE * SIDE * SIDE];
        for f in frames {
            let part = f
                .par_chunks(1 << 16)
                .fold(
                    || vec![[0u32; 4]; SIDE * SIDE * SIDE],
                    |mut h, c| {
                        for p in c.iter().filter(|p| p[3] != 0) {
                            let i = (p[0] >> 3) as usize * SIDE * SIDE + (p[1] >> 3) as usize * SIDE + (p[2] >> 3) as usize;
                            let b = &mut h[i];
                            *b = [b[0] + 1, b[1] + p[0] as u32, b[2] + p[1] as u32, b[3] + p[2] as u32];
                        }
                        h
                    },
                )
                .reduce(
                    || vec![[0u32; 4]; SIDE * SIDE * SIDE],
                    |mut a, b| {
                        a.iter_mut().zip(b).for_each(|(a, b)| (0..4).for_each(|i| a[i] += b[i]));
                        a
                    },
                );
            for (b, p) in bins.iter_mut().zip(part) {
                b.n += p[0] as f64;
                (0..3).for_each(|c| b.sum[c] += p[c + 1] as f64);
            }
        }
        // Square roots keep small but important colours from being drowned by a large background.
        let mut points: Vec<([f32; 3], f32)> =
            bins.iter().filter(|b| b.n > 0.0).map(|b| (std::array::from_fn(|c| (b.sum[c] / b.n) as f32), (b.n as f32).powf(0.6))).collect();
        if points.is_empty() {
            points.push(([0.0; 3], 1.0));
        }
        let mut centres = split(&mut points);
        for _ in 0..6 {
            centres = settle(&points, &centres);
        }
        let mut colours: Vec<[u8; 3]> = centres.iter().map(|c| c.map(|v| (v + 0.5).clamp(0.0, 255.0) as u8)).collect();
        colours.sort_by_key(|c| c[0] as u32 * 299 + c[1] as u32 * 587 + c[2] as u32 * 114);
        colours.dedup();
        let table: Vec<[f32; 3]> = colours.iter().map(|c| c.map(|v| v as f32)).collect();
        let near = (0..1usize << 18)
            .into_par_iter()
            .with_min_len(4096)
            .map(|i| nearest(&table, [i >> 12, i >> 6 & 63, i & 63].map(|v| v as f32 * 4.0 + 2.0)).0 as u8)
            .collect();
        let gaps: f32 = table
            .iter()
            .enumerate()
            .map(|(i, c)| table.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, d)| dist(*c, *d)).fold(f32::MAX, f32::min).min(1e6).sqrt())
            .sum();
        let spread = if table.len() < 2 { 0.0 } else { (gaps / table.len() as f32 * 1.1).clamp(0.0, 40.0) };
        Palette { colours, near, spread }
    }

    #[inline]
    fn pick(&self, p: [u8; 4], x: usize, y: usize) -> u8 {
        let near = |c: [f32; 3]| {
            let q = c.map(|v| (v.clamp(0.0, 255.0) as usize) >> 2);
            self.near[q[0] << 12 | q[1] << 6 | q[2]]
        };
        let c = [p[0] as f32, p[1] as f32, p[2] as f32];
        let plain = near(c);
        let miss = dist(self.colours[plain as usize].map(|v| v as f32), c);
        // Colours the palette holds exactly stay clean.
        if miss < 6.0 {
            return plain;
        }
        let t = bayer(x, y) * self.spread.min(miss.sqrt() * 2.5);
        near(c.map(|v| v + t))
    }
}

#[inline(always)]
fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    // The eye sees green best and blue least.
    d[0] * d[0] * 0.9 + d[1] * d[1] * 1.4 + d[2] * d[2] * 0.7
}

#[inline]
fn nearest(table: &[[f32; 3]], c: [f32; 3]) -> (usize, f32) {
    let mut best = (0, f32::MAX);
    for (i, t) in table.iter().enumerate() {
        let d = dist(*t, c);
        if d < best.1 {
            best = (i, d);
        }
    }
    best
}

/// Median cut that always splits the box with the most error.
fn split(points: &mut [([f32; 3], f32)]) -> Vec<[f32; 3]> {
    struct Cell {
        from: usize,
        to: usize,
        error: f32,
        axis: usize,
        mean: [f32; 3],
    }
    let measure = |points: &[([f32; 3], f32)], from: usize, to: usize| {
        let s = &points[from..to];
        let n: f32 = s.iter().map(|p| p.1).sum::<f32>().max(1e-9);
        let mean: [f32; 3] = std::array::from_fn(|c| s.iter().map(|p| p.0[c] * p.1).sum::<f32>() / n);
        let var: [f32; 3] = std::array::from_fn(|c| s.iter().map(|p| (p.0[c] - mean[c]).powi(2) * p.1).sum::<f32>() * [0.9, 1.4, 0.7][c]);
        let axis = (0..3).max_by(|a, b| var[*a].total_cmp(&var[*b])).unwrap_or(1);
        Cell { from, to, error: if to - from > 1 { var[axis] } else { 0.0 }, axis, mean }
    };
    let mut cells = vec![measure(points, 0, points.len())];
    while cells.len() < COLOURS {
        let Some((i, _)) = cells.iter().enumerate().filter(|(_, c)| c.error > 0.0).max_by(|a, b| a.1.error.total_cmp(&b.1.error)) else { break };
        let Cell { from, to, axis, mean, .. } = cells.swap_remove(i);
        points[from..to].sort_by(|a, b| a.0[axis].total_cmp(&b.0[axis]));
        let at = from + points[from..to].partition_point(|p| p.0[axis] < mean[axis]).clamp(1, to - from - 1);
        cells.push(measure(points, from, at));
        cells.push(measure(points, at, to));
    }
    cells.iter().map(|c| c.mean).collect()
}

/// Moves every centre to the middle of the colours nearest to it.
fn settle(points: &[([f32; 3], f32)], centres: &[[f32; 3]]) -> Vec<[f32; 3]> {
    let owners: Vec<usize> = points.par_iter().with_min_len(256).map(|p| nearest(centres, p.0).0).collect();
    let mut sums = vec![[0.0f32; 4]; centres.len()];
    for (p, o) in points.iter().zip(owners) {
        let s = &mut sums[o];
        (0..3).for_each(|c| s[c] += p.0[c] * p.1);
        s[3] += p.1;
    }
    sums.iter().zip(centres).map(|(s, c)| if s[3] > 0.0 { [s[0] / s[3], s[1] / s[3], s[2] / s[3]] } else { *c }).collect()
}

/// GIF's variant of LZW with 8-bit input.
fn lzw(pixels: &[u8], out: &mut Vec<u8>) {
    const RESET: u32 = 256;
    const END: u32 = 257;
    out.push(8);
    let (mut bits, mut have, mut block) = (0u32, 0u32, Vec::with_capacity(255));
    let mut put = |code: u32, size: u32, out: &mut Vec<u8>, last: bool| {
        bits |= code << have;
        have += size;
        while have >= 8 || (last && have > 0) {
            block.push(bits as u8);
            bits >>= 8;
            have = have.saturating_sub(8);
            if block.len() == 255 {
                out.push(255);
                out.append(&mut block);
            }
        }
        if last && !block.is_empty() {
            out.push(block.len() as u8);
            out.append(&mut block);
        }
    };
    // Codes for (prefix, pixel) pairs in an open table.
    let mut table = vec![(u32::MAX, 0u32); 1 << 13];
    let (mut next, mut size) = (258u32, 9u32);
    put(RESET, size, out, false);
    let mut prefix = u32::MAX;
    for &p in pixels {
        if prefix == u32::MAX {
            prefix = p as u32;
            continue;
        }
        let key = prefix << 8 | p as u32;
        let mut slot = (key.wrapping_mul(0x9e37_79b1) >> 19) as usize;
        let found = loop {
            match table[slot] {
                (k, code) if k == key => break Some(code),
                (u32::MAX, _) => break None,
                _ => slot = (slot + 1) & 0x1fff,
            }
        };
        if let Some(code) = found {
            prefix = code;
            continue;
        }
        put(prefix, size, out, false);
        if next < 4096 {
            table[slot] = (key, next);
            if next == 1 << size && size < 12 {
                size += 1;
            }
            next += 1;
        } else {
            put(RESET, size, out, false);
            table.fill((u32::MAX, 0));
            (next, size) = (258, 9);
        }
        prefix = p as u32;
    }
    if prefix != u32::MAX {
        put(prefix, size, out, false);
        if next == 1 << size && size < 12 {
            size += 1;
        }
    }
    put(END, size, out, true);
    out.push(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unlzw(data: &[u8]) -> Vec<u8> {
        let mut bytes: Vec<u8> = vec![];
        let mut i = 1;
        while data[i] != 0 {
            bytes.extend(&data[i + 1..i + 1 + data[i] as usize]);
            i += 1 + data[i] as usize;
        }
        let (mut at, mut size) = (0usize, 9usize);
        let mut words: Vec<Vec<u8>> = vec![];
        let (mut out, mut last): (Vec<u8>, Option<Vec<u8>>) = (vec![], None);
        loop {
            let code = (0..size).fold(0usize, |c, b| c | ((bytes[(at + b) / 8] >> ((at + b) % 8) & 1) as usize) << b);
            at += size;
            if code == 256 {
                words = (0..258).map(|i| vec![i as u8]).collect();
                (size, last) = (9, None);
                continue;
            }
            if code == 257 {
                return out;
            }
            let word = if code < words.len() { words[code].clone() } else { last.as_ref().map(|l| [l.as_slice(), &l[..1]].concat()).unwrap() };
            if let Some(l) = last.take()
                && words.len() < 4096
            {
                words.push([l.as_slice(), &word[..1]].concat());
                if words.len() == 1 << size && size < 12 {
                    size += 1;
                }
            }
            out.extend(&word);
            last = Some(word);
        }
    }

    #[test]
    fn lzw_round_trip() {
        let mut seed = 1u32;
        let noisy: Vec<u8> = (0..60_000)
            .map(|_| {
                seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
                (seed >> 16) as u8
            })
            .collect();
        let steps: Vec<u8> = (0..90_000).map(|i| (i / 300 % 7) as u8 * 30).collect();
        for data in [noisy, steps, vec![], vec![5], vec![9; 100_000]] {
            let mut out = vec![];
            lzw(&data, &mut out);
            assert_eq!(unlzw(&out), data);
        }
    }

    #[test]
    fn few_colours_are_kept_exactly() {
        let px: Vec<[u8; 4]> = (0..4096)
            .map(|i| {
                if i % 3 == 0 {
                    [255, 0, 0, 255]
                } else if i % 3 == 1 {
                    [0, 0, 0, 255]
                } else {
                    [17, 200, 99, 255]
                }
            })
            .collect();
        let p = Palette::build([px.as_slice()].into_iter());
        for c in &px[..3] {
            assert_eq!(p.colours[p.pick(*c, 3, 4) as usize], [c[0], c[1], c[2]]);
        }
    }
}
