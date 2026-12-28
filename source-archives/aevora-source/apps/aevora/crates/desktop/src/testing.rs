//! Runs the whole app without a window, for tests.

use crate::app::App;
use crate::files::Files;
use crate::start::Window;
use core_model::Workspace;
use core_model::config::{Config, ThemeChoice};
use core_model::store::Writer;
use core_model::workspace::OpenError;
use eframe::egui;
use egui::epaint::{ImageData, Primitive, TextureId};
use egui::{Color32, ColorImage, Pos2, TexturesDelta, pos2};
use egui_kittest::Harness;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The app on a new, empty workspace.
pub fn app(name: &str) -> Harness<'static, App> {
    app_with(name, [1180.0, 760.0], Config::default(), |_| {})
}

/// The app with its own window size and settings. `fill` puts things into the
/// workspace first.
pub fn app_with(
    name: &str,
    size: [f32; 2],
    config: Config,
    fill: impl FnOnce(&mut Workspace),
) -> Harness<'static, App> {
    let dir = core_model::fsx::scratch(name);
    open(&dir, size, config, fill)
}

/// Opens a workspace folder that exists. Drop the first harness before opening
/// the same folder again.
pub fn open(dir: &Path, size: [f32; 2], config: Config, fill: impl FnOnce(&mut Workspace)) -> Harness<'static, App> {
    build(dir, size, config, fill, false)
}

/// As `open`, for a folder with letters that no font of the app has. Tests have
/// no fonts of the system, so these show as boxes.
pub fn open_any_letters(dir: &Path, size: [f32; 2], config: Config) -> Harness<'static, App> {
    build(dir, size, config, |_| {}, true)
}

fn build(
    dir: &Path,
    size: [f32; 2],
    mut config: Config,
    fill: impl FnOnce(&mut Workspace),
    any_letters: bool,
) -> Harness<'static, App> {
    let mut ws = open_patiently(&dir.join("workspace"));
    fill(&mut ws);
    config.system_frame = false;
    config.system_notifications = false;
    config.welcomed = true;
    config.reduce_motion = true;
    if config.theme == ThemeChoice::System {
        config.theme = ThemeChoice::Dark;
    }
    let path = dir.join("config.json");
    let builder = Harness::builder();
    let builder = if any_letters { builder.allow_missing_glyphs() } else { builder };
    builder
        .with_size(size)
        .with_pixels_per_point(1.5)
        .with_max_steps(12)
        .renderer(Raster::default())
        .build_eframe(move |cc| App::new(&cc.egui_ctx, ws, config, path, Files::default()))
}

/// Waits a little for the lock, because a process that another test starts at
/// this moment holds a copy of it until it runs.
fn open_patiently(root: &Path) -> Workspace {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        match Workspace::open(root, Writer::inline()) {
            Err(OpenError::Busy) if std::time::Instant::now() < until => {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            done => return done.expect("workspace opens"),
        }
    }
}

/// The window as it starts, also when its folder cannot be opened.
pub fn start(root: &Path, config_path: PathBuf) -> Harness<'static, Window> {
    let config = Config::load(&config_path);
    let config = Config { reduce_motion: true, theme: ThemeChoice::Dark, welcomed: true, ..config };
    let root = root.to_path_buf();
    Harness::builder()
        .with_size([1180.0, 760.0])
        .with_pixels_per_point(1.5)
        .with_max_steps(12)
        .renderer(Raster::default())
        .build_eframe(move |cc| Window::new(&cc.egui_ctx, &root, config, config_path, false))
}

/// Writes what the window shows to `target/shots`, at one and a half times the size.
pub fn shot<A>(harness: &mut Harness<'static, A>, name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/shots");
    std::fs::create_dir_all(&dir).expect("shots folder");
    harness.run_steps(2);
    let path = dir.join(format!("{name}.png"));
    harness.render().expect("renders").save(&path).expect("saves");
    path
}

/// Draws the meshes of egui on the processor.
#[derive(Default)]
pub struct Raster {
    textures: HashMap<TextureId, ColorImage>,
}

impl egui_kittest::TestRenderer for Raster {
    fn handle_delta(&mut self, delta: &mut TexturesDelta) {
        for (id, patches) in delta.set.drain() {
            for patch in patches {
                let ImageData::Color(image) = &patch.image;
                let Some([left, top]) = patch.pos else {
                    self.textures.insert(id, (**image).clone());
                    continue;
                };
                let target = self.textures.get_mut(&id).expect("texture exists before its patch");
                for y in 0..image.height() {
                    for x in 0..image.width() {
                        target[(left + x, top + y)] = image[(x, y)];
                    }
                }
            }
        }
        delta.free.clear();
    }

    fn render(&mut self, ctx: &egui::Context, output: &egui::FullOutput) -> Result<image::RgbaImage, String> {
        let scale = ctx.pixels_per_point();
        let size = ctx.content_rect().size() * scale;
        let (width, height) = (size.x.round() as i32, size.y.round() as i32);
        let mut pixels = vec![[0.0_f32; 4]; (width * height) as usize];
        for clipped in ctx.tessellate(output.shapes.clone(), scale) {
            let Primitive::Mesh(mesh) = clipped.primitive else {
                continue;
            };
            let texture = self.textures.get(&mesh.texture_id).ok_or("a texture is missing")?;
            let clip = clipped.clip_rect * scale;
            let left = clip.min.x.round().max(0.0) as i32;
            let top = clip.min.y.round().max(0.0) as i32;
            let right = (clip.max.x.round() as i32).min(width);
            let bottom = (clip.max.y.round() as i32).min(height);
            for corners in mesh.indices.chunks_exact(3) {
                let v = [0, 1, 2].map(|i| mesh.vertices[corners[i] as usize]);
                let p = v.map(|v| pos2(v.pos.x * scale, v.pos.y * scale));
                let edge = |a: Pos2, b: Pos2, x: f32, y: f32| (b.x - a.x) * (y - a.y) - (b.y - a.y) * (x - a.x);
                let area = edge(p[0], p[1], p[2].x, p[2].y);
                if area == 0.0 {
                    continue;
                }
                let owns = |a: Pos2, b: Pos2| {
                    let d = (b - a) * area.signum();
                    d.y < 0.0 || (d.y == 0.0 && d.x > 0.0)
                };
                let own = [owns(p[1], p[2]), owns(p[2], p[0]), owns(p[0], p[1])];
                let low = |f: fn(&Pos2) -> f32| p.iter().map(f).fold(f32::MAX, f32::min).floor() as i32;
                let high = |f: fn(&Pos2) -> f32| p.iter().map(f).fold(f32::MIN, f32::max).ceil() as i32;
                for y in low(|p| p.y).max(top)..high(|p| p.y).min(bottom) {
                    for x in low(|p| p.x).max(left)..high(|p| p.x).min(right) {
                        let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
                        let part = [
                            edge(p[1], p[2], cx, cy) / area,
                            edge(p[2], p[0], cx, cy) / area,
                            edge(p[0], p[1], cx, cy) / area,
                        ];
                        if (0..3).any(|i| part[i] < 0.0 || (part[i] == 0.0 && !own[i])) {
                            continue;
                        }
                        let mix = |f: &dyn Fn(usize) -> f32| part[0] * f(0) + part[1] * f(1) + part[2] * f(2);
                        let texel = sample(texture, mix(&|i| v[i].uv.x), mix(&|i| v[i].uv.y));
                        let at = &mut pixels[(y * width + x) as usize];
                        let alpha = mix(&|i| f32::from(v[i].color.to_array()[3]) / 255.0) * texel[3];
                        for c in 0..4 {
                            let ink = mix(&|i| f32::from(v[i].color.to_array()[c]) / 255.0) * texel[c];
                            at[c] = ink + at[c] * (1.0 - alpha);
                        }
                    }
                }
            }
        }
        let bytes = pixels.iter().flat_map(|p| {
            let [r, g, b, a] = p.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
            Color32::from_rgba_premultiplied(r, g, b, a).to_srgba_unmultiplied()
        });
        image::RgbaImage::from_raw(width as u32, height as u32, bytes.collect()).ok_or_else(|| "wrong size".into())
    }
}

fn sample(texture: &ColorImage, u: f32, v: f32) -> [f32; 4] {
    let (w, h) = (texture.width() as i32, texture.height() as i32);
    let (x, y) = (u * w as f32 - 0.5, v * h as f32 - 0.5);
    let (left, top) = (x.floor(), y.floor());
    let (fx, fy) = (x - left, y - top);
    let at = |dx: i32, dy: i32| {
        let (x, y) = ((left as i32 + dx).clamp(0, w - 1), (top as i32 + dy).clamp(0, h - 1));
        texture[(x as usize, y as usize)].to_array()
    };
    let near = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
    std::array::from_fn(|c| {
        let n = near.map(|texel| f32::from(texel[c]) / 255.0);
        (n[0] * (1.0 - fx) + n[1] * fx) * (1.0 - fy) + (n[2] * (1.0 - fx) + n[3] * fx) * fy
    })
}
