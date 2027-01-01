use std::any::Any;
use std::sync::Arc;

use taffy::prelude::*;
use taffy::style::Overflow;

use super::out::{
    Axis, Color, Corners, Edge, Face, Fade, Fill, Fit, Keys, Kind, Look, Mood, Move, Paint, Return, Role, Shadow, Shape, Stop, Stroke,
};
use super::shape;
use super::text::{Align, Back, Wrap};
use crate::app::{Cx, Route, Screen};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum On {
    Tap,
    Hold,
    Drag,
    Pinch,
    Text,
    Submit,
    Focus,
    Toggle,
    Swipe(u8),
    More(u8),
    Top,
    End,
    Pull,
    Scrolled,
    Scan,
    Page,
    Link,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum Phase {
    #[default]
    Start,
    Move,
    End,
    Cancel,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, uniffi::Record)]
pub struct Drag {
    pub phase: Phase,
    pub x: f32,
    pub y: f32,
    pub dx: f32,
    pub dy: f32,
    pub w: f32,
    pub h: f32,
    pub zoom: f32,
    pub turn: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Said {
    pub text: String,
    pub more: String,
    pub on: bool,
    pub n: f32,
    pub drag: Drag,
    pub web: Web,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Web {
    #[default]
    Page,
    Broke,
    Console,
    Part,
    Snapshot,
}

pub type Act = Arc<dyn Fn(&mut dyn Any, &mut Cx, &Said) + Send + Sync>;

pub fn act<S: Screen>(f: impl Fn(&mut S, &mut Cx, &Said) + Send + Sync + 'static) -> Act {
    Arc::new(move |s, cx, said| {
        if let Some(s) = s.downcast_mut::<S>() {
            f(s, cx, said);
        }
    })
}

#[derive(Clone, Debug, Default)]
pub struct Font {
    pub size: Option<f32>,
    pub line: Option<f32>,
    pub track: Option<f32>,
    pub weight: Option<u16>,
    pub mono: Option<bool>,
    pub color: Option<Color>,
    pub align: Option<Align>,
    pub wrap: Option<Wrap>,
    pub tabular: Option<bool>,
    pub italic: Option<bool>,
    pub grow: Option<f32>,
    pub bold: Option<bool>,
}

pub fn text_grow(text: f32) -> f32 {
    if text > 0. { text.clamp(0.9, 1.3) } else { 1. }
}

impl Font {
    pub fn over(&self, was: &Self) -> Self {
        Self {
            size: self.size.or(was.size),
            line: self.line.or(was.line),
            track: self.track.or(was.track),
            weight: self.weight.or(was.weight),
            mono: self.mono.or(was.mono),
            color: self.color.or(was.color),
            align: self.align.or(was.align),
            wrap: self.wrap.or(was.wrap),
            tabular: self.tabular.or(was.tabular),
            italic: self.italic.or(was.italic),
            grow: self.grow.or(was.grow),
            bold: self.bold.or(was.bold),
        }
    }

    pub fn shown(&self) -> Self {
        let k = self.grow.unwrap_or(1.);
        let bold = self.bold.unwrap_or(false);
        if k == 1. && !bold {
            return self.clone();
        }
        let mut f = self.clone();
        if k != 1. {
            f.size = Some(self.size.unwrap_or(16.) * k);
            f.line = Some((self.line.unwrap_or(24.) * k).round());
            f.track = self.track.map(|t| t * k);
        }
        if bold {
            f.weight = Some(match self.weight.unwrap_or(400) {
                0..=450 => 500,
                451..=550 => 600,
                551..=650 => 700,
                w => w,
            });
        }
        f
    }

    pub fn face(&self) -> Face {
        let weight = self.weight.unwrap_or(400);
        match (self.mono.unwrap_or(false), weight) {
            (true, 0..=450) => Face::Mono,
            (true, _) => Face::MonoMedium,
            (false, 0..=450) => Face::Regular,
            (false, 451..=550) => Face::Medium,
            (false, 551..=650) => Face::SemiBold,
            (false, _) => Face::Bold,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Span {
    pub text: String,
    pub font: Font,
    pub under: bool,
    pub strike: bool,
    pub back: Option<Back>,
}

pub fn span(text: impl Into<String>) -> Span {
    Span { text: text.into(), ..Default::default() }
}

impl Span {
    pub fn color(mut self, c: Color) -> Self {
        self.font.color = Some(c);
        self
    }

    pub fn weight(mut self, w: u16) -> Self {
        self.font.weight = Some(w);
        self
    }

    pub fn text_size(mut self, s: f32) -> Self {
        self.font.size = Some(s);
        self
    }

    pub fn mono(mut self) -> Self {
        self.font.mono = Some(true);
        self.font.track.get_or_insert(0.);
        self
    }

    pub fn italic(mut self) -> Self {
        self.font.italic = Some(true);
        self
    }

    pub fn track(mut self, px: f32) -> Self {
        self.font.track = Some(px);
        self
    }

    pub fn under(mut self) -> Self {
        self.under = true;
        self
    }

    pub fn strike(mut self) -> Self {
        self.strike = true;
        self
    }

    pub fn back(mut self, color: Color, radius: f32, pad: f32, up: f32) -> Self {
        self.back = Some(Back { color, radius, pad, up });
        self
    }
}

impl From<&str> for Span {
    fn from(t: &str) -> Self {
        span(t)
    }
}

impl From<String> for Span {
    fn from(t: String) -> Self {
        span(t)
    }
}

#[derive(Clone)]
pub struct InputSpec {
    pub text: String,
    pub hint: String,
    pub hint_color: Option<Color>,
    pub tint: Option<Color>,
    pub multi: bool,
    pub secure: bool,
    pub keys: Keys,
    pub ret: Return,
    pub focus: bool,
    pub most: usize,
}

#[derive(Clone)]
pub struct Later {
    pub rev: u64,
    pub make: Arc<dyn Fn() -> Node + Send + Sync>,
}

#[derive(Clone)]
pub struct Stack {
    pub gap: f32,
    pub rows: Arc<Vec<(u64, Later)>>,
}

#[derive(Clone)]
pub struct ScrollSpec {
    pub axis: Axis,
    pub to: Option<f32>,
    pub end: bool,
    pub pages: bool,
    pub bars: bool,
    pub zoom: f32,
}

#[derive(Clone)]
pub enum Inside {
    Box,
    Text { spans: Vec<Span>, most: usize, copy: Option<String> },
    Leaf(Kind),
    Tinted(u32, Move),
    Drawn(Shape),
    Mood(Mood, Move),
    Input(Box<InputSpec>),
    Scroll(ScrollSpec),
    Later(Later),
    Stack(Stack),
}

#[derive(Clone)]
pub struct Swipe {
    pub label: String,
    pub color: Color,
    pub icon: u32,
}

#[derive(Clone)]
pub struct Rules(Style);

unsafe impl Send for Rules {}
unsafe impl Sync for Rules {}

impl std::ops::Deref for Rules {
    type Target = Style;

    fn deref(&self) -> &Style {
        &self.0
    }
}

impl std::ops::DerefMut for Rules {
    fn deref_mut(&mut self) -> &mut Style {
        &mut self.0
    }
}

#[derive(Clone)]
pub struct Node {
    pub key: Option<u64>,
    pub style: Rules,
    pub look: Option<Box<Look>>,
    pub font: Font,
    pub inside: Inside,
    pub kids: Vec<Node>,
    pub on: Vec<(On, Act)>,
    pub flags: u32,
    pub role: Role,
    pub label: String,
    pub value: String,
    pub picked: bool,
    pub swipes: Vec<Swipe>,
    pub more: Vec<String>,
    pub shift: (f32, f32),
}

fn blank(display: Display) -> Node {
    Node {
        key: None,
        style: Rules(Style { display, position: taffy::Position::Relative, box_sizing: BoxSizing::BorderBox, ..Style::DEFAULT }),
        look: None,
        font: Font::default(),
        inside: Inside::Box,
        kids: Vec::new(),
        on: Vec::new(),
        flags: 0,
        role: Role::None,
        label: String::new(),
        value: String::new(),
        picked: false,
        swipes: Vec::new(),
        more: Vec::new(),
        shift: (0., 0.),
    }
}

pub fn div() -> Node {
    blank(Display::Block)
}

pub fn row() -> Node {
    let mut n = blank(Display::Flex);
    n.style.align_items = AlignItems::CENTER;
    n
}

pub fn col() -> Node {
    let mut n = blank(Display::Flex);
    n.style.flex_direction = FlexDirection::Column;
    n
}

pub fn center() -> Node {
    let mut n = row();
    n.style.justify_content = JustifyContent::CENTER;
    n
}

pub fn space() -> Node {
    div().flex1()
}

pub fn gap(px: f32) -> Node {
    div().size(px).shrink0()
}

pub fn text(t: impl Into<Span>) -> Node {
    rich([t.into()])
}

pub fn rich(spans: impl IntoIterator<Item = Span>) -> Node {
    let mut n = blank(Display::Block);
    n.inside = Inside::Text { spans: spans.into_iter().collect(), most: usize::MAX, copy: None };
    n
}

fn leaf(kind: Kind) -> Node {
    let mut n = blank(Display::Block);
    n.inside = Inside::Leaf(kind);
    n
}

pub fn icon(name: &str, size: f32) -> Node {
    picture(shape::icon(name), size, size)
}

pub fn svg(source: &'static str, w: f32, h: f32) -> Node {
    picture(shape::svg(source), w, h)
}

pub fn picture(id: u32, w: f32, h: f32) -> Node {
    let mut n = blank(Display::Block);
    n.inside = Inside::Tinted(id, Move::None);
    n.wh(w, h).shrink0()
}

pub fn drawing(shape: Shape) -> Node {
    let mut n = blank(Display::Block);
    n.inside = Inside::Drawn(shape);
    n
}

pub fn stroke(points: Vec<f32>, width: f32) -> Stroke {
    Stroke { points, fill: Paint::None, line: Paint::Current, width, round: true, even_odd: false, opacity: 1., dash: Vec::new() }
}

pub fn eyes(mood: Mood, w: f32) -> Node {
    let mut n = blank(Display::Block);
    n.inside = Inside::Mood(mood, Move::Blink);
    let label = match mood {
        Mood::Work => "Working",
        Mood::Need => "Needs you",
        Mood::Done => "Done",
        Mood::Fail => "Failed",
        Mood::Idle => "Resting",
    };
    n.wh(w, (w * 0.4).round()).shrink0().say(label).role(Role::Image)
}

pub fn image(src: impl Into<String>) -> Node {
    leaf(Kind::Image { src: src.into(), fit: Fit::Cover, ax: 0.5, ay: 0.5, blur: 0., motion: Move::None })
}

pub fn tile(src: impl Into<String>, tw: f32, th: f32, drift: f32) -> Node {
    leaf(Kind::Tile { src: src.into(), tw, th, drift })
}

pub fn toggle(on: bool, color: Color, off: Color) -> Node {
    let mut n = leaf(Kind::Toggle { on, color, off }).wh(52., 31.).shrink0().role(Role::Switch);
    n.picked = on;
    n
}

pub fn spinner(size: f32, color: Color, width: f32) -> Node {
    leaf(Kind::Spinner { color, width }).size(size).shrink0().say("Working")
}

pub fn web(url: impl Into<String>) -> Node {
    leaf(Kind::Web { url: url.into(), html: None, pad_top: 0., pad_bottom: 0., rev: 0, dark: true })
}

pub fn camera(scan: bool, on: bool, light: bool) -> Node {
    leaf(Kind::Camera { scan, on, light })
}

pub fn model(path: impl Into<String>, spin: bool, dark: bool) -> Node {
    leaf(Kind::Model { path: path.into(), spin, dark })
}

pub fn level(bars: u32, width: f32, color: Color, rest: Color) -> Node {
    leaf(Kind::Level { color, rest, bars, width })
}

pub fn input(text: impl Into<String>, hint: impl Into<String>) -> Node {
    let mut n = blank(Display::Block);
    n.inside = Inside::Input(Box::new(InputSpec {
        text: text.into(),
        hint: hint.into(),
        hint_color: None,
        tint: None,
        multi: false,
        secure: false,
        keys: Keys::Text,
        ret: Return::Done,
        focus: false,
        most: 1,
    }));
    n.role(Role::Field)
}

pub fn scroll() -> Node {
    let mut n = blank(Display::Block);
    n.inside = Inside::Scroll(ScrollSpec { axis: Axis::Down, to: None, end: false, pages: false, bars: true, zoom: 1. });
    n.style.overflow = taffy::Point { x: Overflow::Hidden, y: Overflow::Scroll };
    n
}

pub fn later(key: impl std::hash::Hash, rev: u64, make: impl Fn() -> Node + Send + Sync + 'static) -> Node {
    let mut n = blank(Display::Block);
    n.inside = Inside::Later(Later { rev, make: Arc::new(make) });
    n.key(key)
}

pub struct Row(u64, Later);

pub fn one(key: impl std::hash::Hash, rev: u64, make: impl Fn() -> Node + Send + Sync + 'static) -> Row {
    Row(hash(key), Later { rev, make: Arc::new(make) })
}

pub fn stack(gap: f32, rows: impl IntoIterator<Item = Row>) -> Node {
    let mut n = blank(Display::Block);
    n.inside = Inside::Stack(Stack { gap, rows: Arc::new(rows.into_iter().map(|r| (r.0, r.1)).collect()) });
    n
}

pub fn hash(of: impl std::hash::Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    of.hash(&mut h);
    std::hash::Hasher::finish(&h)
}

fn px(v: f32) -> LengthPercentage {
    LengthPercentage::length(v)
}

fn pxa(v: f32) -> LengthPercentageAuto {
    LengthPercentageAuto::length(v)
}

macro_rules! setters {
    ($($name:ident => |$s:ident, $v:ident: $t:ty| $body:expr;)*) => {
        $(pub fn $name(mut self, $v: $t) -> Self {
            { let $s = &mut self; $body; }
            self
        })*
    };
}

impl Node {
    setters! {
        w => |s, v: f32| s.style.size.width = Dimension::length(v);
        h => |s, v: f32| s.style.size.height = Dimension::length(v);
        w_pct => |s, v: f32| s.style.size.width = Dimension::percent(v);
        h_pct => |s, v: f32| s.style.size.height = Dimension::percent(v);
        min_w => |s, v: f32| s.style.min_size.width = pxa(v);
        min_h => |s, v: f32| s.style.min_size.height = pxa(v);
        max_w => |s, v: f32| s.style.max_size.width = pxa(v);
        max_h => |s, v: f32| s.style.max_size.height = pxa(v);
        max_w_pct => |s, v: f32| s.style.max_size.width = LengthPercentageAuto::percent(v);
        gap => |s, v: f32| s.style.gap = taffy::Size { width: px(v), height: px(v) };
        gap_x => |s, v: f32| s.style.gap.width = px(v);
        gap_y => |s, v: f32| s.style.gap.height = px(v);
        p => |s, v: f32| s.style.padding = taffy::Rect { left: px(v), right: px(v), top: px(v), bottom: px(v) };
        pt => |s, v: f32| s.style.padding.top = px(v);
        pb => |s, v: f32| s.style.padding.bottom = px(v);
        pl => |s, v: f32| s.style.padding.left = px(v);
        pr => |s, v: f32| s.style.padding.right = px(v);
        m => |s, v: f32| s.style.margin = taffy::Rect { left: pxa(v), right: pxa(v), top: pxa(v), bottom: pxa(v) };
        mt => |s, v: f32| s.style.margin.top = pxa(v);
        mb => |s, v: f32| s.style.margin.bottom = pxa(v);
        ml => |s, v: f32| s.style.margin.left = pxa(v);
        mr => |s, v: f32| s.style.margin.right = pxa(v);
        left => |s, v: f32| s.style.inset.left = pxa(v);
        right => |s, v: f32| s.style.inset.right = pxa(v);
        top => |s, v: f32| s.style.inset.top = pxa(v);
        bottom => |s, v: f32| s.style.inset.bottom = pxa(v);
        left_pct => |s, v: f32| s.style.inset.left = LengthPercentageAuto::percent(v);
        top_pct => |s, v: f32| s.style.inset.top = LengthPercentageAuto::percent(v);
        grow => |s, v: f32| s.style.flex_grow = v;
        shrink => |s, v: f32| s.style.flex_shrink = v;
        basis => |s, v: f32| s.style.flex_basis = Dimension::length(v);
        aspect => |s, v: f32| s.style.aspect_ratio = Some(v);
        text_size => |s, v: f32| s.font.size = Some(v);
        leading => |s, v: f32| s.font.line = Some(v);
        track => |s, v: f32| s.font.track = Some(v);
        weight => |s, v: u16| s.font.weight = Some(v);
        color => |s, v: Color| s.font.color = Some(v);
        role => |s, v: Role| s.role = v;
        picked => |s, v: bool| s.picked = v;
    }

    pub fn wh(self, w: f32, h: f32) -> Self {
        self.w(w).h(h)
    }

    pub fn size(self, v: f32) -> Self {
        self.w(v).h(v)
    }

    pub fn w_full(self) -> Self {
        self.w_pct(1.)
    }

    pub fn h_full(self) -> Self {
        self.h_pct(1.)
    }

    pub fn px(self, v: f32) -> Self {
        self.pl(v).pr(v)
    }

    pub fn py(self, v: f32) -> Self {
        self.pt(v).pb(v)
    }

    pub fn pad(self, top: f32, right: f32, bottom: f32, left: f32) -> Self {
        self.pt(top).pr(right).pb(bottom).pl(left)
    }

    pub fn mx(self, v: f32) -> Self {
        self.ml(v).mr(v)
    }

    pub fn my(self, v: f32) -> Self {
        self.mt(v).mb(v)
    }

    pub fn mx_auto(mut self) -> Self {
        self.style.margin.left = LengthPercentageAuto::auto();
        self.style.margin.right = LengthPercentageAuto::auto();
        self
    }

    pub fn ml_auto(mut self) -> Self {
        self.style.margin.left = LengthPercentageAuto::auto();
        self
    }

    pub fn mt_auto(mut self) -> Self {
        self.style.margin.top = LengthPercentageAuto::auto();
        self
    }

    pub fn flex1(self) -> Self {
        self.grow(1.).shrink(1.).basis(0.).min_w(0.)
    }

    pub fn shrink0(self) -> Self {
        self.shrink(0.)
    }

    pub fn wrap_kids(mut self) -> Self {
        self.style.flex_wrap = FlexWrap::Wrap;
        self
    }

    pub fn abs(mut self) -> Self {
        self.style.position = taffy::Position::Absolute;
        self
    }

    pub fn inset(self, v: f32) -> Self {
        self.abs().left(v).right(v).top(v).bottom(v)
    }

    pub fn grid(mut self, columns: u16, gap: f32) -> Self {
        self.style.display = Display::Grid;
        self.style.grid_template_columns = vec![repeat(columns, vec![minmax(length(0.), fr(1.))])];
        self.gap(gap)
    }

    pub fn span_cols(mut self, n: u16) -> Self {
        self.style.grid_column = taffy::prelude::span(n);
        self
    }

    pub fn items_start(mut self) -> Self {
        self.style.align_items = AlignItems::FLEX_START;
        self
    }

    pub fn items_center(mut self) -> Self {
        self.style.align_items = AlignItems::CENTER;
        self
    }

    pub fn items_end(mut self) -> Self {
        self.style.align_items = AlignItems::FLEX_END;
        self
    }

    pub fn items_stretch(mut self) -> Self {
        self.style.align_items = AlignItems::STRETCH;
        self
    }

    pub fn items_baseline(mut self) -> Self {
        self.style.align_items = AlignItems::BASELINE;
        self
    }

    pub fn self_start(mut self) -> Self {
        self.style.align_self = Some(AlignSelf::FLEX_START);
        self
    }

    pub fn self_center(mut self) -> Self {
        self.style.align_self = Some(AlignSelf::CENTER);
        self
    }

    pub fn self_end(mut self) -> Self {
        self.style.align_self = Some(AlignSelf::FLEX_END);
        self
    }

    pub fn self_stretch(mut self) -> Self {
        self.style.align_self = Some(AlignSelf::STRETCH);
        self
    }

    pub fn between(mut self) -> Self {
        self.style.justify_content = JustifyContent::SPACE_BETWEEN;
        self
    }

    pub fn around(mut self) -> Self {
        self.style.justify_content = JustifyContent::SPACE_AROUND;
        self
    }

    pub fn middle(mut self) -> Self {
        self.style.justify_content = JustifyContent::CENTER;
        self
    }

    pub fn at_end(mut self) -> Self {
        self.style.justify_content = JustifyContent::FLEX_END;
        self
    }

    pub fn font(self, size: f32, line: f32) -> Self {
        self.text_size(size).leading(line)
    }

    pub fn mono(mut self) -> Self {
        self.font.mono = Some(true);
        self.font.track.get_or_insert(0.);
        self
    }

    pub fn italic(mut self) -> Self {
        self.font.italic = Some(true);
        self
    }

    pub fn keep_size(mut self) -> Self {
        self.font.grow = Some(1.);
        self
    }

    pub fn keep_look(mut self) -> Self {
        self.font.bold = Some(false);
        self.keep_size()
    }

    pub fn tabular(mut self) -> Self {
        self.font.tabular = Some(true);
        self
    }

    pub fn text_center(mut self) -> Self {
        self.font.align = Some(Align::Center);
        self
    }

    pub fn text_left(mut self) -> Self {
        self.font.align = Some(Align::Left);
        self
    }

    pub fn text_right(mut self) -> Self {
        self.font.align = Some(Align::Right);
        self
    }

    pub fn balance(mut self) -> Self {
        self.font.wrap = Some(Wrap::Balance);
        self
    }

    pub fn hug(mut self, most: f32) -> Self {
        self.font.wrap = Some(Wrap::Hug);
        self.max_w(most)
    }

    pub fn plain_wrap(mut self) -> Self {
        self.font.wrap = Some(Wrap::Plain);
        self
    }

    pub fn nowrap(mut self) -> Self {
        self.font.wrap = Some(Wrap::Never);
        self
    }

    pub fn one_line(mut self) -> Self {
        self.style.overflow.x = Overflow::Hidden;
        self.nowrap().lines(1)
    }

    pub fn lines(mut self, n: usize) -> Self {
        if let Inside::Text { most, .. } = &mut self.inside {
            *most = n;
        }
        self
    }

    pub fn can_pick(mut self) -> Self {
        if let Inside::Text { copy, .. } = &mut self.inside {
            *copy = Some(String::new());
        }
        self
    }

    pub fn copies(mut self, words: impl Into<String>) -> Self {
        if let Inside::Text { copy, .. } = &mut self.inside {
            *copy = Some(words.into());
        }
        self
    }

    pub fn look(&mut self) -> &mut Look {
        self.look.get_or_insert_with(Default::default)
    }

    pub fn fill(mut self, fill: Fill) -> Self {
        self.look().fill = fill;
        self
    }

    pub fn bg(self, color: Color) -> Self {
        self.fill(Fill::Solid { color })
    }

    pub fn gradient(self, angle: f32, stops: &[(f32, Color)]) -> Self {
        self.fill(Fill::Linear { angle, stops: stops.iter().map(|(at, color)| Stop { at: *at, color: *color }).collect() })
    }

    pub fn glow(self, x: f32, y: f32, rx: f32, ry: f32, stops: &[(f32, Color)]) -> Self {
        self.fill(Fill::Radial { x, y, rx, ry, stops: stops.iter().map(|(at, color)| Stop { at: *at, color: *color }).collect() })
    }

    pub fn round(self, r: f32) -> Self {
        self.corners(r, r, r, r)
    }

    pub fn corners(mut self, tl: f32, tr: f32, br: f32, bl: f32) -> Self {
        self.look().corners = Corners { tl, tr, br, bl };
        self
    }

    pub fn border(mut self, width: f32, color: Color) -> Self {
        self.look().edge = Some(Edge { top: width, right: width, bottom: width, left: width, color, dashed: false });
        self
    }

    pub fn dashed(mut self, width: f32, color: Color) -> Self {
        self.look().edge = Some(Edge { top: width, right: width, bottom: width, left: width, color, dashed: true });
        self
    }

    pub fn edge(mut self, top: f32, right: f32, bottom: f32, left: f32, color: Color) -> Self {
        self.look().edge = Some(Edge { top, right, bottom, left, color, dashed: false });
        self
    }

    pub fn shadow(mut self, x: f32, y: f32, blur: f32, spread: f32, color: Color) -> Self {
        self.look().shadows.push(Shadow { x, y, blur, spread, color, inset: false });
        self
    }

    pub fn inner(mut self, x: f32, y: f32, blur: f32, spread: f32, color: Color) -> Self {
        self.look().shadows.push(Shadow { x, y, blur, spread, color, inset: true });
        self
    }

    pub fn opacity(mut self, v: f32) -> Self {
        self.look().opacity = v;
        self
    }

    pub fn clip(mut self) -> Self {
        self.look().clip = true;
        self.style.overflow = taffy::Point { x: Overflow::Hidden, y: Overflow::Hidden };
        self
    }

    pub fn blur(mut self, v: f32) -> Self {
        self.look().blur = v;
        self
    }

    pub fn fade(mut self, angle: f32, stops: &[(f32, f32)]) -> Self {
        let stops = stops.iter().map(|(at, a)| Stop { at: *at, color: super::out::black(*a) }).collect();
        self.look().fade = Some(Fade { angle, stops });
        self
    }

    pub fn turn(mut self, degrees: f32) -> Self {
        self.look().turn = degrees;
        self
    }

    pub fn zoom(mut self, x: f32, y: f32) -> Self {
        self.look().zoom_x = x;
        self.look().zoom_y = y;
        self
    }

    pub fn shift(mut self, x: f32, y: f32) -> Self {
        self.shift = (x, y);
        self
    }

    pub fn motion(mut self, to: Move) -> Self {
        match &mut self.inside {
            Inside::Tinted(_, m) | Inside::Mood(_, m) | Inside::Leaf(Kind::Image { motion: m, .. }) => *m = to,
            _ => {}
        }
        self
    }

    pub fn fit(mut self, to: Fit, x: f32, y: f32) -> Self {
        if let Inside::Leaf(Kind::Image { fit, ax, ay, .. }) = &mut self.inside {
            (*fit, *ax, *ay) = (to, x, y);
        }
        self
    }

    pub fn soften(mut self, px: f32) -> Self {
        if let Inside::Leaf(Kind::Image { blur, .. }) = &mut self.inside {
            *blur = px;
        }
        self
    }

    pub fn spec(mut self, f: impl FnOnce(&mut InputSpec)) -> Self {
        if let Inside::Input(spec) = &mut self.inside {
            f(spec);
        }
        self
    }

    pub fn multi(self, most: usize) -> Self {
        self.spec(|s| {
            s.multi = true;
            s.most = most;
            s.ret = Return::Line;
        })
    }

    pub fn hint_color(self, c: Color) -> Self {
        self.spec(|s| s.hint_color = Some(c))
    }

    pub fn focus_now(self, on: bool) -> Self {
        self.spec(|s| s.focus = on)
    }

    pub fn keys(self, keys: Keys, ret: Return) -> Self {
        self.spec(|s| {
            s.keys = keys;
            s.ret = ret;
        })
    }

    pub fn secure(self) -> Self {
        self.spec(|s| s.secure = true)
    }

    pub fn scrolls(mut self, f: impl FnOnce(&mut ScrollSpec)) -> Self {
        if let Inside::Scroll(spec) = &mut self.inside {
            f(spec);
            self.style.overflow = match spec.axis {
                Axis::Down => taffy::Point { x: Overflow::Hidden, y: Overflow::Scroll },
                Axis::Across => taffy::Point { x: Overflow::Scroll, y: Overflow::Hidden },
                Axis::Both => taffy::Point { x: Overflow::Scroll, y: Overflow::Scroll },
            };
        }
        self
    }

    pub fn across(self) -> Self {
        self.scrolls(|s| {
            s.axis = Axis::Across;
            s.bars = false;
        })
    }

    pub fn starts_at_end(self) -> Self {
        self.scrolls(|s| s.end = true)
    }

    pub fn key(mut self, k: impl std::hash::Hash) -> Self {
        self.key = Some(hash(k));
        self
    }

    pub fn say(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.value = value.into();
        self
    }

    pub fn flag(mut self, flag: u32) -> Self {
        self.flags |= flag;
        self
    }

    pub fn act(mut self, on: On, act: Act) -> Self {
        self.on.push((on, act));
        if on == On::Tap && self.role == Role::None {
            self.role = Role::Button;
        }
        self
    }

    pub fn tap<S: Screen>(self, f: impl Fn(&mut S, &mut Cx) + Send + Sync + 'static) -> Self {
        self.act(On::Tap, act(move |s: &mut S, cx, _| f(s, cx)))
    }

    pub fn go(self, to: Route) -> Self {
        self.act(On::Tap, Arc::new(move |_, cx, _| cx.open(to.clone())))
    }

    pub fn go_at(self, server: &str, to: Route) -> Self {
        let server = server.to_string();
        self.act(On::Tap, Arc::new(move |_, cx, _| cx.open_at(&server, to.clone())))
    }

    pub fn does(self, f: impl Fn(&mut Cx) + Send + Sync + 'static) -> Self {
        self.act(On::Tap, Arc::new(move |_, cx, _| f(cx)))
    }

    pub fn hold<S: Screen>(self, f: impl Fn(&mut S, &mut Cx) + Send + Sync + 'static) -> Self {
        self.act(On::Hold, act(move |s: &mut S, cx, _| f(s, cx)))
    }

    pub fn drag<S: Screen>(self, f: impl Fn(&mut S, &mut Cx, Drag) + Send + Sync + 'static) -> Self {
        self.act(On::Drag, act(move |s: &mut S, cx, said| f(s, cx, said.drag)))
    }

    pub fn pinch<S: Screen>(self, f: impl Fn(&mut S, &mut Cx, Drag) + Send + Sync + 'static) -> Self {
        self.act(On::Pinch, act(move |s: &mut S, cx, said| f(s, cx, said.drag)))
    }

    pub fn typed<S: Screen>(self, f: impl Fn(&mut S, &mut Cx, &str) + Send + Sync + 'static) -> Self {
        self.act(On::Text, act(move |s: &mut S, cx, said| f(s, cx, &said.text)))
    }

    pub fn submit<S: Screen>(self, f: impl Fn(&mut S, &mut Cx) + Send + Sync + 'static) -> Self {
        self.act(On::Submit, act(move |s: &mut S, cx, _| f(s, cx)))
    }

    pub fn focused<S: Screen>(self, f: impl Fn(&mut S, &mut Cx, bool) + Send + Sync + 'static) -> Self {
        self.act(On::Focus, act(move |s: &mut S, cx, said| f(s, cx, said.on)))
    }

    pub fn switched<S: Screen>(self, f: impl Fn(&mut S, &mut Cx, bool) + Send + Sync + 'static) -> Self {
        self.act(On::Toggle, act(move |s: &mut S, cx, said| f(s, cx, said.on)))
    }

    pub fn swipe<S: Screen>(
        mut self,
        label: impl Into<String>,
        icon: &str,
        color: Color,
        f: impl Fn(&mut S, &mut Cx) + Send + Sync + 'static,
    ) -> Self {
        let n = self.swipes.len() as u8;
        self.swipes.push(Swipe { label: label.into(), color, icon: shape::icon(icon) });
        self.act(On::Swipe(n), act(move |s: &mut S, cx, _| f(s, cx)))
    }

    pub fn also(mut self, label: impl Into<String>, f: Act) -> Self {
        let n = self.more.len() as u8;
        self.more.push(label.into());
        self.act(On::More(n), f)
    }

    pub fn child(mut self, kid: impl Into<Node>) -> Self {
        self.kids.push(kid.into());
        self
    }

    pub fn kids(mut self, kids: impl IntoIterator<Item = Node>) -> Self {
        self.kids.extend(kids);
        self
    }

    pub fn when(self, yes: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if yes { f(self) } else { self }
    }

    pub fn maybe<T>(self, some: Option<T>, f: impl FnOnce(Self, T) -> Self) -> Self {
        match some {
            Some(v) => f(self, v),
            None => self,
        }
    }
}

impl From<&str> for Node {
    fn from(t: &str) -> Self {
        text(t)
    }
}

impl From<String> for Node {
    fn from(t: String) -> Self {
        text(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_grows_gently_with_the_phone() {
        assert_eq!(text_grow(0.), 1.);
        assert_eq!(text_grow(1.), 1.);
        assert_eq!(text_grow(0.5), 0.9);
        assert_eq!(text_grow(1.15), 1.15);
        assert_eq!(text_grow(3.), 1.3);
    }

    #[test]
    fn nothing_changes_at_normal_size() {
        let f = Font { size: Some(15.), line: Some(21.), track: Some(-0.2), weight: Some(500), grow: Some(1.), bold: Some(false), ..Default::default() };
        let s = f.shown();
        assert_eq!((s.size, s.line, s.track, s.weight), (f.size, f.line, f.track, f.weight));
    }

    #[test]
    fn big_text_scales_size_and_line() {
        let f = Font { size: Some(15.), line: Some(21.), track: Some(-0.2), grow: Some(1.3), ..Default::default() };
        let s = f.shown();
        assert!((s.size.unwrap() - 19.5).abs() < 1e-4);
        assert_eq!(s.line, Some(27.));
        let kept = Font { grow: Some(1.), ..Default::default() }.over(&f).shown();
        assert_eq!(kept.size, Some(15.));
    }

    #[test]
    fn a_drawing_keeps_its_own_size_and_weight() {
        let phone = Font { size: Some(15.), line: Some(21.), weight: Some(400), grow: Some(1.3), bold: Some(true), ..Default::default() };
        let kept = div().keep_look().font.over(&phone).shown();
        assert_eq!((kept.size, kept.line, kept.weight), (phone.size, phone.line, phone.weight));
        let rows = div().keep_size().font.over(&phone).shown();
        assert_eq!((rows.size, rows.weight), (phone.size, Some(500)));
    }

    #[test]
    fn bold_text_raises_each_weight_one_step() {
        let face = |weight: u16, mono: bool| Font { weight: Some(weight), mono: Some(mono), bold: Some(true), ..Default::default() }.shown().face();
        assert_eq!(face(400, false), Face::Medium);
        assert_eq!(face(500, false), Face::SemiBold);
        assert_eq!(face(600, false), Face::Bold);
        assert_eq!(face(700, false), Face::Bold);
        assert_eq!(face(400, true), Face::MonoMedium);
        assert_eq!(Font { bold: Some(true), ..Default::default() }.shown().face(), Face::Medium);
    }
}
