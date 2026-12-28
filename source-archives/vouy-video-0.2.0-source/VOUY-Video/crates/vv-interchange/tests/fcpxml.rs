mod common;
use common::*;
use std::path::Path;
use std::sync::Arc;
use vv_core::*;
use vv_interchange::{Format, import};

const F: Format = Format::Fcpxml;

fn times(p: &Project, kind: TrackKind) -> Vec<(i64, i64, String, Align)> {
    let s = seq(p);
    let mut v: Vec<_> = s
        .tracks_of(kind)
        .flat_map(|t| {
            t.transitions.iter().map(|x| {
                let a = t.transition_span(x).unwrap();
                (a.0, a.1, x.kind.clone(), x.align)
            })
        })
        .collect();
    v.sort_by_key(|x| (x.0, x.1));
    v
}

fn marks(p: &Project) -> Vec<(i64, i64, String, String)> {
    seq(p).markers.iter().map(|m| (m.frame, m.duration, m.name.clone(), m.note.clone())).collect()
}

#[test]
fn a_plain_cut_is_exact_at_every_rate() {
    for rate in RATES {
        let p = simple(rate);
        let (text, _, q, r) = trip(F, &p);
        assert_eq!(seq(&q).settings.rate, rate);
        assert_eq!((q.name.as_str(), seq(&q).name.as_str()), (p.name.as_str(), seq(&p).name.as_str()));
        for kind in [TrackKind::Video, TrackKind::Audio] {
            assert_eq!(rows(&q, kind), rows(&p, kind), "{rate:?}\n{text}");
        }
        assert_eq!(links(&q), links(&p));
        assert_eq!(times(&q, TrackKind::Video), times(&p, TrackKind::Video));
        assert_eq!(seq(&q).tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["V1", "A1", "A2"]);
        assert_eq!(marks(&q), marks(&p));
        assert!(r.lost.is_empty() && r.changed.len() == 1 && any(&r.changed, "offline"), "{r:#?}");
        assert!(text.contains("<!DOCTYPE fcpxml>") && text.contains("file:///footage/Day%201/A%20%26%20B%20%3C1%3E.mov"), "{text}");
        // Linked picture and sound are one element.
        assert_eq!(text.matches("<asset-clip").count(), 4);
        for t in text.split('"').filter(|t| t.ends_with('s') && t.contains('/') && t.as_bytes()[0].is_ascii_digit()) {
            let (n, d) = t.trim_end_matches('s').split_once('/').unwrap();
            assert!(n.parse::<i64>().is_ok() && d.parse::<i32>().is_ok(), "{t}");
        }
    }
}

#[test]
fn a_rich_project_keeps_what_the_format_can_hold() {
    for rate in RATES {
        let p = rich(rate);
        let (_, out, q, _) = trip(F, &p);
        for name in ["Shot 1", "Shot 2", "Shot 3", "Slow", "Backwards", "Freeze", "Ramp", "Nest", "Multi", "Photo", "Card", "PiP", "Film", "Heading", "Theme"] {
            let (a, b) = (find(&p, name), find(&q, name));
            assert_eq!((a.start, a.duration, a.enabled), (b.start, b.duration, b.enabled), "{name} at {rate:?}");
            assert!((a.src_in - b.src_in).abs() < 0.01 / rate.fps(), "{name} at {rate:?}: {} {}", a.src_in, b.src_in);
            assert_eq!((a.speed.reverse, a.speed.freeze), (b.speed.reverse, b.speed.freeze), "{name}");
            assert!((a.source_span(rate) - b.source_span(rate)).abs() < 0.5 / rate.fps(), "{name}");
        }
        for name in ["Slow", "Backwards", "Film", "Nest", "Multi"] {
            assert!(
                (find(&p, name).speed.rate - find(&q, name).speed.rate).abs() < 1e-9 && find(&q, name).speed.ramp.is_none(),
                "{name}: {:?}",
                find(&q, name).speed
            );
        }
        let (a, b) = (find(&p, "Ramp"), find(&q, "Ramp"));
        let (m, n) = (a.time_map(rate), b.time_map(rate));
        for f in 0..a.duration {
            assert!((m.at(f as f64) - n.at(f as f64)).abs() * rate.fps() < 1.0, "ramp frame {f} at {rate:?}: {} {}", m.at(f as f64), n.at(f as f64));
        }
        let own = |p: &Project| times(p, TrackKind::Video).into_iter().map(|t| (t.0, t.1, t.3)).collect::<Vec<_>>();
        assert_eq!(own(&q), own(&p));
        assert_eq!(times(&q, TrackKind::Video), times(&p, TrackKind::Video));
        assert_eq!(links(&q), links(&p));
        assert_eq!(marks(&q), marks(&p));
        let pip = find(&q, "PiP");
        assert_eq!((pip.blend, pip.note.as_str()), (Blend::Screen, "Shows the product"));
        let at = |k: &str, f: f64| pip.transform[k].at(f, rate.fps()).list();
        let near = |a: Vec<f64>, b: &[f64], tol: f64| assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < tol), "{a:?} {b:?}");
        near(at("position", 0.0), &[-400.0, 120.0], 0.01);
        near(at("position", 40.0), &[400.0, -90.0], 0.01);
        near(at("scale", 0.0), &[50.0, 50.0], 0.001);
        near(at("rotation", 0.0), &[12.0], 0.001);
        near(at("crop_left", 0.0), &[10.0], 0.001);
        for f in 0..80 {
            near(at("opacity", f as f64), &find(&p, "PiP").transform["opacity"].at(f as f64, rate.fps()).list(), 0.3);
        }
        assert!(find(&q, "Photo").transform.is_empty(), "{:?}", find(&q, "Photo").transform);
        let shot = seq(&q).tracks_of(TrackKind::Audio).next().unwrap().clips[0].clone();
        assert_eq!((shot.audio.params["volume"].value.num(), shot.audio.params["fade_in"].value.num()), (-6.0, 10.0));
        let theme = find(&q, "Theme");
        assert_eq!(theme.audio.params["fade_out"].value.num(), 30.0);
        for (f, db) in [(0.0, -33.0), (60.0, -3.0), (100.0, -3.0)] {
            assert!((theme.audio.params["volume"].at(f, rate.fps()).num() - db).abs() < 0.01);
        }
        assert_eq!(theme.audio.params["pan"].value.num(), -0.5);
        let t = find(&q, "Heading");
        assert_eq!(t.params["text"].value.text(), "Hello & <welcome>\nSecond line");
        assert_eq!(
            (t.params["size"].value.num(), t.params["weight"].value.num(), t.params["color"].value.text().to_lowercase()),
            (96.0, 700.0, "#ffcc00".into())
        );
        near(t.transform["position"].value.list(), &[0.0, 300.0], 0.01);
        assert_eq!(find(&q, "Card").params["color"].value.text().to_lowercase(), look_of(&p));
        let nested = q.sequences.iter().find(|s| s.name == "Nested").unwrap();
        assert_eq!((nested.tracks[0].clips[0].duration, nested.settings.rate.frames(nested.tracks[0].clips[0].src_in)), (150, 60));
        let (m, n) = (&p.multicams[0], &q.multicams[0]);
        assert_eq!((m.name.as_str(), m.audio_angle), (n.name.as_str(), n.audio_angle));
        for (a, b) in m.angles.iter().zip(&n.angles) {
            assert!(a.name == b.name && (a.offset - b.offset).abs() < 1e-6 && p.media(a.media).unwrap().path == q.media(b.media).unwrap().path);
        }
        assert!(matches!(find(&q, "Multi").content, Content::Multicam { angle: 1, .. }));
        let caps = |p: &Project| {
            seq(p)
                .tracks_of(TrackKind::Caption)
                .flat_map(|t| t.clips.iter().map(|c| (c.start, c.duration, c.params["text"].value.text().to_string())))
                .collect::<Vec<_>>()
        };
        assert_eq!(caps(&q), caps(&p));
        for what in [
            "Effect 'Glow': Multi",
            "Masks: PiP",
            "Transcripts of media",
            "Expressions",
            "Adjustment layers",
            "Title animation in 'rise'",
            "Marker colours",
            "Look of captions",
        ] {
            assert!(any(&out.lost, what), "{what}: {:#?}", out.lost);
        }
        for what in ["Speed ramps", "'Whip pan'", "Track volume", "Picture tracks become"] {
            assert!(any(&out.changed, what), "{what}: {:#?}", out.changed);
        }
    }
}

fn look_of(p: &Project) -> String {
    let d = registry::generator("solid").unwrap();
    find(p, "Card").params.get("color").map_or(d.param("color").unwrap().default_value(), |c| c.value.clone()).text().to_lowercase()
}

fn fixture(name: &str) -> (Project, vv_interchange::Report) {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)).unwrap();
    let (p, r) = import(&text, &Path::new("/jobs").join(name)).unwrap();
    check(&p);
    (p, r)
}

type Row = (String, String, i64, i64, i64);

/// Track, name, place, length and first source frame of every clip.
fn sheet(p: &Project) -> Vec<Row> {
    let s = seq(p);
    s.tracks.iter().flat_map(|t| t.clips.iter().map(|c| (t.name.clone(), c.name.clone(), c.start, c.duration, s.settings.rate.frames(c.src_in)))).collect()
}

fn show(p: &Project) -> Vec<String> {
    sheet(p).iter().map(|r| format!("{} | {} | {} {} {}", r.0, r.1, r.2, r.3, r.4)).collect()
}

#[test]
fn final_cut_file() {
    let (p, r) = fixture("final_cut.fcpxml");
    let s = seq(&p);
    assert_eq!((p.name.as_str(), s.name.as_str(), s.settings.rate, s.settings.width, s.duration()), ("Spring", "Cut 4", Rate::new(25, 1), 1920, 675));
    assert_eq!(
        show(&p),
        [
            "V1 | Interview 1 | 0 100 50",
            "V1 | Interview 1 | 100 100 500",
            "V1 | Drone | 200 100 50",
            "V1 | Opener | 350 50 25",
            "V1 | Slower | 400 100 50",
            "V1 | Take 2 | 500 25 1000",
            "V1 | Drone | 525 50 25",
            "V1 | Poster | 575 50 0",
            "V1 | Two cameras | 625 50 50",
            "V2 | Name tag | 25 50 0",
            "V2 | Drone | 325 25 50",
            "V2 | Cutaway | 350 50 750",
            "Captions en | Good morning | 125 50 0",
            "Dialogue | Interview 1 | 0 100 50",
            "Dialogue | Interview 1 | 100 100 500",
            "Dialogue | Opener | 350 50 25",
            "Dialogue | Slower | 400 100 50",
            "Dialogue | Take 2 | 500 25 1000",
            "Dialogue | Theme | 525 50 25",
            "Dialogue | Two cameras | 625 50 50",
            "Music | Theme | 0 300 125",
        ]
    );
    assert_eq!(links(&p), [0, 100, 350, 400, 500, 525, 625].map(|f| (f, f)));
    for kind in [TrackKind::Video, TrackKind::Audio] {
        let name = if kind == TrackKind::Video { "cross_dissolve" } else { "crossfade" };
        assert_eq!(times(&p, kind), [(88, 112, name.into(), Align::Center)]);
    }
    // The original file is used, not the proxy, and its start time is remembered.
    let m = p.media.iter().find(|m| m.name == "Interview 1").unwrap();
    assert_eq!((m.path.as_str(), m.info.duration, m.tags.join(" ")), ("/Volumes/Raid/Interview 1.mov", 60.0, "tc=01:00:00:00 reel=A001".into()));
    let v: Vec<_> = s.tracks_of(TrackKind::Video).next().unwrap().clips.clone();
    assert_eq!(v[0].note, "First answer");
    // Ten per cent of the height of the picture is 108 pixels, and up is positive there.
    assert_eq!((v[0].transform["position"].value.list(), v[0].transform["scale"].value.list()), (vec![108.0, 54.0], vec![150.0, 150.0]));
    // A 23.976 file that is conformed to 25 plays a little faster, one that is not keeps its time.
    assert!((v[2].speed.rate - 25.0 * 1001.0 / 24000.0).abs() < 1e-6 && (v[2].src_in - 2.002).abs() < 1e-3, "{} {}", v[2].speed.rate, v[2].src_in);
    let v2: Vec<_> = s.tracks_of(TrackKind::Video).nth(1).unwrap().clips.clone();
    assert!(v2[1].speed.is_normal() && (v2[1].src_in - 2.002).abs() < 1e-9);
    assert_eq!((v[4].speed.rate, v[4].speed.fill, v[4].src_in), (0.5, FrameFill::OpticalFlow, 2.0));
    let t = &v2[0];
    assert_eq!(
        (t.params["text"].value.text(), t.params["font"].value.text(), t.params["italic"].value.bool()),
        ("Ana Example".into(), "Helvetica Neue".into(), true)
    );
    assert_eq!((t.params["size"].value.num(), t.params["align"].value.text(), t.transform["position"].value.list()), (60.0, "left".into(), vec![0.0, 200.0]));
    let music = s.tracks_of(TrackKind::Audio).nth(1).unwrap().clips[0].clone();
    let level = |f: f64| music.audio.params["volume"].at(f, 25.0).num();
    assert_eq!(
        (level(0.0), level(25.0), level(75.0), music.audio.params["fade_in"].value.num(), music.audio.params["fade_out"].value.num()),
        (-12.0, -12.0, -20.0, 25.0, 50.0)
    );
    assert_eq!(s.markers.iter().map(|m| (m.frame, m.name.as_str())).collect::<Vec<_>>(), [(50, "Look"), (75, "Part two")]);
    let mc = &p.multicams[0];
    assert_eq!((mc.audio_angle, mc.angles.iter().map(|a| a.offset).collect::<Vec<_>>()), (Some(0), vec![5.0, -1.0]));
    assert!(matches!(v[8].content, Content::Multicam { angle: 1, .. }) && v[8].transform["opacity"].value.num() == 50.0);
    for what in ["Effect 'Color Adjustments': Interview 1", "Adjustment 'stabilization': Slower", "Ken Burns", "Keywords", "Markers outside"] {
        assert!(any(&r.lost, what), "{what}: {r:#?}");
    }
    for what in ["starts at 01:00:00:00", "picked clip of an audition", "several styles", "offline"] {
        assert!(any(&r.changed, what), "{what}: {r:#?}");
    }
}

#[test]
fn resolve_file() {
    let (p, r) = fixture("resolve.fcpxml");
    let s = seq(&p);
    assert_eq!((s.settings.rate, s.settings.width, s.settings.height, s.duration()), (Rate::new(24, 1), 3840, 2160, 192));
    assert_eq!(
        show(&p),
        [
            "V1 | A001_C001.mov | 0 72 48",
            "V1 | A001_C001.mov | 96 48 96",
            "V1 | Rich | 144 48 0",
            "V2 | phone.mp4 | 24 48 48",
            "Dialogue | A001_C001.mov | 0 72 48",
            "Dialogue | A001_C001.mov | 96 48 96",
            "Dialogue 2 | phone.mp4 | 24 48 48",
        ]
    );
    assert_eq!(p.media[0].path, "D:/Footage/Day 01/A001_C001.mov");
    assert_eq!(times(&p, TrackKind::Video), [(96, 108, "dip_to_color".into(), Align::Center)]);
    let v = s.tracks_of(TrackKind::Video).next().unwrap();
    assert_eq!((v.clips[1].speed.rate, v.clips[0].transform.len()), (2.0, 0));
    let phone = s.tracks_of(TrackKind::Video).nth(1).unwrap().clips[0].clone();
    assert_eq!(
        (phone.enabled, phone.blend, phone.transform["opacity"].value.num(), phone.transform["fit"].value.text()),
        (false, Blend::Screen, 75.0, "fill".into())
    );
    // Sizes of titles count for a frame 1080 high.
    let t = &v.clips[2];
    assert_eq!((t.params["size"].value.num(), t.params["text"].value.text(), t.transform["position"].value.list()), (96.0, "Thanks".into(), vec![0.0, -540.0]));
    assert!(r.lost.is_empty(), "{r:#?}");
}

#[test]
fn odd_but_legal_file() {
    let (p, r) = fixture("odd.fcpxml");
    assert_eq!(seq(&p).settings.rate, Rate::new(60000, 1001));
    assert_eq!(
        show(&p),
        [
            "V1 | Wrapped | 0 120 0",
            "V1 | Slowed | 240 120 120",
            "V1 | Gone | 480 60 0",
            "V1 | night.mov | 540 60 60",
            "V1 | Long & wide | 660 54 5940",
            "V2 | Custom | 360 60 0",
            "V3 | Late | 420 60 0",
            "Dialogue | Wrapped | 0 120 0",
            "Dialogue | Long & wide | 660 54 5940",
            "Effects | Sound | 240 60 0",
        ]
    );
    let get = |k: usize| seq(&p).tracks[0].clips[k].clone();
    assert_eq!((get(1).speed.rate, get(3).enabled), (0.5, false));
    assert_eq!(p.media.iter().find(|m| m.name == "Long & wide").unwrap().path, "/jobs/clips/long one.mov");
    assert_eq!(seq(&p).tracks[1].clips[0].params["color"].value.text(), "#ff0000");
    assert_eq!(seq(&p).tracks[2].clips[0].params["text"].value.text(), "a < b");
    for what in ["Elements of type 'wobble'", "Generated clip 'Clouds'", "contain themselves", "Clips with no length"] {
        assert!(any(&r.lost, what), "{what}: {r:#?}");
    }
}

#[test]
fn broken_files_explain_themselves() {
    let go = |t: &str| import(t, Path::new("x.fcpxml")).unwrap_err().to_string();
    assert!(go("<fcpxml version=\"1.10\"/>").contains("no project and no clips"));
    assert!(go("<fcpxml version=\"1.10\"><library><event>").contains("ends inside <event>"));
    assert!(go("<fcpxml version=\"1.10\"><resources><asset id=\"r1\"").contains("not a valid FCPXML file"));
    // Clips without a project come in one after another.
    let t = r#"<fcpxml version="1.9"><resources><format id="f" name="FFVideoFormat1080p2997"/><asset id="a" name="One" src="file:///a.mov" hasVideo="1" format="f" duration="1001/100s"/></resources>
        <event><asset-clip ref="a"/><asset-clip ref="a" name="Two" start="1001/1000s" duration="1001/1000s"/></event></fcpxml>"#;
    let (p, r) = import(t, Path::new("x.fcpxml")).unwrap();
    check(&p);
    assert_eq!(show(&p), ["V1 | One | 0 300 0", "V1 | Two | 300 30 30"]);
    assert!(any(&r.changed, "no project"), "{r:#?}");
}

#[test]
fn sound_that_differs_from_its_picture_stays_apart() {
    let rate = Rate::new(30000, 1001);
    let mut p = simple(rate);
    {
        // A split edit: the sound of shot 2 starts ten frames early, and its dissolve has a matching cross fade nowhere.
        let q = Arc::make_mut(&mut p.sequences[0]);
        let a = Arc::make_mut(&mut q.tracks[1]);
        Arc::make_mut(&mut a.clips[0]).duration = 90;
        let c = Arc::make_mut(&mut a.clips[1]);
        (c.start, c.duration, c.src_in) = (90, 87, rate.seconds(290));
        let id = (a.clips[0].id, a.clips[1].id);
        a.transitions.push(Transition {
            id: 900_001,
            kind: "crossfade".into(),
            left: Some(id.0),
            right: Some(id.1),
            duration: 10,
            align: Align::Center,
            ease: Ease::Linear,
            params: ParamMap::new(),
        });
        q.tracks[1..].iter().for_each(|t| assert!(t.kind == TrackKind::Audio));
    }
    p.next_id = p.next_id.max(900_002);
    check(&p);
    let (text, out, q, _) = trip(F, &p);
    for kind in [TrackKind::Video, TrackKind::Audio] {
        assert_eq!(rows(&q, kind), rows(&p, kind), "{text}");
        assert_eq!(times(&q, kind), times(&p, kind), "{text}");
    }
    assert!(any(&out.lost, "Links between picture and sound that do not cover the same range"), "{out:#?}");
    // Without the cross fade the split edit is one element with its own sound range, and stays linked.
    let q = Arc::make_mut(&mut p.sequences[0]);
    Arc::make_mut(&mut q.tracks[1]).transitions.clear();
    let c = Arc::make_mut(&mut Arc::make_mut(&mut q.tracks[1]).clips[1]);
    c.audio.params.insert("volume".into(), keys(&[(0, (-20.0).into(), Ease::Linear), (30, 0.0.into(), Ease::Linear)]));
    let (text, out, q, _) = trip(F, &p);
    assert_eq!(text.matches("audioStart=").count(), 2);
    for kind in [TrackKind::Video, TrackKind::Audio] {
        assert_eq!(rows(&q, kind), rows(&p, kind), "{text}");
    }
    assert_eq!(links(&q), links(&p));
    let c = &seq(&q).tracks_of(TrackKind::Audio).next().unwrap().clips[1];
    assert_eq!(c.audio.params["volume"].keys.iter().map(|k| (k.t, k.v.num())).collect::<Vec<_>>(), [(0, -20.0), (30, 0.0)]);
    assert!(!any(&out.lost, "Links"), "{out:#?}");
}
