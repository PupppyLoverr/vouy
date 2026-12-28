//! Searching the open project while it changes.

mod common;

use common::*;
use std::sync::Arc;
use std::time::{Duration, Instant};
use vv_core::edit::{MediaPatch, Placement};
use vv_core::{Command, Id, Transcript, Word};
use vv_engine::moments::{Finder, MomentKind};

/// Words at a normal pace with pauses after sentences.
fn say(text: &str, from: f64) -> Transcript {
    let mut at = from;
    let word = |w: &str| {
        let long = 0.12 + 0.05 * w.trim_end_matches('.').chars().count() as f64;
        let x = Word { text: w.into(), start: at, end: at + long, confidence: 0.9, speaker: String::new() };
        at += long + if w.ends_with('.') { 0.8 } else { 0.06 };
        x
    };
    Transcript { language: "en".into(), words: text.split_whitespace().map(word).collect(), engine: "test".into() }
}

fn write_down(r: &Room, media: Id, t: Transcript) {
    r.session.apply("user", Command::UpdateMedia { id: media, patch: Box::new(MediaPatch { transcript: Some(Arc::new(t)), ..Default::default() }) }).unwrap();
}

fn small(r: &Room, name: &str, seconds: i64) -> Id {
    let p = r.dir.join(name);
    film(&p, &Film { width: 160, height: 90, fps: 25, frames: seconds * 25, keys: 1.0, sound: true }, 0.0, |n| square(160, 90, [40.0 + n as f64, 45.0], [0.0, 0.0]));
    r.import(&p)
}

#[test]
fn a_spoken_phrase_is_found_where_it_is_said_and_can_be_put_into_the_film() {
    let r = Room::new();
    r.create(160, 90, 25);
    let media = small(&r, "harbour one.mp4", 12);
    // Nothing is written down yet, and the answer says so.
    let m = r.session.moments("we lost the harbour", 20);
    assert!(m.moments.iter().all(|m| m.kind == MomentKind::Named));
    assert_eq!((m.coming.unseen, m.coming.unheard, m.coming.more()), (1, 1, false), "{:?}", m.coming);
    let t = say("It was a long winter. We lost the harbour that year. Nobody talks about it.", 1.0);
    let (first, last) = (t.words[5].start, t.words[10].end);
    write_down(&r, media, t);
    // At once, without waiting for the thread.
    let m = r.session.moments("we lost the harbour", 20);
    let best = &m.moments[0];
    assert_eq!((best.kind, best.media, best.text.as_str()), (MomentKind::Said, Some(media), "We lost the harbour that year."));
    assert!((best.from - first).abs() < 0.5 && best.from <= first && best.to >= last && best.to - last < 0.5, "{best:?}");
    assert_eq!((m.coming.reading, m.coming.unheard), (0, 0));
    assert!(best.place.is_none());
    // Dropped into the film as it is.
    let c = Command::AddMediaClip { media, video_track: None, audio_track: None, start: 50, src_in: best.from, src_out: Some(best.to), placement: Placement::Overwrite };
    let clip = r.session.apply("user", c).unwrap().first();
    let p = r.session.project();
    let (s, _, c) = p.find_clip(clip).unwrap();
    assert!((c.src_in - best.from).abs() < 0.041 && (s.settings.rate.seconds(c.duration) - (best.to - best.from)).abs() < 0.081, "{} {}", c.src_in, c.duration);
    let again = r.session.moments("we lost the harbour", 20);
    let place = again.moments[0].place.expect("it is in the film now");
    assert_eq!((place.clip, place.start), (Some(clip), 50));
    // What is written in the film follows too, also when it is taken back.
    let marker = Command::AddMarker { sequence: p.sequences[0].id, frame: 10, name: "Second chorus".into(), note: String::new(), color: 0, duration: 0 };
    r.session.apply("user", marker).unwrap();
    assert_eq!(r.session.moments("chorus", 5).moments[0].kind, MomentKind::Film);
    r.session.undo().unwrap();
    assert!(r.session.moments("chorus", 5).moments.is_empty());
}

#[test]
fn long_words_are_read_in_the_background_and_kept() {
    let r = Room::new();
    r.create(160, 90, 25);
    let media = small(&r, "talk.mp4", 4);
    let finder = Finder::of(&r.session);
    assert!(Arc::ptr_eq(&finder, &Finder::of(&r.session)));
    let long = "The wind came from the sea. Everybody stayed inside. ".repeat(3000) + "Then somebody whispered elderflower.";
    write_down(&r, media, say(&long, 0.5));
    let began = Instant::now();
    let m = finder.find("elderflower", 5);
    let took = began.elapsed();
    // Either the thread was quicker, or the answer says that more is to come.
    assert!(m.coming.reading == 1 || m.moments.len() == 1, "{m:?}");
    assert!(took < Duration::from_millis(500), "{took:?}");
    until("reading the words", 30, || finder.coming().reading == 0);
    let m = finder.find("elderflower", 5);
    assert_eq!((m.moments.len(), m.moments[0].text.as_str()), (1, "Then somebody whispered elderflower."));
    let folder = r.cache().join("moments");
    let kept = || std::fs::read_dir(&folder).map_or(0, |d| d.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "words")).count());
    until("keeping the words", 10, || kept() == 1);
    // Another project has nothing of it.
    drop(m);
    r.create(160, 90, 25);
    assert!(finder.find("elderflower", 5).moments.is_empty());
    // The thread ends with the session.
    let session = Arc::downgrade(&r.session);
    drop(r);
    until("closing", 10, || session.upgrade().is_none());
    assert!(finder.find("wind", 5).moments.is_empty());
}
