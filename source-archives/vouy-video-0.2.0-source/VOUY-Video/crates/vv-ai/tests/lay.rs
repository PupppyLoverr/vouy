//! Laying a scene card: the voice fits over its shots, and a second laying adds only what is missing.

mod common;

use common::*;
use vv_ai::planners::{LayScene, lay_scene};
use vv_core::papers::*;
use vv_core::*;

fn card(b: &mut Build, c: SceneCard) -> Id {
    let patch = SceneCardPatch { id: c.id, name: Some(c.name), seconds: Some(c.seconds), words: Some(c.words), shots: Some(c.shots), sound: Some(c.sound), ..Default::default() };
    b.run(Command::card(CardPatch::Scene(patch), 0))
}

fn says(text: &str) -> Said {
    Said { text: text.into(), ..Default::default() }
}

fn drawn(text: &str, seconds: f64) -> ShotCard {
    ShotCard { text: text.into(), seconds, body: Some(Body::Statement), ..Default::default() }
}

/// Narration of a scene: frames and words, in order.
fn voices(p: &Project, scene: &Scene) -> Vec<(i64, i64, String)> {
    let mut v: Vec<_> = p.active().clips().filter(|(t, c)| t.kind == TrackKind::Audio && c.name == "Narration" && c.start >= scene.start && c.start < scene.end()).map(|(_, c)| (c.start, c.end(), c.note.clone())).collect();
    v.sort();
    v
}

#[test]
fn the_voice_fits_over_its_shots_and_is_laid_once() {
    let mut b = Build::new(settings(1920, 1080, Rate::new(25, 1)));
    let tools = Fake::default();
    let coast = b.media(footage("coast.mp4", 6, 1));
    let long = "The tide goes out twice a day, and it leaves behind small pools that are full of life for anyone who stops to look.";
    let words = vec![says("Look closely."), says(long), says("Then it comes back.")];
    let one = card(&mut b, SceneCard { name: "Pools".into(), words: words.clone(), shots: vec![drawn("Look closely.", 2.0), ShotCard { from: Some(Taken { media: coast, at: 1.0 }), reason: "The coast.".into(), ..drawn(long, 1.0) }, drawn("Pools", 1.0), drawn("Then it comes back.", 1.0)].into_iter().map(|mut s| { if s.from.is_some() { s.body = None } s }).collect(), ..Default::default() });
    let two = card(&mut b, SceneCard { name: "Next".into(), words: vec![says("A second scene follows.")], ..Default::default() });
    let p = b.project();

    let laid = lay_scene(&p, one, &LayScene::default(), &tools).unwrap();
    assert_eq!((laid.shots, laid.spoken, laid.empty.len(), laid.plan.warnings.clone()), (4, 3, 0, vec![]));
    let p = apply(&p, &laid.plan, |_| true).unwrap();
    let scene = p.active().scene(laid.scene).unwrap().clone();
    let v = voices(&p, &scene);
    assert_eq!(v.iter().map(|x| x.2.as_str()).collect::<Vec<_>>(), words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>());
    assert!(v.windows(2).all(|w| w[0].1 <= w[1].0) && v.last().unwrap().1 <= scene.end(), "{v:?} {scene:?}");
    // Each line begins with its own shot.
    let shots = &p.papers.as_ref().unwrap().scene(one).unwrap().shots;
    for (line, shot) in v.iter().zip([0, 1, 3]) {
        let (_, c) = p.active().find_clip(shots[shot].clip.unwrap()).unwrap();
        assert!(line.0 >= c.start && line.0 < c.start + 10, "{line:?} {} {}", c.start, c.end());
    }
    // The shots stand end to end.
    let ends: Vec<(i64, i64)> = shots.iter().map(|s| p.active().find_clip(s.clip.unwrap()).unwrap().1).map(|c| (c.start, c.end())).collect();
    assert!(ends.windows(2).all(|w| w[0].1 == w[1].0) && ends[0].0 == scene.start && ends[3].1 == scene.end(), "{ends:?}");

    let laid = lay_scene(&p, two, &LayScene::default(), &tools).unwrap();
    assert_eq!((laid.start, laid.empty.len()), (scene.end(), 1));
    let p = apply(&p, &laid.plan, |_| true).unwrap();

    // The same card again: nothing to do, not even a command.
    let again = lay_scene(&p, one, &LayScene::default(), &tools).unwrap();
    assert!((again.kept, again.spoken) == (4, 0) && again.plan.steps.is_empty(), "{:?}", again.plan);

    // One clip and one line are taken away. They come back in their place, and the scene after it stays whole.
    let mut e = Editor::new(p.clone());
    let gone = shots[2].clip.unwrap();
    let line = p.active().clips().find(|(_, c)| c.note == words[2].text && c.name == "Narration").unwrap().1.id;
    e.apply(Command::RemoveClips { ids: vec![gone], ripple: true, linked: true }).unwrap();
    e.apply(Command::RemoveClips { ids: vec![line], ripple: false, linked: true }).unwrap();
    let p = (**e.project()).clone();
    let next = p.active().scenes[1].duration;
    let laid = lay_scene(&p, one, &LayScene::default(), &tools).unwrap();
    assert_eq!((laid.kept, laid.spoken), (3, 1), "{:?}", laid.plan.warnings);
    let p = apply(&p, &laid.plan, |_| true).unwrap();
    let s = p.active();
    assert!(s.scenes[0].end() == s.scenes[1].start && s.scenes[1].duration == next && s.scenes[1].end() == s.duration(), "{:?}", s.scenes);
    assert_eq!(voices(&p, &s.scenes[0]).len(), 3);
}

#[test]
fn without_a_voice_the_scene_is_laid_and_says_so() {
    let mut b = Build::new(settings(1080, 1920, Rate::new(30, 1)));
    let one = card(&mut b, SceneCard { name: "Quiet".into(), words: vec![says("The harbour is quiet at night.")], shots: vec![drawn("The harbour is quiet at night.", 3.0)], ..Default::default() });
    let p = b.project();
    let laid = lay_scene(&p, one, &LayScene::default(), &Fake { voice: false, ..Default::default() }).unwrap();
    assert!(laid.spoken == 0 && laid.plan.warnings[0].starts_with("No voice is installed"), "{:?}", laid.plan.warnings);
    let p = apply(&p, &laid.plan, |_| true).unwrap();
    assert!(p.active().clips().all(|(t, _)| t.kind == TrackKind::Video));
    // The voice comes later, over the same shot.
    let laid = lay_scene(&p, one, &LayScene::default(), &Fake { voice: true, ..Default::default() }).unwrap();
    assert_eq!((laid.kept, laid.spoken), (1, 1), "{:?}", laid.plan.warnings);
}
