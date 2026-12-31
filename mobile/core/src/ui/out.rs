#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Color(pub u32);

uniffi::custom_newtype!(Color, u32);

pub const fn hex(rgb: u32) -> Color {
    Color(rgb << 8 | 0xff)
}

pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color {
    Color((r as u32) << 24 | (g as u32) << 16 | (b as u32) << 8 | (a * 255. + 0.5) as u32)
}

pub const fn white(a: f32) -> Color {
    rgba(255, 255, 255, a)
}

pub const fn black(a: f32) -> Color {
    rgba(0, 0, 0, a)
}

impl Color {
    pub const NONE: Self = Self(0);

    pub const fn a(self) -> f32 {
        (self.0 & 0xff) as f32 / 255.
    }

    pub const fn alpha(self, a: f32) -> Self {
        Self(self.0 & !0xff | (a * 255. + 0.5) as u32)
    }

    pub const fn parts(self) -> (u8, u8, u8) {
        ((self.0 >> 24) as u8, (self.0 >> 16) as u8, (self.0 >> 8) as u8)
    }

    pub fn mix(self, to: Self, t: f32) -> Self {
        let at = |shift: u32| {
            let (a, b) = ((self.0 >> shift & 0xff) as f32, (to.0 >> shift & 0xff) as f32);
            ((a + (b - a) * t).round() as u32) << shift
        };
        Self(at(24) | at(16) | at(8) | at(0))
    }

    pub fn css(self) -> String {
        let (r, g, b) = self.parts();
        format!("rgba({r},{g},{b},{:.4})", self.a())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct Stop {
    pub at: f32,
    pub color: Color,
}

#[derive(Clone, Debug, Default, PartialEq, uniffi::Enum)]
pub enum Fill {
    #[default]
    None,
    Solid {
        color: Color,
    },
    Linear {
        angle: f32,
        stops: Vec<Stop>,
    },
    Radial {
        x: f32,
        y: f32,
        rx: f32,
        ry: f32,
        stops: Vec<Stop>,
    },
    Glass {
        tint: Color,
        blur: f32,
        rim: bool,
        light: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct Shadow {
    pub x: f32,
    pub y: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: Color,
    pub inset: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct Edge {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
    pub color: Color,
    pub dashed: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, uniffi::Record)]
pub struct Corners {
    pub tl: f32,
    pub tr: f32,
    pub br: f32,
    pub bl: f32,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Fade {
    pub angle: f32,
    pub stops: Vec<Stop>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Look {
    pub fill: Fill,
    pub corners: Corners,
    pub edge: Option<Edge>,
    pub shadows: Vec<Shadow>,
    pub opacity: f32,
    pub clip: bool,
    pub blur: f32,
    pub fade: Option<Fade>,
    pub turn: f32,
    pub zoom_x: f32,
    pub zoom_y: f32,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            fill: Fill::None,
            corners: Corners::default(),
            edge: None,
            shadows: Vec::new(),
            opacity: 1.,
            clip: false,
            blur: 0.,
            fade: None,
            turn: 0.,
            zoom_x: 1.,
            zoom_y: 1.,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Face {
    #[default]
    Regular,
    Medium,
    SemiBold,
    Bold,
    Mono,
    MonoMedium,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Ink {
    pub face: Face,
    pub size: f32,
    pub track: f32,
    pub color: Color,
    pub italic: bool,
    pub under: bool,
    pub strike: bool,
    pub tabular: bool,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Chip {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub radius: f32,
    pub color: Color,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Run {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub text: String,
    pub ink: u16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum Paint {
    #[default]
    None,
    Current,
    Fixed {
        color: Color,
    },
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Stroke {
    pub points: Vec<f32>,
    pub fill: Paint,
    pub line: Paint,
    pub width: f32,
    pub round: bool,
    pub even_odd: bool,
    pub opacity: f32,
    pub dash: Vec<f32>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Shape {
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub strokes: Vec<Stroke>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Mood {
    #[default]
    Work,
    Need,
    Done,
    Fail,
    Idle,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum Fit {
    #[default]
    Cover,
    Contain,
    Fill,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum Keys {
    #[default]
    Text,
    Plain,
    Url,
    Email,
    Number,
    Search,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum Return {
    #[default]
    Line,
    Send,
    Done,
    Next,
    Search,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum Axis {
    #[default]
    Down,
    Across,
    Both,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum Move {
    #[default]
    None,
    Blink,
    Talk,
    Look,
    Bob,
    Turn,
    Pulse,
    Sway,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Bar {
    pub x: f32,
    pub h: f32,
}

#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum Kind {
    Box,
    Text {
        runs: Vec<Run>,
        chips: Vec<Chip>,
        inks: Vec<Ink>,
        copy: String,
    },
    Shape {
        shape: u32,
        color: Color,
        motion: Move,
    },
    Drawing {
        shape: Shape,
        color: Color,
    },
    Eyes {
        mood: Mood,
        color: Color,
        motion: Move,
    },
    Image {
        src: String,
        fit: Fit,
        ax: f32,
        ay: f32,
        blur: f32,
        motion: Move,
    },
    Tile {
        src: String,
        tw: f32,
        th: f32,
        drift: f32,
    },
    Toggle {
        on: bool,
        color: Color,
        off: Color,
    },
    Spinner {
        color: Color,
        width: f32,
    },
    Input {
        text: String,
        hint: String,
        ink: Ink,
        hint_color: Color,
        tint: Color,
        line: f32,
        multi: bool,
        secure: bool,
        center: bool,
        keys: Keys,
        ret: Return,
        focus: bool,
        dark: bool,
    },
    Scroll {
        cw: f32,
        ch: f32,
        axis: Axis,
        to: Option<f32>,
        end: bool,
        pages: bool,
        bars: bool,
        pull: bool,
        zoom: f32,
    },
    Web {
        url: String,
        html: Option<String>,
        proxy: Option<String>,
        pass: Option<String>,
        pad_top: f32,
        pad_bottom: f32,
        rev: u32,
        dark: bool,
        pin: Option<String>,
    },
    Camera {
        scan: bool,
        on: bool,
        light: bool,
    },
    Model {
        path: String,
        spin: bool,
        dark: bool,
    },
    Level {
        color: Color,
        rest: Color,
        bars: u32,
        width: f32,
    },
}

pub mod act {
    pub const TAP: u32 = 1;
    pub const HOLD: u32 = 2;
    pub const DRAG: u32 = 4;
    pub const SWIPE: u32 = 8;
    pub const PANEL: u32 = 16;
    pub const SCRIM: u32 = 32;
    pub const POP: u32 = 64;
    pub const QUIET: u32 = 128;
    pub const PINCH: u32 = 256;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum Role {
    #[default]
    None,
    Button,
    Link,
    Header,
    Switch,
    Image,
    Tab,
    Text,
    Field,
    Slider,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SwipeView {
    pub label: String,
    pub color: Color,
    pub shape: u32,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Item {
    pub id: u64,
    pub parent: u64,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub look: Option<Look>,
    pub kind: Kind,
    pub acts: u32,
    pub role: Role,
    pub label: String,
    pub value: String,
    pub on: bool,
    pub swipes: Vec<SwipeView>,
}
