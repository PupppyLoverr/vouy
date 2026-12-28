//! Turns a project and a frame number into a picture.

pub mod blend;
pub mod compose;
pub mod effects;
pub mod flow;
pub mod generators;
pub mod lut;
pub mod params;
pub mod scopes;
pub mod text;
pub mod track;
pub mod transitions;
pub mod watch;

pub use compose::{ClipBox, Options, Renderer};
pub use lut::Lut;
pub use params::Params;

use std::sync::Arc;
use vv_core::{ColorMode, MediaItem, Project};
use vv_frame::Frame;

/// Where the renderer gets decoded media. The engine implements this with its caches.
pub trait Sources: Send + Sync {
    /// The picture of a media item at a time, no larger than `max`. None when the file is missing.
    fn picture(&self, media: &MediaItem, seconds: f64, max: (usize, usize), mode: ColorMode) -> Option<Arc<Frame>>;

    fn lut(&self, path: &str) -> Option<Arc<Lut>>;

    /// How much each pixel belongs to the main subject, 0 to 1 in the alpha channel. None until it is ready.
    fn subject(&self, media: &MediaItem, seconds: f64, max: (usize, usize)) -> Option<Arc<Frame>> {
        let _ = (media, seconds, max);
        None
    }

    /// Loudness of the mix in `bands` steps from low to high, 0 to 1, for the audio visual generator.
    fn spectrum(&self, project: &Project, sequence: u64, seconds: f64, bands: usize) -> Vec<f32> {
        let _ = (project, sequence, seconds);
        vec![0.0; bands]
    }

    /// Camera path found by the stabiliser for a media item.
    fn stabilization(&self, media: &MediaItem) -> Option<Arc<track::CameraPath>> {
        let _ = media;
        None
    }
}
