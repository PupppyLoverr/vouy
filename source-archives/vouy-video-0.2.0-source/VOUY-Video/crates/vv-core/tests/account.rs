//! What the one who made an edit is told about it: short, true, and enough to bring an older reading up to date.

use std::sync::Arc;
use vv_core::edit::*;
use vv_core::touch::{What, account};
use vv_core::*;

mod reading;

/// A film with many pictures and their sound, 30 frames each, with a marker and a scene now and then.
fn film(shots: usize) -> (Editor, Id) {
    let mut p = Project::new("Film");
    let m = p.new_id();
    let info = MediaInfo { duration: 100_000.0, width: 1920, height: 1080, has_video: true, has_audio: true, ..Default::default() };
    p.media.push(Arc::new(MediaItem { id: m, name: "a.mp4".into(), path: "/a.mp4".into(), kind: MediaKind::Video, info, bin: None, tags: vec![], rating: 0, label: 0, proxy: None, transcript: None, analysis: None, credit: None, waiting: None, input: None, offset: 0.0, rights: None }));
    let id = p.active().id;
    let mut s = (**p.active()).clone();
    for i in 0..shots {
        let link = Some(p.new_id());
        for t in [0, 2] {
            let c = Clip { link, src_in: i as f64, ..Clip::new(p.new_id(), format!("shot {i}"), Content::Media { media: m }, i as i64 * 30, 30) };
            Arc::make_mut(&mut s.tracks[t]).clips.push(Arc::new(c));
        }
        if i % 10 == 0 {
            s.markers.push(Marker { id: p.new_id(), frame: i as i64 * 30, duration: 0, name: String::new(), note: String::new(), color: 0 });
            s.scenes.push(Scene { id: p.new_id(), name: format!("Scene {i}"), start: i as i64 * 30, duration: 300.min((shots - i) as i64 * 30), chapter: None, note: String::new() });
        }
    }
    p.sequences[0] = Arc::new(s);
    (Editor::new(p), id)
}

fn edit(e: &mut Editor, c: Command) -> (Arc<Project>, Arc<Project>) {
    let before = e.project().clone();
    e.apply(c).unwrap();
    let after = e.project().clone();
    assert_eq!(reading::check(&before, &after), Vec::<String>::new());
    (before, after)
}

#[test]
fn a_ripple_is_told_in_a_few_lines() {
    let (mut e, s) = film(50);
    let [v, a] = [0, 2].map(|t| e.project().active().tracks[t].clone());
    let (b, now) = edit(&mut e, Command::Trim { id: v.clips[9].id, edge: Edge::End, to: 282, ripple: true, linked: true });
    let x = account(&b, &now, 40);
    let s = x.sequences.iter().find(|x| x.sequence == s).unwrap();
    assert_eq!(s.moved.len(), 1, "{:#?}", x.lines());
    let r = &s.moved[0];
    assert_eq!((r.by, r.from, r.to, r.clips, r.markers, r.scenes), (-18, 300, None, 80, 4, 4));
    assert_eq!(r.tracks, [v.id, a.id]);
    let changed: Vec<_> = s.clips.changed.iter().map(|c| (c.id, c.start, c.end, c.what.clone())).collect();
    assert_eq!(changed, [(v.clips[9].id, 270, 282, vec![What::Length]), (a.clips[9].id, 270, 282, vec![What::Length])]);
    assert_eq!(s.scenes.changed.len(), 1, "the scene got shorter");
    assert_eq!(x.lines()[0], "80 clips, 4 scenes and 4 markers from frame 300 on moved by -18.");
    assert_eq!((x.lines().len(), x.left_out), (4, 0));
}

#[test]
fn few_clips_that_moved_are_told_one_by_one() {
    let (mut e, _) = film(10);
    let c = e.project().active().tracks[0].clips[9].clone();
    let (b, now) = edit(&mut e, Command::MoveClips { ids: vec![c.id], delta: 40, track_delta: 0, placement: Placement::Overwrite, linked: true });
    let x = account(&b, &now, 40);
    let s = &x.sequences[0];
    assert_eq!((s.moved.len(), s.clips.changed.len()), (0, 2));
    assert_eq!((s.clips.changed[0].what.clone(), s.clips.changed[0].start), (vec![What::Place], 310));
    let (b, now) = edit(&mut e, Command::MoveClips { ids: vec![c.id], delta: 0, track_delta: 1, placement: Placement::Overwrite, linked: false });
    let x = account(&b, &now, 40);
    let s = &x.sequences[0];
    assert_eq!((s.clips.changed.len(), s.clips.made.len(), s.clips.gone.len()), (1, 0, 0), "{:#?}", x.lines());
    assert_eq!((s.clips.changed[0].what.clone(), s.clips.changed[0].track), (vec![What::Track], now.active().tracks[1].id));
}

#[test]
fn what_changed_on_a_clip_has_its_name() {
    let (mut e, _) = film(4);
    let c = e.project().active().tracks[0].clips[1].id;
    let mut what = |k: Command| {
        let (b, now) = edit(&mut e, k);
        let x = account(&b, &now, 40);
        let y = x.sequences[0].clips.changed.iter().find(|y| y.id == c).unwrap().clone();
        (y.what, y.settings)
    };
    let set = |path: &str, v: f64| Command::SetParam { clip: c, path: path.into(), value: v.into() };
    assert_eq!(what(set("transform.opacity", 40.0)), (vec![What::Settings], vec!["transform.opacity".into()]));
    assert_eq!(what(set("audio.volume", -6.0)), (vec![What::Settings], vec!["audio.volume".into()]));
    assert_eq!(what(Command::SetKey { clip: c, path: "transform.rotation".into(), frame: 3, value: 10.0.into(), ease: None }), (vec![What::Keyframes], vec!["transform.rotation".into()]));
    assert_eq!(what(Command::AddEffect { target: Target::Clip { id: c }, kind: "glow".into(), params: ParamMap::new(), index: None }).0, [What::Effects]);
    let speed = Speed { rate: 2.0, ..Speed::default() };
    assert_eq!(what(Command::SetSpeed { id: c, speed, ripple: false, keep_length: true, linked: false }).0, [What::Speed]);
    assert_eq!(what(Command::Slip { id: c, seconds: 0.5, linked: false }).0, [What::Source]);
    assert_eq!(what(Command::UpdateClips { ids: vec![c], patch: Box::new(ClipPatch { name: Some("new".into()), enabled: Some(false), ..Default::default() }) }).0, [What::Name, What::Enabled]);
}

#[test]
fn new_words_of_a_title_are_told_at_the_clip_that_shows_it() {
    let (mut e, _) = film(3);
    let mut clip = NewClip::new(Content::Generator { kind: "title".into() }, 0);
    clip.params.insert("text".into(), "Old".into());
    let track = e.project().active().tracks[1].id;
    let layers = vec![TitleLayer { track: 0, clip }];
    edit(&mut e, Command::AddTitle { track, start: 0, name: String::new(), layers, placement: Placement::Overwrite });
    let id = e.project().active().tracks[1].clips[0].id;
    let (b, now) = edit(&mut e, Command::SetTitleText { clip: id, text: "New".into(), layer: None });
    let x = account(&b, &now, 40);
    let c = x.sequences[0].clips.changed.iter().find(|c| c.id == id).expect("the clip of the title");
    assert!(c.what.contains(&What::Words) && c.words.as_deref() == Some("New"), "{c:?}");
    assert!(x.sequences.last().unwrap().title);
}

#[test]
fn a_long_account_stops_and_says_so() {
    let (mut e, s) = film(400);
    let ids: Vec<Id> = e.project().active().tracks[0].clips.iter().map(|c| c.id).collect();
    let (b, now) = edit(&mut e, Command::UpdateClips { ids, patch: Box::new(ClipPatch { label: Some(3), ..Default::default() }) });
    let x = account(&b, &now, 20);
    let rest = x.sequences[0].left_out.unwrap();
    assert_eq!((x.sequences[0].clips.changed.len(), x.left_out), (20, 380));
    assert_eq!((rest.entries, rest.clips, rest.from, rest.to), (380, 380, 20 * 30, 400 * 30), "the stretch to read again");
    assert_eq!(x.lines().len(), 21);
    // Clips that went together are one line.
    let ids: Vec<Id> = now.active().tracks[0].clips[100..200].iter().map(|c| c.id).collect();
    let (b, now) = edit(&mut e, Command::RemoveClips { ids, ripple: false, linked: true });
    let x = account(&b, &now, 20);
    let c = &x.sequences[0].cleared;
    assert_eq!((x.left_out, c.len(), c[0].clips, c[0].from, c[0].to), (0, 1, 200, 3000, Some(6000)), "{:#?}", x.lines());
    assert_eq!(x.sequences[0].sequence, s);
}

#[test]
fn nothing_changed_is_nothing_told() {
    let (e, _) = film(5);
    let p = e.project();
    assert!(account(p, p, 10).is_empty() && account(p, &(**p).clone(), 10).lines().is_empty());
}

/// Films of 5,000 clips are common, and every edit gets an account.
#[test]
fn it_costs_little_on_a_long_film() {
    let (mut e, _) = film(2500);
    let first = e.project().active().tracks[0].clips[0].id;
    let time = |b: &Project, a: &Project| {
        let mut t: Vec<f64> = (0..15)
            .map(|_| {
                let t = std::time::Instant::now();
                std::hint::black_box(account(b, a, 40));
                t.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        t.sort_by(f64::total_cmp);
        t[7]
    };
    let (b, a) = edit(&mut e, Command::Trim { id: first, edge: Edge::End, to: 20, ripple: true, linked: true });
    let all = time(&b, &a);
    let (b, a) = edit(&mut e, Command::SetParam { clip: first, path: "transform.opacity".into(), value: 50.0.into() });
    let one = time(&b, &a);
    println!("5,000 clips: {all:.2} ms when all of them moved, {one:.2} ms when one changed");
    // Not a measurement but a guard against a sum over all pairs of clips, which would take seconds.
    assert!(all < 250.0 && one < 250.0, "{all} ms, {one} ms");
}
