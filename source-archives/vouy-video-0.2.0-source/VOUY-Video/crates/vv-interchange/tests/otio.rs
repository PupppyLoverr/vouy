mod common;
use common::*;
use std::path::Path;
use std::sync::Arc;
use vv_core::*;
use vv_interchange::{Format, export, import};

#[test]
fn everything_comes_back() {
    for rate in RATES {
        for p in [simple(rate), rich(rate)] {
            let (text, _, q, _) = trip(Format::Otio, &p);
            if p != q {
                let show = |p: &Project| serde_json::to_string_pretty(p).unwrap();
                let (a, b) = (show(&p), show(&q));
                let diff: Vec<_> = a.lines().zip(b.lines()).filter(|(x, y)| x != y).take(12).collect();
                panic!("{} at {rate:?} differs: {diff:#?}", p.name);
            }
            // Exporting again gives the same file.
            assert_eq!(export(Format::Otio, &q, q.active_sequence).unwrap().0, text);
        }
    }
}

#[test]
fn other_programs_see_the_cut() {
    // Without our own data only the plain timeline is left, as after a trip through another program.
    fn strip(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(m) => {
                m.remove("vouy");
                m.values_mut().for_each(strip);
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(strip),
            _ => {}
        }
    }
    for rate in RATES {
        let p = rich(rate);
        let (text, _) = export(Format::Otio, &p, p.active_sequence).unwrap();
        let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
        strip(&mut v);
        let (q, r) = import(&v.to_string(), Path::new("a.otio")).unwrap();
        check(&q);
        assert_eq!(seq(&q).settings.rate, rate);
        for name in ["Shot 1", "Shot 2", "Shot 3", "Slow", "Backwards", "Freeze", "Nest", "Photo", "PiP", "Heading", "Theme"] {
            let (a, b) = (find(&p, name), find(&q, name));
            assert_eq!((a.start, a.duration), (b.start, b.duration), "{name}");
            assert!((a.src_in - b.src_in).abs() < 1e-6 || name == "Heading", "{name} {} {}", a.src_in, b.src_in);
            assert_eq!((a.speed.rate, a.speed.reverse, a.speed.freeze), (b.speed.rate, b.speed.reverse, b.speed.freeze), "{name}");
        }
        assert_eq!(links(&q), links(&p));
        assert_eq!(find(&q, "Heading").params["text"].value.text(), "Hello & <welcome>\nSecond line");
        assert_eq!(
            q.media.iter().find(|m| m.name.starts_with("A &")).unwrap().tags,
            ["tc=01:00:00:00"].map(|t| t.replace(":00:00:00", &rate.timecode(rate.parse_timecode("01:00:00:00").unwrap())[2..]))
        );
        assert!(any(&r.lost, "'gaussian_blur'") || any(&r.lost, "'Blur'"));
        assert_eq!(seq(&q).tracks[0].transitions.len(), 4);
        let marks = |p: &Project| seq(p).markers.iter().map(|m| (m.frame, m.duration, m.name.clone(), m.note.clone(), m.color)).collect::<Vec<_>>();
        assert_eq!(marks(&q), marks(&p));
    }
}

#[test]
fn report_names_what_other_programs_lose() {
    let p = rich(Rate::new(25, 1));
    let (_, r) = export(Format::Otio, &p, p.active_sequence).unwrap();
    for what in [
        "Effect 'Blur': PiP",
        "Effect 'Glow': Multi",
        "Blend mode 'Screen'",
        "Masks",
        "Expressions",
        "Title",
        "Adjustment",
        "Caption tracks",
        "Position",
        "Track volume",
    ] {
        assert!(any(&r.lost, what), "{what} is not in {:#?}", r.lost);
    }
    assert!(any(&r.changed, "speed ramp: Ramp") && any(&r.changed, "'Whip pan'"));
    assert!(any(&r.kept, "comes back when the file is opened in VOUY"));
}

#[test]
fn edits_made_elsewhere_win_over_our_data() {
    let rate = Rate::new(25, 1);
    let p = rich(rate);
    let (text, _) = export(Format::Otio, &p, p.active_sequence).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
    {
        // Trim ten frames off the head of the picture in picture and copy it to the end.
        let items = v["tracks"]["children"][1]["children"].as_array_mut().unwrap();
        let i = items.iter().position(|c| c["name"] == "PiP").unwrap();
        let r = &mut items[i]["source_range"];
        let (a, d) = (r["start_time"]["value"].as_f64().unwrap(), r["duration"]["value"].as_f64().unwrap());
        r["start_time"]["value"] = (a + 10.0).into();
        r["duration"]["value"] = (d - 10.0).into();
        items[i - 1]["source_range"]["duration"]["value"] = 30.0.into();
        let copy = items[i].clone();
        items.push(copy);
        // Relink one shot.
        let items = v["tracks"]["children"][0]["children"].as_array_mut().unwrap();
        items[0]["media_reference"]["target_url"] = "file:///new/place.mov".into();
    }
    let (q, _) = import(&v.to_string(), Path::new("a.otio")).unwrap();
    check(&q);
    let pips: Vec<&Arc<Clip>> = seq(&q).tracks[1].clips.iter().filter(|c| c.name == "PiP").collect();
    assert_eq!(pips.len(), 2);
    let old = find(&p, "PiP");
    assert_eq!((pips[0].start, pips[0].duration), (30, 70));
    assert!((pips[0].src_in - old.src_in - 0.4).abs() < 1e-9);
    assert_eq!(pips[0].transform["position"].keys[1].t, 30);
    assert_eq!((pips[0].blend, pips[0].effects.len()), (Blend::Screen, 1));
    assert_ne!(pips[0].effects[0].id, pips[1].effects[0].id);
    assert_eq!(path_of(&q, &seq(&q).tracks[0].clips[0]), "/new/place.mov");
}

#[test]
fn damaged_data_of_ours_falls_back_to_the_standard_parts() {
    let p = simple(Rate::new(25, 1));
    let (text, _) = export(Format::Otio, &p, p.active_sequence).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let clip = &mut v["tracks"]["children"][0]["children"][0]["metadata"]["vouy"]["clip"];
    assert!(clip["start"].is_i64());
    (clip["start"], clip["duration"]) = (i64::MIN.into(), i64::MAX.into());
    let (q, _) = import(&v.to_string(), Path::new("a.otio")).unwrap();
    check(&q);
    assert_eq!(rows(&q, TrackKind::Video), rows(&p, TrackKind::Video));
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)).unwrap()
}

#[test]
fn newer_schema_with_odd_parts() {
    let (p, r) = import(&fixture("resolve.otio"), Path::new("/jobs/resolve.otio")).unwrap();
    let s = seq(&p);
    assert_eq!((s.name.as_str(), s.settings.rate, s.settings.width), ("Cut 7", Rate::new(24000, 1001), 1920));
    let v: Vec<_> = s.tracks[0].clips.iter().map(|c| (c.name.as_str(), c.start, c.duration, s.settings.rate.frames(c.src_in))).collect();
    assert_eq!(v, [("one", 0, 48, 24), ("two", 72, 24, 0)]);
    assert_eq!(s.tracks[1].kind, TrackKind::Audio);
    // The sound is measured in samples and still lands on the frame.
    assert_eq!((s.tracks[1].clips[0].start, s.tracks[1].clips[0].duration), (0, 48));
    assert_eq!(links(&p), [(0, 0)]);
    assert_eq!(s.markers.iter().map(|m| (m.frame, m.name.as_str(), m.color)).collect::<Vec<_>>(), [(12, "On the clip", 8)]);
    assert_eq!(s.tracks[0].transitions.len(), 1);
    assert_eq!(s.tracks[0].transition_span(&s.tracks[0].transitions[0]), Some((72, 84)));
    assert_eq!(s.tracks[0].clips[1].speed.rate, 2.0);
    assert!(any(&r.changed, "starts at 01:00:00:00") && any(&r.lost, "Effect 'Transform': one"), "{r:#?}");
}

#[test]
fn loose_parts_and_bad_files() {
    // A track on its own, and a clip with no range but known media.
    let t = r#"{"OTIO_SCHEMA":"Track.1","kind":"Video","name":"Solo","children":[{"OTIO_SCHEMA":"Clip.1","name":"c","source_range":null,"media_reference":
        {"OTIO_SCHEMA":"ExternalReference.1","target_url":"a%20b.mov","available_range":{"OTIO_SCHEMA":"TimeRange.1","start_time":{"OTIO_SCHEMA":"RationalTime.1","rate":25.0,"value":0},"duration":{"OTIO_SCHEMA":"RationalTime.1","rate":25.0,"value":75}}}}]}"#;
    let (p, _) = import(t, Path::new("/jobs/x.otio")).unwrap();
    assert_eq!((seq(&p).tracks[0].clips[0].duration, p.media[0].path.as_str()), (75, "/jobs/a b.mov"));
    for (bad, want) in
        [("{", "EOF"), ("{}", "OTIO_SCHEMA"), (r#"{"OTIO_SCHEMA":"Clip.1"}"#, "Clip"), (r#"{"OTIO_SCHEMA":"Timeline.1","tracks":null}"#, "no timeline")]
    {
        let e = import(bad, Path::new("x.otio")).unwrap_err().to_string();
        assert!(e.starts_with("This is not a valid OpenTimelineIO file:") && e.contains(want), "{e}");
    }
    let deep = format!("{}{}", r#"{"OTIO_SCHEMA":"Stack.1","children":["#.repeat(5000), "]}".repeat(5000));
    assert!(import(&deep, Path::new("x.otio")).is_err());
}

#[test]
fn unused_parts_of_the_project_are_named() {
    let mut p = simple(Rate::new(25, 1));
    media(&mut p, "/x/unused.mov", MediaKind::Video, 5.0, Rate::new(25, 1), (100, 100), false);
    let (text, r) = export(Format::Otio, &p, p.active_sequence).unwrap();
    assert!(!text.contains("unused.mov"));
    assert!(any(&r.lost, "1 media item that this sequence does not use"));
}
