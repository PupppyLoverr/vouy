mod common;
use common::*;
use std::path::Path;
use vv_core::*;
use vv_interchange::{Format, export, export_edl, import, import_edl};

#[test]
fn plain_cut_round_trips_at_every_rate() {
    for rate in RATES {
        let p = simple(rate);
        let (text, _, q, _) = trip(Format::Edl, &p);
        assert_eq!(seq(&q).settings.rate, rate);
        assert_eq!(rows(&q, TrackKind::Video), rows(&p, TrackKind::Video), "{text}");
        assert_eq!(rows(&q, TrackKind::Audio), rows(&p, TrackKind::Audio), "{text}");
        assert_eq!(links(&q), links(&p));
        let (x, y) = (&seq(&p).tracks[0].transitions[0], &seq(&q).tracks[0].transitions[0]);
        assert_eq!((x.duration, x.align), (y.duration, y.align));
        assert_eq!(seq(&q).tracks[0].transition_span(y), seq(&p).tracks[0].transition_span(x));
        let marks = |p: &Project| seq(p).markers.iter().map(|m| (m.frame, m.name.clone(), m.color)).collect::<Vec<_>>();
        assert_eq!(marks(&q), marks(&p));
    }
}

#[test]
fn rich_project_says_what_is_lost() {
    let p = rich(Rate::new(30000, 1001));
    let (text, r, q, _) = trip(Format::Edl, &p);
    for name in ["Slow", "Backwards", "Freeze"] {
        let (a, b) = (find(&p, name), find(&q, name));
        assert!((a.src_in - b.src_in).abs() < 1e-6 && a.duration == b.duration && a.start == b.start, "{name}");
        assert_eq!((a.speed.reverse, a.speed.freeze), (b.speed.reverse, b.speed.freeze));
        assert!((a.speed.rate - b.speed.rate).abs() < 0.02 || a.speed.freeze);
    }
    assert!(text.contains("FCM: DROP FRAME"));
    for what in [
        "'Glow'",
        "main picture: PiP",
        "'Title'",
        "'Solid'",
        "Adjustment",
        "Caption tracks",
        "Volume",
        "Speed ramps",
        "Fade in",
        "switched off",
        "In and out marks",
    ] {
        assert!(any(&r.lost, what), "{what} is not in {:#?}", r.lost);
    }
    assert!(any(&r.changed, "'Whip pan' becomes a dissolve"));
    assert!(any(&r.changed, "Nested sequences"));
}

#[test]
fn full_frame_cutaways_replace_what_is_below() {
    let mut p = simple(Rate::new(25, 1));
    let b = p.media[1].id;
    let c = clip(&mut p, "Cutaway", Content::Media { media: b }, 30, 20, 4.0);
    let t = track(&mut p, TrackKind::Video, "V2", vec![c]);
    std::sync::Arc::make_mut(&mut p.sequences[0]).tracks.insert(1, std::sync::Arc::new(t));
    let (_, r, q, _) = trip(Format::Edl, &p);
    let v: Vec<_> = rows(&q, TrackKind::Video).into_iter().map(|r| (r.0, r.1, r.2, r.3)).collect();
    assert_eq!(v[..3], [("Shot 1".to_string(), 0, 30, 48), ("Cutaway".into(), 30, 20, 100), ("Shot 1".into(), 50, 50, 98)]);
    assert!(any(&r.changed, "single video track"));
    let (text, r) = export_edl(&p, p.active_sequence, Some(seq(&p).tracks[0].id)).unwrap();
    assert!(!text.contains("Cutaway") && any(&r.lost, "Other video tracks: V2"));
}

#[test]
fn an_empty_or_unusable_sequence_is_refused() {
    let p = Project::new("x");
    assert!(export(Format::Edl, &p, p.active_sequence).unwrap_err().to_string().contains("empty"));
    assert!(export(Format::Edl, &p, 999).is_err());
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)).unwrap()
}

#[test]
fn premiere_list() {
    let (p, r) = import(&fixture("premiere.edl"), Path::new("/jobs/premiere.edl")).unwrap();
    let s = seq(&p);
    assert_eq!((s.name.as_str(), s.settings.rate), ("Promo_v3", Rate::new(30000, 1001)));
    let v: Vec<_> = s.tracks[0].clips.iter().map(|c| (c.name.as_str(), c.start, c.duration)).collect();
    assert_eq!(v, [("A001.mov", 0, 60), ("B002.mov", 60, 90), ("A001.mov", 150, 30)]);
    // Drop frame source time: 01:00:10;00 is frame 300 after the hour.
    assert_eq!(s.settings.rate.frames(s.tracks[0].clips[0].src_in), 0);
    let x = &s.tracks[0].transitions;
    assert_eq!(x.len(), 1);
    assert_eq!(s.tracks[0].transition_span(&x[0]), Some((60, 75)));
    assert_eq!(s.tracks[0].clips[2].speed.rate, 2.0);
    assert_eq!(s.tracks.iter().filter(|t| t.kind == TrackKind::Audio).count(), 2);
    assert_eq!(links(&p).len(), 2);
    assert!(any(&r.changed, "offline"));
}

#[test]
fn resolve_list() {
    let (p, r) = import(&fixture("resolve.edl"), Path::new("/jobs/r.edl")).unwrap();
    let s = seq(&p);
    assert_eq!(s.settings.rate, Rate::new(24, 1));
    assert!(any(&r.changed, "frame rate"));
    let v: Vec<_> = s.tracks[0].clips.iter().map(|c| (c.start, c.duration, c.speed.freeze, c.speed.reverse)).collect();
    assert_eq!(v, [(0, 48, false, false), (48, 24, false, true), (96, 24, true, false)]);
    let m: Vec<_> = s.markers.iter().map(|m| (m.frame, m.name.as_str(), m.color, m.duration)).collect();
    assert_eq!(m, [(12, "Marker 1", 6, 0), (50, "VFX: clean up", 1, 12)]);
    // Fade out to black at the end of the second clip and in from black on the third.
    assert_eq!(s.tracks[0].transitions.len(), 1);
    assert_eq!(p.media.len(), 2);
    assert_eq!(p.media[0].tags, ["tc=14:23:11:05", "reel=A001C003"]);
}

#[test]
fn odd_but_legal_list() {
    let (p, _) = import_edl(&fixture("odd.edl"), Path::new("odd.edl"), Some(Rate::new(25, 1))).unwrap();
    let s = seq(&p);
    // Starts with a leader before the hour, so the earliest event is frame 0.
    let v: Vec<_> = s.tracks[0].clips.iter().map(|c| (c.start, c.duration, c.name.as_str())).collect();
    assert_eq!(v, [(0, 51, "LEADER"), (164, 26, "TAPE 7"), (214, 25, "Interview.mov")]);
    let fades: Vec<_> = s.tracks[0].transitions.iter().map(|t| (t.left.is_some(), t.right.is_some(), t.duration)).collect();
    assert_eq!(fades, [(true, false, 1), (false, true, 10)]);
}

#[test]
fn rate_is_guessed_from_the_frames() {
    let one = |f: &str, fcm: &str| format!("TITLE: x\n{fcm}\n001 AX V C 00:00:00:00 00:00:02:{f} 01:00:00:00 01:00:02:{f}\n");
    for (f, fcm, want) in [
        ("12", "FCM: NON-DROP FRAME", Rate::new(24, 1)),
        ("24", "FCM: NON-DROP FRAME", Rate::new(25, 1)),
        ("29", "FCM: NON-DROP FRAME", Rate::new(30, 1)),
        ("29", "FCM: DROP FRAME", Rate::new(30000, 1001)),
        ("59", "FCM: DROP FRAME", Rate::new(60000, 1001)),
        ("49", "", Rate::new(50, 1)),
    ] {
        let (p, _) = import(&one(f, fcm), Path::new("a.edl")).unwrap();
        assert_eq!(seq(&p).settings.rate, want, "{f} {fcm}");
    }
}
