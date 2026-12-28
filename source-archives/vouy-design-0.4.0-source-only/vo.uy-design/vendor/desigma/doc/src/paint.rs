use crate::Vec2;
use serde::{Deserialize, Serialize};

/// Straight (non-premultiplied) sRGB color, components 0..=1.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const BLACK: Self = Self { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
    pub const WHITE: Self = Self { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
    pub const TRANSPARENT: Self = Self { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };

    pub fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self::rgba(r, g, b, 255)
    }
    pub fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: a as f32 / 255.0 }
    }
    /// Parses `#RGB`, `#RRGGBB` or `#RRGGBBAA`.
    pub fn from_hex(s: &str) -> Option<Self> {
        let s = s.trim_start_matches('#');
        let h = |i: usize| u8::from_str_radix(s.get(i..i + 2)?, 16).ok();
        match s.len() {
            3 => {
                let v: Vec<u8> = s.chars().map(|c| c.to_digit(16).map(|d| d as u8 * 17)).collect::<Option<_>>()?;
                Some(Self::rgb(v[0], v[1], v[2]))
            }
            4 => {
                let v: Vec<u8> = s.chars().map(|c| c.to_digit(16).map(|d| d as u8 * 17)).collect::<Option<_>>()?;
                Some(Self::rgba(v[0], v[1], v[2], v[3]))
            }
            6 => Some(Self::rgb(h(0)?, h(2)?, h(4)?)),
            8 => Some(Self::rgba(h(0)?, h(2)?, h(4)?, h(6)?)),
            _ => None,
        }
    }
    pub fn to_hex(&self) -> String {
        let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("{:02X}{:02X}{:02X}", c(self.r), c(self.g), c(self.b))
    }
    pub fn with_alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlendMode {
    #[default]
    Normal,
    PassThrough,
    Darken,
    Multiply,
    ColorBurn,
    LinearBurn,
    Lighten,
    Screen,
    ColorDodge,
    LinearDodge,
    Overlay,
    SoftLight,
    HardLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GradientStop {
    pub pos: f32,
    pub color: Color,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageScaleMode {
    #[default]
    Fill,
    Fit,
    Crop,
    Tile,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum PaintKind {
    Solid(Color),
    /// Handles in node-normalized space (0..1 of the node's size), Figma convention:
    /// [start, end, width-direction].
    LinearGradient {
        handles: [Vec2; 3],
        stops: Vec<GradientStop>,
    },
    RadialGradient {
        handles: [Vec2; 3],
        stops: Vec<GradientStop>,
    },
    AngularGradient {
        handles: [Vec2; 3],
        stops: Vec<GradientStop>,
    },
    DiamondGradient {
        handles: [Vec2; 3],
        stops: Vec<GradientStop>,
    },
    /// `image_ref` keys into [`crate::Document::images`].
    Image {
        image_ref: String,
        scale_mode: ImageScaleMode,
        #[serde(default, skip_serializing_if = "crate::ImageProps::is_default")]
        props: crate::ImageProps,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Paint {
    pub kind: PaintKind,
    pub opacity: f32,
    pub visible: bool,
    pub blend: BlendMode,
}

impl Paint {
    pub fn solid(c: Color) -> Self {
        Self { kind: PaintKind::Solid(c), opacity: 1.0, visible: true, blend: BlendMode::Normal }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StrokeAlign {
    #[default]
    Inside,
    Center,
    Outside,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StrokeCap {
    #[default]
    None,
    Round,
    Square,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StrokeJoin {
    #[default]
    Miter,
    Bevel,
    Round,
}

/// What a line or an open path has at one of its ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StrokeEnd {
    #[default]
    None,
    /// Two lines that meet at the end.
    Arrow,
    /// A filled triangle with its tip at the end.
    Triangle,
    /// A filled circle around the end.
    Circle,
    /// A filled diamond around the end.
    Diamond,
}

impl StrokeEnd {
    pub const ALL: [StrokeEnd; 5] = [StrokeEnd::None, StrokeEnd::Arrow, StrokeEnd::Triangle, StrokeEnd::Circle, StrokeEnd::Diamond];
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub paints: Vec<Paint>,
    pub weight: f32,
    /// Per-side weights (top, right, bottom, left) for rectangles/frames.
    pub side_weights: Option<[f32; 4]>,
    pub align: StrokeAlign,
    pub cap: StrokeCap,
    pub join: StrokeJoin,
    pub miter_limit: f32,
    pub dashes: Vec<f32>,
    /// Marks at the ends of lines and open paths.
    #[serde(default)]
    pub start: StrokeEnd,
    #[serde(default)]
    pub end: StrokeEnd,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Effect {
    DropShadow {
        color: Color,
        offset: Vec2,
        radius: f32,
        spread: f32,
        visible: bool,
        show_behind: bool,
    },
    InnerShadow {
        color: Color,
        offset: Vec2,
        radius: f32,
        spread: f32,
        visible: bool,
    },
    LayerBlur {
        radius: f32,
        visible: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        progressive: Option<ProgressiveBlur>,
    },
    BackgroundBlur {
        radius: f32,
        visible: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        progressive: Option<ProgressiveBlur>,
    },
    /// Grain over the layer's shape.
    Noise(NoiseEffect),
    /// Displaces the layer's edges with a rough, paper-like texture.
    Texture(TextureEffect),
    /// Frosted, refractive glass over what is behind the layer.
    Glass(GlassEffect),
}

/// Makes a blur grow from one point of the layer to another.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProgressiveBlur {
    /// Where the blur has `start_radius`, as a share of the layer box like a gradient handle.
    pub start: Vec2,
    /// Where it has the radius of the effect. Before `start` and after `end` it stays the same.
    pub end: Vec2,
    pub start_radius: f32,
}

impl ProgressiveBlur {
    /// From sharp at the top to fully blurred at the bottom.
    pub const DOWN: Self = Self { start: Vec2::new(0.5, 0.0), end: Vec2::new(0.5, 1.0), start_radius: 0.0 };

    /// Like [`GlassEffect::clamped`].
    pub fn clamped(self) -> Self {
        let point = |p: Vec2| Vec2::new(tame(p.x, -100.0, 100.0), tame(p.y, -100.0, 100.0));
        Self { start: point(self.start), end: point(self.end), start_radius: tame(self.start_radius, 0.0, MAX_BLUR) }
    }
}

/// Largest blur radius and bevel depth that is drawn, in px.
pub const MAX_BLUR: f32 = 1000.0;

/// `v` inside `lo..=hi`, and 0 (or the limit nearest to it) for NaN.
fn tame(v: f32, lo: f32, hi: f32) -> f32 {
    if v.is_nan() {
        0.0f32.clamp(lo, hi)
    } else {
        v.clamp(lo, hi)
    }
}

impl Effect {
    /// The largest radius a visible layer blur or background blur has anywhere, 0 for other effects.
    pub fn blur_radius(&self) -> f32 {
        match self {
            Effect::LayerBlur { radius, visible: true, progressive } | Effect::BackgroundBlur { radius, visible: true, progressive } => {
                tame(*radius, 0.0, MAX_BLUR).max(progressive.map_or(0.0, |p| p.clamped().start_radius))
            }
            _ => 0.0,
        }
    }

    pub fn visible(&self) -> bool {
        match self {
            Effect::DropShadow { visible, .. }
            | Effect::InnerShadow { visible, .. }
            | Effect::LayerBlur { visible, .. }
            | Effect::BackgroundBlur { visible, .. } => *visible,
            Effect::Noise(e) => e.visible,
            Effect::Texture(e) => e.visible,
            Effect::Glass(e) => e.visible,
        }
    }
}

/// The most effects of one layer that are drawn. Hidden ones do not count.
pub const MAX_EFFECTS: usize = 32;

/// The effects of a layer that are drawn.
pub fn shown_effects(all: &[Effect]) -> impl DoubleEndedIterator<Item = &Effect> + Clone {
    let end = all.iter().enumerate().filter(|(_, e)| e.visible()).nth(MAX_EFFECTS).map_or(all.len(), |(i, _)| i);
    all[..end].iter().filter(|e| e.visible())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum NoiseMode {
    /// One color at `opacity`.
    Mono { color: Color },
    /// Two colors mixed per grain.
    Duo { color: Color, secondary: Color },
    /// Random hue per grain.
    Multi,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NoiseEffect {
    pub mode: NoiseMode,
    /// Grain size in px.
    pub size: f32,
    /// Share of covered pixels, 0..1.
    pub density: f32,
    pub opacity: f32,
    pub blend: BlendMode,
    /// Deterministic seed so renders are reproducible.
    pub seed: u32,
    pub visible: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextureEffect {
    /// Texture scale in px.
    pub size: f32,
    /// Edge displacement in px.
    pub radius: f32,
    /// Keep the textured result inside the original shape.
    pub clip_to_shape: bool,
    pub seed: u32,
    pub visible: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GlassEffect {
    /// Where the light comes from, in degrees on the page (0 = from the right, 90 = from below).
    pub light_angle: f32,
    /// Highlight strength, 0..1.
    pub light_intensity: f32,
    /// How strongly the backdrop bends at the edges, 0..1.
    pub refraction: f32,
    /// Bevel depth in px.
    pub depth: f32,
    /// Chromatic split at the edges, 0..1.
    pub dispersion: f32,
    /// Backdrop blur radius in px.
    pub frost: f32,
    /// How far the lit rim spreads into the surface, 0..1.
    #[serde(default)]
    pub splay: f32,
    /// Colour of the glass, as strong as its alpha. Its lightness is the side `adapt` goes to.
    #[serde(default = "no_tint")]
    pub tint: Color,
    /// How far the backdrop is lightened (or darkened) so that text on the glass stays readable, 0..1.
    #[serde(default)]
    pub adapt: f32,
    pub visible: bool,
}

fn no_tint() -> Color {
    Color::WHITE.with_alpha(0.0)
}

impl Default for GlassEffect {
    fn default() -> Self {
        Self {
            light_angle: 225.0,
            light_intensity: 0.7,
            refraction: 0.7,
            depth: 20.0,
            dispersion: 0.15,
            frost: 4.0,
            splay: 0.15,
            tint: no_tint(),
            adapt: 0.0,
            visible: true,
        }
    }
}

impl GlassEffect {
    /// The same effect with every value in its range and no NaN.
    pub fn clamped(&self) -> Self {
        let share = |v: f32| tame(v, 0.0, 1.0);
        Self {
            light_angle: if self.light_angle.is_finite() { self.light_angle.rem_euclid(360.0) } else { 0.0 },
            light_intensity: share(self.light_intensity),
            refraction: share(self.refraction),
            depth: tame(self.depth, 0.0, MAX_BLUR),
            dispersion: share(self.dispersion),
            frost: tame(self.frost, 0.0, MAX_BLUR),
            splay: share(self.splay),
            tint: Color { r: share(self.tint.r), g: share(self.tint.g), b: share(self.tint.b), a: share(self.tint.a) },
            adapt: share(self.adapt),
            visible: self.visible,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextAlignH {
    #[default]
    Left,
    Center,
    Right,
    Justified,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextAlignV {
    #[default]
    Top,
    Center,
    Bottom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextAutoResize {
    #[default]
    None,
    WidthAndHeight,
    Height,
    Truncate,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextCase {
    #[default]
    Original,
    Upper,
    Lower,
    Title,
    SmallCaps,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextDecoration {
    #[default]
    None,
    Underline,
    Strikethrough,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum LineHeight {
    /// The font's natural line height (ascent + descent + line gap).
    Auto,
    Pixels(f32),
    /// Percent of the font size: `Percent(120.0)` = 1.2 × font_size.
    Percent(f32),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextStyle {
    pub font_family: String,
    /// CSS weight 100..=900.
    pub font_weight: u16,
    pub italic: bool,
    pub font_size: f32,
    pub line_height: LineHeight,
    /// Letter spacing in px.
    pub letter_spacing: f32,
    pub paragraph_spacing: f32,
    pub align_h: TextAlignH,
    pub align_v: TextAlignV,
    pub case: TextCase,
    pub decoration: TextDecoration,
    /// Text colour lives here; `Node::fills` is unused for text nodes.
    pub fills: Vec<Paint>,
    /// OpenType feature settings, e.g. `("tnum", 1)`, `("liga", 0)`, `("ss01", 1)`.
    ///
    /// They reach the shaper (cosmic-text / harfrust) per style run. Limitation: cosmic-text shapes
    /// a word as one run with the features of its first character, so a feature set on part of a
    /// word applies to all of it (or to none of it when the word starts without it); on whole
    /// words it is exact.
    #[serde(default)]
    pub features: Vec<(String, u32)>,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            font_family: "Inter".into(),
            font_weight: 400,
            italic: false,
            font_size: 12.0,
            line_height: LineHeight::Auto,
            letter_spacing: 0.0,
            paragraph_spacing: 0.0,
            align_h: TextAlignH::Left,
            align_v: TextAlignV::Top,
            case: TextCase::Original,
            decoration: TextDecoration::None,
            fills: vec![Paint::solid(Color::BLACK)],
            features: Vec::new(),
        }
    }
}

/// A run of characters (byte range into the text) with style overrides.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextRun {
    pub start: usize,
    pub end: usize,
    pub style: TextStyle,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum LayoutGrid {
    Grid { size: f32, color: Color },
    Columns { count: u32, gutter: f32, offset: f32, color: Color },
    Rows { count: u32, gutter: f32, offset: f32, color: Color },
}
