//! What Glide sees between two answers of the model: the newest frame of the
//! live screen feed, a small print of it to notice change, and reflexes that
//! find a color and act on it with no model in between.

use std::path::Path;

use crate::preview;

#[derive(Default)]
pub struct Frame {
    pub number: u64,
    pub w: usize,
    pub h: usize,
    /// Tight BGRA rows.
    pub px: Vec<u8>,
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

const PRINT_W: usize = 64;
const PRINT_H: usize = 40;

impl Frame {
    /// Takes the newest frame after the one it holds. False when nothing changed.
    pub fn renew(&mut self, ms: i32) -> bool {
        #[cfg(not(windows))]
        if self.px.is_empty() {
            // One pixel for each point of the main screen.
            let size = crate::desktop::call(serde_json::Value::Null, "screen").ok().and_then(|s| Some((s["w"].as_f64()?, s["h"].as_f64()?)));
            let (w, h) = size.unwrap_or((0.0, 0.0));
            self.px.resize((w as usize + 8) * (h as usize + 8) * 4, 0);
        }
        match preview::eyes_copy(self.number, ms, &mut self.px) {
            Some((number, w, h)) => {
                (self.number, self.w, self.h) = (number, w, h);
                true
            }
            None => false,
        }
    }

    pub fn ready(&self) -> bool {
        self.w > 0 && self.h > 0 && self.px.len() >= self.w * self.h * 4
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
                    let x = (tx * 4 + fx) * self.w / (PRINT_W * 4);
                    let y = (ty * 4 + fy) * self.h / (PRINT_H * 4);
                    let p = &self.px[(y * self.w + x) * 4..];
                    sum += (p[0] as u32 + p[1] as u32 * 2 + p[2] as u32) / 4;
                }
                out.push((sum / 5) as u8);
            }
        }
        out
    }

    /// Writes it as a JPEG at most `wide` pixels across.
    pub fn save(&self, wide: usize, path: &Path) -> bool {
        let Some(bytes) = self.jpeg(wide) else { return false };
        if let Some(dir) = path.parent() { let _ = std::fs::create_dir_all(dir); }
        std::fs::write(path, bytes).is_ok()
    }

    pub fn jpeg(&self, wide: usize) -> Option<Vec<u8>> {
        if !self.ready() { return None; }
        let w = wide.min(self.w).max(1);
        let h = (self.h * w / self.w).max(1);
        let mut rgb = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            let (y0, y1) = (y * self.h / h, ((y + 1) * self.h / h).max(y * self.h / h + 1));
            for x in 0..w {
                let (x0, x1) = (x * self.w / w, ((x + 1) * self.w / w).max(x * self.w / w + 1));
                let (mut b, mut g, mut r, mut n) = (0u32, 0u32, 0u32, 0u32);
                for sy in y0..y1 {
                    for p in self.px[(sy * self.w + x0) * 4..(sy * self.w + x1) * 4].chunks_exact(4) {
                        b += p[0] as u32;
                        g += p[1] as u32;
                        r += p[2] as u32;
                        n += 1;
                    }
                }
                rgb.extend([(r / n) as u8, (g / n) as u8, (b / n) as u8]);
            }
        }
        let mut file = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 74).encode(&rgb, w as u32, h as u32, image::ExtendedColorType::Rgb8).ok()?;
        Some(file)
    }

    /// Everything of about this color, the largest first. `area` is x, y, w, h
    /// from 0 to 1. Every second pixel is enough, and four times as quick.
    pub fn find(&self, rgb: [u8; 3], near: u8, area: [f64; 4]) -> Vec<Spot> {
        if !self.ready() {
            return Vec::new();
        }
        let at = |v: f64, size: usize| ((v.clamp(0.0, 1.0) * size as f64) as usize).min(size) / 2;
        let (x0, y0) = (at(area[0], self.w), at(area[1], self.h));
        let (x1, y1) = (at(area[0] + area[2], self.w), at(area[1] + area[3], self.h));
        let (w, h) = (x1.saturating_sub(x0), y1.saturating_sub(y0));
        let mut hit = vec![false; w * h];
        for y in 0..h {
            for x in 0..w {
                let p = &self.px[((y0 + y) * 2 * self.w + (x0 + x) * 2) * 4..];
                hit[y * w + x] = p[2].abs_diff(rgb[0]) <= near && p[1].abs_diff(rgb[1]) <= near && p[0].abs_diff(rgb[2]) <= near;
            }
        }
        let (mut spots, mut todo) = (Vec::new(), Vec::new());
        for start in 0..hit.len() {
            if !hit[start] {
                continue;
            }
            hit[start] = false;
            todo.push(start);
            let (mut left, mut top, mut right, mut low, mut area) = (w, h, 0, 0, 0);
            while let Some(i) = todo.pop() {
                let (x, y) = (i % w, i / w);
                (left, top, right, low) = (left.min(x), top.min(y), right.max(x), low.max(y));
                area += 1;
                for (ok, j) in [(x > 0, i.wrapping_sub(1)), (x + 1 < w, i + 1), (y > 0, i.wrapping_sub(w)), (y + 1 < h, i + w)] {
                    if ok && hit[j] {
                        hit[j] = false;
                        todo.push(j);
                    }
                }
            }
            // Smaller things are noise.
            if right - left >= 2 && low - top >= 2 {
                spots.push(Spot { x: ((x0 + left + x0 + right + 1) as f64), y: ((y0 + top + y0 + low + 1) as f64), w: (right - left + 1) * 2, h: (low - top + 1) * 2, area: area * 4 });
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
        Frame { number: 1, w, h, px: vec![20; w * h * 4] }
    }

    fn paint(f: &mut Frame, x: usize, y: usize, w: usize, h: usize, rgb: [u8; 3]) {
        for row in y..y + h {
            for col in x..x + w {
                f.px[(row * f.w + col) * 4..][..3].copy_from_slice(&[rgb[2], rgb[1], rgb[0]]);
            }
        }
    }

    #[test]
    #[ignore = "local benchmark, run optimized"]
    fn moving_target_latency() {
        let mut f = frame(1920,1080);
        let mut samples = Vec::new();
        for n in 0..35 {
            let x = 40 + n * 42;
            let y = 90 + n * 18;
            f.px.fill(20);
            paint(&mut f, x,y,20,20,[240,12,80]);
            let start = std::time::Instant::now();
            let spots = f.find([240,12,80],26,[0.,0.,1.,1.]);
            let us = start.elapsed().as_micros();
            assert_eq!(spots.len(),1);
            assert!((spots[0].x - (x+10) as f64).abs() <= 1.);
            assert!((spots[0].y - (y+10) as f64).abs() <= 1.);
            if n >= 5 { samples.push(us); }
        }
        println!("moving_target_us={samples:?}");
        samples.sort_unstable();
        println!("1080p search only, median={} us p95={} us", (samples[14]+samples[15])/2,samples[28]);
    }

    #[test]
    fn preview_has_bounded_width_and_keeps_aspect_ratio() {
        let f = frame(400,300);
        let image = image::load_from_memory(&f.jpeg(200).unwrap()).unwrap();
        assert_eq!((image.width(),image.height()),(200,150));
        assert!(Frame::default().jpeg(900).is_none());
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
}

// An explicit opt-in test. The only input is a Tk event inside the child window.
#[cfg(all(test, any(windows, target_os = "macos")))]
#[test]
#[ignore = "requires a visible desktop and Python with Tk"]
fn live_target_latency() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    struct Stop;
    impl Drop for Stop {
        fn drop(&mut self) {
            preview::eyes_stop();
        }
    }
    assert!(preview::eyes_start());
    let _stop = Stop;
    let mut window = Command::new(if cfg!(windows) { "python" } else { "python3" })
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../scripts/glide_target.py"
        ))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut reader = BufReader::new(window.stdout.take().unwrap());
    let mut pipe = window.stdin.take().unwrap();
    let mut send = |cmd: &str| {
        writeln!(pipe, "{cmd}").unwrap();
        let mut reply = String::new();
        reader.read_line(&mut reply).unwrap();
        assert_eq!(reply.trim(), "drawn");
    };
    let mut f = Frame::default();
    let mut samples = Vec::new();
    println!("trial,draw_ack_us,frame_us,found_us,dispatch_us,response_ack_us,visible_us");
    for n in 0..35 {
        let t = Instant::now();
        send(&n.to_string());
        let draw = t.elapsed().as_micros();
        let mut stages = [0; 6];
        stages[0] = draw;
        let mut position: Option<(f64, f64)> = None;
        for (phase, color) in [[240, 12, 80], [18, 228, 172]].into_iter().enumerate() {
            loop {
                assert!(
                    t.elapsed() < Duration::from_secs(4),
                    "trial {n} timed out at {phase}"
                );
                if !f.renew(100) {
                    continue;
                }
                let arrival = t.elapsed().as_micros();
                let matches: Vec<_> = f
                    .find(color, 8, [0., 0., 1., 1.])
                    .into_iter()
                    .filter(|s| (20..=200).contains(&s.w) && s.w.abs_diff(s.h) <= 4)
                    .collect();
                if phase == 1 {
                    // DPI scaling can shift the sampled color boundary by one pixel.
                    let (x, y) = position.unwrap();
                    if !matches
                        .iter()
                        .any(|s| (s.x - x).abs() <= 2. && (s.y - y).abs() <= 2.)
                    {
                        continue;
                    }
                    stages[5] = t.elapsed().as_micros();
                    break;
                }
                if matches.len() != 1 {
                    continue;
                }
                let spot = (matches[0].x, matches[0].y);
                position = Some(spot);
                stages[1] = arrival;
                stages[2] = t.elapsed().as_micros();
                stages[3] = t.elapsed().as_micros();
                send("click");
                stages[4] = t.elapsed().as_micros();
                break;
            }
        }
        println!(
            "{n},{},{},{},{},{},{}",
            stages[0], stages[1], stages[2], stages[3], stages[4], stages[5]
        );
        if n >= 5 {
            samples.push(stages[5]);
        }
    }
    drop(send);
    writeln!(pipe, "quit").unwrap();
    assert!(window.wait().unwrap().success());
    samples.sort_unstable();
    println!(
        "local window round trip median={} us p95={} us",
        (samples[14] + samples[15]) / 2,
        samples[28]
    );
}
