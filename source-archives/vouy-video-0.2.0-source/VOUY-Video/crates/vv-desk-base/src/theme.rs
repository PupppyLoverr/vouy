//! Colours, sizes, type and motion. The values are those of `docs/design/tokens.css`; a test here reads that file and
//! holds them to it. Every colour on screen comes from [`Theme`] and every size from [`Sizes`]; the only other source
//! is the user's own pictures. The names of version 0.1.0 stay as aliases until the part that uses them is rebuilt
//! (`docs/design.md`, 2.10).

use std::time::Duration;

use gpui::{App, BoxShadow, FontWeight, Global, Hsla, Pixels, Rgba, SharedString, Styled, point, px};
use serde::{Deserialize, Serialize};
use vv_core::model::{Content, TrackKind, TrackRole};

/// The one family of the window, in the weights 400, 500 and 600.
pub const SANS: &str = "Geist";
/// For numbers and timecodes only, 400 and 500.
pub const MONO: &str = "Geist Mono";

/// Clips, frames, small pictures.
pub const R_CLIP: Pixels = px(3.);
/// Selection outline, chip, label on a picture.
pub const R_SEL: Pixels = px(4.);
/// Buttons, a value being typed, a row under the pointer.
pub const R_BTN: Pixels = px(6.);
/// Fields, the control switch, a place to drop.
pub const R_FIELD: Pixels = px(8.);
/// Menu, open list, sheet.
pub const R_POP: Pixels = px(10.);
/// Divider, edge.
pub const BW: Pixels = px(1.);
/// Focus outline as the design names it. On screen use [`bw_focus`].
pub const BW_FOCUS: Pixels = px(1.5);
/// Selection, playhead, AI line, edge of a kind.
pub const BW_SEL: Pixels = px(2.);
/// The spacing steps. No other distance is used between things.
pub const STEPS: [Pixels; 11] = [px(2.), px(4.), px(6.), px(8.), px(12.), px(16.), px(20.), px(24.), px(32.), px(40.), px(56.)];
/// The stroke of an icon.
pub const ICON_STROKE: f32 = 1.6;
/// A control that cannot be used is drawn whole at this opacity.
pub const O_OFF: f32 = 0.4;
/// A side, a list, a menu or a tool opens: a fade only.
pub const T_FAST: Duration = Duration::from_millis(120);
/// The whole-film view, Settings and the start page come and go: a fade only.
pub const T_PAGE: Duration = Duration::from_millis(180);
/// The curve of both fades, as the four numbers of a cubic bezier.
pub const EASE: [f32; 4] = [0.2, 0., 0., 1.];
/// The small set of sizes is used when the window is narrower than the first or lower than the second.
pub const SMALL_UNDER: (f32, f32) = (1400., 900.);

/// Names of 0.1.0. `TEXT_XS` and `TEXT` are `label`, `TEXT_MD` is `body`, `TEXT_LG` is `title`, `TEXT_XL` is `display`.
pub const TEXT_XS: Pixels = Type::LABEL.size;
pub const TEXT: Pixels = Type::LABEL.size;
pub const TEXT_MD: Pixels = Type::BODY.size;
pub const TEXT_LG: Pixels = Type::TITLE.size;
pub const TEXT_XL: Pixels = Sizes::NORMAL.display.size;
/// Name of 0.1.0 for `h_row` of the normal set.
pub const ROW: Pixels = Sizes::NORMAL.h_row;
/// Names of 0.1.0 for `R_BTN`, `R_FIELD` and `R_POP`.
pub const RADIUS_SM: Pixels = R_BTN;
pub const RADIUS: Pixels = R_FIELD;
pub const RADIUS_LG: Pixels = R_POP;
/// The space between two panels of 0.1.0.
pub const GAP: Pixels = px(6.);

/// How the app picks between its dark and its light colours.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    #[default]
    Dark,
    Light,
    System,
}

/// The setting "Size": which of the two sets of sizes is used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SizeChoice {
    /// Always the small set.
    Compact,
    #[default]
    ByWindow,
    /// Always the normal set.
    Roomy,
}

/// The setting "Clips": how a clip shows its kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClipLook {
    /// Quiet tint: the tint of the kind and its edge.
    #[default]
    Tint,
    /// Thin edge only: `blk` and the edge of the kind.
    Edge,
    /// Full colour, with text in `on_full`.
    Full,
}

/// The colours of one kind of clip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kind {
    /// The 2 px edge at the left of a clip.
    pub edge: Hsla,
    /// The quiet tint.
    pub bg: Hsla,
    /// The full colour, for the setting "Full colour".
    pub full: Hsla,
}

/// The seven kinds of clips. No kind is yellow or orange: those belong to the AI.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kinds {
    pub picture: Kind,
    pub title: Kind,
    pub caption: Kind,
    pub look: Kind,
    pub voice: Kind,
    pub music: Kind,
    pub sound: Kind,
}

impl Kinds {
    /// The kind of a group of tracks. `Project::clip_role` gives the group of a clip.
    pub fn of(&self, role: TrackRole) -> Kind {
        match role {
            TrackRole::Picture => self.picture,
            TrackRole::Title => self.title,
            TrackRole::Caption => self.caption,
            TrackRole::Look => self.look,
            TrackRole::Voice => self.voice,
            TrackRole::Music => self.music,
            TrackRole::Sound => self.sound,
        }
    }

    /// Every kind with its name in `tokens.css`, in the order of the design.
    pub fn all(&self) -> [(&'static str, Kind); 7] {
        [
            ("picture", self.picture),
            ("title", self.title),
            ("caption", self.caption),
            ("look", self.look),
            ("voice", self.voice),
            ("music", self.music),
            ("sound", self.sound),
        ]
    }
}

/// What a clip is painted with, by its kind and the setting "Clips".
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClipPaint {
    pub fill: Hsla,
    /// The 2 px edge at the left. A clip in full colour and a clip without a kind have none.
    pub edge: Option<Hsla>,
    pub text: Hsla,
    pub dim: Hsla,
    pub faint: Hsla,
    /// The wave of a sound clip.
    pub wave: Hsla,
}

/// The colours of a clip as 0.1.0 named them.
#[derive(Clone, Copy, Debug)]
pub struct ClipColor {
    /// The body of the clip: the tint of its kind.
    pub fill: Hsla,
    /// The strip behind the name: the full colour of its kind.
    pub head: Hsla,
    /// The name, and anything drawn on the body: `on_full`.
    pub text: Hsla,
    /// Waveform, keyframe dots and fades: the edge of its kind.
    pub mark: Hsla,
}

/// A shadow. Only things that lie over the picture or the timeline have one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub y: Pixels,
    pub blur: Pixels,
    pub color: Hsla,
}

impl Shadow {
    /// For `.shadow(..)` of an element.
    pub fn boxes(&self) -> Vec<BoxShadow> {
        vec![BoxShadow { color: self.color, offset: point(px(0.), self.y), blur_radius: self.blur, spread_radius: px(0.), inset: false }]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub dark: bool,
    /// Behind the picture, the top bar, both sides.
    pub stage: Hsla,
    /// Film strip, timeline, a tool in the place of the timeline, bottom line.
    pub bg: Hsla,
    /// A track.
    pub lane: Hsla,
    /// A clip without a kind, a clip when the setting is "Thin edge only".
    pub blk: Hsla,
    /// Field, quiet button, the row or segment that is chosen.
    pub raise: Hsla,
    /// Under the pointer, pressed.
    pub hover: Hsla,
    /// Open list, menu, sheet.
    pub pop: Hsla,
    /// A place to drop footage.
    pub drop: Hsla,
    /// Thin divider.
    pub line: Hsla,
    /// Stronger divider, edge of a field or a segmented control, outline of a planned clip, tick.
    pub line2: Hsla,
    pub text: Hsla,
    /// Second text: labels of rows, hints, names of things not chosen.
    pub dim: Hsla,
    /// Weakest text: units, counts, keys, placeholders. Never on `hover` or `line2`: there it is drawn `dim`.
    pub faint: Hsla,
    /// The wave of a voice, a music and a sound clip. The first is also the bar of a level display.
    pub wave: [Hsla; 3],
    /// Playhead, selection, focus.
    pub hand: Hsla,
    /// The main action, the person's half of the control switch.
    pub solid: Hsla,
    /// Text on `solid`.
    pub on_solid: Hsla,
    /// Key on `solid`.
    pub on_solid2: Hsla,
    /// 1 px around `hand` where it lies on footage.
    pub edge: Hsla,
    /// Focus outline. The same as `hand`.
    pub focus: Hsla,
    /// Fill, line and mark of an AI. Yellow means an AI and nothing else (2.4).
    pub ai_bg: Hsla,
    /// Text on `ai_bg`.
    pub on_ai: Hsla,
    /// Key on `ai_bg`.
    pub on_ai2: Hsla,
    /// Text of an AI on window surfaces.
    pub ai: Hsla,
    /// 1 px dark edge of an AI line or mark. Dark: where it lies on footage. Light: everywhere.
    pub ai_edge: Hsla,
    /// Line of an AI that is paused.
    pub ai_weak: Hsla,
    pub kind: Kinds,
    /// Text on a full kind colour.
    pub on_full: Hsla,
    /// Small label that lies on a frame.
    pub scrim: Hsla,
    /// Text on `scrim`.
    pub on_scrim: Hsla,
    /// Behind a frame, letterbox.
    pub black: Hsla,
    /// Red: sound over the target, danger. A mark, never text and never a fill behind text (2.4).
    pub peak: Hsla,
    /// Menu, open list, sheet.
    pub shadow_pop: Shadow,
    /// Tip, the small picture, a thing being dragged.
    pub shadow_float: Shadow,

    // Names of 0.1.0. Each is the token its comment names and goes when the last part that uses it is rebuilt.
    /// `stage`.
    pub window: Hsla,
    /// `stage`.
    pub well: Hsla,
    /// `bg`.
    pub panel: Hsla,
    /// `raise`.
    pub raised: Hsla,
    /// `raise`.
    pub selected: Hsla,
    /// `pop`.
    pub menu: Hsla,
    /// `hover`.
    pub pressed: Hsla,
    /// `dim`.
    pub soft: Hsla,
    /// `faint`.
    pub muted: Hsla,
    /// `hand`.
    pub accent: Hsla,
    /// `on_solid`.
    pub on_accent: Hsla,
    /// `solid`.
    pub primary: Hsla,
    /// `on_solid`.
    pub on_primary: Hsla,
    /// `hand` as a wash, because 0.1.0 fills with it behind text. The new selection is an outline in `hand`.
    pub selection: Hsla,
    /// `hand`.
    pub playhead: Hsla,
    /// `dim`. Green is gone: a state is said in words.
    pub good: Hsla,
    /// `text`. Amber is gone: a state is said in words.
    pub warn: Hsla,
    /// `peak`.
    pub danger: Hsla,
    /// `on_solid`.
    pub on_danger: Hsla,
    /// The colour of `shadow_pop`.
    pub shadow: Hsla,
}

impl Global for Theme {}

fn ch(c: u32, s: u32) -> f32 {
    ((c >> s) & 0xff) as f32
}

/// `a` moved toward `b` by `t`.
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let m = |s| ((ch(a, s) * (1. - t) + ch(b, s) * t).round() as u32).min(255) << s;
    m(16) | m(8) | m(0)
}

/// A solid colour from 0xRRGGBB.
pub fn hex(c: u32) -> Hsla {
    Rgba { r: ch(c, 16) / 255., g: ch(c, 8) / 255., b: ch(c, 0) / 255., a: 1. }.into()
}

pub fn alpha(c: u32, a: f32) -> Hsla {
    let mut h = hex(c);
    h.a = a;
    h
}

/// The 0xRRGGBB of a colour, without its opacity.
pub fn rgb(c: Hsla) -> u32 {
    let c = Rgba::from(c);
    let f = |v: f32| (v * 255.).round().clamp(0., 255.) as u32;
    f(c.r) << 16 | f(c.g) << 8 | f(c.b)
}

/// What is seen where `top` lies on the solid colour `base`.
pub fn over(base: Hsla, top: Hsla) -> Hsla {
    hex(mix(rgb(base), rgb(top), top.a))
}

fn luminance(c: u32) -> f32 {
    let f = |s| {
        let v = ch(c, s) / 255.;
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(16) + 0.7152 * f(8) + 0.0722 * f(0)
}

/// The contrast ratio of two colours, from 1 to 21. Text needs 4.5, a mark that is not text 3.
pub fn contrast(a: u32, b: u32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The width of the focus outline at this scale of the window: 1.5, brought to whole device pixels.
pub fn bw_focus(scale: f32) -> Pixels {
    px((f32::from(BW_FOCUS) * scale).ceil() / scale)
}

/// The curve of the two fades, for `Animation::with_easing`.
pub fn ease(x: f32) -> f32 {
    let [x1, y1, x2, y2] = EASE;
    let at = |t: f32, a: f32, b: f32| 3. * (1. - t) * (1. - t) * t * a + 3. * (1. - t) * t * t * b + t * t * t;
    let x = x.clamp(0., 1.);
    let (mut low, mut high) = (0f32, 1f32);
    for _ in 0..24 {
        let mid = (low + high) / 2.;
        if at(mid, x1, x2) < x { low = mid } else { high = mid }
    }
    at((low + high) / 2., y1, y2)
}

/// How long a fade takes. With the setting "Less motion" on, every fade is 0 ms.
pub fn fade(length: Duration, less_motion: bool) -> Duration {
    if less_motion { Duration::ZERO } else { length }
}

impl Theme {
    pub fn dark() -> Self {
        Self::build(true)
    }

    pub fn light() -> Self {
        Self::build(false)
    }

    fn build(dark: bool) -> Self {
        let p = |d: u32, l: u32| hex(if dark { d } else { l });
        // Edge, tint and full colour, dark and then light, as in the table of 2.2.
        let kind = |v: [u32; 6]| {
            let v = if dark { &v[..3] } else { &v[3..] };
            Kind { edge: hex(v[0]), bg: hex(v[1]), full: hex(v[2]) }
        };
        let stage = p(0x0c0c0c, 0xe8e8e8);
        let bg = p(0x151515, 0xf3f3f3);
        let raise = p(0x262626, 0xd6d6d6);
        let hover = p(0x333333, 0xc9c9c9);
        let pop = p(0x1f1f1f, 0xfbfbfb);
        let text = p(0xefefef, 0x171717);
        let dim = p(0xb0b0b0, 0x4c4c4c);
        let faint = p(0x929292, 0x595959);
        let hand = p(0xffffff, 0x111111);
        let solid = p(0xf2f2f2, 0x1a1a1a);
        let on_solid = p(0x111111, 0xffffff);
        let peak = p(0xf0705e, 0xc8402c);
        let shadow_pop = Shadow { y: px(8.), blur: px(26.), color: alpha(0x000000, if dark { 0.55 } else { 0.22 }) };
        Self {
            dark,
            stage,
            bg,
            lane: p(0x1a1a1a, 0xebebeb),
            blk: p(0x232323, 0xdfdfdf),
            raise,
            hover,
            pop,
            drop: p(0x161616, 0xefefef),
            line: p(0x2a2a2a, 0xcfcfcf),
            line2: p(0x3a3a3a, 0xb8b8b8),
            text,
            dim,
            faint,
            wave: [p(0xc9c9c9, 0x4a4a4a), p(0x8f8f8f, 0x6b6b6b), p(0x747474, 0x777777)],
            hand,
            solid,
            on_solid,
            on_solid2: p(0x4d4d4d, 0xc4c4c4),
            edge: if dark { alpha(0x000000, 0.62) } else { alpha(0xffffff, 0.9) },
            focus: hand,
            ai_bg: hex(0xffd426),
            on_ai: hex(0x191300),
            on_ai2: hex(0x5a4a00),
            ai: p(0xffd426, 0x6b4e00),
            ai_edge: p(0x141000, 0x5c4300),
            ai_weak: p(0x8c7620, 0xb79a2e),
            kind: Kinds {
                picture: kind([0x6fa6c7, 0x1b272e, 0x135f83, 0x1c719a, 0xccdce6, 0x8ec6e7]),
                title: kind([0xa594c7, 0x27232f, 0x604b83, 0x725b9a, 0xdbd6e6, 0xc5b3e8]),
                caption: kind([0xc38ba5, 0x2e2127, 0x7d415f, 0x934f71, 0xe5d4db, 0xe4aac4]),
                look: kind([0x8c9dce, 0x212530, 0x45558a, 0x5365a3, 0xd3d9e8, 0xabbcef]),
                voice: kind([0x78ad8a, 0x1d2821, 0x266741, 0x307a4f, 0xceded3, 0x97cda9]),
                music: kind([0x62adad, 0x182928, 0x006768, 0x007a7b, 0xc9dedd, 0x82cdcd]),
                sound: kind([0x94a773, 0x23271b, 0x4d6023, 0x5c732d, 0xd6dccc, 0xb3c792]),
            },
            on_full: p(0xffffff, 0x171717),
            scrim: alpha(0x000000, 0.8),
            on_scrim: hex(0xf2f2f2),
            black: hex(0x000000),
            peak,
            shadow_pop,
            shadow_float: Shadow { y: px(1.), blur: px(5.), color: alpha(0x000000, if dark { 0.5 } else { 0.28 }) },

            window: stage,
            well: stage,
            panel: bg,
            raised: raise,
            selected: raise,
            menu: pop,
            pressed: hover,
            soft: dim,
            muted: faint,
            accent: hand,
            on_accent: on_solid,
            primary: solid,
            on_primary: on_solid,
            // On `stage` this wash is `hover`.
            selection: alpha(rgb(hand), if dark { 0.16 } else { 0.145 }),
            playhead: hand,
            good: dim,
            warn: text,
            danger: peak,
            on_danger: on_solid,
            shadow: shadow_pop.color,
        }
    }

    pub fn get(cx: &App) -> &Self {
        cx.global::<Theme>()
    }

    /// Puts the colours for `appearance` in place and redraws.
    pub fn apply(appearance: Appearance, cx: &mut App) {
        use gpui::WindowAppearance as W;
        let dark = match appearance {
            Appearance::Dark => true,
            Appearance::Light => false,
            Appearance::System => !matches!(cx.window_appearance(), W::Light | W::VibrantLight),
        };
        cx.set_global(if dark { Self::dark() } else { Self::light() });
        cx.refresh_windows();
    }

    /// Every colour with its name in `tokens.css`.
    pub fn colours(&self) -> Vec<(String, Hsla)> {
        let mut all: Vec<(String, Hsla)> = [
            ("stage", self.stage),
            ("bg", self.bg),
            ("lane", self.lane),
            ("blk", self.blk),
            ("raise", self.raise),
            ("hover", self.hover),
            ("pop", self.pop),
            ("drop", self.drop),
            ("line", self.line),
            ("line2", self.line2),
            ("text", self.text),
            ("dim", self.dim),
            ("faint", self.faint),
            ("w1", self.wave[0]),
            ("w2", self.wave[1]),
            ("w3", self.wave[2]),
            ("hand", self.hand),
            ("solid", self.solid),
            ("onsolid", self.on_solid),
            ("onsolid2", self.on_solid2),
            ("edge", self.edge),
            ("focus", self.focus),
            ("aibg", self.ai_bg),
            ("onai", self.on_ai),
            ("onai2", self.on_ai2),
            ("ai", self.ai),
            ("aiedge", self.ai_edge),
            ("aiweak", self.ai_weak),
            ("onfull", self.on_full),
            ("scrim", self.scrim),
            ("onscrim", self.on_scrim),
            ("black", self.black),
            ("peak", self.peak),
        ]
        .into_iter()
        .map(|(n, c)| (n.to_owned(), c))
        .collect();
        for (name, k) in self.kind.all() {
            all.extend([(format!("k-{name}"), k.edge), (format!("k-{name}-bg"), k.bg), (format!("k-{name}-full"), k.full)]);
        }
        all
    }

    /// The wave of a sound clip in this group. Voice is the strongest, sound the weakest.
    pub fn wave_of(&self, role: TrackRole) -> Hsla {
        match role {
            TrackRole::Music => self.wave[1],
            TrackRole::Sound => self.wave[2],
            _ => self.wave[0],
        }
    }

    /// What a clip of this group is painted with. `None` is a clip without a kind.
    pub fn clip_paint(&self, role: Option<TrackRole>, look: ClipLook) -> ClipPaint {
        let wave = role.map_or(self.wave[0], |r| self.wave_of(r));
        let quiet = |fill, edge| ClipPaint { fill, edge, text: self.text, dim: self.dim, faint: self.faint, wave };
        match (role.map(|r| self.kind.of(r)), look) {
            (None, _) => quiet(self.blk, None),
            (Some(k), ClipLook::Tint) => quiet(k.bg, Some(k.edge)),
            (Some(k), ClipLook::Edge) => quiet(self.blk, Some(k.edge)),
            (Some(k), ClipLook::Full) => ClipPaint { fill: k.full, edge: None, text: self.on_full, dim: self.on_full, faint: self.on_full, wave: self.on_full },
        }
    }

    /// Name of 0.1.0: the colours of a clip. A clip is coloured by its kind; its label has no colour.
    /// A sound clip is of the kind `sound` here, because this call does not know its track.
    pub fn clip(&self, content: &Content, track: TrackKind, _label: u8) -> ClipColor {
        let k = match content {
            _ if track == TrackKind::Audio => self.kind.sound,
            Content::Caption { .. } => self.kind.caption,
            Content::Adjustment => self.kind.look,
            Content::Generator { .. } => self.kind.title,
            Content::Media { .. } | Content::Sequence { .. } | Content::Multicam { .. } => self.kind.picture,
            Content::Camera | Content::Null => return ClipColor { fill: self.blk, head: self.raise, text: self.text, mark: self.dim },
        };
        self.old_clip(k)
    }

    /// Name of 0.1.0: clip colours made from one hue. Its one use is the sound of the mixer, so it gives the kind `sound`.
    pub fn clip_color(&self, _base: u32) -> ClipColor {
        self.old_clip(self.kind.sound)
    }

    fn old_clip(&self, k: Kind) -> ClipColor {
        ClipColor { fill: k.bg, head: k.full, text: self.on_full, mark: k.edge }
    }

    /// Name of 0.1.0: the colour of a label, from 1. Zero is no label. A label has no colour of its own any more:
    /// it borrows the edge of a kind, so that the old places which tell things apart by label still do.
    pub fn label(&self, label: u8) -> Hsla {
        if label == 0 { self.faint } else { self.kind.of(LABELS[(label as usize - 1) % LABELS.len()].1).edge }
    }
}

/// Name of 0.1.0: the names of clip, marker and bin labels, from label 1, each with the kind whose edge stands for it.
pub const LABELS: [(&str, TrackRole); 8] = [
    ("Blue", TrackRole::Picture),
    ("Teal", TrackRole::Music),
    ("Green", TrackRole::Voice),
    ("Yellow", TrackRole::Sound),
    ("Orange", TrackRole::Look),
    ("Red", TrackRole::Caption),
    ("Pink", TrackRole::Caption),
    ("Purple", TrackRole::Title),
];

/// One size of text: `Sizes::get(cx).body.on(div())`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Type {
    pub size: Pixels,
    /// The height of a line.
    pub line: Pixels,
    pub weight: FontWeight,
    /// Geist Mono: a timecode, a length, a count, a level, the value of a number field with its unit.
    pub mono: bool,
}

impl Type {
    /// Clip names, track names, keys, units, hints. Nothing in the window is smaller.
    pub const LABEL: Type = Type::new(12., 16., FontWeight::NORMAL, false);
    /// The default: rows, lists, menus, and buttons with `.medium()`.
    pub const BODY: Type = Type::new(13., 18., FontWeight::NORMAL, false);
    /// The field "Do or find anything", search fields.
    pub const FIELD: Type = Type::new(14., 20., FontWeight::NORMAL, false);
    /// Title of a side, of a tool, of a sheet.
    pub const TITLE: Type = Type::new(15., 22., FontWeight::SEMIBOLD, false);

    const fn new(size: f32, line: f32, weight: FontWeight, mono: bool) -> Self {
        Self { size: px(size), line: px(line), weight, mono }
    }

    /// The same size at weight 500: a button, a chosen row.
    pub const fn medium(mut self) -> Self {
        self.weight = FontWeight::MEDIUM;
        self
    }

    /// The same size in Geist Mono, for a number.
    pub const fn number(mut self) -> Self {
        self.mono = true;
        self
    }

    pub fn family(&self) -> &'static str {
        if self.mono { MONO } else { SANS }
    }

    /// Sets family, size, line height and weight on an element.
    pub fn on<E: Styled>(&self, e: E) -> E {
        e.font_family(self.family()).text_size(self.size).line_height(self.line).font_weight(self.weight)
    }
}

macro_rules! sizes {
    ($($(#[$doc:meta])* $name:ident: $normal:literal, $small:literal;)*) => {
        /// One of the two sets of sizes (2.6). Field names are the names of `tokens.css` with underscores.
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct Sizes {
            /// Whether this is the small set.
            pub small: bool,
            $($(#[$doc])* pub $name: Pixels,)*
            /// Clip names, track names, keys, units, hints.
            pub label: Type,
            /// The default: rows, lists, menus, buttons.
            pub body: Type,
            /// The field "Do or find anything", search fields.
            pub field: Type,
            /// Title of a side, of a tool, of a sheet.
            pub title: Type,
            /// The timecode under the picture.
            pub time: Type,
            /// Start page and empty film only.
            pub display: Type,
            /// The text of a title clip on the timeline. Its line is as high as a title lane.
            pub cliptitle: Type,
        }

        impl Sizes {
            pub const NORMAL: Sizes = Sizes {
                small: false,
                $($name: px($normal),)*
                label: Type::LABEL,
                body: Type::BODY,
                field: Type::FIELD,
                title: Type::TITLE,
                time: Type::new(20., 24., FontWeight::MEDIUM, true),
                display: Type::new(28., 34., FontWeight::MEDIUM, false),
                cliptitle: Type::new(20., 28., FontWeight::MEDIUM, false),
            };

            pub const SMALL: Sizes = Sizes {
                small: true,
                $($name: px($small),)*
                time: Type::new(18., 24., FontWeight::MEDIUM, true),
                display: Type::new(24., 30., FontWeight::MEDIUM, false),
                cliptitle: Type::new(16., 22., FontWeight::MEDIUM, false),
                ..Self::NORMAL
            };

            /// Every size with its field name.
            pub fn all(&self) -> Vec<(&'static str, Pixels)> {
                vec![$((stringify!($name), self.$name)),*]
            }
        }
    };
}

sizes! {
    /// Window edge to content.
    margin: 20., 16.;
    /// Picture to a side.
    gap_side: 24., 20.;
    /// Top bar.
    h_top: 44., 40.;
    /// The time row under the picture.
    h_transport: 40., 36.;
    /// The strip with the whole film.
    h_strip: 58., 52.;
    /// The timeline at rest.
    h_timeline: 372., 292.;
    /// The least height of the timeline, and its height in the large picture.
    h_timeline_min: 260., 228.;
    /// The second resting height of the timeline.
    h_timeline_tall: 420., 356.;
    /// The timeline of a film with nothing in it.
    h_timeline_empty: 248., 224.;
    /// The timeline beside a picture that is taller than wide.
    h_timeline_tallfilm: 338., 262.;
    /// Bottom line.
    h_bar: 48., 44.;
    /// Names of groups and tracks.
    w_head: 132., 124.;
    /// The field "Do or find anything".
    w_field: 560., 420.;
    /// The least width of a side.
    w_side_min: 224., 200.;
    /// The greatest width of a side.
    w_side_max: 320., 320.;
    /// Right column of the whole-film view.
    w_column: 380., 320.;
    /// One setting, one row of a list.
    h_row: 28., 24.;
    /// Button, icon button, a tab of the left side.
    h_btn: 28., 26.;
    /// Button of the top bar and the time row.
    h_btn_lg: 32., 28.;
    /// Field.
    h_field: 32., 30.;
    /// The control switch.
    h_switch: 30., 28.;
    /// Icons.
    icon: 18., 18.;
    /// Icons in rows and tabs.
    icon_sm: 16., 16.;
    /// One bar of the level display.
    w_meter: 104., 104.;
    h_meter: 4., 4.;
    /// Ruler of the timeline.
    h_ruler: 26., 22.;
    /// Between two groups.
    gap_track: 6., 4.;
    /// A caption lane.
    h_t_caption: 24., 20.;
    /// A title lane.
    h_t_title: 28., 22.;
    /// A look lane.
    h_t_look: 22., 18.;
    /// A picture lane: small pictures and the name line.
    h_t_picture: 96., 74.;
    /// The name line of a picture clip.
    h_t_name: 20., 18.;
    /// A voice lane.
    h_t_voice: 46., 34.;
    /// A music lane.
    h_t_music: 42., 30.;
    /// A sound lane.
    h_t_sound: 36., 26.;
    /// A folded group drawn as a line.
    h_t_fold: 22., 20.;
    /// The head of an open group, and a track drawn as a row.
    h_t_open: 26., 22.;
    /// Empty tracks.
    h_t_empty: 8., 6.;
    /// Small pictures in the strip.
    h_strip_frame: 30., 26.;
    /// The AI mark on a clip.
    mark: 7., 7.;
    /// Square before a step, dot before a line.
    mark_step: 8., 8.;
    /// Name tab on the timeline.
    h_tab: 18., 18.;
    /// One line of a name under a small picture.
    h_name: 18., 18.;
    /// A note on the timeline, a chip, the label of the small picture.
    h_note: 22., 22.;
    /// Label on a picture.
    h_cap: 24., 24.;
    /// The number beside the pointer during a drag, a tip.
    h_tip: 26., 26.;
    /// Text cursor.
    h_caret: 17., 17.;
    /// Level line of a sound group.
    h_level: 3., 3.;
    /// Line that shows which part of a source is used.
    h_source: 3., 3.;
    /// A field with room for a few lines.
    h_area: 72., 72.;
    /// Above the picture.
    pad_picture: 8., 6.;
    /// Between the two frames of a trim.
    gap_two: 8., 6.;
    /// Name line above each of the two frames.
    h_two_label: 30., 24.;
    /// Source line of each of the two frames.
    h_two_foot: 28., 22.;
    /// Small picture of what an AI edits.
    w_inset: 232., 170.;
    /// Between groups of rows in a side.
    gap_rows: 10., 6.;
    /// A side stops this far above the strip.
    pad_side_end: 10., 6.;
    /// Column of chapter names in the whole-film view.
    w_chapter: 112., 92.;
    /// Name line and sound under a scene.
    h_scene_foot: 62., 52.;
    /// Above the chapters.
    pad_map: 20., 14.;
    /// Between the chapters and the column.
    gap_map: 36., 24.;
    /// A list row with a small picture.
    h_list: 44., 36.;
    w_list_thumb: 76., 62.;
    h_list_thumb: 32., 26.;
    /// Start page.
    w_start: 960., 880.;
    h_start_box: 176., 148.;
    gap_start: 48., 32.;
    h_start_all: 716., 640.;
    /// The hand-over sheet.
    w_pop: 540., 500.;
}

impl Global for Sizes {}

impl Sizes {
    /// The set for a window of this size and the setting "Size".
    pub fn fit(choice: SizeChoice, width: Pixels, height: Pixels) -> &'static Sizes {
        let small = match choice {
            SizeChoice::Compact => true,
            SizeChoice::Roomy => false,
            SizeChoice::ByWindow => width < px(SMALL_UNDER.0) || height < px(SMALL_UNDER.1),
        };
        if small { &Self::SMALL } else { &Self::NORMAL }
    }

    /// The set in use. It is the normal set until [`Sizes::apply`] says otherwise.
    pub fn get(cx: &App) -> &Sizes {
        cx.try_global::<Sizes>().unwrap_or(&Self::NORMAL)
    }

    /// Puts the set for this window in place, and redraws when it is another one than before.
    pub fn apply(choice: SizeChoice, width: Pixels, height: Pixels, cx: &mut App) {
        let next = Self::fit(choice, width, height);
        if Self::get(cx).small != next.small || !cx.has_global::<Sizes>() {
            cx.set_global(*next);
            cx.refresh_windows();
        }
    }
}

/// The font for numbers that must not move while they change.
pub fn mono() -> SharedString {
    MONO.into()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    const TEXT_AT_LEAST: f32 = 4.5;
    const MARK_AT_LEAST: f32 = 3.;

    fn themes() -> [(&'static str, Theme); 2] {
        [("dark", Theme::dark()), ("light", Theme::light())]
    }

    fn cr(a: Hsla, b: Hsla) -> f32 {
        contrast(rgb(a), rgb(b))
    }

    #[test]
    fn mixes_colours() {
        assert_eq!(mix(0x000000, 0xffffff, 0.5), 0x808080);
        assert_eq!(mix(0x102030, 0x102030, 0.3), 0x102030);
        assert_eq!(rgb(hex(0x6fa6c7)), 0x6fa6c7);
        assert_eq!(rgb(over(hex(0xffffff), alpha(0x000000, 0.8))), 0x333333);
    }

    /// One value of `tokens.css`, or the same value in the code.
    #[derive(Clone, Debug)]
    enum Value {
        Colour(u32, f32),
        Px(f32),
        Ms(f32),
        Number(f32),
        Curve([f32; 4]),
        Shadow(f32, f32, u32, f32),
        Words(String),
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.004
    }

    impl PartialEq for Value {
        fn eq(&self, other: &Self) -> bool {
            use Value::*;
            match (self, other) {
                (Colour(a, x), Colour(b, y)) => a == b && near(*x, *y),
                (Px(a), Px(b)) | (Ms(a), Ms(b)) | (Number(a), Number(b)) => near(*a, *b),
                (Curve(a), Curve(b)) => a.iter().zip(b).all(|(a, b)| near(*a, *b)),
                (Shadow(a, b, c, d), Shadow(e, f, g, h)) => near(*a, *e) && near(*b, *f) && c == g && near(*d, *h),
                (Words(a), Words(b)) => a == b,
                _ => false,
            }
        }
    }

    fn file() -> String {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/design/tokens.css");
        let mut css = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
        while let Some(a) = css.find("/*") {
            let b = css[a..].find("*/").expect("a comment that ends") + a + 2;
            css.replace_range(a..b, "");
        }
        css
    }

    /// The declarations between the first `{` after `from` and its `}`: name without the two dashes, and value.
    fn block(css: &str, from: usize) -> BTreeMap<String, String> {
        let a = css[from..].find('{').expect("a block") + from + 1;
        let b = css[a..].find('}').expect("a block that ends") + a;
        css[a..b]
            .split(';')
            .filter_map(|d| d.trim().strip_prefix("--")?.split_once(':'))
            .map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()))
            .collect()
    }

    fn numbers(s: &str) -> Vec<f32> {
        s.split(|c: char| c == ',' || c == '(' || c == ')' || c.is_whitespace()).filter_map(|n| n.trim_end_matches("px").parse().ok()).collect()
    }

    fn read(value: &str, all: &BTreeMap<String, String>) -> Value {
        let colour = |n: &[f32]| ((n[0] as u32) << 16 | (n[1] as u32) << 8 | n[2] as u32, n[3]);
        if let Some(name) = value.strip_prefix("var(--").and_then(|v| v.strip_suffix(')')) {
            return read(&all[name], all);
        }
        if let Some(h) = value.strip_prefix('#').filter(|h| h.len() == 6) {
            return Value::Colour(u32::from_str_radix(h, 16).expect("a colour"), 1.);
        }
        if value.starts_with("rgba(") {
            let (c, a) = colour(&numbers(value));
            return Value::Colour(c, a);
        }
        if value.starts_with("cubic-bezier(") {
            return Value::Curve(numbers(value).try_into().expect("four numbers"));
        }
        if let Some((lengths, c)) = value.split_once("rgba") {
            let (l, (c, a)) = (numbers(lengths), colour(&numbers(c)));
            assert_eq!((l.len(), l[0]), (3, 0.), "a shadow is 0, y, blur and a colour: {value}");
            return Value::Shadow(l[1], l[2], c, a);
        }
        let number = |unit: &str| value.strip_suffix(unit).and_then(|n| n.parse::<f32>().ok());
        match (number("px"), number("ms"), number("")) {
            (Some(n), _, _) => Value::Px(n),
            (_, Some(n), _) => Value::Ms(n),
            (_, _, Some(n)) => Value::Number(n),
            _ => Value::Words(value.to_owned()),
        }
    }

    /// Everything the code holds, under the names of `tokens.css`.
    fn code(t: &Theme, s: &Sizes) -> BTreeMap<String, Value> {
        let mut all = BTreeMap::new();
        let mut put = |name: &str, v: Value| assert!(all.insert(name.to_owned(), v).is_none(), "{name} twice");
        for (name, c) in t.colours() {
            put(&name, Value::Colour(rgb(c), c.a));
        }
        for (name, v) in s.all() {
            put(&name.replace('_', "-"), Value::Px(v.into()));
        }
        for (name, ty) in [("label", s.label), ("body", s.body), ("field", s.field), ("title", s.title), ("time", s.time), ("display", s.display)] {
            put(&format!("fs-{name}"), Value::Px(ty.size.into()));
            put(&format!("lh-{name}"), Value::Px(ty.line.into()));
        }
        put("fs-cliptitle", Value::Px(s.cliptitle.size.into()));
        for (name, w) in [("regular", FontWeight::NORMAL), ("medium", FontWeight::MEDIUM), ("bold", FontWeight::SEMIBOLD)] {
            put(&format!("fw-{name}"), Value::Number(w.0));
        }
        for step in STEPS {
            put(&format!("s-{}", f32::from(step)), Value::Px(step.into()));
        }
        for (name, v) in [("r-clip", R_CLIP), ("r-sel", R_SEL), ("r-btn", R_BTN), ("r-field", R_FIELD), ("r-pop", R_POP), ("bw", BW), ("bw-focus", BW_FOCUS), ("bw-sel", BW_SEL)] {
            put(name, Value::Px(v.into()));
        }
        put("icon-stroke", Value::Number(ICON_STROKE));
        put("o-off", Value::Number(O_OFF));
        put("t-fast", Value::Ms(T_FAST.as_millis() as f32));
        put("t-page", Value::Ms(T_PAGE.as_millis() as f32));
        put("ease", Value::Curve(EASE));
        for (name, s) in [("shadow-pop", t.shadow_pop), ("shadow-float", t.shadow_float)] {
            put(name, Value::Shadow(s.y.into(), s.blur.into(), rgb(s.color), s.color.a));
        }
        all
    }

    /// Tokens of the file that the window does not use: the families are named in `assets.rs`, a title clip is set in
    /// Geist, and GPUI has no letter spacing (docs/design.md, 2.5 and 12).
    const NOT_IN_THE_WINDOW: [&str; 4] = ["font", "mono", "serif", "ls-num"];

    #[test]
    fn holds_every_value_of_tokens_css() {
        let css = file();
        let dark = block(&css, css.find(":root").expect(":root"));
        let light = block(&css, css.find(".light").expect(".light"));
        let media = css.find("@media").expect("the block for small windows");
        let small = block(&css, css[media..].find(":root").expect(":root for small windows") + media);
        assert!(dark.len() > 150 && light.len() > 40 && small.len() > 50, "{} {} {}", dark.len(), light.len(), small.len());
        for (name, map) in [("light", &light), ("small", &small)] {
            for k in map.keys() {
                assert!(dark.contains_key(k), "{name} sets --{k}, which the first block does not have");
            }
        }
        let with = |more: &BTreeMap<String, String>| {
            let mut all = dark.clone();
            all.extend(more.clone());
            all
        };
        let cases = [
            ("dark, normal", dark.clone(), Theme::dark(), Sizes::NORMAL),
            ("light, normal", with(&light), Theme::light(), Sizes::NORMAL),
            ("dark, small", with(&small), Theme::dark(), Sizes::SMALL),
            ("light, small", with(&light).into_iter().chain(small.clone()).collect(), Theme::light(), Sizes::SMALL),
        ];
        let mut wrong = vec![];
        for (case, css, theme, sizes) in cases {
            let ours = code(&theme, &sizes);
            for (name, value) in &css {
                if NOT_IN_THE_WINDOW.contains(&name.as_str()) {
                    continue;
                }
                match ours.get(name) {
                    None => wrong.push(format!("{case}: --{name} is not in the code")),
                    Some(v) if *v != read(value, &css) => wrong.push(format!("{case}: --{name} is {value} in the file and {v:?} in the code")),
                    _ => {}
                }
            }
            wrong.extend(ours.keys().filter(|k| !css.contains_key(*k)).map(|k| format!("{case}: {k} is in the code and not in the file")));
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));

        // The sets differ only where the file says so, and the light colours only where the file says so.
        let (normal, little) = (code(&Theme::dark(), &Sizes::NORMAL), code(&Theme::dark(), &Sizes::SMALL));
        for (name, v) in &normal {
            assert_eq!(*v != little[name], small.contains_key(name), "{name} in the small set");
        }
        let limits = numbers(&css[media..css[media..].find('{').expect("a block") + media].replace("max-height:", " ").replace("max-width:", " "));
        assert_eq!(limits, [SMALL_UNDER.1, SMALL_UNDER.0], "the window sizes under which the small set is used");
    }

    #[test]
    fn the_file_names_the_fonts_of_the_window() {
        let css = file();
        let dark = block(&css, css.find(":root").expect(":root"));
        assert!(dark["font"].starts_with("G,") && dark["mono"].starts_with("M,"));
        let mut faces: Vec<(String, f32, String)> = css
            .split("@font-face")
            .skip(1)
            .map(|f| {
                let part = |key: &str, end: char| f.split_once(key).and_then(|(_, r)| r.split_once(end)).map(|(v, _)| v.trim().to_owned()).unwrap_or_default();
                (part("font-family:", ';'), part("font-weight:", ';').parse().unwrap_or(0.), part("url(fonts/", ')'))
            })
            .filter(|(family, ..)| family == "G" || family == "M")
            .collect();
        faces.sort_by(|a, b| a.2.cmp(&b.2));
        let files: Vec<&str> = faces.iter().map(|f| f.2.as_str()).collect();
        assert_eq!(files, crate::assets::FONTS);
        for (family, weight, file) in &faces {
            assert_eq!(file.starts_with("GeistMono-"), family == "M", "{file}");
            assert!(file.starts_with("Geist"), "{file}");
            let named = [("Regular", 400.), ("Medium", 500.), ("SemiBold", 600.)].iter().find(|(n, _)| file.ends_with(&format!("-{n}.ttf"))).map(|n| n.1);
            assert_eq!(named, Some(*weight), "{file}");
        }
        // Every weight a size of text asks for is there in its family.
        let s = Sizes::NORMAL;
        for ty in [s.label, s.body, s.body.medium(), s.field, s.title, s.time, s.display, s.cliptitle, s.label.number(), s.body.number()] {
            assert!(faces.iter().any(|(f, w, _)| (f == "M") == ty.mono && *w == ty.weight.0), "{ty:?}");
        }
    }

    /// The rules of docs/design.md, 2.3, worked out from the theme as `docs/design/contrast.py` works them out from the file.
    #[test]
    fn keeps_the_contrast_rules() {
        let mut broken = vec![];
        for (name, t) in themes() {
            let mut need = |value: f32, least: f32, what: String| {
                if value + 1e-4 < least {
                    broken.push(format!("{name}: {what}: {value:.2} is under {least}"));
                }
            };
            let resting = [("stage", t.stage), ("bg", t.bg), ("lane", t.lane), ("pop", t.pop), ("blk", t.blk), ("raise", t.raise)];
            let texts = [("text", t.text), ("dim", t.dim), ("faint", t.faint)];
            let mut lowest = f32::MAX;
            for (tn, c) in texts.into_iter().chain([("ai", t.ai)]) {
                for (sn, s) in resting {
                    lowest = lowest.min(cr(c, s));
                    need(cr(c, s), TEXT_AT_LEAST, format!("{tn} on {sn}"));
                }
            }
            // The lowest text contrast in the window, as the design states it.
            let stated = if t.dark { 4.86 } else { 4.82 };
            assert!((lowest - stated).abs() < 0.006, "{name}: the lowest text contrast is {lowest:.2}, the design says {stated}");

            for (kn, k) in t.kind.all() {
                for (tn, c) in texts {
                    need(cr(c, k.bg), TEXT_AT_LEAST, format!("{tn} on the {kn} tint"));
                }
                need(cr(k.edge, k.bg), MARK_AT_LEAST, format!("edge of {kn} on its tint"));
                need(cr(k.edge, t.lane), MARK_AT_LEAST, format!("edge of {kn} on lane"));
                need(cr(t.on_full, k.full), TEXT_AT_LEAST, format!("on_full on the full {kn} colour"));
            }
            for (tn, c) in [("text", t.text), ("dim", t.dim), ("ai", t.ai)] {
                need(cr(c, t.hover), TEXT_AT_LEAST, format!("{tn} on hover"));
            }
            let fixed = [
                ("on_solid on solid", t.on_solid, t.solid),
                ("on_solid2 on solid", t.on_solid2, t.solid),
                ("on_ai on ai_bg", t.on_ai, t.ai_bg),
                ("on_ai2 on ai_bg", t.on_ai2, t.ai_bg),
                ("stage on hand", t.stage, t.hand),
                ("text on drop", t.text, t.drop),
                ("dim on drop", t.dim, t.drop),
                ("on_scrim on scrim over a white frame", t.on_scrim, over(hex(0xffffff), t.scrim)),
                ("on_scrim on scrim over a black frame", t.on_scrim, over(hex(0x000000), t.scrim)),
            ];
            for (what, a, b) in fixed {
                need(cr(a, b), TEXT_AT_LEAST, what.into());
            }

            let under = [t.stage, t.bg, t.lane, t.blk];
            let mut marks = vec![("hand", t.hand), ("peak", t.peak), ("w1", t.wave[0])];
            // In light the yellow is close to the surfaces, so every AI line and mark is drawn with its edge.
            marks.extend(if t.dark { vec![("ai_bg", t.ai_bg), ("ai_weak", t.ai_weak)] } else { vec![("ai_edge", t.ai_edge)] });
            for (mn, m) in marks {
                need(under.iter().map(|s| cr(m, *s)).fold(f32::MAX, f32::min), MARK_AT_LEAST, format!("{mn} as a mark"));
            }
            need(cr(t.peak, t.pop).min(cr(t.peak, t.raise)), MARK_AT_LEAST, "peak on pop and raise".into());
            need(cr(t.ai_edge, t.ai_bg), MARK_AT_LEAST, "ai_edge on ai_bg".into());
        }
        assert!(broken.is_empty(), "{}", broken.join("\n"));

        // The waves are the content of a clip and are held to no rule. These two were raised in light so that they can be seen.
        let l = Theme::light();
        assert!(near(cr(l.wave[1], l.kind.music.bg), 3.80) && near(cr(l.wave[2], l.kind.sound.bg), 3.19));
    }

    #[test]
    fn only_three_colours_are_strong() {
        fn hue(c: Hsla) -> f32 {
            c.h * 360.
        }
        for (name, t) in themes() {
            // Surfaces and text are neutral greys.
            let greys = [t.stage, t.bg, t.lane, t.blk, t.raise, t.hover, t.pop, t.drop, t.line, t.line2, t.text, t.dim, t.faint, t.hand, t.solid, t.on_solid, t.on_solid2];
            for c in greys.into_iter().chain(t.wave) {
                let v = rgb(c);
                assert!(v >> 16 == (v >> 8) & 0xff && v >> 16 == v & 0xff, "{name}: {v:06x} is not grey");
            }
            // No kind is yellow or orange: those belong to the AI.
            assert!((40. ..56.).contains(&hue(t.ai_bg)), "{name}: the AI is yellow");
            for (kn, k) in t.kind.all() {
                for c in [k.edge, k.bg, k.full] {
                    assert!(!(15. ..70.).contains(&hue(c)), "{name}: {kn} {:06x} is yellow or orange", rgb(c));
                }
            }
            assert_eq!(t.focus, t.hand);
        }
    }

    /// The table of docs/design.md, 2.10.
    #[test]
    fn old_names_are_aliases() {
        for (name, t) in themes() {
            let pairs = [
                ("window", t.window, t.stage),
                ("well", t.well, t.stage),
                ("panel", t.panel, t.bg),
                ("raised", t.raised, t.raise),
                ("selected", t.selected, t.raise),
                ("menu", t.menu, t.pop),
                ("pressed", t.pressed, t.hover),
                ("soft", t.soft, t.dim),
                ("muted", t.muted, t.faint),
                ("accent", t.accent, t.hand),
                ("playhead", t.playhead, t.hand),
                ("primary", t.primary, t.solid),
                ("on_primary", t.on_primary, t.on_solid),
                ("on_accent", t.on_accent, t.on_solid),
                ("good", t.good, t.dim),
                ("warn", t.warn, t.text),
                ("danger", t.danger, t.peak),
                ("on_danger", t.on_danger, t.on_solid),
                ("shadow", t.shadow, t.shadow_pop.color),
            ];
            for (old, a, b) in pairs {
                assert_eq!(a, b, "{name}: {old}");
            }
            assert_eq!(rgb(t.selection), rgb(t.hand), "{name}: selection");
            assert_eq!(rgb(over(t.stage, t.selection)), rgb(t.hover), "{name}: selection on stage is hover");
        }
        assert_eq!((TEXT_XS, TEXT, TEXT_MD, TEXT_LG, TEXT_XL), (px(12.), px(12.), px(13.), px(15.), px(28.)));
        assert_eq!((ROW, RADIUS_SM, RADIUS, RADIUS_LG), (px(28.), px(6.), px(8.), px(10.)));
    }

    /// What 0.1.0 writes with the old names can still be read on what it writes on.
    #[test]
    fn old_names_can_be_read() {
        for (name, t) in themes() {
            for (tn, c) in [("text", t.text), ("soft", t.soft), ("muted", t.muted), ("faint", t.faint), ("good", t.good), ("warn", t.warn), ("accent", t.accent)] {
                for (sn, on) in [("window", t.window), ("well", t.well), ("panel", t.panel), ("raised", t.raised), ("selected", t.selected), ("menu", t.menu)] {
                    assert!(cr(c, on) >= TEXT_AT_LEAST, "{name}: {tn} on {sn}: {:.2}", cr(c, on));
                }
            }
            for (tn, c) in [("text", t.text), ("soft", t.soft), ("accent", t.accent)] {
                for (sn, on) in [("hover", t.hover), ("pressed", t.pressed)] {
                    assert!(cr(c, on) >= TEXT_AT_LEAST, "{name}: {tn} on {sn}: {:.2}", cr(c, on));
                }
                // Second text on a selection that lies on `raised` is the one pair under the rule (4.15), until those rows are rebuilt.
                for under in [t.window, t.panel, t.menu].into_iter().chain((tn != "soft").then_some(t.raised)) {
                    let on = over(under, t.selection);
                    assert!(cr(c, on) >= TEXT_AT_LEAST, "{name}: {tn} on a selection over {:06x}: {:.2}", rgb(under), cr(c, on));
                }
            }
            for (what, a, b) in [("primary", t.on_primary, t.primary), ("accent", t.on_accent, t.accent), ("danger", t.on_danger, t.danger), ("warn", t.window, t.warn)] {
                assert!(cr(a, b) >= TEXT_AT_LEAST, "{name}: text on {what}: {:.2}", cr(a, b));
            }
        }
    }

    #[test]
    fn a_clip_is_coloured_by_its_kind() {
        let contents = [
            Content::Media { media: 1 },
            Content::Generator { kind: "title".into() },
            Content::Sequence { sequence: 1 },
            Content::Multicam { multicam: 1, angle: 0 },
            Content::Adjustment,
            Content::Camera,
            Content::Null,
            Content::Caption { words: vec![] },
        ];
        for (name, t) in themes() {
            for role in TrackRole::ORDER {
                let k = t.kind.of(role);
                let tint = t.clip_paint(Some(role), ClipLook::Tint);
                assert_eq!((tint.fill, tint.edge, tint.text), (k.bg, Some(k.edge), t.text));
                assert_eq!(t.clip_paint(Some(role), ClipLook::Edge).fill, t.blk);
                let full = t.clip_paint(Some(role), ClipLook::Full);
                assert_eq!((full.fill, full.edge, full.text, full.faint), (k.full, None, t.on_full, t.on_full));
                for look in [ClipLook::Tint, ClipLook::Edge, ClipLook::Full] {
                    let p = t.clip_paint(Some(role), look);
                    for c in [p.text, p.dim, p.faint] {
                        assert!(cr(c, p.fill) >= TEXT_AT_LEAST, "{name}: {role:?} {look:?}: {:.2}", cr(c, p.fill));
                    }
                }
            }
            assert_eq!(t.wave_of(TrackRole::Voice), t.wave[0]);
            assert_eq!(t.clip_paint(Some(TrackRole::Music), ClipLook::Tint).wave, t.wave[1]);
            assert_eq!(t.clip_paint(None, ClipLook::Full).fill, t.blk);

            // The old call: the label changes nothing, and the name can be read on the body and on its strip.
            for content in &contents {
                for track in [TrackKind::Video, TrackKind::Audio, TrackKind::Caption] {
                    let c = t.clip(content, track, 0);
                    for label in 1..=8 {
                        assert_eq!(rgb(t.clip(content, track, label).fill), rgb(c.fill));
                    }
                    for on in [c.fill, c.head] {
                        assert!(cr(c.text, on) >= TEXT_AT_LEAST, "{name}: {content:?}: {:.2}", cr(c.text, on));
                    }
                    assert!(cr(c.mark, c.fill) >= MARK_AT_LEAST, "{name}: {content:?}");
                }
            }
            assert_eq!(rgb(t.clip(&Content::Adjustment, TrackKind::Video, 0).fill), rgb(t.kind.look.bg));
            assert_eq!(rgb(t.clip(&Content::Media { media: 1 }, TrackKind::Audio, 0).fill), rgb(t.kind.sound.bg));
            // No label borrows a strong colour.
            for label in 0..=LABELS.len() as u8 {
                let c = t.label(label);
                assert!(c != t.ai_bg && c != t.peak && c != t.hand, "{name}: label {label}");
            }
        }
    }

    #[test]
    fn picks_the_set_of_sizes() {
        let fit = |c, w: f32, h: f32| Sizes::fit(c, px(w), px(h)).small;
        for (w, h, small) in [(1680., 1050., false), (1400., 900., false), (1366., 768., true), (1280., 800., true), (1024., 640., true), (1399., 1050., true), (1680., 899., true)] {
            assert_eq!(fit(SizeChoice::ByWindow, w, h), small, "{w} x {h}");
            assert!(fit(SizeChoice::Compact, w, h) && !fit(SizeChoice::Roomy, w, h));
        }
        let (n, s) = (Sizes::NORMAL, Sizes::SMALL);
        assert_eq!((n.h_top, n.h_transport, n.h_strip, n.h_bar, n.h_timeline), (px(44.), px(40.), px(58.), px(48.), px(372.)));
        assert_eq!((s.h_top, s.h_transport, s.h_strip, s.h_bar, s.h_timeline), (px(40.), px(36.), px(52.), px(44.), px(292.)));
        assert_eq!((n.time.size, s.time.size, n.display.line, s.display.line), (px(20.), px(18.), px(34.), px(30.)));
        assert_eq!((n.cliptitle.line, s.cliptitle.line), (n.h_t_title, s.h_t_title));
        // Nothing that can be clicked is lower than 24, and no text is smaller than 12.
        for set in [n, s] {
            assert!(set.h_row >= px(24.) && set.h_btn >= px(24.) && set.h_btn_lg >= px(24.) && set.h_field >= px(24.) && set.h_switch >= px(24.));
            for ty in [set.label, set.body, set.field, set.title, set.time, set.display, set.cliptitle] {
                assert!(ty.size >= px(12.) && ty.line >= ty.size);
            }
        }
        assert_eq!(serde_json::to_string(&SizeChoice::ByWindow).unwrap(), "\"by_window\"");
        assert_eq!(serde_json::to_string(&ClipLook::Tint).unwrap(), "\"tint\"");
    }

    #[test]
    fn lines_and_fades() {
        assert_eq!((bw_focus(1.), bw_focus(2.), bw_focus(1.5)), (px(2.), px(1.5), px(2.)));
        assert!(ease(0.).abs() < 1e-3 && (ease(1.) - 1.).abs() < 1e-3);
        let steps: Vec<f32> = (0..=20).map(|i| ease(i as f32 / 20.)).collect();
        assert!(steps.windows(2).all(|w| w[1] >= w[0]), "{steps:?}");
        // It starts fast and arrives slowly.
        assert!(ease(0.25) > 0.55 && ease(0.5) > 0.8);
        assert_eq!((fade(T_FAST, false), fade(T_PAGE, true)), (Duration::from_millis(120), Duration::ZERO));
        assert_eq!(Theme::dark().shadow_pop.boxes()[0].blur_radius, px(26.));
    }
}
