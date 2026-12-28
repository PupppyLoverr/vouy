//! Every planner on made-up projects: many frame shapes and rates, tiny, empty and very large.

mod common;
#[path = "common/requests.rs"]
mod requests;

use common::*;
use std::collections::HashSet;
use std::time::Instant;
use vv_ai::assistant::{self, Reply};
use vv_ai::planners::*;
use vv_ai::{AiError, Focus, Plan};
use vv_core::edit::NewClip;
use vv_core::*;

fn said(p: &Project) -> Vec<String> {
    query::spoken_words(p, p.active()).into_iter().map(|w| w.text).collect()
}

fn dump(plan: &Plan) {
    if std::env::var("SHOW").is_ok() {
        println!("\n## {}\n{}\nwarnings: {:#?}", plan.title, plan.summary, plan.warnings);
        for s in &plan.steps {
            println!("{} {:>4.0}% {:?} {} | {}", if s.required { "*" } else { " " }, s.confidence * 100.0, s.at, s.title, s.reason);
        }
    }
}

#[test]
fn clean_speech_cuts_pauses_and_fillers_but_no_words() {
    for s in shapes() {
        let b = talk(s);
        let p = b.project();
        let before = said(&p);
        let plan = clean_speech(&p, 0, &CleanSpeech { retakes: true, ..Default::default() }, &Fake::default()).unwrap();
        dump(&plan);
        let done = verify(&p, &plan);
        let after = said(&done);
        assert!(done.active().duration() < p.active().duration() - p.active().settings.rate.frames(3.0));
        assert!(plan.steps.iter().filter(|s| s.title.to_lowercase().contains("pause")).count() >= 2, "{}", plan.steps.iter().map(|s| s.title.as_str()).collect::<Vec<_>>().join(", "));
        assert!(!after.iter().any(|w| w == "Um" || w == "uh"), "{after:?}");
        assert_eq!(after.iter().filter(|w| w.to_lowercase() == "we").count(), before.iter().filter(|w| w.to_lowercase() == "we").count() - 1);
        // Only the later take of the repeated line stays.
        assert_eq!(after.iter().filter(|w| *w == "clean.").count(), 1);
        assert!(after.contains(&"very".to_string()));
        // The song is still one clip and ends with the picture.
        let song = done.active().tracks_of(TrackKind::Audio).nth(1).unwrap().clone();
        assert_eq!(song.clips.len(), 1);
        assert!(song.clips[0].end() <= done.active().tracks[0].clips.last().unwrap().end());
        assert!(song.sync);
        let hidden = hide_jump_cuts(&done, 0).unwrap();
        verify(&done, &hidden);
        assert!(!hidden.steps.is_empty());
    }
}

#[test]
fn deleting_and_moving_words() {
    for s in shapes() {
        let b = talk(s);
        let p = b.project();
        let words = said(&p);
        let at = words.iter().position(|w| w == "huge").unwrap();
        let plan = delete_words(&p, 0, &[at, at + 1, 0]).unwrap();
        let done = verify(&p, &plan);
        let mut want = words.clone();
        want.drain(at..at + 2);
        want.remove(0);
        assert_eq!(said(&done), want);
        assert_eq!(plan.steps.iter().filter(|s| s.title.starts_with("Delete")).count(), 2);

        let from = words.iter().position(|w| w == "Have").unwrap();
        let to = words.iter().position(|w| w == "The").unwrap();
        let end = words.iter().position(|w| w == "boat?").unwrap() + 1;
        for (range, to) in [(from..end, to), (to..from, end), (from..end, words.len()), (from..end, 0)] {
            let plan = move_words(&p, 0, range.clone(), to).unwrap();
            let done = verify(&p, &plan);
            let mut want: Vec<String> = words.clone();
            let part: Vec<String> = want.drain(range.clone()).collect();
            let to = if to > range.start { to - range.len() } else { to };
            want.splice(to..to, part);
            assert_eq!(said(&done), want, "{range:?} to {to}");
            assert!((done.active().tracks[0].clips.last().unwrap().end() - p.active().tracks[0].clips.last().unwrap().end()).abs() <= 2);
        }
        assert!(delete_words(&p, 0, &[9999]).is_err());
        assert!(move_words(&p, 0, 3..3, 9).is_err());
    }
}

#[test]
fn cuts_move_to_beats() {
    for s in shapes() {
        let mut b = Build::new(s);
        let rate = b.rate();
        let m = b.media(footage("a.mp4", 20, 1));
        let v = b.track(TrackKind::Video, 0);
        let mut at = 0;
        for i in 0..14 {
            let n = rate.frames(1.7 + 0.13 * (i % 4) as f64);
            b.clip(v, m, at, 2.0 + i as f64 * 3.5, n);
            at += n;
        }
        let song = b.media(song("track.wav", 120.0, 60.0));
        let a = b.track(TrackKind::Audio, 1);
        b.clip(a, song, 0, 0.0, at);
        let p = b.project();
        let plan = cut_to_beat(&p, 0, &Fake::default()).unwrap();
        dump(&plan);
        let done = verify(&p, &plan);
        let grid: HashSet<i64> = beats(120.0, 60.0).iter().map(|b| rate.frames_floor(*b)).collect();
        let on = |p: &Project| p.active().tracks[0].clips.iter().skip(1).filter(|c| (-1..=1).any(|d| grid.contains(&(c.start + d)))).count();
        assert!(on(&done) >= 11 && on(&done) > on(&p), "{} of 13, {} before", on(&done), on(&p));
        assert_eq!(done.active().tracks[0].clips.len(), 14);
        assert_eq!(done.active().tracks[0].clips.last().unwrap().end(), at);
    }
}

#[test]
fn music_goes_down_under_speech() {
    for s in shapes() {
        let b = talk(s);
        let p = b.project();
        let plan = duck_music(&p, 0, 14.0, &Fake::default()).unwrap();
        let done = verify(&p, &plan);
        let sq = done.active();
        let fps = sq.settings.rate.fps();
        let song = sq.tracks_of(TrackKind::Audio).nth(1).unwrap().clips[0].clone();
        let v = song.audio.params["volume"].clone();
        let words = query::spoken_words(&done, sq);
        assert!(words.iter().all(|w| v.at(w.start as f64 + 1.0, fps).num() <= -13.9));
        assert!(v.at(0.0, fps).num() > -14.0);
        assert!(v.keys.windows(2).all(|k| k[0].t < k[1].t));
    }
}

#[test]
fn best_moments_become_sequences() {
    for s in shapes() {
        let b = talk(s);
        let p = b.project();
        let plan = highlights(&p, p.media[0].id, 3, [4.0, 12.0], &Fake::default()).unwrap();
        dump(&plan);
        let done = verify(&p, &plan);
        assert_eq!(done.sequences.len(), 4);
        for q in &done.sequences[1..] {
            let len = q.settings.rate.seconds(q.duration());
            assert!((3.9..=12.6).contains(&len), "{len}");
            assert!(q.markers[0].name.starts_with("Clip score"));
        }
        let from = highlights(&p, p.active_sequence, 2, [3.0, 9.0], &Fake::default()).unwrap();
        verify(&p, &from);
        let silent = highlights(&p, p.media[2].id, 2, [3.0, 9.0], &Fake::default()).unwrap();
        assert!(!silent.warnings.is_empty());
        verify(&p, &silent);
    }
}

#[test]
fn cutaways_fit_the_words() {
    for s in shapes() {
        let b = talk(s);
        let p = b.project();
        let plan = b_roll(&p, 0, &Fake::default()).unwrap();
        dump(&plan);
        let done = verify(&p, &plan);
        let sq = done.active();
        let rate = sq.settings.rate;
        let above: Vec<_> = sq.tracks_of(TrackKind::Video).skip(1).flat_map(|t| t.clips.clone()).collect();
        assert!(above.len() >= 2, "{}", above.len());
        assert!(above[0].start >= rate.frames(2.0));
        assert!(above.windows(2).all(|w| w[1].start - w[0].end() >= rate.frames(1.9)));
        assert!(above.iter().all(|c| (1.1..=5.1).contains(&rate.seconds(c.duration))));
        assert!(plan.steps.iter().filter(|s| !s.required).all(|s| s.reason.contains('\'')));
    }
}

#[test]
fn sounds_land_on_the_cut() {
    for s in shapes() {
        let mut b = Build::new(s);
        let rate = b.rate();
        let m = b.media(footage("sea.mp4", 10, 0));
        let v = b.track(TrackKind::Video, 0);
        let ids: Vec<Id> = (0..4).map(|i| b.clip(v, m, i * rate.frames(3.0), 1.0 + i as f64 * 5.0, rate.frames(3.0))).collect();
        b.run(Command::AddTransition { track: v, kind: "whip".into(), left: Some(ids[1]), right: Some(ids[2]), duration: 12, align: Align::Center, ease: None, params: Default::default() });
        let v2 = b.track(TrackKind::Video, 1);
        let mut title = NewClip::new(Content::Generator { kind: "title".into() }, rate.frames(9.0));
        title.duration = Some(rate.frames(2.0));
        title.params.insert("size".into(), (b.e.project().active().settings.width as f64 * 0.2).into());
        b.run(Command::AddClip { track: v2, clip: Box::new(title), placement: Placement::Overwrite });
        let p = b.project();
        let plan = sound_design(&p, 0, &Fake::default()).unwrap();
        dump(&plan);
        let done = verify(&p, &plan);
        let q = done.active();
        let find = |t: &str| q.tracks.iter().find(|x| x.name == t).unwrap_or_else(|| panic!("no {t}")).clips[0].clone();
        let hit = find("Whooshes").start + rate.frames(0.2);
        assert!((hit - rate.frames(6.0)).abs() <= 1, "{hit}");
        assert!((find("Hits").start - rate.frames(9.1)).abs() <= 2);
        assert_eq!(find("Ambience").start, 0);
        assert!(["Whooshes", "Hits", "Ambience"].iter().all(|n| q.tracks.iter().find(|x| x.name == *n).unwrap().role == Some(TrackRole::Sound)));
        // Running it again finds nothing new to add on the same moments.
        let again = sound_design(&done, 0, &Fake::default()).unwrap();
        assert!(!again.steps.iter().any(|s| s.title.contains("whoosh")));
        let none = sound_design(&p, 0, &Fake { library: false, ..Default::default() }).unwrap();
        assert!(none.steps.is_empty() && !none.warnings.is_empty());
    }
}

#[test]
fn colours_are_matched() {
    let mut b = Build::new(shapes()[0].clone());
    let m = b.media(footage("a.mp4", 8, 4));
    let v = b.track(TrackKind::Video, 0);
    let ids: Vec<Id> = (0..5).map(|i| b.clip(v, m, i * 60, i as f64 * 4.0 + 0.5, 60)).collect();
    let plain = b.media(item("raw.mp4", MediaKind::Video, 10.0));
    let raw = b.clip(v, plain, 300, 0.0, 60);
    let p = b.project();
    let mut all = ids.clone();
    all.push(raw);
    let plan = match_color(&p, ids[0], &all).unwrap();
    dump(&plan);
    let done = verify(&p, &plan);
    assert!(plan.steps.len() >= 3);
    assert!(done.find_clip(ids[0]).unwrap().2.effects.is_empty());
    assert!(plan.warnings.iter().any(|w| w.contains("raw.mp4")));
    assert!(match_color(&p, 99999, &all).is_err());
}

fn two_cameras(named: bool, own_microphones: bool) -> (Project, Id) {
    let mut b = Build::new(shapes()[2].clone());
    let (one, two) = ("I think the sea is the best place in the world and I want to live there. ", "I do not agree at all because the city has everything that you will ever need. ");
    let mut first = say(one, 0.5, if named { "Anna" } else { "" });
    let mut at = first.last().unwrap().end + 0.8;
    let mut second = vec![];
    for i in 0..5 {
        let w = say(if i % 2 == 0 { two } else { one }, at, if !named { "" } else if i % 2 == 0 { "Ben" } else { "Anna" });
        at = w.last().unwrap().end + 0.8;
        if i % 2 == 0 { second.extend(w) } else { first.extend(w) }
    }
    let mut cam = |name: &str, words: Vec<Word>| {
        let mut m = item(name, MediaKind::Video, at + 2.0);
        m.transcript = Some(std::sync::Arc::new(Transcript { language: "en".into(), words, engine: "test".into() }));
        b.media(m)
    };
    let (a, c) = if own_microphones {
        (cam("a.mp4", first), cam("b.mp4", second))
    } else {
        let mut both = [first, second].concat();
        both.sort_by(|a, b| a.start.total_cmp(&b.start));
        (cam("a.mp4", both.clone()), cam("b.mp4", both))
    };
    let mc = b.run(Command::AddMulticam {
        name: "Talk".into(),
        angles: vec![Angle { name: "Camera A".into(), media: a, offset: 0.0, sure: None }, Angle { name: if named { "Ben".into() } else { "Camera B".into() }, media: c, offset: 0.0, sure: None }],
        audio_angle: None,
    });
    let v = b.track(TrackKind::Video, 0);
    let n = b.rate().frames(at);
    let clip = b.run(Command::AddClip { track: v, clip: Box::new(NewClip { duration: Some(n), ..NewClip::new(Content::Multicam { multicam: mc, angle: 0 }, 0) }), placement: Placement::Overwrite });
    (b.project(), clip)
}

#[test]
fn cameras_follow_the_speaker() {
    for (named, own) in [(false, true), (true, false)] {
        let (p, clip) = two_cameras(named, own);
        let plan = switch_speakers(&p, clip, &Fake::default()).unwrap();
        dump(&plan);
        let done = verify(&p, &plan);
        let angles: Vec<usize> = done.active().tracks[0].clips.iter().map(|c| if let Content::Multicam { angle, .. } = c.content { angle } else { 9 }).collect();
        assert_eq!(angles, [0, 1, 0, 1, 0, 1], "named {named}, own {own}");
    }
    let (p, clip) = two_cameras(false, false);
    let plan = switch_speakers(&p, clip, &Fake::default()).unwrap();
    assert!(plan.steps.is_empty() && !plan.warnings.is_empty());
}

#[test]
fn check_film_finds_every_kind_of_problem() {
    let mut b = Build::new(shapes()[0].clone());
    let mut m = footage("a.mp4", 10, 2);
    let mut a = (**m.analysis.as_ref().unwrap()).clone();
    a.shots[6].brightness = 0.001;
    a.shots[6].color = [0.0; 3];
    let (jump, edge, dark) = (a.shots[2].start + 0.3, a.shots[4].end, a.shots[6].start + 0.2);
    m.analysis = Some(std::sync::Arc::new(a));
    let m = b.media(m);
    let mut gone = item("gone.mp4", MediaKind::Video, 10.0);
    gone.path = "/no/such/place/gone.mp4".into();
    let gone = b.media(gone);
    let mut small = item("small.mp4", MediaKind::Video, 10.0);
    (small.info.width, small.info.height) = (640, 480);
    let small = b.media(small);
    let v = b.track(TrackKind::Video, 0);
    b.clip(v, m, 0, jump, 30);
    b.clip(v, m, 30, jump + 1.5, 30);
    b.clip(v, m, 60, 1.0, 2);
    b.clip(v, m, 90, edge - 2.0 / 30.0, 40);
    b.clip(v, m, 130, dark, 40);
    b.clip(v, gone, 170, 0.0, 40);
    b.clip(v, small, 210, 0.0, 60);
    let v2 = b.track(TrackKind::Video, 1);
    let mut t = NewClip::new(Content::Generator { kind: "title".into() }, 5);
    t.duration = Some(12);
    t.params.insert("text".into(), "Much too long to read in such a short time".into());
    b.run(Command::AddClip { track: v2, clip: Box::new(t), placement: Placement::Overwrite });
    let seq = b.e.project().active_sequence;
    let line = |start, duration, text: &str| edit::CaptionLine { start, duration, text: text.into(), words: vec![] };
    b.run(Command::SetCaptions { sequence: seq, track: None, name: None, lines: vec![line(0, 40, "This caption has far too many letters for the little time that it is on screen, and it goes on for much longer than two lines"), line(100, 8, "Hi")], style: Default::default() });
    let sound = b.media(interview("voice.mp4", SPEECH, ""));
    let at = b.track(TrackKind::Audio, 0);
    b.clip(at, sound, 0, 0.0, 60);
    let last = b.clip(at, sound, 150, 5.0, 60);
    b.run(Command::SetParam { clip: last, path: "audio.volume".into(), value: Value::Num(20.0) });
    let v3 = b.run(Command::AddTrack { sequence: seq, kind: TrackKind::Video, name: None, index: None, role: None });
    let pic = b.clip(v3, sound, 220, 0.0, 30);
    let a2 = b.track(TrackKind::Audio, 1);
    let snd = b.clip(a2, sound, 222, 0.0, 28);
    b.run(Command::Link { ids: vec![pic, snd] });
    let found = check_film(&b.project(), 0, &Fake::default()).unwrap();
    if std::env::var("SHOW").is_ok() {
        found.iter().for_each(|i| println!("{} {} {} {}", i.frame, i.kind, i.serious, i.message));
    }
    let kinds: HashSet<&str> = found.iter().map(|i| i.kind.as_str()).collect();
    for k in ["flash_frame", "gap", "black", "clipping", "missing_media", "caption_speed", "caption_short", "caption_long", "title_short", "jump_cut", "sync", "silence", "resolution", "bars"] {
        assert!(kinds.contains(k), "{k} is not in {kinds:?}");
    }
    assert!(found.windows(2).all(|w| w[0].frame <= w[1].frame));
    let empty = Build::new(shapes()[0].clone()).project();
    assert!(check_film(&empty, 0, &Fake::default()).unwrap().is_empty());
}

#[test]
fn a_flash_over_a_shot_is_meant() {
    let mut b = Build::new(shapes()[0].clone());
    let m = b.media(photo("harbour.jpg", &["harbour"], 3840, 2160));
    let v = b.track(TrackKind::Video, 0);
    b.clip(v, m, 0, 0.0, 60);
    b.clip(v, m, 60, 0.0, 60);
    let seq = b.e.project().active_sequence;
    let top = b.run(Command::AddTrack { sequence: seq, kind: TrackKind::Video, name: None, index: None, role: None });
    let white = |start| Command::AddClip { track: top, clip: Box::new(NewClip { duration: Some(2), ..NewClip::new(Content::Generator { kind: "solid".into() }, start) }), placement: Placement::Overwrite };
    let flashes = |b: &Build| check_film(&b.project(), 0, &Fake::default()).unwrap().iter().filter(|i| i.kind == "flash_frame").map(|i| i.frame).collect::<Vec<_>>();
    b.run(white(30));
    assert!(flashes(&b).is_empty());
    b.run(white(119));
    assert_eq!(flashes(&b), [119], "nothing goes on under this one");
}

const SCRIPT: &str = "INT. KITCHEN - MORNING\nSteam rises from a cup of coffee. Anna walks to the window.\n\nANNA\nThe sea is calm today.\n\nEXT. BEACH - SUNSET\nWaves roll over the sand. A dog runs along the shore. The camera pans across the mountains.";

#[test]
fn storyboards_from_scripts_and_ideas() {
    let p = talk(shapes()[0].clone()).project();
    let board = storyboard(&p, SCRIPT, 30.0);
    if std::env::var("SHOW").is_ok() {
        board.iter().for_each(|b| println!("{b:#?}"));
    }
    assert_eq!(board.iter().map(|b| b.scene).max(), Some(2));
    assert!((board.iter().map(|b| b.seconds).sum::<f64>() - 30.0).abs() < 0.01);
    assert!(board.iter().all(|b| b.seconds > 0.5 && !b.prompt.is_empty()));
    assert!(board.iter().any(|b| b.movement == "pan") && board.iter().any(|b| b.suggestion.is_some()));
    assert!(board.iter().any(|b| b.prompt.contains("sunset")));
    let idea = storyboard(&p, "A coffee shop wakes up in the morning", 20.0);
    assert!((4..=9).contains(&idea.len()) && idea.windows(2).all(|w| w[0].size != w[1].size), "{idea:?}");
    assert!(storyboard(&p, "", 20.0).is_empty() && storyboard(&p, "\n\n  \n", 20.0).is_empty());
    for s in shapes() {
        let p = talk(s).project();
        for board in [&board, &idea] {
            let plan = storyboard_plan(&p, &Focus::default(), board).unwrap();
            dump(&plan);
            let done = verify(&p, &plan);
            let secs = done.active().settings.rate.seconds(done.active().duration());
            let want: f64 = board.iter().map(|b| b.seconds).sum();
            assert!((secs - want).abs() < 0.1, "{secs} {want}");
        }
    }
    let long = "She walks along the beach and looks at the sea. ".repeat(3000);
    let t = Instant::now();
    let b = storyboard(&p, &long, 0.0);
    assert_eq!(b.len(), 3000);
    assert!(t.elapsed().as_secs_f64() < 4.0, "{:?}", t.elapsed());
}

fn film_checks(before: &Project, plan: &Plan, seconds: f64, few: bool) -> Project {
    dump(plan);
    let done = verify(before, plan);
    let q = done.active();
    let rate = q.settings.rate;
    assert!((rate.seconds(q.duration()) - seconds).abs() < 0.5, "{} instead of {seconds}", rate.seconds(q.duration()));
    let film = q.tracks.iter().find(|t| t.name == "Film").unwrap();
    // One unbroken picture track without flashes.
    assert_eq!(film.clips[0].start, 0);
    assert!(film.clips.windows(2).all(|w| w[0].end() == w[1].start));
    assert_eq!(film.clips.last().unwrap().end(), q.duration());
    assert!(film.clips.iter().all(|c| c.duration >= 4 || few), "{:?}", film.clips.iter().map(|c| c.duration).min());
    assert!(film.transitions.len() * 3 <= film.clips.len().max(6), "{} transitions for {} shots", film.transitions.len(), film.clips.len());
    if !few {
        for w in film.clips.windows(2) {
            let same = w[0].content == w[1].content && (w[1].src_in - w[0].src_in - w[0].source_span(rate)).abs() < 0.8;
            assert!(!same, "the same shot twice at {}", w[1].start);
        }
        // Every shot stays inside one shot of the source, transitions included.
        for c in film.clips.iter() {
            let Content::Media { media } = c.content else { continue };
            let Some(a) = done.media(media).and_then(|m| m.analysis.clone()) else { continue };
            let (x, y) = (c.src_in, c.src_in + c.source_span(rate));
            assert!(a.shots.iter().any(|s| s.start <= x + 0.02 && s.end >= y - 0.02), "{x} to {y}");
        }
    }
    let issues = check_film(&done, 0, &Fake::default()).unwrap();
    let bad: Vec<_> = issues.iter().filter(|i| i.serious && !(few && matches!(i.kind.as_str(), "flash_frame" | "silence"))).collect();
    assert!(bad.is_empty(), "{bad:?}");
    done
}

pub fn rich(s: SequenceSettings) -> Project {
    let mut b = Build::new(s);
    for i in 0..8 {
        b.media(footage(&format!("day {i}.mp4"), 14, i));
    }
    b.media(interview("interview.mp4", SPEECH, "Anna Berg"));
    b.media(interview("captain.mp4", "The boat is older than me. My father built it with his own hands in 1961. Nobody knows the sea like he did. When the storm came we thought it was over.", "Jon"));
    b.media(photo("old boat.jpg", &["boat", "sea"], 3000, 4500));
    b.media(photo("harbour.jpg", &["harbour", "wide"], 6000, 2500));
    b.media(song("my song.mp3", 110.0, 150.0));
    b.project()
}

#[test]
fn a_two_minute_documentary() {
    let p = rich(shapes()[0].clone());
    let brief = Brief { style: "documentary".into(), seconds: 120.0, title: "The Coast".into(), ..Default::default() };
    let t = Instant::now();
    let plan = rough_cut(&p, &brief, &Fake::default()).unwrap();
    println!("two minutes planned in {:?}", t.elapsed());
    let done = film_checks(&p, &plan, 120.0, false);
    let q = done.active();
    let rate = q.settings.rate;
    let track = |n: &str| q.tracks.iter().find(|t| t.name == n).unwrap_or_else(|| panic!("no track {n}"));
    assert!((18..70).contains(&track("Film").clips.len()), "{}", track("Film").clips.len());
    assert!(!track("Voice").clips.is_empty() && !track("Music").clips.is_empty() && !track("Titles 2").clips.is_empty());
    assert!(!track("Look").clips[0].effects.is_empty());
    assert!(track("Music").channel.params["volume"].keys.len() >= 4);
    assert!(q.master.effects.iter().any(|e| e.kind == "loudness") && q.master.effects.iter().any(|e| e.kind == "limiter"));
    assert_eq!(q.markers.len(), 5);
    assert!(q.tracks.iter().any(|t| t.name == "Risers"));
    use TrackRole::*;
    let groups: Vec<Option<TrackRole>> = ["Film", "Look", "Titles 2", "Voice", "Music", "Natural sound", "Risers"].iter().map(|n| track(n).role).collect();
    assert_eq!(groups, [Picture, Look, Title, Voice, Music, Sound, Sound].map(Some), "every track of a planned film knows its group");
    // Cuts that are not tied to a speaker are on beats.
    let grid: HashSet<i64> = beats(100.0, 120.0).iter().map(|b| rate.frames_floor(*b)).collect();
    let clips = &track("Film").clips;
    let free: Vec<i64> = clips.windows(2).filter(|w| !w[0].note.starts_with("Shows who") && !w[1].note.starts_with("Shows who")).map(|w| w[1].start).collect();
    let on = free.iter().filter(|f| grid.contains(f)).count();
    assert!(on * 10 >= free.len() * 8, "{on} of {} on a beat", free.len());
    // The speaker is in sync with the sound.
    for v in &track("Voice").clips {
        for c in clips.iter().filter(|c| c.content == v.content && c.start < v.end() && c.end() > v.start && c.note.starts_with("Shows who")) {
            let off = (c.src_in - rate.seconds(c.start)) - (v.src_in - rate.seconds(v.start));
            assert!(off.abs() < 0.02, "{off}");
        }
    }
}

#[test]
fn rough_cuts_in_every_style_and_shape() {
    let styles = ["documentary", "trailer", "vlog", "music_video", "social", "montage", "interview", "product"];
    for (i, s) in shapes().into_iter().enumerate() {
        let p = rich(s);
        for (k, style) in styles.iter().enumerate() {
            let seconds = [15.0, 30.0, 47.3, 62.0][(i + k) % 4];
            let brief = Brief { style: style.to_string(), seconds, title: "Low Tide".into(), captions: k % 2 == 0, music: (k % 3 == 0).then(|| p.media.last().unwrap().id), seed: (i * 10 + k) as u64, ..Default::default() };
            let plan = rough_cut(&p, &brief, &Fake::default()).unwrap_or_else(|e| panic!("{style}: {e}"));
            let done = film_checks(&p, &plan, seconds, false);
            assert!(done.active().tracks.iter().any(|t| t.kind == TrackKind::Caption) || k % 2 == 1 || !done.active().tracks.iter().any(|t| t.name == "Voice" && !t.clips.is_empty()));
        }
    }
}

const NARRATION: &str = "# Arrival\nWe came to the coast in the early morning. The sea was calm and grey.\n\n# The storm\nThen the wind turned. The waves grew higher than the boat.\n\nBy night the city lights were gone.";

#[test]
fn a_script_is_spoken_or_shown() {
    for s in shapes() {
        let p = rich(s);
        let brief = Brief { style: "documentary".into(), seconds: 60.0, title: "Storm".into(), script: NARRATION.into(), captions: true, ..Default::default() };
        let plan = rough_cut(&p, &brief, &Fake::default()).unwrap();
        let done = film_checks(&p, &plan, 60.0, false);
        let voice = done.active().tracks.iter().find(|t| t.name == "Voice").unwrap();
        assert_eq!(voice.clips.len(), 3);
        assert!(plan.steps.iter().any(|s| s.title.contains("The storm")));
        let words: usize = done.active().tracks_of(TrackKind::Caption).flat_map(|t| &t.clips).map(|c| c.params["text"].value.text().split(' ').count()).sum();
        assert_eq!(words, NARRATION.lines().filter(|l| !l.starts_with('#')).map(|l| l.split_whitespace().count()).sum::<usize>());

        let silent = Fake { voice: false, ..Default::default() };
        let plan = rough_cut(&p, &Brief { captions: false, ..brief }, &silent).unwrap();
        let done = film_checks(&p, &plan, 60.0, false);
        assert!(plan.warnings.iter().any(|w| w.contains("English voice")));
        assert!(done.active().tracks_of(TrackKind::Caption).any(|t| t.clips.len() >= 4));
    }
}

#[test]
fn little_footage_still_makes_a_film() {
    let one = |m: MediaItem| {
        let mut b = Build::new(shapes()[0].clone());
        b.media(m);
        b.project()
    };
    let cases = [
        ("one photo", one(photo("a.jpg", &[], 4000, 3000)), 10.0),
        ("one short clip", one(item("a.mp4", MediaKind::Video, 1.2)), 20.0),
        ("one long clip", one(item("a.mp4", MediaKind::Video, 600.0)), 30.0),
        ("three shots", one(footage("a.mp4", 3, 1)), 25.0),
        ("one word", one(interview("a.mp4", "Hello.", "")), 12.0),
        ("a talk", one(interview("a.mp4", SPEECH, "")), 30.0),
        ("a very short film", one(footage("a.mp4", 9, 1)), 1.0),
        ("an odd length", one(footage("a.mp4", 9, 1)), 7.77),
    ];
    for (name, p, seconds) in cases {
        for style in ["documentary", "trailer", "social"] {
            for tools in [Fake::default(), Fake { voice: false, library: false, bpm: 90.0, ..Default::default() }] {
                println!("{name}, {style}");
                let plan = rough_cut(&p, &Brief { style: style.into(), seconds, title: "X".into(), ..Default::default() }, &tools).unwrap();
                film_checks(&p, &plan, seconds, true);
            }
        }
    }
    let empty = Build::new(shapes()[0].clone()).project();
    assert!(matches!(rough_cut(&empty, &Brief::default(), &Fake::default()), Err(AiError::Invalid(_))));
    let p = rich(shapes()[0].clone());
    for seconds in [0.0, -5.0, f64::NAN, f64::INFINITY, 1e9] {
        assert!(rough_cut(&p, &Brief { seconds, ..Default::default() }, &Fake::default()).is_err());
    }
    let strange = rough_cut(&p, &Brief { style: "zzz".into(), seconds: 10.0, ..Default::default() }, &Fake::default()).unwrap();
    assert!(strange.warnings.iter().any(|w| w.contains("zzz")));
}

#[test]
fn the_same_brief_gives_the_same_film() {
    let p = rich(shapes()[2].clone());
    let b = Brief { style: "trailer".into(), seconds: 40.0, ..Default::default() };
    let one = rough_cut(&p, &b, &Fake::default()).unwrap();
    assert_eq!(one, rough_cut(&p, &b, &Fake::default()).unwrap());
    assert_ne!(one, rough_cut(&p, &Brief { seed: 7, ..b }, &Fake::default()).unwrap());
}

#[test]
fn empty_and_broken_projects() {
    let p = Build::new(shapes()[0].clone()).project();
    let t = Fake::default();
    let plans = [clean_speech(&p, 0, &Default::default(), &t), delete_words(&p, 0, &[]), cut_to_beat(&p, 0, &t), duck_music(&p, 0, -12.0, &t), b_roll(&p, 0, &t), sound_design(&p, 0, &t), hide_jump_cuts(&p, 0), storyboard_plan(&p, &Focus::default(), &[])];
    for plan in plans {
        let plan = plan.unwrap();
        assert!(plan.steps.is_empty() && !plan.summary.is_empty(), "{plan:?}");
    }
    for e in [clean_speech(&p, 777, &Default::default(), &t).err(), highlights(&p, 777, 2, [5.0, 9.0], &t).err(), switch_speakers(&p, 777, &t).err()] {
        assert!(matches!(e, Some(AiError::Invalid(_))));
    }
    assert!(check_film(&p, 777, &t).is_err());
}

#[test]
fn very_large_projects_stay_fast() {
    let mut b = Build::new(shapes()[2].clone());
    let mut words = String::new();
    for i in 0..1500 {
        let what = ["the beach", "a storm", "the city", "my dog", "the forest", "a boat", "the snow", "our kitchen", "the night", "a song", "the river"][i % 11];
        let did = ["was quiet for hours", "never sleeps you know", "stays with everybody", "is hard to explain", "makes people happy", "looked better before", "costs far too much"][i % 7];
        words += &["Then {} {}. ", "Um {} {}. ", "In in winter {} {}. ", "Nobody said that {} {}. ", "Yes and {} {}. "][i % 5].replacen("{}", what, 1).replacen("{}", did, 1);
    }
    let m = b.media(interview("long.mp4", &words, "Anna"));
    let end = b.e.project().media(m).unwrap().info.duration;
    b.append(m, 0.0, end);
    for i in 0..150 {
        b.media(footage(&format!("roll {i}.mp4"), 30, i));
    }
    let p = b.project();
    println!("{} words, {:.0} minutes, {} shots", said(&p).len(), end / 60.0, 150 * 30);
    let t = Fake::default();
    let timed = |name: &str, limit: f64, f: &dyn Fn() -> Plan| {
        let now = Instant::now();
        let plan = f();
        let took = now.elapsed().as_secs_f64();
        println!("{name}: {took:.2} s, {} steps, {} commands", plan.steps.len(), plan.commands().len());
        let done = vv_ai::check(&p, &plan).unwrap();
        assert!(query::problems(&done).is_empty());
        assert!(took < limit, "{name} took {took:.1} s");
    };
    timed("clean speech", 30.0, &|| clean_speech(&p, 0, &CleanSpeech { retakes: true, ..Default::default() }, &t).unwrap());
    timed("cutaways", 8.0, &|| b_roll(&p, 0, &t).unwrap());
    timed("highlights", 8.0, &|| highlights(&p, m, 10, [20.0, 60.0], &t).unwrap());
    timed("documentary of 10 minutes", 12.0, &|| rough_cut(&p, &Brief { style: "documentary".into(), seconds: 600.0, title: "Long".into(), ..Default::default() }, &t).unwrap());
    timed("montage of one hour", 25.0, &|| rough_cut(&p, &Brief { seconds: 3600.0, title: "Longer".into(), ..Default::default() }, &t).unwrap());
    let now = Instant::now();
    check_film(&p, 0, &t).unwrap();
    println!("check: {:.2} s", now.elapsed().as_secs_f64());
}

/// An interview, footage, a photo, titles and music on the timeline, and more footage in the browser.
fn desk(s: SequenceSettings) -> Build {
    let mut b = Build::new(s);
    let rate = b.rate();
    let talk = b.media(interview("interview.mp4", SPEECH, "Anna"));
    let holiday = b.media(footage("holiday.mp4", 6, 2));
    let clouds = b.media(footage("clouds.mp4", 4, 5));
    let photo = b.media(photo("mountain lake.jpg", &["mountain", "lake"], 4000, 3000));
    let song = b.media(song("calm song.wav", 96.0, 200.0));
    b.media(footage("forest walk.mp4", 8, 3));
    let end = b.e.project().media(talk).unwrap().info.duration;
    b.append(talk, 0.0, end);
    b.append(holiday, 2.0, 9.0);
    b.append(clouds, 1.0, 7.0);
    let (v, f) = (b.track(TrackKind::Video, 0), b.e.project().active().duration());
    b.clip(v, photo, f, 0.0, rate.frames(5.0));
    b.append(holiday, 14.0, 19.0);
    let track = b.track(TrackKind::Audio, 1);
    let n = b.e.project().active().duration();
    b.clip(track, song, 0, 0.0, n);
    let over = b.run(Command::AddTrack { sequence: b.e.project().active().id, kind: TrackKind::Video, name: Some("Titles".into()), index: None, role: None });
    let text = |t: &str, at: f64| NewClip { name: "Title".into(), duration: Some(rate.frames(3.0)), params: [("text".to_string(), Param::from(t))].into_iter().collect(), ..NewClip::new(Content::Generator { kind: "title".into() }, rate.frames(at)) };
    b.run(Command::AddClip { track: over, clip: Box::new(text("My holiday", 1.0)), placement: Placement::Overwrite });
    b.run(Command::AddClip { track: over, clip: Box::new(text("Anna", 8.0)), placement: Placement::Overwrite });
    b
}

/// What is wrong with a reply, or nothing.
fn judge(reply: &Reply, want: &str) -> Option<String> {
    let text = |w: &str| w.replace('_', " ").to_lowercase();
    let holds = |have: &str, w: &str| have.to_lowercase().replace('_', " ").contains(&text(w));
    if let Some(w) = want.strip_prefix('=') {
        return match reply {
            Reply::Answer { text } if holds(text, w) => None,
            _ => Some("no such answer".into()),
        };
    }
    if want == "?" {
        return (!matches!(reply, Reply::Question { .. })).then(|| "not a question".into());
    }
    let Reply::Plan { plan } = reply else { return Some("not a plan".into()) };
    let commands: Vec<(String, String)> = plan
        .commands()
        .into_iter()
        .map(|c| {
            let v = serde_json::to_value(&c).unwrap();
            (v["op"].as_str().unwrap_or("").to_string(), v.to_string())
        })
        .collect();
    let has = |w: &str| {
        let mut parts = w.split(':');
        let op = parts.next().unwrap();
        let rest: Vec<&str> = parts.collect();
        commands.iter().any(|(o, json)| o == op && rest.iter().all(|r| holds(json, r)))
    };
    let good = |w: &str| match (w.strip_prefix('~'), w.strip_prefix('!')) {
        (Some(t), _) => plan.steps.iter().any(|s| holds(&s.title, t)),
        (_, Some(op)) => !has(op),
        _ => has(w),
    };
    want.split(' ').find(|w| !w.split('|').any(good)).map(|w| format!("nothing for {w}"))
}

fn show(reply: &Reply) -> String {
    match reply {
        Reply::Plan { plan } => {
            let mut t = format!("PLAN {}\n", plan.summary);
            for s in &plan.steps {
                let ops: Vec<String> = s.commands.iter().take(6).map(|c| serde_json::to_string(c).unwrap().chars().take(230).collect()).collect();
                t.push_str(&format!("   {}{} | {} | {} commands\n", if s.required { "* " } else { "" }, s.title, s.reason, s.commands.len()));
                if std::env::var("OPS").is_ok() {
                    ops.iter().for_each(|o| t.push_str(&format!("        {o}\n")));
                }
            }
            plan.warnings.iter().for_each(|w| t.push_str(&format!("   ! {w}\n")));
            t
        }
        Reply::Answer { text } => format!("ANSWER {text}\n"),
        Reply::Question { text, options } => format!("QUESTION {text} {options:?}\n"),
    }
}

/// Runs a job for every item on all cores and keeps the order.
fn each<T: Sync, R: Send>(items: &[T], job: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut out: Vec<(usize, R)> = std::thread::scope(|s| {
        let jobs: Vec<_> = (0..std::thread::available_parallelism().map_or(4, |n| n.get()))
            .map(|_| {
                s.spawn(|| {
                    let mut v = vec![];
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(x) = items.get(i) else { break v };
                        v.push((i, job(x)));
                    }
                })
            })
            .collect();
        jobs.into_iter().flat_map(|j| j.join().unwrap()).collect()
    });
    out.sort_by_key(|o| o.0);
    out.into_iter().map(|o| o.1).collect()
}

/// A reply, checked like every plan. Panics become text, so that one bad request does not hide the others.
fn answer(p: &Project, focus: &Focus, request: &str) -> std::result::Result<Reply, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let reply = assistant::ask(p, focus, request, &Fake::default()).unwrap_or_else(|e| panic!("{e}"));
        if let Reply::Plan { plan } = &reply {
            verify(p, plan);
        }
        reply
    }))
    .map_err(|e| e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default())
}

#[test]
fn requests_in_ordinary_words() {
    let b = desk(settings(1920, 1080, Rate::new(30, 1)));
    let p = b.project();
    let focus = Focus { playhead: 150, ..Default::default() };
    if let Ok(file) = std::env::var("ASK") {
        for line in std::fs::read_to_string(file).unwrap().lines() {
            println!("> {line}\n{}", answer(&p, &focus, line).map_or_else(|e| format!("FAILED {e}\n"), |r| show(&r)));
        }
        return;
    }
    let bad: Vec<String> = each(requests::REQUESTS, |(request, want)| match answer(&p, &focus, request) {
        Err(e) => Some(format!("> {request}\n   FAILED {e}")),
        Ok(r) => judge(&r, want).map(|why| format!("> {request}\n   {why}\n   {}", show(&r))),
    })
    .into_iter()
    .flatten()
    .collect();
    // Not understood yet, see docs/roadmap.md. Take a line out when its request works.
    let known = [
        "reset the colours of the second clip",
        "make it look like an old super 8 film",
        "add credits: Directed by Anna Smith, Music by Tom Jones",
        "crossfade the clips",
        "play the second half of the interview at 200%",
        "make a story about our summer by the sea",
        "create a one minute music video cut to calm song.wav",
        "on the interview, reduce the noise",
    ];
    let (old, new): (Vec<_>, Vec<_>) = bad.iter().partition(|b| known.iter().any(|k| b.starts_with(&format!("> {k}\n"))));
    assert!(new.is_empty(), "{} of {} went wrong\n{}", new.len(), requests::REQUESTS.len(), new.iter().map(|b| b.as_str()).collect::<Vec<_>>().join("\n"));
    assert_eq!(old.len(), known.len(), "a request on the list of known misses works now");
}

#[test]
fn every_kind_of_film_from_one_project() {
    let desks = [desk(settings(1920, 1080, Rate::new(25, 1))), desk(settings(1080, 1920, Rate::new(30, 1))), desk(settings(1920, 1080, Rate::new(30, 1)))];
    let projects = desks.map(|b| b.project());
    let mut briefs = vec![];
    for (k, style) in ["documentary", "trailer", "vlog", "music_video", "social", "montage", "interview", "product"].into_iter().enumerate() {
        for (i, seconds) in [18.0, 47.0, 110.0].into_iter().enumerate() {
            briefs.push(((k + i) % 3, Brief { style: style.into(), seconds, add_music: (k + i) % 4 != 0, captions: i == 1, ..Brief::default() }));
        }
    }
    let bad: Vec<String> = each(&briefs, |(p, b)| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let plan = rough_cut(&projects[*p], b, &Fake::default()).unwrap();
            verify(&projects[*p], &plan);
        }))
        .err()
        .map(|e| format!("{} {}: {}", b.style, b.seconds, e.downcast_ref::<String>().cloned().unwrap_or_default()))
    })
    .into_iter()
    .flatten()
    .collect();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn every_offered_request_works() {
    let b = desk(settings(1920, 1080, Rate::new(30, 1)));
    let p = b.project();
    let focus = Focus { playhead: 150, ..Default::default() };
    let mut offered: Vec<String> = assistant::examples().iter().map(|e| e.to_string()).collect();
    for r in each(requests::REQUESTS, |r| answer(&p, &focus, r.0)).into_iter().flatten() {
        if let Reply::Question { options, .. } = r {
            assert!(!options.is_empty());
            offered.extend(options);
        }
    }
    offered.sort();
    offered.dedup();
    let bad: Vec<String> = each(&offered, |o| match answer(&p, &focus, o) {
        Ok(Reply::Question { text, .. }) => Some(format!("> {o}\n   asks again: {text}")),
        Ok(_) => None,
        Err(e) => Some(format!("> {o}\n   {e}")),
    })
    .into_iter()
    .flatten()
    .collect();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn effects_transitions_and_generators_by_name() {
    use vv_core::registry;
    let b = desk(settings(1920, 1080, Rate::new(30, 1)));
    let p = b.project();
    let focus = Focus { playhead: 150, ..Default::default() };
    let mut list: Vec<(String, &str, &str)> = vec![];
    for d in registry::EFFECTS.iter() {
        list.push((format!("add the {} effect to the second clip", d.name.to_lowercase()), "add_effect", d.kind));
    }
    for d in registry::AUDIO_EFFECTS.iter() {
        list.push((format!("add the {} effect to the voice", d.name.to_lowercase()), "add_effect", d.kind));
    }
    for d in registry::TRANSITIONS.iter().filter(|d| d.kind != "crossfade") {
        list.push((format!("add a {} transition between the second and third clip", d.name.to_lowercase()), "add_transition", d.kind));
    }
    for d in registry::GENERATORS.iter().filter(|d| !matches!(d.kind, "caption" | "path" | "title")) {
        list.push((format!("add a {} at 0:20", d.name.to_lowercase()), "add_clip", d.kind));
    }
    let bad: Vec<String> = each(&list, |(request, op, kind)| {
        let ok = match answer(&p, &focus, request) {
            Ok(Reply::Plan { plan }) => plan.commands().iter().any(|c| {
                let v = serde_json::to_value(c).unwrap();
                v["op"] == *op && (v["kind"] == *kind || v["clip"]["content"]["kind"] == *kind)
            }),
            _ => false,
        };
        (!ok).then(|| format!("> {request} [{kind}]\n   {}", answer(&p, &focus, request).map_or_else(|e| e, |r| show(&r))))
    })
    .into_iter()
    .flatten()
    .collect();
    assert!(bad.is_empty(), "{} of {}\n{}", bad.len(), list.len(), bad.join("\n"));
}

#[test]
fn requests_on_other_projects() {
    // Shapes and rates, nothing at all, media without a timeline, and one short clip.
    let mut projects: Vec<(String, Project)> = shapes().into_iter().skip(1).map(|s| (format!("{} by {} at {}", s.width, s.height, s.rate.fps()), desk(s).project())).collect();
    projects.push(("empty".into(), Build::new(settings(1920, 1080, Rate::new(25, 1))).project()));
    let mut b = Build::new(settings(1080, 1920, Rate::new(24000, 1001)));
    let m = b.media(footage("a.mp4", 3, 1));
    projects.push(("only media".into(), b.project()));
    b.append(m, 0.0, 0.3);
    projects.push(("tiny".into(), b.project()));
    let mut list = vec![];
    for (k, (name, p)) in projects.iter().enumerate() {
        // Every request meets every small project and one of the large ones.
        for (i, r) in requests::REQUESTS.iter().enumerate().filter(|(i, _)| k >= projects.len() - 3 || i % (projects.len() - 3) == k) {
            let end = p.active().duration();
            list.push((name, p, r.0, [0, end / 2, end][i % 3]));
        }
    }
    let bad: Vec<String> = each(&list, |(name, p, request, at)| {
        let clips: Vec<Id> = p.active().clips().map(|c| c.1.id).filter(|i| at % 2 == 1 && i % 5 == 0).collect();
        let focus = Focus { playhead: *at, clips, ..Default::default() };
        answer(p, &focus, request).err().map(|e| format!("{name}: {request}\n   {e}"))
    })
    .into_iter()
    .flatten()
    .collect();
    assert!(bad.is_empty(), "{} of {}\n{}", bad.len(), list.len(), bad.join("\n"));
}

#[test]
fn chosen_clips_and_ranges_count() {
    let b = desk(settings(1920, 1080, Rate::new(30, 1)));
    let p = b.project();
    let clips: Vec<Id> = p.active().tracks[0].clips.iter().map(|c| c.id).collect();
    let ask = |f: &Focus, t: &str| match answer(&p, f, t).unwrap() {
        Reply::Plan { plan } => plan.commands().iter().map(|c| serde_json::to_string(c).unwrap()).collect::<Vec<_>>().join("\n"),
        r => panic!("{t}: {}", show(&r)),
    };
    let f = Focus { clips: vec![clips[2]], range: Some([90, 180]), ..Default::default() };
    for t in ["make it warmer", "mute it", "reverse this", "delete it", "add a glow", "speed it up", "zoom in slowly", "blur this clip", "delete the selected clip", "flip it"] {
        assert!(ask(&f, t).contains(&clips[2].to_string()) || t == "mute it", "{t}: {}", ask(&f, t));
        assert!(!ask(&f, t).contains(&format!("\"id\":{}", clips[1])), "{t}");
    }
    assert!(ask(&f, "delete the marked part").contains("\"from\":90,\"to\":180"));
    assert!(ask(&f, "make the first clip warmer").contains(&clips[0].to_string()));
    // The second part of a request speaks of the first.
    let f = Focus::default();
    let both = ask(&f, "blur the second clip and make it brighter");
    assert_eq!(both.matches(&format!("\"id\":{}", clips[1])).count(), 2, "{both}");
}

#[test]
fn a_missing_voice_is_named_and_long_requests_are_fine() {
    let b = desk(settings(1920, 1080, Rate::new(30, 1)));
    let p = b.project();
    let none = Fake { voice: false, ..Default::default() };
    assert!(matches!(assistant::ask(&p, &Focus::default(), "add a voiceover saying \"Hello\"", &none), Err(AiError::ModelMissing { .. })));
    // No text may break it.
    let odd = ["\"", "''", "\"\"", "add a title saying \"", "9999999999999999999999 clips", "trim -5 seconds", "delete clip 0", "split at 99:99:99", "speed it up 0x", "set the speed to 0%", "0:00", "\u{1F600}\u{1F600}", "ß\u{0130}\u{fb01} title", "set volume to 99999 dB", "make it 0x0", "make it 99999x99999", "cut into 0 parts", "loop it 1000000 times", "add 0 seconds of music", "crop by 500%", "zoom in 100000%", "change the frame rate to 0 fps", "fade out over 10 hours", "keep only the last 0 seconds", "between between and and to to"];
    for t in odd {
        answer(&p, &Focus { playhead: i64::MAX, ..Default::default() }, t).unwrap_or_else(|e| panic!("{t}: {e}"));
    }
    let start = std::time::Instant::now();
    let long = "make it warmer and then add a vignette. ".repeat(400);
    answer(&p, &Focus::default(), &long).unwrap();
    answer(&p, &Focus::default(), &"blah ".repeat(20_000)).unwrap();
    println!("long requests: {:?}", start.elapsed());
}

/// Requests for kinds of video that the rules have no recipe for, and the name the answer has to give.
const NO_RECIPE: &[(&str, &str)] = &[
    ("make an animated story about a fox who finds a lamp", "an animated story"),
    ("create a cartoon about two cats", "an animated story"),
    ("make a stop motion film with clay figures", "an animated story"),
    ("make a sports highlight reel with slow motion replays", "a sports film with replays or a scoreboard"),
    ("make a match film with a scoreboard", "a sports film with replays or a scoreboard"),
    ("generate a video of a dragon flying over a city", "a generated video"),
    ("make a talking avatar video that reads my script", "a generated video"),
    ("make an animated map of our trip through Italy", "an animated map"),
];

/// True for a plan that cuts a film: it makes a sequence and lays footage into it.
fn cuts_a_film(plan: &Plan) -> bool {
    plan.steps.iter().flat_map(|s| &s.commands).any(|c| matches!(c, Command::AddSequence { .. }))
}

#[test]
fn a_kind_without_a_recipe_is_named_and_not_cut_as_a_montage() {
    assert!(NO_RECIPE.len() >= 8);
    let b = desk(settings(1920, 1080, Rate::new(30, 1)));
    let p = b.project();
    let empty = Build::new(shapes()[0].clone()).project();
    let focus = Focus { playhead: 150, ..Default::default() };
    let bad: Vec<String> = each(NO_RECIPE, |(request, name)| {
        let mut wrong = vec![];
        for (project, which) in [(&p, "with footage"), (&empty, "empty")] {
            let (text, options) = match answer(project, &focus, request) {
                Ok(Reply::Question { text, options }) => (text, options),
                Ok(Reply::Answer { text }) => (text, vec![]),
                Ok(Reply::Plan { plan }) => {
                    wrong.push(format!("> {request} ({which})\n   gave the plan '{}': {}", plan.title, plan.summary));
                    continue;
                }
                Err(e) => {
                    wrong.push(format!("> {request} ({which})\n   FAILED {e}"));
                    continue;
                }
            };
            // One sentence says that there is no recipe and for what, the next says what can be done instead.
            let first = format!("The built-in rules have no recipe for {name} yet.");
            if !text.starts_with(&first) || text.len() < first.len() + 20 || text.contains("montage") && !name.contains("sports") {
                wrong.push(format!("> {request} ({which})\n   said: {text}"));
            }
            if which == "with footage" && options.is_empty() {
                wrong.push(format!("> {request}\n   offers nothing"));
            }
            for o in &options {
                match answer(project, &focus, o) {
                    Ok(Reply::Plan { plan }) => {
                        // A film is offered under its own name, never as the kind that was asked for.
                        if cuts_a_film(&plan) && !o.to_lowercase().contains("film") && !o.to_lowercase().contains("montage") && !o.to_lowercase().contains("storyboard") && !o.to_lowercase().contains("moments") {
                            wrong.push(format!("> {request}\n   '{o}' cuts a film without saying so"));
                        }
                    }
                    Ok(other) => wrong.push(format!("> {request} ({which})\n   '{o}' does not work: {}", show(&other))),
                    Err(e) => wrong.push(format!("> {request} ({which})\n   '{o}' FAILED {e}")),
                }
            }
        }
        wrong
    })
    .into_iter()
    .flatten()
    .collect();
    assert!(bad.is_empty(), "{} went wrong\n{}", bad.len(), bad.join("\n"));

    // The subject goes into what is offered, in the person's words.
    let Ok(Reply::Question { options, .. }) = answer(&p, &focus, "make an animated map of our trip through Italy") else { panic!() };
    assert!(options.iter().any(|o| o.starts_with("Add a title saying \"Trip through Italy")), "{options:?}");
    let Ok(Reply::Question { options, .. }) = answer(&p, &focus, "make a 30 second explainer about how rain forms") else { panic!() };
    assert!(options.iter().any(|o| o == "Storyboard \"How rain forms\""), "{options:?}");

    // Recording is not something this program does, and it says so.
    for request in ["record my screen", "start recording my webcam"] {
        let text = match answer(&p, &focus, request).unwrap() {
            Reply::Question { text, .. } | Reply::Answer { text } => text,
            Reply::Plan { plan } => panic!("{request}: {}", plan.title),
        };
        assert!(text.starts_with("This program cannot record"), "{text}");
    }
}

#[test]
fn films_with_a_recipe_are_still_cut_and_what_the_rules_cannot_know_is_said_first() {
    let b = desk(settings(1920, 1080, Rate::new(30, 1)));
    let p = b.project();
    let focus = Focus { playhead: 150, ..Default::default() };
    // Words of the kinds inside other requests change nothing.
    for request in ["make a one minute documentary", "make a 30 second trailer", "make a documentary about cartoons", "add a title saying \"Explainer\"", "make a film called The Lesson, 40 seconds"] {
        match answer(&p, &focus, request).unwrap() {
            Reply::Plan { plan } => assert!(!plan.summary.contains("no recipe"), "{request}: {}", plan.summary),
            other => panic!("{request}: {}", show(&other)),
        }
    }
    // What a recipe cannot know is the first thing the plan says.
    for (request, note) in [
        ("edit a wedding film, 3 minutes long, with romantic piano music", "The rules do not know a vow from a toast or a kiss from a hug"),
        ("make a 40 second real estate video", "Rooms stay in the order of your files"),
        ("make a one minute gaming video", "This kind of film is not good enough yet"),
        ("make a 30 second sports highlights video", "This kind of film is not good enough yet"),
    ] {
        let Reply::Plan { plan } = answer(&p, &focus, request).unwrap() else { panic!("{request}") };
        assert!(cuts_a_film(&plan), "{request}");
        assert!(plan.warnings[0].starts_with(note), "{request}: {:?}", plan.warnings);
    }
}

#[test]
fn a_slideshow_is_made_of_photos_or_not_at_all() {
    let mut b = desk(settings(1920, 1080, Rate::new(30, 1)));
    for name in ["harbour.jpg", "old town.jpg", "market.jpg"] {
        b.media(photo(name, &[], 4000, 3000));
    }
    let p = b.project();
    let focus = Focus::default();
    for request in ["make a slideshow of the photos with music", "make a slideshow from my photos"] {
        let Reply::Plan { plan } = answer(&p, &focus, request).unwrap() else { panic!("{request}") };
        assert!(plan.title.to_lowercase().contains("slideshow") && !plan.title.to_lowercase().contains("montage"), "{}", plan.title);
        let done = vv_ai::check(&p, &plan).unwrap();
        let made = done.sequences.iter().find(|s| p.sequence(s.id).is_none()).expect("a new sequence");
        let shown: Vec<&MediaItem> = made.tracks.iter().filter(|t| t.kind == TrackKind::Video).flat_map(|t| &t.clips).filter_map(|c| if let Content::Media { media } = &c.content { done.media(*media).map(|m| &**m) } else { None }).collect();
        assert!(shown.len() >= 3 && shown.iter().all(|m| m.kind == MediaKind::Image), "{request}: {:?}", shown.iter().map(|m| &m.name).collect::<Vec<_>>());
    }
    // Without photos there is no slideshow, and no montage that is called one.
    let mut b = Build::new(shapes()[0].clone());
    b.media(footage("holiday.mp4", 8, 2));
    let p = b.project();
    match answer(&p, &focus, "make a slideshow of the photos with music").unwrap() {
        Reply::Question { text, .. } | Reply::Answer { text } => assert!(text.starts_with("A slideshow is made from photos, and this project has none."), "{text}"),
        Reply::Plan { plan } => panic!("{}", plan.title),
    }
}

/// The script of the study: a workshop, a fox and a harbour.
const MARA: &str = "INT. WORKSHOP - NIGHT\n\nMARA, 30, red scarf, solders a small brass fox. Rain on the window.\n\nMARA\nCome on. Breathe.\n\nThe fox opens one eye.\n\nEXT. HARBOUR - DAWN\n\nMara runs along the pier with the fox under her coat.";

/// The footage of the study: one clip of a battle and five landscape photos, described by light and colour as the analysis does.
fn unrelated() -> Project {
    let mut b = Build::new(shapes()[0].clone());
    let look = ["warm", "orange", "wide", "busy", "face", "close face", "fast", "bright"];
    let mut clip = item("tears-of-steel-battle.mp4", MediaKind::Video, 42.0);
    clip.tags = look.iter().map(|t| t.to_string()).collect();
    clip.analysis = Some(std::sync::Arc::new(Analysis { shots: (0..7).map(|i| shot(i as f64 * 6.0, i as f64 * 6.0 + 6.0, i * 5 + 1, &look)).collect(), ..Default::default() }));
    b.media(clip);
    for i in 1..=5 {
        b.media(photo(&format!("landscape-{i}.jpg"), &["day", "cool", "blue sky", "blue", "calm", "green", "colourful"], 4000, 3000));
    }
    b.project()
}

fn cards(p: &Project) -> Vec<&Clip> {
    p.active().tracks.iter().flat_map(|t| &t.clips).map(|c| &**c).filter(|c| matches!(&c.content, Content::Generator { kind } if kind == "gradient")).collect()
}

#[test]
fn a_storyboard_leaves_a_card_empty_when_no_footage_fits() {
    let p = unrelated();
    let board = storyboard(&p, MARA, 40.0);
    let n = board.len();
    assert!(n >= 4, "{board:#?}");
    for b in &board {
        assert!(b.suggestion.is_none() && b.reason.is_empty(), "'{}' got footage: {:?} {}", b.text, b.suggestion, b.reason);
    }
    assert_eq!(board_counts(&board), (0, n));
    let plan = storyboard_plan(&p, &Focus::default(), &board).unwrap();
    dump(&plan);
    // How many cards are empty is the first thing the plan says.
    assert!(plan.warnings[0].starts_with(&format!("{n} of {n} shots have no footage that fits")), "{:?}", plan.warnings);
    assert!(plan.summary.starts_with(&plan.warnings[0]), "{}", plan.summary);
    assert!(plan.summary.contains(&format!("0 from your footage, {n} empty cards")), "{}", plan.summary);
    let done = verify(&p, &plan);
    let made = cards(&done);
    assert_eq!(made.len(), n);
    for (c, b) in made.iter().zip(&board) {
        assert!(c.name.ends_with("(empty)") && c.note.contains(&b.text) && c.note.contains(&b.prompt), "{} | {}", c.name, c.note);
    }
    assert!(!done.active().tracks.iter().flat_map(|t| &t.clips).any(|c| matches!(c.content, Content::Media { .. })), "footage was laid under a shot it does not show");
}

#[test]
fn a_storyboard_uses_a_shot_that_fits_once_and_says_why() {
    let mut b = Build::new(shapes()[0].clone());
    // Twelve shots: one of the sea, one of a dog, two of mountains, and others.
    let holiday = b.media(footage("holiday.mp4", 12, 2));
    let p = b.project();
    let script = "Waves roll over the beach. The sea is calm. A boat crosses the ocean. Waves hit the shore again. A dog runs along the beach. The mountains stand behind the town. A spaceship lands on the moon.";
    let board = storyboard(&p, script, 35.0);
    assert_eq!(board.len(), 7, "{board:#?}");
    let used: Vec<(Id, i64)> = board.iter().filter_map(|b| b.suggestion.map(|s| (s.0, (s.1 * 1000.0) as i64))).collect();
    assert!(used.iter().collect::<HashSet<_>>().len() == used.len(), "a shot is shown twice: {used:?}");
    assert!(board.windows(2).all(|w| w[0].suggestion.is_none() || w[0].suggestion != w[1].suggestion), "the same shot twice in a row");
    assert!(used.iter().all(|u| u.0 == holiday));
    // The first line about the sea gets the one shot of it. The others are not given it again.
    assert!(board[0].suggestion.is_some() && board[1].suggestion.is_none() && board[2].suggestion.is_none() && board[3].suggestion.is_none(), "{board:#?}");
    assert!(board[0].reason.starts_with("It matches ") && board[0].reason.contains("'waves'") && board[0].reason.contains("sea"), "{}", board[0].reason);
    assert!(board[4].suggestion.is_some() && board[4].reason.contains("'dog'"), "{:?}", board[4]);
    assert!(board[5].suggestion.is_some() && board[5].reason.contains("'mountains'"), "{:?}", board[5]);
    assert!(board[6].suggestion.is_none(), "{:?}", board[6]);
    assert!(board.iter().all(|b| b.suggestion.is_some() != b.reason.is_empty()));
    assert_eq!(board_counts(&board), (3, 4));
    let plan = storyboard_plan(&p, &Focus::default(), &board).unwrap();
    dump(&plan);
    assert!(plan.warnings[0].starts_with("4 of 7 shots have no footage that fits"), "{:?}", plan.warnings);
    assert!(plan.summary.starts_with(&plan.warnings[0]) && plan.summary.contains("3 from your footage, 4 empty cards"), "{}", plan.summary);
    assert_eq!(plan.steps.iter().filter(|s| s.reason.contains("It matches ")).count(), 3);
    let done = verify(&p, &plan);
    assert_eq!(cards(&done).len(), 4);

    // How bright or how wide a shot is never makes it fit.
    let look = storyboard(&p, "A wide and bright morning, warm and calm. Something fast and dark at night.", 10.0);
    assert!(look.iter().all(|b| b.suggestion.is_none()), "{look:#?}");
}

#[test]
fn a_plan_says_first_what_it_could_not_do() {
    let b = desk(settings(1920, 1080, Rate::new(30, 1)));
    let p = b.project();
    let focus = Focus { playhead: 150, ..Default::default() };
    // One part of the request is understood and one is not.
    let Reply::Plan { plan } = answer(&p, &focus, "add a title saying \"Hello\" and then frobnicate the flux capacitor").unwrap() else { panic!() };
    assert!(plan.warnings[0].starts_with("This part was not understood"), "{:?}", plan.warnings);
    assert!(plan.summary.starts_with(&plan.warnings[0]), "{}", plan.summary);
    // A plan with nothing to confess keeps its summary.
    let Reply::Plan { plan } = answer(&p, &focus, "add a title saying \"Hello\"").unwrap() else { panic!() };
    assert!(plan.warnings.is_empty() && !plan.summary.contains("not understood"), "{:?} {}", plan.warnings, plan.summary);

    // A film that is longer than its footage says so before its list of steps, and only once.
    let mut b = Build::new(shapes()[0].clone());
    b.media(footage("a.mp4", 3, 1));
    let short = b.project();
    let brief = Brief { style: "documentary".into(), seconds: 300.0, ..Default::default() };
    let note = footage_note(&short, &brief).expect("ten seconds of footage for five minutes");
    assert!(note.starts_with("There is ") && note.contains("5:00"), "{note}");
    let plan = rough_cut(&short, &brief, &Fake::default()).unwrap();
    assert_eq!(plan.warnings[0], note);
    assert!(plan.summary.starts_with(&note), "{}", plan.summary);
    assert!(plan.steps.len() > 20, "the list is long, so the note at its end would be missed");
    assert_eq!(plan.warnings.iter().filter(|w| w.contains("several times") || w.contains("more than once")).count(), 1, "{:?}", plan.warnings);
    if plan.warnings.len() > 1 {
        assert!(plan.summary.contains(&format!("And {} more note", plan.warnings.len() - 1)), "{}", plan.summary);
    }
    // Leading twice changes nothing.
    let again = vv_ai::check(&short, &plan).map(|_| plan.summary.clone()).unwrap();
    assert_eq!(again.matches(&note).count(), 1);
    // Enough footage, no note.
    assert_eq!(footage_note(&rich(shapes()[0].clone()), &Brief { seconds: 20.0, ..Default::default() }), None);
}

#[test]
fn a_planned_film_composes_no_music_until_it_is_applied() {
    use std::sync::Mutex;
    use std::sync::atomic::Ordering::Relaxed;
    let p = rich(shapes()[0].clone());
    let brief = Brief { style: "documentary".into(), seconds: 120.0, sketch: true, ..Default::default() };
    let tools = Fake::default();
    let mut plan = rough_cut(&p, &brief, &tools).unwrap();
    dump(&plan);
    assert_eq!((tools.composed.load(Relaxed), tools.heard.load(Relaxed)), (0, 0), "planning composed or listened to music");
    assert!(plan.later.iter().any(|l| matches!(l, vv_ai::Later::Asset { request: vv_ai::AssetRequest::Music { .. }, .. })), "{:?}", plan.later);
    assert!(plan.later.iter().any(|l| matches!(l, vv_ai::Later::Loudness { .. })), "{:?}", plan.later);
    // The sketch is a whole plan: it runs, it is as long as asked, and its music is in place.
    let done = film_checks(&p, &plan, 120.0, false);
    let music = |p: &Project| p.media.iter().find(|m| m.name.starts_with("Music, ")).cloned().expect("music");
    assert!(!music(&done).tags.iter().any(|t| t == "made"));
    let gain = |plan: &Plan| {
        plan.steps.iter().flat_map(|s| &s.commands).find_map(|c| match c {
            Command::AddEffect { kind, params, .. } if kind == "loudness" => params.get("gain").map(|g| g.value.num()),
            _ => None,
        })
    };
    assert_eq!(gain(&plan), Some(0.0));
    // The same plan without the sketch does both while planning.
    let full_tools = Fake::default();
    let full = rough_cut(&p, &Brief { sketch: false, ..brief.clone() }, &full_tools).unwrap();
    assert!(full_tools.composed.load(Relaxed) >= 1 && full_tools.heard.load(Relaxed) >= 1 && full.later.is_empty());

    // Stopping while the music is made leaves the plan as it was.
    let before = plan.clone();
    assert!(matches!(vv_ai::finish(&p, &mut plan, None, &tools, &|_, _| false), Err(AiError::Cancelled)));
    assert_eq!(plan, before);
    assert_eq!(tools.composed.load(Relaxed), 0);

    // Applying composes once, says what it is doing, and changes nothing but the music and the level.
    let notes = Mutex::new(vec![]);
    vv_ai::finish(&p, &mut plan, None, &tools, &|part, note| {
        notes.lock().unwrap().push((part, note.to_string()));
        true
    })
    .unwrap();
    let notes = notes.into_inner().unwrap();
    assert_eq!(tools.composed.load(Relaxed), 1);
    assert!(tools.heard.load(Relaxed) >= 1, "the mix was not measured");
    assert!(plan.later.is_empty());
    assert!(notes[0].1.starts_with("Composing 2:00 of music") && notes.iter().any(|n| n.1.starts_with("Measuring")), "{notes:?}");
    assert!(notes.windows(2).all(|w| w[0].0 <= w[1].0) && notes.last().unwrap().0 == 1.0, "{notes:?}");
    assert_eq!(plan.steps.len(), before.steps.len());
    assert!(plan.steps.iter().zip(&before.steps).all(|(a, b)| a.title == b.title && a.at == b.at && a.commands.len() == b.commands.len()));
    let done = film_checks(&p, &plan, 120.0, false);
    assert!(music(&done).tags.iter().any(|t| t == "made"), "the plan still holds the description of the music");
    let (now, whole) = (gain(&plan).unwrap(), gain(&full).unwrap());
    assert!(now != 0.0 && (now - whole).abs() <= 1.5, "sketched and finished {now} dB, planned in one go {whole} dB");
    // Finishing a finished plan does nothing.
    vv_ai::finish(&p, &mut plan, None, &tools, &|_, _| true).unwrap();
    assert_eq!(tools.composed.load(Relaxed), 1);

    // The assistant plans the same way when it is asked to sketch.
    let tools = Fake::default();
    let Reply::Plan { plan } = assistant::ask_sketch(&p, &Focus::default(), "make a two minute documentary", &tools).unwrap() else { panic!() };
    assert!(tools.composed.load(Relaxed) == 0 && !plan.later.is_empty());
    let tools = Fake::default();
    let Reply::Plan { plan } = assistant::ask(&p, &Focus::default(), "make a two minute documentary", &tools).unwrap() else { panic!() };
    assert!(tools.composed.load(Relaxed) >= 1 && plan.later.is_empty());
}
