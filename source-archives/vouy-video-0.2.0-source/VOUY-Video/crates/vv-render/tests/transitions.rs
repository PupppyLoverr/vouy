//! Transitions, optical flow, tracking, lookup tables and scopes.

use serde_json::json;
use vv_core::ParamMap;
use vv_core::registry::{self, ParamKind, TRANSITIONS};
use vv_frame::{Frame, Px, luma};
use vv_render::Params;
use vv_render::flow;
use vv_render::lut::Lut;
use vv_render::scopes::{Scope, draw, read};
use vv_render::track::{CameraPath, PlaneTracker, PointTracker, camera_match, camera_step, chain, undo, zoom_needed};
use vv_render::transitions::{TransitionContext, apply};

fn settings(pairs: &[(&str, serde_json::Value)]) -> ParamMap {
    pairs.iter().map(|(k, v)| (k.to_string(), vv_core::value::Param { value: serde_json::from_value(v.clone()).unwrap(), keys: vec![], expr: None, from: 0 })).collect()
}

fn run(kind: &str, from: &Frame, to: &Frame, t: f32, map: &ParamMap, draft: bool) -> Frame {
    let params = Params::new(registry::transition(kind).unwrap(), map, 0.0, 30.0);
    let cx = TransitionContext { params, scale: from.height() as f32 / 1080.0, fps: 30.0, duration: 15.0, seed: 3, draft };
    apply(kind, from, to, t, &cx)
}

fn kinds() -> Vec<&'static str> {
    TRANSITIONS.iter().map(|d| d.kind).filter(|k| *k != "crossfade").collect()
}

/// Smooth random brightness, 0 to 1, that repeats nowhere near.
fn texture(x: f32, y: f32) -> f32 {
    let cell = |x: i32, y: i32| {
        let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
        h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
        h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
        (h ^ (h >> 15)) as f32 / u32::MAX as f32
    };
    let layer = |x: f32, y: f32| {
        let (i, j) = (x.floor(), y.floor());
        let s = |f: f32| f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
        let (u, v) = (s(x - i), s(y - j));
        let (i, j) = (i as i32, j as i32);
        let mix = |a: f32, b: f32, k: f32| a + (b - a) * k;
        mix(mix(cell(i, j), cell(i + 1, j), u), mix(cell(i, j + 1), cell(i + 1, j + 1), u), v)
    };
    0.5 * layer(x / 23.0, y / 23.0) + 0.32 * layer(x / 9.0 + 40.0, y / 9.0) + 0.18 * layer(x / 4.0, y / 4.0 + 70.0)
}

fn grey(v: f32) -> Px {
    [v, v, v, 1.0]
}

/// A textured frame whose content is moved by `m`: a point `p` of the still picture ends at `m(p)`; `back` is the way from there.
fn scene(w: usize, h: usize, back: impl Fn(f32, f32) -> [f32; 2] + Sync) -> Frame {
    Frame::from_fn(w, h, |x, y| {
        let [u, v] = back(x as f32 + 0.5, y as f32 + 0.5);
        let k = texture(u, v);
        [k * 0.9, k, 0.2 + k * 0.6, 1.0]
    })
}

fn pictures(w: usize, h: usize) -> (Frame, Frame) {
    let a = scene(w, h, |x, y| [x, y]);
    let b = Frame::from_fn(w, h, |x, y| {
        let k = texture(x as f32 + 900.0, y as f32 * 1.5);
        [k, 0.3 + 0.5 * y as f32 / h as f32, 1.0 - k, 1.0]
    });
    (a, b)
}

fn worst(a: &Frame, b: &Frame) -> f32 {
    a.pixels().iter().zip(b.pixels()).flat_map(|(p, q)| (0..4).map(move |c| (p[c] - q[c]).abs())).fold(0.0, f32::max)
}

fn mean_gap(a: &Frame, b: &Frame) -> f32 {
    a.pixels().iter().zip(b.pixels()).map(|(p, q)| (0..4).map(|c| (p[c] - q[c]).abs()).sum::<f32>() / 4.0).sum::<f32>() / a.pixels().len() as f32
}

fn sound(f: &Frame, what: &str) {
    for p in f.pixels() {
        assert!(p.iter().all(|v| v.is_finite()), "{what}: broken pixel {p:?}");
        assert!(p.iter().all(|v| *v >= -0.02), "{what}: negative pixel {p:?}");
        assert!(p[3] <= 1.001, "{what}: alpha above 1 {p:?}");
    }
}

#[test]
fn ends_are_exact() {
    let (a, b) = pictures(97, 55);
    let map = ParamMap::new();
    for kind in kinds() {
        for draft in [false, true] {
            assert!(run(kind, &a, &b, 0.0, &map, draft).pixels() == a.pixels(), "{kind} at 0");
            assert!(run(kind, &a, &b, 1.0, &map, draft).pixels() == b.pixels(), "{kind} at 1");
        }
    }
}

#[test]
fn every_kind_does_something_of_its_own() {
    let (a, b) = pictures(192, 108);
    let map = ParamMap::new();
    let plain = run("cross_dissolve", &a, &b, 0.4, &map, false);
    for kind in kinds().into_iter().filter(|k| *k != "cross_dissolve") {
        let f = run(kind, &a, &b, 0.4, &map, false);
        assert!(worst(&f, &plain) > 0.05, "{kind} looks like a plain dissolve");
        assert!(worst(&f, &a) > 0.05 || worst(&f, &b) > 0.05, "{kind} does nothing");
    }
}

#[test]
fn no_broken_pixels() {
    let map = ParamMap::new();
    let clear = |f: &Frame| {
        let (w, h) = f.size();
        Frame::from_fn(w, h, |x, y| {
            let a = ((x as f32 / w as f32 - 0.5).hypot(y as f32 / h as f32 - 0.5) < 0.35) as i32 as f32 * 0.8;
            f.at(x, y).map(|v| v * a)
        })
    };
    for (w, h) in [(160, 90), (61, 107), (3, 2), (1, 1)] {
        let (a, b) = pictures(w, h);
        let empty = Frame::new(w, h);
        for (a, b) in [(a.clone(), b.clone()), (clear(&a), clear(&b)), (a.clone(), empty.clone())] {
            for kind in kinds() {
                for t in [0.01, 0.3, 0.5, 0.77, 0.99] {
                    let f = run(kind, &a, &b, t, &map, t == 0.3);
                    assert_eq!(f.size(), (w, h), "{kind}");
                    sound(&f, &format!("{kind} {w}x{h} at {t}"));
                }
            }
        }
    }
    let (a, b) = pictures(64, 36);
    for kind in kinds() {
        for t in [-0.2, 1.2, f32::NAN, f32::INFINITY] {
            sound(&run(kind, &a, &b, t, &map, false), kind);
        }
    }
}

#[test]
fn nothing_stays_nothing() {
    // Transitions between empty layers may only draw their own colour, and most must draw nothing at all.
    let empty = Frame::new(120, 68);
    let map = ParamMap::new();
    for kind in kinds() {
        let f = run(kind, &empty, &empty, 0.5, &map, false);
        let most = f.pixels().iter().map(|p| p[3]).fold(0.0, f32::max);
        if !matches!(kind, "shape_blocks" | "dip_to_color" | "static") {
            assert!(most < 1e-3, "{kind} drew {most} over nothing");
        }
    }
}

#[test]
fn highlights_survive() {
    let bright = Frame::filled(96, 54, [1.6, 1.5, 1.2, 1.0]);
    let map = ParamMap::new();
    for kind in ["cross_dissolve", "blur_dissolve", "push", "whip", "zoom_in", "spin", "defocus", "wipe", "page_curl", "elastic"] {
        let f = run(kind, &bright, &bright, 0.5, &map, false);
        let top = f.pixels().iter().map(|p| p[0]).fold(0.0, f32::max);
        assert!((1.5..1.75).contains(&top), "{kind} gave {top}");
    }
}

#[test]
fn starts_and_lands_without_a_jump() {
    let (a, b) = pictures(192, 108);
    let map = ParamMap::new();
    // Shake is a hard cut in the middle and static covers the picture quickly; the ends must still be smooth.
    for kind in kinds() {
        let first = mean_gap(&run(kind, &a, &b, 0.0005, &map, false), &a);
        let last = mean_gap(&run(kind, &a, &b, 0.9995, &map, false), &b);
        assert!(first < 0.02, "{kind} jumps at the start: {first}");
        assert!(last < 0.02, "{kind} jumps at the end: {last}");
    }
}

#[test]
fn every_setting_works() {
    let (a, b) = pictures(128, 72);
    for def in TRANSITIONS.iter().filter(|d| d.kind != "crossfade") {
        for p in &def.params {
            let tries: Vec<serde_json::Value> = match &p.kind {
                ParamKind::Number { min, max, .. } => vec![json!(min), json!(max), json!(min + (max - min) * 0.3)],
                ParamKind::Choice { options, .. } => options.iter().map(|c| json!(c)).collect(),
                ParamKind::Bool { .. } => vec![json!(true), json!(false)],
                ParamKind::Color { .. } => vec![json!("#00ff0080"), json!("#000000")],
                ParamKind::Point { .. } => vec![json!([0.0, 0.0]), json!([1.0, 0.3])],
                _ => vec![],
            };
            let mut looks = vec![];
            for v in tries {
                let map = settings(&[(p.key, v.clone())]);
                for t in [0.25, 0.6] {
                    let f = run(def.kind, &a, &b, t, &map, false);
                    sound(&f, &format!("{} with {}={v}", def.kind, p.key));
                    looks.push((t, f));
                }
            }
            let differs = looks.iter().any(|(t, f)| looks.iter().any(|(u, g)| t == u && worst(f, g) > 0.01));
            // The edge colour of a wipe shows only when the edge has a width.
            assert!(differs || (def.kind == "wipe" && p.key == "edge_color"), "{}: {} changes nothing", def.kind, p.key);
        }
    }
}

#[test]
fn directions_point_the_right_way() {
    let (w, h) = (120, 80);
    let red = Frame::filled(w, h, [1.0, 0.0, 0.0, 1.0]);
    let blue = Frame::filled(w, h, [0.0, 0.0, 1.0, 1.0]);
    // Pictures move towards the direction, so the new one comes in from the other side.
    for kind in ["push", "slide", "whip", "shape_blocks"] {
        for (dir, new, old) in [("left", (115, 40), (4, 40)), ("right", (4, 40), (115, 40)), ("up", (60, 76), (60, 3)), ("down", (60, 3), (60, 76))] {
            let f =
                run(kind, &red, &blue, if kind == "shape_blocks" { 0.62 } else { 0.5 }, &settings(&[("direction", json!(dir)), ("blur", json!(0.0))]), false);
            assert!(f.at(new.0, new.1)[2] > 0.8, "{kind} {dir}: the new picture is not where it should come in: {:?}", f.at(new.0, new.1));
            assert!(kind == "shape_blocks" || f.at(old.0, old.1)[0] > 0.8, "{kind} {dir}: the old picture left the wrong way");
        }
    }
}

fn flow_error(f: &flow::Flow, border: usize, truth: impl Fn(f32, f32) -> [f32; 2]) -> f32 {
    let (mut sum, mut n) = (0.0, 0.0);
    for y in border..f.height - border {
        for x in border..f.width - border {
            let (m, t) = (f.motion[y * f.width + x], truth(x as f32 + 0.5, y as f32 + 0.5));
            sum += (m[0] - t[0]).hypot(m[1] - t[1]);
            n += 1.0;
        }
    }
    sum / n
}

#[test]
fn flow_finds_shifts_and_turns() {
    let (w, h) = (320, 200);
    let a = scene(w, h, |x, y| [x, y]);
    for (dx, dy) in [(3.0, -2.0), (0.4, 0.3), (17.5, 9.25), (-28.0, 4.0)] {
        let b = scene(w, h, |x, y| [x - dx, y - dy]);
        let e = flow_error(&flow::between(&a, &b), 36, |_, _| [dx, dy]);
        assert!(e < 0.12, "shift {dx},{dy}: mean error {e}");
    }
    let (s, c) = 4f32.to_radians().sin_cos();
    let (cx, cy) = (160.0, 100.0);
    let b = scene(w, h, |x, y| [cx + c * (x - cx) + s * (y - cy), cy - s * (x - cx) + c * (y - cy)]);
    let e = flow_error(&flow::between(&a, &b), 24, |x, y| [c * (x - cx) - s * (y - cy) + cx - x, s * (x - cx) + c * (y - cy) + cy - y]);
    assert!(e < 0.15, "turn: mean error {e}");
}

#[test]
fn interpolation_lands_in_between() {
    let (w, h) = (320, 200);
    let a = scene(w, h, |x, y| [x, y]);
    let b = scene(w, h, |x, y| [x - 12.0, y + 5.0]);
    for t in [0.25, 0.5, 0.75] {
        let f = flow::interpolate(&a, &b, t);
        let truth = scene(w, h, |x, y| [x - 12.0 * t, y + 5.0 * t]);
        let (mut sum, mut top, mut n) = (0.0f32, 0.0f32, 0.0);
        for y in 20..h - 20 {
            for x in 20..w - 20 {
                let e = (f.at(x, y)[1] - truth.at(x, y)[1]).abs();
                sum += e;
                top = top.max(e);
                n += 1.0;
            }
        }
        assert!(sum / n < 0.008 && top < 0.12, "at {t}: mean {} worst {top}", sum / n);
        sound(&f, "interpolate");
    }
    assert!(flow::interpolate(&a, &b, 0.0).pixels() == a.pixels() && flow::interpolate(&a, &b, 1.0).pixels() == b.pixels());
}

#[test]
fn a_moving_box_keeps_its_shape() {
    // The box covers and uncovers the background. Halfway its middle must be solid, and the background away from it untouched.
    let (w, h) = (320, 200);
    let shot = |x0: f32| {
        Frame::from_fn(w, h, move |x, y| {
            let (u, v) = (x as f32 - x0, y as f32 - 70.0);
            if (0.0..60.0).contains(&u) && (0.0..60.0).contains(&v) {
                [0.6 + 0.4 * texture(u, v), 0.1, 0.1, 1.0]
            } else {
                [0.05, 0.1, 0.3 + 0.5 * texture(x as f32 + 300.0, y as f32), 1.0]
            }
        })
    };
    let (a, b, truth) = (shot(100.0), shot(124.0), shot(112.0));
    let f = flow::interpolate(&a, &b, 0.5);
    for y in 80..120 {
        for x in 122..162 {
            assert!((f.at(x, y)[0] - truth.at(x, y)[0]).abs() < 0.15, "box torn at {x},{y}: {:?}", f.at(x, y));
        }
        for x in (10..80).chain(210..310) {
            assert!((f.at(x, y)[2] - truth.at(x, y)[2]).abs() < 0.08, "background torn at {x},{y}");
        }
    }
}

#[test]
fn a_cut_is_not_smeared() {
    let (a, b) = pictures(320, 200);
    let flat = |v: Px| Frame::filled(320, 200, v);
    let f = flow::interpolate(&a, &b, 0.3);
    sound(&f, "cut");
    // Flat pictures have no motion to find.
    let f = flow::interpolate(&flat(grey(0.2)), &flat(grey(0.8)), 0.5);
    assert!(f.pixels().iter().all(|p| (0.19..0.81).contains(&p[0])));
}

#[test]
fn point_tracker_follows_a_patch() {
    let (w, h) = (640, 360);
    let place = |i: usize| [200.0 + 6.3 * i as f32, 150.0 + 40.0 * (i as f32 * 0.21).sin()];
    let shot = |i: usize| {
        let [px, py] = place(i);
        // The patch also turns and grows a little, over a background that drifts the other way.
        let (s, c) = (0.006 * i as f32).sin_cos();
        let k = 1.0 + 0.004 * i as f32;
        Frame::from_fn(w, h, move |x, y| {
            let (dx, dy) = (x as f32 + 0.5 - px, y as f32 + 0.5 - py);
            let (u, v) = ((c * dx + s * dy) / k, (c * dy - s * dx) / k);
            let light = 1.0 - 0.004 * i as f32;
            if u.hypot(v) < 34.0 {
                grey((0.15 + 0.85 * texture(u + 500.0, v + 500.0)) * light)
            } else {
                grey(0.2 + 0.4 * texture(x as f32 + 3.0 * i as f32, y as f32))
            }
        })
    };
    let [x, y] = place(0);
    let mut t = PointTracker::new(&shot(0), [x / w as f32, y / h as f32], [48.0 / w as f32, 48.0 / h as f32]);
    for i in 1..40 {
        let (p, sure) = t.next(&shot(i));
        let [x, y] = place(i);
        let miss = (p[0] * w as f32 - x).hypot(p[1] * h as f32 - y);
        assert!(miss < 0.5, "frame {i}: off by {miss} pixels, confidence {sure}");
        assert!(sure > 0.7, "frame {i}: confidence {sure}");
    }
}

#[test]
fn point_tracker_says_when_it_is_lost_and_comes_back() {
    let (w, h) = (480, 270);
    let shot = |i: usize, there: bool| {
        let (px, py) = (150.0 + 4.0 * i as f32, 130.0);
        Frame::from_fn(w, h, move |x, y| {
            let (u, v) = (x as f32 + 0.5 - px, y as f32 + 0.5 - py);
            if there && u.hypot(v) < 26.0 { grey(texture(u * 1.3 + 500.0, v * 1.3 + 500.0)) } else { grey(0.45 + 0.02 * texture(x as f32, y as f32)) }
        })
    };
    let mut t = PointTracker::new(&shot(0, true), [150.0 / w as f32, 130.0 / h as f32], [40.0 / w as f32, 40.0 / h as f32]);
    for i in 1..6 {
        t.next(&shot(i, true));
    }
    for i in 6..10 {
        let (p, sure) = t.next(&shot(i, false));
        assert!(sure < 0.25, "confidence {sure} without the patch");
        assert!(p.iter().all(|v| (0.0..=1.0).contains(v)));
    }
    let mut last = ([0.0; 2], 0.0);
    for i in 10..13 {
        last = t.next(&shot(i, true));
    }
    let miss = (last.0[0] * w as f32 - 198.0).hypot(last.0[1] * h as f32 - 130.0);
    assert!(miss < 0.5 && last.1 > 0.7, "did not come back: {last:?}, off by {miss}");
    // A flat area cannot be followed, and the tracker says so.
    let flat = Frame::filled(w, h, grey(0.5));
    assert_eq!(PointTracker::new(&flat, [0.5, 0.5], [0.1, 0.1]).next(&flat).1, 0.0);
}

#[test]
fn point_tracker_does_not_leave_the_picture() {
    let (w, h) = (320, 180);
    // The whole scene moves up and takes the point with it.
    let shot = |i: usize| scene(w, h, move |x, y| [x, y + 7.0 * i as f32]);
    let mut t = PointTracker::new(&shot(0), [0.5, 0.35], [0.12, 0.2]);
    let mut last = 1.0;
    for i in 1..40 {
        let (p, sure) = t.next(&shot(i));
        assert!(p.iter().all(|v| (0.0..=1.0).contains(v)), "frame {i}: {p:?}");
        last = sure;
    }
    assert!(last < 0.25, "still sure ({last}) long after the patch has gone");
}

/// The picture of [`scene`] after a camera move in the units of [`CameraPath`].
fn moved(w: usize, h: usize, m: [f32; 4]) -> Frame {
    let b = undo(m);
    let (s, c) = b[2].sin_cos();
    let (wf, hf) = (w as f32, h as f32);
    scene(w, h, |x, y| {
        let (u, v) = ((x - wf * 0.5) / wf, (y - hf * 0.5) / wf);
        [(b[3] * (c * u - s * v) + b[0]) * wf + wf * 0.5, (b[3] * (s * u + c * v) + b[1]) * wf + hf * 0.5]
    })
}

#[test]
fn camera_step_measures_the_move() {
    let (w, h) = (640, 360);
    let a = moved(w, h, [0.0, 0.0, 0.0, 1.0]);
    for m in [[0.012, -0.007, 0.0, 1.0], [0.0, 0.0, 0.03, 1.0], [-0.004, 0.009, -0.012, 1.02], [0.05, 0.02, 0.0, 1.0]] {
        let got = camera_step(&a, &moved(w, h, m));
        let miss = (got[0] - m[0]).abs().max((got[1] - m[1]).abs()) * w as f32;
        assert!(miss < 0.15, "{m:?} measured as {got:?}");
        assert!((got[2] - m[2]).abs() < 6e-4 && (got[3] - m[3]).abs() < 1e-3, "{m:?} measured as {got:?}");
    }
    assert_eq!(camera_step(&Frame::filled(w, h, grey(0.5)), &a), [0.0, 0.0, 0.0, 1.0]);
    assert!(camera_match(&a, &pictures(w, h).1).is_none(), "a cut must not count as a move");
}

#[test]
fn camera_step_ignores_things_that_move_by_themselves() {
    let (w, h) = (640, 360);
    let with_box = |f: Frame, x0: usize| {
        Frame::from_fn(w, h, |x, y| {
            if (x0..x0 + 190).contains(&x) && (90..280).contains(&y) { grey(texture((x - x0) as f32 + 700.0, y as f32 + 300.0)) } else { f.at(x, y) }
        })
    };
    let m = [0.006, 0.003, 0.004, 1.0];
    let got = camera_step(&with_box(moved(w, h, [0.0, 0.0, 0.0, 1.0]), 200), &with_box(moved(w, h, m), 216));
    assert!((got[0] - m[0]).abs().max((got[1] - m[1]).abs()) * (w as f32) < 0.3, "{got:?}");
}

#[test]
fn camera_paths_add_up_and_smooth_out() {
    let m = [0.02, -0.01, 0.1, 1.1];
    let same = chain(m, undo(m));
    assert!(same[0].abs() < 1e-6 && same[1].abs() < 1e-6 && same[2].abs() < 1e-6 && (same[3] - 1.0).abs() < 1e-6);
    let mut path = CameraPath::new(30.0);
    // A pan with a shake on top.
    for i in 0..90 {
        let shake = if i % 2 == 0 { 0.004 } else { -0.004 };
        path.push([0.002 + shake, 0.0, 0.0, 1.0]);
    }
    assert_eq!(path.steps.len(), 91);
    let calm = path.smoothed(1.0);
    for i in 1..90 {
        let step = calm.steps[i + 1][0] - calm.steps[i][0];
        assert!((step - 0.002).abs() < 4e-4, "frame {i} moves by {step}");
    }
    let (fixes, zoom) = path.steady(1.0, true, 0.5625, 1.2);
    assert_eq!(fixes.len(), 91);
    assert!((1.001..1.05).contains(&zoom), "{zoom}");
    for (fix, now) in fixes.iter().zip(&path.steps) {
        assert!(zoom_needed(*fix, 0.5625) <= zoom + 1e-6);
        let seen = chain(*now, *fix);
        assert!(seen.iter().all(|v| v.is_finite()));
    }
    let (_, limited) = path.steady(1.0, true, 0.5625, 1.002);
    assert!(limited <= 1.0021);
    assert!((zoom_needed([0.05, 0.0, 0.0, 1.0], 0.5625) - 1.0 / 0.9).abs() < 1e-4);
    assert_eq!(zoom_needed([0.0, 0.0, 0.0, 1.0], 0.5625), 1.0);
}

#[test]
fn plane_tracker_follows_a_turning_sign() {
    let (w, h) = (640, 360);
    // A perspective move of a textured sign over another texture.
    let corners = |i: usize| -> [[f32; 2]; 4] {
        let k = i as f32;
        [[220.0 + 2.0 * k, 110.0 + k], [420.0 + 1.0 * k, 110.0 - 0.4 * k], [420.0 + 1.2 * k, 260.0 + 1.1 * k], [220.0 + 2.0 * k, 260.0 + 0.2 * k]]
    };
    // The square to the four corners, inverted for every pixel by Newton's method on the bilinear-free projective form.
    let shot = |i: usize| {
        let c = corners(i);
        let (dx1, dy1, dx2, dy2) = (c[1][0] - c[2][0], c[1][1] - c[2][1], c[3][0] - c[2][0], c[3][1] - c[2][1]);
        let (sx, sy) = (c[0][0] - c[1][0] + c[2][0] - c[3][0], c[0][1] - c[1][1] + c[2][1] - c[3][1]);
        let det = dx1 * dy2 - dx2 * dy1;
        let (g, hh) = ((sx * dy2 - dx2 * sy) / det, (dx1 * sy - sx * dy1) / det);
        let m = [
            c[1][0] - c[0][0] + g * c[1][0],
            c[3][0] - c[0][0] + hh * c[3][0],
            c[0][0],
            c[1][1] - c[0][1] + g * c[1][1],
            c[3][1] - c[0][1] + hh * c[3][1],
            c[0][1],
            g,
            hh,
            1.0,
        ];
        let inv = [
            m[4] * m[8] - m[5] * m[7],
            m[2] * m[7] - m[1] * m[8],
            m[1] * m[5] - m[2] * m[4],
            m[5] * m[6] - m[3] * m[8],
            m[0] * m[8] - m[2] * m[6],
            m[2] * m[3] - m[0] * m[5],
            m[3] * m[7] - m[4] * m[6],
            m[1] * m[6] - m[0] * m[7],
            m[0] * m[4] - m[1] * m[3],
        ];
        Frame::from_fn(w, h, move |x, y| {
            let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
            let q = inv[6] * x + inv[7] * y + inv[8];
            let (u, v) = ((inv[0] * x + inv[1] * y + inv[2]) / q, (inv[3] * x + inv[4] * y + inv[5]) / q);
            if (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v) {
                grey(texture(u * 200.0 + 400.0, v * 150.0 + 100.0))
            } else {
                grey(0.6 * texture(x + 50.0, y + 800.0))
            }
        })
    };
    let unit = |c: [[f32; 2]; 4]| c.map(|p| [p[0] / w as f32, p[1] / h as f32]);
    let mut t = PlaneTracker::new(&shot(0), unit(corners(0)));
    for i in 1..20 {
        let (got, sure) = t.next(&shot(i));
        let miss = got.iter().zip(corners(i)).map(|(g, c)| (g[0] * w as f32 - c[0]).hypot(g[1] * h as f32 - c[1])).fold(0.0, f32::max);
        assert!(miss < 1.5 && sure > 0.5, "frame {i}: a corner is off by {miss}, confidence {sure}");
    }
}

#[test]
fn lut_identity_and_round_trip() {
    let same = Lut::bake("Same", 17, |c| c);
    for c in [[0.0, 0.0, 0.0], [1.0, 1.0, 1.0], [0.123, 0.777, 0.4], [0.9, 0.05, 0.5]] {
        let got = same.apply(c);
        assert!((0..3).all(|i| (got[i] - c[i]).abs() < 1e-5), "{c:?} became {got:?}");
    }
    assert_eq!(same.apply([-1.0, 2.0, f32::NAN]), [0.0, 1.0, 0.0]);
    let look = Lut::bake("A \"look\"", 9, |c| [c[0].powf(0.8), c[1] * 0.9 + 0.05, (c[2] + c[0]) * 0.5]);
    let back = Lut::parse_cube(&look.to_cube()).unwrap();
    assert_eq!((back.size, back.three_d, back.title.as_str()), (9, true, "A look"));
    assert!(back.data.iter().zip(&look.data).all(|(a, b)| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-6)));
    // Red runs fastest in the file.
    assert!((look.data[1][0] - 0.125f32.powf(0.8)).abs() < 1e-6);
    // Greys stay grey in a tetrahedral lookup of a neutral table, whatever the curve.
    let curve = Lut::bake("Curve", 5, |c| c.map(|v| v * v));
    let g = curve.apply([0.4; 3]);
    assert!(g[0] == g[1] && g[1] == g[2]);
}

#[test]
fn lut_files_of_all_sorts() {
    let odd = "\u{feff}# made by hand\r\nTITLE \"Odd # one\"\r\n\r\n  LUT_1D_SIZE\t3  # three\r\nDOMAIN_MIN 0 0 0\r\nDOMAIN_MAX   2.0\t2.0 2.0\r\n0 0 0\r\n\t.5  5e-1 +0.25\r\n# half way\r\n1.0 1.0 1.0\r\n\r\n";
    let l = Lut::parse_cube(odd).unwrap();
    assert_eq!((l.title.as_str(), l.size, l.three_d, l.max), ("Odd # one", 3, false, [2.0; 3]));
    assert_eq!(l.apply([1.0, 1.0, 1.0]), [0.5, 0.5, 0.25]);
    assert_eq!(l.apply([0.5, 3.0, 0.0]), [0.25, 1.0, 0.0]);
    assert_eq!(Lut::parse_cube(&l.to_cube()).unwrap(), l);

    let mut both = String::from("LUT_1D_SIZE 2\nLUT_1D_INPUT_RANGE 0.0 2.0\nLUT_3D_SIZE 2\nLUT_3D_INPUT_RANGE 0.0 1.0\n0 0 0\n1 1 1\n");
    for i in 0..8 {
        both += &format!("{} {} {}\n", 1 - (i & 1), i >> 1 & 1, i >> 2 & 1);
    }
    let l = Lut::parse_cube(&both).unwrap();
    assert!(l.three_d);
    let got = l.apply([0.5, 1.0, 2.0]);
    assert!((got[0] - 0.75).abs() < 1e-4 && (got[1] - 0.5).abs() < 1e-4 && (got[2] - 1.0).abs() < 1e-4, "{got:?}");

    for (bad, say) in [
        ("", "LUT_1D_SIZE"),
        ("hello", "LUT_1D_SIZE"),
        ("LUT_3D_SIZE 2\n0 0 0\n", "cut short"),
        ("LUT_3D_SIZE 9999\n", "size"),
        ("LUT_3D_SIZE two\n", "Line 1"),
        ("LUT_1D_SIZE 2\n0 0 0\n1 x 1\n", "Line 3"),
        ("LUT_1D_SIZE 2\nDOMAIN_MIN 1 1 1\n0 0 0\n1 1 1\n", "range"),
    ] {
        let e = Lut::parse_cube(bad).unwrap_err();
        assert!(e.contains(say), "{bad:?} gave {e:?}");
    }
}

/// Mean position of the trace, found by comparing with an empty picture's scope.
fn trace(scope: Scope, f: &Frame, w: usize, h: usize) -> Vec<(usize, usize)> {
    let (a, b) = (draw(scope, f, w, h), draw(scope, &Frame::new(f.width(), f.height()), w, h));
    (0..w * h).filter(|i| (0..4).any(|c| (a.pixels()[*i][c] - b.pixels()[*i][c]).abs() > 0.25)).map(|i| (i % w, i / w)).collect()
}

fn middle(v: &[(usize, usize)]) -> [f32; 2] {
    let n = v.len().max(1) as f32;
    [v.iter().map(|p| p.0 as f32 + 0.5).sum::<f32>() / n, v.iter().map(|p| p.1 as f32 + 0.5).sum::<f32>() / n]
}

#[test]
fn scopes_put_a_flat_colour_in_its_place() {
    let (w, h) = (400, 300);
    let c = [0.7, 0.3, 0.2];
    let f = Frame::filled(320, 180, [c[0], c[1], c[2], 1.0]);
    let level = |v: f32| (1.04 - v) / 1.08 * h as f32;
    let at = trace(Scope::Waveform, &f, w, h);
    assert!(at.len() > 300);
    assert!(at.iter().all(|p| (p.1 as f32 + 0.5 - level(luma(c))).abs() < 2.5), "waveform at {:?}, expected row {}", middle(&at), level(luma(c)));

    let at = trace(Scope::Parade, &f, w, h);
    for (i, v) in c.iter().enumerate() {
        // Leaves out the borders between the three parts.
        let part: Vec<_> = at.iter().copied().filter(|p| p.0 > 60 + i * 115 && p.0 < 60 + i * 115 + 60).collect();
        assert!(!part.is_empty() && (middle(&part)[1] - level(*v)).abs() < 2.0, "channel {i} at {:?}, expected row {}", middle(&part), level(*v));
    }

    let at = trace(Scope::Vectorscope, &f, w, h);
    let y = luma(c);
    let k = (150.0 - 1.5) / 0.64;
    let want = [200.0 + (c[2] - y) / 1.8556 * k, 150.0 - (c[0] - y) / 1.5748 * k];
    let got = middle(&at);
    assert!((got[0] - want[0]).hypot(got[1] - want[1]) < 1.5, "vectorscope at {got:?}, expected {want:?}");

    let at = trace(Scope::Histogram, &f, w, h);
    for v in [c[0], c[1], c[2]] {
        let x = (v + 0.04) / 1.08 * w as f32;
        assert!(at.iter().any(|p| (p.0 as f32 + 0.5 - x).abs() < 2.0), "nothing at {x} in the histogram");
    }
    assert!(at.iter().all(|p| [c[0], c[1], c[2], y].iter().any(|v| (p.0 as f32 + 0.5 - (v + 0.04) / 1.08 * w as f32).abs() < 5.0)));
    for s in [Scope::Waveform, Scope::Parade, Scope::Vectorscope, Scope::Histogram] {
        for (w, h) in [(0, 0), (9, 300), (300, 9), (641, 77)] {
            sound(&draw(s, &f, w, h), "scope");
        }
        sound(&draw(s, &Frame::filled(1, 1, [f32::NAN, 4.0, -1.0, 1.0]), 200, 100), "scope of odd values");
    }
}

#[test]
fn readings_are_right() {
    let r = read(&Frame::from_fn(100, 100, |x, _| {
        if x < 25 {
            grey(0.0)
        } else if x < 50 {
            grey(1.0)
        } else {
            [0.6, 0.4, 0.2, 1.0]
        }
    }));
    let y = luma([0.6, 0.4, 0.2]);
    assert!(r.min == 0.0 && (r.max - 1.0).abs() < 1e-5);
    assert!((r.mean - (0.25 + 0.5 * y)).abs() < 1e-4);
    assert!((r.clipped_low - 0.25).abs() < 1e-4 && (r.clipped_high - 0.25).abs() < 1e-4);
    assert!((r.saturation - 0.2).abs() < 1e-4);
    assert!((r.mean_rgb[0] - 0.55).abs() < 1e-4 && (r.mean_rgb[2] - 0.35).abs() < 1e-4);
    // Half transparent pixels count half and with their own colour.
    let r = read(&Frame::filled(10, 10, [0.2, 0.2, 0.2, 0.5]));
    assert!((r.mean - 0.4).abs() < 1e-5);
    assert_eq!(read(&Frame::new(10, 10)), Default::default());
}
