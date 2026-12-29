//! What the fields and lists of the inspector are called, and how a number is read from a layer and written to it.

use vouy_design_core::doc::*;
use vouy_design_core::ops::Placement;

use super::design::precise::{grid_color, set_grid_color};
use super::{Exact, FxProp, color_in, effect_color};
use crate::canvas::number;
use crate::overlays::picker::Target;
use crate::panels::right::{Part, PartKey};

/// Names one text field. The field exists as long as its value is on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    DocName,
    LayerName,
    Path,
    /// The search field of the font list.
    Search,
    /// The search fields of the command palette, the layer list and the assets.
    Palette,
    LayerSearch,
    AssetSearch,
    /// The search field of the start screen.
    HomeSearch,
    /// The search field of the Design tab.
    PanelSearch,
    /// Variables: a value, a name, and the search fields of the table and of the menu of a field.
    VarValue,
    VarName,
    StyleName,
    VarSearch,
    BindSearch,
    FindText,
    FindWith,
    RenameFind,
    RenameTo,
    RenameStart,
    ArrowLabel,
    /// The name of a version that is kept.
    VersionName,
    /// An invite code to join with.
    LiveCode,
    /// The answer in an open thread, or a new comment.
    Reply,
    EditComment,
    Author,
    /// The AI bar: what is asked for, the title of the chat and the search for a model.
    AiText,
    AiTitle,
    ModelSearch,
    PickerHex,
    PickerAlpha,
    /// The size and the suffix of one export setting.
    ExportSize(u8),
    ExportSuffix(u8),
    Hex(Target),
    Num(Prop),
    Proto(super::prototype::Text),
    /// The text fields of the Website mode.
    Site(crate::site::SiteText),
    /// The same as `Num`, in the bar above the selection.
    Bar(Prop),
    Exact(Exact),
    /// The text fields of components and instances.
    Part(PartKey),
}

impl Key {
    pub fn prop(self) -> Option<Prop> {
        match self {
            Key::Num(prop) | Key::Bar(prop) => Some(prop),
            _ => None,
        }
    }

    /// What a screen reader calls the field, unless the row that shows it says more.
    pub fn name(self) -> &'static str {
        use super::prototype::Text;
        match self {
            Key::DocName => "Name of the design",
            Key::LayerName => "Name of the layer",
            Key::Path => "Path",
            Key::VarValue => "Value of the variable",
            Key::VarName => "Name",
            Key::StyleName => "Name of the style",
            Key::FindText | Key::RenameFind => "Find",
            Key::FindWith => "Replace with",
            Key::RenameTo => "New name",
            Key::RenameStart => "First number",
            Key::ArrowLabel => "Words in the middle of the arrow",
            Key::VersionName => "Name of the version",
            Key::LiveCode => "Invite code",
            Key::Reply => "Comment",
            Key::EditComment => "Text of the comment",
            Key::AiText => "What the agents should do",
            Key::AiTitle => "Title of the chat",
            Key::ModelSearch => "Search models",
            Key::Author => "Your name",
            Key::PickerHex | Key::Hex(_) => "Color",
            Key::PickerAlpha => "Opacity",
            Key::ExportSize(_) => "Size",
            Key::ExportSuffix(_) => "Suffix",
            Key::Num(Prop::Motion(crate::motion::Num::Length)) => "Length of the timeline",
            Key::Num(prop) | Key::Bar(prop) => match prop {
                Prop::W => "Width",
                Prop::H => "Height",
                Prop::Opacity | Prop::PaintOpacity(_) => "Opacity",
                Prop::Radius | Prop::Corner(_) => "Corner radius",
                Prop::FontSize => "Text size",
                Prop::StrokeWeight => "Stroke width",
                Prop::ParagraphSpacing => "Space between paragraphs",
                _ => "Number",
            },
            Key::Proto(text) => match text {
                Text::Url(_) => "Address",
                Text::Value(_) => "Value",
                Text::Test(..) => "Condition",
                Text::Curve => "Curve",
                Text::Flow(_) => "Name of the flow",
            },
            Key::Site(text) => text.name(),
            Key::Exact(exact) => match exact {
                super::exact::Exact::PointX => "X of the point",
                super::exact::Exact::PointY => "Y of the point",
                super::exact::Exact::PointRadius => "Radius of the point",
                super::exact::Exact::GapX => "Gap across",
                super::exact::Exact::GapY => "Gap down",
                super::exact::Exact::Factor => "Scale",
                super::exact::Exact::MaxLines => "Most lines",
                super::exact::Exact::Across => "Copies side by side",
                super::exact::Exact::Down => "Lines of copies",
                super::exact::Exact::GridCount(_) => "Count",
                super::exact::Exact::GridGutter(_) => "Gutter",
                super::exact::Exact::GridMargin(_) => "Margin",
                super::exact::Exact::GridSize(_) => "Grid size",
            },
            Key::Part(part) => match part {
                PartKey::Text(_) => "Text",
                PartKey::Variant(_) | PartKey::Option(..) => "Value of the variant",
                PartKey::Name(_) => "Name of the property",
                PartKey::Default(_) => "Default",
                PartKey::Description => "Description",
                PartKey::Link => "Link",
                PartKey::Find => "Search components",
            },
            Key::Search | Key::Palette | Key::LayerSearch | Key::AssetSearch | Key::HomeSearch | Key::VarSearch | Key::BindSearch => "Search",
            Key::PanelSearch => "Search the properties",
        }
    }

    /// Fields that look for something. They never change the document.
    pub fn searches(self) -> bool {
        matches!(
            self,
            Key::Path | Key::Search | Key::Palette | Key::LayerSearch | Key::AssetSearch | Key::HomeSearch | Key::PanelSearch | Key::Part(PartKey::Find)
        ) || self.drafts()
    }
}

/// A property that is one number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Prop {
    X,
    Y,
    W,
    H,
    Rotation,
    Opacity,
    Radius,
    Corner(u8),
    Points,
    Depth,
    Gap,
    RowGap,
    PadX,
    PadY,
    Pad(u8),
    MinW,
    MaxW,
    MinH,
    MaxH,
    FontSize,
    LineHeight,
    LetterSpacing,
    ParagraphSpacing,
    StrokeWeight,
    Dash,
    PaintOpacity(Target),
    ShadowX(u8),
    ShadowY(u8),
    Blur(u8),
    Spread(u8),
    /// A number of the prototype, which does not belong to the look of a layer.
    Proto(super::prototype::Num),
    /// A number of the Animate mode.
    Motion(crate::motion::Num),
    /// Effects, stroke details and pictures, see fx.rs.
    Fx(FxProp),
}

/// A list the inspector opens to choose one value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Choice {
    Font,
    Weight,
    Blend,
    SizeX,
    SizeY,
    PinX,
    PinY,
    StrokeAlign,
    Case,
    AddEffect,
    StartMark,
    EndMark,
    /// The mark of an arrow at its start, or else at its end.
    ArrowMark(bool),
    /// The blend mode of the noise at this place of the effect list.
    NoiseBlend(u8),
    Style(StyleProperty),
    GridKind(u8),
    Features,
    /// The lists of components, see `design/component.rs`.
    Part(Part),
    Proto(super::prototype::Pick),
    Motion(crate::motion::Pick),
    Site(crate::site::SitePick),
    ExportFormat(u8),
    ExportSize(u8),
}

impl Choice {
    pub fn width(self) -> f32 {
        match self {
            Choice::Font => 240.,
            Choice::Style(_) | Choice::Proto(_) | Choice::Motion(_) | Choice::Site(_) => 220.,
            Choice::Features => 270.,
            Choice::Part(part) => part.width(),
            Choice::ExportFormat(_) | Choice::ExportSize(_) => 120.,
            _ => 170.,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Common<T> {
    None,
    One(T),
    Mixed,
}

impl<T> Common<T> {
    pub fn one(self) -> Option<T> {
        match self {
            Common::One(v) => Some(v),
            _ => None,
        }
    }

    pub fn any(&self) -> bool {
        !matches!(self, Common::None)
    }
}

pub const WEIGHTS: [(u16, &str); 9] = [
    (100, "Thin"),
    (200, "Extra light"),
    (300, "Light"),
    (400, "Regular"),
    (500, "Medium"),
    (600, "Semibold"),
    (700, "Bold"),
    (800, "Extra bold"),
    (900, "Black"),
];

pub const BLENDS: [(BlendMode, &str); 17] = [
    (BlendMode::PassThrough, "Normal"),
    (BlendMode::Darken, "Darken"),
    (BlendMode::Multiply, "Multiply"),
    (BlendMode::ColorBurn, "Color burn"),
    (BlendMode::Lighten, "Lighten"),
    (BlendMode::Screen, "Screen"),
    (BlendMode::ColorDodge, "Color dodge"),
    (BlendMode::Overlay, "Overlay"),
    (BlendMode::SoftLight, "Soft light"),
    (BlendMode::HardLight, "Hard light"),
    (BlendMode::Difference, "Difference"),
    (BlendMode::Exclusion, "Exclusion"),
    (BlendMode::Hue, "Hue"),
    (BlendMode::Saturation, "Saturation"),
    (BlendMode::Color, "Color"),
    (BlendMode::Luminosity, "Luminosity"),
    (BlendMode::Normal, "Normal, isolated"),
];

pub const PINS: [(Constraint, &str, &str); 5] = [
    (Constraint::Min, "Left", "Top"),
    (Constraint::Max, "Right", "Bottom"),
    (Constraint::Center, "Center", "Center"),
    (Constraint::Stretch, "Left and right", "Top and bottom"),
    (Constraint::Scale, "Scale", "Scale"),
];

pub const SIZINGS: [(Sizing, &str); 3] = [(Sizing::Fixed, "Fixed"), (Sizing::Hug, "Hug contents"), (Sizing::Fill, "Fill container")];
pub const STROKE_ALIGNS: [(StrokeAlign, &str); 3] = [(StrokeAlign::Inside, "Inside"), (StrokeAlign::Center, "Center"), (StrokeAlign::Outside, "Outside")];
pub const CASES: [(TextCase, &str); 5] = [
    (TextCase::Original, "As typed"),
    (TextCase::Upper, "Upper case"),
    (TextCase::Lower, "Lower case"),
    (TextCase::Title, "Title case"),
    (TextCase::SmallCaps, "Small caps"),
];

pub fn name_of<T: PartialEq + Copy>(list: &[(T, &'static str)], value: Common<T>) -> &'static str {
    match value {
        Common::One(v) => list.iter().find(|(x, _)| *x == v).map(|(_, n)| *n).unwrap_or("Other"),
        Common::Mixed => "Mixed",
        Common::None => "",
    }
}

/// The paints a target points at. The colour of text lives in its style.
pub fn paints(node: &Node, stroke: bool) -> &Vec<Paint> {
    match &node.kind {
        NodeKind::Text(t) if !stroke => &t.style.fills,
        _ if stroke => &node.stroke.paints,
        _ => &node.fills,
    }
}

/// Changes the paints of a layer. Runs of text take over the new paints.
pub fn edit_paints(node: &mut Node, stroke: bool, f: impl FnOnce(&mut Vec<Paint>)) {
    match &mut node.kind {
        NodeKind::Text(t) if !stroke => {
            f(&mut t.style.fills);
            t.runs.iter_mut().for_each(|r| r.style.fills = t.style.fills.clone());
        }
        _ => f(if stroke { &mut node.stroke.paints } else { &mut node.fills }),
    }
}

pub fn shadow(effect: &Effect) -> Option<(Color, Vec2, f32, f32)> {
    match effect {
        Effect::DropShadow { color, offset, radius, spread, .. } | Effect::InnerShadow { color, offset, radius, spread, .. } => {
            Some((*color, *offset, *radius, *spread))
        }
        _ => None,
    }
}

pub fn blur(effect: &Effect) -> Option<f32> {
    match effect {
        Effect::LayerBlur { radius, .. } | Effect::BackgroundBlur { radius, .. } => Some(*radius),
        e => shadow(e).map(|s| s.2),
    }
}

impl Prop {
    pub fn read(self, node: &Node) -> Option<f32> {
        let text = match &node.kind {
            NodeKind::Text(t) => Some(&t.style),
            _ => None,
        };
        let layout = node.kind.frame_props().and_then(|f| f.auto_layout);
        match self {
            Prop::Fx(p) => p.read(node),
            Prop::X | Prop::Y | Prop::W | Prop::H | Prop::Rotation | Prop::Proto(_) | Prop::Motion(_) => None,
            Prop::Opacity => Some(node.opacity * 100.),
            Prop::Radius => Some(node.corner_radii).filter(|r| r.iter().all(|v| *v == r[0])).map(|r| r[0]),
            Prop::Corner(i) => Some(node.corner_radii[i as usize]),
            Prop::Points => match node.kind {
                NodeKind::Polygon { count } | NodeKind::Star { count, .. } => Some(count as f32),
                _ => None,
            },
            Prop::Depth => match node.kind {
                NodeKind::Star { inner_ratio, .. } => Some(inner_ratio * 100.),
                _ => None,
            },
            Prop::Gap => layout.map(|l| l.item_spacing),
            Prop::RowGap => layout.map(|l| l.counter_spacing),
            Prop::PadX => layout.filter(|l| l.padding[1] == l.padding[3]).map(|l| l.padding[3]),
            Prop::PadY => layout.filter(|l| l.padding[0] == l.padding[2]).map(|l| l.padding[0]),
            Prop::Pad(i) => layout.map(|l| l.padding[i as usize]),
            Prop::MinW => node.layout_child.min_w,
            Prop::MaxW => node.layout_child.max_w,
            Prop::MinH => node.layout_child.min_h,
            Prop::MaxH => node.layout_child.max_h,
            Prop::FontSize => text.map(|s| s.font_size),
            Prop::LineHeight => text.and_then(|s| match s.line_height {
                LineHeight::Auto => None,
                LineHeight::Pixels(v) => Some(v),
                LineHeight::Percent(v) => Some(v),
            }),
            Prop::LetterSpacing => text.map(|s| s.letter_spacing),
            Prop::ParagraphSpacing => text.map(|s| s.paragraph_spacing),
            Prop::StrokeWeight => Some(node.stroke.weight),
            Prop::Dash => Some(node.stroke.dashes.first().copied().unwrap_or(0.)),
            Prop::PaintOpacity(target) => match target {
                Target::Fill(i) => paints(node, false).get(i as usize).map(|p| p.opacity * alpha(p) * 100.),
                Target::Stroke(i) => paints(node, true).get(i as usize).map(|p| p.opacity * alpha(p) * 100.),
                Target::Effect(i) => color_in(node, i, false).map(|c| c.a * 100.),
                Target::Second(i) => color_in(node, i, true).map(|c| c.a * 100.),
                Target::Grid(i) => node.kind.frame_props()?.grids.get(i as usize).map(|g| grid_color(g).a * 100.),
                Target::Page | Target::Variable | Target::Screen | Target::Veil(_) => None,
            },
            Prop::ShadowX(i) => node.effects.get(i as usize).and_then(shadow).map(|s| s.1.x),
            Prop::ShadowY(i) => node.effects.get(i as usize).and_then(shadow).map(|s| s.1.y),
            Prop::Blur(i) => node.effects.get(i as usize).and_then(blur),
            Prop::Spread(i) => node.effects.get(i as usize).and_then(shadow).map(|s| s.3),
        }
    }

    pub fn write(self, node: &mut Node, v: f32) {
        let size = v.max(0.);
        match self {
            Prop::Fx(p) => p.write(node, v),
            Prop::X | Prop::Y | Prop::W | Prop::H | Prop::Rotation | Prop::Proto(_) | Prop::Motion(_) => {}
            Prop::Opacity => node.opacity = (v / 100.).clamp(0., 1.),
            Prop::Radius => node.corner_radii = [size; 4],
            Prop::Corner(i) => node.corner_radii[i as usize] = size,
            Prop::Points => {
                if let NodeKind::Polygon { count } | NodeKind::Star { count, .. } = &mut node.kind {
                    *count = v.round().clamp(3., 60.) as u32;
                }
            }
            Prop::Depth => {
                if let NodeKind::Star { inner_ratio, .. } = &mut node.kind {
                    *inner_ratio = (v / 100.).clamp(0.01, 1.);
                }
            }
            Prop::Gap | Prop::RowGap | Prop::PadX | Prop::PadY | Prop::Pad(_) => {
                let Some(l) = node.kind.frame_props_mut().and_then(|f| f.auto_layout.as_mut()) else { return };
                match self {
                    Prop::Gap => l.item_spacing = v,
                    Prop::RowGap => l.counter_spacing = size,
                    Prop::PadX => (l.padding[1], l.padding[3]) = (size, size),
                    Prop::PadY => (l.padding[0], l.padding[2]) = (size, size),
                    Prop::Pad(i) => l.padding[i as usize] = size,
                    _ => {}
                }
            }
            Prop::MinW => node.layout_child.min_w = (v > 0.).then_some(v),
            Prop::MaxW => node.layout_child.max_w = (v > 0.).then_some(v),
            Prop::MinH => node.layout_child.min_h = (v > 0.).then_some(v),
            Prop::MaxH => node.layout_child.max_h = (v > 0.).then_some(v),
            Prop::FontSize | Prop::LineHeight | Prop::LetterSpacing | Prop::ParagraphSpacing => {
                if let NodeKind::Text(t) = &mut node.kind {
                    self.write_style(&mut t.style, v);
                    t.runs.iter_mut().for_each(|r| self.write_style(&mut r.style, v));
                }
            }
            Prop::StrokeWeight => {
                node.stroke.weight = size;
                node.stroke.side_weights = None;
            }
            Prop::Dash => match &mut node.stroke.dashes {
                d if size <= 0. => d.clear(),
                d if d.len() > 1 => d[0] = size,
                d => *d = vec![size, size],
            },
            Prop::PaintOpacity(target) => {
                let a = (v / 100.).clamp(0., 1.);
                let (stroke, i) = match target {
                    Target::Fill(i) => (false, i),
                    Target::Stroke(i) => (true, i),
                    Target::Effect(i) | Target::Second(i) => {
                        if let Some(color) = node.effects.get_mut(i as usize).and_then(|e| effect_color(e, matches!(target, Target::Second(_)))) {
                            color.a = a;
                        }
                        return;
                    }
                    Target::Grid(i) => {
                        if let Some(grid) = node.kind.frame_props_mut().and_then(|f| f.grids.get_mut(i as usize)) {
                            set_grid_color(grid, grid_color(grid).with_alpha(a));
                        }
                        return;
                    }
                    Target::Page | Target::Variable | Target::Screen | Target::Veil(_) => return,
                };
                edit_paints(node, stroke, |list| {
                    if let Some(paint) = list.get_mut(i as usize) {
                        match &mut paint.kind {
                            PaintKind::Solid(c) => {
                                c.a = a;
                                paint.opacity = 1.;
                            }
                            _ => paint.opacity = a,
                        }
                    }
                });
            }
            Prop::ShadowX(i) | Prop::ShadowY(i) | Prop::Blur(i) | Prop::Spread(i) => match node.effects.get_mut(i as usize) {
                Some(Effect::DropShadow { offset, radius, spread, .. } | Effect::InnerShadow { offset, radius, spread, .. }) => match self {
                    Prop::ShadowX(_) => offset.x = v,
                    Prop::ShadowY(_) => offset.y = v,
                    Prop::Blur(_) => *radius = size.min(MAX_BLUR),
                    _ => *spread = v,
                },
                Some(Effect::LayerBlur { radius, .. } | Effect::BackgroundBlur { radius, .. }) if matches!(self, Prop::Blur(_)) => *radius = size.min(MAX_BLUR),
                _ => {}
            },
        }
    }

    pub fn read_style(self, s: &TextStyle) -> Option<f32> {
        match (self, s.line_height) {
            (Prop::FontSize, _) => Some(s.font_size),
            (Prop::LetterSpacing, _) => Some(s.letter_spacing),
            (Prop::LineHeight, LineHeight::Pixels(v) | LineHeight::Percent(v)) => Some(v),
            _ => None,
        }
    }

    pub fn write_style(self, s: &mut TextStyle, v: f32) {
        match self {
            Prop::FontSize => s.font_size = v.clamp(1., 2000.),
            Prop::LineHeight => {
                s.line_height = match (v > 0., s.line_height) {
                    (false, _) => LineHeight::Auto,
                    (_, LineHeight::Percent(_)) => LineHeight::Percent(v),
                    _ => LineHeight::Pixels(v),
                }
            }
            Prop::LetterSpacing => s.letter_spacing = v.clamp(-1000., 1000.),
            Prop::ParagraphSpacing => s.paragraph_spacing = v.clamp(0., 10_000.),
            _ => {}
        }
    }

    pub fn placement(self, v: f32) -> Option<Placement> {
        let none = Placement::default();
        Some(match self {
            Prop::X => Placement { x: Some(v), ..none },
            Prop::Y => Placement { y: Some(v), ..none },
            Prop::W => Placement { w: Some(v.max(1.)), ..none },
            Prop::H => Placement { h: Some(v.max(1.)), ..none },
            Prop::Rotation => Placement { rotation: Some(v), ..none },
            _ => return None,
        })
    }

    pub fn unit(self) -> &'static str {
        match self {
            Prop::Opacity | Prop::PaintOpacity(_) | Prop::Depth => "%",
            Prop::Rotation => "°",
            Prop::Proto(num) => num.unit(),
            Prop::Motion(num) => num.unit(),
            Prop::Fx(p) => p.unit(),
            _ => "",
        }
    }

    /// Fields that mean something when left empty.
    pub fn may_be_empty(self) -> bool {
        matches!(self, Prop::MinW | Prop::MaxW | Prop::MinH | Prop::MaxH | Prop::LineHeight)
    }
}

pub fn alpha(p: &Paint) -> f32 {
    match &p.kind {
        PaintKind::Solid(c) => c.a,
        _ => 1.,
    }
}

/// Numbers in fields go up to this size, either way.
const MOST: f32 = 1_000_000.;

/// Reads a number, or a sum such as `120+16`, `100*2+1` or `50%`.
pub fn parse(text: &str) -> Option<f32> {
    let text: String = text.replace(',', ".").chars().filter(|c| !c.is_whitespace() && !matches!(c, '%' | '°')).collect();
    let text = text.trim_end_matches("px");
    let one = |s: &str| -> Option<f64> {
        let v = s.parse::<f64>().ok()?;
        (v.is_finite() && (v.abs() <= f32::MAX as f64 || !s.contains(['e', 'E']))).then_some(v)
    };
    let (mut sum, mut last, mut op, mut from) = (0., None::<f64>, '+', 0);
    let mut before = None;
    for (i, c) in text.char_indices().chain([(text.len(), '+')]) {
        let ends = i == text.len() || (matches!(c, '+' | '-' | '*' | '/' | 'x') && before.is_some_and(|b: char| b.is_ascii_digit() || b == '.'));
        before = Some(c);
        if !ends {
            continue;
        }
        let v = one(&text[from..i])?;
        match op {
            '*' | 'x' => last = last.map(|l| l * v),
            '/' => last = last.map(|l| l / v),
            _ => {
                sum += last.unwrap_or(0.);
                last = Some(if op == '-' { -v } else { v });
            }
        }
        (op, from) = (c, i + c.len_utf8());
    }
    let v = sum + last?;
    v.is_finite().then(|| (v as f32).clamp(-MOST, MOST))
}

pub fn place_index(prop: Prop) -> usize {
    match prop {
        Prop::X => 0,
        Prop::Y => 1,
        Prop::W => 2,
        Prop::H => 3,
        _ => 4,
    }
}

pub fn shown(value: Common<f32>, prop: Prop) -> String {
    match value {
        Common::One(v) if prop.unit() == "%" => number(v.round()),
        Common::One(v) => number(v),
        Common::Mixed => "Mixed".into(),
        Common::None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_short_sums_are_read() {
        assert_eq!(parse("12"), Some(12.));
        assert_eq!(parse(" 12,5 px "), Some(12.5));
        assert_eq!(parse("-8"), Some(-8.));
        assert_eq!(parse("120+16"), Some(136.));
        assert_eq!(parse("300 / 2"), Some(150.));
        assert_eq!(parse("10--5"), Some(15.));
        assert_eq!(parse("50%"), Some(50.));
        assert_eq!(parse("1/0"), None);
        assert_eq!(parse("abc"), None);
        assert_eq!(parse(""), None);
        assert_eq!(parse("9e99"), None);
        assert_eq!(parse("é+1"), None);
    }

    #[test]
    fn every_number_can_be_written_and_read_back() {
        let mut n = Node::rectangle(NodeId(1), vouy_design_core::doc::Rect::new(0., 0., 10., 10.));
        n.effects.push(crate::panels::right::design::effects::new_effect(0));
        n.stroke.paints.push(Paint::solid(Color::BLACK));
        let props =
            [Prop::Opacity, Prop::Radius, Prop::Corner(2), Prop::StrokeWeight, Prop::Dash, Prop::ShadowX(0), Prop::ShadowY(0), Prop::Blur(0), Prop::Spread(0)];
        for p in props.into_iter().chain([Prop::PaintOpacity(Target::Fill(0)), Prop::PaintOpacity(Target::Stroke(0)), Prop::PaintOpacity(Target::Effect(0))]) {
            p.write(&mut n, 37.);
            assert!((p.read(&n).unwrap() - 37.).abs() < 0.01, "{p:?}");
        }
        let mut frame = Node::frame(NodeId(2), vouy_design_core::doc::Rect::new(0., 0., 10., 10.));
        frame.kind.frame_props_mut().unwrap().auto_layout = Some(AutoLayout::default());
        for p in [Prop::Gap, Prop::RowGap, Prop::PadX, Prop::PadY, Prop::Pad(1), Prop::MinW, Prop::MaxH] {
            p.write(&mut frame, 9.);
            assert_eq!(p.read(&frame), Some(9.), "{p:?}");
        }
    }
}
