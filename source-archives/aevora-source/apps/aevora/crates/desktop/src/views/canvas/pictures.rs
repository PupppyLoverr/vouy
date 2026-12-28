use eframe::egui;
use egui::{ColorImage, TextureHandle, TextureId, TextureOptions};
use image::imageops::FilterType;
use resvg::{tiny_skia, usvg};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

/// Decoded pictures may take this much memory.
const LIMIT: usize = 192 << 20;
const AT_ONCE: usize = 2;
const LARGEST: u32 = 4096;
const MOST_MEMORY: u64 = 512 << 20;

type Done = (String, u32, Result<Decoded, String>);

struct Decoded {
    image: ColorImage,
    /// The size of the file, before it was scaled.
    full: [u32; 2],
}

enum State {
    Loading,
    Ready { texture: TextureHandle, side: u32, full: [u32; 2] },
    Broken,
}

struct Entry {
    state: State,
    /// The size being decoded, when that is larger than what is shown.
    wanted: u32,
    used: u64,
}

/// What can be drawn for an image now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Picture {
    Loading,
    Ready { texture: TextureId, size: [u32; 2] },
    Broken,
}

/// Reads images on other threads, in about the size they are shown at, and
/// forgets the ones that were not shown for the longest time.
pub struct Pictures {
    folder: PathBuf,
    entries: HashMap<String, Entry>,
    queue: Vec<(String, u32)>,
    running: usize,
    frame: u64,
    out: Sender<Done>,
    done: Receiver<Done>,
}

impl Default for Pictures {
    fn default() -> Self {
        let (out, done) = channel();
        Self { folder: PathBuf::new(), entries: HashMap::new(), queue: Vec::new(), running: 0, frame: 0, out, done }
    }
}

impl Pictures {
    pub fn begin(&mut self, ctx: &egui::Context, folder: PathBuf) {
        if self.folder != folder {
            *self = Self { folder, ..Self::default() };
        }
        self.frame += 1;
        while let Ok((file, side, result)) = self.done.try_recv() {
            self.running = self.running.saturating_sub(1);
            let Some(entry) = self.entries.get_mut(&file) else { continue };
            match result {
                Ok(Decoded { image, full }) => {
                    let texture = ctx.load_texture(format!("canvas {file}"), image, TextureOptions::LINEAR);
                    entry.state = State::Ready { texture, side, full };
                }
                Err(_) if !matches!(entry.state, State::Ready { .. }) => entry.state = State::Broken,
                Err(_) => {}
            }
        }
        self.forget();
        self.start(ctx);
    }

    /// The picture in `file`, wanted at `side` pixels for its longer side.
    pub fn get(&mut self, file: &str, side: f32) -> Picture {
        let step = (side.max(1.0) as u32).clamp(128, LARGEST).next_power_of_two().min(LARGEST);
        let frame = self.frame;
        let entry = self.entries.entry(file.to_string()).or_insert_with(|| Entry {
            state: State::Loading,
            wanted: 0,
            used: frame,
        });
        entry.used = frame;
        let enough = match &entry.state {
            State::Ready { side, full, .. } => *side >= step || *side >= full[0].max(full[1]),
            State::Broken => true,
            State::Loading => false,
        };
        if !enough && entry.wanted < step {
            entry.wanted = step;
            self.queue.retain(|(name, _)| name != file);
            self.queue.push((file.to_string(), step));
        }
        match &entry.state {
            State::Loading => Picture::Loading,
            State::Ready { texture, full, .. } => Picture::Ready { texture: texture.id(), size: *full },
            State::Broken => Picture::Broken,
        }
    }

    pub fn start(&mut self, ctx: &egui::Context) {
        while self.running < AT_ONCE
            && let Some((file, side)) = self.queue.pop()
        {
            self.running += 1;
            let (path, out, ctx) = (self.folder.join(&file), self.out.clone(), ctx.clone());
            std::thread::spawn(move || {
                let result = std::panic::catch_unwind(|| decode(&path, side));
                let result = result.unwrap_or_else(|_| Err("The image could not be read.".into()));
                if out.send((file, side, result)).is_ok() {
                    ctx.request_repaint();
                }
            });
        }
    }

    fn forget(&mut self) {
        let size = |e: &Entry| match &e.state {
            State::Ready { texture, .. } => texture.byte_size(),
            _ => 0,
        };
        let mut total: usize = self.entries.values().map(size).sum();
        while total > LIMIT {
            let idle = self.entries.iter().filter(|(_, e)| e.used + 1 < self.frame && size(e) > 0);
            let Some(oldest) = idle.min_by_key(|(_, e)| e.used).map(|(file, _)| file.clone()) else { break };
            total -= self.entries.remove(&oldest).as_ref().map_or(0, size);
        }
    }
}

/// The size of an image file, without decoding all of it.
pub fn size_of(path: &Path) -> Option<[u32; 2]> {
    if let Ok(reader) = image::ImageReader::open(path).and_then(|r| r.with_guessed_format())
        && let Ok((w, h)) = reader.into_dimensions()
    {
        return Some([w, h]);
    }
    let size = drawing(path).ok()?.size();
    Some([size.width().ceil() as u32, size.height().ceil() as u32])
}

fn decode(path: &Path, side: u32) -> Result<Decoded, String> {
    let mut reader = image::ImageReader::open(path).and_then(|r| r.with_guessed_format()).map_err(|e| e.to_string())?;
    if reader.format().is_none() {
        return decode_drawing(path, side);
    }
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(MOST_MEMORY);
    reader.limits(limits);
    let picture = reader.decode().map_err(|e| e.to_string())?;
    let full = [picture.width(), picture.height()];
    let small = if full[0].max(full[1]) > side { picture.resize(side, side, FilterType::Triangle) } else { picture };
    let pixels = small.to_rgba8();
    let size = [pixels.width() as usize, pixels.height() as usize];
    Ok(Decoded { image: ColorImage::from_rgba_unmultiplied(size, pixels.as_raw()), full })
}

fn drawing(path: &Path) -> Result<usvg::Tree, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    // A drawing may not pull in other files of this computer.
    let mut resolvers = usvg::Resolvers::default();
    resolvers.image_href.resolve_string = Box::new(|_, _, _| None);
    usvg::Tree::from_data(&bytes, &usvg::Options::default(), &resolvers).map_err(|e| e.to_string())
}

fn decode_drawing(path: &Path, side: u32) -> Result<Decoded, String> {
    let tree = drawing(path)?;
    let (w, h) = (tree.size().width(), tree.size().height());
    let scale = side as f32 / w.max(h).max(1.0);
    let pixels = |v: f32| (v * scale).ceil().clamp(1.0, LARGEST as f32) as u32;
    let mut map = tiny_skia::Pixmap::new(pixels(w), pixels(h)).ok_or("The image is empty.")?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut map.as_mut());
    let size = [map.width() as usize, map.height() as usize];
    Ok(Decoded {
        image: ColorImage::from_rgba_premultiplied(size, map.data()),
        full: [w.ceil() as u32, h.ceil() as u32],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_are_scaled_down_to_what_is_needed() {
        let dir = core_model::fsx::scratch("canvas-pictures");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("large.png");
        image::RgbaImage::from_pixel(900, 300, image::Rgba([200, 10, 10, 255])).save(&path).unwrap();
        let small = decode(&path, 256).unwrap();
        assert_eq!((small.image.width(), small.full), (256, [900, 300]));
        assert_eq!(decode(&path, 1024).unwrap().image.width(), 900);
        assert_eq!(size_of(&path), Some([900, 300]));
    }

    #[test]
    fn drawings_are_read_too_and_damaged_files_are_refused() {
        let dir = core_model::fsx::scratch("canvas-drawings");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.svg");
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20" fill="#f00"/></svg>"##;
        std::fs::write(&path, svg).unwrap();
        let shown = decode(&path, 128).unwrap();
        assert_eq!((shown.image.width(), shown.image.height(), shown.full), (128, 64, [40, 20]));
        std::fs::write(&path, b"\x89PNG\r\n\x1a\nnothing").unwrap();
        assert!(decode(&path, 128).is_err());
        assert!(decode(&dir.join("gone.png"), 128).is_err());
    }
}
