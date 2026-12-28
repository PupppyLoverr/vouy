//! Mixes the sound of a sequence and analyses sound. All buffers are interleaved stereo unless a name says mono.

pub mod analysis;
mod dsp;
pub mod effects;
pub mod loudness;
pub mod mixer;
pub mod output;
pub mod stretch;
pub mod synth;
pub mod whole;
#[cfg(test)]
mod testing;

pub use mixer::{Levels, Mixer};

use vv_core::MediaItem;

/// Where the mixer gets decoded sound. The engine implements this with its caches.
pub trait SoundSource: Send + Sync {
    /// Fills `out` with stereo at `rate`, starting `start` samples into the media. Silence outside it.
    fn read(&self, media: &MediaItem, start: i64, rate: u32, out: &mut [f32]);
}
