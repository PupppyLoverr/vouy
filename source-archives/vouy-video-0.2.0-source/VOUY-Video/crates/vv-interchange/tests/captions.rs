mod common;
use common::*;
use vv_core::edit::CaptionLine;
use vv_core::*;
use vv_interchange::{read_caption_style, read_captions, write_captions, write_captions_with};

const R: Rate = Rate::new(30000, 1001);

fn times(l: &[CaptionLine]) -> Vec<(i64, i64, &str)> {
    l.iter().map(|c| (c.start, c.duration, c.text.as_str())).collect()
}

fn with_captions(rate: Rate, lines: Vec<CaptionLine>, style: ParamMap) -> (Project, Id) {
    let mut e = Editor::new(Project::with_settings("c", SequenceSettings { rate, ..SequenceSettings::default() }));
    let s = e.project().active_sequence;
    let out = e.apply(Command::SetCaptions { sequence: s, track: None, name: None, lines, style }).unwrap();
    ((**e.project()).clone(), out.created[0])
}

fn sample() -> Vec<CaptionLine> {
    vec![
        CaptionLine { start: 1, duration: 44, text: "Hello & <b> there".into(), words: vec![] },
        CaptionLine { start: 45, duration: 1, text: "3 --> 4 {brace}".into(), words: vec![] },
        CaptionLine { start: 1800, duration: 77, text: "Zwei Zeilen\n漢字 🎬".into(), words: vec![] },
        CaptionLine { start: 107_892, duration: 30, text: "42".into(), words: vec![] },
    ]
}

#[test]
fn every_format_keeps_frames_and_text() {
    for rate in RATES {
        let (p, t) = with_captions(rate, sample(), ParamMap::new());
        for ext in ["srt", "vtt", "ass"] {
            let text = write_captions(&p, p.active_sequence, t, ext).unwrap();
            let back = read_captions(&text, ext, rate).unwrap();
            let mut want = times(&sample()).into_iter().map(|(a, b, c)| (a, b, c.to_string())).collect::<Vec<_>>();
            if ext == "ass" {
                want[1].2 = "3 --> 4 (brace)".into();
            }
            if ext == "srt" {
                // SRT has no way to write a tag as text.
                want[0].2 = "Hello & there".into();
            }
            let got: Vec<_> = back.iter().map(|c| (c.start, c.duration, c.text.clone())).collect();
            assert_eq!(got, want, "{ext} at {rate:?}\n{text}");
        }
    }
}

#[test]
fn plain_text_is_only_words() {
    let (p, t) = with_captions(R, sample(), ParamMap::new());
    let (text, r) = write_captions_with(&p, p.active_sequence, t, "txt").unwrap();
    assert_eq!(text, "Hello & <b> there\n3 --> 4 {brace}\nZwei Zeilen 漢字 🎬\n42\n");
    assert!(any(&r.lost, "All times"));
}

#[test]
fn word_times_survive_when_words_are_highlighted() {
    let word = |t: &str, a: f64, b: f64| Word { text: t.into(), start: a, end: b, confidence: 1.0, speaker: String::new() };
    let lines = vec![CaptionLine {
        start: 30,
        duration: 60,
        text: "one two three".into(),
        words: vec![word("one", 0.1, 0.4), word("two", 0.5, 0.9), word("three", 1.2, 1.8)],
    }];
    let style: ParamMap = [("highlight".to_string(), Param::from("karaoke")), ("highlight_color".to_string(), Param::from("#ff0000"))].into();
    let (p, t) = with_captions(R, lines.clone(), style);
    for ext in ["vtt", "ass"] {
        let text = write_captions(&p, p.active_sequence, t, ext).unwrap();
        let back = read_captions(&text, ext, R).unwrap();
        assert_eq!(times(&back), times(&lines), "{text}");
        for (a, b) in back[0].words.iter().zip(&lines[0].words) {
            assert_eq!(a.text, b.text);
            let slack = if ext == "vtt" && a.text == "one" { 0.11 } else { 0.011 };
            assert!((a.start - b.start).abs() < slack, "{ext} {a:?} {b:?}\n{text}");
        }
    }
    let ass = write_captions(&p, p.active_sequence, t, "ass").unwrap();
    let s = read_caption_style(&ass, "ass", 1080);
    assert_eq!(
        (s["highlight"].value.text(), s["highlight_color"].value.text(), s["color"].value.text()),
        ("karaoke".into(), "#ff0000".into(), "#ffffff".into())
    );
}

#[test]
fn ass_styles_map_both_ways() {
    let style: ParamMap = [
        ("font", Param::from("Oswald")),
        ("size", Param::from(60.0)),
        ("weight", Param::from(700.0)),
        ("italic", Param::from(true)),
        ("color", Param::from("#ffcc00")),
        ("stroke", Param::from(4.0)),
        ("stroke_color", Param::from("#102030")),
        ("align", Param::from("left")),
        ("place", Param::from([0.5, 0.12])),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    let (p, t) = with_captions(R, sample(), style.clone());
    let text = write_captions(&p, p.active_sequence, t, "ass").unwrap();
    let back = read_caption_style(&text, "ass", 1080);
    for (k, v) in &style {
        if k == "place" {
            let (a, b) = (back[k].value.point(), v.value.point());
            assert!((a[0] - b[0]).abs() < 0.002 && (a[1] - b[1]).abs() < 0.002, "{a:?}");
        } else {
            assert_eq!(&back[k].value, &v.value, "{k}\n{text}");
        }
    }
    // The same file in a frame half as tall.
    assert_eq!(read_caption_style(&text, "ass", 540)["size"].value.num(), 30.0);
    assert!(read_caption_style("1\n00:00:01,000 --> 00:00:02,000\nHi\n", "srt", 1080).is_empty());
}

#[test]
fn messy_srt() {
    let text = "\u{feff}00:00:00,500 --> 00:00:01.500 X1:100 X2:200\r\n<i>No</i> number\r\n\r\n2\r\n0:0:2,0 --> 0:0:3,0\r\n{\\an8}<font color=\"#fff\">Top</font>\r\n\r\nand a blank line\r\n3\r\n00:00:03,000 --> 00:00:04,000\r\n\r\n4\r\n00:00:05,000 --> 00:00:04,000\r\nbackwards\r\n";
    let l = read_captions(text, "srt", Rate::new(30, 1)).unwrap();
    assert_eq!(times(&l), [(15, 30, "No number"), (60, 30, "Top\nand a blank line")]);
    let l = read_captions("1\n00:00:01,000 --> 00:00:02,000\nIt is\n5\n2\n00:00:02,000 --> 00:00:03,000\nB\n", ".SRT", Rate::new(30, 1)).unwrap();
    assert_eq!(times(&l), [(30, 30, "It is\n5"), (60, 30, "B")]);
    let l = read_captions("0:00:01.000,0:00:03.000\nYouTube style\n\n", "sbv", Rate::new(30, 1)).unwrap();
    assert_eq!(times(&l), [(30, 60, "YouTube style")]);
    let e = read_captions("not captions", "srt", R).unwrap_err().to_string();
    assert_eq!(e, "This is not a valid SRT file: it has no lines with a start, an end and text");
}

#[test]
fn web_vtt_features() {
    let text = "WEBVTT - Title\nKind: captions\n\nNOTE\nnot a cue\n\nSTYLE\n::cue { color: red }\n\nREGION\nid:x\n\nintro\n00:01.000 --> 00:02.500 line:10% align:start\n<v Ana Bell>Hi &amp; <c.loud>welcome</c>\nall\n\n00:03.000 --> 00:05.000\nHello <00:03.500>big <00:04.250>world\n";
    let l = read_captions(text, "vtt", Rate::new(24, 1)).unwrap();
    assert_eq!(times(&l), [(24, 36, "Hi & welcome\nall"), (72, 48, "Hello big world")]);
    assert_eq!((l[0].words.len(), l[0].words[0].speaker.as_str()), (4, "Ana Bell"));
    let w: Vec<_> = l[1].words.iter().map(|w| (w.text.as_str(), w.start, w.end)).collect();
    assert_eq!(w, [("Hello", 0.0, 0.5), ("big", 0.5, 1.25), ("world", 1.25, 2.0)]);
    // A cue that ends before it starts is skipped.
    let l = read_captions("WEBVTT\n\n00:09.000 --> 00:02.000\nA <00:03.000>b\n\n00:10.000 --> 00:11.000\nC\n", "vtt", Rate::new(24, 1)).unwrap();
    assert_eq!(times(&l), [(240, 24, "C")]);
}

#[test]
fn rolling_web_captions_are_not_doubled() {
    let text = "WEBVTT\n\n00:00:00.000 --> 00:00:02.000\n \nhello<00:00:00.500><c> to</c><00:00:01.000><c> you</c>\n\n00:00:02.000 --> 00:00:02.010\nhello to you\n \n\n00:00:02.010 --> 00:00:04.000\nhello to you\nand<00:00:02.500><c> goodbye</c>\n";
    let l = read_captions(text, "vtt", Rate::new(25, 1)).unwrap();
    assert_eq!(times(&l), [(0, 50, "hello to you"), (50, 50, "and goodbye")]);
}

#[test]
fn ass_from_other_tools() {
    let text = "[Script Info]\n; comment\nScriptType: v4.00+\nPlayResX: 384\nPlayResY: 288\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Sign,Impact,40,&H0000FFFF,&H0,&H0,&H0,0,0,0,0,100,100,0,0,1,2,0,8,10,10,10,1\nStyle: Main,Arial,16,&Hffffff,&Hffffff,&H0,&H0,-1,0,0,0,100,100,0,0,1,1,0,2,10,10,10,0\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nComment: 0,0:00:00.00,0:00:09.00,Main,,0,0,0,,hidden\nDialogue: 0,0:00:01.00,0:00:02.00,Main,Bob,0,0,0,,{\\i1}Yes,{\\i0} well\\Nok\nDialogue: 0,0:00:01.50,0:00:03.00,Sign,,0,0,0,,{\\pos(10,10)}SHOP\nDialogue: 0,0:00:04.00,0:00:05.00,Main,,0,0,0,,{\\p1}m 0 0 l 1 1{\\p0}\nDialogue: 0,0:00:06.00,0:00:07.00,Main,,0,0,0,,{\\k50}la{\\k50}la {\\kf40}land\n";
    let rate = Rate::new(50, 1);
    let l = read_captions(text, "ass", rate).unwrap();
    assert_eq!(times(&l), [(50, 25, "Yes, well\nok"), (75, 25, "Yes, well\nok\nSHOP"), (100, 50, "SHOP"), (300, 50, "lala land")]);
    assert_eq!(l[0].words[0].speaker, "Bob");
    let w: Vec<_> = l[3].words.iter().map(|w| (w.text.as_str(), w.start, w.end)).collect();
    assert_eq!(w, [("lala", 0.0, 1.0), ("land", 1.0, 1.0)]);
    let s = read_caption_style(text, "ssa", 1080);
    assert_eq!((s["font"].value.text(), s["size"].value.num(), s["weight"].value.num()), ("Arial".into(), 50.0, 700.0));
}

#[test]
fn track_problems_are_explained() {
    let p = rich(R);
    let v = seq(&p).tracks[0].id;
    let e = |id, ext| write_captions(&p, p.active_sequence, id, ext).unwrap_err().to_string();
    assert_eq!(e(v, "srt"), "'V1' is not a caption track.");
    assert_eq!(e(9999, "srt"), "That caption track is not in this project.");
    assert!(e(v, "xls").contains("srt, vtt, ass or txt"));
    let subs = seq(&p).tracks_of(TrackKind::Caption).next().unwrap().id;
    assert!(write_captions(&p, p.active_sequence, subs, "srt").unwrap().starts_with("1\n00:00:00,000 --> 00:00:01,502\nHello there\n\n2\n"));
}
