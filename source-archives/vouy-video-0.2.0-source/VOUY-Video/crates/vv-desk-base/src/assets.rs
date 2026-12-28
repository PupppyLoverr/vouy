//! Fonts, icons and shortcut tables, built into the program.

use std::borrow::Cow;

use gpui::{App, AssetSource, SharedString};
use rust_embed::RustEmbed;

/// The fonts of the window: Geist in the weights 400, 500 and 600, Geist Mono in 400 and 500. Both are under the SIL
/// Open Font License, whose text is in `assets/licenses/geist-OFL.txt`. The fonts of a film live in vv-render.
pub const FONTS: [&str; 5] = ["Geist-Medium.ttf", "Geist-Regular.ttf", "Geist-SemiBold.ttf", "GeistMono-Medium.ttf", "GeistMono-Regular.ttf"];

#[derive(RustEmbed)]
#[folder = "assets"]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        Ok(Self::get(path).map(|f| f.data))
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(Self::iter().filter(|p| p.starts_with(path)).map(SharedString::from).collect())
    }
}

pub fn load_fonts(cx: &mut App) {
    let fonts = FONTS.iter().filter_map(|name| Assets::get(&format!("fonts/{name}")).map(|f| f.data)).collect();
    if let Err(e) = cx.text_system().add_fonts(fonts) {
        eprintln!("The built-in fonts could not be loaded: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_geist_is_built_in() {
        let mut found: Vec<String> = Assets::iter().filter_map(|p| p.strip_prefix("fonts/").map(str::to_owned)).collect();
        found.sort();
        assert_eq!(found, FONTS);
        for name in FONTS {
            let font = Assets::get(&format!("fonts/{name}")).expect(name).data;
            assert!(font.starts_with(&[0, 1, 0, 0]), "{name} is not a TrueType font");
        }
        let licence = Assets::get("licenses/geist-OFL.txt").expect("the licence of Geist");
        assert!(String::from_utf8_lossy(&licence.data).contains("SIL OPEN FONT LICENSE Version 1.1"));
    }
}
