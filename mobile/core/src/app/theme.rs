use serde::{Deserialize, Serialize};

use super::part::Part;
use crate::ui::{Color, black, hex, white};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub dark: bool,
    pub bg: Color,
    pub text: Color,
    pub soft: Color,
    pub muted: Color,
    pub faint: Color,
    pub fill: Color,
    pub fill2: Color,
    pub bub: Color,
    pub code: Color,
    pub line: Color,
    pub acc: Color,
    pub on: Color,
    pub info: Color,
    pub good: Color,
    pub bad: Color,
    pub wait: Color,
    pub good_bg: Color,
    pub bad_bg: Color,
    pub tint: Color,
    pub thick: Color,
    pub active: Color,
    pub side: Color,
    pub wave: &'static str,
    pub solid: bool,
    pub mono: bool,
}

pub const DARK: Theme = Theme {
    dark: true,
    bg: hex(0x000000),
    text: hex(0xffffff),
    soft: hex(0xd9d9dc),
    muted: hex(0xa3a3a8),
    faint: hex(0x8c8c92),
    fill: hex(0x1c1c1d),
    fill2: white(0.13),
    bub: hex(0x2b2b2e),
    code: hex(0x141415),
    line: white(0.09),
    acc: hex(0xffffff),
    on: hex(0x0a0a0a),
    info: hex(0x7aa2ff),
    good: hex(0x7fe0a0),
    bad: hex(0xff8d86),
    wait: hex(0xffc766),
    good_bg: crate::ui::rgba(98, 210, 111, 0.13),
    bad_bg: crate::ui::rgba(255, 107, 99, 0.13),
    tint: white(0.122),
    thick: crate::ui::rgba(38, 38, 40, 0.78),
    active: hex(0x1c1c1c),
    side: hex(0x1a1a1a),
    wave: "blue",
    solid: false,
    mono: false,
};

pub const LIGHT: Theme = Theme {
    dark: false,
    bg: hex(0xffffff),
    text: hex(0x0d0d0d),
    soft: hex(0x2c2c2e),
    muted: hex(0x66666a),
    faint: hex(0x6e6e73),
    fill: hex(0xf4f4f6),
    fill2: hex(0xe1e1e5),
    bub: hex(0xececef),
    code: hex(0xf6f6f6),
    line: hex(0xebebee),
    acc: hex(0x0d0d0d),
    on: hex(0xffffff),
    info: hex(0x2443c4),
    good: hex(0x1a7f37),
    bad: hex(0xc93026),
    wait: hex(0x9a5b00),
    good_bg: crate::ui::rgba(26, 127, 55, 0.10),
    bad_bg: crate::ui::rgba(201, 48, 38, 0.09),
    tint: crate::ui::rgba(244, 244, 246, 0.78),
    thick: crate::ui::rgba(248, 248, 250, 0.84),
    active: hex(0xececee),
    side: hex(0xf7f7f7),
    wave: "blue",
    solid: false,
    mono: false,
};

impl Theme {
    pub fn veil(&self, a: f32) -> Color {
        if self.dark { black(a) } else { white(a) }
    }

    pub fn as_dark(self) -> Theme {
        if self.dark {
            return self;
        }
        let mut d = DARK;
        if self.info != LIGHT.info {
            d.info = self.info;
        }
        if self.bub != LIGHT.bub {
            d.bub = self.bub;
        }
        (d.wave, d.solid, d.mono) = (self.wave, self.solid, self.mono);
        d
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    System,
    #[default]
    Dark,
    Light,
}

impl Mode {
    pub fn dark(self) -> Option<bool> {
        match self {
            Self::System => None,
            Self::Dark => Some(true),
            Self::Light => Some(false),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CrewStyle {
    #[default]
    Characters,
    Simple,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wall {
    pub name: String,
    pub photo: Option<String>,
    pub dim: f32,
    pub blur: f32,
    pub grain: f32,
    pub take: bool,
    pub tint: Option<u32>,
}

impl Default for Wall {
    fn default() -> Self {
        Self { name: "plain".into(), photo: None, dim: 0., blur: 0., grain: 0., take: false, tint: None }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    pub mode: Mode,
    pub accent: Option<u32>,
    pub wall: Wall,
    pub chat_wall: Option<Wall>,
    pub crew: CrewStyle,
    pub scale: f32,
    pub haptics: bool,
    pub waves: bool,
    pub bubble: Option<u32>,
    pub dots: String,
    pub letters: bool,
    pub less_motion: bool,
    pub solid: bool,
    pub mono: bool,
    pub crew_move: bool,
    pub crew_dots: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            mode: Mode::System,
            accent: None,
            wall: Wall::default(),
            chat_wall: None,
            crew: CrewStyle::Characters,
            scale: 1.,
            haptics: true,
            waves: true,
            bubble: None,
            dots: "blue".into(),
            letters: false,
            less_motion: false,
            solid: false,
            mono: false,
            crew_move: true,
            crew_dots: true,
        }
    }
}

impl Part for Style {
    const NAME: &'static str = "style";
}

pub fn theme(style: &Style, system_dark: bool) -> Theme {
    let dark = match style.mode {
        Mode::System => system_dark,
        Mode::Dark => true,
        Mode::Light => false,
    };
    let mut t = if dark { DARK } else { LIGHT };
    if let Some(c) = style.accent {
        t.info = Color(c);
    }
    if style.wall.take
        && let Some(c) = wall_colour(&style.wall)
    {
        t.info = c;
    }
    if let Some(c) = style.bubble {
        t.bub = Color(c);
    }
    t.wave = match style.dots.as_str() {
        "critic" => "critic",
        "scout" => "scout",
        "tester" => "tester",
        _ => "blue",
    };
    t.solid = style.solid;
    t.mono = style.mono;
    t
}

pub fn dark_wall(wall: &Wall) -> bool {
    wall.photo.is_some() || matches!(wall.name.as_str(), "peaks" | "arches")
}

pub fn wall_colour(wall: &Wall) -> Option<Color> {
    match (&wall.photo, wall.name.as_str()) {
        (Some(p), _) if p == "asset:demo-photo" => Some(hex(0xf2b48c)),
        (Some(_), _) => wall.tint.map(Color),
        (None, "vouy") => Some(hex(0x7a8cff)),
        (None, "peaks" | "arches") => Some(hex(0xc8ccd6)),
        _ => None,
    }
}
