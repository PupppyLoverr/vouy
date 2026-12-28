//! Pictures and loudness of files that are over the timeline and not in the project yet. The engine only knows files of
//! the project, so these are read here, once, and let go with the drag.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{App, RenderImage};
use vv_core::{ColorMode, Id};
use vv_core::model::{MediaItem, MediaKind};
use vv_engine::media;
use vv_engine::media_io::{Peaks, VideoReader};
use vv_engine::frame::Frame;

use crate::ui::{drop_picture, to_image};

/// So many pictures of a film are read. A drag is short, and the true ones come with the file.
const PICTURES: usize = 8;

/// What is read of one file, on its way to the window.
pub struct Look {
    pub media: Id,
    pub peaks: Option<Arc<Peaks>>,
    /// Pictures by their second in the file.
    pictures: Vec<(f64, Arc<Frame>)>,
}

/// Reads the pictures or the loudness of a file. `cache` is the folder of the engine, which finds them there later.
pub fn look(m: &MediaItem, cache: &Path, height: usize, stop: &AtomicBool, mut give: impl FnMut(Look)) {
    let path = PathBuf::from(&m.path);
    let on = || !stop.load(Ordering::Relaxed);
    if m.kind != MediaKind::Audio
        && let Ok(mut r) = VideoReader::open(&path, Default::default())
    {
        let n = if m.kind == MediaKind::Image { 1 } else { PICTURES };
        let wide = height * m.info.width.max(1) as usize / m.info.height.max(1) as usize;
        for i in 0..n {
            let at = m.info.duration * i as f64 / n as f64;
            if !on() {
                return;
            }
            if let Ok(f) = r.keyframe(at, Some((wide.max(1), height)), ColorMode::Rec709) {
                give(Look { media: m.id, peaks: None, pictures: vec![(at, f)] });
            }
        }
    }
    if m.info.has_audio
        && let Ok(p) = media::peaks(&path, &cache.join("peaks"), &|_| on())
    {
        give(Look { media: m.id, peaks: Some(Arc::new(p)), pictures: vec![] });
    }
}

#[derive(Default)]
pub struct Guests {
    all: HashMap<Id, Vec<(f64, Arc<RenderImage>)>>,
    /// Ends the reading.
    pub stop: Arc<AtomicBool>,
}

impl Guests {
    pub fn take(&mut self, l: Look) {
        self.all.entry(l.media).or_default().extend(l.pictures.iter().filter_map(|(at, f)| Some((*at, to_image(f)?))));
    }

    /// The picture nearest to a second of the file.
    pub fn picture(&self, media: Id, seconds: f64) -> Option<Arc<RenderImage>> {
        self.all.get(&media)?.iter().min_by(|a, b| (a.0 - seconds).abs().total_cmp(&(b.0 - seconds).abs())).map(|p| p.1.clone())
    }

    pub fn clear(&mut self, cx: &mut App) {
        self.stop.store(true, Ordering::Relaxed);
        self.stop = Arc::default();
        self.all.drain().flat_map(|g| g.1).for_each(|p| drop_picture(p.1, cx));
    }
}
