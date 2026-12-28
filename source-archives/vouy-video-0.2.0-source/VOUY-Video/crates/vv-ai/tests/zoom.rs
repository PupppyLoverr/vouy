//! Zooms to marked places: each lies in the frame while it is enlarged, and the picture always fills the frame.

use vv_ai::planners::zoom::{Mark, zoom_to};
use vv_core::edit::NewClip;
use vv_core::*;

const FPS: f64 = 25.0;

fn film(edit: impl Fn(&mut NewClip)) -> (Project, Id) {
    let mut p = Project::new("Recording");
    let seq = p.active_sequence;
    let settings = SequenceSettings { width: 1920, height: 1080, rate: Rate::new(25, 1), ..p.active().settings.clone() };
    ops::apply(&mut p, &Command::SetSequenceSettings { id: seq, settings }).unwrap();
    let info = MediaInfo { duration: 60.0, width: 1920, height: 1080, rate: Rate::new(25, 1), has_video: true, ..Default::default() };
    let item: MediaItem = serde_json::from_value(serde_json::json!({ "id": 0, "name": "screen.mp4", "path": "/nowhere/screen.mp4", "kind": "video", "info": info })).unwrap();
    let media = ops::apply(&mut p, &Command::AddMedia { item: Box::new(item) }).unwrap().first();
    let track = p.active().tracks_of(TrackKind::Video).next().unwrap().id;
    let mut c = NewClip::new(Content::Media { media }, 0);
    c.duration = Some(1000);
    edit(&mut c);
    let id = ops::apply(&mut p, &Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite }).unwrap().first();
    (p, id)
}

/// Enlargement at a frame, and the part of the old frame that is seen, from 0 to 1.
fn view(before: &Clip, after: &Clip, f: f64) -> (f64, [[f64; 2]; 2]) {
    let at = |c: &Clip, k: &str| registry::TRANSFORM.value(&c.transform, k, f, FPS).point();
    let z = at(after, "scale")[0] / at(before, "scale")[0];
    let (p0, p1) = (at(before, "position"), at(after, "position"));
    (z, std::array::from_fn(|i| {
        let size = [1920.0, 1080.0][i];
        let middle = 0.5 + (p0[i] - p1[i] / z) / size;
        [middle - 0.5 / z, middle + 0.5 / z]
    }))
}

fn mark(seconds: f64, x: f64, y: f64) -> Mark {
    Mark { frame: (seconds * FPS) as i64, place: [x, y], seconds: None }
}

#[test]
fn every_marked_place_is_in_the_frame_while_it_is_enlarged() {
    for own in [false, true] {
        let (p, id) = film(|c| {
            if own {
                c.transform.insert("position".into(), [60.0, -20.0].into());
                c.transform.insert("scale".into(), [115.0, 115.0].into());
                c.transform.insert("anchor".into(), [30.0, 10.0].into());
            }
        });
        let marks = [mark(0.0, 0.02, 0.03), mark(6.0, 0.9, 0.95), mark(12.0, 0.3, 0.4), mark(14.0, 0.45, 0.5), mark(22.0, 0.05, 0.1), mark(23.5, 0.97, 0.9), mark(39.0, 1.0, 0.0)];
        let plan = zoom_to(&p, p.active_sequence, &marks, None, 1.6).unwrap();
        assert!(plan.warnings.is_empty() && plan.summary == "5 zooms for 7 places.", "{plan:?}");
        let after = vv_ai::check(&p, &plan).unwrap();
        let (a, b) = (p.find_clip(id).unwrap().2, after.find_clip(id).unwrap().2);
        for f in 0..4000 {
            let f = f as f64 / 4.0;
            let (z, v) = view(a, b, f);
            assert!((0.999..1.605).contains(&z), "{z} at {f}");
            assert!(v.iter().all(|r| r[0] > -1e-3 && r[1] < 1.001), "the frame stays full at {f}: {v:?}");
        }
        for (i, m) in marks.iter().enumerate() {
            let next = marks.get(i + 1).map_or(i64::MAX, |n| n.frame);
            for f in m.frame..(m.frame + 50).min(1000) {
                let (z, v) = view(a, b, f as f64);
                // On its way to the next place it may leave a little earlier.
                if f as f64 > next as f64 - 0.5 * FPS {
                    break;
                }
                assert!(z >= 1.25, "enlarged at {f}: {z}");
                assert!((0..2).all(|c| m.place[c] >= v[c][0] - 1e-3 && m.place[c] <= v[c][1] + 1e-3), "{:?} at {f} in {v:?}", m.place);
            }
        }
        // Between two zooms the whole picture is seen, and 2 s apart shares one.
        assert!((view(a, b, 4.5 * FPS).0 - 1.0).abs() < 1e-3);
        assert!((view(a, b, 13.0 * FPS).0 - 1.6).abs() < 0.01);
    }
}

#[test]
fn what_cannot_be_enlarged_is_named() {
    let (p, id) = film(|_| {});
    let plan = zoom_to(&p, p.active_sequence, &[mark(2.0, 1.4, 0.5), mark(5.0, 0.5, 0.5), mark(50.0, 0.5, 0.5)], None, 1.6).unwrap();
    assert_eq!(plan.warnings.len(), 2, "{:?}", plan.warnings);
    assert!(plan.warnings[0].contains("0:02.0 lies outside") && plan.warnings[1].contains("no picture to enlarge at 0:50.0"), "{:?}", plan.warnings);
    let after = vv_ai::check(&p, &plan).unwrap();
    let again = zoom_to(&after, p.active_sequence, &[mark(20.0, 0.5, 0.5)], Some(id), 1.6).unwrap();
    assert!(again.steps.is_empty() && again.warnings[0].contains("already moves"), "{again:?}");
    assert!(zoom_to(&p, p.active_sequence, &[mark(1.0, 0.5, 0.5)], None, 40.0).is_err());
}
