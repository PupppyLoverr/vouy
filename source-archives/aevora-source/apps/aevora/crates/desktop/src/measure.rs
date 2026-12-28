//! Prints timings when `AEVORA_MEASURE` is set. Used by `scripts/measure.sh`.

use std::sync::OnceLock;
use std::time::Instant;

static START: OnceLock<Option<Instant>> = OnceLock::new();

pub fn start() {
    let _ = START.set(core_model::brand::env("MEASURE").map(|_| Instant::now()));
}

/// Call at the end of every frame with the processor time of the one before.
pub fn frame(first: bool, cpu: Option<f32>) {
    let Some(Some(start)) = START.get() else { return };
    if first {
        println!("window {:.1}", start.elapsed().as_secs_f64() * 1000.0);
    } else if let Some(cpu) = cpu {
        println!("frame {:.2}", cpu * 1000.0);
    }
}
