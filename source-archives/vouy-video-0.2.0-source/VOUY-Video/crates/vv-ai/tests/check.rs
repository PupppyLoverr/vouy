//! What the timeline alone tells about a finished film.

mod common;

use common::*;
use std::sync::Arc;
use vv_ai::planners::*;
use vv_core::edit::NewClip;
use vv_core::*;

fn found(p: &Project) -> Vec<Issue> {
    check_film(p, 0, &Fake::default()).unwrap()
}

#[test]
fn a_camera_that_stopped_is_told() {
    let mut b = Build::new(shapes()[0].clone());
    let (wide, close) = (b.media(item("wide.mp4", MediaKind::Video, 10.0)), b.media(item("close.mp4", MediaKind::Video, 4.0)));
    let v = b.track(TrackKind::Video, 0);
    let mut p = b.project();
    let rate = p.active().settings.rate;
    let id = p.new_id();
    let angle = |media, name: &str| Angle { name: name.into(), media, offset: 0.0, sure: None };
    p.multicams.push(Arc::new(Multicam { id, name: "Cameras".into(), angles: vec![angle(wide, "Wide"), angle(close, "Close")], audio_angle: None }));
    b.e = Editor::new(p);
    for start in [0, rate.frames(3.0)] {
        let mut c = NewClip::new(Content::Multicam { multicam: id, angle: 0 }, start);
        (c.src_in, c.duration) = (rate.seconds(start), Some(rate.frames(3.0)));
        b.run(Command::AddClip { track: v, clip: Box::new(c), placement: Placement::Overwrite });
    }
    let mut p = b.project();
    assert!(found(&p).iter().all(|i| i.kind != "camera_out"));
    // The second part changes to the camera that ran for four seconds.
    let t = Arc::make_mut(Arc::make_mut(&mut p.sequences[0]).tracks.iter_mut().find(|t| t.id == v).unwrap());
    Arc::make_mut(&mut t.clips[1]).content = Content::Multicam { multicam: id, angle: 1 };
    let got: Vec<_> = found(&p).into_iter().filter(|i| i.kind == "camera_out").collect();
    assert!(got.len() == 1 && got[0].serious && (rate.seconds(got[0].frame) - 4.0).abs() < 0.1, "{got:?}");
    assert!(got[0].message.starts_with("Camera 2 is not running at 0:04"), "{}", got[0].message);
}

#[test]
fn a_missing_shot_is_serious_and_a_beat_of_black_is_not() {
    let gap = |seconds: f64, mark: bool| {
        let mut b = Build::new(shapes()[0].clone());
        let m = b.media(photo("harbour.jpg", &["harbour"], 3840, 2160));
        let v = b.track(TrackKind::Video, 0);
        let n = b.e.project().active().settings.rate.frames(seconds);
        b.clip(v, m, 0, 0.0, 60);
        b.clip(v, m, 60 + n, 0.0, 60);
        let mut p = b.project();
        if mark {
            let id = p.new_id();
            Arc::make_mut(&mut p.sequences[0]).markers.push(Marker { id, frame: 61, duration: 0, name: "Black".into(), note: String::new(), color: 0 });
        }
        found(&p).into_iter().find(|i| i.kind == "gap").unwrap()
    };
    assert!(gap(0.4, false).serious && !gap(1.0, false).serious && gap(2.0, false).serious && !gap(2.0, true).serious);
    assert!(gap(2.0, false).message.contains("A shot is missing.") && !gap(2.0, true).message.contains("missing"));
}

#[test]
fn a_white_flash_on_a_cut_is_meant() {
    let told = |kind: &str| {
        let mut b = Build::new(shapes()[0].clone());
        let m = b.media(photo("harbour.jpg", &["harbour"], 3840, 2160));
        let v = b.track(TrackKind::Video, 0);
        b.clip(v, m, 0, 0.0, 60);
        b.clip(v, m, 60, 0.0, 60);
        let seq = b.e.project().active_sequence;
        let top = b.run(Command::AddTrack { sequence: seq, kind: TrackKind::Video, name: None, index: None, role: None });
        b.run(Command::AddClip { track: top, clip: Box::new(NewClip { duration: Some(3), ..NewClip::new(Content::Generator { kind: kind.into() }, 60) }), placement: Placement::Overwrite });
        found(&b.project()).iter().filter(|i| i.kind == "flash_frame").map(|i| i.frame).collect::<Vec<_>>()
    };
    assert_eq!(told("solid"), [0; 0]);
    assert_eq!(told("title"), [60], "three frames of a title are a slip");
}

#[test]
fn a_lost_file_is_found_again_in_footage_and_a_mute_film_is_told_once() {
    let mut b = Build::new(shapes()[0].clone());
    let mut gone = item("gone.mp4", MediaKind::Video, 10.0);
    gone.path = "/no/such/place/gone.mp4".into();
    gone.info.has_audio = false;
    let gone = b.media(gone);
    let v = b.track(TrackKind::Video, 0);
    b.clip(v, gone, 0, 0.0, 90);
    let got = found(&b.project());
    assert!(got.iter().any(|i| i.kind == "missing_media" && i.message.ends_with("Find it again in Footage.")), "{got:?}");
    let mute: Vec<_> = got.iter().filter(|i| i.kind == "silence").collect();
    assert!(mute.len() == 1 && !mute[0].serious && mute[0].message == "The film has no sound.", "{mute:?}");
}

#[test]
fn a_clean_up_that_finds_nothing_says_one_thing() {
    let mut b = Build::new(shapes()[0].clone());
    let m = b.media(footage("a.mp4", 4, 2));
    let v = b.track(TrackKind::Video, 0);
    b.clip(v, m, 0, 0.0, 90);
    let p = b.project();
    for (silences, fillers, retakes) in [(true, true, true), (true, false, false), (false, true, true)] {
        let plan = clean_speech(&p, 0, &CleanSpeech { silences, fillers, retakes, ..Default::default() }, &Fake::default()).unwrap();
        assert!(plan.steps.is_empty() && plan.warnings.is_empty(), "{:?}", plan.warnings);
        assert!(plan.summary.ends_with('.') && !plan.summary.contains(". "), "{}", plan.summary);
    }
}

#[test]
fn only_frames_of_another_shot_that_are_shown_are_told() {
    let flashes = |past: f64, reverse: bool| {
        let mut b = Build::new(settings(1920, 1080, Rate::new(30, 1)));
        let m = footage("a.mp4", 6, 2);
        let cut = m.analysis.as_ref().unwrap().shots[2].start;
        let m = b.media(m);
        let v = b.track(TrackKind::Video, 0);
        // The clip shows its source up to `past` seconds after the cut.
        let id = b.clip(v, m, 0, cut + past - 1.0, 30);
        let mut p = b.project();
        if reverse {
            let q = Arc::make_mut(&mut p.sequences[0]);
            let t = Arc::make_mut(q.tracks.iter_mut().find(|t| t.id == v).unwrap());
            Arc::make_mut(t.clips.iter_mut().find(|c| c.id == id).unwrap()).speed.reverse = true;
        }
        found(&p).into_iter().filter(|i| i.kind == "flash_frame").map(|i| i.frame).collect::<Vec<_>>()
    };
    assert_eq!(flashes(0.029, false), [0; 0], "its last frame lies before the cut");
    assert_eq!(flashes(0.037, false), [29]);
    assert_eq!(flashes(0.07, false), [28]);
    assert_eq!(flashes(0.07, true).first(), Some(&0), "played backwards, they come first");
}
