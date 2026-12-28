use super::{Dsp, Learned};
use crate::stretch::{Material, Stretcher, along, resample};
use std::sync::Arc;

/// Reads the sound faster or slower, which moves the pitch, and stretches it back to its own length.
pub struct Pitch {
    rate: u32,
    delay: usize,
    ratio: f64,
    stretch: Stretcher,
    material: Material,
    /// Recent input. The first sample held is number `start`.
    past: Vec<f32>,
    start: i64,
    now: i64,
    /// Pieces of the map from output time to the time of the faster sound.
    knots: Vec<[f64; 3]>,
    /// The same pieces the other way round.
    back: Vec<[f64; 3]>,
    work: Vec<f32>,
}

impl Pitch {
    /// The delay for shifts up to `widest` semitones.
    pub fn delay(rate: u32, widest: f64) -> usize {
        let ratio = if widest <= 12.01 { 2.0 } else { 4.2 };
        let r = rate.max(8000);
        (Stretcher::ahead(r, 1.0 / ratio) as f64 * ratio) as usize + 512
    }

    pub fn new(rate: u32, widest: f64) -> Self {
        Pitch {
            rate,
            delay: Self::delay(rate, widest),
            ratio: 1.0,
            stretch: Stretcher::live(rate, Material::Voice),
            material: Material::Voice,
            past: vec![],
            start: 0,
            now: 0,
            knots: vec![],
            back: vec![],
            work: vec![],
        }
    }

    fn bend(&mut self) {
        let step = 1.0 / self.ratio;
        let n = self.now as f64;
        let v = match self.knots.last() {
            Some(k) if k[2] == step => return,
            Some(_) => along(&self.knots, n),
            None => n * step,
        };
        self.knots.push([n, v, step]);
        self.back.push([v, n, self.ratio]);
        let old = n - self.past.len() as f64;
        while self.knots.len() > 2 && self.knots[1][0] < old {
            self.knots.remove(0);
            self.back.remove(0);
        }
    }
}

impl Dsp for Pitch {
    fn set(&mut self, v: &[f64]) {
        self.ratio = 2f64.powf((v[0] + v[1] / 100.0) / 12.0);
    }

    fn run(&mut self, block: &mut [f32], _: Option<&[f32]>) {
        for part in block.chunks_mut(1024) {
            self.bend();
            let frames = part.len() as i64 / 2;
            self.past.extend_from_slice(part);
            let out = self.now - self.delay as i64;
            self.now += frames;
            let keep = self.rate as i64 * 9;
            if self.now - self.start > keep * 2 {
                let drop = self.now - self.start - keep;
                self.past.drain(..drop as usize * 2);
                self.start += drop;
            }
            if self.knots.len() == 1 && self.ratio == 1.0 {
                crate::stretch::copy_from(&self.past, out - self.start, part);
                continue;
            }
            let (knots, back, past, start, work) = (&self.knots, &self.back, &self.past, self.start, &mut self.work);
            let mut read = |v: i64, mut buf: &mut [f32]| {
                // Cells of 64 samples, each at one speed. They meet without a step, also while the speed changes.
                let mut at = v;
                while !buf.is_empty() {
                    let cell = at.div_euclid(64) * 64;
                    let (b, rest) = buf.split_at_mut(((cell + 64 - at) as usize * 2).min(buf.len()));
                    let (x, y) = (along(back, cell as f64), along(back, (cell + 64) as f64));
                    let step = (y - x) / 64.0;
                    resample(x + (at - cell) as f64 * step, step, b, work, &mut |from, p| crate::stretch::copy_from(past, from - start, p));
                    at += b.len() as i64 / 2;
                    buf = rest;
                }
            };
            self.stretch.render(out, part, &|n| along(knots, n), &mut read);
        }
    }

    fn reset(&mut self, at: i64) {
        self.past.clear();
        self.start = at;
        self.now = at;
        self.knots.clear();
        self.back.clear();
        self.stretch.reset();
    }

    fn latency(&self) -> usize {
        self.delay
    }

    fn settle(&self) -> usize {
        self.delay + Stretcher::settle(self.rate)
    }

    fn learn(&mut self, l: Arc<Learned>) {
        let m = if l.polyphonic { Material::Music } else { Material::Voice };
        if m != self.material {
            self.material = m;
            self.stretch = Stretcher::live(self.rate, m);
        }
    }
}
