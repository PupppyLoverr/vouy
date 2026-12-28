//! The places a demo opens at, `--demo-ui --state NAME`: each picture of `docs/design` has one, each builds its film
//! with the real commands, and each step that asks something of the film finds it.
//!
//! This runs without a window. What needs one is the rest of a step: moving the playhead, selecting, and running
//! the commands that open a side, a list or a tool. That part is looked at under a virtual screen, where a place
//! prints `state NAME: X is not there yet` for each step the window cannot take and `state NAME: ready` at the end.
//! The last test here says which commands those are today, as far as the list of commands tells.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex};

use vv_core::Project;
use vv_core::model::{Content, MediaKind, TrackKind, TrackRole};
use vv_desktop::demo::{self, Act, Film, Found, STATES};
use vv_engine::{Folders, Session};

/// A film of the demo, built once for all tests.
fn film(film: Film) -> Arc<Project> {
    static BUILT: Mutex<Option<HashMap<Film, Arc<Project>>>> = Mutex::new(None);
    let mut built = BUILT.lock().unwrap_or_else(|e| e.into_inner());
    let built = built.get_or_insert_with(HashMap::new);
    if let Some(p) = built.get(&film) {
        return p.clone();
    }
    let dir = std::env::temp_dir().join(format!("vv-states-{}-{film:?}", std::process::id()));
    let session = Session::new(Folders::inside(&dir));
    demo::film(&session, film, None, &dir).unwrap_or_else(|e| panic!("{film:?} was not built: {e}"));
    let project = session.project();
    // The waves of the sound are still being drawn. One that is on its way would be written after the folder is gone.
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while project.media.iter().any(|m| m.info.has_audio && session.peaks(m.id).is_none()) && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    drop(session);
    std::fs::remove_dir_all(&dir).ok();
    built.insert(film, project.clone());
    project
}

fn groups(p: &Project) -> Vec<(TrackRole, usize)> {
    p.active().groups().into_iter().map(|(role, tracks)| (role, tracks.len())).collect()
}

fn pictures(p: &Project) -> usize {
    p.media.iter().filter(|m| m.kind != MediaKind::Audio).count()
}

fn frame(p: &Project, time: &str) -> i64 {
    p.active().settings.rate.parse_timecode(time).unwrap()
}

/// The clip of this name on a picture track at a time.
fn clip_at<'a>(p: &'a Project, name: &str, time: &str) -> &'a vv_core::model::Clip {
    let at = frame(p, time);
    p.active().clips().find(|(t, c)| t.kind != TrackKind::Audio && c.name == name && c.contains(at)).map(|(_, c)| &**c).unwrap_or_else(|| panic!("no {name} at {time}"))
}

/// The text of a caption.
fn said(caption: &vv_core::model::Clip) -> String {
    caption.params.get("text").map(|p| p.value.text()).unwrap_or_default()
}

#[test]
fn every_picture_of_the_design_has_a_place() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/design");
    let pictures: BTreeSet<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|f| f.ok().map(|f| f.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "jpg"))
        .map(|p| p.file_stem().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(pictures.len(), 30, "the design has 30 pictures");
    let old = ["edit", "colour", "sound", "motion", "deliver"];
    // The page of every shared control has no picture either.
    let places: BTreeSet<String> = demo::names().filter(|n| !old.contains(n) && *n != "controls").map(String::from).collect();
    let missing: Vec<&String> = pictures.difference(&places).collect();
    assert!(missing.is_empty(), "pictures of docs/design without a place in demo::STATES: {missing:?}");
    let gone: Vec<&String> = places.difference(&pictures).collect();
    assert!(gone.is_empty(), "places in demo::STATES without a picture in docs/design: {gone:?}");
    for name in old {
        assert!(demo::state(name).is_some(), "the place {name} of version 0.1.0 is gone");
    }
    assert!(demo::state("controls").is_some(), "the place of every shared control is gone");
}

#[test]
fn every_place_builds_its_film_and_finds_its_steps() {
    for place in STATES {
        if place.film == Film::None {
            assert!(place.acts.is_empty(), "{}: the start page has no film to step through", place.name);
            continue;
        }
        let project = film(place.film);
        let mut playhead = 0;
        for act in place.acts {
            match act.find(&project, playhead) {
                Ok(Found::Frame(f)) => playhead = f,
                Ok(Found::Clip(id)) => assert!(project.find_clip(id).is_some(), "{}", place.name),
                Ok(Found::File(id)) => assert!(project.media(id).is_some(), "{}", place.name),
                Ok(Found::Nothing) => assert!(!matches!(act, Act::At(_) | Act::Clip(_) | Act::Sound(_) | Act::Caption | Act::File(_)), "{}", place.name),
                Err(e) => panic!("{}: {e}", place.name),
            }
        }
    }
}

#[test]
fn a_place_selects_what_its_picture_shows() {
    let find = |place: &str, nth: usize, playhead: &str| {
        let s = demo::state(place).unwrap();
        let p = film(s.film);
        let at = frame(&p, playhead);
        (s.acts[nth].find(&p, at).unwrap(), p)
    };
    // 01: the clip under the playhead, not another of that name.
    let (found, p) = find("01-editing-trim", 1, "00:12:42:09");
    assert_eq!(found, Found::Clip(clip_at(&p, "Osprey, turn", "00:12:42:09").id));
    // 18: the voice and not the caption that says the same.
    let (found, p) = find("18-sound", 1, "00:02:29:07");
    let Found::Clip(id) = found else { panic!("no clip") };
    let (_, track, clip) = p.find_clip(id).unwrap();
    assert_eq!((track.kind, track.name.as_str(), clip.name.as_str()), (TrackKind::Audio, "Narration", "The bird that ate the fish."));
    // 20: the title and not the music of the same name.
    let (found, p) = find("20-movement", 1, "00:02:07:16");
    let Found::Clip(id) = found else { panic!("no clip") };
    let (_, track, clip) = p.find_clip(id).unwrap();
    assert_eq!(track.group(), TrackRole::Title);
    assert_eq!(p.layer_count(clip), 2, "the card Wing is one clip with two layers");
    assert_eq!(clip.transform.get("opacity").map(|o| o.keys.len()), Some(4), "and it moves");
    let at = frame(&p, "00:02:07:16");
    let here: Vec<&str> = p.active().clips().filter(|(t, c)| t.kind == TrackKind::Video && c.contains(at) && c.duration < 300).map(|(_, c)| c.name.as_str()).collect();
    assert_eq!(here, ["Wren", "Wing, out of focus", "Wing"], "what picture 20 lists, from the lowest track up");
    // 22 and 06: a caption.
    let (found, p) = find("22-words", 1, "00:01:38:19");
    let Found::Clip(id) = found else { panic!("no clip") };
    assert_eq!(said(p.find_clip(id).unwrap().2), "A leaf is a small machine that eats light.");
    let (found, p) = find("06-tall-film", 1, "00:00:01:03");
    let Found::Clip(id) = found else { panic!("no clip") };
    assert_eq!(said(p.find_clip(id).unwrap().2), "You have never seen the sun as it is.");
    // 15: a file of the footage.
    let (found, p) = find("15-ai-paused-note", 1, "00:19:47:00");
    let Found::File(id) = found else { panic!("no file") };
    assert_eq!(p.media(id).unwrap().name, "Dune, wide");
}

#[test]
fn borrowed_light_is_the_film_of_the_pictures() {
    let p = film(Film::Borrowed);
    let s = p.active();
    assert_eq!((p.name.as_str(), s.settings.width, s.settings.height, s.settings.rate.fps()), ("Borrowed light", 1920, 1080, 24.));
    assert_eq!(s.settings.rate.timecode(s.duration()), "00:24:06:00");
    assert_eq!(s.chapters.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Light", "Water", "Leaf", "Wing", "Stone", "Sand", "Night"]);
    assert_eq!(s.scenes.len(), 40);
    assert_eq!(s.scenes.last().map(|s| s.end()), Some(s.duration()), "the scenes cover the film");
    assert_eq!(s.tracks.len(), 30);
    use TrackRole::*;
    assert_eq!(groups(&p), [(Caption, 2), (Title, 5), (Look, 3), (Picture, 6), (Voice, 2), (Music, 3), (Sound, 9)]);
    assert_eq!(pictures(&p), 64, "the footage");

    let scene = |n: usize| &s.scenes[n - 1];
    let time = |f: i64| s.settings.rate.timecode(f);
    assert_eq!((scene(21).name.as_str(), time(scene(21).start), time(scene(21).end())), ("Osprey", "00:12:28:00".into(), "00:13:04:00".into()));
    assert_eq!((scene(33).name.as_str(), time(scene(33).start), time(scene(33).end())), ("Walkers", "00:19:42:00".into(), "00:20:23:00".into()));
    assert_eq!(s.chapter_of(scene(21)).map(|c| c.name.as_str()), Some("Wing"));
    assert_eq!(s.chapter_of(scene(33)).map(|c| c.name.as_str()), Some("Sand"));
    assert!(!scene(21).note.is_empty());

    // The main picture is the top row of its group and has no gap.
    let (_, rows) = s.groups().into_iter().find(|g| g.0 == Picture).unwrap();
    let names: Vec<&str> = rows.iter().map(|i| s.tracks[*i].name.as_str()).collect();
    assert_eq!(names[..4], ["Main", "Second camera", "Maps, drawings", "Archive"]);
    let main = &s.tracks[rows[0]];
    assert_eq!(main.clips.first().map(|c| c.start), Some(0));
    assert!(main.clips.windows(2).all(|w| w[0].end() == w[1].start), "a gap in the main picture");
    assert_eq!(main.clips.last().map(|c| c.end()), Some(s.duration()));

    // The clip of picture 01: in 00:12:35:12, out 00:12:42:09, 6:22 long, from osprey-0412.mov.
    let turn = clip_at(&p, "Osprey, turn", "00:12:42:09");
    assert_eq!((time(turn.start), time(turn.end() - 1), turn.duration), ("00:12:35:12".into(), "00:12:42:09".into(), 6 * 24 + 22));
    let Content::Media { media } = turn.content else { panic!("not footage") };
    let file = p.media(media).unwrap();
    assert!(file.path.ends_with("osprey-0412.mov") && file.name == "Osprey, turn" && (file.info.duration - 22.).abs() < 0.2, "{} {}", file.path, file.info.duration);
    assert_eq!(clip_at(&p, "Spices, bowl", "00:20:29:12").duration, 8 * 24);

    // A title is one clip, and what is said is there as captions and as a voice.
    let name = clip_at(&p, "Osprey", "00:12:31:00");
    assert!(p.title_of(name).is_some() && p.layer_count(name) == 2);
    assert_eq!(clip_at(&p, "Warm film", "00:12:40:00").content, Content::Adjustment);
    let captions: Vec<usize> = s.tracks_of(TrackKind::Caption).map(|t| t.clips.len()).collect();
    assert_eq!(captions, [38, 11]);
    let voice = s.tracks.iter().find(|t| t.name == "Narration").unwrap();
    assert_eq!(voice.clips.len(), 38);
    assert!(voice.clip_at(frame(&p, "00:12:34:00")).is_some_and(|c| c.name == "The bird that"));
    assert_eq!(s.markers.len(), 6);
    assert!(s.markers.iter().all(|m| !m.note.is_empty()));
}

#[test]
fn the_ai_has_put_in_five_of_its_nine_clips() {
    let (whole, work) = (film(Film::Borrowed), film(Film::BorrowedAtWork));
    let in_scene = |p: &Project, track: &str| {
        let s = p.active();
        let scene = &s.scenes[32];
        s.tracks.iter().find(|t| t.name == track).unwrap().clips.iter().filter(|c| c.start >= scene.start && c.start < scene.end()).map(|c| c.name.clone()).collect::<Vec<_>>()
    };
    assert_eq!(in_scene(&whole, "Main").len(), 9);
    assert_eq!(in_scene(&work, "Main"), ["Dune, wide", "Walkers, close", "Dry river", "Slope, shadow", "Walkers, far"]);
    assert_eq!(in_scene(&whole, "Scene looks"), ["Dry gold"]);
    assert!(in_scene(&work, "Scene looks").is_empty(), "the colour is a later step of the AI");
    assert_eq!(in_scene(&work, "Narration"), ["You carry it", "And at the bottom"]);
    assert_eq!(groups(&work), groups(&whole));
    assert_eq!(work.active().settings.rate.timecode(work.active().duration()), "00:24:06:00");
}

#[test]
fn eight_minutes_is_the_sample_film_of_the_pictures() {
    let p = film(Film::Eight);
    let s = p.active();
    assert_eq!((p.name.as_str(), s.settings.width, s.settings.height), ("Eight minutes", 1920, 1080));
    assert_eq!(s.settings.rate.timecode(s.duration()), "00:05:02:14");
    assert_eq!(s.chapters.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Space", "Water", "Leaf", "Wing", "Stone", "Sand", "Night", "Morning"]);
    assert_eq!(s.scenes.len(), 30);
    assert_eq!(s.tracks.len(), 26);
    use TrackRole::*;
    assert_eq!(groups(&p), [(Caption, 1), (Title, 6), (Look, 5), (Picture, 8), (Voice, 1), (Music, 2), (Sound, 3)]);
    assert_eq!(p.media.iter().filter(|m| m.kind == MediaKind::Image).count(), 30);
    assert_eq!(pictures(&p), 30);
    assert_eq!(s.tracks_of(TrackKind::Caption).map(|t| t.clips.len()).collect::<Vec<_>>(), [37]);

    let yard = clip_at(&p, "Courtyard", "00:03:00:21");
    assert_eq!((yard.duration, yard.effects.len()), (187, 3));
    let Content::Media { media } = yard.content else { panic!("not footage") };
    assert_eq!(p.media(media).unwrap().name, "courtyard-0481");
    let osprey = clip_at(&p, "Osprey", "00:02:31:02");
    assert_eq!(osprey.masks.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Bird", "Branch"]);
    assert!(clip_at(&p, "Colosseum", "00:02:51:20").effects.len() == 1);
    assert!(matches!(clip_at(&p, "The dune", "00:03:36:05").content, Content::Media { .. }));

    let cameras = film(Film::EightCameras);
    assert_eq!(pictures(&cameras), 33);
    let dune = clip_at(&cameras, "The dune", "00:03:36:05");
    let Content::Multicam { multicam, angle: 0 } = dune.content else { panic!("the dune has one camera") };
    assert_eq!(cameras.multicam(multicam).unwrap().angles.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["Wide", "Ridge", "Walkers", "Sand"]);
    assert_eq!(dune.duration, 254, "10.6 seconds");
}

#[test]
fn the_small_films_are_as_their_pictures() {
    let p = film(Film::Tall);
    let s = p.active();
    assert_eq!((p.name.as_str(), s.settings.width, s.settings.height, s.settings.rate.fps()), ("Three facts about light", 1080, 1920, 60.));
    assert_eq!(s.duration(), 28 * 60);
    use TrackRole::*;
    assert_eq!(groups(&p), [(Caption, 1), (Title, 12), (Picture, 2), (Sound, 5)]);
    assert_eq!(pictures(&p), 8);
    let first = s.tracks_of(TrackKind::Caption).next().unwrap().clips[0].clone();
    assert_eq!((s.settings.rate.timecode(first.start), s.settings.rate.timecode(first.end())), ("00:00:00:12".into(), "00:00:02:54".into()));

    let p = film(Film::Empty);
    assert_eq!(p.active().clips().count(), 0);
    assert!(p.media.is_empty());

    let p = film(Film::Harbour);
    assert_eq!(p.name, "Harbour film");
    assert!(p.active().clips().count() > 20 && p.media.len() == 10);
}

#[test]
fn the_made_up_ais_work_in_this_film() {
    for place in STATES {
        for act in place.acts {
            let Act::Ai(name) = act else { continue };
            let p = film(place.film);
            assert!(vv_desktop::ai_state::fits(p.active()), "{}: the film has other scenes than the made-up AIs know", place.name);
            let view = vv_desktop::ai_state::fixture_in(name, p.active()).unwrap_or_else(|| panic!("{}: no made-up AI is called {name}", place.name));
            assert_eq!(view.agents.is_empty(), *name == "nobody", "{}: who edits in {name}", place.name);
            assert_eq!(view.faults(p.active()), Vec::<String>::new(), "{}: {name}", place.name);
        }
    }
}

/// Says which steps the window cannot take yet, as far as the list of commands tells. A list or a tool that no
/// region has registered and a made-up AI are found in the window only.
#[test]
fn the_steps_name_commands_or_say_what_is_missing() {
    let mut r = vv_desktop::registry::Registry::default();
    vv_desktop::register(&mut r);
    let all: Vec<vv_desktop::commands::CommandDef> = vv_desktop::commands::built_in().into_iter().chain(r.commands()).collect();
    let mut missing = BTreeSet::new();
    for place in STATES {
        for act in place.acts {
            let names: &[&str] = match act {
                Act::Do(names) | Act::Turn(names, _) | Act::Tool(_, names) => names,
                _ => continue,
            };
            assert!(!names.is_empty(), "{}: a step names no command", place.name);
            if demo::pick(names, &all).is_none() {
                missing.insert(names[0]);
            }
        }
    }
    println!("commands that are not there yet: {missing:?}");
    // The places of version 0.1.0 keep working.
    for old in ["edit", "colour", "sound", "motion", "deliver"] {
        for act in demo::state(old).unwrap().acts {
            let (Act::Do(names) | Act::Tool(_, names)) = act else { panic!("{old} has another kind of step") };
            assert!(demo::pick(names, &all).is_some(), "{old} opens nothing: none of {names:?} is a command");
        }
    }
}
