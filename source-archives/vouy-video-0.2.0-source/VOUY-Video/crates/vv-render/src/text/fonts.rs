//! Font files, matching by family, and fallbacks for writing systems a font does not cover.

use super::raster::Mat;
use harfrust::{ShaperData, ShaperInstance};
use parking_lot::{Mutex, RwLock};
use skrifa::instance::{Location, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider, Tag};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, OnceLock};
use unicode_script::{Script, UnicodeScript};
use vv_frame::Frame;
use zeno::{Command, Vector};

const BUILT_IN: &[(&str, bool, &[u8])] = &[
    ("Geist", false, include_bytes!("../../assets/fonts/Geist.ttf")),
    ("Geist", true, include_bytes!("../../assets/fonts/Geist-Italic.ttf")),
    ("Geist Mono", false, include_bytes!("../../assets/fonts/GeistMono.ttf")),
    ("Instrument Serif", false, include_bytes!("../../assets/fonts/InstrumentSerif-Regular.ttf")),
    ("Instrument Serif", true, include_bytes!("../../assets/fonts/InstrumentSerif-Italic.ttf")),
    ("Anton", false, include_bytes!("../../assets/fonts/Anton-Regular.ttf")),
    ("Bebas Neue", false, include_bytes!("../../assets/fonts/BebasNeue-Regular.ttf")),
    ("Playfair Display", false, include_bytes!("../../assets/fonts/PlayfairDisplay.ttf")),
    ("Playfair Display", true, include_bytes!("../../assets/fonts/PlayfairDisplay-Italic.ttf")),
    ("Space Grotesk", false, include_bytes!("../../assets/fonts/SpaceGrotesk.ttf")),
    ("Oswald", false, include_bytes!("../../assets/fonts/Oswald.ttf")),
    ("Caveat", false, include_bytes!("../../assets/fonts/Caveat.ttf")),
    ("Syne", false, include_bytes!("../../assets/fonts/Syne.ttf")),
];

enum Data {
    Static(&'static [u8]),
    Shared(Arc<dyn AsRef<[u8]> + Send + Sync>),
}

/// Shapes of one glyph with y pointing down, for a font size of 1.
pub struct Outline {
    pub path: Vec<Command>,
}

/// A coloured glyph such as an emoji, and the box it fills for a font size of 1.
pub struct Picture {
    pub image: Frame,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// One weight of a face, ready to shape.
pub struct Instance {
    pub shape: ShaperInstance,
    pub location: Location,
}

pub struct Face {
    pub key: u32,
    data: Data,
    index: u32,
    pub italic: bool,
    weights: Option<(f32, f32)>,
    pub upem: f32,
    pub cap: f32,
    pub color: bool,
    pub shaper: ShaperData,
    instances: RwLock<HashMap<u16, Arc<Instance>>>,
    outlines: RwLock<HashMap<(u16, u32), Arc<Outline>>>,
    pictures: Mutex<HashMap<(u32, u32), Option<Arc<Picture>>>>,
    scramble: OnceLock<Vec<(u32, f32, bool)>>,
}

struct Pen(Vec<Command>, f32);

impl Pen {
    fn p(&self, x: f32, y: f32) -> Vector {
        Vector::new(x * self.1, -y * self.1)
    }
}

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.push(Command::MoveTo(self.p(x, y)));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.push(Command::LineTo(self.p(x, y)));
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.0.push(Command::QuadTo(self.p(a, b), self.p(x, y)));
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.0.push(Command::CurveTo(self.p(a, b), self.p(c, d), self.p(x, y)));
    }
    fn close(&mut self) {
        self.0.push(Command::Close);
    }
}

const WGHT: Tag = Tag::new(b"wght");

impl Face {
    fn new(data: Data, index: u32, italic: bool) -> Option<Face> {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let bytes = match &data {
            Data::Static(b) => b,
            Data::Shared(b) => (**b).as_ref(),
        };
        let font = FontRef::from_index(bytes, index).ok()?;
        let m = font.metrics(Size::unscaled(), skrifa::instance::LocationRef::default());
        let upem = if m.units_per_em == 0 { 1000.0 } else { m.units_per_em as f32 };
        let weights = font.axes().get_by_tag(WGHT).map(|a| (a.min_value(), a.max_value()));
        let color = !font.color_glyphs_empty() || !font.bitmap_strikes().is_empty();
        let cap = m.cap_height.map(|c| c / upem).filter(|c| (0.4..1.1).contains(c)).unwrap_or(0.7);
        let shaper = ShaperData::new(&font);
        Some(Face {
            key: NEXT.fetch_add(1, Ordering::Relaxed),
            index,
            italic,
            weights,
            upem,
            cap,
            color,
            shaper,
            instances: RwLock::default(),
            outlines: RwLock::default(),
            pictures: Mutex::default(),
            scramble: OnceLock::new(),
            data,
        })
    }

    pub fn font(&self) -> FontRef<'_> {
        let bytes = match &self.data {
            Data::Static(b) => b,
            Data::Shared(b) => (**b).as_ref(),
        };
        FontRef::from_index(bytes, self.index).expect("checked when the font was loaded")
    }

    pub fn has(&self, c: char) -> bool {
        self.font().charmap().map(c).is_some_and(|g| g.to_u32() != 0)
    }

    /// The weight this face can really show.
    pub fn weight(&self, want: f32) -> u16 {
        self.weights.map_or(0, |(a, b)| want.clamp(a, b).round() as u16)
    }

    pub fn instance(&self, weight: u16) -> Arc<Instance> {
        if let Some(i) = self.instances.read().get(&weight) {
            return i.clone();
        }
        let font = self.font();
        let i = if self.weights.is_some() {
            Arc::new(Instance {
                shape: ShaperInstance::from_variations(&font, [(WGHT, weight as f32)]),
                location: font.axes().location([(WGHT, weight as f32)]),
            })
        } else {
            Arc::new(Instance { shape: ShaperInstance::default(), location: Location::default() })
        };
        self.instances.write().entry(weight).or_insert(i).clone()
    }

    pub fn outline(&self, glyph: u32, weight: u16) -> Arc<Outline> {
        if let Some(o) = self.outlines.read().get(&(weight, glyph)) {
            return o.clone();
        }
        let inst = self.instance(weight);
        let mut pen = Pen(vec![], 1.0 / self.upem);
        if let Some(g) = self.font().outline_glyphs().get(GlyphId::new(glyph)) {
            let _ = g.draw(DrawSettings::unhinted(Size::unscaled(), &inst.location), &mut pen);
        }
        let mut all = self.outlines.write();
        // An animated weight would otherwise fill memory.
        if all.len() > 20_000 {
            all.clear();
        }
        all.entry((weight, glyph)).or_insert(Arc::new(Outline { path: pen.0 })).clone()
    }

    /// The coloured picture of a glyph, sharp enough for `px` pixels per em.
    pub fn picture(&self, glyph: u32, px: f32) -> Option<Arc<Picture>> {
        if !self.color {
            return None;
        }
        // Sizes in steps of a quarter, so a growing emoji reuses pictures.
        let step = ((px.clamp(8.0, 1024.0) / 8.0).log2() * 3.0).ceil() as u32;
        if let Some(p) = self.pictures.lock().get(&(glyph, step)) {
            return p.clone();
        }
        let size = 8.0 * 2f32.powf(step as f32 / 3.0);
        let font = self.font();
        let p = super::color::draw(&font, GlyphId::new(glyph), size).map(Arc::new);
        let mut all = self.pictures.lock();
        if all.len() > 600 {
            all.clear();
        }
        all.insert((glyph, step), p.clone());
        p
    }

    pub fn advance(&self, glyph: u32, weight: u16) -> f32 {
        let i = self.instance(weight);
        self.font().glyph_metrics(Size::unscaled(), &i.location).advance_width(GlyphId::new(glyph)).unwrap_or(0.0) / self.upem
    }

    /// Glyphs to flick through while text is decoded: glyph, width, and whether it is a small letter.
    pub fn scramble(&self) -> &[(u32, f32, bool)] {
        self.scramble.get_or_init(|| {
            let map = self.font().charmap();
            let w = self.weight(400.0);
            "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789#%&$?/+=<>abcdefghijklmnopqrstuvwxyz"
                .chars()
                .filter_map(|c| map.map(c).filter(|g| g.to_u32() != 0).map(|g| (g.to_u32(), self.advance(g.to_u32(), w), c.is_lowercase())))
                .collect()
        })
    }
}

trait ColorTables {
    fn color_glyphs_empty(&self) -> bool;
}

impl ColorTables for FontRef<'_> {
    fn color_glyphs_empty(&self) -> bool {
        use skrifa::raw::TableProvider;
        self.colr().is_err()
    }
}

/// A face with the settings that make it look as asked.
#[derive(Clone)]
pub struct Choice {
    pub face: Arc<Face>,
    pub weight: u16,
    /// Slant the letters because the family has no italic.
    pub slant: bool,
}

impl Choice {
    pub fn slant_matrix(&self) -> Mat {
        if self.slant { Mat::skew(-0.2) } else { Mat::ID }
    }
}

struct Added {
    family: String,
    italic: bool,
    weight: u16,
    face: Arc<Face>,
}

#[derive(Default)]
struct Library {
    built_in: OnceLock<Vec<(&'static str, bool, Arc<Face>)>>,
    added: RwLock<Vec<Added>>,
    system: OnceLock<fontdb::Database>,
    loaded: Mutex<HashMap<fontdb::ID, Option<Arc<Face>>>>,
    chosen: RwLock<HashMap<(String, u16, bool), Choice>>,
    fallback: RwLock<HashMap<(char, bool, bool), Option<Arc<Face>>>>,
    generation: AtomicU32,
}

static LIBRARY: LazyLock<Library> = LazyLock::new(Library::default);

fn built_in() -> &'static [(&'static str, bool, Arc<Face>)] {
    LIBRARY.built_in.get_or_init(|| {
        BUILT_IN
            .iter()
            .map(|(name, italic, data)| (*name, *italic, Arc::new(Face::new(Data::Static(data), 0, *italic).expect("a built-in font is damaged"))))
            .collect()
    })
}

fn system() -> &'static fontdb::Database {
    LIBRARY.system.get_or_init(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        db
    })
}

/// Changes when a font is added, so cached layouts are not reused.
pub fn generation() -> u32 {
    LIBRARY.generation.load(Ordering::Relaxed)
}

fn load(id: fontdb::ID) -> Option<Arc<Face>> {
    if let Some(f) = LIBRARY.loaded.lock().get(&id) {
        return f.clone();
    }
    let db = system();
    let info = db.face(id)?;
    let data = match &info.source {
        fontdb::Source::Binary(d) => Some(Data::Shared(d.clone())),
        fontdb::Source::File(p) | fontdb::Source::SharedFile(p, _) => map_file(p),
    };
    let face = data.and_then(|d| Face::new(d, info.index, info.style != fontdb::Style::Normal)).map(Arc::new);
    LIBRARY.loaded.lock().entry(id).or_insert(face).clone()
}

/// Font collections can be over 50 MB, so files are mapped and shared by their faces.
fn map_file(path: &std::path::Path) -> Option<Data> {
    type Files = Mutex<HashMap<std::path::PathBuf, std::sync::Weak<dyn AsRef<[u8]> + Send + Sync>>>;
    static FILES: LazyLock<Files> = LazyLock::new(Default::default);
    let mut files = FILES.lock();
    if let Some(d) = files.get(path).and_then(|w| w.upgrade()) {
        return Some(Data::Shared(d));
    }
    let mut db = fontdb::Database::new();
    db.load_font_file(path).ok()?;
    let id = db.faces().next()?.id;
    // SAFETY: the file is a font installed on the system. Other programs do not change it in place.
    let (data, _) = unsafe { db.make_shared_face_data(id) }?;
    files.insert(path.to_path_buf(), Arc::downgrade(&data));
    Some(Data::Shared(data))
}

pub fn families() -> Vec<String> {
    let mut out: Vec<String> = vv_core::registry::FONTS.iter().map(|f| f.to_string()).collect();
    let mut rest: Vec<String> = LIBRARY.added.read().iter().map(|a| a.family.clone()).collect();
    rest.sort();
    let mut sys: Vec<String> =
        system().faces().filter_map(|f| f.families.first()).map(|f| f.0.clone()).filter(|n| !n.starts_with('.') && !n.contains("LastResort")).collect();
    sys.sort_by_key(|n| n.to_lowercase());
    for n in rest.into_iter().chain(sys) {
        if out.last() != Some(&n) && !out.contains(&n) {
            out.push(n);
        }
    }
    out
}

pub fn add(data: Vec<u8>) -> Option<String> {
    let mut db = fontdb::Database::new();
    let shared: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(data);
    db.load_font_source(fontdb::Source::Binary(shared.clone()));
    let mut family = None;
    for f in db.faces() {
        let Some((name, _)) = f.families.first().cloned() else { continue };
        let italic = f.style != fontdb::Style::Normal;
        let Some(face) = Face::new(Data::Shared(shared.clone()), f.index, italic) else { continue };
        let mut added = LIBRARY.added.write();
        added.retain(|a| !(a.family == name && a.italic == italic && a.weight == f.weight.0));
        added.push(Added { family: name.clone(), italic, weight: f.weight.0, face: Arc::new(face) });
        family.get_or_insert(name);
    }
    if family.is_some() {
        LIBRARY.generation.fetch_add(1, Ordering::Relaxed);
        LIBRARY.chosen.write().clear();
        LIBRARY.fallback.write().clear();
    }
    family
}

/// The best face for a family. Unknown families use Geist.
pub fn choose(family: &str, weight: f32, italic: bool) -> Choice {
    let key = (family.trim().to_lowercase(), weight.round() as u16, italic);
    if let Some(c) = LIBRARY.chosen.read().get(&key) {
        return c.clone();
    }
    let face = find(&key.0, weight, italic).unwrap_or_else(|| find("geist", weight, italic).expect("Geist is built in"));
    let c = Choice { weight: face.weight(weight), slant: italic && !face.italic, face };
    let mut all = LIBRARY.chosen.write();
    if all.len() > 2000 {
        all.clear();
    }
    all.insert(key, c.clone());
    c
}

fn find(family: &str, weight: f32, italic: bool) -> Option<Arc<Face>> {
    let own = built_in().iter().filter(|f| f.0.eq_ignore_ascii_case(family)).min_by_key(|f| f.1 != italic);
    if let Some(f) = own {
        return Some(f.2.clone());
    }
    let far = |w: u16, i: bool| (w as f32 - weight).abs() as u32 + if i != italic { 2000 } else { 0 };
    let added = LIBRARY.added.read();
    if let Some(a) = added.iter().filter(|a| a.family.to_lowercase() == family).min_by_key(|a| far(a.weight, a.italic)) {
        return Some(a.face.clone());
    }
    drop(added);
    system_face(family, weight, italic)
}

fn system_face(family: &str, weight: f32, italic: bool) -> Option<Arc<Face>> {
    let far = |f: &fontdb::FaceInfo| {
        (f.weight.0 as f32 - weight).abs() as u32
            + if (f.style != fontdb::Style::Normal) != italic { 2000 } else { 0 }
            + (f.stretch.to_number() as i32 - 5).unsigned_abs() * 500
    };
    let mut list: Vec<&fontdb::FaceInfo> = system().faces().filter(|f| f.families.iter().any(|n| n.0.to_lowercase() == family)).collect();
    list.sort_by_key(|f| far(f));
    list.into_iter().find_map(|f| load(f.id))
}

/// Families that look right for a script on each system, best first.
fn preferred(c: char, japanese: bool) -> &'static [&'static str] {
    match c.script() {
        Script::Arabic | Script::Syriac | Script::Thaana => {
            &["SF Arabic", "Geeza Pro", "Segoe UI", "Noto Sans Arabic", "Noto Naskh Arabic", "Vazirmatn", "DejaVu Sans"]
        }
        Script::Hebrew => &["SF Hebrew", "Arial Hebrew", "Segoe UI", "Noto Sans Hebrew", "DejaVu Sans"],
        Script::Hiragana | Script::Katakana => {
            &["Hiragino Sans", "Yu Gothic UI", "Yu Gothic", "Noto Sans CJK JP", "Noto Sans JP", "IPAPGothic", "WenQuanYi Zen Hei"]
        }
        Script::Han if japanese => &["Hiragino Sans", "Yu Gothic UI", "Yu Gothic", "Noto Sans CJK JP", "Noto Sans JP", "IPAPGothic", "WenQuanYi Zen Hei"],
        Script::Han | Script::Bopomofo => &[
            "PingFang SC",
            "Microsoft YaHei UI",
            "Microsoft YaHei",
            "Noto Sans CJK SC",
            "Noto Sans SC",
            "Source Han Sans SC",
            "WenQuanYi Zen Hei",
            "Droid Sans Fallback",
        ],
        Script::Hangul => &["Apple SD Gothic Neo", "Malgun Gothic", "Noto Sans CJK KR", "Noto Sans KR", "NanumGothic", "WenQuanYi Zen Hei"],
        Script::Devanagari | Script::Bengali | Script::Tamil | Script::Telugu | Script::Gujarati | Script::Gurmukhi | Script::Kannada | Script::Malayalam => {
            &["Kohinoor Devanagari", "Nirmala UI", "Noto Sans Devanagari", "Noto Sans Bengali", "Noto Sans Tamil", "Lohit Devanagari", "FreeSans"]
        }
        Script::Thai => &["Thonburi", "Leelawadee UI", "Noto Sans Thai", "Loma"],
        _ => &["SF Pro", "Segoe UI", "Segoe UI Symbol", "Apple Symbols", "Inter", "Noto Sans", "Noto Sans Symbols 2", "DejaVu Sans"],
    }
}

/// A face that has a character the chosen font lacks. None when no installed font has it.
pub fn fallback(c: char, japanese: bool, bold: bool) -> Option<Arc<Face>> {
    let weight = if bold { 700.0 } else { 400.0 };
    if let Some(f) = LIBRARY.fallback.read().get(&(c, japanese, bold)) {
        return f.clone();
    }
    let found = built_in().first().map(|f| f.2.clone()).filter(|f| f.has(c)).or_else(|| {
        let named = preferred(c, japanese).iter().find_map(|n| system_face(&n.to_lowercase(), weight, false).filter(|f| !f.color && f.has(c)));
        named.or_else(|| {
            let mut all: Vec<&fontdb::FaceInfo> = system().faces().collect();
            all.sort_by_key(|f| {
                let name = f.families.first().map_or("", |n| n.0.as_str());
                let last = name.contains("Unifont") || name.contains("LastResort") || name.contains("Last Resort");
                (last, f.style != fontdb::Style::Normal, f.monospaced, name.contains("Serif"), (f.weight.0 as i32 - weight as i32).abs())
            });
            all.into_iter().find_map(|f| load(f.id).filter(|f| !f.color && f.has(c)))
        })
    });
    LIBRARY.fallback.write().entry((c, japanese, bold)).or_insert(found).clone()
}

/// The system's emoji font, when it can be drawn.
pub fn emoji(c: char) -> Option<Arc<Face>> {
    static FACE: LazyLock<Vec<Arc<Face>>> = LazyLock::new(|| {
        let mut named: Vec<Arc<Face>> = ["Apple Color Emoji", "Segoe UI Emoji", "Noto Color Emoji", "Twemoji Mozilla", "Twitter Color Emoji", "EmojiOne"]
            .iter()
            .filter_map(|n| system_face(&n.to_lowercase(), 400.0, false))
            .collect();
        named.extend(system().faces().filter(|f| f.families.iter().any(|n| n.0.contains("Emoji"))).filter_map(|f| load(f.id)));
        named.retain(|f| f.color);
        named
    });
    FACE.iter().find(|f| f.has(c)).cloned()
}

/// Loads the built-in and system fonts ahead of time.
pub fn warm() {
    built_in();
    system();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_fonts_cover_the_registry() {
        for name in vv_core::registry::FONTS {
            assert!(built_in().iter().any(|f| f.0 == *name), "{name}");
            let c = choose(name, 700.0, false);
            assert!(c.face.has('A') && c.face.has('7'), "{name}");
            assert!(!c.face.outline(c.face.font().charmap().map('A').unwrap().to_u32(), c.weight).path.is_empty());
        }
        let f = families();
        assert_eq!(f[0], "Geist");
        assert!(f.len() >= vv_core::registry::FONTS.len());
    }

    #[test]
    fn matching() {
        assert_eq!(choose("geist", 640.0, false).weight, 640);
        assert!(choose("Geist", 400.0, true).face.italic);
        assert!(choose("Anton", 400.0, true).slant);
        assert_eq!(choose("No such family", 400.0, false).face.key, choose("Geist", 400.0, false).face.key);
    }

    #[test]
    fn a_font_can_be_added() {
        assert_eq!(add(vec![1, 2, 3]), None);
        let name = add(include_bytes!("../../assets/fonts/Oswald.ttf").to_vec()).unwrap();
        assert_eq!(name, "Oswald");
    }
}
