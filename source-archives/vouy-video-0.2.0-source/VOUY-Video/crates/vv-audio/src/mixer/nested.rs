//! Reads the mix of a nested sequence at any place.

use super::{STEP, Scene, SequenceMix};
use std::sync::Arc;
use vv_core::Id;

const DEEPEST: u32 = 16;

pub struct Nested {
    id: Id,
    mix: SequenceMix,
    /// Finished pieces of `size` samples, oldest first.
    pieces: Vec<(i64, Vec<f32>)>,
    size: i64,
    epoch: u64,
}

impl Nested {
    /// `back` prepares for reading from the end to the start.
    pub fn new(id: Id, rate: u32, back: bool) -> Self {
        let mut mix = SequenceMix::new(rate);
        mix.patient = back;
        Nested { id, mix, pieces: vec![], size: STEP as i64 * if back { 128 } else { 8 }, epoch: 0 }
    }

    pub fn read(&mut self, scene: &Scene, from: i64, out: &mut [f32]) {
        out.fill(0.0);
        let Some(seq) = scene.project.sequence(self.id).filter(|_| scene.depth < DEEPEST) else { return };
        if self.epoch != scene.nested_epoch {
            self.pieces.clear();
            self.epoch = scene.nested_epoch;
        }
        let end = from + out.len() as i64 / 2;
        let mut k = from.div_euclid(self.size);
        while k * self.size < end {
            let base = k * self.size;
            let i = self.pieces.iter().position(|p| p.0 == k).unwrap_or_else(|| {
                let mut data =
                    if self.pieces.len() as i64 * self.size > scene.rate as i64 * 4 { self.pieces.remove(0).1 } else { vec![0.0; self.size as usize * 2] };
                self.fill(scene, seq, base, &mut data);
                self.pieces.push((k, data));
                self.pieces.len() - 1
            });
            let (a, b) = (from.max(base), end.min(base + self.size));
            out[(a - from) as usize * 2..(b - from) as usize * 2].copy_from_slice(&self.pieces[i].1[(a - base) as usize * 2..(b - base) as usize * 2]);
            k += 1;
        }
    }

    fn fill(&mut self, scene: &Scene, seq: &Arc<vv_core::Sequence>, base: i64, out: &mut [f32]) {
        let inner = Scene { depth: scene.depth + 1, ..*scene };
        for (i, step) in out.chunks_exact_mut(STEP * 2).enumerate() {
            self.mix.step(&inner, seq, base + (i * STEP) as i64, step);
        }
    }
}
