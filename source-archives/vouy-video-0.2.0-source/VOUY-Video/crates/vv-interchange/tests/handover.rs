//! Handing a film over: the timecode of the recordings, and files written for one program.

mod common;

use common::*;
use std::path::Path;
use std::sync::Arc;
use vv_core::*;
use vv_interchange::{Format, Target, export, export_for, import};

const NTSC: Rate = Rate::new(30000, 1001);
const NTSC2: Rate = Rate::new(60000, 1001);

/// Recordings with a clock: their rate, whether it drops numbers, the frame they start on and how that reads.
const CLOCKS: [(Rate, bool, i64, &str); 12] = [
    (Rate::new(24000, 1001), false, 86400 + 7, "01:00:00:07"),
    (Rate::new(24, 1), false, 24 * 36061 + 23, "10:01:01:23"),
    (Rate::new(25, 1), false, 25 * 3600, "01:00:00:00"),
    (NTSC, true, 107_892, "01:00:00;00"),
    (NTSC, true, 1800, "00:01:00;02"),
    (NTSC, false, 108_000, "01:00:00:00"),
    (NTSC, false, 30 * 83_661 + 29, "23:14:21:29"),
    (Rate::new(30, 1), false, 30 * 7262 + 1, "02:01:02:01"),
    (Rate::new(50, 1), false, 50 * 3600 + 49, "01:00:00:49"),
    (NTSC2, true, 3600, "00:01:00;04"),
    (NTSC2, false, 216_000 + 59, "01:00:00:59"),
    (Rate::new(60, 1), false, 60 * 3600 + 31, "01:00:00:31"),
];

/// One film at the rate of its recording: a shot with its sound, the picture of a shot alone, its sound alone, and
/// a sound file that starts between two frames.
fn recorded(rate: Rate, drop: bool, count: i64) -> Project {
    let mut p = Project::with_settings("Handover", SequenceSettings { rate, ..SequenceSettings::default() });
    let a = media(&mut p, "/cards/A001/A001 C002 (take 3).mov", MediaKind::Video, 60.0, rate, (3840, 2160), true);
    let w = media(&mut p, "/sound/SC01-T003.wav", MediaKind::Audio, 90.0, rate, (0, 0), true);
    for (id, start) in [(a, StartTime { count, rate, drop }), (w, StartTime { count: 48000 * 3601 + 123, rate: Rate::new(48000, 1), drop: false })] {
        let m = Arc::make_mut(p.media.iter_mut().find(|m| m.id == id).unwrap());
        m.info.start = Some(start);
        m.info.recorded = Some("2026-03-14T09:26:53+01:00".into());
        m.info.reel = Some(if id == a { "A001" } else { "SR7" }.into());
    }
    let link = p.new_id();
    let shot = |p: &mut Project, name: &str, media, start, from| clip(p, name, Content::Media { media }, start, 50, rate.seconds(from));
    let mut v = vec![shot(&mut p, "Both", a, 0, 10), shot(&mut p, "Picture alone", a, 50, 200)];
    let mut s = vec![shot(&mut p, "Both", a, 0, 10), shot(&mut p, "Sound alone", a, 120, 333)];
    (v[0].link, s[0].link) = (Some(link), Some(link));
    let room = vec![shot(&mut p, "Recorder", w, 5, 40)];
    v[1].speed.rate = 1.0;
    s[1].audio.params.insert("volume".into(), Param::from(-3.0));
    let tracks = [(TrackKind::Video, "V1", v), (TrackKind::Audio, "A1", s), (TrackKind::Audio, "A2", room)];
    let tracks = tracks.map(|(kind, name, clips)| Arc::new(track(&mut p, kind, name, clips)));
    Arc::make_mut(&mut p.sequences[0]).tracks = tracks.into();
    check(&p);
    p
}

fn by_path<'a>(p: &'a Project, end: &str) -> &'a MediaItem {
    p.media.iter().find(|m| m.path.ends_with(end)).unwrap_or_else(|| panic!("no file {end}: {:?}", p.media.iter().map(|m| &m.path).collect::<Vec<_>>()))
}

/// A clock read by counting minutes, as the standard describes it: two numbers of every minute are left out, and four at
/// twice the rate, but none in every tenth minute.
fn counted(mut frame: i64, base: i64, drop: bool) -> String {
    let mut minute = 0;
    let left_out = |minute: i64| if drop && minute % 10 > 0 { base / 15 } else { 0 };
    while frame >= 60 * base - left_out(minute) {
        frame -= 60 * base - left_out(minute);
        minute += 1;
    }
    frame += left_out(minute);
    format!("{:02}:{:02}:{:02}{}{:02}", minute / 60, minute % 60, frame / base, if drop { ';' } else { ':' }, frame % base)
}

#[test]
fn clocks_agree_with_a_count_by_minutes() {
    for (rate, drop, ..) in CLOCKS {
        let base = rate.fps().round() as i64;
        let ten = base * 600 - if drop { 9 * base / 15 } else { 0 };
        // Around each of the first 21 minutes, around each hour of a day and the first after it, and anywhere.
        let minutes = (0..21).map(|m| m * 60 * base - if drop { base / 15 * (m - m / 10) } else { 0 });
        let near = minutes.chain((0..=25).map(|h| ten * 6 * h)).flat_map(|at| at - 3..at + 6);
        for frame in near.chain((0..300).map(|i| i * i * 7919 % (ten * 144))).filter(|f| *f >= 0) {
            let text = StartTime { count: frame, rate, drop }.text(rate);
            assert_eq!(text, counted(frame, base, drop), "{frame} at {}", rate.fps());
            let clock = if drop { rate } else { Rate::new(base as u32, 1) };
            assert_eq!(clock.parse_timecode(&text), Some(frame), "{text}");
        }
        assert_eq!(rate.parse_timecode(&rate.timecode(-1801)), Some(-1801));
    }
}

#[test]
fn known_timecodes_come_back_through_every_form() {
    for (rate, drop, count, text) in CLOCKS {
        let p = recorded(rate, drop, count);
        assert_eq!(by_path(&p, ".mov").info.start.unwrap().text(rate), text);
        for format in Format::ALL {
            for target in Target::ALL {
                let who = format!("{format:?} for {target:?} at {}, {text}", rate.fps());
                let (out, _) = export_for(format, target, &p, p.active_sequence).unwrap();
                let (q, _) = import(&out, Path::new("/nowhere/a.x")).unwrap_or_else(|e| panic!("{who}: {e}"));
                check(&q);
                let m = by_path(&q, "A001 C002 (take 3).mov");
                let start = m.info.start.unwrap_or_else(|| panic!("{who}: no start\n{out}"));
                assert_eq!((start.text(rate).as_str(), start.count, start.rate, start.drop), (text, count, rate, drop), "{who}");
                let reel = m.tags.iter().find_map(|t| t.strip_prefix("reel=")).or(m.info.reel.as_deref());
                assert_eq!(reel, Some("A001"), "{who}");
                // The clips still show the same moments of the recording.
                assert_eq!(rows(&q, TrackKind::Video), rows(&p, TrackKind::Video), "{who}\n{out}");
                let heard = |p: &Project| {
                    let mut v = rows(p, TrackKind::Audio);
                    v.sort();
                    v
                };
                assert_eq!(heard(&q), heard(&p), "{who}\n{out}");
                // Sound counts in samples. FCPXML and OTIO keep them, the other two hold whole frames.
                let w = by_path(&q, ".wav").info.start.unwrap_or_else(|| panic!("{who}: no start for the sound\n{out}"));
                let off = (w.seconds() - 3601.0 - 123.0 / 48000.0).abs();
                let fine = matches!(format, Format::Fcpxml | Format::Otio);
                assert!(off < if fine { 1e-9 } else { 0.5001 / rate.fps() }, "{who}: {off}");
            }
        }
    }
}

#[test]
fn other_programs_can_read_the_timecode() {
    let text = |format, drop, count| {
        let p = recorded(NTSC, drop, count);
        export(format, &p, p.active_sequence).unwrap().0
    };
    let has = |t: &str, what: &str| assert!(t.contains(what), "{what}\n{t}");
    // One hour on the clock is 107892 frames with dropped numbers and 108000 without.
    let (drop, plain) = (text(Format::Fcpxml, true, 107_892), text(Format::Fcpxml, false, 108_000));
    has(&drop, "start=\"8999991/2500s\"");
    has(&drop, "tcFormat=\"DF\" audioRole");
    has(&plain, "start=\"18018/5s\"");
    has(&plain, "tcFormat=\"NDF\" audioRole");
    let (drop, plain) = (text(Format::Fcp7Xml, true, 107_892), text(Format::Fcp7Xml, false, 108_000));
    has(&drop, "<string>01:00:00;00</string>\n");
    has(&drop, "<frame>107892</frame>");
    has(&plain, "<string>01:00:00:00</string>\n");
    has(&plain, "<frame>108000</frame>");
    has(&plain, "<displayformat>NDF</displayformat>");
    let (drop, plain) = (text(Format::Edl, true, 107_892), text(Format::Edl, false, 108_000));
    has(&drop, "001  A001     V     C        01:00:00;10 01:00:02;00 01:00:00;00 01:00:01;20\n");
    // The source shows what the camera wrote, the record side the clock of the timeline.
    has(&plain, "001  A001     V     C        01:00:00:10 01:00:02:00 01:00:00;00 01:00:01;20\n");
    has(&plain, "* SOURCE START: 01:00:00:00\n");
}

#[test]
fn lists_with_both_kinds_of_timecode_are_read() {
    let list = |fcm: &str, a: &str, b: &str| {
        let t = format!("TITLE: x\n{fcm}\n001  A1 V C {a} {b} 01:00:00;00 01:00:02;00\n");
        import(&t, Path::new("/nowhere/a.edl")).unwrap().0
    };
    let start = |p: &Project| p.media[0].info.start.map(|s| (s.count, s.drop));
    assert_eq!(start(&list("", "01:00:00:00", "01:00:02:00")), Some((108_000, false)));
    assert_eq!(start(&list("FCM: DROP FRAME", "01:00:00;00", "01:00:02;00")), Some((107_892, true)));
    // Without a semicolon anywhere the line at the top decides.
    let t = "TITLE: x\nFCM: DROP FRAME\n001  A1 V C 01:00:00:00 01:00:02:00 01:00:00:00 01:00:02:00\n";
    assert_eq!(start(&import(t, Path::new("/nowhere/a.edl")).unwrap().0), Some((107_892, true)));
}

#[test]
fn an_old_project_loads_and_writes_nothing_new() {
    let old = r#"{"duration":12.5,"width":1920,"height":1080,"rate":{"num":25,"den":1},"has_video":true,"has_audio":false,"container":"mov"}"#;
    let info: MediaInfo = serde_json::from_str(old).unwrap();
    assert_eq!((info.duration, info.start, &info.recorded, &info.reel), (12.5, None, &None, &None));
    let back = serde_json::to_value(&info).unwrap();
    for key in ["start", "recorded", "reel"] {
        assert!(back.get(key).is_none(), "{key} is written though it is empty");
    }
    let info = MediaInfo { start: Some(StartTime { count: 107_892, rate: NTSC, drop: true }), reel: Some("A001".into()), ..info };
    let text = serde_json::to_string(&info).unwrap();
    assert_eq!(serde_json::from_str::<MediaInfo>(&text).unwrap(), info);
    // An older program does not know the fields and passes over them.
    #[derive(serde::Deserialize)]
    struct Before {
        duration: f64,
    }
    assert_eq!(serde_json::from_str::<Before>(&text).unwrap().duration, 12.5);
}

/// The value of an attribute in the first element that holds all the given words.
fn attr<'a>(text: &'a str, words: &[&str], key: &str) -> &'a str {
    let line = text.lines().find(|l| words.iter().all(|w| l.contains(w))).unwrap_or_else(|| panic!("no line with {words:?}\n{text}"));
    let from = line.find(&format!(" {key}=\"")).unwrap_or_else(|| panic!("no {key} in {line}")) + key.len() + 3;
    &line[from..from + line[from..].find('"').unwrap()]
}

#[test]
fn a_file_for_resolve_differs_where_its_users_say() {
    let rate = Rate::new(25, 1);
    let mut p = recorded(rate, false, 90_000);
    {
        let id = by_path(&p, ".mov").id;
        Arc::make_mut(p.media.iter_mut().find(|m| m.id == id).unwrap()).name = "The good one".into();
        let q = Arc::make_mut(&mut p.sequences[0]);
        let v = Arc::make_mut(&mut q.tracks[0]);
        let both = Arc::make_mut(&mut v.clips[0]);
        both.transform.insert("position".into(), Param::from([192.0, -108.0]));
        both.transform.insert("crop_left".into(), Param::from(10.0));
        both.transform.insert("crop_top".into(), Param::from(20.0));
        both.speed.rate = 0.5;
        let sound = Arc::make_mut(&mut Arc::make_mut(&mut q.tracks[1]).clips[0]);
        sound.speed.rate = 0.5;
    }
    let (any_text, any_report) = export_for(Format::Fcpxml, Target::Any, &p, p.active_sequence).unwrap();
    let (text, report) = export_for(Format::Fcpxml, Target::Resolve, &p, p.active_sequence).unwrap();
    // By the format: hundredths of the height of the frame. For Resolve: counted before a UHD file is made half as large.
    assert_eq!(attr(&any_text, &["<adjust-transform"], "position"), "17.777778 10");
    assert_eq!(attr(&text, &["<adjust-transform"], "position"), "35.555556 20");
    assert_eq!((attr(&any_text, &["<trim-rect"], "left"), attr(&any_text, &["<trim-rect"], "top")), ("17.777778", "20"));
    assert_eq!((attr(&text, &["<trim-rect"], "left"), attr(&text, &["<trim-rect"], "top")), ("35.555556", "40"));
    // Files are named as they are on the drive.
    assert_eq!(attr(&any_text, &["<asset ", "hasVideo"], "name"), "The good one");
    assert_eq!(attr(&text, &["<asset ", "hasVideo"], "name"), "A001 C002 (take 3).mov");
    // The new time of a slowed clip starts at zero, and the timecode of the file only stands in the old time.
    assert_eq!((attr(&any_text, &["name=\"Both\""], "start"), attr(&any_text, &["<timept"], "time")), ("18004/5s", "3600s"));
    assert_eq!((attr(&text, &["name=\"Both\""], "start"), attr(&text, &["<timept"], "time")), ("4/5s", "0s"));
    assert_eq!([attr(&any_text, &["<timept"], "value"), attr(&text, &["<timept"], "value")], ["3600s"; 2]);
    // A picture or a sound alone goes through a compound clip.
    for (name, part) in [("Picture alone", "video"), ("Sound alone", "audio")] {
        let name = format!("name=\"{name}\"");
        assert_eq!(attr(&any_text, &["<asset-clip", &name], "srcEnable"), part);
        assert_eq!(attr(&text, &["<ref-clip", &name], "srcEnable"), part);
    }
    // Signs that the text of the format allows are coded in both.
    for t in [&any_text, &text] {
        assert!(t.contains("src=\"file:///cards/A001/A001%20C002%20%28take%203%29.mov\""), "{t}");
    }
    assert!(any(&report.changed, "DaVinci Resolve is said to") && !any(&any_report.changed, "Resolve"), "{report:#?}");
    // For other programs nothing differs from the plain file.
    for target in [Target::FinalCut, Target::Premiere] {
        assert_eq!(export_for(Format::Fcpxml, target, &p, p.active_sequence).unwrap().0, any_text);
    }
    let odd = export_for(Format::Fcpxml, Target::Premiere, &p, p.active_sequence).unwrap().1;
    assert!(any(&odd.changed, "Premiere Pro may not read this kind of file. Final Cut Pro 7 XML suits it better"), "{odd:#?}");
}

/// A 25 fps recording in a 24 fps film: sound, a moving picture and a slowed picture.
fn mixed() -> Project {
    let mut p = Project::with_settings("Mixed", SequenceSettings { rate: Rate::new(24, 1), ..SequenceSettings::default() });
    let a = media(&mut p, "/cards/A001.mov", MediaKind::Video, 60.0, Rate::new(25, 1), (1920, 1080), true);
    let w = media(&mut p, "/sound/room.wav", MediaKind::Audio, 60.0, Rate::new(30, 1), (0, 0), true);
    let mut moving = clip(&mut p, "Moving", Content::Media { media: a }, 0, 48, 8.0);
    moving.transform.insert("position".into(), keys(&[(0, [0.0, 0.0].into(), Ease::Linear), (24, [96.0, 0.0].into(), Ease::Linear)]));
    let mut slow = clip(&mut p, "Slow", Content::Media { media: a }, 48, 48, 16.0);
    slow.speed.rate = 0.5;
    let heard = clip(&mut p, "Heard", Content::Media { media: a }, 0, 48, 8.0);
    let room = clip(&mut p, "Room", Content::Media { media: w }, 0, 48, 4.0);
    let tracks = [(TrackKind::Video, "V1", vec![moving, slow]), (TrackKind::Audio, "A1", vec![heard]), (TrackKind::Audio, "A2", vec![room])];
    let tracks = tracks.map(|(kind, name, clips)| Arc::new(track(&mut p, kind, name, clips)));
    Arc::make_mut(&mut p.sequences[0]).tracks = tracks.into();
    check(&p);
    p
}

#[test]
fn a_final_cut_seven_file_for_resolve_counts_in_frames_of_the_file() {
    let p = mixed();
    let read = |target| export_for(Format::Fcp7Xml, target, &p, p.active_sequence).unwrap().0;
    // Rate, first and last source frame and first keyframes of a clip.
    let numbers = |t: &str, name: &str| {
        let from = t.find(&format!("<name>{name}</name>")).unwrap();
        let part = &t[from..from + t[from..].find("</clipitem>").unwrap()];
        let all = |tag: &str| part.split(&format!("<{tag}>")).skip(1).map(|v| v.split('<').next().unwrap().parse::<f64>().unwrap()).collect::<Vec<_>>();
        (all("timebase")[0], all("in")[0], all("out")[0], all("when"))
    };
    let (plain, resolve) = (read(Target::Any), read(Target::Resolve));
    assert_eq!(numbers(&plain, "Moving"), (24.0, 192.0, 240.0, vec![192.0, 216.0]));
    assert_eq!(numbers(&resolve, "Moving"), (25.0, 200.0, 250.0, vec![200.0, 225.0]));
    assert_eq!(numbers(&plain, "Heard"), (24.0, 192.0, 240.0, vec![]));
    assert_eq!(numbers(&resolve, "Heard"), (25.0, 200.0, 250.0, vec![]));
    assert_eq!(numbers(&plain, "Slow"), (24.0, 768.0, 816.0, vec![0.0, 768.0, 816.0, 2880.0]));
    assert_eq!(numbers(&resolve, "Slow"), (25.0, 800.0, 850.0, vec![0.0, 800.0, 850.0, 3000.0]));
    // A sound file has no frames of its own, so it counts as the timeline does.
    assert_eq!(numbers(&resolve, "Room"), (24.0, 96.0, 144.0, vec![]));
    assert!(plain.contains("<pathurl>file://localhost/cards/A001.mov</pathurl>"));
    assert!(resolve.contains("<pathurl>file://localhost//cards/A001.mov</pathurl>"));
    for t in [plain, resolve] {
        let q = import(&t, Path::new("/nowhere/a.xml")).unwrap().0;
        same(&p, &q, 0.01);
    }
}

fn near(a: &ParamMap, b: &ParamMap, who: &str) {
    let list = |m: &ParamMap| m.iter().map(|(k, q)| (k.clone(), q.keys.iter().map(|k| k.t).collect::<Vec<_>>())).collect::<Vec<_>>();
    assert_eq!(list(a), list(b), "{who}");
    for (k, q) in a {
        let values = |q: &Param| std::iter::once(&q.value).chain(q.keys.iter().map(|k| &k.v)).flat_map(|v| v.list()).collect::<Vec<_>>();
        for (x, y) in values(q).iter().zip(values(&b[k])) {
            assert!((x - y).abs() < 0.05, "{who}: {k} is {y}, not {x}");
        }
    }
}

/// Every clip of `a` stands in `b` at the same place, shows the same moments and looks and sounds the same.
fn same(a: &Project, b: &Project, tolerance: f64) {
    let all = |p: &Project| {
        let mut v: Vec<(TrackKind, Clip)> = seq(p).clips().map(|(t, c)| (t.kind, Clip::clone(c))).collect();
        v.sort_by(|x, y| (x.0 as u8, x.1.start, &x.1.name, path_of(p, &x.1)).cmp(&(y.0 as u8, y.1.start, &y.1.name, path_of(p, &y.1))));
        v
    };
    let (x, y) = (all(a), all(b));
    assert_eq!(x.len(), y.len(), "{:?}\n{:?}", x.iter().map(|c| &c.1.name).collect::<Vec<_>>(), y.iter().map(|c| &c.1.name).collect::<Vec<_>>());
    for ((k, c), (l, d)) in x.iter().zip(&y) {
        let who = format!("{} at {}", c.name, c.start);
        assert_eq!((k, &c.name, c.start, c.duration, c.enabled), (l, &d.name, d.start, d.duration, d.enabled));
        assert_eq!((path_of(a, c), c.speed.reverse, c.speed.freeze), (path_of(b, d), d.speed.reverse, d.speed.freeze), "{who}");
        assert!((c.src_in - d.src_in).abs() < tolerance, "{who} starts at {} instead of {}", d.src_in, c.src_in);
        let rate = seq(a).settings.rate;
        for f in [0.0, c.duration as f64 / 2.0, c.duration as f64] {
            let (s, t) = (c.time_map(rate).at(f), d.time_map(rate).at(f));
            assert!((s - t).abs() < tolerance * 2.0, "{who} shows {t} instead of {s} at frame {f}");
        }
        near(&c.transform, &d.transform, &who);
        near(&c.audio.params, &d.audio.params, &who);
    }
}

#[test]
fn a_file_for_resolve_comes_back_like_a_plain_one() {
    for rate in RATES {
        let mut p = rich(rate);
        // The recordings of the film carry timecode, as real ones do.
        for m in p.media.iter_mut().filter(|m| m.kind != MediaKind::Image) {
            let m = Arc::make_mut(m);
            m.tags.retain(|t| !t.starts_with("tc="));
            m.info.start = Some(StartTime { count: m.info.rate.frames(36_000.0), rate: m.info.rate, drop: false });
        }
        for format in [Format::Fcpxml, Format::Fcp7Xml] {
            let back = |target| {
                let (text, _) = export_for(format, target, &p, p.active_sequence).unwrap();
                // To try the files in the programs themselves, name a folder for them.
                if let Some(dir) = std::env::var_os("VOUY_KEEP_FILES") {
                    std::fs::write(Path::new(&dir).join(format!("{target:?} {:.3}.{}", rate.fps(), format.extension())), &text).unwrap();
                }
                let q = import(&text, Path::new("/nowhere/a.x")).unwrap().0;
                check(&q);
                q
            };
            let (plain, resolve) = (back(Target::Any), back(Target::Resolve));
            same(&plain, &resolve, 1.0 / rate.fps());
            assert_eq!(links(&plain), links(&resolve), "{format:?}");
        }
    }
}
