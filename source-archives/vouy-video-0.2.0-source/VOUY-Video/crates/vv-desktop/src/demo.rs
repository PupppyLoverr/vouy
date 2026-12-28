//! `--demo-ui`: films that fill every part of the window, to judge the look and to test by hand, and the named
//! places a film can open at: `--demo-ui --state NAME`. There is one place for each picture of `docs/design`.
//! Pictures and sounds are made by `media`, or come from a folder named after the flag.

mod borrowed;
mod eight;
pub mod media;
mod small;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{AnyWindowHandle, App, Context, Window};
use serde_json::{Value as Json, json};
use vv_core::edit::{CaptionLine, MediaPatch, NewClip, Placement, TitleLayer};
use vv_core::model::{Chapter, Content, MediaKind, Scene, TrackKind, TrackRole};
use vv_core::{Command, Id, Project, Rate};
use vv_engine::Session;

use crate::script::{Script, begin, params};
use crate::state::{AppState, Page, app, transport};
use crate::{commands, registry};

/// The films of the demo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Film {
    /// The small film of version 0.1.0, made from eight drawn pictures or from a folder of your own.
    Harbour,
    /// "Borrowed light", the film of pictures 01 to 16: 24:06, 7 chapters, 40 scenes, 30 tracks.
    Borrowed,
    /// The same while an AI edits scene 33: five of its nine clips are in.
    BorrowedAtWork,
    /// "Eight minutes", the sample film of pictures 17 to 30: 5:02, 8 chapters, 26 tracks.
    Eight,
    /// The same with four cameras on the dune.
    EightCameras,
    /// "Three facts about light", taller than wide.
    Tall,
    /// A film with nothing in it.
    Empty,
    /// No film: the start page.
    None,
}

/// One step on the way to a place. A step that the window cannot take yet says so and the next one is taken.
#[derive(Clone, Copy)]
pub enum Act {
    /// The playhead goes to this timecode.
    At(&'static str),
    /// Selects the clip of this name on a picture track under the playhead, or else the nearest one of this name.
    Clip(&'static str),
    /// The same on a sound track.
    Sound(&'static str),
    /// Selects the caption under the playhead.
    Caption,
    /// Selects a file of the footage by its name.
    File(&'static str),
    /// Opens a list of the left side: its id in the registry.
    List(&'static str),
    /// Opens a tool: its id in the registry, then ids or names of commands to try when no such tool is registered.
    Tool(&'static str, &'static [&'static str]),
    /// Runs the first command that exists. Each entry is the name of a command as section 10.4 of the design rules
    /// has it, or the id of a command of version 0.1.0 that does nearly the same until that one is there.
    Do(&'static [&'static str]),
    /// Like `Do` for a command that turns something on and off: it runs only when that is not as wanted yet.
    Turn(&'static [&'static str], bool),
    /// The made-up AI of this name, as `ai_state` has it.
    Ai(&'static str),
    /// Zooms the timeline in this many times, around the playhead.
    Closer(u8),
    /// Holds the end of this clip in the hand, dragged by so many frames, with the rest following.
    Trim(&'static str, i64),
    /// Something no command reaches yet. It is only said.
    Later(&'static str),
}

/// A place a demo can open at.
#[derive(Clone, Copy)]
pub struct State {
    pub name: &'static str,
    pub film: Film,
    pub acts: &'static [Act],
}

const LEFT_CLOSED: Act = Act::Turn(&["Open or close the left side"], false);
const RIGHT_CLOSED: Act = Act::Turn(&["Open or close the right side"], false);
/// About a minute of the film across the timeline, as the pictures have it.
const NEAR: Act = Act::Closer(7);
const OSPREY: [Act; 4] = [Act::At("00:12:39:12"), Act::Clip("Osprey, turn"), Act::List("footage"), NEAR];
const AT_WORK: [Act; 6] = [Act::At("00:20:29:12"), Act::Clip("Spices, bowl"), Act::List("footage"), Act::Ai("edits scene 33"), Act::Do(&["Show the steps"]), NEAR];

/// Every place, and nothing else lists them. The first five are those of version 0.1.0. The others are named after
/// the pictures in `docs/design`; `tests/states.rs` fails when a picture has none. A picture in a small window or in
/// the light colours has a place of its own with the same steps: start it with `--window` and `--light`.
pub const STATES: &[State] = &[
    State { name: "edit", film: Film::Harbour, acts: &[Act::Do(&["workspace.edit", "Back to the timeline"])] },
    State { name: "colour", film: Film::Harbour, acts: &[Act::Tool("colour", &["workspace.colour", "Colour"])] },
    State { name: "sound", film: Film::Harbour, acts: &[Act::Tool("sound", &["workspace.sound", "Sound"])] },
    State { name: "motion", film: Film::Harbour, acts: &[Act::Tool("movement", &["workspace.motion", "Movement"])] },
    State { name: "deliver", film: Film::Harbour, acts: &[Act::Tool("export", &["workspace.deliver", "Export, the view"])] },
    State { name: "controls", film: Film::Empty, acts: &[Act::Do(&["ui.gallery"])] },
    State { name: "01-editing-trim", film: Film::Borrowed, acts: &TRIM },
    State { name: "02-editing-trim-1280x800", film: Film::Borrowed, acts: &TRIM },
    State { name: "03-editing-trim-light", film: Film::Borrowed, acts: &TRIM },
    State { name: "04-sides-closed", film: Film::Borrowed, acts: &[OSPREY[0], OSPREY[1], LEFT_CLOSED, RIGHT_CLOSED, NEAR] },
    State { name: "05-thirty-tracks", film: Film::Borrowed, acts: &[OSPREY[0], OSPREY[1], OSPREY[2], NEAR, Act::Do(&["Fold all groups"]), Act::Do(&["Open the group"])] },
    State { name: "06-tall-film", film: Film::Tall, acts: &[Act::At("00:00:01:03"), Act::Caption, Act::List("footage")] },
    State { name: "07-first-minute", film: Film::Empty, acts: &[] },
    State { name: "08-start-page", film: Film::None, acts: &[] },
    State { name: "09-left-side-lists", film: Film::Borrowed, acts: &OSPREY },
    State { name: "10-whole-film", film: Film::Borrowed, acts: &[Act::At("00:12:42:09"), Act::Do(&["The whole film"])] },
    State {
        name: "11-hand-over",
        film: Film::Borrowed,
        acts: &[OSPREY[0], OSPREY[1], OSPREY[2], NEAR, Act::Ai("nobody"), Act::Do(&["Hand over, or take back"]), Act::Later("the request typed into the hand-over sheet")],
    },
    State { name: "12-ai-edits-scene", film: Film::BorrowedAtWork, acts: &AT_WORK },
    State { name: "13-ai-edits-scene-1280x800", film: Film::BorrowedAtWork, acts: &AT_WORK },
    State { name: "14-ai-edits-scene-light", film: Film::BorrowedAtWork, acts: &AT_WORK },
    State {
        name: "15-ai-paused-note",
        film: Film::BorrowedAtWork,
        acts: &[Act::At("00:19:47:00"), Act::File("Dune, wide"), Act::List("footage"), Act::Ai("paused with a note"), NEAR, Act::Do(&["Show the steps"]), Act::Do(&["Note at this frame"])],
    },
    State { name: "16-since", film: Film::Borrowed, acts: &[Act::At("00:12:12:00"), Act::Ai("done, with since"), Act::Do(&["Since"])] },
    State { name: "17-colour", film: Film::Eight, acts: &[Act::At("00:02:51:20"), Act::Clip("Colosseum"), Act::List("looks"), Act::Tool("colour", &["Colour", "workspace.colour"]), Act::Turn(&["Split"], true)] },
    State { name: "18-sound", film: Film::Eight, acts: &SOUND },
    State { name: "19-sound-1280x800", film: Film::Eight, acts: &SOUND },
    State { name: "20-movement", film: Film::Eight, acts: &MOVEMENT },
    State { name: "21-movement-1280x800", film: Film::Eight, acts: &MOVEMENT },
    State { name: "22-words", film: Film::Eight, acts: &[Act::At("00:01:38:19"), Act::Caption, Act::List("captions"), Act::Tool("words", &["Words", "captions.show"]), Act::Later("the word light typed into the search of Words")] },
    State { name: "23-masks-and-tracking", film: Film::Eight, acts: &[Act::At("00:02:31:02"), Act::Clip("Osprey"), Act::List("footage"), Act::Tool("masks", &["Masks and tracking"])] },
    State { name: "24-all-settings", film: Film::Eight, acts: &[Act::At("00:03:00:21"), Act::Clip("Courtyard"), Act::List("effects"), Act::Tool("settings", &["All settings"])] },
    State {
        name: "25-all-settings-graph",
        film: Film::Eight,
        acts: &[Act::At("00:03:00:21"), Act::Clip("Courtyard"), Act::List("effects"), Act::Tool("effects", &["Effects"]), Act::Do(&["Turn the row into a graph", "nodes.make"])],
    },
    State { name: "26-cameras", film: Film::EightCameras, acts: &CAMERAS },
    State { name: "27-export", film: Film::Eight, acts: &EXPORT },
    State { name: "28-export-1280x800", film: Film::Eight, acts: &EXPORT },
    State { name: "29-settings", film: Film::Eight, acts: &[Act::Do(&["Settings", "app.settings"])] },
    State { name: "30-library", film: Film::Eight, acts: &[LEFT_CLOSED, Act::Do(&["Library", "library.show"])] },
];

const TRIM: [Act; 5] = [Act::At("00:12:42:09"), Act::Clip("Osprey, turn"), Act::List("footage"), NEAR, Act::Trim("Osprey, turn", 18)];
const SOUND: [Act; 4] = [Act::At("00:02:29:07"), Act::Sound("The bird that ate the fish."), Act::List("sound"), Act::Tool("sound", &["Sound", "workspace.sound"])];
const MOVEMENT: [Act; 5] =
    [Act::At("00:02:07:16"), Act::Clip("Wing"), Act::List("effects"), Act::Tool("movement", &["Movement", "workspace.motion"]), Act::Turn(&["Rows or curves", "keys.graph"], true)];
const CAMERAS: [Act; 12] = [
    Act::At("00:03:36:05"),
    Act::Clip("The dune"),
    Act::List("footage"),
    Act::Tool("cameras", &["Cameras"]),
    Act::Do(&["angle.change_3"]),
    Act::At("00:03:31:09"),
    Act::Do(&["angle.2"]),
    Act::At("00:03:33:16"),
    Act::Do(&["angle.4"]),
    Act::At("00:03:35:02"),
    Act::Do(&["angle.1"]),
    Act::At("00:03:36:05"),
];
const EXPORT: [Act; 3] = [Act::At("00:00:51:05"), Act::List("footage"), Act::Tool("export", &["Export, the view", "workspace.deliver"])];

/// The place of this name.
pub fn state(name: &str) -> Option<&'static State> {
    STATES.iter().find(|s| s.name == name)
}

pub fn names() -> impl Iterator<Item = &'static str> {
    STATES.iter().map(|s| s.name)
}

/// Fills the session with the film of a place, or with the small film when no place is named. Takes a few seconds
/// the first time, so it belongs on another thread.
pub fn build(session: &Session, place: Option<&State>, footage: Option<&Path>, scratch: &Path) -> Result<(), String> {
    film(session, place.map_or(Film::Harbour, |p| p.film), footage, scratch)
}

/// Fills the session with one of the films. Files that have to be made go into `media::folder`, those of a small
/// film from a folder of your own stay where they are.
pub fn film(session: &Session, film: Film, footage: Option<&Path>, scratch: &Path) -> Result<(), String> {
    // Drawn pictures and made sounds hold nothing worth finding.
    session.set_auto_analyse(false);
    match film {
        Film::Harbour => small::harbour(session, footage, scratch),
        Film::Borrowed => borrowed::build(session, false),
        Film::BorrowedAtWork => borrowed::build(session, true),
        Film::Eight => eight::build(session, false),
        Film::EightCameras => eight::build(session, true),
        Film::Tall => small::tall(session),
        Film::Empty => {
            begin(session, "Untitled film", 1920, 1080, Rate::new(24, 1));
            Ok(())
        }
        Film::None => Ok(()),
    }
}

/// The tracks of the film with thousands of clips: as many as "Borrowed light" has, in all seven groups.
const HEAVY: [(TrackRole, usize); 7] = [
    (TrackRole::Picture, 6),
    (TrackRole::Look, 3),
    (TrackRole::Title, 5),
    (TrackRole::Caption, 2),
    (TrackRole::Voice, 2),
    (TrackRole::Music, 3),
    (TrackRole::Sound, 9),
];

/// Thousands of clips on 30 tracks, to measure how fast the timeline draws.
pub fn heavy(session: &Session, clips: i64) -> Result<(), String> {
    session.set_auto_analyse(false);
    let mut m = Making::new(session, "Heavy project", (1920, 1080), Rate::new(24, 1), &borrowed::files()?)?;
    let (mut films, mut sounds) = (vec![], vec![]);
    for f in &m.s.project.media {
        match f.kind {
            MediaKind::Video => films.push((f.id, f.info.duration)),
            MediaKind::Audio => sounds.push((f.id, f.info.duration)),
            _ => {}
        }
    }
    let mut tracks = vec![];
    for (role, count) in HEAVY {
        for i in 0..count {
            tracks.push((role, m.lane(role, &format!("{} {}", role.name(), i + 1))?));
        }
    }
    m.tidy()?;
    // The clips are only listed here and made in one go at the end, which is much quicker than one by one.
    let mut lines: HashMap<Id, Vec<CaptionLine>> = HashMap::new();
    for i in 0..clips {
        let (role, track) = tracks[(i % 30) as usize];
        // Pictures and music follow each other without a gap. Everything else has air around it.
        let (start, whole) = (i / 30 * 200, matches!(role, TrackRole::Picture | TrackRole::Music | TrackRole::Look));
        let frames = if whole { 200 } else { 60 + i % 90 };
        let name = format!("{} {}", role.name(), i / 30 + 1);
        let of = |list: &[(Id, f64)]| list.get(i as usize % list.len().max(1)).copied().ok_or("The demo has no files.");
        let c = match role {
            TrackRole::Caption => {
                lines.entry(track).or_default().push(CaptionLine { start, duration: frames, text: format!("The light of day {}", i / 30 + 1), words: vec![] });
                continue;
            }
            TrackRole::Title => {
                let layers = vec![TitleLayer { track: 0, clip: drawn("title", &name, 0, frames, json!({"text": name}), json!({})) }];
                Command::AddTitle { track, start, name, layers, placement: Placement::Overwrite }
            }
            TrackRole::Look => {
                let mut c = NewClip::new(Content::Adjustment, start);
                (c.name, c.duration) = (name, Some(frames));
                Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite }
            }
            _ => {
                let picture = role == TrackRole::Picture;
                let (media, long) = of(if picture { &films } else { &sounds })?;
                let (video_track, audio_track) = (picture.then_some(track), (!picture).then_some(track));
                Command::AddMediaClip { media, video_track, audio_track, start, src_in: 0., src_out: Some((frames as f64 / 24.).min(long)), placement: Placement::Overwrite }
            }
        };
        m.s.commands.push(c);
    }
    for (track, lines) in lines {
        m.s.commands.push(Command::SetCaptions { sequence: m.s.sequence, track: Some(track), name: None, lines, style: params(json!({})) });
    }
    // Two hundred scenes in twenty chapters, for the strip and the whole film.
    let (long, id) = (clips / 30, |i: i64| i as Id);
    m.s.commands.push(Command::SetScenes {
        sequence: m.s.sequence,
        chapters: (0..20).map(|i| Chapter { id: 1 + id(i), name: format!("Chapter {}", i + 1) }).collect(),
        scenes: (0..200)
            .map(|i| Scene { id: 100 + id(i), name: format!("Part {}", i + 1), start: i * long, duration: long, chapter: Some(1 + id(i / 10)), note: String::new() })
            .collect(),
    });
    m.finish(session, "Build the heavy project")
}

/// Shows the film and goes to a place, one step after the other. Every step that the window cannot take yet is
/// printed as "state NAME: X is not there yet", and "state NAME: ready" ends the list.
pub fn enter(place: Option<&'static State>, window: AnyWindowHandle, s: &mut AppState, cx: &mut Context<AppState>) {
    if place.map(|p| p.film) != Some(Film::None) {
        s.set_page(Page::Editor, cx);
    }
    let Some(place) = place else { return };
    cx.spawn(async move |_, cx| {
        for act in place.acts {
            // A view is made when it is first drawn, and a step may speak to the view that the step before it opened.
            cx.background_executor().timer(Duration::from_millis(150)).await;
            if let Ok(Err(missing)) = window.update(cx, |_, window, cx| act.run(window, cx)) {
                eprintln!("state {}: {missing} is not there yet", place.name);
            }
        }
        cx.background_executor().timer(Duration::from_millis(150)).await;
        eprintln!("state {}: ready", place.name);
    })
    .detach();
}

/// The first of these that the program has. An entry is the id of a command, or the name it shows.
pub fn pick(names: &[&str], all: &[commands::CommandDef]) -> Option<&'static str> {
    names.iter().find_map(|n| all.iter().find(|c| c.id == *n).or_else(|| all.iter().find(|c| c.name == *n)).map(|c| c.id))
}

/// Runs a command that is there, and tells whether it was.
fn run(names: &[&str], want: Option<bool>, window: &mut Window, cx: &mut App) -> Result<(), String> {
    let id = pick(names, commands::all(cx)).ok_or_else(|| format!("the command \"{}\"", names[0]))?;
    let (_, possible, on) = commands::look(id, cx);
    if !possible {
        return Err(format!("the command \"{}\" at this place", commands::name(id, cx)));
    }
    let turn = match want {
        // A command that cannot say whether it is on shows its thing, so it is only run to show it.
        Some(want) if commands::is_switch(id, cx) => on != want,
        Some(want) => want,
        None => true,
    };
    if turn {
        commands::run(id, window, cx);
    }
    Ok(())
}

impl Act {
    /// What this step needs from the film, checked without a window: a timecode inside the film, a clip or a file
    /// of that name. The frame, clip or file it finds is returned, or else what is missing.
    pub fn find(&self, project: &Project, playhead: i64) -> Result<Found, String> {
        let s = project.active();
        match self {
            Act::At(time) => match s.settings.rate.parse_timecode(time) {
                Some(f) if (0..s.duration().max(1)).contains(&f) => Ok(Found::Frame(f)),
                _ => Err(format!("the time {time} in {}", project.name)),
            },
            Act::Clip(name) | Act::Sound(name) | Act::Trim(name, _) => s
                .clips()
                .filter(|(t, c)| c.name == *name && (t.kind == TrackKind::Audio) == matches!(self, Act::Sound(_)))
                .min_by_key(|(_, c)| if c.contains(playhead) { 0 } else { (c.start - playhead).abs().min((c.end() - playhead).abs()) + 1 })
                .map(|(_, c)| Found::Clip(c.id))
                .ok_or_else(|| format!("a clip called {name} in {}", project.name)),
            Act::Caption => s
                .tracks_of(TrackKind::Caption)
                .find_map(|t| t.clip_at(playhead))
                .map(|c| Found::Clip(c.id))
                .ok_or_else(|| format!("a caption at frame {playhead} of {}", project.name)),
            Act::File(name) => project.media.iter().find(|m| m.name == *name).map(|m| Found::File(m.id)).ok_or_else(|| format!("a file called {name} in {}", project.name)),
            _ => Ok(Found::Nothing),
        }
    }

    /// Takes the step in the window. The error names what is not there yet.
    fn run(&self, window: &mut Window, cx: &mut App) -> Result<(), String> {
        let state = app(cx);
        let found = {
            let s = state.read(cx);
            self.find(&s.project, s.playhead())?
        };
        match (self, found) {
            (_, Found::Frame(f)) => transport(cx).update(cx, |t, cx| t.seek(f, cx)),
            (Act::Trim(_, frames), Found::Clip(id)) => return if crate::asks::timeline::hold_trim(cx, id, *frames) { Ok(()) } else { Err("a trim in the hand".into()) },
            (_, Found::Clip(id)) => state.update(cx, |s, cx| s.set_clips(vec![id], cx)),
            (_, Found::File(id)) => state.update(cx, |s, cx| s.select_media(vec![id], cx)),
            (Act::List(id), _) => {
                let list = registry::lists(cx).into_iter().find(|l| l.id == *id).ok_or_else(|| format!("the list {id} of the left side"))?;
                return run(&[list.key], Some(true), window, cx);
            }
            (Act::Tool(id, or), _) => {
                return match registry::tool(id, cx) {
                    Some(tool) => run(&[tool.key], Some(true), window, cx),
                    None => run(or, Some(true), window, cx).map_err(|_| format!("the tool {id}")),
                };
            }
            (Act::Do(names), _) => return run(names, None, window, cx),
            (Act::Turn(names, on), _) => return run(names, Some(*on), window, cx),
            (Act::Ai(name), _) => return ai(name, cx),
            (Act::Closer(times), _) => return (0..*times).try_for_each(|_| run(&["timeline.zoom_in", "Zoom in"], None, window, cx)),
            (Act::Later(what), _) => return Err(what.to_string()),
            _ => {}
        }
        Ok(())
    }
}

/// What a step found in the film.
#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    Nothing,
    Frame(i64),
    Clip(Id),
    File(Id),
}

/// Shows the made-up AI of this name in every view of an AI.
fn ai(name: &str, cx: &mut App) -> Result<(), String> {
    if !crate::ai_state::fits(app(cx).read(cx).sequence()) {
        return Err(format!("a film with the scenes that the made-up AI \"{name}\" works in"));
    }
    match crate::ai_state::choose(name, cx) {
        true => Ok(()),
        false => Err(format!("the made-up AI \"{name}\"")),
    }
}

// What the films share.

/// A film while it is built: the commands, the lanes by their names and the files by theirs.
pub(crate) struct Making {
    pub s: Script,
    files: HashMap<String, Id>,
    /// Tracks that came with the new film and have no use yet.
    spare: Vec<Id>,
}

impl Making {
    /// Starts a film and brings in its files. A file is found again by the name of its file without the ending.
    pub fn new(session: &Session, name: &str, size: (u32, u32), rate: Rate, files: &[PathBuf]) -> Result<Making, String> {
        begin(session, name, size.0, size.1, rate);
        let out = session.import("user", files, None);
        if let Some((path, why)) = out.failed.first() {
            return Err(format!("{} could not be imported. {why}", path.display()));
        }
        let project = session.project();
        let stem = |p: &str| Path::new(p).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        Ok(Making { files: project.media.iter().map(|m| (stem(&m.path), m.id)).collect(), spare: project.active().tracks.iter().map(|t| t.id).collect(), s: Script::new(&project) })
    }

    pub fn run(&mut self, c: Command) -> Result<Vec<Id>, String> {
        self.s.run(c)
    }

    pub fn file(&self, stem: &str) -> Result<Id, String> {
        self.files.get(stem).copied().ok_or_else(|| format!("The demo has no file {stem}."))
    }

    /// A track of a group. Picture tracks stack upwards in the order they are asked for, sound tracks downwards.
    pub fn lane(&mut self, role: TrackRole, name: &str) -> Result<Id, String> {
        let spare = self.spare.iter().position(|id| self.s.project.active().track(*id).is_some_and(|t| t.kind == role.kind()));
        if let Some(i) = spare {
            let id = self.spare.remove(i);
            let patch = vv_core::edit::TrackPatch { name: Some(name.into()), role: Some(Some(role)), ..Default::default() };
            self.run(Command::UpdateTrack { id, patch })?;
            return Ok(id);
        }
        Ok(self.run(Command::AddTrack { sequence: self.s.sequence, kind: role.kind(), name: Some(name.into()), index: None, role: Some(role) })?[0])
    }

    /// Takes away the tracks of the new film that no lane used.
    pub fn tidy(&mut self) -> Result<(), String> {
        for id in std::mem::take(&mut self.spare) {
            self.run(Command::RemoveTrack { id })?;
        }
        Ok(())
    }

    /// A clip of a file on one track: its picture on a picture track, its sound on a sound track.
    pub fn place(&mut self, track: Id, file: Id, name: &str, start: i64, frames: i64, src_in: f64) -> Result<Id, String> {
        let fps = self.s.project.active().settings.rate.fps();
        let sound = self.s.project.active().track(track).is_some_and(|t| t.kind == TrackKind::Audio);
        let made = self.run(Command::AddMediaClip {
            media: file,
            video_track: (!sound).then_some(track),
            audio_track: sound.then_some(track),
            start,
            src_in,
            src_out: Some(src_in + frames as f64 / fps),
            placement: Placement::Overwrite,
        })?;
        let id = *made.first().ok_or_else(|| format!("{name} made no clip."))?;
        if self.s.project.find_clip(id).is_some_and(|(_, _, c)| c.name != name) {
            self.run(Command::UpdateClips { ids: vec![id], patch: Box::new(vv_core::edit::ClipPatch { name: Some(name.into()), ..Default::default() }) })?;
        }
        Ok(id)
    }

    /// A drawn clip on a track.
    pub fn draw(&mut self, track: Id, start: i64, frames: i64, kind: &str, name: &str, look: Json, transform: Json) -> Result<Id, String> {
        let clip = drawn(kind, name, start, frames, look, transform);
        Ok(self.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite })?[0])
    }

    /// A title as one clip. Each layer is a drawn clip as long as the title, the first one lowest. Returns the clip
    /// and then its layers.
    pub fn title(&mut self, track: Id, start: i64, frames: i64, name: &str, layers: Vec<(&str, &str, Json, Json)>) -> Result<Vec<Id>, String> {
        let layers = layers.into_iter().enumerate().map(|(i, (kind, name, look, transform))| TitleLayer { track: i, clip: drawn(kind, name, 0, frames, look, transform) }).collect();
        let mut made = self.run(Command::AddTitle { track, start, name: name.into(), layers, placement: Placement::Overwrite })?;
        // The second id is the sequence that holds the layers.
        if made.len() > 1 {
            made.remove(1);
        }
        Ok(made)
    }

    /// A look over everything below it: a clip that only holds a colour effect.
    pub fn grade(&mut self, track: Id, start: i64, frames: i64, name: &str, warmth: f64, saturation: f64) -> Result<Id, String> {
        let mut clip = NewClip::new(Content::Adjustment, start);
        (clip.name, clip.duration) = (name.into(), Some(frames));
        let id = self.run(Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite })?[0];
        let look = params(json!({"temperature": warmth, "saturation": saturation}));
        self.run(Command::AddEffect { target: vv_core::edit::Target::Clip { id }, kind: "color".into(), params: look, index: None })?;
        Ok(id)
    }

    /// Gives a file the name the lists show, and returns the file.
    pub fn name(&mut self, stem: &str, name: &str) -> Result<Id, String> {
        let id = self.file(stem)?;
        self.run(Command::UpdateMedia { id, patch: Box::new(MediaPatch { name: Some(name.into()), ..Default::default() }) })?;
        Ok(id)
    }

    /// The lines of a spoken text as captions on a track of their own. Times are frames of the film.
    pub fn captions(&mut self, name: &str, lines: &[(i64, i64, &str)], style: Json) -> Result<(), String> {
        let lines = lines.iter().map(|(start, duration, text)| CaptionLine { start: *start, duration: *duration, text: text.to_string(), words: vec![] }).collect();
        self.run(Command::SetCaptions { sequence: self.s.sequence, track: None, name: Some(name.into()), lines, style: params(style) }).map(|_| ())
    }

    pub fn finish(self, session: &Session, label: &str) -> Result<(), String> {
        self.s.finish(session, label)
    }
}

fn drawn(kind: &str, name: &str, start: i64, frames: i64, look: Json, transform: Json) -> NewClip {
    let mut c = NewClip::new(Content::Generator { kind: kind.into() }, start);
    (c.name, c.duration, c.params, c.transform) = (name.into(), Some(frames), params(look), params(transform));
    c
}

/// How long a line takes to say, in seconds.
pub(crate) fn said_in(text: &str) -> f64 {
    0.5 + 0.4 * text.split_whitespace().count() as f64
}

/// The first words of a line, as the name of its clip.
pub(crate) fn first_words(text: &str, count: usize) -> String {
    text.split_whitespace().take(count).collect::<Vec<_>>().join(" ").trim_end_matches(['.', ',']).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_engine::Folders;

    #[test]
    fn the_heavy_project_has_the_clips_that_were_asked_for() {
        let dir = std::env::temp_dir().join(format!("vv-heavy-{}", std::process::id()));
        let session = Session::new(Folders::inside(&dir));
        heavy(&session, 60).unwrap();
        assert_eq!(session.project().active().clips().count(), 60);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_place_has_one_name_and_a_film() {
        let mut seen = std::collections::HashSet::new();
        for s in STATES {
            assert!(seen.insert(s.name), "{} is listed twice", s.name);
            assert!(state(s.name).is_some_and(|found| found.film == s.film));
        }
    }
}
