use crate::icon_table::ICONS;
use eframe::egui;
use egui::{Color32, ColorImage, Id, Pos2, Rect, TextureHandle, TextureId, TextureOptions, Vec2, pos2};
use resvg::{tiny_skia, usvg};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

type Cache = Arc<Mutex<HashMap<(&'static str, u32, Fill), Option<TextureHandle>>>>;

/// How much of an icon is filled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Fill {
    None,
    Light,
    Full,
}

/// Draws the icon `name` around `center`. `solid` gives it a light fill, for
/// the place a person is in.
pub fn paint(painter: &egui::Painter, name: &str, center: Pos2, size: f32, color: Color32, solid: bool) {
    draw_at(painter, name, center, size, color, if solid { Fill::Light } else { Fill::None });
}

/// Like `paint`, with the whole shape filled, such as the flag of what is urgent.
pub fn paint_full(painter: &egui::Painter, name: &str, center: Pos2, size: f32, color: Color32) {
    draw_at(painter, name, center, size, color, Fill::Full);
}

fn draw_at(painter: &egui::Painter, name: &str, center: Pos2, size: f32, color: Color32, fill: Fill) {
    let Some(texture) = texture(painter.ctx(), name, size, fill) else {
        return;
    };
    let scale = painter.ctx().pixels_per_point();
    let min = center - Vec2::splat(size / 2.0);
    let min = pos2((min.x * scale).round() / scale, (min.y * scale).round() / scale);
    let side = (size * scale).round().max(1.0) / scale;
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    painter.image(texture, Rect::from_min_size(min, Vec2::splat(side)), uv, color);
}

fn texture(ctx: &egui::Context, name: &str, size: f32, fill: Fill) -> Option<TextureId> {
    let index = ICONS.binary_search_by(|(n, _)| (*n).cmp(name)).ok()?;
    let (name, source) = ICONS[index];
    let pixels = (size * ctx.pixels_per_point()).round().clamp(1.0, 512.0) as u32;
    let cache: Cache = ctx.data_mut(|data| data.get_temp_mut_or_default::<Cache>(Id::unique("icons")).clone());
    let mut cache = cache.lock().ok()?;
    let entry = cache.entry((name, pixels, fill)).or_insert_with(|| {
        let image = draw(source, pixels, fill)?;
        Some(ctx.load_texture(name, image, TextureOptions::LINEAR))
    });
    entry.as_ref().map(TextureHandle::id)
}

/// White with the icon as its alpha, so it can take any color.
fn draw(source: &str, pixels: u32, fill: Fill) -> Option<ColorImage> {
    let mut source = source.replace("currentColor", "#fff");
    let share = match fill {
        Fill::None => "0",
        Fill::Light => ".16",
        Fill::Full => "1",
    };
    source = source.replacen(r#"fill="none""#, &format!(r##"fill="#fff" fill-opacity="{share}""##), 1);
    let tree = usvg::Tree::from_str(&source, &usvg::Options::default(), &usvg::Resolvers::default()).ok()?;
    let mut map = tiny_skia::Pixmap::new(pixels, pixels)?;
    let scale = pixels as f32 / tree.size().width().max(1.0);
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut map.as_mut());
    let alpha = map.data().chunks_exact(4).map(|p| Color32::from_white_alpha(p[3])).collect();
    Some(ColorImage::new([pixels as usize; 2], alpha))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sign_to_stop_is_a_full_square() {
        let source = ICONS.iter().find(|(name, _)| *name == "stop").unwrap().1;
        let image = draw(source, 24, Fill::None).unwrap();
        assert_eq!([(12, 12), (1, 12), (12, 1)].map(|at| image[at].a()), [255, 0, 0]);
    }

    #[test]
    fn every_icon_can_be_found_and_drawn() {
        assert!(ICONS.is_sorted_by_key(|(name, _)| *name));
        for (name, source) in ICONS {
            for fill in [Fill::None, Fill::Light, Fill::Full] {
                let image = draw(source, 32, fill).unwrap_or_else(|| panic!("{name}"));
                assert!(image.pixels().iter().any(|p| p.a() > 200), "{name} is empty");
            }
        }
    }
}
