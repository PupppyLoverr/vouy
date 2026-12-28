//! Every asset is made once and every title, look, motion, transition and template is applied to real projects.

use std::collections::HashSet;
use std::sync::Arc;
use vv_core::edit::{Command, NewClip, Target};
use vv_core::model::{Analysis, MediaInfo, MediaItem, MediaKind, Transcript, Word};
use vv_core::registry::{self, ParamKind};
use vv_core::{Content, Editor, Id, Project, Rate, TrackKind, query};
use vv_library::{Kind, assets};

const SHAPES: [(u32, u32); 3] = [(1920, 1080), (1080, 1920), (1080, 1080)];

fn project(w: u32, h: u32) -> Editor {
    let mut s = Project::new("Test").active().settings.clone();
    (s.width, s.height) = (w, h);
    Editor::new(Project::with_settings("Test", s))
}

fn of(kind: Kind) -> impl Iterator<Item = &'static vv_library::Asset> {
    assets().iter().filter(move |a| a.kind == kind)
}

fn media(path: &str, kind: MediaKind, w: u32, h: u32, duration: f64) -> MediaItem {
    let info = MediaInfo {
        duration,
        width: w,
        height: h,
        rate: Rate::default(),
        has_video: kind != MediaKind::Audio,
        has_audio: kind != MediaKind::Image,
        ..Default::default()
    };
    MediaItem {
        id: 0,
        name: path.into(),
        path: path.into(),
        kind,
        info,
        bin: None,
        tags: vec![],
        rating: 0,
        label: 0,
        proxy: None,
        transcript: None,
        analysis: None,
        credit: None,
        waiting: None,
        input: None,
        offset: 0.0,
        rights: None,
    }
}

fn add(e: &mut Editor, m: MediaItem) -> Id {
    e.apply(Command::AddMedia { item: Box::new(m) }).unwrap().created[0]
}

fn sound(e: &Editor) -> bool {
    query::problems(e.project()).is_empty()
}

#[test]
fn ids_are_unique_and_there_is_enough_of_everything() {
    let mut seen = HashSet::new();
    for a in assets() {
        assert!(seen.insert(&a.id), "{} is there twice", a.id);
        assert!(!a.name.is_empty() && !a.category.is_empty() && !a.tags.is_empty(), "{} lacks a name, category or tags", a.id);
        assert!(!a.credit.license.is_empty(), "{} has no licence", a.id);
        assert!(a.id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "/-".contains(c)), "{}", a.id);
        if let Some(s) = a.seconds {
            assert!(a.hit >= 0.0 && a.hit <= s && s > 0.0, "{} has its hit at {} of {s}", a.id, a.hit);
        }
        assert_eq!(vv_library::asset(&a.id).unwrap().id, a.id);
    }
    for (kind, least) in [
        (Kind::Sound, 380),
        (Kind::Music, 30),
        (Kind::Title, 40),
        (Kind::Look, 40),
        (Kind::Lut, 24),
        (Kind::Motion, 30),
        (Kind::Transition, 40),
        (Kind::Template, 12),
    ] {
        assert!(of(kind).count() >= least, "only {} of {kind:?}", of(kind).count());
    }
}

/// Puts a title over a clip the way the app does and returns the editor.
fn place(id: &str, w: u32, h: u32, len: i64, values: &[(String, String)]) -> Editor {
    let mut e = project(w, h);
    let s = e.project().active().id;
    let layers = vv_library::title(id, &e.project().clone(), s, len, values).unwrap();
    assert!(!layers.is_empty(), "{id} is empty");
    for l in layers {
        while e.project().active().tracks_of(TrackKind::Video).count() <= l.track {
            e.apply(Command::AddTrack { sequence: s, kind: TrackKind::Video, name: None, index: None, role: None }).unwrap();
        }
        let d = l.clip.duration.unwrap();
        assert!(l.clip.start >= 0 && d >= 1 && l.clip.start + d <= len, "{id} at {w}x{h} has a layer from {} for {d} of {len} frames", l.clip.start);
        let t = e.project().active().tracks_of(TrackKind::Video).nth(l.track).unwrap().clone();
        assert!(t.is_free(l.clip.start, l.clip.start + d, &[]), "{id} puts two layers on one track at once");
        e.apply(Command::AddClip { track: t.id, clip: Box::new(l.clip), placement: Default::default() })
            .unwrap_or_else(|x| panic!("{id} at {w}x{h}, {len} frames: {x}"));
    }
    assert!(sound(&e), "{id}: {:?}", query::problems(e.project()));
    e
}

#[test]
fn every_title_fits_every_frame_and_length() {
    for t in of(Kind::Title) {
        for (w, h) in SHAPES {
            for len in [1, 7, 40, 150, 900] {
                place(&t.id, w, h, len, &[]);
            }
        }
        place(&t.id, 3840, 2160, 120, &[]);
        place(&t.id, 640, 360, 120, &[]);
    }
}

#[test]
fn titles_take_any_text() {
    let odd = [
        "",
        "x",
        "\n\n",
        "|",
        "Ünïcödé 日本語のタイトル",
        "-",
        "12.5.7",
        "#zzz",
        &"very long words without an end ".repeat(12),
        "Donaudampfschifffahrtsgesellschaftskapitänsmütze",
    ];
    for t in of(Kind::Title) {
        let fields = vv_library::fields(&t.id);
        assert!(!fields.is_empty(), "{} has no fields", t.id);
        for text in odd {
            let values: Vec<_> = fields.iter().map(|f| (f.0.clone(), text.to_string())).collect();
            // A title may leave out a layer whose text is empty, so only its shapes have to stay.
            let e = project(1080, 1920);
            let s = e.project().active().id;
            let layers = vv_library::title(&t.id, e.project(), s, 90, &values).unwrap();
            if !layers.is_empty() {
                place(&t.id, 1080, 1920, 90, &values);
            }
        }
    }
}

#[test]
fn title_fields_are_used() {
    for t in of(Kind::Title) {
        let e = project(1920, 1080);
        let s = e.project().active().id;
        let show = |values: &[(String, String)]| format!("{:?}", vv_library::title(&t.id, e.project(), s, 120, values).unwrap());
        let plain = show(&[]);
        for (key, _, default) in vv_library::fields(&t.id) {
            let other = if key.starts_with("color") {
                "#123456"
            } else if default.trim().parse::<f64>().is_ok() {
                "7"
            } else {
                "Another value"
            };
            assert_ne!(plain, show(&[(key.clone(), other.into())]), "{} ignores its field {key}", t.id);
        }
    }
}

/// Settings that run from 0 to 100 are easy to give as 0 to 1 by mistake, which leaves an effect that does nothing.
fn in_percent(id: &str, def: &registry::Def, params: &vv_core::ParamMap) {
    for d in &def.params {
        if let (ParamKind::Number { min: 0.0, max: 100.0, .. }, Some(p)) = (&d.kind, params.get(d.key)) {
            let v = p.value.num();
            assert!(v == 0.0 || v > 1.0, "{id} sets {} to {v} of 100", d.key);
        }
    }
}

#[test]
fn looks_are_valid_effects() {
    for l in of(Kind::Look) {
        let mut e = project(1920, 1080);
        let track = e.project().active().tracks_of(TrackKind::Video).next().unwrap().id;
        let id = e.apply(Command::AddClip { track, clip: Box::new(NewClip::new(Content::Adjustment, 0)), placement: Default::default() }).unwrap().created[0];
        let stack = vv_library::look(&l.id).unwrap();
        assert!(!stack.is_empty());
        for (kind, params) in stack {
            in_percent(&l.id, registry::effect(&kind).unwrap(), &params);
            e.apply(Command::AddEffect { target: Target::Clip { id }, kind, params, index: None }).unwrap_or_else(|x| panic!("{}: {x}", l.id));
        }
        assert!(sound(&e));
    }
}

#[test]
fn luts_are_33_point_cubes() {
    let mut seen = HashSet::new();
    for l in of(Kind::Lut) {
        let text = vv_library::cube(&l.id).unwrap();
        let rows: Vec<Vec<f32>> =
            text.lines().filter(|r| r.starts_with(|c: char| c.is_ascii_digit())).map(|r| r.split(' ').map(|v| v.parse().unwrap()).collect()).collect();
        assert_eq!(rows.len(), 33 * 33 * 33, "{}", l.id);
        assert!(text.contains("LUT_3D_SIZE 33"));
        assert!(rows.iter().flatten().all(|v| (0.0..=1.0).contains(v)));
        // Brighter greys must not get darker, or skies band.
        let grey: Vec<f32> = (0..33).map(|i| rows[i * (1 + 33 + 33 * 33)].iter().sum()).collect();
        assert!(grey.windows(2).all(|w| w[1] >= w[0] - 1e-4), "{} is not even: {grey:?}", l.id);
        assert!(grey[32] - grey[0] > 1.6, "{} is nearly flat", l.id);
        // No sudden steps between neighbours.
        for i in 0..rows.len() - 1 {
            if i % 33 != 32 {
                let step = rows[i].iter().zip(&rows[i + 1]).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
                assert!(step < 0.16, "{} jumps by {step} at {i}", l.id);
            }
        }
        assert!(seen.insert(format!("{:?}", &rows[4000..4020])), "{} equals another", l.id);
    }
}

#[test]
fn motions_apply_again_and_again() {
    for m in of(Kind::Motion) {
        for len in [1, 6, 90] {
            let mut e = project(1920, 1080);
            let pic = add(&mut e, media("a.jpg", MediaKind::Image, 3000, 2000, 0.0));
            let track = e.project().active().tracks_of(TrackKind::Video).next().unwrap().id;
            let clip = NewClip {
                duration: Some(len),
                transform: [("position".to_string(), [40.0, -30.0].into()), ("scale".to_string(), [80.0, 80.0].into())].into(),
                ..NewClip::new(Content::Media { media: pic }, 0)
            };
            let id = e.apply(Command::AddClip { track, clip: Box::new(clip), placement: Default::default() }).unwrap().created[0];
            let mut last = None;
            for _ in 0..2 {
                let list = vv_library::motion(&m.id, &e.project().clone(), id).unwrap();
                assert!(!list.is_empty());
                for c in list {
                    e.apply(c).unwrap_or_else(|x| panic!("{} on {len} frames: {x}", m.id));
                }
                let now = e.project().find_clip(id).unwrap().2.transform.clone();
                if let Some(l) = &last {
                    assert_eq!(l, &now, "{} adds up when it is used twice", m.id);
                }
                last = Some(now);
            }
            assert!(sound(&e));
        }
    }
    assert!(vv_library::motion("motion/pop-in", &Project::new("x"), 99).is_none());
}

#[test]
fn transitions_apply_and_name_real_sounds() {
    for t in of(Kind::Transition) {
        let mut e = project(1920, 1080);
        let (kind, params, duration) = vv_library::transition(&t.id).unwrap();
        in_percent(&t.id, registry::transition(&kind).unwrap(), &params);
        let audio = kind == "crossfade";
        let m = add(&mut e, media("a.mov", MediaKind::Video, 1920, 1080, 30.0));
        let track = e.project().active().tracks_of(if audio { TrackKind::Audio } else { TrackKind::Video }).next().unwrap().id;
        let ids: Vec<Id> = [0, 90]
            .map(|start| {
                let c = NewClip { duration: Some(90), src_in: 5.0, ..NewClip::new(Content::Media { media: m }, start) };
                e.apply(Command::AddClip { track, clip: Box::new(c), placement: Default::default() }).unwrap().created[0]
            })
            .into();
        e.apply(Command::AddTransition { track, kind, left: Some(ids[0]), right: Some(ids[1]), duration, align: Default::default(), ease: None, params })
            .unwrap_or_else(|x| panic!("{}: {x}", t.id));
        assert!(sound(&e));
        if let Some(s) = vv_library::transition_sound(&t.id) {
            assert!(vv_library::asset(&s).is_some_and(|a| a.kind == Kind::Sound), "{} names {s}, which does not exist", t.id);
        }
    }
}

/// Media sets a template may meet: nothing, stills of any shape, clips that are too short, and sound with beats and words.
fn sets(e: &mut Editor) -> Vec<Vec<Id>> {
    let wide = add(e, media("wide.jpg", MediaKind::Image, 4000, 2250, 0.0));
    let tall = add(e, media("tall.jpg", MediaKind::Image, 1500, 2800, 0.0));
    let long = add(e, media("long.mov", MediaKind::Video, 3840, 2160, 95.3));
    let brief = add(e, media("brief.mov", MediaKind::Video, 1080, 1920, 0.7));
    let near = add(e, media("near.mov", MediaKind::Video, 1920, 1080, 2.31));
    let mut song = media("song.wav", MediaKind::Audio, 0, 0, 21.37);
    song.analysis = Some(Arc::new(Analysis { beats: (0..44).map(|i| 0.21 + i as f64 * 0.48).collect(), bpm: Some(125.0), ..Default::default() }));
    let word = |i: usize| Word { text: format!("word{i}"), start: 0.3 + i as f64 * 0.41, end: 0.6 + i as f64 * 0.41, confidence: 1.0, speaker: String::new() };
    song.transcript = Some(Arc::new(Transcript { language: "en".into(), words: (0..48).map(word).collect(), engine: "test".into() }));
    let song = add(e, song);
    vec![vec![], vec![wide], vec![tall, wide], vec![long], vec![brief, near, long, song], vec![song]]
}

/// Applies the commands of a template and checks that no clip lands on top of an earlier one.
fn build(e: &mut Editor, list: Vec<Command>, what: &str) {
    let clips =
        |e: &Editor| e.project().sequences.iter().flat_map(|s| s.clips().map(|(_, c)| (c.id, c.start, c.duration)).collect::<Vec<_>>()).collect::<Vec<_>>();
    for c in list {
        let text = format!("{c:?}");
        let before = matches!(c, Command::AddClip { .. }).then(|| clips(e));
        e.apply(c).unwrap_or_else(|x| panic!("{what}: {x} in {text}"));
        if let Some(before) = before {
            let after = clips(e);
            assert!(before.iter().all(|b| after.contains(b)), "{what}: a clip is cut by {text}");
        }
    }
}

#[test]
fn every_template_builds_everywhere() {
    for t in of(Kind::Template) {
        for (w, h) in SHAPES {
            for n in 0..6 {
                let mut e = project(w, h);
                let set = sets(&mut e).swap_remove(n);
                let before = e.project().sequences.len();
                let list = vv_library::template(&t.id, &e.project().clone(), &set, &[]).unwrap();
                build(&mut e, list, &format!("{} at {w}x{h} with set {n}", t.id));
                assert!(sound(&e), "{} at {w}x{h} with set {n}: {:?}", t.id, query::problems(e.project()));
                assert_eq!(e.project().sequences.len(), before + 1);
                let s = e.project().active();
                assert_ne!(s.id, e.project().sequences[0].id, "the new sequence opens");
                let seconds = s.settings.rate.seconds(s.duration());
                assert!(seconds > 5.0, "{} is {seconds} seconds long", t.id);
                assert!(s.tracks_of(TrackKind::Video).next().unwrap().clips.len() > 0);
                // The lowest track carries the picture without holes until the last title.
                if n == 0 {
                    assert!((seconds - t.seconds.unwrap()).abs() < 9.0, "{} says {:?} and is {seconds}", t.id, t.seconds);
                }
            }
        }
    }
}

#[test]
fn template_texts_can_be_changed() {
    for t in of(Kind::Template) {
        let mut e = project(1080, 1080);
        let values: Vec<_> = vv_library::fields(&t.id)
            .into_iter()
            .map(|f| (f.0, if f.2.starts_with('#') { "#336699".into() } else { "Eins\nZwei: drei / vier\nSieben, acht\nNeun\nZehn\nElf".to_string() }))
            .collect();
        let list = vv_library::template(&t.id, &e.project().clone(), &[], &values).unwrap();
        build(&mut e, list, &t.id);
        assert!(sound(&e));
        for (key, value) in &values {
            let one = vec![(key.clone(), String::new())];
            assert!(vv_library::template(&t.id, e.project(), &[], &one).is_some(), "{} without {key} ({value})", t.id);
        }
    }
}

#[test]
fn files_are_written_once() {
    let dir = std::env::temp_dir().join(format!("vv-library-test-{}", std::process::id()));
    let head = |p: &std::path::Path, n: usize| std::fs::read(p).unwrap()[..n].to_vec();
    let packed = vv_library::write("sound/whoosh-soft", &dir);
    let first = of(Kind::Sound).find(|a| a.credit.author == "Wyzowl").unwrap();
    let p = vv_library::write(&first.id, &dir).unwrap();
    assert_eq!((p.extension().unwrap().to_str().unwrap(), head(&p, 4)), ("opus", b"OggS".to_vec()));
    assert!(packed.is_ok());
    let made = of(Kind::Sound).find(|a| a.credit.author != "Wyzowl").unwrap();
    let p = vv_library::write(&made.id, &dir).unwrap();
    assert_eq!((p.extension().unwrap().to_str().unwrap(), head(&p, 4)), ("wav", b"RIFF".to_vec()));
    let size = p.metadata().unwrap().len() as f64;
    assert!((size / 192_000.0 - made.seconds.unwrap()).abs() < 0.1, "{size} bytes for {:?} seconds", made.seconds);
    let time = p.metadata().unwrap().modified().unwrap();
    assert_eq!(vv_library::write(&made.id, &dir).unwrap().metadata().unwrap().modified().unwrap(), time, "a second write uses the file that is there");
    let lut = vv_library::write("lut/teal-orange", &dir).unwrap();
    assert!(std::fs::read_to_string(&lut).unwrap().starts_with("TITLE"));
    for bad in ["sound/none", "look/noir", "", "music/../x", "lut/none"] {
        assert!(vv_library::write(bad, &dir).is_err(), "{bad}");
    }
    assert!(std::fs::read_dir(&dir).unwrap().all(|f| !f.unwrap().file_name().to_string_lossy().ends_with(".part")));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn packed_sounds_are_whole() {
    let dir = std::env::temp_dir().join(format!("vv-library-pack-{}", std::process::id()));
    for a in of(Kind::Sound).filter(|a| a.credit.author == "Wyzowl") {
        let b = std::fs::read(vv_library::write(&a.id, &dir).unwrap()).unwrap();
        assert!(b.starts_with(b"OggS") && b[28..].starts_with(b"OpusHead"), "{}", a.id);
        // The last page holds the end of the sound, counted at 48000 a second.
        let last = b.windows(4).rposition(|w| w == b"OggS").unwrap();
        let end = u64::from_le_bytes(b[last + 6..last + 14].try_into().unwrap()) as f64 / 48_000.0;
        assert!((end - a.seconds.unwrap()).abs() < 0.1, "{} is {end}, not {:?}", a.id, a.seconds);
        assert!(vv_library::about(&a.id).is_some_and(|t| t.len() > 10));
    }
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(vv_library::PACK_LICENSE.contains("CC0"));
}

#[test]
fn a_piece_of_music_is_written() {
    let dir = std::env::temp_dir().join(format!("vv-library-music-{}", std::process::id()));
    let a = of(Kind::Music).min_by(|a, b| a.seconds.unwrap().total_cmp(&b.seconds.unwrap())).unwrap();
    let p = vv_library::write(&a.id, &dir).unwrap();
    let size = p.metadata().unwrap().len() as f64;
    assert!((size / 192_000.0 - a.seconds.unwrap()).abs() < 0.01);
    assert!(vv_library::music_spec(&a.id).is_some());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn search_finds_what_people_mean() {
    let first = |k, q| vv_library::search(k, q).first().map_or("nothing", |a| a.id.as_str());
    let ids = |k, q: &str| vv_library::search(k, q).into_iter().map(|a| a.id.clone()).collect::<Vec<_>>();
    assert!(first(Some(Kind::Sound), "soft whoosh").contains("whoosh"));
    assert!(first(Some(Kind::Sound), "swoosh").contains("oosh"));
    assert!(first(Some(Kind::Sound), "wooshes").contains("whoosh"));
    assert!(ids(Some(Kind::Sound), "explosion").len() > 2);
    assert!(first(Some(Kind::Title), "lower thirds").contains("lower-third"));
    assert_eq!(first(Some(Kind::Look), "black and white detective"), "look/noir");
    assert_eq!(first(None, "motion/slow-push-in"), "motion/slow-push-in");
    assert!(ids(Some(Kind::Music), "happy").iter().take(5).any(|i| {
        ["music/open-windows", "music/brand-new-day", "music/run-the-hill", "music/bicycle-bell", "music/golden-mile", "music/paper-boats"]
            .contains(&i.as_str())
    }));
    assert!(first(Some(Kind::Template), "podcast").contains("podcast"));
    assert!(first(Some(Kind::Transition), "whip pan").contains("whip"));
    assert!(ids(None, "coutdown").iter().take(3).all(|i| i.contains("countdown")));
    assert_eq!(vv_library::search(Some(Kind::Lut), "").len(), of(Kind::Lut).count());
    assert_eq!(vv_library::search(None, " ").len(), assets().len());
    assert!(vv_library::search(None, "qqqqzzzz").is_empty());
    assert!(vv_library::search(Some(Kind::Title), "news").iter().all(|a| a.kind == Kind::Title));
}
