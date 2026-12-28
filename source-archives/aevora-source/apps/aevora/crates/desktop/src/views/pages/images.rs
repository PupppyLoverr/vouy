use core_model::Workspace;
use core_model::import::attachment_name;
use eframe::egui;
use egui::{ColorImage, TextureHandle, TextureOptions, Vec2, vec2};
use image::{DynamicImage, ImageDecoder, ImageReader, Limits};
use resvg::{tiny_skia, usvg};
use std::collections::HashMap;
use std::io::Cursor;
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

/// Wider images are made smaller before they go to the graphics card.
const MOST_WIDE: u32 = 1600;
const MOST_FILE: u64 = 64 * 1024 * 1024;
const MOST_BYTES: usize = 96 * 1024 * 1024;
/// Seconds until a file that was missing is looked for again.
const AGAIN: f64 = 3.0;

enum Slot {
    Loading,
    Ready {
        texture: TextureHandle,
        bytes: usize,
        used: u64,
    },
    /// Loaded once, and dropped to save memory.
    Dropped,
    /// Not there when it was looked for at this time.
    Missing(f64),
}

impl Slot {
    fn bytes(&self) -> usize {
        if let Self::Ready { bytes, .. } = self { *bytes } else { 0 }
    }
}

/// The address of a picture and its file.
type Asked = (String, PathBuf);

struct Loaded {
    address: String,
    found: Option<(ColorImage, Vec2)>,
}

/// The images of the page that is open. They are read on another thread, and
/// those not seen for a while make room for others.
#[derive(Default)]
pub struct Images {
    slots: HashMap<String, Slot>,
    sizes: HashMap<String, Vec2>,
    pipe: Option<(Sender<Asked>, Receiver<Loaded>)>,
    clock: u64,
}

impl Images {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The size in pixels, once it is known.
    pub fn size(&self, address: &str) -> Option<Vec2> {
        self.sizes.get(address).copied()
    }

    pub fn is_missing(&self, address: &str) -> bool {
        matches!(self.slots.get(address), Some(Slot::Missing(_)))
    }

    /// Takes in what was read since the last call. Returns true when there is
    /// something new to show.
    pub fn arrived(&mut self, ctx: &egui::Context) -> bool {
        self.clock += 1;
        let Some((_, results)) = &self.pipe else { return false };
        let loaded: Vec<Loaded> = results.try_iter().collect();
        let mut new = false;
        for Loaded { address, found } in loaded {
            new |= found.is_some() || !self.is_missing(&address);
            let slot = match found {
                Some((image, size)) => {
                    self.sizes.insert(address.clone(), size);
                    let bytes = image.pixels().len() * 4;
                    let texture = ctx.load_texture(&address, image, TextureOptions::LINEAR);
                    Slot::Ready { texture, bytes, used: self.clock }
                }
                None => Slot::Missing(ctx.input(|i| i.time)),
            };
            self.slots.insert(address, slot);
        }
        if new {
            self.make_room();
        }
        new
    }

    fn bytes(&self) -> usize {
        self.slots.values().map(Slot::bytes).sum()
    }

    fn make_room(&mut self) {
        let mut all = self.bytes();
        let mut old: Vec<(u64, String)> = self
            .slots
            .iter()
            .filter_map(|(address, slot)| match slot {
                Slot::Ready { used, .. } if used + 2 < self.clock => Some((*used, address.clone())),
                _ => None,
            })
            .collect();
        old.sort_unstable();
        for (_, address) in old {
            if all <= MOST_BYTES {
                break;
            }
            if let Some(slot) = self.slots.insert(address, Slot::Dropped) {
                all -= slot.bytes();
            }
        }
    }

    /// The image to draw, or nothing while it is read or when it is missing.
    pub fn get(&mut self, ctx: &egui::Context, address: &str, place: &Place) -> Option<TextureHandle> {
        let now = ctx.input(|i| i.time);
        match self.slots.get_mut(address) {
            Some(Slot::Ready { texture, used, .. }) => {
                *used = self.clock;
                return Some(texture.clone());
            }
            Some(Slot::Loading) => return None,
            Some(Slot::Missing(when)) if now - *when < AGAIN => return None,
            Some(Slot::Missing(when)) => *when = now,
            Some(Slot::Dropped) | None => drop(self.slots.insert(address.to_string(), Slot::Loading)),
        }
        let asked = place.file(address).is_some_and(|path| {
            let pipe = self.pipe.get_or_insert_with(|| start(ctx));
            pipe.0.send((address.to_string(), path)).is_ok()
        });
        if !asked {
            self.slots.insert(address.to_string(), Slot::Missing(f64::INFINITY));
        }
        None
    }
}

fn start(ctx: &egui::Context) -> (Sender<Asked>, Receiver<Loaded>) {
    let (ask, asked) = channel::<Asked>();
    let (answer, answers) = channel();
    let ctx = ctx.clone();
    let run = move || {
        for (address, path) in asked {
            let found = read(&path);
            if answer.send(Loaded { address, found }).is_err() {
                return;
            }
            ctx.request_repaint();
        }
    };
    let _ = std::thread::Builder::new().name("images".into()).spawn(run);
    (ask, answers)
}

/// Where the addresses in a page lead.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    root: PathBuf,
    attachments: PathBuf,
    folder: PathBuf,
}

impl Place {
    pub fn new(ws: &Workspace, page: &Path) -> Self {
        Self {
            root: ws.root().to_path_buf(),
            attachments: ws.attachments(),
            folder: page.parent().unwrap_or(ws.root()).to_path_buf(),
        }
    }

    /// The file that an address means. Only files in the workspace are found.
    pub fn file(&self, address: &str) -> Option<PathBuf> {
        if let Some(name) = attachment_name(address) {
            return Some(self.attachments.join(name));
        }
        if is_web(address) || address.starts_with('#') {
            return None;
        }
        let mut path = self.folder.clone();
        for part in Path::new(&decode(address.split(['#', '?']).next()?)?).components() {
            match part {
                Component::Normal(name) => path.push(name),
                Component::ParentDir => drop(path.pop()),
                Component::CurDir => {}
                Component::RootDir | Component::Prefix(_) => return None,
            }
        }
        path.starts_with(&self.root).then_some(path)
    }
}

/// Whether an address leads out of the app, such as `https:` or `mailto:`.
pub fn is_web(address: &str) -> bool {
    address.split_once(':').is_some_and(|(scheme, _)| {
        scheme.len() > 1 && scheme.bytes().all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b))
    })
}

fn decode(text: &str) -> Option<String> {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((first, after)) = rest.split_first() {
        let hex = after.get(..2).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex.filter(|_| *first == b'%') {
            Some(byte) => {
                out.push(byte);
                rest = &after[2..];
            }
            None => {
                out.push(*first);
                rest = after;
            }
        }
    }
    String::from_utf8(out).ok()
}

fn read(path: &Path) -> Option<(ColorImage, Vec2)> {
    if std::fs::metadata(path).ok()?.len() > MOST_FILE {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")) { drawing(&bytes) } else { photo(&bytes) }
}

fn photo(bytes: &[u8]) -> Option<(ColorImage, Vec2)> {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(20_000);
    limits.max_image_height = Some(20_000);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let turn = decoder.orientation().ok();
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(turn) = turn {
        image.apply_orientation(turn);
    }
    let size = vec2(image.width() as f32, image.height() as f32);
    if image.width() > MOST_WIDE || image.height() > MOST_WIDE * 2 {
        image = image.thumbnail(MOST_WIDE, MOST_WIDE * 2);
    }
    let pixels = image.into_rgba8();
    let shape = [pixels.width() as usize, pixels.height() as usize];
    Some((ColorImage::from_rgba_unmultiplied(shape, pixels.as_raw()), size))
}

fn drawing(bytes: &[u8]) -> Option<(ColorImage, Vec2)> {
    // A drawing may carry pictures, but it may not read other files.
    let resolvers = usvg::Resolvers {
        image_href: usvg::ImageHrefResolver { resolve_string: Box::new(|_, _, _| None), ..Default::default() },
    };
    let tree = usvg::Tree::from_data(bytes, &usvg::Options::default(), &resolvers).ok()?;
    let (wide, high) = (tree.size().width(), tree.size().height());
    let most = MOST_WIDE as f32;
    let scale = (most / wide).min(most * 2.0 / high).min(2.0);
    let mut pixels =
        tiny_skia::Pixmap::new(((wide * scale).ceil() as u32).max(1), ((high * scale).ceil() as u32).max(1))?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixels.as_mut());
    let shape = [pixels.width() as usize, pixels.height() as usize];
    Some((ColorImage::from_rgba_premultiplied(shape, pixels.data()), vec2(wide, high)))
}

/// A picture from the clipboard as the bytes of a PNG file.
pub fn to_png(image: &ColorImage) -> Option<Vec<u8>> {
    let bytes: Vec<u8> = image.pixels().iter().flat_map(|p| p.to_srgba_unmultiplied()).collect();
    let picture = image::RgbaImage::from_raw(image.width() as u32, image.height() as u32, bytes)?;
    let mut out = Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Color32;

    #[test]
    fn addresses_lead_to_files_in_the_workspace_only() {
        let place = Place { root: "/w".into(), attachments: "/w/attachments".into(), folder: "/w/documents/a".into() };
        let file = |address: &str| place.file(address).map(|p| p.to_string_lossy().into_owned());
        assert_eq!(file("attachments/a%20b.png").as_deref(), Some("/w/attachments/a b.png"));
        assert_eq!(file("pics/x.png").as_deref(), Some("/w/documents/a/pics/x.png"));
        assert_eq!(file("../c%C3%A9.png").as_deref(), Some("/w/documents/cé.png"));
        assert_eq!(file("../../../etc/passwd"), None);
        assert_eq!(file("/etc/passwd"), None);
        assert_eq!(file("https://x.y/z.png"), None);
        assert_eq!(file("file:///etc/passwd"), None);
    }

    #[test]
    fn pictures_that_are_not_seen_make_room_for_others() {
        let root = core_model::fsx::scratch("many-pictures");
        let place = Place { attachments: root.join("attachments"), folder: root.clone(), root };
        let ctx = egui::Context::default();
        let png = to_png(&ColorImage::filled([1600, 1000], Color32::RED)).unwrap();
        let mut images = Images::default();
        let mut most = 0;
        for i in 0..40 {
            let name = format!("{i}.png");
            std::fs::write(place.folder.join(&name), &png).unwrap();
            for _ in 0..3000 {
                images.arrived(&ctx);
                if images.get(&ctx, &name, &place).is_some() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            assert!(images.size(&name).is_some(), "{name}");
            most = most.max(images.bytes());
        }
        assert!(most <= MOST_BYTES + 2 * 1600 * 1000 * 4, "{most}");
        assert!(images.size("0.png").is_some(), "the page keeps its height");
        assert!(images.get(&ctx, "0.png", &place).is_none(), "the first one is read again");
    }

    #[test]
    fn pictures_and_drawings_are_read_and_large_ones_made_smaller() {
        let png = to_png(&ColorImage::filled([2000, 10], Color32::RED)).unwrap();
        let (image, size) = photo(&png).unwrap();
        assert_eq!((image.resolution(), size), ([1600, 8], vec2(2000.0, 10.0)));
        assert_eq!(image.pixels()[0], Color32::RED);
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="#00f"/></svg>"##;
        let (image, size) = drawing(svg).unwrap();
        assert_eq!((image.resolution(), size), ([40, 20], vec2(20.0, 10.0)));
        assert_eq!(image.pixels()[45], Color32::BLUE);
        assert!(photo(b"no picture").is_none() && drawing(b"<svg").is_none());
    }
}
