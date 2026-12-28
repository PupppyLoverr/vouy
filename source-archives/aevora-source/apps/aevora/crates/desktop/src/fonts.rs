use eframe::egui;
use egui::{FontData, FontDefinitions, FontFamily, FontId};
use std::sync::Arc;

/// A cut of the typeface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Weight(&'static str);

pub const REGULAR: Weight = Weight("");
pub const MEDIUM: Weight = Weight("medium");
pub const SEMIBOLD: Weight = Weight("semibold");

impl Weight {
    pub fn family(self) -> FontFamily {
        if self.0.is_empty() { FontFamily::Proportional } else { FontFamily::Name(self.0.into()) }
    }

    pub fn at(self, size: f32) -> FontId {
        FontId::new(size, self.family())
    }
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn install(ctx: &egui::Context) {
    macro_rules! font {
        ($file:literal) => {
            include_bytes!(concat!("../assets/fonts/", $file, ".ttf"))
        };
    }
    let files: [(&str, FontFamily, &'static [u8]); 4] = [
        ("Geist", FontFamily::Proportional, font!("Geist-Regular")),
        ("Geist Medium", MEDIUM.family(), font!("Geist-Medium")),
        ("Geist SemiBold", SEMIBOLD.family(), font!("Geist-SemiBold")),
        ("Geist Mono", FontFamily::Monospace, font!("GeistMono-Regular")),
    ];
    let mut fonts = FontDefinitions::empty();
    for (name, family, bytes) in files {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
        // Signs that a cut has not come from the others.
        let mut chain = vec![name.to_string()];
        chain.extend(["Geist", "Geist Mono"].into_iter().filter(|other| *other != name).map(String::from));
        fonts.families.insert(family, chain);
    }
    ctx.set_fonts(fonts);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cut_can_write_other_alphabets() {
        let ctx = egui::Context::default();
        install(&ctx);
        let mut output = ctx.run_ui(Default::default(), |ui| {
            for cut in [REGULAR, MEDIUM, SEMIBOLD] {
                let font = cut.at(20.0);
                for text in ["Thursday, 16 April", "Žluťoučký kůň", "Tiếng Việt", "Привет", "a → b – c … “d”"]
                {
                    assert!(ui.fonts_mut(|f| f.has_glyphs(&font, text)), "{cut:?}: {text}");
                }
            }
        });
        output.textures_delta.clear();
    }
}
