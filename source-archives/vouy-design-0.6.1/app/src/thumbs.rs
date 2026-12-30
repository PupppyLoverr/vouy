//! Small pictures of layers and files, drawn away from the main thread.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::RenderImage;
use image::RgbaImage;
use vouy_design_core::doc::{Document, NodeId};
use vouy_design_core::render::{Viewport, render_node, render_page};
use vouy_design_core::{Editor, file, kernel, paths};

/// The pictures on the start screen, at twice the size they are shown at.
pub const FILE_PICTURE: (u32, u32) = (440, 280);
/// Files above this are listed without a picture.
const MAX_FILE: u64 = 48 * 1024 * 1024;

/// Runs work that may follow deeply nested layers. `None` when it failed.
pub fn with_room<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    std::thread::Builder::new().stack_size(32 << 20).spawn(work).ok()?.join().ok()
}

fn straight(pixmap: vouy_design_core::render::tiny_skia::Pixmap) -> Option<RgbaImage> {
    let (w, h) = (pixmap.width(), pixmap.height());
    RgbaImage::from_raw(w, h, pixmap.take_demultiplied())
}

/// One layer, no larger than `max` pixels.
pub fn layer(doc: &Document, id: NodeId, max: (u32, u32)) -> Option<RgbaImage> {
    let size = doc.get(id)?.size;
    let scale = (max.0 as f32 / size.x.max(1.)).min(max.1 as f32 / size.y.max(1.)).min(2.);
    straight(render_node(doc, id, scale).filter(|_| scale.is_finite() && scale > 0.)?)
}

/// The first page of a document.
pub fn page(doc: Document) -> Option<RgbaImage> {
    let (w, h) = FILE_PICTURE;
    let ed = Editor::open(doc);
    let mut target = vouy_design_core::render::tiny_skia::Pixmap::new(w, h)?;
    let mut view = vouy_design_core::canvas::View::default();
    if let Some(bounds) = ed.page_bounds() {
        view.fit(bounds, vouy_design_core::doc::Vec2::new(w as f32, h as f32), 2.);
    }
    render_page(&ed.doc, ed.page(), &Viewport { offset: view.offset, zoom: view.zoom, dpr: 1. }, &mut target);
    straight(target)
}

/// All of a page, no larger than `max`. What is far too tall shows its upper part.
pub fn area(ed: &Editor, max: (u32, u32)) -> Option<RgbaImage> {
    let b = ed.page_bounds().filter(|b| b.w > 0. && b.h > 0.)?;
    let scale = (max.0 as f32 / b.w).min(2.).min((max.1 as f32 / b.h).max(max.0 as f32 / b.w * 0.5));
    let size = |v: f32, most: u32| ((v * scale).ceil() as u32).clamp(1, most);
    let mut target = vouy_design_core::render::tiny_skia::Pixmap::new(size(b.w, max.0), size(b.h, max.1))?;
    render_page(&ed.doc, ed.page(), &Viewport { offset: vouy_design_core::doc::Vec2::new(b.x, b.y), zoom: scale, dpr: 1. }, &mut target);
    straight(target)
}

pub fn upload(image: RgbaImage) -> Option<Arc<RenderImage>> {
    let (w, h) = image.dimensions();
    let mut pixels = image.into_raw();
    kernel::swap_red_blue(&mut pixels);
    Some(Arc::new(RenderImage::new([image::Frame::new(RgbaImage::from_raw(w, h, pixels)?)])))
}

pub fn folder() -> PathBuf {
    paths::data_dir().join("thumbnails")
}

/// The name of the kept picture. It changes with the file.
fn kept_name(path: &Path) -> Option<String> {
    let info = std::fs::metadata(path).ok().filter(|m| m.is_file() && m.len() <= MAX_FILE)?;
    let mut hash = DefaultHasher::new();
    (path, info.len(), info.modified().ok()).hash(&mut hash);
    Some(format!("{:016x}.png", hash.finish()))
}

/// The picture of a file, from the folder of kept ones when the file did not change.
pub fn of_file(folder: &Path, path: &Path) -> Option<RgbaImage> {
    let kept = folder.join(kept_name(path)?);
    if let Some(image) = image::open(&kept).ok().map(|i| i.to_rgba8()).filter(|i| i.dimensions() == FILE_PICTURE) {
        return Some(image);
    }
    let image = page(file::load(path).ok()?.doc)?;
    // Without a kept picture the next start only takes a little longer.
    let _ = std::fs::create_dir_all(folder).and_then(|_| image.save(&kept).map_err(std::io::Error::other));
    Some(image)
}

/// Deletes kept pictures of files that are no longer listed or have changed.
pub fn tidy(folder: &Path, files: &[PathBuf]) {
    let keep: Vec<String> = files.iter().filter_map(|p| kept_name(p)).collect();
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.ends_with(".png") && !keep.contains(&name) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}
