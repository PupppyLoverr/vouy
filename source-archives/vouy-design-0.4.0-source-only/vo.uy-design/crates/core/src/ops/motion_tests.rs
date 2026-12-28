use vds_doc::motion::edit::KeyRef;
use vds_doc::motion::{AnimProperty as P, AnimValue as V, ClipMode, ClipRepeat, Ease, NodeMotion, find_preset};
use vds_doc::*;

use super::motion::{Beat, start_of};
use super::{Film, Placement, Pose, place_in};
use crate::editor::Editor;

fn with(count: usize) -> (Editor, Vec<NodeId>) {
    let mut e = Editor::blank("t");
    let page = e.page();
    let ids = (0..count)
        .map(|i| {
            let mut n = Node::rectangle(NodeId(0), Rect::new(10. + 100. * i as f32, 20., 80., 40.));
            n.fills = vec![Paint::solid(Color::rgb(255, 0, 0))];
            e.insert(n, page, None).unwrap()
        })
        .collect();
    e.mark_saved();
    (e, ids)
}

fn at(e: &Editor, id: NodeId) -> (f32, f32) {
    let t = e.node(id).unwrap().transform;
    (t.tx, t.ty)
}

fn motion(e: &Editor, id: NodeId) -> NodeMotion {
    e.node(id).unwrap().motion.clone().into_inner()
}

fn json(e: &Editor) -> String {
    e.doc.to_json().unwrap()
}

#[test]
fn presets_are_one_step_and_the_timeline_grows() {
    let (mut e, ids) = with(2);
    let before = json(&e);
    let made = e.add_preset(&ids, "rise", 1800).unwrap();
    assert_eq!(made.len(), 4);
    assert_eq!(e.timeline().duration_ms, 2600);
    assert_eq!(e.animated(), ids);
    e.undo().unwrap();
    assert_eq!(json(&e), before);
    assert!(!e.can_undo() || !e.is_dirty());
    assert!(e.add_preset(&ids, "nope", 0).unwrap_err().to_string().contains("Rise"));
    assert!(e.add_preset(&ids, "Rise", u32::MAX).is_err());
    assert_eq!(json(&e), before);
}

#[test]
fn keys_and_clips_move_stretch_and_go() {
    let (mut e, ids) = with(1);
    let id = ids[0];
    e.set_key(id, P::Opacity, 100, Some(V::Scalar(0.)), None).unwrap();
    e.set_key(id, P::Opacity, 500, Some(V::Scalar(1.)), None).unwrap();
    let clip = e.add_preset(&[id], "Pop", 300).unwrap()[0];
    let all = [Beat::Key(KeyRef::new(id, P::Opacity, 100)), Beat::Key(KeyRef::new(id, P::Opacity, 500)), clip];
    // None goes before the start, and the distances stay.
    let moved = e.move_beats(&all, -400, false).unwrap();
    assert_eq!(motion(&e, id).key_times(), [0, 400]);
    assert_eq!(motion(&e, id).clips[0].delay_ms, 200);
    let moved = e.stretch_beats(&moved, 0, 2., false).unwrap();
    assert_eq!(motion(&e, id).key_times(), [0, 800]);
    assert_eq!((motion(&e, id).clips[0].delay_ms, motion(&e, id).clips[0].duration_ms), (400, 400));
    e.set_easing(&moved, Ease::SpringBouncy, false).unwrap();
    assert_eq!(motion(&e, id).tracks[0].keys[0].easing, Ease::SpringBouncy);
    assert_eq!(motion(&e, id).clips[0].easing, Ease::SpringBouncy);
    e.remove_beats(&moved[..1]).unwrap();
    assert_eq!(motion(&e, id).key_times(), [800]);
    e.clear_motion(&[id]).unwrap();
    assert!(motion(&e, id).is_empty());
}

#[test]
fn a_live_move_starts_over_and_is_one_step() {
    let (mut e, ids) = with(1);
    e.set_key(ids[0], P::Rotation, 100, Some(V::Scalar(5.)), None).unwrap();
    let steps = e.steps();
    let key = [Beat::Key(KeyRef::new(ids[0], P::Rotation, 100))];
    for by in [10, 50, 30] {
        e.move_beats(&key, by, true).unwrap();
    }
    assert!(e.commit_live());
    assert_eq!(motion(&e, ids[0]).key_times(), [130]);
    assert_eq!(e.steps(), steps + 1);
}

#[test]
fn wrong_values_are_refused() {
    let (mut e, ids) = with(1);
    let id = ids[0];
    let before = json(&e);
    assert!(e.set_key(id, P::Opacity, 0, Some(V::Scalar(f32::NAN)), None).is_err());
    assert!(e.set_key(id, P::Opacity, 0, Some(V::Vec2(Vec2::ZERO)), None).is_err());
    assert!(e.set_key(id, P::ShadowX, 0, None, None).is_err(), "there is no shadow");
    assert!(e.set_key(e.page(), P::Opacity, 0, None, None).is_err());
    assert!(e.set_key(id, P::Opacity, 700_000, None, None).is_err());
    assert!(e.set_timeline(0, 60, false).is_err() && e.set_timeline(1000, 0, false).is_err());
    assert!(e.stagger(&ids, 100).is_err());
    assert_eq!(json(&e), before);
    e.set_locked(&[id], true).unwrap();
    assert!(e.add_preset(&[id], "Rise", 0).is_err());
}

#[test]
fn staggered_layers_start_one_after_the_other() {
    let (mut e, ids) = with(3);
    e.add_preset(&ids, "Rise", 200).unwrap();
    let order = e.reading_order(&[ids[2], ids[0], ids[1]]);
    assert_eq!(order, ids);
    e.stagger(&order, 80).unwrap();
    let starts: Vec<_> = ids.iter().map(|id| start_of(&motion(&e, *id)).unwrap()).collect();
    assert_eq!(starts, [200, 280, 360]);
}

#[test]
fn a_pasted_path_starts_where_the_layer_is() {
    let (mut e, ids) = with(2);
    e.set_key(ids[0], P::Position, 0, None, None).unwrap();
    e.set_key(ids[0], P::Position, 400, Some(V::Vec2(Vec2::new(50., 20.))), None).unwrap();
    e.paste_motion(&ids[1..], &motion(&e, ids[0]), Vec2::new(10., 20.)).unwrap();
    let t = motion(&e, ids[1]);
    assert_eq!(t.tracks[0].keys.iter().map(|k| k.value).collect::<Vec<_>>(), [V::Vec2(Vec2::new(110., 20.)), V::Vec2(Vec2::new(150., 20.))]);
    assert!(e.paste_motion(&ids, &NodeMotion::default(), Vec2::ZERO).is_err());
}

#[test]
fn a_layer_takes_its_keyframes_along() {
    let (mut e, ids) = with(1);
    let id = ids[0];
    e.set_key(id, P::Position, 0, None, None).unwrap();
    e.nudge(&[id], 7., -3.).unwrap();
    assert_eq!(motion(&e, id).tracks[0].keys[0].value, V::Vec2(Vec2::new(17., 17.)));
    e.undo().unwrap();
    assert_eq!(motion(&e, id).tracks[0].keys[0].value, V::Vec2(Vec2::new(10., 20.)));
}

#[test]
fn a_moved_neighbour_in_auto_layout_shifts_the_path() {
    let (mut e, ids) = with(2);
    let frame = e.wrap_in_auto_layout(&ids).unwrap();
    assert!(e.node(frame).unwrap().children.len() == 2);
    e.set_key(ids[1], P::Position, 0, None, None).unwrap();
    let was = at(&e, ids[1]);
    e.edit_nodes(&[ids[0]], |n| n.size.x += 30.).unwrap();
    let now = at(&e, ids[1]);
    assert_eq!(now.0, was.0 + 30.);
    assert_eq!(motion(&e, ids[1]).tracks[0].keys[0].value, V::Vec2(Vec2::new(now.0, now.1)));
}

#[test]
fn looking_at_a_moment_changes_nothing() {
    let (mut e, ids) = with(1);
    e.add_preset(&ids, "Rise", 0).unwrap();
    let (before, rev) = (json(&e), e.rev());
    let stored = e.show_at(0.);
    assert_eq!((at(&e, ids[0]), e.node(ids[0]).unwrap().opacity), ((10., 80.), 0.));
    assert_ne!(e.rev(), rev);
    e.put_back(stored);
    assert_eq!((json(&e), e.rev()), (before, rev));
}

#[test]
fn recording_writes_keys_and_leaves_the_design() {
    let (mut e, ids) = with(2);
    let id = ids[0];
    e.select([id]);
    e.set_pose(Some(Pose { time_ms: 500., record: true }));
    e.nudge(&[id], 40., 0.).unwrap();
    assert_eq!(at(&e, id), (10., 20.));
    let t = motion(&e, id);
    assert_eq!(t.tracks.len(), 1);
    assert_eq!(
        t.tracks[0].keys.iter().map(|k| (k.time_ms, k.value)).collect::<Vec<_>>(),
        [(0, V::Vec2(Vec2::new(10., 20.))), (500, V::Vec2(Vec2::new(50., 20.)))]
    );
    // The next edit starts from what is shown.
    e.nudge(&[id], 1., 0.).unwrap();
    assert_eq!(motion(&e, id).tracks[0].keys[1].value, V::Vec2(Vec2::new(51., 20.)));
    e.edit_nodes(&[id], |n| n.opacity = 0.5).unwrap();
    e.edit_nodes(&[id], |n| n.fills = vec![Paint::solid(Color::rgb(0, 0, 255))]).unwrap();
    let n = e.node(id).unwrap();
    assert_eq!((n.opacity, n.fills.clone()), (1., vec![Paint::solid(Color::rgb(255, 0, 0))]));
    assert!(n.motion.track(P::Opacity).is_some() && n.motion.track(P::FillColor).is_some());
    // What can not be animated is an edit like any other.
    e.rename(id, "Box").unwrap();
    assert_eq!(e.node(id).unwrap().name, "Box");
    e.set_pose(None);
    e.undo().unwrap();
    e.undo().unwrap();
    assert!(e.node(id).unwrap().motion.track(P::FillColor).is_none());
}

#[test]
fn live_drags_record_too_and_end_as_one_step() {
    let (mut e, ids) = with(1);
    let id = ids[0];
    e.select([id]);
    e.set_pose(Some(Pose { time_ms: 300., record: true }));
    let steps = e.steps();
    for x in [20., 90., 60.] {
        e.preview(|doc, ed| place_in(doc, ed, id, &Placement { x: Some(x), ..Default::default() }));
        assert_eq!(at(&e, id), (10., 20.));
    }
    e.commit_live();
    assert_eq!(e.steps(), steps + 1);
    assert_eq!(motion(&e, id).tracks[0].keys[1].value, V::Vec2(Vec2::new(60., 20.)));
}

#[test]
fn without_recording_the_design_moves_by_the_same_amount() {
    let (mut e, ids) = with(1);
    let id = ids[0];
    e.select([id]);
    e.add_preset(&[id], "Rise", 0).unwrap();
    e.set_pose(Some(Pose { time_ms: 0., record: false }));
    e.nudge(&[id], 5., 5.).unwrap();
    assert_eq!((at(&e, id), e.node(id).unwrap().opacity), ((15., 25.), 1.));
    assert!(motion(&e, id).tracks.is_empty());
    // A property that has keyframes gets more of them.
    e.set_key(id, P::Rotation, 0, Some(V::Scalar(0.)), None).unwrap();
    e.preview(|doc, ed| place_in(doc, ed, id, &Placement { rotation: Some(30.), ..Default::default() }));
    e.commit_live();
    let t = motion(&e, id);
    assert!(matches!(t.track(P::Rotation).unwrap().keys[0].value, V::Scalar(r) if (r.abs() - 30.).abs() < 0.01), "{t:?}");
    assert_eq!(e.node(id).unwrap().transform.rotation_rad(), 0.);
}

#[test]
fn instances_keep_their_own_animation() {
    let (mut e, ids) = with(1);
    let main = e.create_component(ids[0]).unwrap();
    let copy = e.create_instance(main, e.page(), Vec2::new(300., 300.)).unwrap();
    e.add_preset(&[copy], "Pop", 0).unwrap();
    e.edit_nodes(&[main], |n| n.opacity = 0.5).unwrap();
    assert_eq!(motion(&e, copy).clips.len(), 1);
    let inner = e.node(copy).unwrap().children.first().copied();
    if let Some(inner) = inner {
        assert!(e.add_preset(&[inner], "Pop", 0).is_err());
    }
}

#[test]
fn files_with_strange_animations_are_put_right() {
    let (mut e, ids) = with(1);
    e.add_preset(&ids, "Rise", 0).unwrap();
    let n = e.doc.get_mut(ids[0]).unwrap();
    n.motion.clips[0].delay_ms = u32::MAX;
    n.motion.clips[0].duration_ms = 0;
    n.motion.clips[0].amount = 1e30;
    n.motion.ensure_track(P::Width).set_key(4_000_000_000, V::Scalar(1e30), None);
    super::motion::mend(&mut n.motion);
    let m = &e.doc.get(ids[0]).unwrap().motion;
    assert_eq!((m.clips[0].delay_ms, m.clips[0].duration_ms, m.clips[0].amount), (600_000, 1, 1e6));
    assert_eq!(m.tracks[0].keys[0].value, V::Scalar(1e6));
}

#[test]
fn a_film_has_room_for_the_whole_way() {
    let (mut e, ids) = with(2);
    e.add_preset(&ids[..1], "Sweep", 0).unwrap();
    assert!(Film::new(&e.doc, ids[1]).is_err(), "nothing moves");
    e.set_timeline(400, 60, false).unwrap();
    let mut f = Film::new(&e.doc, ids[0]).unwrap();
    assert_eq!(f.size(), (280., 40.));
    let last = f.picture(400., 1.).unwrap();
    assert_eq!((last.width(), last.pixel(240, 20).unwrap().alpha(), last.pixel(20, 20).unwrap().alpha()), (280, 255, 0));
    assert_eq!(f.picture(0., 1.).unwrap().pixel(20, 20).unwrap().alpha(), 0);
    let all = f.pictures(10, 0.5).unwrap();
    assert_eq!(all.len(), 5);
    assert!(crate::play::encode_gif_resting(&all, 10, 40).unwrap().starts_with(b"GIF89a"));
    let (one_by_one, count) = f.gif(10, 0.5).unwrap();
    assert_eq!((one_by_one, count), (crate::play::encode_gif_resting(&all, 10, 80).unwrap(), 5));
    let (strip, times) = f.strip(4, 800.).unwrap();
    assert!(strip.width() <= 800 && times.len() == 4);
    assert!(f.pictures(60, 100.).is_err() && f.pictures(0, 1.).is_err());
}

#[test]
fn an_svg_moves_by_itself() {
    let (mut e, ids) = with(2);
    let frame = e.frame_around(&ids).unwrap();
    e.rename(ids[0], "A <b>").unwrap();
    e.add_preset(&ids[..1], "Rise", 0).unwrap();
    e.set_key(ids[1], P::Width, 0, None, None).unwrap();
    let (svg, lost) = Film::new(&e.doc, frame).unwrap().svg();
    let class = format!("m{}", ids[0].0);
    assert!(svg.contains(&format!("<g class=\"{class}\"><g data-name=\"A &lt;b&gt;\"")), "{svg}");
    assert!(svg.contains(&format!(".{class} {{ transform-origin: 40px 20px; }}")) && svg.contains("@keyframes"), "{svg}");
    assert_eq!(svg.matches("<g").count(), svg.matches("</g>").count());
    assert_eq!(lost, ["Width"]);
}

#[test]
fn clips_are_changed_one_by_one() {
    let (mut e, ids) = with(1);
    e.add_preset(&ids, "Rise", 0).unwrap();
    e.change_clip(ids[0], 0, false, |c| (c.mode, c.amount) = (ClipMode::Out, 33.)).unwrap();
    assert_eq!(motion(&e, ids[0]).clips[0].amount, 33.);
    assert!(e.change_clip(ids[0], 77, false, |_| {}).is_err());
    e.show_clip(ids[0], 1, false).unwrap();
    assert!(!motion(&e, ids[0]).clips[1].visible);
    assert!(find_preset("Rise").is_some());
}

#[test]
fn a_preset_that_repeats_can_play_once() {
    let (mut e, ids) = with(1);
    e.add_preset_once(&ids, "Pulse", 100).unwrap();
    e.add_preset_once(&ids, "Tick", 0).unwrap();
    for c in &motion(&e, ids[0]).clips {
        assert_eq!(c.repeat, if c.yoyo { ClipRepeat::Times(2) } else { ClipRepeat::Once });
        let end = c.total_ms().unwrap() as f32 + 1.;
        assert!(end <= e.timeline().duration_ms as f32 + 1.);
    }
    assert!(e.undo().unwrap() && e.undo().unwrap() && motion(&e, ids[0]).is_empty());
}

#[test]
fn several_clips_change_together_and_stay_in_range() {
    let (mut e, ids) = with(2);
    let made = e.add_preset(&ids, "Rise", 0).unwrap();
    e.change_clips(&made, true, |c| c.duration_ms = 700).unwrap();
    e.change_clips(&made, true, |c| (c.duration_ms, c.id) = (900, 7)).unwrap();
    e.commit_live();
    assert!(ids.iter().all(|id| motion(&e, *id).clips.iter().all(|c| c.duration_ms == 900 && c.id != 7)));
    e.undo().unwrap();
    assert!(ids.iter().all(|id| motion(&e, *id).clips.iter().all(|c| c.duration_ms != 900)));
    e.change_clips(&made, false, |c| (c.amount, c.duration_ms) = (f32::NAN, 0)).unwrap();
    assert!(motion(&e, ids[0]).clips.iter().all(|c| c.amount.is_finite() && c.duration_ms > 0));
}

#[test]
fn keys_are_set_from_what_is_shown() {
    let (mut e, ids) = with(2);
    e.set_keys(&ids, P::Position, 0, false, |v| v).unwrap();
    e.set_keys(&ids, P::Position, 500, false, |v| V::Vec2(Vec2::new(v.vec2().unwrap().x + 40., 0.))).unwrap();
    assert_eq!(motion(&e, ids[1]).tracks[0].keys[1].value, V::Vec2(Vec2::new(150., 0.)));
    assert!(e.set_keys(&ids, P::Opacity, 0, false, |_| V::Scalar(f32::NAN)).is_err());
    // There is no shadow whose place could change, so nothing happens.
    e.set_keys(&ids, P::ShadowX, 0, false, |v| v).unwrap();
    assert_eq!(motion(&e, ids[0]).tracks.len(), 1);
}
