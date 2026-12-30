//! What Glide sees between two answers of the model: the newest frame of the
//! live screen feed, a small print of it to notice change, and reflexes that
//! find a color and act on it with no model in between.

use std::path::Path;
use std::time::{Duration, Instant};

use crate::preview;

const MAX_DIM: usize = 8192;
const PRINT_W: usize = 64;
const PRINT_H: usize = 40;

#[derive(Default)]
pub struct Frame {
    pub number: u64,
    pub w: usize,
    pub h: usize,
    /// Tight BGRA rows.
    pub px: Vec<u8>,
    last_fetch: Option<Instant>,
    failures: u8,
}

/// A run of pixels of one color, in frame pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub x: f64,
    pub y: f64,
    pub w: usize,
    pub h: usize,
    pub area: usize,
}

fn safe_buffer_len(w: usize, h: usize) -> usize {
    let cw = w.clamp(1, MAX_DIM);
    let ch = h.clamp(1, MAX_DIM);
    cw.saturating_add(8).saturating_mul(ch.saturating_add(8)).saturating_mul(4)
}

impl Frame {
    /// True if a valid frame was captured within `max_age`.
    pub fn is_fresh(&self, max_age: Duration) -> bool {
        self.ready() && self.last_fetch.is_some_and(|t| t.elapsed() <= max_age)
    }

    fn ensure_buf(&mut self) {
        if !self.px.is_empty() {
            return;
        }
        // One pixel for each point of the main screen, safely bounded against corrupt DPI/geometry.
        let size = crate::desktop::call(serde_json::Value::Null, "screen").ok().and_then(|s| {
            let w = s["w"].as_f64().filter(|v| v.is_finite() && *v > 0.0)?;
            let h = s["h"].as_f64().filter(|v| v.is_finite() && *v > 0.0)?;
            Some((w.round() as usize, h.round() as usize))
        });
        let (w, h) = size.unwrap_or((1920, 1080));
        self.px.resize(safe_buffer_len(w, h), 0);
    }

    /// Takes the newest frame after the one it holds. False when nothing changed.
    pub fn renew(&mut self, ms: i32) -> bool {
        let wait_ms = ms.max(0);
        self.ensure_buf();
        if let Some((number, w, h)) = preview::eyes_copy(self.number, wait_ms, &mut self.px) {
            if w > 0 && h > 0 && w <= MAX_DIM && h <= MAX_DIM {
                (self.number, self.w, self.h) = (number, w, h);
                self.last_fetch = Some(Instant::now());
                self.failures = 0;
                return true;
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            return self.renew_fallback(wait_ms);
        }
        #[cfg(target_os = "macos")]
        false
    }

    /// Cross-platform live screen capture fallback for Linux & Windows.
    /// Throttled and backed off on failure so idle ticks and settle loops never stall.
    #[cfg(not(target_os = "macos"))]
    fn renew_fallback(&mut self, wait_ms: i32) -> bool {
        // Non-blocking settle polls (`ms == 0`) must never spawn a subprocess in a tight loop.
        if wait_ms == 0 {
            return false;
        }
        let backoff_ms = match self.failures {
            0 => 180u64,
            1 => 450,
            2 => 900,
            _ => 1800,
        };
        if self.last_fetch.is_some_and(|t| t.elapsed() < Duration::from_millis(backoff_ms)) {
            return false;
        }
        self.last_fetch = Some(Instant::now());
        let out = crate::computer::run("screenshot", &serde_json::json!({"max_width": 960}));
        let Some(path) = out["path"].as_str().filter(|p| !p.is_empty()) else {
            self.failures = self.failures.saturating_add(1);
            return false;
        };
        let Ok(img) = image::open(path) else {
            self.failures = self.failures.saturating_add(1);
            return false;
        };
        let rgba = img.to_rgba8();
        let (w, h) = (rgba.width() as usize, rgba.height() as usize);
        if w == 0 || h == 0 || w > MAX_DIM || h > MAX_DIM {
            self.failures = self.failures.saturating_add(1);
            return false;
        }
        let need = match w.checked_mul(h).and_then(|n| n.checked_mul(4)) {
            Some(n) => n,
            None => {
                self.failures = self.failures.saturating_add(1);
                return false;
            }
        };
        self.px.resize(need, 0);
        for (dst, src) in self.px.chunks_exact_mut(4).zip(rgba.as_raw().chunks_exact(4)) {
            dst[0] = src[2]; // B
            dst[1] = src[1]; // G
            dst[2] = src[0]; // R
            dst[3] = src[3]; // A
        }
        self.w = w;
        self.h = h;
        self.number = self.number.wrapping_add(1).max(1);
        self.failures = 0;
        self.last_fetch = Some(Instant::now());
        true
    }

    pub fn ready(&self) -> bool {
        self.w > 0
            && self.h > 0
            && self.w <= MAX_DIM
            && self.h <= MAX_DIM
            && self.w.checked_mul(self.h).and_then(|n| n.checked_mul(4)).is_some_and(|need| self.px.len() >= need)
    }

    /// The brightness of a few points of each tile.
    pub fn print(&self) -> Vec<u8> {
        if !self.ready() {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(PRINT_W * PRINT_H);
        for ty in 0..PRINT_H {
            for tx in 0..PRINT_W {
                let mut sum = 0u32;
                for (fx, fy) in [(1, 1), (3, 1), (2, 2), (1, 3), (3, 3)] {
                    let x = ((tx * 4 + fx) * self.w / (PRINT_W * 4)).min(self.w - 1);
                    let y = ((ty * 4 + fy) * self.h / (PRINT_H * 4)).min(self.h - 1);
                    let idx = (y * self.w + x) * 4;
                    if let Some(p) = self.px.get(idx..idx + 4) {
                        sum += (p[0] as u32 + p[1] as u32 * 2 + p[2] as u32) / 4;
                    }
                }
                out.push((sum / 5) as u8);
            }
        }
        out
    }

    /// Writes it as a JPEG at most `wide` pixels across.
    pub fn save(&self, wide: usize, path: &Path) -> bool {
        if !self.ready() || wide == 0 {
            return false;
        }
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let w = wide.min(self.w).max(1);
        let h = ((self.h as u64).saturating_mul(w as u64) / self.w.max(1) as u64).max(1) as usize;
        let mut rgb = Vec::with_capacity(w.saturating_mul(h).saturating_mul(3));
        for y in 0..h {
            let y0 = (y * self.h / h).min(self.h - 1);
            let y1 = (((y + 1) * self.h / h).max(y0 + 1)).min(self.h);
            for x in 0..w {
                let x0 = (x * self.w / w).min(self.w - 1);
                let x1 = (((x + 1) * self.w / w).max(x0 + 1)).min(self.w);
                let (mut b, mut g, mut r, mut n) = (0u32, 0u32, 0u32, 0u32);
                for sy in y0..y1 {
                    let row_start = (sy * self.w + x0) * 4;
                    let row_end = (sy * self.w + x1) * 4;
                    if let Some(slice) = self.px.get(row_start..row_end) {
                        for p in slice.chunks_exact(4) {
                            b += p[0] as u32;
                            g += p[1] as u32;
                            r += p[2] as u32;
                            n += 1;
                        }
                    }
                }
                let div = n.max(1);
                rgb.extend([(r / div) as u8, (g / div) as u8, (b / div) as u8]);
            }
        }
        let mut file = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 74)
            .encode(&rgb, w as u32, h as u32, image::ExtendedColorType::Rgb8)
            .is_ok()
            && std::fs::write(path, file).is_ok()
    }

    /// Everything of about this color, the largest first. `area` is x, y, w, h
    /// from 0 to 1. Every second pixel is enough, and four times as quick.
    pub fn find(&self, rgb: [u8; 3], near: u8, area: [f64; 4]) -> Vec<Spot> {
        if !self.ready() || self.w < 2 || self.h < 2 {
            return Vec::new();
        }
        let clean = |v: f64| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
        let ax = clean(area[0]);
        let ay = clean(area[1]);
        let aw = clean(area[2]);
        let ah = clean(area[3]);
        let at = |v: f64, size: usize| ((v.clamp(0.0, 1.0) * size as f64) as usize).min(size) / 2;
        let (x0, y0) = (at(ax, self.w), at(ay, self.h));
        let (x1, y1) = (at((ax + aw).min(1.0), self.w), at((ay + ah).min(1.0), self.h));
        let (w, h) = (x1.saturating_sub(x0), y1.saturating_sub(y0));
        if w == 0 || h == 0 {
            return Vec::new();
        }
        let mut hit = vec![false; w * h];
        for y in 0..h {
            let py = (y0 + y) * 2;
            for x in 0..w {
                let px_x = (x0 + x) * 2;
                let idx = (py * self.w + px_x) * 4;
                if let Some(p) = self.px.get(idx..idx + 4) {
                    hit[y * w + x] = p[2].abs_diff(rgb[0]) <= near && p[1].abs_diff(rgb[1]) <= near && p[0].abs_diff(rgb[2]) <= near;
                }
            }
        }
        let (mut spots, mut todo) = (Vec::new(), Vec::new());
        for start in 0..hit.len() {
            if !hit[start] {
                continue;
            }
            hit[start] = false;
            todo.push(start);
            let (mut left, mut top, mut right, mut low, mut area_px) = (w, h, 0, 0, 0);
            while let Some(i) = todo.pop() {
                let (x, y) = (i % w, i / w);
                (left, top, right, low) = (left.min(x), top.min(y), right.max(x), low.max(y));
                area_px += 1;
                for (ok, j) in [(x > 0, i.wrapping_sub(1)), (x + 1 < w, i + 1), (y > 0, i.wrapping_sub(w)), (y + 1 < h, i + w)] {
                    if ok && hit[j] {
                        hit[j] = false;
                        todo.push(j);
                    }
                }
            }
            // Smaller things are noise.
            if right - left >= 2 && low - top >= 2 {
                spots.push(Spot {
                    x: ((x0 + left + x0 + right + 1) as f64),
                    y: ((y0 + top + y0 + low + 1) as f64),
                    w: (right - left + 1) * 2,
                    h: (low - top + 1) * 2,
                    area: area_px * 4,
                });
            }
        }
        spots.sort_by_key(|s| std::cmp::Reverse(s.area));
        spots
    }
}

/// How different two prints are, from 0 to 1: the share of tiles that changed.
pub fn change(a: &[u8], b: &[u8]) -> f64 {
    if a.is_empty() || a.len() != b.len() {
        return 1.0;
    }
    a.iter().zip(b).filter(|(a, b)| a.abs_diff(**b) > 6).count() as f64 / a.len() as f64
}

/// `#4f9cff` or `4f9cff`.
pub fn color(text: &str) -> Option<[u8; 3]> {
    let hex = text.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let v = u32::from_str_radix(hex, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(w: usize, h: usize) -> Frame {
        Frame { number: 1, w, h, px: vec![20; w * h * 4], ..Default::default() }
    }

    fn paint(f: &mut Frame, x: usize, y: usize, w: usize, h: usize, rgb: [u8; 3]) {
        for row in y..y + h {
            for col in x..x + w {
                f.px[(row * f.w + col) * 4..][..3].copy_from_slice(&[rgb[2], rgb[1], rgb[0]]);
            }
        }
    }

    #[test]
    fn a_color_is_found_where_it_is() {
        let mut f = frame(400, 300);
        paint(&mut f, 100, 50, 40, 20, [255, 0, 0]);
        paint(&mut f, 300, 200, 80, 60, [250, 5, 0]);
        let all = f.find([255, 0, 0], 12, [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(all.len(), 2);
        assert!((all[0].x - 340.0).abs() <= 2.0 && (all[0].y - 230.0).abs() <= 2.0, "{all:?}");
        let left = f.find([255, 0, 0], 12, [0.0, 0.0, 0.5, 0.5]);
        assert!(left.len() == 1 && (left[0].x - 120.0).abs() <= 2.0 && (left[0].y - 60.0).abs() <= 2.0, "{left:?}");
        assert!(f.find([0, 255, 0], 12, [0.0, 0.0, 1.0, 1.0]).is_empty());
    }

    #[test]
    fn a_change_is_noticed_and_a_caret_is_not() {
        let still = frame(640, 400);
        let mut caret = frame(640, 400);
        paint(&mut caret, 100, 100, 2, 16, [255, 255, 255]);
        let mut window = frame(640, 400);
        paint(&mut window, 100, 100, 300, 200, [255, 255, 255]);
        assert!(change(&still.print(), &caret.print()) < 0.004);
        assert!(change(&still.print(), &window.print()) > 0.1);
        assert_eq!(change(&[], &[]), 1.0);
    }

    #[test]
    fn colors_are_read() {
        assert_eq!(color("#4f9cff"), Some([0x4f, 0x9c, 0xff]));
        assert_eq!(color("red"), None);
    }

    #[test]
    fn degenerate_geometry_and_nan_never_panic() {
        let tiny = frame(1, 1);
        assert!(tiny.find([255, 0, 0], 10, [0.0, 0.0, 1.0, 1.0]).is_empty());
        assert_eq!(tiny.print().len(), PRINT_W * PRINT_H);
        let normal = frame(200, 100);
        assert!(normal.find([255, 0, 0], 10, [f64::NAN, f64::INFINITY, -1.0, f64::NAN]).is_empty());
        assert!(normal.find([255, 0, 0], 10, [0.9, 0.9, 0.0, 0.0]).is_empty());
        assert!(!normal.save(0, Path::new("/tmp/never-written.jpg")));
        let bad = Frame { number: 1, w: usize::MAX, h: 4, px: vec![0; 16], ..Default::default() };
        assert!(!bad.ready());
        assert!(bad.print().is_empty());
    }
}
