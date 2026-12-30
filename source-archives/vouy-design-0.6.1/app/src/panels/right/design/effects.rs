//! Shadows, blurs, glass, noise and texture: the list of effects and the controls of each.

use std::cell::RefCell;
use std::collections::HashSet;
use std::ops::RangeInclusive;
use std::rc::Rc;

use gpui::{AnyElement, Bounds, Context, MouseButton, MouseDownEvent, Pixels, Point, SharedString, Window, canvas, div, prelude::*, px};
use vouy_design_core::doc::*;
use vouy_design_core::ops::GRAIN_PRESETS;

use crate::overlays::menus::Menu;
use crate::overlays::picker::Target;
use crate::panels::right::*;
use crate::theme::{MARK, Theme};
use crate::ui::{self, LINE, Step, Tips, row, section};
use crate::workspace::Workspace;

/// What the panel remembers about the effect list.
#[derive(Default)]
pub struct EffectList {
    /// Effects whose controls are folded away.
    folded: HashSet<(NodeId, usize)>,
    /// Where the title of each effect is on screen.
    rows: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    /// The title that is dragged, and the place it would go to.
    moving: Option<(usize, usize)>,
}

const LABEL: f32 = 74.;
const VALUE: f32 = 58.;

const DIRECTIONS: [(u8, &str, &str); 4] =
    [(0, "arrow-down", "Grows downwards"), (1, "arrow-up", "Grows upwards"), (2, "arrow-right", "Grows to the right"), (3, "arrow-left", "Grows to the left")];

fn direction(way: u8) -> (Vec2, Vec2) {
    let (top, bottom, left, right) = (Vec2::new(0.5, 0.), Vec2::new(0.5, 1.), Vec2::new(0., 0.5), Vec2::new(1., 0.5));
    [(top, bottom), (bottom, top), (left, right), (right, left)][way as usize % 4]
}

fn progressive(e: &Effect) -> Option<ProgressiveBlur> {
    match e {
        Effect::LayerBlur { progressive, .. } | Effect::BackgroundBlur { progressive, .. } => *progressive,
        _ => None,
    }
}

impl Workspace {
    pub fn has_effects(&self) -> bool {
        self.nodes().any(|n| !n.effects.is_empty())
    }

    pub fn effect_section(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let same = self.common(|n| Some(n.effects.clone()));
        let add = ui::tool("add-effect", "plus", false, true, cx)
            .debug_selector(|| "add-effect".into())
            .tip("Add an effect")
            .on_click(cx.listener(|this, e, _, cx| this.open_menu(Menu::Choose(Choice::AddEffect), e, cx)));
        let head = div().flex().gap(px(1.)).child(self.style_button(StyleProperty::Effect, cx)).child(add).into_any_element();
        let mut rows = Vec::new();
        if same == Common::Mixed {
            let t = Theme::get(cx);
            rows.push(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_color(t.faint)
                    .child("These layers differ")
                    .child(ui::word("clear-effects", "Remove all", false, cx).on_click(cx.listener(|this, _, _, cx| this.change(cx, |n| n.effects.clear()))))
                    .into_any_element(),
            );
        }
        let list = same.one().unwrap_or_default();
        let owner = self.nodes().next().map(|n| n.id).unwrap_or(NodeId(0));
        self.effects.rows.borrow_mut().resize(list.len(), Bounds::default());
        let count = list.len();
        for (i, effect) in list.into_iter().enumerate() {
            let folded = self.effects.folded.contains(&(owner, i));
            rows.push(self.effect_title(owner, i, count, &effect, folded, cx));
            if !folded {
                rows.extend(self.effect_controls(i as u8, &effect, window, cx));
                if i + 1 < count {
                    rows.push(div().h(px(4.)).into_any_element());
                }
            }
        }
        section("Effects", Some(head), rows, cx)
    }

    /// The name of an effect. A click folds its controls, a drag moves it in the list.
    fn effect_title(&self, owner: NodeId, i: usize, count: usize, effect: &Effect, folded: bool, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let shown = effect.visible();
        let (name, icon) = (effect_name(effect), effect_icon(effect));
        let measured = self.effects.rows.clone();
        let drop = self.effects.moving.filter(|(from, to)| from != to);
        let line = |top: bool| {
            let d = div().absolute().left_0().right_0().h(px(2.)).rounded_full().bg(MARK);
            if top { d.top(px(-4.)) } else { d.bottom(px(-4.)) }
        };
        div()
            .id(("effect", i))
            .debug_selector(move || format!("effect-{i}"))
            .relative()
            .h(px(LINE))
            .flex()
            .items_center()
            .gap(px(2.))
            .rounded(px(8.))
            .when(self.effects.moving.is_some_and(|(from, _)| from == i), |d| d.opacity(0.45))
            .child(
                canvas(
                    move |bounds, _, _| {
                        if let Some(row) = measured.borrow_mut().get_mut(i) {
                            *row = bounds;
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                ui::stop(div().id(("effect-name", i)))
                    .debug_selector(move || format!("effect-name-{i}"))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .cursor_pointer()
                    .text_color(if shown { t.text } else { t.faint })
                    .tip(if count > 1 { "Click to fold, drag to move" } else { "Click to fold" })
                    .child(ui::icon(if folded { "chevron-right" } else { "chevron-down" }, 9., t.faint))
                    .child(ui::icon(icon, 14., if shown { t.soft } else { t.faint }))
                    .child(div().min_w_0().truncate().child(name))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.settle(cx);
                            this.pull(e.position, move |this, pull, step, cx| this.effect_pull(owner, i, pull.at, pull.moved, step, cx));
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                            this.settle(cx);
                            this.menu = Some((Menu::Effect(i), e.position));
                            cx.notify();
                        }),
                    ),
            )
            .child(
                ui::tool(("effect-eye", i), if shown { "eye" } else { "eye-off" }, false, true, cx)
                    .debug_selector(move || format!("effect-eye-{i}"))
                    .tip(if shown { "Hide" } else { "Show" })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change(cx, |n| {
                            if let Some(e) = n.effects.get_mut(i) {
                                show_effect(e, !shown);
                            }
                        })
                    })),
            )
            .child(
                ui::tool(("effect-remove", i), "minus", false, true, cx)
                    .debug_selector(move || format!("effect-remove-{i}"))
                    .tip("Remove")
                    .on_click(cx.listener(move |this, _, _, cx| this.remove_effect(i, cx))),
            )
            .when(drop.is_some_and(|(from, to)| to == i && from > to), |d| d.child(line(true)))
            .when(drop.is_some_and(|(from, to)| to == i && from < to), |d| d.child(line(false)))
            .into_any_element()
    }

    fn remove_effect(&mut self, i: usize, cx: &mut Context<Self>) {
        self.picker = None;
        self.menu = None;
        self.effects.folded.clear();
        self.change(cx, |n| {
            if i < n.effects.len() {
                n.effects.remove(i);
            }
        });
    }

    fn effect_pull(&mut self, owner: NodeId, from: usize, at: Point<Pixels>, moved: bool, step: Step, cx: &mut Context<Self>) {
        let to = {
            let rows = self.effects.rows.borrow();
            let near = |b: &Bounds<Pixels>| f32::from(b.center().y - at.y).abs();
            rows.iter().enumerate().min_by(|a, b| near(a.1).total_cmp(&near(b.1))).map_or(from, |(i, _)| i)
        };
        match step {
            Step::Move => self.effects.moving = Some((from, to)),
            Step::Cancel => self.effects.moving = None,
            Step::Drop => {
                self.effects.moving = None;
                if moved {
                    self.move_effect(from, to, cx);
                } else if !self.effects.folded.remove(&(owner, from)) {
                    self.effects.folded.insert((owner, from));
                }
            }
        }
        cx.notify();
    }

    pub fn move_effect(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        self.menu = None;
        if from == to {
            cx.notify();
            return;
        }
        self.effects.folded.clear();
        self.picker = None;
        self.change(cx, |n| {
            if from < n.effects.len() && to < n.effects.len() {
                let e = n.effects.remove(from);
                n.effects.insert(to, e);
            }
        });
    }

    /// The menu of one effect.
    pub fn effect_menu(&self, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let list = self.common(|n| Some(n.effects.clone())).one().unwrap_or_default();
        let count = list.len();
        let copies = list.len() < MAX_EFFECTS && list.get(i).is_some_and(|e| !alone(e));
        let shown = list.get(i).is_some_and(Effect::visible);
        let item = |id: &'static str, label: &'static str, on: bool| ui::menu_row(id, label, None, false, on, cx).debug_selector(move || id.into());
        div()
            .flex()
            .flex_col()
            .child(item("effect-show", if shown { "Hide" } else { "Show" }, true).on_click(cx.listener(move |this, _, _, cx| {
                this.menu = None;
                this.change(cx, |n| {
                    if let Some(e) = n.effects.get_mut(i) {
                        show_effect(e, !shown);
                    }
                });
            })))
            .child(item("effect-up", "Move up", i > 0).when(i > 0, |d| d.on_click(cx.listener(move |this, _, _, cx| this.move_effect(i, i - 1, cx)))))
            .child(
                item("effect-down", "Move down", i + 1 < count)
                    .when(i + 1 < count, |d| d.on_click(cx.listener(move |this, _, _, cx| this.move_effect(i, i + 1, cx)))),
            )
            .child(item("effect-copy", "Duplicate", copies).when(copies, |d| {
                d.on_click(cx.listener(move |this, _, _, cx| {
                    this.menu = None;
                    this.change(cx, |n| {
                        if let Some(e) = n.effects.get(i).cloned() {
                            n.effects.insert(i + 1, e);
                        }
                    });
                }))
            }))
            .child(item("effect-delete", "Remove", true).on_click(cx.listener(move |this, _, _, cx| this.remove_effect(i, cx))))
            .into_any_element()
    }

    /// The list behind the plus. An effect a layer can have only once is dimmed when it is there.
    pub fn add_effect_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let rows = KINDS.map(|kind| {
            let new = new_effect(kind);
            let room = self.nodes().any(|n| n.effects.len() < MAX_EFFECTS);
            let free = room && (!alone(&new) || self.nodes().any(|n| !n.effects.iter().any(|e| effect_name(e) == effect_name(&new))));
            let name = effect_name(&new);
            ui::reachable(ui::list_row(name, false, cx), cx)
                .debug_selector(move || format!("add {name}"))
                .text_size(px(12.5))
                .child(ui::icon(effect_icon(&new), 15., t.soft))
                .child(name)
                .when(!free, |d| d.opacity(0.4).cursor_default().help(if room { "The layer has one already" } else { "A layer shows at most 32 effects" }))
                .when(free, |d| {
                    d.on_click(cx.listener(move |this, _, _, cx| {
                        this.menu = None;
                        this.effects.folded.clear();
                        let new = new_effect(kind);
                        this.change(cx, |n| {
                            let new_here = !alone(&new) || !n.effects.iter().any(|e| effect_name(e) == effect_name(&new));
                            if new_here && n.effects.len() < MAX_EFFECTS {
                                n.effects.push(new.clone());
                            }
                        });
                    }))
                })
        });
        let grains = GRAIN_PRESETS.map(|name| {
            ui::reachable(ui::list_row(name, false, cx), cx)
                .debug_selector(move || format!("add {name}"))
                .text_size(px(12.5))
                .child(ui::icon("fx-noise", 15., t.soft))
                .child(name)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.menu = None;
                    this.end_text(cx);
                    let ids = this.ed.editable_selection();
                    let done = this.ed.apply_grain(&ids, Some(name));
                    this.check(done, cx);
                }))
        });
        div().flex().flex_col().children(rows).children(grains).into_any_element()
    }

    fn effect_controls(&mut self, at: u8, effect: &Effect, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let i = at as usize;
        match effect {
            Effect::DropShadow { .. } | Effect::InnerShadow { .. } => {
                let mut rows = vec![
                    row(vec![self.num(Prop::ShadowX(at), "X", "Move sideways", window, cx), self.num(Prop::ShadowY(at), "Y", "Move down", window, cx)]),
                    row(vec![self.num(Prop::Blur(at), "B", "Blur", window, cx), self.num(Prop::Spread(at), "S", "Spread", window, cx)]),
                    row(vec![self.color_row(Target::Effect(at), window, cx)]),
                ];
                if let Effect::DropShadow { show_behind, .. } = effect {
                    let on = *show_behind;
                    rows.push(ui::switch("Show behind clear parts", on, cx, move |this, cx| {
                        this.change(cx, |n| {
                            if let Some(Effect::DropShadow { show_behind, .. }) = n.effects.get_mut(i) {
                                *show_behind = !on;
                            }
                        })
                    }));
                }
                rows
            }
            Effect::LayerBlur { .. } | Effect::BackgroundBlur { .. } => {
                let grows = progressive(effect);
                let label = if grows.is_some() { "End" } else { "Blur" };
                let mut rows = Vec::new();
                if let Some(p) = grows {
                    let start = Prop::Fx(FxProp::BlurStart(at));
                    rows.push(self.value_row("Start", "Blur where it begins", start, 0. ..=100., 1., window, cx));
                    rows.push(self.value_row(label, "Blur where it ends", Prop::Blur(at), 0. ..=100., 1., window, cx));
                    let way = (0..4).find(|w| direction(*w) == (p.start, p.end));
                    let set = move |this: &mut Self, way: u8, cx: &mut Context<Self>| {
                        let (start, end) = direction(way);
                        this.set_progressive(i, Some(move |p: ProgressiveBlur| ProgressiveBlur { start, end, ..p }), cx);
                    };
                    rows.push(row(vec![self.icons("blur-way", way.map_or(Common::Mixed, Common::One), &DIRECTIONS, set, cx)]));
                } else {
                    rows.push(self.value_row(label, "How soft it gets", Prop::Blur(at), 0. ..=100., 1., window, cx));
                }
                rows.push(ui::switch("Progressive", grows.is_some(), cx, move |this, cx| {
                    let on = grows.is_none();
                    this.set_progressive(i, on.then_some(|p| p), cx)
                }));
                rows
            }
            Effect::Noise(noise) => {
                let mode = match noise.mode {
                    NoiseMode::Mono { .. } => 0u8,
                    NoiseMode::Duo { .. } => 1,
                    NoiseMode::Multi => 2,
                };
                let modes = [(0u8, "One color"), (1, "Two"), (2, "Many")].map(|(m, name)| {
                    ui::segment(name, m == mode, cx).debug_selector(move || format!("noise-{m}")).aria_label(name).child(name).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.change(cx, |n| {
                                if let Some(Effect::Noise(e)) = n.effects.get_mut(i) {
                                    e.mode = noise_mode(&e.mode, m);
                                }
                            })
                        },
                    ))
                });
                let mut rows = vec![ui::segments(cx).flex_none().w_full().children(modes).into_any_element()];
                if mode < 2 {
                    rows.push(row(vec![self.color_row(Target::Effect(at), window, cx)]));
                }
                if mode == 1 {
                    rows.push(row(vec![self.color_row(Target::Second(at), window, cx)]));
                }
                rows.push(self.value_row("Grain", "Size of one grain", Prop::Fx(FxProp::NoiseSize(at)), 0.5..=10., 0.1, window, cx));
                rows.push(self.value_row("Density", "How much of the layer has grain", Prop::Fx(FxProp::NoiseDensity(at)), 0. ..=100., 1., window, cx));
                rows.push(self.value_row("Opacity", "How strong the grain is", Prop::Fx(FxProp::NoiseOpacity(at)), 0. ..=100., 1., window, cx));
                let blend = name_of(&NOISE_BLENDS, Common::One(noise.blend));
                rows.push(row(vec![self.choose(Choice::NoiseBlend(at), blend, "How the grain mixes with the layer", cx), self.shuffle(i, cx)]));
                rows
            }
            Effect::Texture(texture) => {
                let inside = texture.clip_to_shape;
                vec![
                    self.value_row("Size", "Size of the waves", Prop::Fx(FxProp::TextureSize(at)), 1. ..=100., 0.5, window, cx),
                    self.value_row("Strength", "How far the edges move", Prop::Fx(FxProp::TextureRadius(at)), 0. ..=50., 0.5, window, cx),
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(div().flex_1().child(ui::switch("Keep inside the shape", inside, cx, move |this, cx| {
                            this.change(cx, |n| {
                                if let Some(Effect::Texture(e)) = n.effects.get_mut(i) {
                                    e.clip_to_shape = !inside;
                                }
                            })
                        })))
                        .child(self.shuffle(i, cx))
                        .into_any_element(),
                ]
            }
            Effect::Glass(glass) => self.glass_controls(at, glass, window, cx),
        }
    }

    /// Changes, adds or takes away the growth of a blur.
    fn set_progressive(&mut self, i: usize, f: Option<impl Fn(ProgressiveBlur) -> ProgressiveBlur>, cx: &mut Context<Self>) {
        self.change(cx, |n| {
            if let Some(Effect::LayerBlur { progressive, .. } | Effect::BackgroundBlur { progressive, .. }) = n.effects.get_mut(i) {
                *progressive = f.as_ref().map(|f| f(progressive.unwrap_or(ProgressiveBlur::DOWN)));
            }
        });
    }

    fn shuffle(&self, i: usize, cx: &mut Context<Self>) -> AnyElement {
        ui::tool(("shuffle", i), "shuffle", false, true, cx)
            .debug_selector(move || format!("shuffle-{i}"))
            .tip("Another random pattern")
            .on_click(cx.listener(move |this, _, _, cx| {
                this.change(cx, |n| {
                    if let Some(Effect::Noise(NoiseEffect { seed, .. }) | Effect::Texture(TextureEffect { seed, .. })) = n.effects.get_mut(i) {
                        *seed = seed.wrapping_mul(0x9e37_79b1).wrapping_add(0x7f4a_7c15);
                    }
                })
            }))
            .into_any_element()
    }

    /// Name, slider and field of one number. The name changes it when it is dragged, as the labels in fields do.
    #[allow(clippy::too_many_arguments)]
    pub fn value_row(
        &mut self,
        label: &'static str,
        tip: &'static str,
        prop: Prop,
        range: RangeInclusive<f32>,
        step: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = Theme::get(cx);
        let slider = self.num_slider(prop, range, step, cx);
        let field = self.num(prop, "", tip, window, cx);
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(
                ui::stop(div().id(SharedString::from(format!("name-{prop:?}"))))
                    .debug_selector(|| format!("name-{prop:?}"))
                    .w(px(LABEL))
                    .h(px(LINE))
                    .flex()
                    .flex_none()
                    .items_center()
                    .text_color(t.muted)
                    .cursor(gpui::CursorStyle::ResizeLeftRight)
                    .tip(tip)
                    .child(label)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.scrub(prop, e.position, cx);
                        }),
                    ),
            )
            .child(slider)
            .child(div().w(px(VALUE)).flex().flex_none().child(field))
            .into_any_element()
    }
}

/// How grain can mix with its layer.
pub const NOISE_BLENDS: [(BlendMode, &str); 9] = [
    (BlendMode::Normal, "Normal"),
    (BlendMode::Multiply, "Multiply"),
    (BlendMode::Darken, "Darken"),
    (BlendMode::Screen, "Screen"),
    (BlendMode::Lighten, "Lighten"),
    (BlendMode::Overlay, "Overlay"),
    (BlendMode::SoftLight, "Soft light"),
    (BlendMode::HardLight, "Hard light"),
    (BlendMode::Difference, "Difference"),
];

fn noise_mode(old: &NoiseMode, to: u8) -> NoiseMode {
    let (first, second) = match old {
        NoiseMode::Mono { color } => (*color, Color::WHITE),
        NoiseMode::Duo { color, secondary } => (*color, *secondary),
        NoiseMode::Multi => (Color::BLACK, Color::WHITE),
    };
    match to {
        0 => NoiseMode::Mono { color: first },
        1 => NoiseMode::Duo { color: first, secondary: second },
        _ => NoiseMode::Multi,
    }
}

/// Whether a layer has at most one effect of this kind.
fn alone(e: &Effect) -> bool {
    matches!(e, Effect::LayerBlur { .. } | Effect::BackgroundBlur { .. } | Effect::Glass(_) | Effect::Texture(_))
}

pub fn effect_name(e: &Effect) -> &'static str {
    match e {
        Effect::DropShadow { .. } => "Drop shadow",
        Effect::InnerShadow { .. } => "Inner shadow",
        Effect::LayerBlur { .. } => "Layer blur",
        Effect::BackgroundBlur { .. } => "Background blur",
        Effect::Noise(_) => "Noise",
        Effect::Texture(_) => "Texture",
        Effect::Glass(_) => "Glass",
    }
}

pub fn effect_icon(e: &Effect) -> &'static str {
    match e {
        Effect::DropShadow { .. } => "fx-drop",
        Effect::InnerShadow { .. } => "fx-inner",
        Effect::LayerBlur { .. } => "fx-blur",
        Effect::BackgroundBlur { .. } => "fx-back",
        Effect::Noise(_) => "fx-noise",
        Effect::Texture(_) => "fx-texture",
        Effect::Glass(_) => "glass",
    }
}

pub fn show_effect(e: &mut Effect, on: bool) {
    match e {
        Effect::DropShadow { visible, .. }
        | Effect::InnerShadow { visible, .. }
        | Effect::LayerBlur { visible, .. }
        | Effect::BackgroundBlur { visible, .. } => *visible = on,
        Effect::Noise(e) => e.visible = on,
        Effect::Texture(e) => e.visible = on,
        Effect::Glass(e) => e.visible = on,
    }
}

/// The kinds [`new_effect`] knows, in the order of the list.
pub const KINDS: [u8; 7] = [0, 1, 2, 3, 4, 5, 6];

pub fn new_effect(kind: u8) -> Effect {
    let color = Color::BLACK.with_alpha(0.25);
    let offset = Vec2::new(0., 4.);
    match kind {
        0 => Effect::DropShadow { color, offset, radius: 12., spread: 0., visible: true, show_behind: false },
        1 => Effect::InnerShadow { color, offset: Vec2::new(0., 2.), radius: 6., spread: 0., visible: true },
        2 => Effect::LayerBlur { radius: 8., visible: true, progressive: None },
        3 => Effect::BackgroundBlur { radius: 16., visible: true, progressive: None },
        4 => Effect::Glass(GlassEffect::default()),
        5 => Effect::Noise(NoiseEffect {
            mode: NoiseMode::Mono { color: Color::BLACK },
            size: 1.,
            density: 0.5,
            opacity: 0.2,
            blend: BlendMode::Normal,
            seed: 1,
            visible: true,
        }),
        _ => Effect::Texture(TextureEffect { size: 8., radius: 6., clip_to_shape: false, seed: 1, visible: true }),
    }
}
