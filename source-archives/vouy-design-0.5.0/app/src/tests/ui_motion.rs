//! The Animate mode, driven by the mouse and the keys.

use gpui::Bounds;
use vouy_design_core::doc::motion::edit::KeyRef;
use vouy_design_core::doc::motion::{AnimProperty, AnimValue, ClipRepeat, Ease};
use vouy_design_core::doc::*;
use vouy_design_core::ops::motion::Beat;

use super::*;
use crate::modes::Mode;
use crate::motion::save::{Form, Kept, css_below};
use crate::motion::timeline::{Line, ROW};
use crate::motion::{MotionCmd, Num};
use crate::panels::right::Prop;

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

fn run(view: &Entity<Workspace>, cx: &mut VisualTestContext, cmd: Cmd) {
    cx.update(|window, cx| view.update(cx, |this, cx| this.run(cmd, window, cx)));
    cx.run_until_parked();
}

/// A layer in the Animate mode of a tall window.
fn animate(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext, NodeId) {
    let (view, cx) = blank(cx);
    cx.simulate_resize(size(px(1400.), px(1700.)));
    let id = rectangle(&view, cx, (100., 100.), (200., 180.));
    run(&view, cx, Cmd::Mode(Mode::Animate));
    view.update(cx, |this, cx| {
        this.ed.set_timeline(2000, 60, false).unwrap();
        cx.notify();
    });
    cx.run_until_parked();
    (view, cx, id)
}

fn node(view: &Entity<Workspace>, cx: &mut VisualTestContext, id: NodeId) -> Node {
    view.read_with(cx, |this, _| this.ed.doc.get(id).unwrap().clone())
}

/// A place on a row of the timeline.
fn on_row(view: &Entity<Workspace>, cx: &mut VisualTestContext, row: usize, ms: f32) -> Point<Pixels> {
    let top = place(cx, "tracks").top();
    view.read_with(cx, |this, _| point(px(this.axis().x(ms)), top + px((row as f32 + 0.5) * ROW)))
}

fn slide(view: &Entity<Workspace>, cx: &mut VisualTestContext, from: (usize, f32), to: (usize, f32)) {
    let (a, b) = (on_row(view, cx, from.0, from.1), on_row(view, cx, to.0, to.1));
    pull(cx, a, b, Modifiers::default());
}

fn stand(view: &Entity<Workspace>, cx: &mut VisualTestContext, ms: f32) {
    let y = place(cx, "time-ruler").center().y;
    let x = view.read_with(cx, |this, _| this.axis().x(ms));
    cx.simulate_click(point(px(x), y), Modifiers { alt: true, ..Default::default() });
    cx.run_until_parked();
    view.read_with(cx, |this, _| assert!((this.motion.at.unwrap() - ms).abs() < 12., "{:?}", this.motion.at));
}

fn times(view: &Entity<Workspace>, cx: &mut VisualTestContext, id: NodeId, p: AnimProperty) -> Vec<u32> {
    node(view, cx, id).motion.track(p).map(|t| t.keys.iter().map(|k| k.time_ms).collect()).unwrap_or_default()
}

#[gpui::test]
fn one_click_makes_the_first_animation(cx: &mut TestAppContext) {
    let (view, cx, id) = animate(cx);
    let steps = view.read_with(cx, |this, _| this.ed.steps());
    press_at(cx, "first-animation");
    let clips = node(&view, cx, id).motion.clips.clone();
    assert!(!clips.is_empty());
    view.read_with(cx, |this, _| {
        assert_eq!(this.ed.steps(), steps + 1);
        assert_eq!(this.timeline_lines(), [Line::Layer(id)]);
        assert_eq!(this.motion.picked.len(), clips.len());
    });
    press(cx, "z");
    assert!(node(&view, cx, id).motion.is_empty());
    place(cx, "first-animation");
}

#[gpui::test]
fn moving_a_layer_at_a_moment_makes_keyframes(cx: &mut TestAppContext) {
    let (view, cx, id) = animate(cx);
    let before = node(&view, cx, id).transform;
    press_at(cx, "key-Position");
    stand(&view, cx, 1000.);
    drag(&view, cx, (150., 140.), (190., 160.), Modifiers::default());
    cx.run_until_parked();
    let n = node(&view, cx, id);
    assert_eq!(n.transform, before, "the design stays as it was");
    let keys = &n.motion.track(AnimProperty::Position).unwrap().keys;
    assert_eq!(keys.len(), 2, "{keys:?}");
    assert_eq!(keys[1].value, AnimValue::Vec2(Vec2::new(140., 120.)));
    // It is drawn and hit where it is shown.
    view.update(cx, |this, _| {
        let b = this.seeing(|this| this.ed.bounds(id).unwrap());
        assert_eq!((b.x, b.y), (140., 120.));
    });
    stand(&view, cx, 500.);
    view.update(cx, |this, _| {
        let x = this.seeing(|this| this.ed.bounds(id).unwrap().x);
        assert!(x > 100. && x < 140., "{x}");
        assert_eq!(this.ed.bounds(id).unwrap().x, 100., "and is back again");
    });
    // The arrow keys make one as well, and a field.
    cx.simulate_keystrokes("shift-right");
    assert_eq!(times(&view, cx, id, AnimProperty::Position).len(), 3);
    focus_field(&view, cx, Key::Num(Prop::Opacity));
    cx.simulate_input("40");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let n = node(&view, cx, id);
    assert_eq!(n.opacity, 1.);
    // The first key of a property is joined by one at the start with what was there.
    let keys: Vec<_> = n.motion.track(AnimProperty::Opacity).unwrap().keys.iter().map(|k| (k.time_ms, k.value)).collect();
    assert_eq!(keys, [(0, AnimValue::Scalar(1.)), (500, AnimValue::Scalar(0.4))]);
    press(cx, "z");
    press(cx, "z");
    press(cx, "z");
    assert_eq!(times(&view, cx, id, AnimProperty::Position), [0]);
}

#[gpui::test]
fn drawing_resizing_and_copying_at_a_moment(cx: &mut TestAppContext) {
    let (view, cx, id) = animate(cx);
    view.update(cx, |this, _| this.ed.set_key(id, AnimProperty::Position, 0, None, None).unwrap());
    view.update(cx, |this, _| {
        this.ed.set_key(id, AnimProperty::Position, 1000, Some(AnimValue::Vec2(Vec2::new(300., 100.))), None).unwrap();
    });
    let resting = node(&view, cx, id).transform;
    stand(&view, cx, 1000.);
    // What is drawn now is simply there.
    let new = rectangle(&view, cx, (100., 300.), (140., 340.));
    assert!(new != id && node(&view, cx, new).motion.is_empty());
    // The layer is taken where it is shown, by its corner.
    click(&view, cx, 350., 140.);
    assert_eq!(only(&view, cx), id);
    drag(&view, cx, (400., 180.), (440., 200.), Modifiers::default());
    let n = node(&view, cx, id);
    assert_eq!((n.size.x, n.size.y, n.transform), (100., 80., resting));
    assert_eq!(n.motion.track(AnimProperty::Width).unwrap().keys.last().unwrap().value, AnimValue::Scalar(140.));
    assert_eq!(n.motion.track(AnimProperty::Height).unwrap().keys.last().unwrap().value, AnimValue::Scalar(100.));
    press(cx, "z");
    assert!(node(&view, cx, id).motion.track(AnimProperty::Width).is_none());
    // A copy brings its animation and the first one stays.
    let count = view.read_with(cx, |this, _| this.ed.doc.nodes.len());
    let before = node(&view, cx, id);
    drag(&view, cx, (350., 140.), (350., 260.), Modifiers { alt: true, ..Default::default() });
    let copy = only(&view, cx);
    view.read_with(cx, |this, _| assert_eq!(this.ed.doc.nodes.len(), count + 1));
    assert_eq!(node(&view, cx, id), before);
    assert!(copy != id && !node(&view, cx, copy).motion.is_empty());
    view.update(cx, |this, _| {
        let b = this.seeing(|this| this.ed.bounds(copy).unwrap());
        assert_eq!((b.x.round(), b.y.round()), (300., 220.));
    });
}

#[gpui::test]
fn without_recording_the_design_changes(cx: &mut TestAppContext) {
    let (view, cx, id) = animate(cx);
    stand(&view, cx, 600.);
    press_at(cx, "record");
    drag(&view, cx, (150., 140.), (170., 140.), Modifiers::default());
    let n = node(&view, cx, id);
    assert!(n.motion.is_empty());
    assert_eq!((n.transform.tx, n.transform.ty), (120., 100.));
}

#[gpui::test]
fn keys_are_dragged_picked_and_removed(cx: &mut TestAppContext) {
    let (view, cx, id) = animate(cx);
    view.update(cx, |this, cx| {
        for (t, v) in [(0, 0.), (400, 1.), (1000, 0.5)] {
            this.ed.set_key(id, AnimProperty::Opacity, t, Some(AnimValue::Scalar(v)), None).unwrap();
        }
        this.motion.snap = false;
        this.motion.open.insert(id);
        cx.notify();
    });
    let (from, to) = (on_row(&view, cx, 1, 400.), on_row(&view, cx, 1, 600.));
    pull(cx, from, to, Modifiers::default());
    let moved = times(&view, cx, id, AnimProperty::Opacity);
    assert!((580..=620).contains(&moved[1]), "{moved:?}");
    view.read_with(cx, |this, _| assert_eq!(this.motion.picked, [Beat::Key(KeyRef::new(id, AnimProperty::Opacity, moved[1]))]));
    // Shift adds the last one, both go together.
    let last = on_row(&view, cx, 1, 1000.);
    cx.simulate_click(last, Modifiers { shift: true, ..Default::default() });
    slide(&view, cx, (1, moved[2] as f32), (1, moved[2] as f32 + 100.));
    let both = times(&view, cx, id, AnimProperty::Opacity);
    assert!(both[1].abs_diff(moved[1] + 100) < 20 && both[2].abs_diff(moved[2] + 100) < 20, "{both:?}");
    // Escape in the middle of a drag gives them back.
    let last = on_row(&view, cx, 1, both[2] as f32);
    cx.simulate_mouse_down(last, MouseButton::Left, Modifiers::default());
    let far = on_row(&view, cx, 1, 1500.);
    cx.simulate_mouse_move(far, MouseButton::Left, Modifiers::default());
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(last, MouseButton::Left, Modifiers::default());
    assert_eq!(times(&view, cx, id, AnimProperty::Opacity), both);
    // An area takes all of them, Delete removes the keys and leaves the layer.
    slide(&view, cx, (2, 1900.), (1, 200.));
    view.read_with(cx, |this, _| assert_eq!(this.motion.picked.len(), 2));
    cx.simulate_keystrokes("delete");
    assert_eq!(times(&view, cx, id, AnimProperty::Opacity), [0]);
    press(cx, "z");
    assert_eq!(times(&view, cx, id, AnimProperty::Opacity), both);
}

#[gpui::test]
fn clips_are_moved_trimmed_and_set(cx: &mut TestAppContext) {
    let (view, cx, id) = animate(cx);
    view.update(cx, |this, cx| {
        this.ed.add_preset(&[id], "Opacity", 0).unwrap();
        this.motion.snap = false;
        cx.notify();
    });
    let clip = |cx: &mut VisualTestContext| node(&view, cx, id).motion.clips[0].clone();
    let long = clip(cx).duration_ms as f32;
    slide(&view, cx, (0, long / 2.), (0, long / 2. + 300.));
    assert!(clip(cx).delay_ms.abs_diff(300) < 20 && clip(cx).duration_ms == long as u32);
    let end = clip(cx).delay_ms as f32 + long;
    let edge = on_row(&view, cx, 0, end);
    let far = on_row(&view, cx, 0, end + 400.);
    pull(cx, point(edge.x - px(2.), edge.y), far, Modifiers::default());
    assert!(clip(cx).duration_ms.abs_diff(long as u32 + 400) < 30, "{:?}", clip(cx));
    assert!(clip(cx).delay_ms.abs_diff(300) < 20);
    press_at(cx, "repeat-Times");
    assert_eq!(clip(cx).repeat, ClipRepeat::Times(2));
    focus_field(&view, cx, Key::Num(Prop::Motion(Num::Times)));
    cx.simulate_input("3");
    cx.simulate_keystrokes("enter");
    assert_eq!(clip(cx).repeat, ClipRepeat::Times(3));
    focus_field(&view, cx, Key::Num(Prop::Motion(Num::Start)));
    cx.simulate_input("50");
    cx.simulate_keystrokes("enter");
    assert_eq!(clip(cx).delay_ms, 50);
    press_at(cx, "pick-Ease");
    press_at(cx, "motion-2");
    assert_eq!(clip(cx).easing, Ease::PRESETS[2].1);
    press_at(cx, "remove-picked");
    assert!(node(&view, cx, id).motion.is_empty());
}

#[gpui::test]
fn a_curve_is_dragged_and_a_spring_bounces(cx: &mut TestAppContext) {
    let (view, cx, id) = animate(cx);
    view.update(cx, |this, cx| {
        this.motion.picked = this.ed.add_preset(&[id], "Opacity", 0).unwrap();
        this.ed.set_easing(&this.motion.picked, Ease::Linear, false).unwrap();
        cx.notify();
    });
    let area = place(cx, "ease");
    let from = point(area.left() + area.size.width * 0.3, area.bottom() - area.size.height * 0.33);
    pull(cx, from, point(area.right() - px(30.), area.bottom() - px(12.)), Modifiers::default());
    let e = node(&view, cx, id).motion.clips[0].easing;
    assert!(matches!(e, Ease::CustomBezier(c) if c[0] > 0.7 && c[1] < 0.2 && (c[2] - 0.7).abs() < 0.01), "{e:?}");
    view.update(cx, |this, cx| {
        this.ed.set_easing(&this.motion.picked, Ease::SpringGentle, false).unwrap();
        cx.notify();
    });
    focus_field(&view, cx, Key::Num(Prop::Motion(Num::Bounce)));
    cx.simulate_input("60");
    cx.simulate_keystrokes("enter");
    assert_eq!(node(&view, cx, id).motion.clips[0].easing.bounce().map(|b| (b * 100.).round()), Some(60.));
}

#[gpui::test]
fn space_plays_and_a_press_stops_without_a_change(cx: &mut TestAppContext) {
    let (view, cx, id) = animate(cx);
    view.update(cx, |this, _| this.ed.add_preset(&[id], "Slam", 0).map(|_| ()).unwrap());
    let before = view.read_with(cx, |this, _| serde_json::to_string(&this.ed.doc).unwrap());
    let revision = view.read_with(cx, |this, _| this.ed.rev());
    let tap = |cx: &mut VisualTestContext| {
        cx.simulate_keystrokes("space");
        cx.simulate_event(gpui::KeyUpEvent { keystroke: gpui::Keystroke::parse("space").unwrap() });
        cx.run_until_parked();
    };
    tap(cx);
    view.read_with(cx, |this, _| assert!(this.plays()));
    for _ in 0..4 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
    tap(cx);
    view.read_with(cx, |this, _| assert!(!this.plays() && this.motion.at.is_some()));
    tap(cx);
    click(&view, cx, 600., 100.);
    view.read_with(cx, |this, _| assert!(!this.plays()));
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes(".");
    view.read_with(cx, |this, _| assert_eq!(this.motion.at, Some(0.)));
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |this, _| {
        assert_eq!(this.motion.at, None);
        assert_eq!(serde_json::to_string(&this.ed.doc).unwrap(), before);
        assert_eq!(this.ed.rev(), revision);
    });
}

#[gpui::test]
fn space_and_a_drag_still_moves_the_view(cx: &mut TestAppContext) {
    let (view, cx, id) = animate(cx);
    view.update(cx, |this, _| this.ed.add_preset(&[id], "Slam", 0).map(|_| ()).unwrap());
    let before = view.read_with(cx, |this, _| this.view.offset);
    cx.simulate_keystrokes("space");
    drag(&view, cx, (400., 300.), (450., 300.), Modifiers::default());
    cx.simulate_event(gpui::KeyUpEvent { keystroke: gpui::Keystroke::parse("space").unwrap() });
    view.read_with(cx, |this, _| assert!(this.view.offset != before && !this.plays()));
}

#[gpui::test]
fn animations_are_copied_pasted_and_cleared(cx: &mut TestAppContext) {
    let (view, cx, id) = animate(cx);
    view.update(cx, |this, _| this.ed.add_preset(&[id], "Slam", 0).map(|_| ()).unwrap());
    let other = view.update(cx, |this, _| {
        let page = this.ed.page();
        this.ed.insert(Node::rectangle(NodeId(0), Rect::new(300., 100., 50., 50.)), page, None).unwrap()
    });
    view.update(cx, |this, _| this.ed.select([id]));
    run(&view, cx, Cmd::Motion(MotionCmd::Copy));
    view.update(cx, |this, _| this.ed.select([other]));
    run(&view, cx, Cmd::Motion(MotionCmd::Paste));
    assert_eq!(node(&view, cx, other).motion.clips.len(), node(&view, cx, id).motion.clips.len());
    run(&view, cx, Cmd::Motion(MotionCmd::Clear));
    assert!(node(&view, cx, other).motion.is_empty() && !node(&view, cx, id).motion.is_empty());
}

#[gpui::test]
fn other_modes_show_the_design_as_it_rests(cx: &mut TestAppContext) {
    let (view, cx, id) = animate(cx);
    view.update(cx, |this, _| this.ed.add_preset(&[id], "Slam", 0).map(|_| ()).unwrap());
    stand(&view, cx, 0.);
    run(&view, cx, Cmd::Mode(Mode::Design));
    view.read_with(cx, |this, _| {
        assert_eq!((this.motion.at, this.moment(), this.ed.pose()), (None, None, None));
        assert_eq!(this.timeline_height(), 0.);
    });
    drag(&view, cx, (150., 140.), (170., 140.), Modifiers::default());
    assert_eq!(boxed(&view, cx, id)[0], 120);
    assert!(node(&view, cx, id).motion.tracks.is_empty());
}

#[gpui::test]
fn the_timeline_zooms_scrolls_and_grows(cx: &mut TestAppContext) {
    let (view, cx, id) = animate(cx);
    view.update(cx, |this, _| this.ed.add_preset(&[id], "Slam", 0).map(|_| ()).unwrap());
    let p = place(cx, "time-ruler").center();
    let (held, scale) = view.read_with(cx, |this, _| (this.axis().ms(f32::from(p.x)), this.axis().scale));
    let wheel = |cx: &mut VisualTestContext, x: f32, y: f32, modifiers: Modifiers| {
        cx.simulate_event(gpui::ScrollEvent { position: p, delta: gpui::ScrollDelta::Pixels(point(px(x), px(y))), modifiers, ..Default::default() });
        cx.run_until_parked();
    };
    wheel(cx, 0., 60., Modifiers { control: true, ..Default::default() });
    view.read_with(cx, |this, _| {
        assert!(this.axis().scale > scale * 1.5);
        assert!((this.axis().ms(f32::from(p.x)) - held).abs() < 1.);
    });
    let from = view.read_with(cx, |this, _| this.axis().from);
    wheel(cx, -40., 0., Modifiers::default());
    view.read_with(cx, |this, _| assert!(this.axis().from > from));
    wheel(cx, 0., -900., Modifiers { control: true, ..Default::default() });
    wheel(cx, 0., -900., Modifiers { control: true, ..Default::default() });
    view.read_with(cx, |this, _| assert_eq!(this.motion.scale, None));

    let high = view.read_with(cx, |this, _| this.timeline_height());
    let grip = place(cx, "timeline-grip").center();
    pull(cx, grip, point(grip.x, grip.y - px(80.)), Modifiers::default());
    view.read_with(cx, |this, _| assert_eq!(this.timeline_height(), high + 80.));
    focus_field(&view, cx, Key::Num(Prop::Motion(Num::Length)));
    cx.simulate_input("3.5");
    cx.simulate_keystrokes("enter");
    view.read_with(cx, |this, _| assert_eq!(this.ed.timeline().duration_ms, 3500));
}

#[gpui::test]
fn animations_are_written_to_files_and_nothing_is_replaced(cx: &mut TestAppContext) {
    let (view, cx, id) = animate(cx);
    let dir = home().join("films");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let doc = view.update(cx, |this, cx| {
        cx.notify();
        this.ed.add_preset(&[id], "Opacity", 0).unwrap();
        this.ed.set_timeline(500, 60, false).unwrap();
        assert_eq!(this.film_subject(), Some(id));
        this.ed.doc.clone()
    });
    let kept = Kept { doc: doc.clone(), id, form: Form::Pictures, scale: 0.5, fps: 12, paper: Color::WHITE, clear: false, watch: Default::default() };
    assert!(kept.write(&dir, false).unwrap().starts_with("Saved "));
    let count = std::fs::read_dir(&dir).unwrap().count();
    assert!((5..=8).contains(&count), "{count}");
    assert!(kept.write(&dir, true).unwrap_err().contains("already exists"));
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), count);
    let gif = dir.join("a.gif");
    let kept = Kept { form: Form::Gif, ..kept };
    kept.write(&gif, false).unwrap();
    assert!(std::fs::read(&gif).unwrap().starts_with(b"GIF89a"));
    assert!(kept.write(&gif, false).is_err() && kept.write(&gif, true).is_ok());
    let kept = Kept { form: Form::Svg, ..kept };
    kept.write(&dir.join("a.svg"), false).unwrap();
    assert!(std::fs::read_to_string(dir.join("a.svg")).unwrap().contains("@keyframes"));
    assert!(css_below(&doc, id).unwrap().contains("@keyframes"));
    press_at(cx, "form-CSS");
    press_at(cx, "save-motion");
    assert!(cx.read_from_clipboard().and_then(|c| c.text()).unwrap().contains("@keyframes"));
}

#[gpui::test]
fn a_video_is_saved_from_the_menu_and_the_panel(cx: &mut TestAppContext) {
    use vouy_design_core::video::{Kind, find_ffmpeg};
    let (view, cx, id) = animate(cx);
    let dir = home().join("videos");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let video = Cmd::Motion(MotionCmd::Video);
    view.read_with(cx, |this, _| assert!(!this.can(video)));
    view.update(cx, |this, _| {
        this.ed.add_preset(&[id], "Opacity", 0).unwrap();
        this.ed.set_timeline(300, 60, false).unwrap();
    });
    run(&view, cx, Cmd::Mode(Mode::Design));
    run(&view, cx, video);
    view.read_with(cx, |this, _| assert!(this.mode == Mode::Animate && this.motion.save.form == Form::Video(Kind::Mp4)));
    if find_ffmpeg().is_none() {
        println!("skipped: ffmpeg is not installed");
        assert!(!cx.did_prompt_for_new_path());
        return;
    }
    cx.executor().allow_parking();
    let wait = |view: &Entity<Workspace>, cx: &mut VisualTestContext| {
        for _ in 0..600 {
            cx.run_until_parked();
            if view.read_with(cx, |this, _| !this.motion.save.busy) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        view.read_with(cx, |this, _| assert!(!this.motion.save.busy && this.motion.save.watch.is_none()));
    };
    cx.simulate_new_path_selection(|_| Some(dir.join("a.mp4")));
    wait(&view, cx);
    assert_eq!(&std::fs::read(dir.join("a.mp4")).unwrap()[4..8], b"ftyp");

    press_at(cx, "form-WebM");
    press_at(cx, "back-Transparent");
    press_at(cx, "save-motion");
    // The ending is added, and a file that has this name already stays.
    std::fs::write(dir.join("b.webm"), "mine").unwrap();
    cx.simulate_new_path_selection(|_| Some(dir.join("b")));
    wait(&view, cx);
    assert_eq!(std::fs::read(dir.join("b.webm")).unwrap(), b"mine");
    press_at(cx, "save-motion");
    cx.simulate_new_path_selection(|_| Some(dir.join("c.webm")));
    wait(&view, cx);
    assert!(std::fs::read(dir.join("c.webm")).unwrap().starts_with(&[0x1a, 0x45, 0xdf, 0xa3]));
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3);
}

#[gpui::test]
fn every_control_of_the_animate_mode_has_a_name(cx: &mut TestAppContext) {
    let (view, cx, id) = animate(cx);
    cx.simulate_accessibility_activation();
    let mut nameless = Vec::new();
    for step in 0..4 {
        view.update(cx, |this, cx| {
            match step {
                1 => this.motion.picked = this.ed.add_preset(&[id], "Rise", 0).unwrap(),
                2 => this.toggle_keys(&[AnimProperty::Position], cx),
                3 => {
                    this.motion.open.insert(id);
                    let _ = this.ed.set_easing(&this.motion.picked, Ease::SpringQuick, false);
                }
                _ => {}
            }
            cx.notify();
        });
        for c in super::together::controls(cx) {
            let control = ["Button", "Tab", "Switch", "ComboBox", "RadioButton", "TextInput", "Slider", "MenuItem", "ListItem", "TreeItem"];
            if control.contains(&c.role.as_str()) && c.name.is_none() {
                nameless.push(format!("{step}: {}", c.text));
            }
        }
    }
    assert!(nameless.is_empty(), "controls without a name:\n{}", nameless.join("\n"));
}

/// Timing of an animation in a large design. Run with
/// `cargo test -p vouy-design --config 'profile.dev.opt-level=2' a_large_design_plays -- --ignored --nocapture`
#[gpui::test]
#[ignore]
fn a_large_design_plays(cx: &mut TestAppContext) {
    let (view, cx, _) = animate(cx);
    view.update(cx, |this, _| {
        let page = this.ed.page();
        let ids: Vec<NodeId> = (0..5000u32)
            .map(|i| {
                let r = Rect::new((i % 100) as f32 * 14., (i / 100) as f32 * 18., 12., 14.);
                this.ed.insert(Node::rectangle(NodeId(0), r), page, None).unwrap()
            })
            .collect();
        this.ed.add_preset(&ids[2000..2050], "Spin", 0).unwrap();
        this.ed.set_timeline(60_000, 60, true).unwrap();
    });
    cx.run_until_parked();
    let mut times = Vec::new();
    for i in 0..40 {
        view.update(cx, |this, cx| this.stand_at(Some(i as f32 * 17.), cx));
        let now = std::time::Instant::now();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        times.push(now.elapsed().as_secs_f64() * 1000.);
    }
    println!("ms a picture: {times:.1?}");
}

fn screen(this: &mut Workspace) -> Vec<NodeId> {
    let page = this.ed.page();
    let hex = |h: &str| Color::from_hex(h).unwrap();
    let mut put = |parent: NodeId, name: &str, r: [f32; 4], radius: f32, fill: &str| {
        let mut n = Node { kind: NodeKind::Rectangle, ..Node::frame(NodeId(0), Rect::new(r[0], r[1], r[2], r[3])) };
        (n.name, n.corner_radii, n.fills) = (name.into(), [radius; 4], vec![Paint::solid(hex(fill))]);
        this.ed.insert(n, parent, None).unwrap()
    };
    let frame = put(page, "Welcome", [0., 0., 420., 300.], 24., "#101319");
    this.ed.edit_nodes(&[frame], |n| n.kind = NodeKind::Frame(Default::default())).unwrap();
    let mut put = |parent: NodeId, name: &str, r: [f32; 4], radius: f32, fill: &str| {
        let mut n = Node { kind: NodeKind::Rectangle, ..Node::frame(NodeId(0), Rect::new(r[0], r[1], r[2], r[3])) };
        (n.name, n.corner_radii, n.fills) = (name.into(), [radius; 4], vec![Paint::solid(hex(fill))]);
        this.ed.insert(n, parent, None).unwrap()
    };
    vec![
        put(frame, "Mark", [32., 32., 72., 72.], 20., "#7C5CFF"),
        put(frame, "Title", [32., 128., 250., 28.], 8., "#F4F5F7"),
        put(frame, "Line", [32., 170., 330., 14.], 7., "#3A404C"),
        put(frame, "Button", [32., 220., 140., 44.], 22., "#2BD4A0"),
    ]
}

fn film(this: &mut Workspace, window: &mut gpui::Window, cx: &mut gpui::Context<Workspace>) {
    let ids = screen(this);
    this.run(Cmd::Mode(Mode::Animate), window, cx);
    for (i, id) in ids[..3].iter().enumerate() {
        this.motion.picked = this.ed.add_preset(&[*id], ["Slam", "Rise", "Opacity"][i], i as u32 * 180).unwrap();
    }
    for (t, x) in [(400, -160.), (1100, 32.)] {
        this.ed.set_key(ids[3], AnimProperty::Position, t, Some(AnimValue::Vec2(Vec2::new(x, 220.))), Some(Ease::EaseOut)).unwrap();
    }
    this.ed.set_key(ids[3], AnimProperty::FillColor, 1100, None, None).unwrap();
    this.ed.set_key(ids[3], AnimProperty::FillColor, 1700, Some(AnimValue::Color(Color::from_hex("#7C5CFF").unwrap())), None).unwrap();
    this.motion.open.extend([ids[1], ids[3]]);
    this.ed.select([ids[2]]);
}

#[test]
fn pictures_of_animations() {
    let Some(dir) = std::env::var_os("VOUY_DESIGN_SHOTS").map(|d| PathBuf::from(d).join("motion")) else { return };
    home();
    std::fs::create_dir_all(&dir).unwrap();
    use vouy_design_core::prefs::ThemeChoice::{Dark, Light};
    type Setup = fn(&mut Workspace, &mut gpui::Window, &mut gpui::Context<Workspace>);
    let shots: Vec<(&str, vouy_design_core::prefs::ThemeChoice, (f32, f32), Setup)> = vec![
        ("empty-light", Light, (1360., 900.), |this, window, cx| {
            screen(this);
            this.ed.select([]);
            this.run(Cmd::Mode(Mode::Animate), window, cx);
        }),
        ("clip-light", Light, (1360., 900.), film),
        ("clip-dark", Dark, (1360., 1400.), film),
        ("moment-dark", Dark, (1360., 900.), |this, window, cx| {
            film(this, window, cx);
            this.stand_at(Some(700.), cx);
            let id = this.ed.animated().pop().unwrap();
            this.ed.select([id]);
            this.motion.picked = vec![Beat::Key(KeyRef::new(id, AnimProperty::Position, 400))];
            this.ed.set_easing(&this.motion.picked, Ease::SpringBouncy, false).unwrap();
        }),
        ("moment-light", Light, (1360., 1400.), |this, window, cx| {
            film(this, window, cx);
            this.stand_at(Some(500.), cx);
            this.motion.picked.clear();
        }),
        ("several-dark", Dark, (1360., 900.), |this, window, cx| {
            film(this, window, cx);
            this.motion.picked.clear();
            let ids = this.ed.animated();
            this.ed.select(ids);
        }),
        ("video-light", Light, (1360., 1400.), |this, window, cx| {
            film(this, window, cx);
            this.motion.picked.clear();
            this.motion.save.form = Form::Video(vouy_design_core::video::Kind::Webm);
        }),
        ("narrow-light", Light, (960., 760.), film),
        ("small-dark", Dark, (820., 700.), film),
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
