mod common;
use common::*;
use std::path::Path;
use vv_core::*;
use vv_interchange::{Format, import};

const F: Format = Format::Fcp7Xml;

fn times(p: &Project) -> Vec<(i64, i64, String, Align)> {
    let s = seq(p);
    {
        let mut v: Vec<_> = s
            .tracks_of(TrackKind::Video)
            .flat_map(|t| {
                t.transitions.iter().map(|x| {
                    let a = t.transition_span(x).unwrap();
                    (a.0, a.1, x.kind.clone(), x.align)
                })
            })
            .collect();
        v.sort_by_key(|x| x.0);
        v
    }
}

#[test]
fn a_plain_cut_is_exact_at_every_rate() {
    for rate in RATES {
        let p = simple(rate);
        let (text, _, q, r) = trip(F, &p);
        assert_eq!(seq(&q).settings.rate, rate);
        for kind in [TrackKind::Video, TrackKind::Audio] {
            assert_eq!(rows(&q, kind), rows(&p, kind), "{rate:?}\n{text}");
        }
        assert_eq!(links(&q), links(&p));
        assert_eq!(times(&q), times(&p));
        assert_eq!(seq(&q).tracks.len(), 3);
        let marks = |p: &Project| seq(p).markers.iter().map(|m| (m.frame, m.duration, m.name.clone(), m.color)).collect::<Vec<_>>();
        assert_eq!(marks(&q), marks(&p));
        assert!(r.lost.is_empty(), "{:?}", r.lost);
        assert!(text.contains("<!DOCTYPE xmeml>") && text.contains("file://localhost/footage/Day%201/"));
    }
}

#[test]
fn a_rich_project_keeps_what_the_format_can_hold() {
    for rate in RATES {
        let p = rich(rate);
        let (_, out, q, _) = trip(F, &p);
        for name in ["Shot 1", "Shot 2", "Shot 3", "Slow", "Backwards", "Freeze", "Ramp", "Nest", "Photo", "Card", "PiP", "Film", "Heading", "Theme"] {
            let (a, b) = (find(&p, name), find(&q, name));
            assert_eq!((a.start, a.duration, a.enabled), (b.start, b.duration, b.enabled), "{name} at {rate:?}");
            assert!((a.src_in - b.src_in).abs() < 0.3 / rate.fps(), "{name} at {rate:?}: {} {}", a.src_in, b.src_in);
            assert_eq!((a.speed.reverse, a.speed.freeze), (b.speed.reverse, b.speed.freeze), "{name}");
            assert!((a.source_span(rate) - b.source_span(rate)).abs() < 0.5 / rate.fps(), "{name}");
        }
        let (a, b) = (find(&p, "Ramp"), find(&q, "Ramp"));
        let (m, n) = (a.time_map(rate), b.time_map(rate));
        for f in 0..a.duration {
            assert!((m.at(f as f64) - n.at(f as f64)).abs() * rate.fps() < 1.0, "ramp frame {f} at {rate:?}");
        }
        assert_eq!(times(&q), times(&p));
        assert_eq!(links(&q), links(&p));
        let pip = find(&q, "PiP");
        assert_eq!((pip.blend, pip.label, pip.note.as_str()), (Blend::Screen, 5, "Shows the product"));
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
        assert_eq!(t.transform["position"].value.list(), [0.0, 300.0]);
        let nested = q.sequences.iter().find(|s| s.name == "Nested").unwrap();
        assert_eq!((nested.tracks[0].clips[0].duration, nested.settings.rate.frames(nested.tracks[0].clips[0].src_in)), (150, 60));
        for what in [
            "Effect 'Glow': Multi",
            "Masks: PiP",
            "Transcripts of media",
            "Expressions",
            "Adjustment layers",
            "Title animation in 'rise'",
            "Caption track with 3 captions",
        ] {
            assert!(any(&out.lost, what), "{what}: {:#?}", out.lost);
        }
        for what in ["Multicam clips", "Speed ramps", "Freeze frames", "'Whip pan'", "Track volume"] {
            assert!(any(&out.changed, what), "{what}: {:#?}", out.changed);
        }
    }
}

fn fixture(name: &str) -> (Project, vv_interchange::Report) {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)).unwrap();
    let (p, r) = import(&text, &Path::new("/jobs").join(name)).unwrap();
    check(&p);
    (p, r)
}

#[test]
fn premiere_file() {
    let (p, r) = fixture("premiere.xml");
    let s = seq(&p);
    let rate = Rate::new(24000, 1001);
    assert_eq!((s.name.as_str(), s.settings.rate, s.settings.width, s.settings.height), ("Interview v3", rate, 1920, 1080));
    // The cut lies in the middle of the dissolve, and -1 is worked out from it.
    assert_eq!(
        rows(&p, TrackKind::Video),
        [
            ("A001.mov".into(), 0, 100, 48, "/Volumes/Raid/A001.mov".into()),
            ("B002.mov".into(), 100, 60, 212, "/Volumes/Raid/B 002.mov".into()),
            ("Big matte".into(), 200, 24, 0, String::new()),
        ]
    );
    assert_eq!(times(&p), [(88, 112, "cross_dissolve".into(), Align::Center)]);
    // Two halves of a stereo track are one track here.
    assert_eq!(s.tracks_of(TrackKind::Audio).map(|t| t.clips.len()).collect::<Vec<_>>(), [1, 1]);
    assert_eq!(links(&p), [(0, 0)]);
    assert!((find(&p, "A001.mov").transform["position"].value.list()[1] - 127.0).abs() < 0.01);
    // A UHD file at 50 % fills an HD frame, which is our normal size.
    assert!(!find(&p, "B002.mov").transform.contains_key("scale"));
    assert_eq!(p.media.iter().find(|m| m.name == "A001.mov").unwrap().tags, ["tc=01:00:00:00", "reel=A001"]);
    assert_eq!(s.markers.iter().map(|m| (m.frame, m.name.as_str(), m.note.as_str())).collect::<Vec<_>>(), [(33, "Look here", "Too dark")]);
    assert!(any(&r.lost, "Effect 'Lumetri Color': A001.mov"), "{r:#?}");
    let bin = p.media.iter().find(|m| m.name == "A001.mov").unwrap().bin.unwrap();
    assert_eq!(p.bins.iter().find(|b| b.id == bin).unwrap().name, "Day 1");
    let music = &s.tracks_of(TrackKind::Audio).nth(1).unwrap().clips[0];
    assert!((music.audio.params["volume"].value.num() + 6.0206).abs() < 0.001);
}

#[test]
fn final_cut_seven_file_with_odd_parts() {
    let (p, r) = fixture("fcp7.xml");
    let s = seq(&p);
    assert_eq!((s.name.as_str(), s.settings.rate, s.settings.width), ("Reel", Rate::new(30000, 1001), 720));
    let v: Vec<_> = rows(&p, TrackKind::Video);
    assert_eq!(v[0], ("Reversed".into(), 0, 60, 800, "/Media/Tape 1/shot.mov".into()));
    let back = find(&p, "Reversed");
    assert!(back.speed.reverse && back.speed.rate == 2.0);
    let ramp = find(&p, "Ramped");
    let m = ramp.time_map(s.settings.rate);
    for (f, src) in [(0.0, 100.0), (30.0, 130.0), (60.0, 220.0)] {
        assert!((m.at(f) * s.settings.rate.fps() - src).abs() < 0.01, "{f}");
    }
    let still = find(&p, "Held");
    assert!(still.speed.freeze && s.settings.rate.frames(still.src_in) == 77);
    let subs: Vec<_> = s.clips().filter(|(_, c)| matches!(&c.content, Content::Generator { kind } if kind == "title")).map(|(_, c)| c).collect();
    assert_eq!(subs.iter().map(|c| c.params["text"].value.text()).collect::<Vec<_>>(), ["First line", "Second\nline"]);
    // The second only names what differs from the first.
    assert_eq!(subs[1].params["font"].value.text(), "Futura");
    assert_eq!((subs[1].start, subs[1].duration), (60, 60));
    assert_eq!(s.tracks_of(TrackKind::Audio).count(), 1);
    assert_eq!(links(&p), [(0, 0)]);
    let nested = s.clips().find(|(_, c)| matches!(c.content, Content::Sequence { .. })).unwrap().1;
    assert_eq!((nested.start, nested.duration), (300, 30));
    assert!(any(&r.lost, "Generated clip 'Stripes'") && any(&r.changed, "starts at 01:00:00;00"), "{r:#?}");
}

#[test]
fn broken_files_explain_themselves() {
    let go = |t: &str| import(t, Path::new("x.xml")).unwrap_err().to_string();
    assert!(go("<xmeml version=\"5\"/>").contains("holds no sequence"));
    assert!(go("<xmeml version=\"5\"><clip id=\"a\"><name>x</name></clip></xmeml>").contains("clips but no sequence"));
    assert!(go("<xmeml version=\"5\"><sequence>").contains("ends inside <sequence>"));
    // A sequence that holds itself, clips that end before they start and no rate at all.
    let t = r#"<xmeml version="5"><sequence id="s"><name>Loop</name><media><video><track>
        <clipitem><start>0</start><end>10</end><in>0</in><out>10</out><sequence id="s"/></clipitem>
        <clipitem><start>50</start><end>20</end><file id="gone"/></clipitem>
        <clipitem><name>ok</name><start>20</start><end>30</end><in>5</in><file id="nowhere"/></clipitem></track></video></media></sequence></xmeml>"#;
    let (p, r) = import(t, Path::new("x.xml")).unwrap();
    check(&p);
    assert_eq!(rows(&p, TrackKind::Video), [("ok".into(), 20, 10, 5, String::new())]);
    assert!(any(&r.lost, "contain themselves") && any(&r.changed, "no usable frame rate"), "{r:#?}");
}
