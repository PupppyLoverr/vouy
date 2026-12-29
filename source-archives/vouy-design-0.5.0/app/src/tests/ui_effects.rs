//! Effects, glass, stroke details, pictures, crop mode and masks, driven by the mouse and the keys.

use gpui::Bounds;
use vouy_design_core::Editor;
use vouy_design_core::doc::*;
use vouy_design_core::ops::{BlurKind, GLASS_FILL, GLASS_PRESETS, PictureChange, Placement};
use vouy_design_core::render::tiny_skia as sk;

use super::*;
use crate::canvas::FxHandle;
use crate::overlays::menus::Menu;
use crate::overlays::picker::Target;
use crate::panels::right::{Choice, FxProp, GlassPart, Key, Prop};

fn place(cx: &mut VisualTestContext, name: &'static str) -> Bounds<Pixels> {
    cx.run_until_parked();
    cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} is not on screen"))
}

fn press_at(cx: &mut VisualTestContext, name: &'static str) {
    let p = place(cx, name).center();
    cx.simulate_mouse_move(p, None, Modifiers::default());
    cx.simulate_click(p, Modifiers::default());
    cx.run_until_parked();
}

fn pull(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>, keys: Modifiers) {
    cx.simulate_mouse_move(from, None, keys);
    cx.simulate_mouse_down(from, MouseButton::Left, keys);
    cx.simulate_mouse_move(point((from.x + to.x) / 2., (from.y + to.y) / 2.), MouseButton::Left, keys);
    cx.simulate_mouse_move(to, MouseButton::Left, keys);
    cx.run_until_parked();
    cx.simulate_mouse_up(to, MouseButton::Left, keys);
    cx.run_until_parked();
}

fn node(view: &Entity<Workspace>, cx: &mut VisualTestContext, id: NodeId) -> Node {
    view.read_with(cx, |this, _| this.ed.doc.get(id).unwrap().clone())
}

fn names(view: &Entity<Workspace>, cx: &mut VisualTestContext, id: NodeId) -> Vec<&'static str> {
    node(view, cx, id).effects.iter().map(crate::panels::right::design::effects::effect_name).collect()
}

fn glass(view: &Entity<Workspace>, cx: &mut VisualTestContext, id: NodeId) -> GlassEffect {
    view.read_with(cx, |this, _| this.ed.glass(id).unwrap().clone())
}

fn handle(view: &Entity<Workspace>, cx: &mut VisualTestContext, wanted: FxHandle) -> Point<Pixels> {
    cx.run_until_parked();
    view.read_with(cx, |this, _| this.fx_handles().into_iter().find(|(h, _)| *h == wanted).expect("the handle is there").1)
}

/// A tall window, so that no control is scrolled out of view.
fn tall(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext, NodeId) {
    let (view, cx) = blank(cx);
    cx.simulate_resize(size(px(1280.), px(1900.)));
    let id = rectangle(&view, cx, (100., 100.), (300., 220.));
    cx.run_until_parked();
    (view, cx, id)
}

fn add(cx: &mut VisualTestContext, name: &'static str) {
    press_at(cx, "add-effect");
    press_at(cx, name);
}

#[gpui::test]
fn effects_are_added_ordered_hidden_and_removed(cx: &mut TestAppContext) {
    let (view, cx, id) = tall(cx);
    for name in ["add Drop shadow", "add Inner shadow", "add Layer blur", "add Background blur", "add Glass", "add Noise", "add Texture"] {
        add(cx, name);
    }
    let all = ["Drop shadow", "Inner shadow", "Layer blur", "Background blur", "Glass", "Noise", "Texture"];
    assert_eq!(names(&view, cx, id), all);
    // A second glass is not possible, a second shadow is.
    add(cx, "add Glass");
    assert_eq!(names(&view, cx, id), all);
    cx.simulate_keystrokes("escape");
    add(cx, "add Drop shadow");
    assert_eq!(names(&view, cx, id).len(), 8);
    press(cx, "z");
    assert_eq!(names(&view, cx, id), all);

    // Folded titles are close together, a drag puts the first one below the third.
    for i in ["effect-name-0", "effect-name-1", "effect-name-2", "effect-name-3", "effect-name-4", "effect-name-5", "effect-name-6"] {
        press_at(cx, i);
    }
    assert!(cx.debug_bounds("light-dial").is_none(), "folded away");
    let (from, to) = (place(cx, "effect-name-0").center(), place(cx, "effect-name-2").center());
    pull(cx, from, to, Modifiers::default());
    assert_eq!(names(&view, cx, id)[..3], ["Inner shadow", "Layer blur", "Drop shadow"]);
    press(cx, "z");
    assert_eq!(names(&view, cx, id), all, "moving is one step");

    // The same without a drag.
    for i in ["effect-name-0", "effect-name-1", "effect-name-2", "effect-name-3", "effect-name-4", "effect-name-5", "effect-name-6"] {
        press_at(cx, i);
    }
    let p = place(cx, "effect-name-1").center();
    cx.simulate_mouse_down(p, MouseButton::Right, Modifiers::default());
    press_at(cx, "effect-up");
    assert_eq!(names(&view, cx, id)[..2], ["Inner shadow", "Drop shadow"]);

    press_at(cx, "effect-eye-0");
    assert!(!node(&view, cx, id).effects[0].visible());
    press_at(cx, "effect-eye-0");
    assert!(node(&view, cx, id).effects[0].visible());
    press_at(cx, "effect-remove-0");
    assert_eq!(names(&view, cx, id).len(), 6);
    press(cx, "z");
    assert_eq!(names(&view, cx, id).len(), 7);
}

#[gpui::test]
fn escape_gives_the_order_of_effects_back(cx: &mut TestAppContext) {
    let (view, cx, id) = tall(cx);
    add(cx, "add Drop shadow");
    add(cx, "add Inner shadow");
    let (from, to) = (place(cx, "effect-name-0").center(), place(cx, "effect-name-1").center());
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    assert_eq!(names(&view, cx, id), ["Drop shadow", "Inner shadow"]);
}

#[gpui::test]
fn make_glass_is_one_step_and_can_be_seen(cx: &mut TestAppContext) {
    let (view, cx, id) = tall(cx);
    cx.simulate_keystrokes("alt-g");
    let made = node(&view, cx, id);
    assert!(matches!(made.effects[..], [Effect::Glass(_)]));
    assert!(matches!(&made.fills[0].kind, PaintKind::Solid(c) if c.a <= GLASS_FILL), "{:?}", made.fills);
    press(cx, "z");
    let back = node(&view, cx, id);
    assert!(back.effects.is_empty() && matches!(&back.fills[0].kind, PaintKind::Solid(c) if c.a == 1.));
    // Added from the list the fill stays, and the panel says why nothing is seen.
    add(cx, "add Glass");
    press_at(cx, "thin-fill");
    assert!(cx.debug_bounds("thin-fill").is_none());
    assert!(matches!(&node(&view, cx, id).fills[0].kind, PaintKind::Solid(c) if c.a <= GLASS_FILL));
}

#[gpui::test]
fn the_glass_panel_sets_presets_light_and_numbers(cx: &mut TestAppContext) {
    let (view, cx, id) = tall(cx);
    cx.simulate_keystrokes("alt-g");
    press_at(cx, "glass-preset-4");
    assert_eq!(glass(&view, cx, id), GLASS_PRESETS[4].glass);
    let slider = place(cx, "slide-Fx(Glass(0, Refraction))");
    pull(cx, slider.center(), point(slider.right() + px(40.), slider.center().y), Modifiers::default());
    assert_eq!(glass(&view, cx, id).refraction, 1.);
    press(cx, "z");
    assert_eq!(glass(&view, cx, id), GLASS_PRESETS[4].glass, "one drag is one step");

    focus_field(&view, cx, Key::Num(Prop::Fx(FxProp::Glass(0, GlassPart::Frost))));
    cx.simulate_input("31");
    cx.simulate_keystrokes("enter");
    assert_eq!(glass(&view, cx, id).frost, 31.);

    let dial = place(cx, "light-dial");
    let right = point(dial.right() - px(4.), dial.center().y);
    pull(cx, right, point(dial.center().x + px(20.), dial.center().y + px(20.)), Modifiers::default());
    assert_eq!(glass(&view, cx, id).light_angle, 45.);
    pull(cx, right, point(dial.center().x - px(20.), dial.center().y + px(1.)), Modifiers { shift: true, ..Default::default() });
    assert_eq!(glass(&view, cx, id).light_angle, 180.);
    press(cx, "z");
    assert_eq!(glass(&view, cx, id).light_angle, 45.);
}

#[gpui::test]
fn the_light_turns_on_the_canvas(cx: &mut TestAppContext) {
    let (view, cx, id) = tall(cx);
    cx.simulate_keystrokes("alt-g");
    let light = handle(&view, cx, FxHandle::Light);
    // The middle of the layer is at 200, 160 on the page.
    let below = at(&view, cx, 200., 300.);
    pull(cx, light, below, Modifiers::default());
    assert_eq!(glass(&view, cx, id).light_angle, 90.);
    assert_eq!(boxed(&view, cx, id), [100, 100, 200, 120], "the layer did not move");
    let moved = handle(&view, cx, FxHandle::Light);
    assert!((moved.x - below.x).abs() < px(1.) && moved.y > at(&view, cx, 200., 220.).y, "the light follows");
    press(cx, "z");
    assert_eq!(glass(&view, cx, id).light_angle, 225.);

    // Escape in the middle of a drag.
    cx.simulate_mouse_down(light, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(below, MouseButton::Left, Modifiers::default());
    assert_eq!(glass(&view, cx, id).light_angle, 90.);
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(below, MouseButton::Left, Modifiers::default());
    assert_eq!(glass(&view, cx, id).light_angle, 225.);
    // A hidden glass and a locked layer have no light.
    press_at(cx, "effect-eye-0");
    view.read_with(cx, |this, _| assert!(this.fx_handles().is_empty()));
}

#[gpui::test]
fn a_blur_grows_between_two_handles(cx: &mut TestAppContext) {
    let (view, cx, id) = tall(cx);
    add(cx, "add Layer blur");
    press_at(cx, "switch-Progressive");
    let blur = |view: &Entity<Workspace>, cx: &mut VisualTestContext| match node(view, cx, id).effects[0] {
        Effect::LayerBlur { progressive: Some(p), .. } => p,
        _ => panic!("the blur does not grow"),
    };
    assert_eq!(blur(&view, cx), ProgressiveBlur::DOWN);
    let end = handle(&view, cx, FxHandle::Blur { kind: BlurKind::Layer, end: true });
    let to = at(&view, cx, 150., 190.);
    pull(cx, end, to, Modifiers::default());
    let p = blur(&view, cx);
    assert!((p.end.x - 0.25).abs() < 0.01 && (p.end.y - 0.75).abs() < 0.01, "{p:?}");
    assert_eq!(boxed(&view, cx, id), [100, 100, 200, 120]);
    // Near the corner it goes to the corner.
    let near = at(&view, cx, 297., 217.);
    pull(cx, to, near, Modifiers::default());
    assert_eq!(blur(&view, cx).end, Vec2::new(1., 1.));
    press(cx, "z");
    press(cx, "z");
    assert_eq!(blur(&view, cx), ProgressiveBlur::DOWN);

    press_at(cx, "blur-way-2");
    assert_eq!((blur(&view, cx).start, blur(&view, cx).end), (Vec2::new(0., 0.5), Vec2::new(1., 0.5)));
    focus_field(&view, cx, Key::Num(Prop::Fx(FxProp::BlurStart(0))));
    cx.simulate_input("3");
    cx.simulate_keystrokes("enter");
    assert_eq!(blur(&view, cx).start_radius, 3.);
    press_at(cx, "switch-Progressive");
    assert!(matches!(node(&view, cx, id).effects[0], Effect::LayerBlur { progressive: None, .. }));
    view.read_with(cx, |this, _| assert!(this.fx_handles().is_empty()));
}

#[gpui::test]
fn noise_and_texture_have_their_controls(cx: &mut TestAppContext) {
    let (view, cx, id) = tall(cx);
    add(cx, "add Noise");
    let noise = |view: &Entity<Workspace>, cx: &mut VisualTestContext| match &node(view, cx, id).effects[0] {
        Effect::Noise(n) => n.clone(),
        _ => panic!("no noise"),
    };
    press_at(cx, "noise-1");
    assert!(matches!(noise(&view, cx).mode, NoiseMode::Duo { .. }));
    // The second colour changes on its own.
    focus_field(&view, cx, Key::Hex(Target::Second(0)));
    cx.simulate_input("FF0000");
    cx.simulate_keystrokes("enter");
    assert_eq!(noise(&view, cx).mode, NoiseMode::Duo { color: Color::BLACK, secondary: Color::from_hex("FF0000").unwrap() });
    let seed = noise(&view, cx).seed;
    press_at(cx, "shuffle-0");
    assert_ne!(noise(&view, cx).seed, seed);
    let density = place(cx, "slide-Fx(NoiseDensity(0))");
    pull(cx, density.center(), point(density.right() + px(20.), density.center().y), Modifiers::default());
    assert_eq!(noise(&view, cx).density, 1.);
    press_at(cx, "noise-2");
    assert_eq!(noise(&view, cx).mode, NoiseMode::Multi);
    assert!(cx.debug_bounds("noise-2").is_some());
    view.update(cx, |this, cx| {
        this.menu = Some((Menu::Choose(Choice::NoiseBlend(0)), point(px(900.), px(500.))));
        cx.notify();
    });
    press_at(cx, "Overlay");
    assert_eq!(noise(&view, cx).blend, BlendMode::Overlay);
    press_at(cx, "effect-remove-0");

    add(cx, "add Texture");
    let name = place(cx, "name-Fx(TextureRadius(0))").center();
    pull(cx, name, point(name.x + px(10.), name.y), Modifiers::default());
    press_at(cx, "switch-Keep inside the shape");
    let Effect::Texture(t) = node(&view, cx, id).effects[0].clone() else { panic!("no texture") };
    assert_eq!((t.radius, t.clip_to_shape), (16., true));
}

#[gpui::test]
fn strokes_have_sides_dashes_ends_and_corners(cx: &mut TestAppContext) {
    let (view, cx, id) = tall(cx);
    press_at(cx, "add-stroke");
    let stroke = |view: &Entity<Workspace>, cx: &mut VisualTestContext, id| node(view, cx, id).stroke;
    let weight = stroke(&view, cx, id).weight;
    press_at(cx, "split-sides");
    focus_field(&view, cx, Key::Num(Prop::Fx(FxProp::Side(2))));
    cx.simulate_input("9");
    cx.simulate_keystrokes("enter");
    assert_eq!(stroke(&view, cx, id).side_weights, Some([weight, weight, 9., weight]));
    press_at(cx, "split-sides");
    assert_eq!((stroke(&view, cx, id).side_weights, stroke(&view, cx, id).weight), (None, 9.));

    assert!(cx.debug_bounds("cap-1").is_none(), "a closed solid line has no ends");
    press_at(cx, "more-Stroke");
    press_at(cx, "line-kind-1");
    assert_eq!(stroke(&view, cx, id).dashes, [27., 18.]);
    press_at(cx, "cap-2");
    press_at(cx, "join-1");
    focus_field(&view, cx, Key::Num(Prop::Fx(FxProp::DashGap)));
    cx.simulate_input("6");
    cx.simulate_keystrokes("enter");
    let s = stroke(&view, cx, id);
    assert_eq!((s.dashes, s.cap, s.join), (vec![27., 6.], StrokeCap::Square, StrokeJoin::Round));
    press_at(cx, "line-kind-2");
    let s = stroke(&view, cx, id);
    assert_eq!((s.dashes, s.cap), (vec![0., 18.], StrokeCap::Round));
    press_at(cx, "line-kind-0");
    assert!(stroke(&view, cx, id).dashes.is_empty());

    // A line has marks at its ends and no corners.
    cx.simulate_keystrokes("l");
    drag(&view, cx, (400., 100.), (560., 100.), Modifiers::default());
    let line = only(&view, cx);
    cx.run_until_parked();
    assert!(cx.debug_bounds("join-1").is_none() && cx.debug_bounds("split-sides").is_none());
    press_at(cx, "cap-1");
    view.update(cx, |this, cx| {
        this.menu = Some((Menu::Choose(Choice::EndMark), point(px(900.), px(500.))));
        cx.notify();
    });
    press_at(cx, "Triangle");
    let s = stroke(&view, cx, line);
    assert_eq!((s.start, s.end, s.cap), (StrokeEnd::None, StrokeEnd::Triangle, StrokeCap::Round));
    press_at(cx, "swap-marks");
    assert_eq!(stroke(&view, cx, line).start, StrokeEnd::Triangle);
}

#[gpui::test]
fn round_corners_can_be_smoothed(cx: &mut TestAppContext) {
    let (view, cx, id) = tall(cx);
    assert!(cx.debug_bounds("slide-Fx(Smoothing)").is_none(), "square corners have nothing to smooth");
    view.update(cx, |this, cx| this.change(cx, |n| n.corner_radii = [30.; 4]));
    press_at(cx, "more-Appearance");
    let slider = place(cx, "slide-Fx(Smoothing)");
    pull(cx, slider.center(), point(slider.right() + px(20.), slider.center().y), Modifiers::default());
    assert_eq!(node(&view, cx, id).corner_smoothing, 1.);
    press(cx, "z");
    assert_eq!(node(&view, cx, id).corner_smoothing, 0.);
}

/// A photo of hills at dusk, drawn here so that no file is needed.
fn photo() -> Vec<u8> {
    let (w, h) = (900u32, 600u32);
    let mut map = sk::Pixmap::new(w, h).unwrap();
    let c = |r, g, b, a| sk::Color::from_rgba8(r, g, b, a);
    let down = |stops: Vec<sk::GradientStop>, y0: f32, y1: f32| {
        sk::LinearGradient::new(sk::Point::from_xy(0., y0), sk::Point::from_xy(0., y1), stops, sk::SpreadMode::Pad, sk::Transform::identity()).unwrap()
    };
    let stop = sk::GradientStop::new;
    let sky = down(
        vec![stop(0., c(38, 44, 96, 255)), stop(0.45, c(196, 86, 122, 255)), stop(0.75, c(255, 170, 104, 255)), stop(1., c(255, 214, 150, 255))],
        0.,
        420.,
    );
    let paint = sk::Paint { shader: sky, anti_alias: true, ..Default::default() };
    map.fill_rect(sk::Rect::from_xywh(0., 0., w as f32, h as f32).unwrap(), &paint, sk::Transform::identity(), None);
    let mut sun = sk::Paint { anti_alias: true, ..Default::default() };
    for (r, a) in [(150., 22), (105., 40), (62., 255)] {
        sun.set_color(c(255, 236, 190, a));
        map.fill_path(&sk::PathBuilder::from_circle(610., 262., r).unwrap(), &sun, sk::FillRule::Winding, sk::Transform::identity(), None);
    }
    for (i, (base, high, top, low)) in [
        (330., 60., c(150, 84, 130, 255), c(196, 118, 138, 255)),
        (390., 74., c(98, 62, 118, 255), c(140, 84, 128, 255)),
        (460., 66., c(54, 42, 92, 255), c(84, 58, 108, 255)),
        (530., 48., c(24, 24, 58, 255), c(38, 32, 74, 255)),
    ]
    .into_iter()
    .enumerate()
    {
        let mut hill = sk::PathBuilder::new();
        hill.move_to(0., h as f32);
        for step in 0..=90 {
            let x = step as f32 * 10.;
            let t = x / 900. * std::f32::consts::TAU;
            let k = i as f32;
            let y = base - high * (0.55 * (t * (1.3 + 0.4 * k) + 1.7 * k).sin() + 0.3 * (t * (3.1 + k) + k).sin() + 0.12 * (t * 9. + 2. * k).sin());
            hill.line_to(x, y);
        }
        hill.line_to(w as f32, h as f32);
        hill.close();
        let paint = sk::Paint { shader: down(vec![stop(0., top), stop(1., low)], base - high, base + 150.), anti_alias: true, ..Default::default() };
        map.fill_path(&hill.finish().unwrap(), &paint, sk::FillRule::Winding, sk::Transform::identity(), None);
    }
    map.encode_png().unwrap()
}

fn with_photo(view: &Entity<Workspace>, cx: &mut VisualTestContext, id: NodeId) {
    view.update(cx, |this, cx| {
        this.ed.set_image_fill(&[id], photo()).unwrap();
        cx.notify();
    });
    cx.run_until_parked();
}

fn picture(view: &Entity<Workspace>, cx: &mut VisualTestContext, id: NodeId) -> (ImageScaleMode, ImageProps) {
    view.read_with(cx, |this, _| {
        let (_, mode, props) = this.ed.picture(id).unwrap();
        (mode, props)
    })
}

#[gpui::test]
fn the_picture_panel_places_and_colours(cx: &mut TestAppContext) {
    let (view, cx, id) = tall(cx);
    assert!(cx.debug_bounds("picture-Fit").is_none());
    with_photo(&view, cx, id);
    press_at(cx, "picture-Fit");
    assert_eq!(picture(&view, cx, id).0, ImageScaleMode::Fit);
    press_at(cx, "picture-turn");
    assert_eq!(picture(&view, cx, id).1.turns, 1);
    press_at(cx, "picture-Tile");
    let size = place(cx, "slide-Fx(TileScale)");
    pull(cx, size.center(), point(size.left() - px(20.), size.center().y), Modifiers::default());
    assert_eq!(picture(&view, cx, id).1.tile_scale, 0.01);

    let names = ["Exposure", "Contrast", "Saturation", "Temperature", "Tint", "Highlights", "Shadows"];
    let sliders = [
        "slide-Fx(Adjust(0))",
        "slide-Fx(Adjust(1))",
        "slide-Fx(Adjust(2))",
        "slide-Fx(Adjust(3))",
        "slide-Fx(Adjust(4))",
        "slide-Fx(Adjust(5))",
        "slide-Fx(Adjust(6))",
    ];
    for (name, slider) in names.into_iter().zip(sliders) {
        let b = place(cx, slider);
        pull(cx, b.center(), point(b.right() + px(20.), b.center().y), Modifiers::default());
        assert!(!picture(&view, cx, id).1.adjust.is_zero(), "{name}");
    }
    let a = picture(&view, cx, id).1.adjust;
    assert_eq!([a.exposure, a.contrast, a.saturation, a.temperature, a.tint, a.highlights, a.shadows], [1.; 7]);
    // A double click puts one back.
    let b = place(cx, sliders[0]);
    let p = point(b.left() + px(10.), b.center().y);
    cx.simulate_click(p, Modifiers::default());
    cx.simulate_event(gpui::MouseDownEvent { position: p, click_count: 2, button: MouseButton::Left, ..Default::default() });
    cx.simulate_event(gpui::MouseUpEvent { position: p, click_count: 2, button: MouseButton::Left, ..Default::default() });
    assert_eq!(picture(&view, cx, id).1.adjust.exposure, 0.);
    press_at(cx, "colors-reset");
    assert!(picture(&view, cx, id).1.adjust.is_zero());
    assert_eq!(picture(&view, cx, id).1.turns, 1, "only the colors");
    press_at(cx, "picture-reset");
    assert!(picture(&view, cx, id).0 == ImageScaleMode::Fill && picture(&view, cx, id).1.is_default());
}

#[gpui::test]
fn a_picture_is_cropped_on_the_canvas(cx: &mut TestAppContext) {
    let (view, cx, id) = tall(cx);
    with_photo(&view, cx, id);
    let on = |view: &Entity<Workspace>, cx: &mut VisualTestContext| view.read_with(cx, |this, _| this.crop.is_some());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(on(&view, cx), "Enter starts the mode");
    let start = picture(&view, cx, id);
    drag(&view, cx, (200., 160.), (210., 160.), Modifiers::default());
    let moved = picture(&view, cx, id);
    assert!(moved != start, "the picture moved: {moved:?}");
    assert_eq!(boxed(&view, cx, id), [100, 100, 200, 120], "the layer did not");
    // An edge of the layer.
    let right = view.read_with(cx, |this, _| this.crop_marks().unwrap().layer);
    drag(&view, cx, (right[1].x, 160.), (260., 160.), Modifiers::default());
    assert_eq!(boxed(&view, cx, id), [100, 100, 160, 120]);
    press(cx, "z");
    assert!(on(&view, cx), "undo stays in the mode");
    assert_eq!(boxed(&view, cx, id), [100, 100, 200, 120]);
    // Escape first gives a drag back, then leaves.
    let (a, b) = (at(&view, cx, 200., 160.), at(&view, cx, 230., 170.));
    cx.simulate_mouse_down(a, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(b, MouseButton::Left, Modifiers::default());
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(b, MouseButton::Left, Modifiers::default());
    assert_eq!(picture(&view, cx, id), moved);
    assert!(on(&view, cx));
    cx.simulate_keystrokes("left");
    assert_ne!(picture(&view, cx, id), moved, "arrows move the picture");
    assert_eq!(boxed(&view, cx, id), [100, 100, 200, 120]);
    cx.simulate_keystrokes("escape");
    assert!(!on(&view, cx));
    assert_eq!(only(&view, cx), id, "the layer stays selected");

    // Double click, the bar, and a click beside the picture.
    let p = at(&view, cx, 200., 160.);
    for click_count in [1, 2] {
        cx.simulate_event(gpui::MouseDownEvent { position: p, click_count, button: MouseButton::Left, ..Default::default() });
        cx.simulate_event(gpui::MouseUpEvent { position: p, click_count, button: MouseButton::Left, ..Default::default() });
    }
    assert!(on(&view, cx), "a double click starts the mode");
    press_at(cx, "crop-fill");
    assert_eq!(picture(&view, cx, id).0, ImageScaleMode::Fill);
    press_at(cx, "crop-done");
    view.read_with(cx, |this, _| assert!(this.shade.is_none(), "the dimmed picture is let go"));
    assert!(!on(&view, cx));
    cx.simulate_keystrokes("alt-c");
    assert!(on(&view, cx));
    click(&view, cx, 700., 700.);
    assert!(!on(&view, cx));
}

#[gpui::test]
fn deleting_the_layer_ends_the_crop(cx: &mut TestAppContext) {
    let (view, cx, id) = tall(cx);
    with_photo(&view, cx, id);
    cx.simulate_keystrokes("alt-c");
    cx.simulate_keystrokes("delete");
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert!(this.crop.is_none() && this.ed.doc.get(id).is_none()));
}

#[gpui::test]
fn masks_are_made_and_released(cx: &mut TestAppContext) {
    let (view, cx, first) = tall(cx);
    let second = rectangle(&view, cx, (150., 120.), (400., 300.));
    view.update(cx, |this, _| this.ed.select([first, second]));
    press(cx, "alt-m");
    let masked = |view: &Entity<Workspace>, cx: &mut VisualTestContext| {
        view.read_with(cx, |this, _| [first, second].iter().filter(|id| this.ed.doc.get(**id).unwrap().is_mask).count())
    };
    assert_eq!(masked(&view, cx), 1);
    view.read_with(cx, |this, _| assert!(this.can(Cmd::Unmask)));
    press(cx, "alt-shift-m");
    assert_eq!(masked(&view, cx), 0);
    press(cx, "z");
    assert_eq!(masked(&view, cx), 1);
}

#[gpui::test]
fn the_bar_makes_glass(cx: &mut TestAppContext) {
    let (view, cx, id) = tall(cx);
    view.update(cx, |this, cx| {
        this.prefs.selection_bar = true;
        cx.notify();
    });
    press_at(cx, "bar-MakeGlass");
    assert_eq!(names(&view, cx, id), ["Glass"]);
}

/// A music player over a photo.
fn player(this: &mut Workspace) {
    let ed = &mut this.ed;
    let page = ed.page();
    let hex = |h: &str| Color::from_hex(h).unwrap();
    fn put(ed: &mut Editor, parent: NodeId, name: &str, r: [f32; 4], radius: f32, fill: Color) -> NodeId {
        let mut n = Node { kind: NodeKind::Rectangle, ..Node::frame(NodeId(0), Rect::new(r[0], r[1], r[2], r[3])) };
        (n.name, n.corner_radii, n.fills) = (name.into(), [radius; 4], vec![Paint::solid(fill)]);
        ed.insert(n, parent, None).unwrap()
    }
    let write = |ed: &mut Editor, text: &str, x: f32, y: f32, px: f32, weight: u16, color: Color| {
        let id = vouy_design_core::canvas::new_text(ed, Vec2::new(x, y)).unwrap();
        ed.set_text(id, text).unwrap();
        ed.edit_nodes(&[id], |n| {
            if let NodeKind::Text(t) = &mut n.kind {
                (t.style.font_size, t.style.font_weight, t.style.fills) = (px, weight, vec![Paint::solid(color)]);
            }
        })
        .unwrap();
        let home = ed.doc.get(id).and_then(|n| n.parent).and_then(|p| ed.bounds(p)).map_or((0., 0.), |b| (b.x, b.y));
        ed.place(&[id], Placement { x: Some(x - home.0), y: Some(y - home.1), ..Default::default() }).unwrap();
        id
    };
    let mut frame = Node::frame(NodeId(0), Rect::new(0., 0., 720., 520.));
    (frame.name, frame.corner_radii) = ("Player".into(), [28.; 4]);
    frame.fills.clear();
    let frame = ed.insert(frame, page, None).unwrap();
    let back = put(ed, frame, "Dusk", [0., 0., 720., 520.], 0., Color::WHITE);
    ed.set_image_fill(&[back], photo()).unwrap();
    write(ed, "Listening now", 40., 34., 15., 500, Color::WHITE.with_alpha(0.8));
    write(ed, "Dusk radio", 40., 54., 44., 600, Color::WHITE);
    let card = put(ed, frame, "Card", [150., 210., 420., 190.], 36., Color::WHITE.with_alpha(0.12));
    ed.set_glass(&[card], Some(&GlassEffect { frost: 3., ..GLASS_PRESETS[2].glass.clone() })).unwrap();
    let cover = put(ed, frame, "Cover", [176., 236., 138., 138.], 22., hex("FF7A59"));
    ed.set_image_fill(&[cover], photo()).unwrap();
    ed.set_picture(&[cover], &PictureChange::Adjust(ImageAdjust { saturation: 0.35, contrast: 0.2, ..Default::default() })).unwrap();
    write(ed, "Long way home", 336., 252., 24., 600, Color::WHITE);
    write(ed, "The Evening Hills", 336., 284., 15., 400, Color::WHITE.with_alpha(0.8));
    put(ed, frame, "Track", [336., 338., 206., 5.], 2.5, Color::WHITE.with_alpha(0.35));
    put(ed, frame, "Played", [336., 338., 92., 5.], 2.5, Color::WHITE);
    let mut line = Node { kind: NodeKind::Line, ..Node::frame(NodeId(0), Rect::new(40., 470., 220., 0.)) };
    line.name = "Route".into();
    line.fills.clear();
    line.stroke = Stroke {
        paints: vec![Paint::solid(Color::WHITE)],
        weight: 5.,
        cap: StrokeCap::Round,
        dashes: vec![16., 12.],
        end: StrokeEnd::Triangle,
        ..Default::default()
    };
    ed.insert(line, frame, None).unwrap();
    ed.select([card]);
}

#[test]
fn pictures_of_effects() {
    let Some(dir) = std::env::var_os("VOUY_DESIGN_SHOTS").map(|d| PathBuf::from(d).join("fx")) else { return };
    home();
    std::fs::create_dir_all(&dir).unwrap();
    use vouy_design_core::prefs::ThemeChoice::{Dark, Light};
    type Setup = fn(&mut Workspace, &mut gpui::Window, &mut gpui::Context<Workspace>);
    fn some(this: &mut Workspace, name: &str, kinds: &[u8]) {
        player(this);
        let id = named(this, name);
        let list: Vec<Effect> = kinds.iter().map(|k| crate::panels::right::design::effects::new_effect(*k)).collect();
        this.ed.edit_nodes(&[id], |n| n.effects = list.clone()).unwrap();
        this.ed.select([id]);
    }
    let shots: Vec<(&str, vouy_design_core::prefs::ThemeChoice, (f32, f32), Setup)> = vec![
        ("glass-dark", Dark, (1360., 900.), |this, _, _| player(this)),
        ("glass-light", Light, (1360., 900.), |this, _, _| player(this)),
        ("glass-narrow", Light, (960., 760.), |this, _, _| player(this)),
        ("glass-small", Dark, (820., 760.), |this, _, _| player(this)),
        ("glass-covered", Light, (1360., 900.), |this, _, _| {
            some(this, "Cover", &[4]);
        }),
        ("list-dark", Dark, (1360., 1300.), |this, _, _| some(this, "Card", &[0, 1, 5, 6])),
        ("list-light", Light, (1360., 1300.), |this, _, _| some(this, "Card", &[0, 1, 5, 6])),
        ("add", Dark, (1360., 900.), |this, _, _| {
            player(this);
            this.menu = Some((Menu::Choose(Choice::AddEffect), point(px(1130.), px(420.))));
        }),
        ("add-light", Light, (1360., 900.), |this, _, _| {
            player(this);
            this.menu = Some((Menu::Choose(Choice::AddEffect), point(px(1130.), px(420.))));
        }),
        ("effect-menu", Light, (1360., 900.), |this, _, _| {
            some(this, "Card", &[0, 1, 4]);
            this.menu = Some((Menu::Effect(1), point(px(1130.), px(520.))));
        }),
        ("blur-dark", Dark, (1360., 900.), |this, _, _| {
            some(this, "Cover", &[2]);
            let id = named(this, "Cover");
            this.ed.set_blur(&[id], BlurKind::Layer, 14., Some(ProgressiveBlur::DOWN)).unwrap();
            this.ed.select([id]);
        }),
        ("blur-light", Light, (1360., 900.), |this, _, _| {
            some(this, "Card", &[3]);
            let id = named(this, "Card");
            this.ed.set_blur(&[id], BlurKind::Background, 30., Some(ProgressiveBlur::DOWN)).unwrap();
        }),
        ("stroke-box", Light, (1360., 1100.), |this, _, _| {
            some(this, "Cover", &[]);
            let id = named(this, "Cover");
            this.ed
                .edit_nodes(&[id], |n| {
                    n.stroke = Stroke { paints: vec![Paint::solid(Color::WHITE)], weight: 4., dashes: vec![14., 8.], ..Default::default() };
                    n.stroke.side_weights = Some([4., 4., 8., 4.]);
                })
                .unwrap();
        }),
        ("stroke-line", Dark, (1360., 900.), |this, _, _| some(this, "Route", &[])),
        ("picture-dark", Dark, (1360., 1100.), |this, _, _| some(this, "Cover", &[])),
        ("picture-light", Light, (1360., 1100.), |this, _, _| some(this, "Cover", &[])),
        ("picture-tile-narrow", Dark, (960., 1100.), |this, _, _| {
            some(this, "Cover", &[]);
            let id = named(this, "Cover");
            this.ed.set_picture(&[id], &PictureChange::Mode(ImageScaleMode::Tile)).unwrap();
        }),
        ("crop-dark", Dark, (1360., 900.), |this, _, cx| {
            some(this, "Cover", &[]);
            this.start_crop(cx);
        }),
        ("crop-turned", Light, (1360., 900.), |this, _, cx| {
            some(this, "Cover", &[]);
            let id = named(this, "Cover");
            this.ed.set_picture(&[id], &PictureChange::Turn).unwrap();
            this.ed.rotate(&[id], 12.).unwrap();
            this.ed.select([id]);
            this.start_crop(cx);
        }),
        ("menu", Dark, (1360., 900.), |this, _, _| {
            player(this);
            this.menu = Some((Menu::Canvas(Vec2::new(100., 100.)), point(px(500.), px(120.))));
        }),
        ("mask", Light, (1360., 900.), |this, _, _| {
            player(this);
            let id = named(this, "Cover");
            let star = Node { kind: NodeKind::Ellipse(Default::default()), ..Node::frame(NodeId(0), Rect::new(186., 246., 118., 118.)) };
            let at = this.ed.doc.get(id).unwrap().parent.unwrap();
            let star = this.ed.insert(star, at, Some(1)).unwrap();
            this.ed.rename(star, "Round").unwrap();
            this.ed.use_as_mask(&[star, id]).unwrap();
            let inner = this.ed.doc.get(this.ed.selection()[0]).unwrap().children[0];
            this.ed.select([inner]);
        }),
    ];
    let mut cx = gpui::HeadlessAppContext::with_platform(
        std::sync::Arc::new(gpui_renderer_wgpu::CosmicTextSystem::new("fallback")),
        std::sync::Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(crate::start);
    for (name, theme, (w, h), setup) in shots {
        let window = cx.open_window(size(px(w), px(h)), |window, cx| crate::build(OpenRequest::default(), window, cx)).unwrap();
        cx.run_until_parked();
        cx.update_window(window.into(), |view, window, cx| {
            view.downcast::<Workspace>().unwrap().update(cx, |this, cx| {
                crate::theme::Theme::apply(theme, cx);
                this.ed = crate::workspace::blank(cx);
                this.tiles.reset();
                this.prefs = vouy_design_core::prefs::Prefs { theme, ..Default::default() };
                setup(this, window, cx);
                this.fit_pending = true;
                cx.notify();
            });
        })
        .unwrap();
        for _ in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(16));
            cx.advance_clock(std::time::Duration::from_millis(40));
            cx.update_window(window.into(), |_, window, _| window.refresh()).unwrap();
            cx.run_until_parked();
        }
        cx.capture_screenshot(window.into()).unwrap().save(dir.join(format!("{name}.png"))).unwrap();
        cx.update_window(window.into(), |_, window, _| window.remove_window()).unwrap();
    }
}
