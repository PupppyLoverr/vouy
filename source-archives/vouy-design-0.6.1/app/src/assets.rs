use std::borrow::Cow;

use gpui::{App, AssetSource, FontFallbacks, SharedString};
use rust_embed::RustEmbed;
use vouy_design_core::render::bundled_fonts;

#[derive(RustEmbed)]
#[folder = "assets"]
#[include = "icons/*"]
#[include = "marks/*"]
#[include = "home/*.svg"]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(Self::get(path).map(|f| f.data))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Self::iter().filter(|p| p.starts_with(path)).map(SharedString::from).collect())
    }
}

pub fn emoji_fallbacks() -> FontFallbacks {
    let names: &[&str] = if cfg!(target_os = "macos") {
        &["Apple Color Emoji", "Noto Color Emoji", "Apple Symbols"]
    } else if cfg!(windows) {
        &["Segoe UI Emoji", "Segoe UI Symbol", "Noto Color Emoji"]
    } else {
        &["Noto Emoji", "Noto Color Emoji", "Twemoji Mozilla", "Noto Sans Symbols 2", "Noto Sans Symbols", "Symbola", "DejaVu Sans"]
    };
    FontFallbacks::from_fonts(names.iter().map(|n| n.to_string()).collect())
}

pub fn load_fonts(cx: &mut App) {
    let fonts = bundled_fonts().iter().filter(|f| f.family.starts_with("Geist")).map(|f| Cow::Borrowed(f.data)).collect();
    if let Err(e) = cx.text_system().add_fonts(fonts) {
        eprintln!("vouy-design: the interface fonts did not load: {e}");
    }
}
