use core_model::config::ThemeChoice;
use core_model::projects::Tint;
use eframe::egui;
use egui::epaint::Shadow;
use egui::style::{ScrollStyle, Selection, WidgetVisuals};
use egui::{Color32, CornerRadius, Margin, Painter, Rect, Shape, Stroke, StrokeKind, TextStyle, vec2};
use std::cell::Cell;

/// The colors of the interface. Both themes are tables that were measured, so
/// that text can be read on every surface it lies on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub dark: bool,
    /// The sheet a page lies on.
    pub canvas: Color32,
    /// The window around the sheet: rail, sidebar and tabs.
    pub sidebar: Color32,
    /// Under the pointer.
    pub hover: Color32,
    /// Held down.
    pub press: Color32,
    /// The place a person is in, on the window, and a button that is on.
    pub selected: Color32,
    /// The highlighted row of something raised.
    pub chosen: Color32,
    /// The chosen row in a list on the sheet, and keycaps.
    pub picked: Color32,
    pub card: Color32,
    pub field: Color32,
    /// Anything raised: menus, dialogs, buttons with an edge.
    pub menu: Color32,
    pub code: Color32,
    /// The ground of segments, and the one that is on.
    pub track: Color32,
    pub seg_on: Color32,
    /// Dividers and the outline of the sheet.
    pub line: Color32,
    /// The outline of buttons, chips and raised things.
    pub line_strong: Color32,
    pub text: Color32,
    pub soft: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub selection: Color32,
    /// One main button, today, now, the ring of the keyboard, the drop place
    /// and what is switched on. Nothing else.
    pub accent: Color32,
    pub on_accent: Color32,
    /// Behind the place where something can be dropped.
    pub accent_wash: Color32,
    /// Words in the accent: links, the time of now, the drop place.
    pub accent_text: Color32,
    pub strong: Color32,
    pub on_strong: Color32,
    pub link: Color32,
    pub good: Color32,
    /// A ticked box. Its check has the color of the sheet.
    pub good_fill: Color32,
    pub warn: Color32,
    pub danger: Color32,
    /// Anything an agent did.
    pub agent: Color32,
    pub scrim: Color32,
    pub shadow: Color32,
    /// Hours that are not for work, and weekends.
    pub night: Color32,
    /// A column of a board, a card on it and the edge of that card.
    pub lane: Color32,
    pub lane_card: Color32,
    pub lane_edge: Color32,
    /// The ground of a canvas, and its grid.
    pub board: Color32,
    pub dots: Color32,
    /// The outline of checkboxes and fields. Never text.
    pub box_line: Color32,
    /// The track of a switch that is off.
    pub toggle_off: Color32,
    pub tip: Color32,
    pub tip_text: Color32,
}

/// How one tint looks in a theme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tinted {
    /// Dots, bars and lines.
    pub solid: Color32,
    /// Text on the paper or the wash.
    pub text: Color32,
    /// The quiet fill of what is over.
    pub wash: Color32,
    /// The fill of what is to come, and of what a person made.
    pub paper: Color32,
}

/// The fill and the text of a mark behind a word.
pub type Marked = (Color32, Color32);

/// Solid, paper, wash and text, in the order of `Tint::ALL`.
const TINTS_LIGHT: [[u32; 4]; 9] = [
    [0x71717a, 0xe9e9ed, 0xf5f5f7, 0x2c2c32],
    [0xd3453d, 0xfbe1de, 0xfdf2f1, 0x7a1d17],
    [0xd4611e, 0xfce4d3, 0xfef3eb, 0x76320a],
    [0xa87b0a, 0xfaedbe, 0xfdf8e6, 0x584000],
    [0x2f8f5b, 0xdaf0e1, 0xeff8f2, 0x14502c],
    [0x17857f, 0xd4efec, 0xecf8f7, 0x0b4b48],
    [0x3b74db, 0xdee9fc, 0xf0f5fe, 0x1b3f82],
    [0x7c5bd0, 0xe8e2fb, 0xf5f2fd, 0x43298a],
    [0xcb4780, 0xfae0eb, 0xfdf1f6, 0x7a1c4a],
];
const TINTS_DARK: [[u32; 4]; 9] = [
    [0xa1a1aa, 0x303036, 0x1f1f23, 0xe6e6ea],
    [0xf0776e, 0x4a2623, 0x2a1c1c, 0xffdad6],
    [0xf59354, 0x4a2e1d, 0x2a1f19, 0xffe1ce],
    [0xe0b84c, 0x423618, 0x272318, 0xfbe9b7],
    [0x6cc58a, 0x203f2c, 0x192520, 0xcff3da],
    [0x56c2b8, 0x1c3e3b, 0x172525, 0xcaf1ed],
    [0x7ca8f5, 0x24395f, 0x1a2334, 0xdae7ff],
    [0xab93f0, 0x392f60, 0x231f36, 0xe7e0ff],
    [0xef86ae, 0x4a2739, 0x2a1c24, 0xffdde9],
];
pub const fn hex(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// `color` at `percent` of its strength.
pub fn veil(color: Color32, percent: f32) -> Color32 {
    let alpha = (percent * 2.55).round() as u8;
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

/// The color that is `t` of the way from `a` to `b`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let one = |a: u8, b: u8| egui::lerp(f32::from(a)..=f32::from(b), t).round() as u8;
    Color32::from_rgba_premultiplied(one(a.r(), b.r()), one(a.g(), b.g()), one(a.b(), b.b()), one(a.a(), b.a()))
}

impl Theme {
    pub fn light() -> Self {
        let (white, ink, grey) = (hex(0xffffff), hex(0x18181b), hex(0xefeff2));
        let (sunk, line, strong_line) = (hex(0xf6f6f8), hex(0xe7e7eb), hex(0xd6d6dc));
        let (accent, words, off) = (hex(0xc2440e), hex(0xa8390a), hex(0x7e7e88));
        Self {
            dark: false,
            canvas: white,
            sidebar: hex(0xf3f3f5),
            hover: hex(0xebebee),
            press: hex(0xdedee3),
            selected: hex(0xe4e4e8),
            chosen: grey,
            picked: grey,
            card: sunk,
            field: sunk,
            menu: white,
            code: sunk,
            track: grey,
            seg_on: white,
            line,
            line_strong: strong_line,
            text: ink,
            soft: hex(0x3d3d44),
            muted: hex(0x55555e),
            faint: hex(0x62626c),
            selection: hex(0xf8d9c9),
            accent,
            on_accent: white,
            accent_wash: hex(0xfcede4),
            accent_text: words,
            strong: accent,
            on_strong: white,
            link: words,
            good: hex(0x1f6f43),
            good_fill: hex(0x2b8455),
            warn: hex(0x7f4a00),
            danger: hex(0xb3261e),
            agent: hex(0x5b45b0),
            scrim: veil(ink, 24.0),
            shadow: hex(0x000000),
            night: hex(0xfafafb),
            lane: sunk,
            lane_card: white,
            lane_edge: strong_line,
            board: hex(0xf7f7f9),
            dots: hex(0xd9d9df),
            box_line: off,
            toggle_off: off,
            tip: hex(0x26262b),
            tip_text: white,
        }
    }

    pub fn dark() -> Self {
        let (ink, sheet, sunk) = (hex(0xededf0), hex(0x141416), hex(0x1b1b1e));
        let (accent, on_accent) = (hex(0xff8b4f), hex(0x231006));
        let (words, grey, off) = (hex(0xffa273), hex(0x232327), hex(0x787882));
        Self {
            dark: true,
            canvas: sheet,
            sidebar: hex(0x0c0c0e),
            hover: hex(0x1e1e22),
            press: hex(0x2c2c31),
            selected: hex(0x26262a),
            chosen: hex(0x2a2a2e),
            picked: grey,
            card: sunk,
            field: sunk,
            menu: hex(0x1d1d20),
            code: sunk,
            track: sunk,
            seg_on: hex(0x36363c),
            line: hex(0x26262a),
            line_strong: hex(0x38383e),
            text: ink,
            soft: hex(0xc8c8ce),
            muted: hex(0xa6a6af),
            faint: hex(0x96969f),
            selection: hex(0x55301f),
            accent,
            on_accent,
            accent_wash: hex(0x33201a),
            accent_text: words,
            strong: accent,
            on_strong: on_accent,
            link: words,
            good: hex(0x7fd3a0),
            good_fill: hex(0x4fae7a),
            warn: hex(0xebc06b),
            danger: hex(0xff9187),
            agent: hex(0xb5a4f2),
            scrim: veil(hex(0x000000), 55.0),
            shadow: hex(0x000000),
            night: hex(0x111113),
            lane: hex(0x18181b),
            lane_card: grey,
            lane_edge: hex(0x3e3e45),
            board: hex(0x101012),
            dots: hex(0x2c2c31),
            box_line: off,
            toggle_off: off,
            tip: hex(0xf0f0f2),
            tip_text: hex(0x18181b),
        }
    }

    pub fn tint(&self, tint: Tint) -> Tinted {
        let table = if self.dark { &TINTS_DARK } else { &TINTS_LIGHT };
        let [solid, paper, wash, text] = table[tint as usize].map(hex);
        Tinted { solid, text, wash, paper }
    }

    /// The paper and the text of a sticky note.
    pub fn sticky(&self, tint: Tint) -> Marked {
        let look = self.tint(tint);
        (look.paper, look.text)
    }

    /// Behind a word that was read as a date.
    pub fn date_mark(&self) -> Marked {
        self.sticky(Tint::Blue)
    }

    /// Behind a word that was read as a priority.
    pub fn priority_mark(&self) -> Marked {
        self.sticky(Tint::Red)
    }
}

/// How far something lies over what is under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// Resting: the chosen segment, a slot that is dragged.
    One,
    /// Floating: menus, bars, messages, a row that is dragged.
    Two,
    /// In front of everything: dialogs and the palette.
    Three,
}

/// Two shadows and an outline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lift {
    pub shadows: [Shadow; 2],
    pub edge: Stroke,
}

/// The edge of a shadow here is a straight ramp and not a bell curve. It looks
/// as soft as a blur of the same name when it is this much wider.
const RAMP: f32 = 1.7;

pub fn lift(theme: &Theme, level: Level) -> Lift {
    // Down, blur and strength of both shadows.
    let none = (0, 0.0, 0.0);
    let ([near, far], edge) = match (level, theme.dark) {
        (Level::One, false) => ([(1, 2.0, 6.0), none], theme.line),
        (Level::One, true) => ([none, none], theme.line),
        (Level::Two, false) => ([(2, 6.0, 6.0), (12, 32.0, 14.0)], theme.line_strong),
        (Level::Two, true) => ([none, (12, 36.0, 60.0)], theme.line_strong),
        (Level::Three, false) => ([(4, 10.0, 8.0), (28, 70.0, 26.0)], theme.line_strong),
        (Level::Three, true) => ([none, (30, 80.0, 60.0)], theme.line_strong),
    };
    let shadow = |(down, blur, strength): (i8, f32, f32)| Shadow {
        offset: [0, down],
        blur: (blur * RAMP).round() as u8,
        spread: 0,
        color: veil(theme.shadow, strength),
    };
    Lift { shadows: [shadow(near), shadow(far)], edge: Stroke::new(1.0, edge) }
}

/// What lies under the content of something raised: its shadows, its fill and
/// its outline.
pub fn raised(rect: Rect, radius: impl Into<CornerRadius>, fill: Color32, level: Level) -> Shape {
    let (radius, lift) = (radius.into(), lift(&theme(), level));
    let shadows = lift.shadows.iter().filter(|s| s.color != Color32::TRANSPARENT);
    // A small thing throws a small shadow: a wide one would be a block under it.
    let least = rect.width().min(rect.height());
    let fitted = shadows.map(|s| {
        let share = (least / f32::from(s.blur).max(1.0)).min(1.0);
        let scale = |v: i8| (f32::from(v) * share).round() as i8;
        let blur = f32::from(s.blur) * share;
        // A side that is almost all corner leaves a seam in the shadow, so there
        // the corners meet.
        let straight = least - 2.0 * f32::from(radius.average() as u8) - blur;
        let blur = if (0.0..12.0).contains(&straight) { (blur + straight + 1.0).min(least) } else { blur };
        Shadow { offset: s.offset.map(scale), blur: blur as u8, ..*s }
    });
    let mut shapes: Vec<Shape> = fitted.map(|s| s.as_shape(rect, radius).into()).collect();
    // The shadow must not show through the soft rim of the fill.
    shapes.push(Shape::rect_filled(rect, radius, fill));
    shapes.push(Shape::rect_stroke(rect, radius, lift.edge, StrokeKind::Outside));
    Shape::Vec(shapes)
}

/// Draws a raised surface. Nothing is drawn for what cannot be seen.
pub fn raise(painter: &Painter, rect: Rect, radius: impl Into<CornerRadius>, fill: Color32, level: Level) {
    if painter.clip_rect().intersects(rect.expand(80.0)) {
        painter.add(raised(rect, radius, fill, level));
    }
}

/// A frame that is raised. `egui::Frame` has only one shadow.
pub fn raised_frame<R>(
    ui: &mut egui::Ui,
    margin: Margin,
    radius: u8,
    level: Level,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    let slot = ui.painter().add(Shape::Noop);
    let shown = egui::Frame::new().inner_margin(margin).show(ui, add);
    ui.painter().set(slot, raised(shown.response.rect, radius, theme().menu, level));
    shown
}

thread_local! {
    static CURRENT: Cell<Theme> = Cell::new(Theme::dark());
}

/// The theme of this frame.
pub fn theme() -> Theme {
    CURRENT.get()
}

pub fn choose(ctx: &egui::Context, choice: ThemeChoice) -> Theme {
    let dark = match choice {
        ThemeChoice::Dark => true,
        ThemeChoice::Light => false,
        ThemeChoice::System => ctx.system_theme() != Some(egui::Theme::Light),
    };
    if dark { Theme::dark() } else { Theme::light() }
}

/// Makes `theme` current and restyles the parts that egui draws itself.
pub fn apply(ctx: &egui::Context, theme: Theme, still: bool) {
    CURRENT.set(theme);
    ctx.set_theme(if theme.dark { egui::Theme::Dark } else { egui::Theme::Light });
    ctx.all_styles_mut(|style| {
        use crate::fonts::{MEDIUM, REGULAR, SEMIBOLD, mono};
        style.text_styles = [
            (TextStyle::Small, REGULAR.at(12.0)),
            (TextStyle::Body, REGULAR.at(12.5)),
            (TextStyle::Button, MEDIUM.at(13.0)),
            (TextStyle::Heading, SEMIBOLD.at(17.0)),
            (TextStyle::Monospace, mono(13.5)),
        ]
        .into();
        style.animation_time = if still { 0.0 } else { 0.12 };
        style.scroll_animation =
            if still { egui::style::ScrollAnimation::none() } else { egui::style::ScrollAnimation::duration(0.16) };
        style.interaction.tooltip_delay = 0.5;
        style.interaction.selectable_labels = false;
        let spacing = &mut style.spacing;
        spacing.item_spacing = vec2(8.0, 0.0);
        spacing.button_padding = vec2(11.0, 4.0);
        spacing.interact_size = vec2(28.0, 28.0);
        spacing.menu_margin = Margin::symmetric(8, 5);
        spacing.window_margin = Margin::same(24);
        spacing.scroll = ScrollStyle {
            bar_width: 8.0,
            floating_width: 6.0,
            foreground_color: false,
            dormant_handle_opacity: 0.0,
            active_handle_opacity: 1.0,
            active_background_opacity: 0.0,
            interact_background_opacity: 0.0,
            ..ScrollStyle::floating()
        };
        spacing.scroll.fade.strength = 0.0;

        let v = &mut style.visuals;
        v.dark_mode = theme.dark;
        v.panel_fill = theme.canvas;
        // Of what egui draws with its own frame and text only the tooltips are left.
        v.window_fill = theme.tip;
        v.window_stroke = Stroke::NONE;
        v.window_corner_radius = CornerRadius::same(14);
        v.menu_corner_radius = CornerRadius::same(6);
        v.window_shadow = float_shadow(&theme, 3.0);
        v.popup_shadow = Shadow::NONE;
        v.extreme_bg_color = theme.field;
        v.text_edit_bg_color = Some(theme.field);
        v.faint_bg_color = theme.hover;
        v.weak_text_color = Some(theme.muted);
        v.hyperlink_color = theme.link;
        v.selection = Selection { bg_fill: theme.selection, stroke: Stroke::new(1.0, theme.text) };
        v.text_cursor.stroke = Stroke::new(1.5, theme.text);
        v.text_cursor.blink = false;
        let widget = |fill: Color32, text: Color32| WidgetVisuals {
            bg_fill: fill,
            weak_bg_fill: fill,
            bg_stroke: Stroke::NONE,
            corner_radius: CornerRadius::same(7),
            fg_stroke: Stroke::new(1.0, text),
            expansion: 0.0,
        };
        v.widgets.noninteractive = widget(theme.card, theme.tip_text);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, theme.line);
        v.widgets.inactive = widget(theme.line_strong, theme.soft);
        v.widgets.hovered = widget(theme.faint, theme.text);
        v.widgets.active = widget(theme.muted, theme.text);
        v.widgets.open = widget(theme.card, theme.text);
        // The bars at the sides draw this on their edge while it can be dragged.
        // The page lies over it, so that only the ends would be seen.
        (v.widgets.hovered.fg_stroke.width, v.widgets.active.fg_stroke.width) = (0.0, 0.0);
    });
    ctx.options_mut(|options| {
        options.zoom_with_keyboard = false;
        options.quit_shortcuts.clear();
    });
}

/// The larger shadow of a raised thing, for an `egui::Frame`.
pub fn float_shadow(theme: &Theme, height: f32) -> Shadow {
    lift(theme, if height > 2.0 { Level::Three } else { Level::Two }).shadows[1]
}

#[cfg(test)]
mod tests {
    use super::*;

    type Rgb = [u8; 3];

    fn luminance(c: Rgb) -> f32 {
        let f = |v: u8| {
            let v = f32::from(v) / 255.0;
            if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
    }

    fn contrast(a: Rgb, b: Rgb) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    fn rgb(c: Color32) -> Rgb {
        [c.r(), c.g(), c.b()]
    }

    #[test]
    fn an_exported_canvas_has_the_colors_of_the_app() {
        use core_model::canvas::{Board, Info, Kind, Node, svg};
        for (theme, dark) in [(Theme::light(), false), (Theme::dark(), true)] {
            for tint in Tint::ALL {
                let mut board = Board::new(Info::new("Colors"));
                let mut draft = board.edit(core_model::Actor::Human, "Fill");
                draft.put(Node::new(Kind::Sticky { text: "Sun".into() }, 0.0, 0.0).tinted(tint));
                draft.commit().unwrap();
                let drawn = svg::draw(&board, &svg::Options { dark, only: None, max_side: 800.0 });
                let look = theme.tint(tint);
                for color in [look.paper, look.text] {
                    let [r, g, b] = rgb(color);
                    let color = format!("#{r:02x}{g:02x}{b:02x}");
                    assert!(drawn.contains(&color), "{tint:?} has no {color}");
                }
            }
        }
    }

    #[test]
    fn text_can_be_read_on_every_surface() {
        for t in [Theme::dark(), Theme::light()] {
            for surface in [t.canvas, t.sidebar, t.card, t.field, t.menu, t.code, t.board] {
                let on = rgb(surface);
                assert!(contrast(rgb(t.text), on) >= 12.0);
                assert!(contrast(rgb(t.soft), on) >= 7.0);
                assert!(contrast(rgb(t.muted), on) >= 5.0);
                for c in [t.faint, t.link, t.good, t.warn, t.danger, t.agent] {
                    assert!(contrast(rgb(c), on) >= 4.5, "{c:?} on {surface:?}");
                }
            }
            assert!(contrast(rgb(t.on_accent), rgb(t.accent)) >= 4.5);
            assert!(contrast(rgb(t.on_strong), rgb(t.strong)) >= 4.5);
        }
    }

    #[test]
    fn text_can_be_read_under_the_pointer_and_when_it_is_chosen() {
        for t in [Theme::dark(), Theme::light()] {
            for surface in [t.hover, t.picked, t.chosen, t.selected, t.lane, t.lane_card] {
                let on = rgb(surface);
                assert!(contrast(rgb(t.text), on) >= 12.0, "text on {surface:?}");
                assert!(contrast(rgb(t.soft), on) >= 7.0, "soft on {surface:?}");
                for c in [t.muted, t.faint, t.link, t.accent_text, t.good, t.warn, t.danger, t.agent] {
                    assert!(contrast(rgb(c), on) >= 4.5, "{c:?} on {surface:?}");
                }
                assert!(contrast(rgb(t.accent), on) >= 3.0, "a ring on {surface:?}");
            }
        }
    }

    #[test]
    fn the_outline_of_a_box_can_be_seen_everywhere() {
        for t in [Theme::dark(), Theme::light()] {
            for surface in [t.canvas, t.sidebar, t.hover, t.picked, t.selected, t.chosen, t.lane_card] {
                assert!(contrast(rgb(t.box_line), rgb(surface)) >= 3.0, "{surface:?}");
            }
            assert!(contrast(rgb(t.canvas), rgb(t.good_fill)) >= 4.5);
            assert!(contrast(rgb(t.tip_text), rgb(t.tip)) >= 12.0);
            assert!(contrast(rgb(t.text), rgb(t.selection)) >= 7.0);
            assert!(contrast(rgb(t.accent_text), rgb(t.accent_wash)) >= 4.5);
            assert!(contrast(rgb(t.lane_edge), rgb(t.lane)) >= 1.3, "the edge of a card on its lane");
        }
    }

    #[test]
    fn tints_can_be_read_and_told_apart() {
        for t in [Theme::dark(), Theme::light()] {
            for tint in Tint::ALL {
                let look = t.tint(tint);
                assert!(contrast(rgb(look.text), rgb(look.wash)) >= 4.5, "{tint:?}");
                assert!(contrast(rgb(t.text), rgb(look.paper)) >= 7.0, "{tint:?}");
                assert!(contrast(rgb(look.solid), rgb(t.canvas)) >= 3.0, "{tint:?}");
            }
        }
    }

    #[test]
    fn a_chosen_row_can_be_read() {
        for t in [Theme::dark(), Theme::light()] {
            for surface in [t.chosen, t.picked] {
                for c in [t.text, t.soft, t.muted, t.link, t.danger] {
                    assert!(contrast(rgb(c), rgb(surface)) >= 4.45, "{c:?} on {surface:?}");
                }
                assert!(contrast(rgb(t.accent), rgb(surface)) >= 3.0, "a ring on {surface:?}");
            }
        }
    }

    #[test]
    fn words_on_paper_can_be_read() {
        for t in [Theme::dark(), Theme::light()] {
            for tint in Tint::ALL {
                let look = t.tint(tint);
                assert!(contrast(rgb(look.text), rgb(look.paper)) >= if t.dark { 6.7 } else { 6.8 }, "{tint:?}");
                let (paper, text) = t.sticky(tint);
                assert!(contrast(rgb(text), rgb(paper)) >= 6.5, "a sticky in {tint:?}");
            }
            for (fill, text) in [t.date_mark(), t.priority_mark(), (t.accent, t.on_accent)] {
                assert!(contrast(rgb(text), rgb(fill)) >= 4.5, "{text:?} on {fill:?}");
            }
        }
    }

    #[test]
    fn what_is_higher_has_the_larger_shadow() {
        for t in [Theme::dark(), Theme::light()] {
            let [one, two, three] = [Level::One, Level::Two, Level::Three].map(|level| lift(&t, level));
            assert!(one.shadows[0].blur < two.shadows[1].blur && two.shadows[1].blur < three.shadows[1].blur);
            assert_eq!([one, two, three].map(|l| l.edge.color), [t.line, t.line_strong, t.line_strong]);
            assert_eq!(float_shadow(&t, 1.0), two.shadows[1]);
        }
    }
}
